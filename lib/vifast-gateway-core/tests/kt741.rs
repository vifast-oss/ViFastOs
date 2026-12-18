// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-741`** — Files có cấu trúc trên `fs.vidl`: `FilesService` gọi đúng 10 method
//! `open`/`read`/`write`/`close`/`mkdir`/`unlink`/`rename`/`readdir`/`stat`/`sync` qua trait
//! [`FsVidl`] và dựng các thao tác File Manager (`list`/`read`/`write` ghi đè/`mkdir`/`rename`/
//! `remove`/`sync`) mà **không** đọc text shell.
//!
//! Backend ở đây là một mô hình FS trong RAM viết đúng hợp đồng dây của `fs.vidl` (fd tĩnh,
//! `readdir` theo slot có ô trống, reply `status | value << 8`). Bản chạy trên **fssrv thật** nằm
//! ở `user/fssrv/tests/kt741_structured.rs`.

use std::collections::{BTreeMap, BTreeSet};

use vifast_gateway_core::fs::{
    check_path, FilesService, FsError, FsKind, FsVidl, ABI_SLOT_EMPTY, KIND_DIR, KIND_FILE,
    MAX_NAME_BYTES, STATUS_END, STATUS_ERR, STATUS_OK,
};

fn ok(value: u32) -> u32 {
    STATUS_OK | (value << 8)
}

fn err(code: u32) -> u32 {
    STATUS_ERR | (code << 8)
}

/// FS trong RAM theo đúng kênh `fs.vidl`: `open` tạo tệp nếu chưa có (O_CREAT), `readdir` theo
/// slot (ô trống ⇒ `OK | 0`, hết ⇒ `END`), `stat` ghi `[size u64, ino u64]` LE.
struct MemFs {
    files: BTreeMap<String, Vec<u8>>,
    dirs: BTreeSet<String>,
    fds: Vec<Option<(String, bool)>>,
    syncs: u32,
}

impl MemFs {
    fn new() -> Self {
        let mut dirs = BTreeSet::new();
        dirs.insert(String::from("/"));
        Self {
            files: BTreeMap::new(),
            dirs,
            fds: Vec::new(),
            syncs: 0,
        }
    }

    fn parent(path: &str) -> String {
        match path.rfind('/') {
            Some(0) | None => String::from("/"),
            Some(i) => String::from(&path[..i]),
        }
    }

    fn name(path: &str) -> &str {
        match path.rfind('/') {
            Some(i) => &path[i + 1..],
            None => path,
        }
    }

    fn alloc(&mut self, path: &str, dir: bool) -> u32 {
        for (i, slot) in self.fds.iter_mut().enumerate() {
            if slot.is_none() {
                *slot = Some((String::from(path), dir));
                return (i + 1) as u32;
            }
        }
        self.fds.push(Some((String::from(path), dir)));
        self.fds.len() as u32
    }

    fn slot(&self, fd: u32) -> Option<(String, bool)> {
        if fd == 0 {
            return None;
        }
        self.fds.get(fd as usize - 1).and_then(|s| s.clone())
    }

    fn entries_of(&self, dir: &str) -> Vec<(String, bool)> {
        let mut out: Vec<(String, bool)> = Vec::new();
        let prefix = if dir == "/" {
            String::from("/")
        } else {
            format!("{dir}/")
        };
        for path in self.dirs.iter() {
            if path != "/" && path.starts_with(&prefix) && !path[prefix.len()..].contains('/') {
                out.push((String::from(path), true));
            }
        }
        for path in self.files.keys() {
            if path.starts_with(&prefix) && !path[prefix.len()..].contains('/') {
                out.push((String::from(path), false));
            }
        }
        out.sort();
        out
    }

    fn exists(&self, path: &str) -> bool {
        self.files.contains_key(path) || self.dirs.contains(path)
    }
}

impl FsVidl for MemFs {
    fn open(&mut self, path: &[u8]) -> u32 {
        let Ok(path) = core::str::from_utf8(path) else {
            return err(5);
        };
        let path = String::from(path);
        let dir = self.dirs.contains(&path);
        if !dir && !self.files.contains_key(&path) {
            if !self.exists(&MemFs::parent(&path)) {
                return err(ABI_SLOT_EMPTY);
            }
            self.files.insert(path.clone(), Vec::new());
        }
        ok(self.alloc(&path, dir))
    }

    fn read(&mut self, fd: u32, off: u64, buf: &mut [u8]) -> u32 {
        let Some((path, dir)) = self.slot(fd) else {
            return err(1);
        };
        if dir {
            return err(2);
        }
        let Some(data) = self.files.get(&path) else {
            return err(1);
        };
        let off = off as usize;
        if off >= data.len() {
            return ok(0);
        }
        let n = core::cmp::min(buf.len(), data.len() - off);
        buf[..n].copy_from_slice(&data[off..off + n]);
        ok(n as u32)
    }

    fn write(&mut self, fd: u32, off: u64, data: &[u8]) -> u32 {
        let Some((path, dir)) = self.slot(fd) else {
            return err(1);
        };
        if dir {
            return err(2);
        }
        let Some(file) = self.files.get_mut(&path) else {
            return err(1);
        };
        let off = off as usize;
        if file.len() < off + data.len() {
            file.resize(off + data.len(), 0);
        }
        file[off..off + data.len()].copy_from_slice(data);
        ok(data.len() as u32)
    }

    fn close(&mut self, fd: u32) -> u32 {
        if fd == 0 || fd as usize > self.fds.len() {
            return err(1);
        }
        self.fds[fd as usize - 1] = None;
        ok(0)
    }

    fn mkdir(&mut self, path: &[u8]) -> u32 {
        let Ok(path) = core::str::from_utf8(path) else {
            return err(5);
        };
        let path = String::from(path);
        if self.dirs.contains(&path) {
            return ok(0);
        }
        if self.files.contains_key(&path) {
            return err(7);
        }
        if !self.exists(&MemFs::parent(&path)) {
            return err(ABI_SLOT_EMPTY);
        }
        self.dirs.insert(path);
        ok(0)
    }

    fn unlink(&mut self, path: &[u8]) -> u32 {
        let Ok(path) = core::str::from_utf8(path) else {
            return err(5);
        };
        if self.files.remove(path).is_some() {
            return ok(0);
        }
        if self.dirs.contains(path) {
            if path == "/" || !self.entries_of(path).is_empty() {
                return err(14);
            }
            self.dirs.remove(path);
            return ok(0);
        }
        err(ABI_SLOT_EMPTY)
    }

    fn rename(&mut self, from: &[u8], to: &[u8]) -> u32 {
        let (Ok(from), Ok(to)) = (core::str::from_utf8(from), core::str::from_utf8(to)) else {
            return err(5);
        };
        let (from, to) = (String::from(from), String::from(to));
        let Some(data) = self.files.remove(&from) else {
            return err(ABI_SLOT_EMPTY);
        };
        if self.exists(&to) {
            self.files.insert(from, data);
            return err(7);
        }
        self.files.insert(to, data);
        ok(0)
    }

    fn readdir(&mut self, fd: u32, index: u32, name: &mut [u8]) -> u32 {
        let Some((path, dir)) = self.slot(fd) else {
            return err(1);
        };
        if !dir {
            return err(2);
        }
        let entries = self.entries_of(&path);
        if index as usize >= entries.len() {
            return STATUS_END;
        }
        let base = MemFs::name(&entries[index as usize].0);
        if base.len() > name.len() || base.len() > MAX_NAME_BYTES {
            return err(5);
        }
        name[..base.len()].copy_from_slice(base.as_bytes());
        ok(base.len() as u32)
    }

    fn stat(&mut self, fd: u32, info: &mut [u8; 16]) -> u32 {
        let Some((path, dir)) = self.slot(fd) else {
            return err(1);
        };
        let size = if dir {
            0
        } else {
            self.files.get(&path).map(Vec::len).unwrap_or(0) as u64
        };
        info[..8].copy_from_slice(&size.to_le_bytes());
        info[8..16].copy_from_slice(&(fd as u64).to_le_bytes());
        ok(if dir { KIND_DIR } else { KIND_FILE })
    }

    fn sync(&mut self, fd: u32) -> u32 {
        if self.slot(fd).is_none() {
            return err(1);
        }
        self.syncs = self.syncs.saturating_add(1);
        ok(0)
    }
}

fn labels(entries: &[vifast_gateway_core::fs::FsEntry]) -> Vec<(String, FsKind, u64)> {
    entries
        .iter()
        .map(|e| (e.name.clone(), e.kind, e.size))
        .collect()
}

/// (1) Đủ vòng File Manager qua fs.vidl: ghi/đọc, ghi đè ngắn hơn (truncate bằng unlink+open),
/// mkdir, list kèm kind/size/path, rename, remove, sync. Kiểu cũ (text shell) không có API này ⇒ ĐỎ.
#[test]
fn files_service_roundtrip_qua_muoi_method_fs_vidl() {
    let mut svc = FilesService::new(MemFs::new());
    assert_eq!(svc.write_file("/a.txt", b"hello", true).unwrap(), 5);
    // Cha chưa có ⇒ `open` của fs.vidl trả SlotEmpty; service không tự bịa thư mục.
    assert_eq!(
        svc.write_file("/sub/b.txt", b"world", false),
        Err(FsError::Abi(ABI_SLOT_EMPTY))
    );
    svc.mkdir("/sub").unwrap();
    assert_eq!(svc.write_file("/sub/b.txt", b"world", true).unwrap(), 5);

    let root = svc.list_dir("/").unwrap();
    assert_eq!(
        labels(&root),
        vec![
            (String::from("a.txt"), FsKind::File, 5),
            (String::from("sub"), FsKind::Dir, 0)
        ],
        "list phải trả tên + kind + size thật từ stat: {root:?}"
    );
    assert_eq!(root[0].path, "/a.txt");
    assert_eq!(root[0].kind.ui_char(), 'f');
    assert_eq!(root[1].kind.ui_char(), 'd');
    assert_eq!(svc.read_file("/a.txt", 1024).unwrap(), b"hello");
    assert_eq!(
        labels(&svc.list_dir("/sub").unwrap()),
        vec![(String::from("b.txt"), FsKind::File, 5)]
    );

    // Ghi đè ngắn hơn phải cắt đuôi (fs.vidl `write` không truncate ⇒ service unlink + open).
    assert_eq!(svc.write_file("/a.txt", b"hi", true).unwrap(), 2);
    assert_eq!(svc.read_file("/a.txt", 1024).unwrap(), b"hi");
    let root = svc.list_dir("/").unwrap();
    assert_eq!(root[0].size, 2, "size sau ghi đè phải là 2: {root:?}");

    svc.rename("/a.txt", "/c.txt").unwrap();
    assert_eq!(
        svc.read_file("/a.txt", 1024),
        Err(FsError::Abi(ABI_SLOT_EMPTY))
    );
    assert_eq!(svc.read_file("/c.txt", 1024).unwrap(), b"hi");
    svc.remove("/sub/b.txt").unwrap();
    assert!(svc.list_dir("/sub").unwrap().is_empty());
    svc.sync_all().unwrap();
    assert!(
        svc.backend().syncs >= 3,
        "write(sync) + write(sync) + sync_all phải gọi sync(fd): {}",
        svc.backend().syncs
    );
}

/// (2) Đọc tệp không tồn tại **không** được tạo tệp rỗng (fs.vidl `open` = O_CREAT) và đường dẫn
/// quá 24 byte (bytes24 của fs.vidl) phải bị từ chối **trước khi** chạm fssrv (fail-closed).
#[test]
fn doc_thieu_khong_tao_tep_va_gioi_han_duong_dan_fail_closed() {
    let mut svc = FilesService::new(MemFs::new());
    assert_eq!(
        svc.read_file("/khong-co.txt", 1024),
        Err(FsError::Abi(ABI_SLOT_EMPTY))
    );
    assert!(
        svc.backend().files.is_empty(),
        "đọc tệp thiếu không được để lại tệp rỗng: {:?}",
        svc.backend().files.keys().collect::<Vec<_>>()
    );

    // fs.vidl `open`/`mkdir`/`unlink` mang đường dẫn nội tuyến `bytes24` ⇒ tối đa 24 byte.
    let long = "/duong-dan-rat-dai-vuot-hai-bon-byte.txt";
    assert!(long.len() > 24);
    assert_eq!(svc.write_file(long, b"x", true), Err(FsError::PathTooLong));
    assert_eq!(svc.read_file(long, 1024), Err(FsError::PathTooLong));
    assert_eq!(svc.mkdir(long), Err(FsError::PathTooLong));
    assert_eq!(svc.remove(long), Err(FsError::PathTooLong));
    // Đường dẫn tương đối/`..`/rỗng bị từ chối trước fssrv.
    assert_eq!(svc.read_file("/a/../b", 1024), Err(FsError::BadPath));
    assert_eq!(svc.read_file("a.txt", 1024), Err(FsError::BadPath));
    assert_eq!(svc.read_file("/", 1024), Err(FsError::BadPath));
    assert_eq!(svc.mkdir("sub"), Err(FsError::BadPath));
    assert_eq!(svc.remove("/a//b"), Err(FsError::BadPath));
    assert_eq!(svc.rename("/a", "/b/"), Err(FsError::BadPath));
    assert_eq!(check_path("/", true), Ok(()));
    assert_eq!(check_path("/", false), Err(FsError::BadPath));
    assert_eq!(check_path("/ok.txt", false), Ok(()));
    // Các lời gọi sai không chạm backend (0 fd đang mở, 0 sync, 0 tệp được tạo).
    assert!(svc.backend().fds.iter().all(Option::is_none));
    assert_eq!(svc.backend().syncs, 0);
    assert!(svc.backend().files.is_empty());
}

/// **`KT-842`** — `read_file_into` đọc vào buffer người gọi cấp (0 cấp phát): đúng byte, tệp
/// lớn hơn buffer ⇒ `TooLarge` (không cắt ngầm), tệp rỗng ⇒ 0, tệp thiếu ⇒ SlotEmpty, thư mục
/// ⇒ WrongObjectType.
#[test]
fn kt842_read_file_into_caller_buffer() {
    let mut svc = FilesService::new(MemFs::new());
    assert_eq!(svc.write_file("/a.txt", b"hello", true).unwrap(), 5);
    let mut buf = [0u8; 8];
    assert_eq!(svc.read_file_into("/a.txt", &mut buf), Ok(5));
    assert_eq!(&buf[..5], b"hello");
    let mut small = [0u8; 4];
    assert_eq!(
        svc.read_file_into("/a.txt", &mut small),
        Err(FsError::TooLarge)
    );
    assert_eq!(svc.write_file("/empty.txt", b"", true).unwrap(), 0);
    assert_eq!(svc.read_file_into("/empty.txt", &mut buf), Ok(0));
    assert_eq!(
        svc.read_file_into("/missing.txt", &mut buf),
        Err(FsError::Abi(ABI_SLOT_EMPTY))
    );
    svc.mkdir("/d").unwrap();
    assert_eq!(svc.read_file_into("/d", &mut buf), Err(FsError::Abi(2)));
}
