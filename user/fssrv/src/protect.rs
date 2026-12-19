// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-866`** (`D-10`) — rule bảo vệ `/audit.log` ở `fssrv` (không sửa `spec/protocols/fs.vidl`).
//!
//! Audit bền (`VFAU` + hash-chain `KT-847`) là bằng chứng chống sửa của gateway. Lớp Files UI đã
//! ẩn/chặn `/audit.log`, nhưng shell/FS client vẫn có thể gọi thẳng `unlink`/`rename`/ghi đè.
//! Một nguồn rule ở đây cho cả hai đường:
//! * `fs.vidl` (`FsServer`): chặn `unlink`/`rename`/`link`/`mkdir` trên `/audit.log`; `write`
//!   **chỉ append tại EOF** (audit service có đường append, không có đường ghi đè/ghi giữa);
//! * legacy `OP_*` của shell (`fs_qemu`): chặn **mọi** đột biến `/audit.log` (chỉ còn đường
//!   append của audit service qua `fs.vidl`).
//!
//! `fs.vidl` không có method/extension nào cho quyền riêng — vì vậy đây là rule theo **inode**
//! (`/audit.log` và hard-link alias của nó) + theo đường dẫn, không dựa vào badge (badge hiện
//! là `0` cho mọi client). Không tuyên bố chống host root hay ghi audit giả qua `fs.vidl`.

/// Đường dẫn audit bền trong FS guest (`bytes24` của `fs.vidl` v1; khớp `uigw::AUDIT_LOG_PATH`).
pub const AUDIT_LOG_PATH: &[u8] = b"/audit.log";

/// `path` có đúng là `/audit.log` không.
pub fn is_audit_path(path: &[u8]) -> bool {
    path == AUDIT_LOG_PATH
}

/// `D-10` — chặn `unlink` trên `/audit.log` (không có đường xoá im lặng).
pub fn deny_unlink(path: &[u8]) -> bool {
    is_audit_path(path)
}

/// `D-10` — chặn `rename`/`mv` khi nguồn hoặc đích là `/audit.log`.
pub fn deny_rename(old: &[u8], new: &[u8]) -> bool {
    is_audit_path(old) || is_audit_path(new)
}

/// `D-10` — chặn `link`/`ln` khi nguồn hoặc đích là `/audit.log` (không tạo alias mới).
pub fn deny_link(target: &[u8], new_path: &[u8]) -> bool {
    is_audit_path(target) || is_audit_path(new_path)
}

/// `D-10` — chặn `mkdir` lên `/audit.log` (không để chiếm đường dẫn làm hỏng sink audit).
pub fn deny_mkdir(path: &[u8]) -> bool {
    is_audit_path(path)
}

/// `D-10` — `write` lên audit chỉ được **append tại EOF** (`offset == size`); ghi đè/ghi giữa
/// (kể cả truncate) bị từ chối.
pub const fn deny_write_at(is_audit: bool, offset: u64, size: u64) -> bool {
    is_audit && offset != size
}

/// `D-10` — legacy shell không được truncate audit (mọi truncate đều bị từ chối).
pub const fn deny_truncate(is_audit: bool) -> bool {
    is_audit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chi_dung_duong_dan_audit_bi_chan() {
        assert!(is_audit_path(b"/audit.log"));
        assert!(!is_audit_path(b"/audit.log.bak"));
        assert!(!is_audit_path(b"/x/audit.log"));
        assert!(deny_unlink(b"/audit.log"));
        assert!(!deny_unlink(b"/hello.txt"));
        assert!(deny_rename(b"/audit.log", b"/x"));
        assert!(deny_rename(b"/x", b"/audit.log"));
        assert!(!deny_rename(b"/a", b"/b"));
        assert!(deny_link(b"/audit.log", b"/x"));
        assert!(deny_link(b"/x", b"/audit.log"));
        assert!(!deny_link(b"/a", b"/b"));
        assert!(deny_mkdir(b"/audit.log"));
        assert!(!deny_mkdir(b"/d"));
    }

    #[test]
    fn write_audit_chi_append_tai_eof() {
        assert!(
            !deny_write_at(true, 0, 0),
            "offset 0 = EOF của tệp rỗng ⇒ cho"
        );
        assert!(deny_write_at(true, 0, 10), "ghi đè từ đầu ⇒ chặn");
        assert!(deny_write_at(true, 5, 10), "ghi giữa ⇒ chặn");
        assert!(deny_write_at(true, 11, 10), "vượt EOF ⇒ chặn");
        assert!(!deny_write_at(true, 10, 10), "append tại EOF ⇒ cho");
        assert!(!deny_write_at(false, 0, 10), "tệp thường ⇒ cho");
        assert!(deny_truncate(true));
        assert!(!deny_truncate(false));
    }
}
