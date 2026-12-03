// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-424b`** — interpreter ViScript gọn: chạy [`crate::Program`] trên **trait** `Vfs`/`Exec`/
//! `Output` (host test thay bằng mock; probe ELF thay bằng `fs_qemu` + `exec` thật).
//!
//! # Hợp đồng
//!
//! * Mỗi [`Item`] một bước; mỗi lượt vào thân `while` tính thêm bước ⇒ vượt [`crate::MAX_STEPS`]
//!   trả [`VsError::TooManySteps`] (fail-closed, ảnh QEMU không bị treo).
//! * `exit N` ⇒ `Ok(N)`; hết kịch bản ⇒ `Ok(0)`; lỗi runtime ⇒ `Err` có **tên** + dòng.
//! * `run` thành công trên host ⇒ interpreter **kết thúc** với mã mock trả về (trên ảnh thật,
//!   `exec` thay ảnh nên dòng sau không bao giờ chạy — đúng ngữ nghĩa exec; ghi rõ ở [`Exec`]).
//! * Mọi đầu ra đi qua [`Output`] (probe: syscall `DebugPutStr`; test: `Vec<u8>`), nên host test
//!   so **từng byte** evidence mà không cần QEMU.
//! * `cat`/`ls`/`write`/`mkdir`/`rm` không tự cấp phát: `cat` đọc từng khối ≤ 64 B, `write` ghép
//!   payload vào đệm ≤ [`crate::MAX_PAYLOAD`].

use crate::error::{ExecError, FsError, VsError};
use crate::lexer::{self, Word};
use crate::num::{parse_i64, write_i64};
use crate::parser::{is_condition_op, Item, ItemKind, Program, MAX_PATH, MAX_RUN_PATH};
use crate::vars::Vars;
use crate::{MAX_EXPANDED, MAX_PAYLOAD, MAX_STEPS};

/// Loại entry của `ls` (ánh xạ từ `fs.vidl`/`OP_LS`; lõi chỉ cần ba loại này).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EntryKind {
    /// Tệp thường.
    File,
    /// Thư mục.
    Dir,
    /// Liên kết tượng trưng.
    Symlink,
}

impl EntryKind {
    /// Ký tự một byte in trong `ls` (cùng quy ước `f`/`d`/`l` của shell hiện tại).
    pub const fn marker(self) -> u8 {
        match self {
            Self::File => b'f',
            Self::Dir => b'd',
            Self::Symlink => b'l',
        }
    }
}

/// Đích in của interpreter (probe: UART; test: đệm `Vec<u8>`).
pub trait Output {
    /// Ghi `bytes` (không cấp phát, không panic).
    fn out(&mut self, bytes: &[u8]);
}

/// Bề mặt FS mà interpreter cần — **đúng ngữ nghĩa** `fs.vidl` (open/read/stat/readdir/unlink/
/// mkdir/write), tách khỏi codec để host test và probe dùng chung một lõi.
///
/// `read(path, offset, out)` trả **số byte** đã đọc (`0` = hết tệp, giống `read` của `fs.vidl`).
pub trait Vfs {
    /// Liệt kê `path`, gọi `sink(name, kind)` cho từng entry (thứ tự do tầng dưới quyết).
    fn ls(&mut self, path: &[u8], sink: &mut dyn FnMut(&[u8], EntryKind)) -> Result<(), FsError>;

    /// Đọc tối đa `out.len()` byte tại `offset`.
    fn read(&mut self, path: &[u8], offset: usize, out: &mut [u8]) -> Result<usize, FsError>;

    /// Ghi **đè** toàn bộ `data` vào `path` (tạo nếu chưa có) rồi bền hoá (fsync).
    fn write(&mut self, path: &[u8], data: &[u8]) -> Result<(), FsError>;

    /// Tạo thư mục.
    fn mkdir(&mut self, path: &[u8]) -> Result<(), FsError>;

    /// Xoá tệp.
    fn rm(&mut self, path: &[u8]) -> Result<(), FsError>;
}

/// `run <path>` — thay ảnh tiến trình. Thành công trên ảnh thật **không trả về** (ảnh mới chạy);
/// host mock trả mã kết thúc để kiểm được kịch bản.
pub trait Exec {
    /// Chạy ELF tại `path`; trả mã thoát (chỉ có nghĩa với mock).
    fn run(&mut self, path: &[u8]) -> Result<u8, ExecError>;
}

/// Chạy chương trình. Trả **mã thoát** của kịch bản (`exit N`, mã của `run` mock, hoặc `0`).
pub fn run(
    program: &Program,
    src: &[u8],
    vfs: &mut dyn Vfs,
    exec: &mut dyn Exec,
    out: &mut dyn Output,
) -> Result<u8, VsError> {
    let mut vars = Vars::new();
    let mut steps = 0u32;
    let mut pc = 0usize;
    while pc < program.len() {
        let item = program.item(pc).ok_or(VsError::TooManySteps { line: 1 })?;
        steps = steps.saturating_add(1);
        if steps > MAX_STEPS {
            return Err(VsError::TooManySteps { line: item.line });
        }
        match item.kind {
            ItemKind::Simple => {
                if let Some(code) = run_simple(program, src, &item, &mut vars, vfs, exec, out)? {
                    return Ok(code);
                }
                pc += 1;
            }
            ItemKind::IfStart => {
                if eval_condition(program, src, &item, &vars)? {
                    pc += 1;
                } else {
                    pc = item.jump as usize + 1;
                }
            }
            ItemKind::EndIf => pc += 1,
            ItemKind::WhileStart => {
                if eval_condition(program, src, &item, &vars)? {
                    pc += 1;
                } else {
                    pc = item.jump as usize + 1;
                }
            }
            ItemKind::EndWhile => pc = item.jump as usize,
        }
    }
    Ok(0)
}

// ---------------------------------------------------------------------------------------------
// Một dòng lệnh
// ---------------------------------------------------------------------------------------------

/// Chạy một mục [`ItemKind::Simple`]. `Some(code)` ⇔ lệnh `exit`/`run` kết thúc kịch bản.
fn run_simple(
    program: &Program,
    src: &[u8],
    item: &Item,
    vars: &mut Vars,
    vfs: &mut dyn Vfs,
    exec: &mut dyn Exec,
    out: &mut dyn Output,
) -> Result<Option<u8>, VsError> {
    let line = program.source(src, item);
    let line_no = item.line;
    let words = lexer::lex(line, line_no)?;
    let keyword = words.text(line, 0).unwrap_or(&[]);
    match keyword {
        b"echo" => {
            let mut scratch = [0u8; MAX_EXPANDED];
            let mut index = 1usize;
            while let Some(word) = words.get(index) {
                if index > 1 {
                    out.out(b" ");
                }
                let len = expand(word, line, vars, &mut scratch, line_no)?;
                out.out(&scratch[..len]);
                index += 1;
            }
            out.out(b"\n");
            Ok(None)
        }
        b"set" => {
            let name = words.text(line, 1).unwrap_or(&[]);
            let mut scratch = [0u8; MAX_EXPANDED];
            let value_len = if words.len() == 3 {
                let word = words
                    .get(2)
                    .ok_or(VsError::MissingArgument { line: line_no })?;
                let len = expand(word, line, vars, &mut scratch, line_no)?;
                if len > crate::MAX_VAR_VALUE {
                    return Err(VsError::ValueTooLong { line: line_no });
                }
                len
            } else {
                // `set NAME a (+|-) b` — cả hai vế phải là số sau khi thay biến.
                let left_word = words
                    .get(2)
                    .ok_or(VsError::MissingArgument { line: line_no })?;
                let op_word = words
                    .get(3)
                    .ok_or(VsError::MissingArgument { line: line_no })?;
                let right_word = words
                    .get(4)
                    .ok_or(VsError::MissingArgument { line: line_no })?;
                let left_len = expand(left_word, line, vars, &mut scratch, line_no)?;
                let left =
                    parse_i64(&scratch[..left_len]).ok_or(VsError::BadNumber { line: line_no })?;
                let op = words.text(line, 3).unwrap_or(&[]);
                let mut right_buf = [0u8; MAX_EXPANDED];
                let right_len = expand(right_word, line, vars, &mut right_buf, line_no)?;
                let right = parse_i64(&right_buf[..right_len])
                    .ok_or(VsError::BadNumber { line: line_no })?;
                let value = if op == b"+" {
                    left.checked_add(right)
                        .ok_or(VsError::ArithmeticOverflow { line: line_no })?
                } else {
                    let _ = op_word;
                    left.checked_sub(right)
                        .ok_or(VsError::ArithmeticOverflow { line: line_no })?
                };
                write_i64(value, &mut scratch)
            };
            vars.set(name, &scratch[..value_len], line_no)?;
            Ok(None)
        }
        b"exit" => {
            let text = words.text(line, 1).unwrap_or(&[]);
            let value = parse_i64(text).ok_or(VsError::BadNumber { line: line_no })?;
            if !(0..=255).contains(&value) {
                return Err(VsError::ExitOutOfRange { line: line_no });
            }
            Ok(Some(value as u8))
        }
        b"ls" => {
            let mut path_buf = [0u8; MAX_PATH];
            let path_len = expand_path(&words, line, vars, &mut path_buf, line_no)?;
            let path = &path_buf[..path_len];
            let mut count: u64 = 0;
            let mut sink = |name: &[u8], kind: EntryKind| {
                let mut prefix = *b"  f ";
                prefix[2] = kind.marker();
                out.out(&prefix);
                out.out(name);
                out.out(b"\n");
                count = count.saturating_add(1);
            };
            vfs.ls(path, &mut sink)
                .map_err(|error| error.as_vs(line_no))?;
            out.out(b"# vishell: ls n=");
            put_u64(out, count);
            out.out(b" path=");
            out.out(path);
            out.out(b"\n");
            Ok(None)
        }
        b"cat" => {
            let mut path_buf = [0u8; MAX_PATH];
            let path_len = expand_path(&words, line, vars, &mut path_buf, line_no)?;
            let path = &path_buf[..path_len];
            let mut offset = 0usize;
            let mut total: u64 = 0;
            loop {
                let mut chunk = [0u8; 64];
                let read = vfs
                    .read(path, offset, &mut chunk)
                    .map_err(|error| error.as_vs(line_no))?;
                if read == 0 {
                    break;
                }
                let take = core::cmp::min(read, chunk.len());
                out.out(&chunk[..take]);
                total = total.saturating_add(take as u64);
                offset = offset.saturating_add(take);
            }
            out.out(b"\n# vishell: cat ok bytes=");
            put_u64(out, total);
            out.out(b"\n");
            Ok(None)
        }
        b"write" => {
            let mut path_buf = [0u8; MAX_PATH];
            let path_len = expand_path(&words, line, vars, &mut path_buf, line_no)?;
            let path = &path_buf[..path_len];
            let mut payload = [0u8; MAX_PAYLOAD];
            let mut payload_len = 0usize;
            let mut scratch = [0u8; MAX_EXPANDED];
            let mut index = 2usize;
            while let Some(word) = words.get(index) {
                if index > 2 {
                    if payload_len == payload.len() {
                        return Err(VsError::ValueTooLong { line: line_no });
                    }
                    payload[payload_len] = b' ';
                    payload_len += 1;
                }
                let len = expand(word, line, vars, &mut scratch, line_no)?;
                if payload_len + len > payload.len() {
                    return Err(VsError::ValueTooLong { line: line_no });
                }
                payload[payload_len..payload_len + len].copy_from_slice(&scratch[..len]);
                payload_len += len;
                index += 1;
            }
            vfs.write(path, &payload[..payload_len])
                .map_err(|error| error.as_vs(line_no))?;
            out.out(b"# vishell: write ");
            out.out(path);
            out.out(b" bytes=");
            put_u64(out, payload_len as u64);
            out.out(b"\n");
            Ok(None)
        }
        b"mkdir" => {
            let mut path_buf = [0u8; MAX_PATH];
            let path_len = expand_path(&words, line, vars, &mut path_buf, line_no)?;
            let path = &path_buf[..path_len];
            vfs.mkdir(path).map_err(|error| error.as_vs(line_no))?;
            out.out(b"# vishell: mkdir ok ");
            out.out(path);
            out.out(b"\n");
            Ok(None)
        }
        b"rm" => {
            let mut path_buf = [0u8; MAX_PATH];
            let path_len = expand_path(&words, line, vars, &mut path_buf, line_no)?;
            let path = &path_buf[..path_len];
            vfs.rm(path).map_err(|error| error.as_vs(line_no))?;
            out.out(b"# vishell: rm ok ");
            out.out(path);
            out.out(b"\n");
            Ok(None)
        }
        b"run" => {
            let mut path_buf = [0u8; MAX_RUN_PATH];
            let path_len = expand_path(&words, line, vars, &mut path_buf, line_no)?;
            let path = &path_buf[..path_len];
            let code = exec.run(path).map_err(|error| error.as_vs(line_no))?;
            Ok(Some(code))
        }
        _ => Err(VsError::UnknownCommand { line: line_no }),
    }
}

// ---------------------------------------------------------------------------------------------
// Điều kiện + thay biến
// ---------------------------------------------------------------------------------------------

/// Tính điều kiện của `if`/`while` trên dữ liệu **hiện tại** của biến.
fn eval_condition(
    program: &Program,
    src: &[u8],
    item: &Item,
    vars: &Vars,
) -> Result<bool, VsError> {
    let line = program.source(src, item);
    let line_no = item.line;
    let words = lexer::lex(line, line_no)?;
    let lhs = words.text(line, 1).unwrap_or(&[]);
    if !lhs.starts_with(b"$") {
        return Err(VsError::BadCondition { line: line_no });
    }
    let name = &lhs[1..];
    let left = vars
        .get(name)
        .ok_or(VsError::UnsetVariable { line: line_no })?;
    let op = words.text(line, 2).unwrap_or(&[]);
    if !is_condition_op(op) {
        return Err(VsError::BadCondition { line: line_no });
    }
    let rhs = words
        .get(3)
        .ok_or(VsError::BadCondition { line: line_no })?;
    let mut scratch = [0u8; MAX_EXPANDED];
    let right_len = expand(rhs, line, vars, &mut scratch, line_no)?;
    let right = &scratch[..right_len];
    match op {
        b"=" => Ok(left == right),
        b"!=" => Ok(left != right),
        b"-eq" => Ok(parse_side(left, line_no)? == parse_side(right, line_no)?),
        b"-ne" => Ok(parse_side(left, line_no)? != parse_side(right, line_no)?),
        b"-lt" => Ok(parse_side(left, line_no)? < parse_side(right, line_no)?),
        b"-le" => Ok(parse_side(left, line_no)? <= parse_side(right, line_no)?),
        b"-gt" => Ok(parse_side(left, line_no)? > parse_side(right, line_no)?),
        b"-ge" => Ok(parse_side(left, line_no)? >= parse_side(right, line_no)?),
        _ => Err(VsError::BadCondition { line: line_no }),
    }
}

/// Parse một vế số của điều kiện; sai ⇒ `BadNumber` (có tên), không đoán.
fn parse_side(bytes: &[u8], line: u16) -> Result<i64, VsError> {
    parse_i64(bytes).ok_or(VsError::BadNumber { line })
}

/// Thay `$NAME` trong một word vào `out`; trả độ dài. `$` không theo tên hợp lệ ⇒ lỗi có tên.
fn expand(
    word: Word,
    line: &[u8],
    vars: &Vars,
    out: &mut [u8],
    line_no: u16,
) -> Result<usize, VsError> {
    let raw = &line[word.start as usize..word.end as usize];
    let mut len = 0usize;
    let mut index = 0usize;
    while index < raw.len() {
        let byte = raw[index];
        if byte != b'$' {
            if len == out.len() {
                return Err(VsError::ValueTooLong { line: line_no });
            }
            out[len] = byte;
            len += 1;
            index += 1;
            continue;
        }
        let mut end = index + 1;
        while end < raw.len() && (raw[end].is_ascii_alphanumeric() || raw[end] == b'_') {
            end += 1;
        }
        let name = &raw[index + 1..end];
        if !Vars::valid_name(name) {
            return Err(VsError::BadVariableName { line: line_no });
        }
        let value = vars
            .get(name)
            .ok_or(VsError::UnsetVariable { line: line_no })?;
        if len + value.len() > out.len() {
            return Err(VsError::ValueTooLong { line: line_no });
        }
        out[len..len + value.len()].copy_from_slice(value);
        len += value.len();
        index = end;
    }
    Ok(len)
}

/// Thay biến cho **đường dẫn** của lệnh FS; kiểm tuyệt đối + trần độ dài.
fn expand_path(
    words: &lexer::Words,
    line: &[u8],
    vars: &Vars,
    out: &mut [u8],
    line_no: u16,
) -> Result<usize, VsError> {
    let word = words
        .get(1)
        .ok_or(VsError::MissingArgument { line: line_no })?;
    let len = expand(word, line, vars, out, line_no)?;
    if len == 0 || len > MAX_PATH || out[0] != b'/' {
        return Err(VsError::BadPath { line: line_no });
    }
    Ok(len)
}

/// In số thập phân không dấu qua đệm tĩnh.
fn put_u64(out: &mut dyn Output, value: u64) {
    let mut buf = [0u8; 24];
    let len = write_i64(value as i64, &mut buf);
    out.out(&buf[..len]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;

    #[derive(Default)]
    struct Sink(Vec<u8>);
    impl Output for Sink {
        fn out(&mut self, bytes: &[u8]) {
            self.0.extend_from_slice(bytes);
        }
    }

    struct NoFs;
    impl Vfs for NoFs {
        fn ls(&mut self, _: &[u8], _: &mut dyn FnMut(&[u8], EntryKind)) -> Result<(), FsError> {
            Err(FsError::NotFound)
        }
        fn read(&mut self, _: &[u8], _: usize, _: &mut [u8]) -> Result<usize, FsError> {
            Err(FsError::NotFound)
        }
        fn write(&mut self, _: &[u8], _: &[u8]) -> Result<(), FsError> {
            Ok(())
        }
        fn mkdir(&mut self, _: &[u8]) -> Result<(), FsError> {
            Ok(())
        }
        fn rm(&mut self, _: &[u8]) -> Result<(), FsError> {
            Ok(())
        }
    }

    struct NoExec;
    impl Exec for NoExec {
        fn run(&mut self, _: &[u8]) -> Result<u8, ExecError> {
            Err(ExecError::NotFound)
        }
    }

    #[test]
    fn echo_va_set_chay_tren_trait() {
        let src = b"set x 5\necho x=$x\nif $x -eq 5\necho dung\nfi\n";
        let program = parse(src).expect("parse");
        let mut sink = Sink::default();
        let code = run(&program, src, &mut NoFs, &mut NoExec, &mut sink).expect("run");
        assert_eq!(code, 0);
        assert_eq!(sink.0, b"x=5\ndung\n");
    }

    #[test]
    fn run_mat_tep_tra_notfound() {
        let src = b"run /khong.elf\n";
        let program = parse(src).expect("parse");
        let mut sink = Sink::default();
        let error = run(&program, src, &mut NoFs, &mut NoExec, &mut sink).unwrap_err();
        assert_eq!(error.name(), "NotFound");
        assert_eq!(error.code(), 66);
    }
}
