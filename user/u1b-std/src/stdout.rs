// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`stdout`** — PAL đầu ra của U-mode: một [`Sink`] trừu tượng + [`Console`] thật đi syscall
//! `DebugPutStr` (12) đã có (không mở ABI), và [`Stdout`] implement `core::fmt::Write`.
//!
//! # Vì sao tách `Sink`
//!
//! Host test không có kernel: mọi ca định dạng/ngắt dòng phải kiểm được **không cần QEMU**. Tách
//! `Sink` (một method `put(&mut self, &[u8])`) cho phép test ghi vào `Vec<u8>` trên host, còn ảnh
//! thật dùng [`Console`] — cùng **một** đường định dạng.
//!
//! # Fail-closed, không panic, không cấp phát
//!
//! `write!` được gom vào bộ đệm tĩnh [`LINE_CAP`] B rồi đẩy ra sink; dòng dài hơn trần bị **xả
//! dần** từng khối — vẫn ra **đủ byte, đúng thứ tự**, chỉ tách thành nhiều `put` (kiểm ở host
//! test). Không có nhánh nào `panic`, không `alloc`.
//!
//! [`Stdout`] giữ **số byte/số put** đã đẩy (số đo thật, D2-102) cho dòng bằng chứng `# u1b:`.

use core::fmt::{self, Write};

use vifast_user_abi::put;

/// Đích ghi byte thấp nhất. Ảnh thật dùng [`Console`]; host test dùng sink ghi `Vec<u8>`.
pub trait Sink {
    /// Đẩy **nguyên văn** `bytes` ra đích. Không được panic; lỗi (nếu có) bị bỏ qua có chủ ý —
    /// in lỗi không được làm chết tiến trình.
    fn put(&mut self, bytes: &[u8]);
}

/// `DebugPutStr` (12) — đích thật của U-mode; **một** syscall cho một lát byte.
#[derive(Clone, Copy, Debug, Default)]
pub struct Console;

impl Sink for Console {
    fn put(&mut self, bytes: &[u8]) {
        put(bytes);
    }
}

/// Số đo của một đường ra (dùng cho [`Stdout`]; số đo thật của đường ra, D2-102).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Tổng số byte đã đẩy thành công (theo lời gọi của sink).
    pub bytes: usize,
    /// Số lần gọi `Sink::put` (số "lượt in" — dòng dài bị tách thì > 1).
    pub puts: usize,
}

/// `core::fmt::Write` trên một [`Sink`]: `write!`/`writeln!` của `core` dùng trực tiếp được.
pub struct Stdout<S: Sink> {
    sink: S,
    stats: Stats,
}

impl<S: Sink> Stdout<S> {
    /// Bọc một sink.
    pub const fn new(sink: S) -> Self {
        Self {
            sink,
            stats: Stats { bytes: 0, puts: 0 },
        }
    }

    /// Số đo của đường ra (số byte/put **thật**, không hằng).
    pub const fn stats(&self) -> Stats {
        self.stats
    }

    /// Tham chiếu đích (đọc lại dữ liệu trong test).
    pub const fn sink(&self) -> &S {
        &self.sink
    }

    /// Lấy lại đích (kết thúc vòng đời `Stdout`).
    pub fn into_sink(self) -> S {
        self.sink
    }

    /// Ghi **nguyên văn** một lát byte (không qua `fmt`).
    pub fn write_bytes(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        self.sink.put(bytes);
        self.stats.bytes += bytes.len();
        self.stats.puts += 1;
    }
}

impl<S: Sink> Write for Stdout<S> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.write_bytes(text.as_bytes());
        Ok(())
    }
}

/// `Stdout` trên [`Console`] — đường ra mặc định của chương trình.
pub type ConsoleOut = Stdout<Console>;

impl ConsoleOut {
    /// `Stdout` trên `DebugPutStr` (12).
    pub const fn console() -> Self {
        Self::new(Console)
    }
}

/// Trần một lượt gom dòng. Dòng dài hơn trần bị **xả dần** (không mất byte, không cấp phát).
pub const LINE_CAP: usize = 512;

/// Gom `args` vào bộ đệm tĩnh rồi đẩy ra `sink` — **không cấp phát**, không panic.
///
/// Trả số byte đã đẩy. Đây là thân của [`print_raw`]/[`print_line`] và là chỗ host test kiểm
/// định dạng mà **không** cần kernel.
pub fn write_args<S: Sink>(sink: &mut S, args: fmt::Arguments<'_>) -> usize {
    let mut writer = LineWriter::new(sink);
    let _ = writer.write_fmt(args);
    writer.flush();
    writer.total
}

/// Như [`write_args`] rồi thêm đúng **một** `\n` (một dòng evidence).
pub fn write_line<S: Sink>(sink: &mut S, args: fmt::Arguments<'_>) -> usize {
    let mut writer = LineWriter::new(sink);
    let _ = writer.write_fmt(args);
    let _ = writer.write_str("\n");
    writer.flush();
    writer.total
}

/// In một dòng ra `Console` (`DebugPutStr`) — thân của macro [`crate::println_u1b!`].
pub fn print_line(args: fmt::Arguments<'_>) {
    let _ = write_line(&mut Console, args);
}

/// In nguyên văn ra `Console` — thân của macro [`crate::print_u1b!`].
pub fn print_raw(args: fmt::Arguments<'_>) {
    let _ = write_args(&mut Console, args);
}

/// Bộ đệm gom dòng có trần: đầy thì xả ra `sink` rồi gom tiếp.
///
/// `write_str` **không bao giờ** trả lỗi và **không mất** byte: khi đầy, nó xả khối hiện tại ra
/// sink ngay (sink nằm trong chính writer) rồi gom tiếp.
struct LineWriter<'a, S: Sink> {
    sink: &'a mut S,
    buf: [u8; LINE_CAP],
    len: usize,
    total: usize,
}

impl<'a, S: Sink> LineWriter<'a, S> {
    fn new(sink: &'a mut S) -> Self {
        Self {
            sink,
            buf: [0; LINE_CAP],
            len: 0,
            total: 0,
        }
    }

    fn flush(&mut self) {
        if self.len == 0 {
            return;
        }
        self.sink.put(&self.buf[..self.len]);
        self.total += self.len;
        self.len = 0;
    }

    fn push(&mut self, byte: u8) {
        if self.len == LINE_CAP {
            self.flush();
        }
        self.buf[self.len] = byte;
        self.len += 1;
    }
}

impl<S: Sink> Write for LineWriter<'_, S> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for byte in text.as_bytes() {
            self.push(*byte);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sink ghi vào `Vec<u8>` (host).
    #[derive(Default)]
    struct VecSink {
        bytes: Vec<u8>,
        puts: usize,
    }

    impl Sink for VecSink {
        fn put(&mut self, bytes: &[u8]) {
            self.bytes.extend_from_slice(bytes);
            self.puts += 1;
        }
    }

    fn collect(args: fmt::Arguments<'_>) -> (Vec<u8>, usize) {
        let mut sink = VecSink::default();
        let total = write_args(&mut sink, args);
        (sink.bytes, total)
    }

    #[test]
    fn stdout_ghi_dung_byte_va_dem_so_do() {
        let mut out = Stdout::new(VecSink::default());
        let ok = true;
        write!(&mut out, "# u1b: x={} ok={}", 7u8, ok).expect("fmt");
        assert_eq!(out.stats().bytes, 18);
        assert!(out.stats().puts >= 1); // số mảnh `core::fmt` là chi tiết, không phải hợp đồng
        assert_eq!(out.into_sink().bytes, b"# u1b: x=7 ok=true");
    }

    #[test]
    fn write_args_dung_thu_tu_va_khong_cap_phat() {
        let (bytes, total) = collect(format_args!("# u1b: clock ns={} sum={}", 42u64, 376u64));
        assert_eq!(bytes, b"# u1b: clock ns=42 sum=376");
        assert_eq!(total, bytes.len());
    }

    #[test]
    fn write_line_them_dung_mot_newline() {
        let mut sink = VecSink::default();
        let n = write_line(&mut sink, format_args!("# u1b: done"));
        assert_eq!(n, 12);
        assert_eq!(sink.bytes, b"# u1b: done\n");
        assert_eq!(sink.puts, 1);
    }

    /// Dòng dài hơn trần **không** mất byte: bộ đệm xả dần theo khối (đủ byte, đúng thứ tự).
    #[test]
    fn dong_dai_hon_tran_khong_mat_byte() {
        let long = "x".repeat(LINE_CAP + 32);
        let mut sink = VecSink::default();
        let n = write_line(&mut sink, format_args!("{}", long));
        assert_eq!(n, LINE_CAP + 33);
        assert_eq!(sink.bytes.len(), LINE_CAP + 33);
        assert!(sink
            .bytes
            .iter()
            .all(|byte| *byte == b'x' || *byte == b'\n'));
        assert_eq!(sink.puts, 2, "512 B đầu xả một lần, 33 B còn lại một lần");
    }

    #[test]
    fn utf8_duoc_ghi_nguyen_van_tung_byte() {
        let (bytes, _) = collect(format_args!("Việt {}", "✓"));
        assert_eq!(bytes, "Việt ✓".as_bytes());
    }
}
