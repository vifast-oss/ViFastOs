// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-424b`** — parser ViScript gọn: quét từng dòng, kiểm **cú pháp + tên lệnh + tham số**
//! ngay (fail-fast, lỗi có tên), rồi dựng một mảng [`Item`] **tuyến tính**:
//!
//! ```text
//! Simple      span = nội dung dòng lệnh
//! IfStart     span = phần điều kiện, jump = chỉ số EndIf tương ứng
//! EndIf       jump = chỉ số IfStart tương ứng
//! WhileStart  span = phần điều kiện, jump = chỉ số EndWhile tương ứng
//! EndWhile    jump = chỉ số WhileStart tương ứng
//! ```
//!
//! Nhờ mảng tuyến tính + chỉ số nhảy, interpreter chạy bằng một bộ đếm `pc` (không đệ quy,
//! không cấp phát) và [`MAX_DEPTH`] chặn lồng khối sâu. Mọi trần (`MAX_ITEMS`, `MAX_DEPTH`,
//! `MAX_SCRIPT_BYTES`) vượt ⇒ lỗi có tên, **không** cắt âm thầm.

use crate::error::VsError;
use crate::lexer::{self, Word, Words};
use crate::num::parse_i64;
use crate::vars::Vars;
use crate::{MAX_ITEMS, MAX_SCRIPT_BYTES};

/// Trần số khối `if`/`while` lồng nhau.
pub const MAX_DEPTH: usize = 8;

/// Trần độ dài **một** đường dẫn (khớp `vifast_fs::MAX_PATH = 128`; 127 B + NUL).
pub const MAX_PATH: usize = 127;

/// Trần độ dài đường dẫn của `run` — kernel mang path trong **hai** MR word
/// (`proc_exec::MAX_PATH = 16`); dài hơn là `BadPath` ngay lúc parse, không để kernel cắt.
pub const MAX_RUN_PATH: usize = 16;

/// Loại mục trong chương trình tuyến tính.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ItemKind {
    /// Một dòng lệnh đơn (`echo`/`set`/`ls`/…/`exit`).
    Simple,
    /// Mở `if <cond>`; [`Item::jump`] trỏ [`ItemKind::EndIf`].
    IfStart,
    /// `fi`; [`Item::jump`] trỏ [`ItemKind::IfStart`].
    EndIf,
    /// Mở `while <cond>`; [`Item::jump`] trỏ [`ItemKind::EndWhile`].
    WhileStart,
    /// `done`; [`Item::jump`] trỏ [`ItemKind::WhileStart`].
    EndWhile,
}

/// Một mục: loại + dòng nguồn + span byte + chỉ số nhảy (nghĩa theo loại).
#[derive(Clone, Copy, Debug)]
pub struct Item {
    /// Loại mục.
    pub kind: ItemKind,
    /// Số dòng 1-based trong tệp.
    pub line: u16,
    /// Offset byte bắt đầu span (trong nguồn).
    pub start: u16,
    /// Offset byte kết thúc span (không gồm).
    pub end: u16,
    /// Chỉ số mục đích (xem [`ItemKind`]); `0` với [`ItemKind::Simple`].
    pub jump: u16,
}

impl Item {
    /// Mục rỗng dùng để khởi tạo mảng tĩnh.
    const EMPTY: Self = Self {
        kind: ItemKind::Simple,
        line: 0,
        start: 0,
        end: 0,
        jump: 0,
    };

    /// Độ dài span nguồn.
    pub const fn len(&self) -> usize {
        (self.end - self.start) as usize
    }

    /// `true` ⇔ span rỗng (không xảy ra với mục thật; giữ đủ cặp `len`/`is_empty`).
    pub const fn is_empty(&self) -> bool {
        self.start == self.end
    }

    /// `true` ⇔ mục mở/đóng khối.
    pub const fn is_block(&self) -> bool {
        !matches!(self.kind, ItemKind::Simple)
    }
}

/// Chương trình đã parse: **chỉ** mảng mục tĩnh (không mượn nguồn — nhờ vậy ELF probe đặt
/// được nó trong `.bss` qua `StaticSlot`, không tốn 4 KiB stack của `Tcb.Exec`).
#[derive(Debug)]
pub struct Program {
    items: [Item; MAX_ITEMS],
    len: usize,
}

impl Program {
    /// Chương trình rỗng — khởi tạo `const` cho `static`.
    pub const EMPTY: Self = Self {
        items: [Item::EMPTY; MAX_ITEMS],
        len: 0,
    };

    /// Số mục.
    pub const fn len(&self) -> usize {
        self.len
    }

    /// `true` ⇔ kịch bản không có mục nào (tệp rỗng / chỉ có chú thích).
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Mục thứ `index` (theo thứ tự nguồn).
    pub fn item(&self, index: usize) -> Option<Item> {
        if index < self.len {
            Some(self.items[index])
        } else {
            None
        }
    }

    /// Lát cắt các mục (chỉ `len` phần tử đầu có nghĩa).
    pub fn items(&self) -> &[Item] {
        &self.items[..self.len]
    }

    /// Nội dung nguồn của một mục (span đã lưu lúc parse); `src` là nguồn đã parse.
    pub fn source<'a>(&self, src: &'a [u8], item: &Item) -> &'a [u8] {
        &src[item.start as usize..item.end as usize]
    }
}

/// Parse `src` thành [`Program`] **trên stack** (host test; ELF probe dùng [`parse_into`] với
/// `static`/`StaticSlot`). Lỗi cú pháp/cấu trúc trả [`VsError`] có tên + dòng.
pub fn parse(src: &[u8]) -> Result<Program, VsError> {
    let mut program = Program::EMPTY;
    parse_into(src, &mut program)?;
    Ok(program)
}

/// Parse `src` vào `program` có sẵn (đặt trong `.bss` của ảnh U-mode ⇒ 0 stack cho AST).
pub fn parse_into(src: &[u8], program: &mut Program) -> Result<(), VsError> {
    program.len = 0;
    if src.len() > MAX_SCRIPT_BYTES {
        return Err(VsError::ScriptTooLarge);
    }
    // Ngăn xếp khối đang mở: (chỉ số mục mở, loại) — tối đa MAX_DEPTH.
    let mut stack = [(0usize, ItemKind::Simple); MAX_DEPTH];
    let mut depth = 0usize;

    let mut line_start = 0usize;
    let mut line_no: u16 = 0;
    loop {
        let rest = &src[line_start..];
        let (raw, next) = match rest.iter().position(|&byte| byte == b'\n') {
            Some(position) => (&rest[..position], line_start + position + 1),
            None => (rest, src.len() + 1),
        };
        line_no = line_no.saturating_add(1);
        // Cắt khoảng trắng hai đầu + `\r` cuối dòng (CRLF).
        let mut begin = 0usize;
        let mut end = raw.len();
        while begin < end && (raw[begin] == b' ' || raw[begin] == b'\t') {
            begin += 1;
        }
        while end > begin
            && (raw[end - 1] == b' ' || raw[end - 1] == b'\t' || raw[end - 1] == b'\r')
        {
            end -= 1;
        }
        let line = &raw[begin..end];
        let span_start = (line_start + begin) as u16;
        let span_end = (line_start + end) as u16;
        line_start = next;

        if line.is_empty() || line[0] == b'#' {
            if line_start > src.len() {
                break;
            }
            continue;
        }
        let words = lexer::lex(line, line_no)?;
        // `lex` không trả dòng rỗng; phòng thủ để không index mù.
        let Some(first) = words.get(0) else {
            if line_start > src.len() {
                break;
            }
            continue;
        };
        let keyword = words.text(line, 0).unwrap_or(&[]);
        if first.quoted {
            return Err(VsError::UnknownCommand { line: line_no });
        }
        match keyword {
            b"if" | b"while" => {
                validate_condition(line, &words, line_no)?;
                if depth == MAX_DEPTH {
                    return Err(VsError::NestingTooDeep { line: line_no });
                }
                let kind = if keyword == b"if" {
                    ItemKind::IfStart
                } else {
                    ItemKind::WhileStart
                };
                let index = push_item(
                    program,
                    Item {
                        kind,
                        line: line_no,
                        start: span_start,
                        end: span_end,
                        jump: 0,
                    },
                )?;
                stack[depth] = (index, kind);
                depth += 1;
            }
            b"fi" | b"done" => {
                if words.len() > 1 {
                    return Err(VsError::ExtraArgument { line: line_no });
                }
                if depth == 0 {
                    return Err(if keyword == b"fi" {
                        VsError::UnmatchedFi { line: line_no }
                    } else {
                        VsError::UnmatchedDone { line: line_no }
                    });
                }
                let (open_index, open_kind) = stack[depth - 1];
                depth -= 1;
                let end_kind = if keyword == b"fi" {
                    ItemKind::EndIf
                } else {
                    ItemKind::EndWhile
                };
                let closes_ok = matches!(
                    (open_kind, end_kind),
                    (ItemKind::IfStart, ItemKind::EndIf)
                        | (ItemKind::WhileStart, ItemKind::EndWhile)
                );
                if !closes_ok {
                    return Err(if keyword == b"fi" {
                        VsError::UnmatchedFi { line: line_no }
                    } else {
                        VsError::UnmatchedDone { line: line_no }
                    });
                }
                let index = push_item(
                    program,
                    Item {
                        kind: end_kind,
                        line: line_no,
                        start: span_start,
                        end: span_end,
                        jump: open_index as u16,
                    },
                )?;
                program.items[open_index].jump = index as u16;
            }
            b"echo" | b"set" | b"exit" | b"ls" | b"cat" | b"write" | b"mkdir" | b"rm" | b"run" => {
                validate_simple(keyword, line, &words, line_no)?;
                push_item(
                    program,
                    Item {
                        kind: ItemKind::Simple,
                        line: line_no,
                        start: span_start,
                        end: span_end,
                        jump: 0,
                    },
                )?;
            }
            _ => return Err(VsError::UnknownCommand { line: line_no }),
        }
        if line_start > src.len() {
            break;
        }
    }
    if depth > 0 {
        let (_, kind) = stack[depth - 1];
        let line = program.items[stack[depth - 1].0].line;
        return Err(if kind == ItemKind::IfStart {
            VsError::MissingFi { line }
        } else {
            VsError::MissingDone { line }
        });
    }
    Ok(())
}

/// Thêm một mục; vượt [`MAX_ITEMS`] ⇒ [`VsError::TooManyItems`].
fn push_item(program: &mut Program, item: Item) -> Result<usize, VsError> {
    if program.len == MAX_ITEMS {
        return Err(VsError::TooManyItems { line: item.line });
    }
    let index = program.len;
    program.items[index] = item;
    program.len += 1;
    Ok(index)
}

/// Kiểm điều kiện: đúng 3 word — `$NAME op word`.
fn validate_condition(line: &[u8], words: &Words, line_no: u16) -> Result<(), VsError> {
    if words.len() != 4 {
        return Err(VsError::BadCondition { line: line_no });
    }
    let lhs = words
        .get(1)
        .ok_or(VsError::BadCondition { line: line_no })?;
    let lhs_text = words.text(line, 1).unwrap_or(&[]);
    if lhs.quoted || !lhs_text.starts_with(b"$") {
        return Err(VsError::BadCondition { line: line_no });
    }
    if !Vars::valid_name(&lhs_text[1..]) {
        return Err(VsError::BadVariableName { line: line_no });
    }
    let op = words
        .get(2)
        .ok_or(VsError::BadCondition { line: line_no })?;
    let op_text = words.text(line, 2).unwrap_or(&[]);
    if op.quoted || !is_condition_op(op_text) {
        return Err(VsError::BadCondition { line: line_no });
    }
    let rhs = words
        .get(3)
        .ok_or(VsError::BadCondition { line: line_no })?;
    let rhs_text = words.text(line, 3).unwrap_or(&[]);
    if rhs_text.is_empty() {
        return Err(VsError::BadCondition { line: line_no });
    }
    // Hai vế phải là số với op số; literal (không phải `$…`) sai số ⇒ lỗi **ngay** (đỏ-trước).
    if op_text != b"="
        && op_text != b"!="
        && !rhs.quoted
        && !rhs_text.starts_with(b"$")
        && parse_i64(rhs_text).is_none()
    {
        return Err(VsError::BadNumber { line: line_no });
    }
    Ok(())
}

/// Tập op của điều kiện — **một** nguồn cho parser và interpreter.
pub const fn is_condition_op(op: &[u8]) -> bool {
    matches!(
        op,
        b"=" | b"!=" | b"-eq" | b"-ne" | b"-lt" | b"-le" | b"-gt" | b"-ge"
    )
}

/// Kiểm cú pháp một dòng lệnh đơn (tên lệnh + arity + dạng tham số).
fn validate_simple(
    keyword: &[u8],
    line: &[u8],
    words: &Words,
    line_no: u16,
) -> Result<(), VsError> {
    match keyword {
        b"echo" => Ok(()),
        b"set" => {
            if words.len() < 3 {
                return Err(VsError::MissingArgument { line: line_no });
            }
            if words.len() != 3 && words.len() != 5 {
                return Err(VsError::ExtraArgument { line: line_no });
            }
            let name = words
                .get(1)
                .ok_or(VsError::MissingArgument { line: line_no })?;
            if name.quoted || !Vars::valid_name(words.text(line, 1).unwrap_or(&[])) {
                return Err(VsError::BadVariableName { line: line_no });
            }
            if words.len() == 5 {
                let op_word = words
                    .get(3)
                    .ok_or(VsError::MissingArgument { line: line_no })?;
                let op = words.text(line, 3).unwrap_or(&[]);
                if op_word.quoted || (op != b"+" && op != b"-") {
                    return Err(VsError::BadOperator { line: line_no });
                }
                for index in [2usize, 4usize] {
                    let Some(operand) = words.get(index) else {
                        return Err(VsError::MissingArgument { line: line_no });
                    };
                    let text = words.text(line, index).unwrap_or(&[]);
                    if !operand.quoted && !text.starts_with(b"$") && parse_i64(text).is_none() {
                        return Err(VsError::BadNumber { line: line_no });
                    }
                }
            }
            Ok(())
        }
        b"exit" => {
            if words.len() < 2 {
                return Err(VsError::MissingArgument { line: line_no });
            }
            if words.len() > 2 {
                return Err(VsError::ExtraArgument { line: line_no });
            }
            let text = words.text(line, 1).unwrap_or(&[]);
            let Some(value) = parse_i64(text) else {
                return Err(VsError::BadNumber { line: line_no });
            };
            if !(0..=255).contains(&value) {
                return Err(VsError::ExitOutOfRange { line: line_no });
            }
            Ok(())
        }
        b"ls" | b"cat" | b"mkdir" | b"rm" | b"write" | b"run" => {
            if words.len() < 2 {
                return Err(VsError::MissingArgument { line: line_no });
            }
            let path_word = words
                .get(1)
                .ok_or(VsError::MissingArgument { line: line_no })?;
            if path_word.quoted {
                return Err(VsError::BadPath { line: line_no });
            }
            let path = words.text(line, 1).unwrap_or(&[]);
            let max = if keyword == b"run" {
                MAX_RUN_PATH
            } else {
                MAX_PATH
            };
            if path.is_empty() || path.len() > max || path[0] != b'/' {
                return Err(VsError::BadPath { line: line_no });
            }
            // `write` nhận thêm payload; các lệnh còn lại đúng 2 word.
            if keyword != b"write" && words.len() > 2 {
                return Err(VsError::ExtraArgument { line: line_no });
            }
            if keyword == b"write" && words.get(1).is_none() {
                return Err(VsError::MissingArgument { line: line_no });
            }
            Ok(())
        }
        _ => Err(VsError::UnknownCommand { line: line_no }),
    }
}

/// Word có phải đường dẫn tuyệt đối không (dùng cho test + interp).
pub fn is_absolute_path(text: &[u8]) -> bool {
    !text.is_empty() && text[0] == b'/'
}

/// `true` ⇔ `word` là một word **không** quote bắt đầu bằng `$NAME` hợp lệ.
pub fn is_variable_ref(line: &[u8], word: Word) -> bool {
    !word.quoted && word.start < word.end && line.get(word.start as usize) == Some(&b'$')
}
