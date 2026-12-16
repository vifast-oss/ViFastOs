// SPDX-License-Identifier: MIT OR Apache-2.0
//! `shell_fsbridge.rs` — **KT-741** (`DM-16`): forwarder dòng `#fs…` của shell tới
//! `fsbridge` (ô gốc **58**, khuôn A1 — kernel copy từ ô 9 của `fsbridge`; hằng nội bộ ảnh,
//! không phải ABI boot, không thêm hàng `ep`/`spec/`).
//!
//! Dòng bắt đầu `#fs` (từ hub qua serial: `#fsreq …`, `#fsdata <hex>`, `#fsend`) được
//! **chuyển nguyên văn** tới `fsbridge` bằng `Call` chặn: chunk 24 B/message, nhãn `0x7F1`,
//! `mr3 = len | flags << 8` (bit 0 = LAST — hết dòng). Shell **không** tự thi hành #fsreq
//! bằng đường FS cũ (đường đó lossy qua `u1b_std::fs::Fs`) và không in gì khi chuyển thành
//! công (reply text của fsbridge đi qua `term.put` thẳng ra console). `fsbridge` vắng
//! (ô 58 rỗng ⇒ `Call` lỗi ngay) ⇒ in `# fsreply err=NoService` + `# fsend` đúng khuôn
//! reply để host không chờ vô hạn.

#![allow(unused_imports)] // glob lấy helper/cfg từ tệp cha.

use vifast_user_abi::{call, info};

use super::*;

/// Ô cap `Endpoint` `fsbridge` trong **cnode gốc** (`proc_fsbridge::FSBRIDGE_EP_SHELL_SLOT` = 58).
const FSBRIDGE_EP: u64 = 58;
/// Nhãn IPC shell → fsbridge (khớp `fsbridge_qemu::LABEL_REQ`).
const LABEL_REQ: u32 = 0x7F1;
/// Bit `LAST` trong `flags` của chunk cuối.
const FLAG_LAST: u64 = 1;

/// Trả `true` ⇔ dòng đã được forwarder xử lý (kể cả khi fsbridge vắng — đã in NoService).
/// Dòng không bắt đầu `#fs` ⇒ `false`, `run_line` đi đường cũ nguyên văn.
pub(super) fn fsbridge_dispatch(line: &[u8]) -> bool {
    if !starts_with(line, b"#fs") {
        return false;
    }
    let mut at = 0usize;
    loop {
        let take = (line.len() - at).min(24);
        let last = at + take >= line.len();
        let mut words = [0u64; 3];
        for (wi, w) in words.iter_mut().enumerate() {
            let mut word = [0u8; 8];
            let base = at + wi * 8;
            if base < at + take {
                let n = (at + take - base).min(8);
                word[..n].copy_from_slice(&line[base..base + n]);
            }
            *w = u64::from_le_bytes(word);
        }
        let flags = if last { FLAG_LAST } else { 0 };
        let mr = [words[0], words[1], words[2], take as u64 | (flags << 8)];
        let r = call(FSBRIDGE_EP, info(LABEL_REQ, 0, false, 4), mr);
        if r[0] != 0 || r[3] != 0 {
            put(b"# fsreply err=NoService\n# fsend\n");
            return true;
        }
        at += take;
        if last {
            return true;
        }
    }
}
