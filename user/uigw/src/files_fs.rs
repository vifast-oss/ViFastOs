// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-835`** — Files thật trên `fs.vidl` cho `product-desktop`.
//!
//! `DesktopBackend` giữ một [`DesktopFs`] trừu tượng để UI/host test không phụ thuộc
//! `vifast-idl`/`vifast-rt`; `termsrv` cắm [`ServiceDesktopFs<GuestFs>`] (client `fs.vidl` thật)
//! khi ảnh có `fssrv`. Không có backend ⇒ `DesktopBackend` vẫn dùng fixture cũ cho host test.
//!
//! `ServiceDesktopFs` gọi lại `vifast_gateway_core::FilesService` (đã kiểm path, open-exists,
//! giới hạn `max_bytes`, remove, sync). `/audit.log` (KT-742) bị ẩn khỏi panel và từ chối xoá.

use alloc::string::String;
use alloc::vec::Vec;

use vifast_gateway_core::fs::MAX_PATH_BYTES;
use vifast_gateway_core::{FilesService, FsError, FsKind, FsVidl};

/// Trần nội dung đọc vào node Preview/Value khi `open` — nhỏ để giữ heap 64 KiB.
pub const PREVIEW_MAX: usize = 256;

/// Một mục tệp thật ở gốc `/` để `DesktopBackend` dựng node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileItem {
    pub name: String,
    pub size: u64,
}

/// Trừu tượng tối thiểu của Files thật mà backend UI cần.
pub trait DesktopFs {
    fn list_root(&mut self) -> Result<Vec<FileItem>, FsError>;
    fn read_preview(&mut self, name: &str, max_bytes: usize) -> Result<Vec<u8>, FsError>;
    fn remove_file(&mut self, name: &str) -> Result<(), FsError>;
}

/// `DesktopFs` dựng trên `FilesService<F>` (F = `GuestFs` trong `termsrv`, hoặc mock host).
pub struct ServiceDesktopFs<F: FsVidl> {
    files: FilesService<F>,
}

impl<F: FsVidl> ServiceDesktopFs<F> {
    pub fn new(fs: F) -> Self {
        Self {
            files: FilesService::new(fs),
        }
    }

    fn path_of(name: &str) -> Result<String, FsError> {
        let bytes = name.as_bytes();
        if bytes.is_empty() || bytes.len() + 1 > MAX_PATH_BYTES {
            return Err(FsError::PathTooLong);
        }
        if name.contains('/') || name == "." || name == ".." {
            return Err(FsError::BadPath);
        }
        let mut path = String::with_capacity(bytes.len() + 1);
        path.push('/');
        path.push_str(name);
        Ok(path)
    }
}

impl<F: FsVidl> DesktopFs for ServiceDesktopFs<F> {
    fn list_root(&mut self) -> Result<Vec<FileItem>, FsError> {
        let entries = self.files.list_dir("/")?;
        let mut out = Vec::new();
        for entry in entries {
            // chỉ tệp thường; thư mục/khóa ẩn ở phiên bản Files này
            if entry.kind != FsKind::File {
                continue;
            }
            // `/audit.log` là kênh hệ thống của Policy (KT-742): không hiện lên panel.
            if entry.name == "." || entry.name == ".." || entry.name == "audit.log" {
                continue;
            }
            // Tên không vừa `bytes24` của fs.vidl v1 thì không thể open/delete an toàn.
            if entry.name.is_empty() || entry.name.len() + 1 > MAX_PATH_BYTES {
                continue;
            }
            out.push(FileItem {
                name: entry.name,
                size: entry.size,
            });
        }
        out.sort_unstable_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()));
        Ok(out)
    }

    fn read_preview(&mut self, name: &str, max_bytes: usize) -> Result<Vec<u8>, FsError> {
        if name == "audit.log" {
            return Err(FsError::BadPath);
        }
        let path = Self::path_of(name)?;
        // KT-835 review: tệp > 256 B vẫn mở được — chỉ đọc prefix (không Err(TooLarge)).
        self.files.read_prefix(&path, max_bytes)
    }

    fn remove_file(&mut self, name: &str) -> Result<(), FsError> {
        if name == "audit.log" {
            return Err(FsError::BadPath);
        }
        let path = Self::path_of(name)?;
        self.files.remove(&path)?;
        // `unlink` xong phải `sync` để fs_qemu ghi xuống đĩa trước khi báo thành công.
        self.files.sync_all()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use alloc::vec::Vec;
    use vifast_gateway_core::fs::{KIND_DIR, KIND_FILE, STATUS_END, STATUS_OK};

    struct MockFs {
        entries: Vec<(String, Vec<u8>, u32)>,
    }

    impl MockFs {
        fn new() -> Self {
            Self {
                entries: vec![
                    (
                        String::from("notes.txt"),
                        b"notes".to_vec(),
                        KIND_FILE,
                    ),
                    (
                        String::from("audit.log"),
                        b"secret".to_vec(),
                        KIND_FILE,
                    ),
                    (
                        String::from("hello.txt"),
                        b"hello".to_vec(),
                        KIND_FILE,
                    ),
                    (String::from("dir"), Vec::new(), KIND_DIR),
                ],
            }
        }

        fn fd_of(&self, path: &[u8]) -> Option<u32> {
            if path == b"/" {
                return Some(1);
            }
            let name = path.strip_prefix(b"/")?;
            self.entries
                .iter()
                .position(|(n, _, _)| n.as_bytes() == name)
                .map(|index| index as u32 + 2)
        }
    }

    impl FsVidl for MockFs {
        fn open(&mut self, path: &[u8]) -> u32 {
            match self.fd_of(path) {
                Some(fd) => STATUS_OK | (fd << 8),
                None => STATUS_END,
            }
        }

        fn read(&mut self, fd: u32, off: u64, buf: &mut [u8]) -> u32 {
            if fd < 2 {
                return STATUS_END;
            }
            let Some((_, data, _)) = self.entries.get((fd - 2) as usize) else {
                return STATUS_END;
            };
            let start = (off as usize).min(data.len());
            let n = (data.len() - start).min(buf.len());
            buf[..n].copy_from_slice(&data[start..start + n]);
            STATUS_OK | ((n as u32) << 8)
        }

        fn write(&mut self, _fd: u32, _off: u64, _buf: &[u8]) -> u32 {
            STATUS_OK
        }

        fn close(&mut self, _fd: u32) -> u32 {
            STATUS_OK
        }

        fn mkdir(&mut self, _path: &[u8]) -> u32 {
            STATUS_END
        }

        fn unlink(&mut self, path: &[u8]) -> u32 {
            let Some(name) = path.strip_prefix(b"/") else {
                return STATUS_END;
            };
            match self
                .entries
                .iter()
                .position(|(n, _, _)| n.as_bytes() == name)
            {
                Some(index) => {
                    self.entries.remove(index);
                    STATUS_OK
                }
                None => STATUS_END,
            }
        }

        fn rename(&mut self, _from: &[u8], _to: &[u8]) -> u32 {
            STATUS_END
        }

        fn readdir(&mut self, fd: u32, index: u32, name: &mut [u8]) -> u32 {
            if fd != 1 {
                return STATUS_END;
            }
            let Some((entry_name, _, _)) = self.entries.get(index as usize) else {
                return STATUS_END;
            };
            let bytes = entry_name.as_bytes();
            let n = bytes.len().min(name.len());
            name[..n].copy_from_slice(&bytes[..n]);
            STATUS_OK | ((n as u32) << 8)
        }

        fn stat(&mut self, fd: u32, info: &mut [u8; 16]) -> u32 {
            if fd == 1 {
                return STATUS_OK | (KIND_DIR << 8);
            }
            let Some((_, data, kind)) = self.entries.get((fd - 2) as usize) else {
                return STATUS_END;
            };
            info[..8].copy_from_slice(&(data.len() as u64).to_le_bytes());
            info[8..16].copy_from_slice(&(u64::from(fd)).to_le_bytes());
            STATUS_OK | (kind << 8)
        }

        fn sync(&mut self, _fd: u32) -> u32 {
            STATUS_OK
        }
    }

    #[test]
    fn list_root_hides_system_and_oversized_entries() {
        let mut files = ServiceDesktopFs::new(MockFs::new());
        let items = files.list_root().unwrap();
        let names: Vec<&str> = items.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, vec!["hello.txt", "notes.txt"]);
    }

    #[test]
    fn preview_reads_real_content() {
        let mut files = ServiceDesktopFs::new(MockFs::new());
        assert_eq!(
            files.read_preview("hello.txt", 256).unwrap(),
            b"hello".to_vec()
        );
        assert_eq!(
            files.read_preview("notes.txt", 256).unwrap(),
            b"notes".to_vec()
        );
    }

    #[test]
    fn preview_truncates_large_file() {
        let mut mock = MockFs::new();
        mock.entries.push((
            String::from("big.txt"),
            vec![b'x'; 300],
            KIND_FILE,
        ));
        let mut files = ServiceDesktopFs::new(mock);
        let data = files.read_preview("big.txt", 256).unwrap();
        assert_eq!(data.len(), 256);
        assert!(data.iter().all(|b| *b == b'x'));
        assert!(files.read_preview("audit.log", 256).is_err());
    }

    #[test]
    fn remove_unlinks_real_file_and_protects_audit_log() {
        let mut files = ServiceDesktopFs::new(MockFs::new());
        assert!(files.remove_file("audit.log").is_err());
        files.remove_file("notes.txt").unwrap();
        let items = files.list_root().unwrap();
        let names: Vec<&str> = items.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, vec!["hello.txt"]);
    }
}
