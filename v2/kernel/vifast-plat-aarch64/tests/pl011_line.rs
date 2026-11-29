// SPDX-License-Identifier: MIT OR Apache-2.0
//! Test **host** cho buffer dòng theo hart của PL011 — **KT-424**.
//!
//! # Vì sao có tệp này
//!
//! Soak aarch64 1.000 boot (2026-11-29) có **một** boot đỏ: dòng evidence
//! `# tlbi: shootdown va=0x60000000 targets=0xe expected=3 acks=3 ok=1` bị chẻ đôi bởi
//! `# ipi: mailbox empty` của handler IPI ở hart khác. Gốc: `pl011::write_str` cũ ghi **từng
//! byte, không khoá**, còn `core::fmt::Write` của `Console` gọi nó **nhiều mảnh** cho một
//! `writeln!`. Bản vá giữ **mỗi dòng** trong buffer của hart (một khoá/hart) và flush **một lần**
//! dưới khoá UART chung.
//!
//! Tệp này kiểm **logic buffer** (thuần: không MMIO, không khoá, không hart):
//!
//! - một dòng đi qua **nhiều** mảnh `write_str` (đúng cách `core::fmt` gọi) vẫn ra **một** lần
//!   ghi, đủ byte, đúng thứ tự;
//! - hai dòng liền nhau ⇒ hai lần ghi, không dính; nhiều `\n` trong một mảnh cũng vậy;
//! - dòng > [`LINE_BUF_BYTES`] bị chia theo **trần** (ghi rõ hành vi), **không** thêm `\n`;
//! - dòng dài **đúng** trần ra một lần ghi;
//! - byte cuối **không** `\n` không mất khi gọi `flush_pending()`, và buffer rỗng thì
//!   `flush_pending()` **không** ghi gì;
//! - số byte rơi do sink báo được **cộng dồn** (không nuốt);
//! - hai hart chen **mảnh** (đúng kịch bản soak) không làm vỡ dòng nào.
//!
//! Ca kiểm **đỏ trước**: tệp này không biên dịch được trước bản vá (`LineBuf` chưa tồn tại) —
//! đỏ ở mức biên dịch, đúng khuôn "test trước, mã sau" của D2-05. Bằng chứng **thật** cho tính
//! nguyên tử giữa các hart là soak-aarch64 `1000/1000` (QEMU), không phải tệp host này: ở đây
//! chỉ chứng minh **kế hoạch flush** (khi nào ghi, ghi bao nhiêu byte) là đúng.

use std::vec::Vec;

use vifast_plat_aarch64::pl011::{LineBuf, LINE_BUF_BYTES, MAX_HARTS};
use vifast_plat_aarch64::smp;

/// Sink gom từng lần `flush` + báo số byte "rơi" giả lập (để kiểm cộng dồn).
///
/// Không phải `LineBuf` biết UART: `flush` nhận **đúng** bytes của một dòng và trả số byte rơi —
/// cùng hợp đồng với `pl011::write_str` (sink thật là `flush_bytes`, ghi UART dưới khoá).
#[derive(Default)]
struct Sink {
    /// Byte của từng lần flush, theo đúng thứ tự.
    chunks: Vec<Vec<u8>>,
    /// Số byte rơi **tối đa** mỗi lần flush (0 = ghi đủ) — mô phỏng `write_byte` trả `false`.
    drop_each: usize,
}

impl Sink {
    fn flush(&mut self, bytes: &[u8]) -> usize {
        self.chunks.push(bytes.to_vec());
        self.drop_each.min(bytes.len())
    }

    /// Toàn bộ byte đã nhận, ghép lại — để so với đầu vào (không byte nào mất/đổi thứ tự).
    fn joined(&self) -> Vec<u8> {
        self.chunks.concat()
    }
}

/// Chép từng mảnh vào **một** buffer, trả `(buffer, sink)`; đòi mọi lần gọi trả `dropped = 0`.
fn absorb_pieces(pieces: &[&str]) -> (LineBuf, Sink) {
    let mut line = LineBuf::EMPTY;
    let mut sink = Sink::default();
    for piece in pieces {
        let dropped = line.absorb(piece, |bytes| sink.flush(bytes));
        assert_eq!(dropped, 0, "sink test không báo rơi byte nào");
    }
    (line, sink)
}

// ---------------------------------------------------------------- trần + một nguồn với SMP

/// Trần và số hart là **hằng thiết kế viết tay** (KT-424 / D2-195 Q5), không suy từ chính crate.
#[test]
fn hang_so_khop_thiet_ke() {
    assert_eq!(LINE_BUF_BYTES, 256, "trần một dòng theo thiết kế KT-424");
    assert_eq!(MAX_HARTS, 8, "số hart tối đa (D2-195 Q5)");
    assert_eq!(
        MAX_HARTS,
        smp::MAX_HARTS,
        "buffer theo hart phải đúng số hart của topology — một nguồn"
    );
}

// ---------------------------------------------------------------- ghép mảnh (ca gốc)

/// Đúng ca soak: `writeln!` gọi `write_str` nhiều mảnh, **chỉ mảnh cuối** có `\n`; dòng phải ra
/// UART **một lần**, đủ nội dung, đúng thứ tự.
#[test]
fn mot_dong_qua_nhieu_manh_ra_mot_lan_ghi() {
    let (line, sink) = absorb_pieces(&[
        "# tlbi: shoot",
        "down va=0x60000000",
        " targets=0xe expected=3 acks=3",
        " ok=1",
        "\n",
    ]);
    assert_eq!(sink.chunks.len(), 1, "một dòng ⇒ đúng một lần ghi");
    assert_eq!(
        sink.chunks[0],
        b"# tlbi: shootdown va=0x60000000 targets=0xe expected=3 acks=3 ok=1\n".to_vec()
    );
    assert!(line.is_empty(), "sau khi flush buffer phải rỗng");
}

/// Hai dòng liền nhau (mỗi dòng một mảnh) ⇒ hai lần ghi riêng, không dính vào nhau.
#[test]
fn hai_dong_lien_tiep_khong_dinh_nhau() {
    let (_, sink) = absorb_pieces(&["ok 1 - dong mot\n", "ok 2 - dong hai\n"]);
    assert_eq!(sink.chunks.len(), 2);
    assert_eq!(sink.chunks[0], b"ok 1 - dong mot\n".to_vec());
    assert_eq!(sink.chunks[1], b"ok 2 - dong hai\n".to_vec());
}

/// Nhiều `\n` trong **một** mảnh: flush từng dòng, phần đuôi không `\n` còn chờ.
#[test]
fn nhieu_dong_trong_mot_manh_flush_tung_dong() {
    let (mut line, mut sink) = absorb_pieces(&["a\nb\nc"]);
    assert_eq!(sink.chunks.len(), 2, "chỉ hai dòng hoàn chỉnh được ghi");
    assert_eq!(sink.chunks[0], b"a\n".to_vec());
    assert_eq!(sink.chunks[1], b"b\n".to_vec());
    assert_eq!(line.len(), 1, "'c' còn chờ trong buffer");
    assert_eq!(line.flush_pending(|bytes| sink.flush(bytes)), 0);
    assert_eq!(sink.chunks.len(), 3);
    assert_eq!(sink.chunks[2], b"c".to_vec());
}

// ---------------------------------------------------------------- trần 256 byte

/// Dòng **đúng** trần (255 byte + `\n` = 256) ⇒ **một** lần ghi, không tách.
#[test]
fn dong_dung_bang_tran_ra_mot_lan_ghi() {
    let mut payload = String::from_utf8(vec![b'a'; LINE_BUF_BYTES - 1]).unwrap();
    payload.push('\n');
    assert_eq!(payload.len(), LINE_BUF_BYTES);
    let (line, sink) = absorb_pieces(&[&payload]);
    assert!(line.is_empty());
    assert_eq!(sink.chunks.len(), 1);
    assert_eq!(sink.chunks[0].len(), LINE_BUF_BYTES);
    assert_eq!(sink.joined(), payload.as_bytes());
}

/// Dòng **dài hơn** trần: 300 byte + `\n` ⇒ ghi 256 B rồi 45 B (44 byte + `\n`); **không** thêm
/// `\n` nào, không mất byte — chỉ là giữa hai khối 256 B ấy hart khác *có thể* chen vào (hành vi
/// đã ghi ở đầu `pl011.rs`).
#[test]
fn dong_dai_hon_tran_bi_chia_theo_tran() {
    let mut payload = String::from_utf8(vec![b'x'; 300]).unwrap();
    payload.push('\n');
    let (line, sink) = absorb_pieces(&[&payload]);
    assert!(line.is_empty());
    assert_eq!(sink.chunks.len(), 2, "300+1 byte ⇒ 256 + 45");
    assert_eq!(sink.chunks[0].len(), LINE_BUF_BYTES);
    assert_eq!(sink.chunks[1].len(), 300 - LINE_BUF_BYTES + 1);
    assert_eq!(
        sink.joined(),
        payload.as_bytes(),
        "ghép hai khối phải đúng nguyên chuỗi (không mất/đổi byte)"
    );
    assert_eq!(
        sink.joined().iter().filter(|&&b| b == b'\n').count(),
        1,
        "chia theo trần **không** sinh newline giả"
    );
}

/// 257 byte **không** newline: byte thứ 256 làm đầy buffer ⇒ ghi, byte 257 mở dòng kế.
#[test]
fn day_tran_khong_newline_tach_o_byte_257() {
    let payload = String::from_utf8(vec![b'z'; LINE_BUF_BYTES + 1]).unwrap();
    let (line, sink) = absorb_pieces(&[&payload]);
    assert_eq!(sink.chunks.len(), 1);
    assert_eq!(sink.chunks[0].len(), LINE_BUF_BYTES);
    assert_eq!(line.len(), 1, "byte thứ 257 còn chờ");
}

// ---------------------------------------------------------------- flush_pending (không newline)

/// Byte cuối **không** `\n` không mất: `absorb` chưa ghi, `flush_pending()` ghi **đúng** phần
/// còn lại; buffer rỗng thì `flush_pending()` **không** gọi sink lần nữa.
#[test]
fn byte_cuoi_khong_newline_khong_mat_khi_flush_pending() {
    let mut line = LineBuf::EMPTY;
    let mut sink = Sink::default();
    assert_eq!(line.absorb("khong newline", |bytes| sink.flush(bytes)), 0);
    assert!(sink.chunks.is_empty(), "chưa có '\\n' thì chưa được ghi ra");
    assert_eq!(line.len(), "khong newline".len());
    assert!(!line.is_empty());

    assert_eq!(line.flush_pending(|bytes| sink.flush(bytes)), 0);
    assert_eq!(sink.chunks.len(), 1, "flush_pending ghi đúng một lần");
    assert_eq!(sink.chunks[0], b"khong newline".to_vec());
    assert!(line.is_empty());

    // Rỗng ⇒ không gọi sink nữa (không sinh lần ghi rỗng).
    assert_eq!(line.flush_pending(|bytes| sink.flush(bytes)), 0);
    assert_eq!(sink.chunks.len(), 1);
}

/// Byte rơi do sink báo được **cộng dồn** qua nhiều lần flush và qua `flush_pending`.
#[test]
fn so_byte_roi_duoc_cong_don() {
    let mut line = LineBuf::EMPTY;
    let mut sink = Sink {
        chunks: Vec::new(),
        drop_each: 2,
    };
    // Hai dòng 3 byte; sink báo rơi min(2, 3) = 2 mỗi lần ⇒ 4.
    assert_eq!(line.absorb("ab\ncd\n", |bytes| sink.flush(bytes)), 4);
    assert_eq!(sink.chunks.len(), 2);

    let mut line = LineBuf::EMPTY;
    let mut sink = Sink {
        chunks: Vec::new(),
        drop_each: 1,
    };
    assert_eq!(line.absorb("xyz", |bytes| sink.flush(bytes)), 0);
    assert_eq!(line.flush_pending(|bytes| sink.flush(bytes)), 1);
}

// ---------------------------------------------------------------- hai hart chen mảnh

/// Mô phỏng đúng kịch bản soak ở mức **logic**: hart A in dòng evidence, hart B in dòng IPI, hai
/// hart gọi `write_str` **xen kẽ từng mảnh** (như bị ngắt giữa hai mảnh). Vì mỗi hart có buffer
/// riêng, mỗi dòng vẫn ra **nguyên vẹn** — đây là tính chất mà bản vá mang lại; phần "hai lần
/// ghi không xen byte" do khoá `TX[hart]`/`UART_FLUSH` bảo đảm trên máy thật.
#[test]
fn hai_hart_chen_manh_khong_lam_vo_dong() {
    let mut hart_a = LineBuf::EMPTY;
    let mut hart_b = LineBuf::EMPTY;
    let mut sink_a = Sink::default();
    let mut sink_b = Sink::default();
    // (mảnh của A, mảnh của B) theo đúng thứ tự xen kẽ của ca đỏ.
    let schedule = [
        ("# tlbi: shootdown va=", "# ipi: mailbox"),
        ("0x60000000 targets=0xe", " empty"),
        (" expected=3 acks=3", "\n"),
        (" ok=1", ""),
        ("\n", ""),
    ];
    for (piece_a, piece_b) in schedule {
        let _ = hart_a.absorb(piece_a, |bytes| sink_a.flush(bytes));
        let _ = hart_b.absorb(piece_b, |bytes| sink_b.flush(bytes));
    }
    assert_eq!(
        sink_a.chunks,
        [b"# tlbi: shootdown va=0x60000000 targets=0xe expected=3 acks=3 ok=1\n".to_vec()],
        "dòng evidence của hart A không được chẻ"
    );
    assert_eq!(
        sink_b.chunks,
        [b"# ipi: mailbox empty\n".to_vec()],
        "dòng của hart B cũng trọn"
    );
    assert!(hart_a.is_empty() && hart_b.is_empty());
}
