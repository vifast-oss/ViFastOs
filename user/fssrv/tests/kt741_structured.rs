// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-741`** — `FilesService` (Files semantic) chạy trên **fssrv thật** qua **đúng byte dây
//! `fs.vidl`**: client encode `vifast_idl::fs::encode_*`, gọi `vifast_fssrv::wire::handle`, decode
//! reply `decode_*_reply`. Máy trạng thái File Manager nằm ở `vifast_gateway_core::fs` (cùng một
//! nguồn, dev-dependency host — không chép bản thứ hai, ảnh U-mode không link).
//!
//! Chứng minh phần host của đường "Files có cấu trúc": `open`/`read`/`write`/`close`/`mkdir`/
//! `unlink`/`rename`/`readdir`/`stat`/`sync` đủ cho list/read/save (ghi đè cắt đuôi)/new folder/
//! rename/delete + bền qua mount lại, kể cả ca âm fail-closed (đọc tệp thiếu không tạo tệp rỗng,
//! đường dẫn > 24 byte bị chặn trước khi chạm fssrv).

use vifast_fssrv::disk::{MemDisk, SectorDisk};
use vifast_fssrv::server::FsServer;
use vifast_fssrv::{wire, BlockDev};
use vifast_gateway_core::fs::{
    FilesService, FsEntry, FsError, FsKind, FsVidl, ABI_SLOT_EMPTY, MAX_NAME_BYTES,
};
use vifast_idl::fs;

type RamDev<'a> = SectorDisk<MemDisk<'a>>;
type RamSvc<'a> = FilesService<WireFs<RamDev<'a>>>;

/// Client `fs.vidl` thật trên byte dây: 10 method → `encode_*` → `wire::handle` → `decode_*_reply`.
struct WireFs<D: BlockDev> {
    server: FsServer<D>,
    caller: u64,
}

impl<D: BlockDev> WireFs<D> {
    fn call(&mut self, info: u64, mr: &[u64; 4], cap: Option<&mut [u8]>) -> (u32, u8, [u64; 4]) {
        let label = (info & u64::from(fs::LABEL_MASK)) as u32;
        let length = ((info >> fs::INFO_LENGTH_SHIFT) & 0xff) as u8;
        let (rinfo, rmr) = wire::handle(&mut self.server, self.caller, label, length, mr, cap);
        let rlabel = (rinfo & u64::from(fs::LABEL_MASK)) as u32;
        let rlen = ((rinfo >> fs::INFO_LENGTH_SHIFT) & 0xff) as u8;
        (rlabel, rlen, rmr)
    }

    fn inline(path: &[u8]) -> ([u8; 24], u32) {
        let mut inline = [0u8; 24];
        let len = path.len().min(24);
        inline[..len].copy_from_slice(&path[..len]);
        (inline, len as u32)
    }
}

impl<D: BlockDev> FsVidl for WireFs<D> {
    fn open(&mut self, path: &[u8]) -> u32 {
        let (inline, len) = Self::inline(path);
        let (info, mr) = fs::encode_open(inline, len);
        let (label, length, rmr) = self.call(info, &mr, None);
        fs::decode_open_reply(label, length, &rmr).unwrap_or(u32::MAX)
    }

    fn read(&mut self, fd: u32, off: u64, buf: &mut [u8]) -> u32 {
        let (info, mr) = fs::encode_read(fd, off, buf.len() as u32);
        let (label, length, rmr) = self.call(info, &mr, Some(buf));
        fs::decode_read_reply(label, length, &rmr).unwrap_or(u32::MAX)
    }

    fn write(&mut self, fd: u32, off: u64, data: &[u8]) -> u32 {
        let (info, mr) = fs::encode_write(fd, off, data.len() as u32);
        let mut cap = data.to_vec();
        let (label, length, rmr) = self.call(info, &mr, Some(&mut cap));
        fs::decode_write_reply(label, length, &rmr).unwrap_or(u32::MAX)
    }

    fn close(&mut self, fd: u32) -> u32 {
        let (info, mr) = fs::encode_close(fd);
        let (label, length, rmr) = self.call(info, &mr, None);
        fs::decode_close_reply(label, length, &rmr).unwrap_or(u32::MAX)
    }

    fn mkdir(&mut self, path: &[u8]) -> u32 {
        let (inline, len) = Self::inline(path);
        let (info, mr) = fs::encode_mkdir(inline, len);
        let (label, length, rmr) = self.call(info, &mr, None);
        fs::decode_mkdir_reply(label, length, &rmr).unwrap_or(u32::MAX)
    }

    fn unlink(&mut self, path: &[u8]) -> u32 {
        let (inline, len) = Self::inline(path);
        let (info, mr) = fs::encode_unlink(inline, len);
        let (label, length, rmr) = self.call(info, &mr, None);
        fs::decode_unlink_reply(label, length, &rmr).unwrap_or(u32::MAX)
    }

    fn rename(&mut self, from: &[u8], to: &[u8]) -> u32 {
        let (info, mr) =
            fs::encode_rename(0, from.len() as u32, from.len() as u32, to.len() as u32);
        let mut paths = Vec::with_capacity(from.len() + to.len());
        paths.extend_from_slice(from);
        paths.extend_from_slice(to);
        let (label, length, rmr) = self.call(info, &mr, Some(&mut paths));
        fs::decode_rename_reply(label, length, &rmr).unwrap_or(u32::MAX)
    }

    fn readdir(&mut self, fd: u32, index: u32, name: &mut [u8]) -> u32 {
        let (info, mr) = fs::encode_readdir(fd, index);
        let mut names = [0u8; MAX_NAME_BYTES];
        let (label, length, rmr) = self.call(info, &mr, Some(&mut names));
        let reply = fs::decode_readdir_reply(label, length, &rmr).unwrap_or(u32::MAX);
        if reply & 0xff == 0 {
            let len = (reply >> 8) as usize;
            if len <= names.len() && len <= name.len() {
                name[..len].copy_from_slice(&names[..len]);
            }
        }
        reply
    }

    fn stat(&mut self, fd: u32, info: &mut [u8; 16]) -> u32 {
        let (rinfo, mr) = fs::encode_stat(fd);
        let (label, length, rmr) = self.call(rinfo, &mr, Some(&mut info[..]));
        fs::decode_stat_reply(label, length, &rmr).unwrap_or(u32::MAX)
    }

    fn sync(&mut self, fd: u32) -> u32 {
        let (info, mr) = fs::encode_sync(fd);
        let (label, length, rmr) = self.call(info, &mr, None);
        fs::decode_sync_reply(label, length, &rmr).unwrap_or(u32::MAX)
    }
}

fn fresh(bytes: &mut [u8]) -> RamSvc<'_> {
    let dev = SectorDisk::new(MemDisk::new(bytes));
    let server = FsServer::format(dev).expect("format volume RAM");
    FilesService::new(WireFs { server, caller: 7 })
}

fn remount(bytes: &mut [u8]) -> RamSvc<'_> {
    let dev = SectorDisk::new(MemDisk::new(bytes));
    let server = FsServer::mount(dev).expect("mount lại volume");
    FilesService::new(WireFs { server, caller: 8 })
}

fn names(entries: &[FsEntry]) -> Vec<(String, FsKind)> {
    entries.iter().map(|e| (e.name.clone(), e.kind)).collect()
}

/// (1) Toàn bộ thao tác File Manager đi qua **fs.vidl thật** + fssrv thật: list (tên/kind/size/
/// đường dẫn), read, write ghi đè ngắn hơn (unlink+open vì fs.vidl không có truncate), mkdir,
/// rename, remove, sync. Trên mã cũ không có `vifast_gateway_core::fs` ⇒ ĐỎ.
#[test]
fn files_service_di_qua_fs_vidl_va_fssrv_that() {
    let mut bytes = vec![0u8; 256 * 1024];
    let mut svc = fresh(&mut bytes);

    assert_eq!(svc.write_file("/a.txt", b"hello", true).unwrap(), 5);
    assert_eq!(
        svc.write_file("/sub/b.txt", b"world", false),
        Err(FsError::Abi(ABI_SLOT_EMPTY)),
        "cha chưa có: fssrv open trả SlotEmpty, service không bịa thư mục"
    );
    svc.mkdir("/sub").unwrap();
    assert_eq!(svc.write_file("/sub/b.txt", b"world", true).unwrap(), 5);

    let root = svc.list_dir("/").unwrap();
    assert_eq!(
        names(&root),
        vec![
            (String::from("a.txt"), FsKind::File),
            (String::from("sub"), FsKind::Dir),
        ],
        "list từ readdir+stat thật: {root:?}"
    );
    assert_eq!(root[0].size, 5);
    assert!(root.iter().any(|e| e.path == "/a.txt" && e.ino != 0));
    assert_eq!(svc.read_file("/a.txt", 1024).unwrap(), b"hello");
    assert_eq!(
        names(&svc.list_dir("/sub").unwrap()),
        vec![(String::from("b.txt"), FsKind::File)]
    );

    // Ghi đè ngắn hơn phải cắt đuôi thật trên đĩa (fs.vidl `write` không truncate).
    assert_eq!(svc.write_file("/a.txt", b"hi", true).unwrap(), 2);
    assert_eq!(svc.read_file("/a.txt", 1024).unwrap(), b"hi");
    assert_eq!(
        svc.list_dir("/").unwrap()[0].size,
        2,
        "size sau ghi đè ngắn hơn phải là 2"
    );

    svc.rename("/a.txt", "/c.txt").unwrap();
    assert_eq!(
        svc.read_file("/a.txt", 1024),
        Err(FsError::Abi(ABI_SLOT_EMPTY))
    );
    assert_eq!(svc.read_file("/c.txt", 1024).unwrap(), b"hi");

    svc.remove("/sub/b.txt").unwrap();
    assert!(svc.list_dir("/sub").unwrap().is_empty());
    svc.sync_all().unwrap();
    // Volume vẫn còn dùng được sau sync; không rò fd (16 fd tĩnh của fssrv).
    assert_eq!(svc.backend().server.open_fds(), 0);
    assert_eq!(svc.read_file("/c.txt", 1024).unwrap(), b"hi");
}

/// (2) Bền qua mount lại cùng vùng byte (barrier `sync(fd)`): tệp + thư mục còn nguyên; đọc tệp
/// thiếu **không** tạo tệp rỗng trên fssrv; đường dẫn > 24 byte fail-closed trước khi chạm server.
#[test]
fn sync_va_mount_lai_tren_fssrv_that_va_doc_thieu_fail_closed() {
    let mut bytes = vec![0u8; 256 * 1024];
    {
        let mut svc = fresh(&mut bytes);
        svc.write_file("/persist.txt", b"v1-du-lieu", true).unwrap();
        svc.write_file("/persist.txt", b"v1-du-lieu", true).unwrap();
        svc.mkdir("/dir").unwrap();
        assert_eq!(
            svc.read_file("/khong-co.txt", 1024),
            Err(FsError::Abi(ABI_SLOT_EMPTY))
        );
        assert!(
            !svc.list_dir("/")
                .unwrap()
                .iter()
                .any(|e| e.name == "khong-co.txt"),
            "đọc tệp thiếu không được để lại tệp rỗng"
        );
        // 24 byte là trần bytes24 của fs.vidl cho `open`/`mkdir`/`unlink`.
        let long = "/duong-dan-rat-dai-vuot-hai-bon-byte.txt";
        assert!(long.len() > 24);
        let ops_before = svc.backend().server.ops();
        assert_eq!(svc.write_file(long, b"x", true), Err(FsError::PathTooLong));
        assert_eq!(svc.read_file("/a/../b", 1024), Err(FsError::BadPath));
        assert_eq!(
            svc.backend().server.ops(),
            ops_before,
            "fail-closed phải chặn trước khi gọi fssrv"
        );
    }
    {
        let mut svc = remount(&mut bytes);
        assert_eq!(svc.read_file("/persist.txt", 1024).unwrap(), b"v1-du-lieu");
        let entries = svc.list_dir("/").unwrap();
        assert!(entries
            .iter()
            .any(|e| e.name == "dir" && e.kind == FsKind::Dir));
        assert!(svc.list_dir("/dir").unwrap().is_empty());
        assert_eq!(svc.backend().server.open_fds(), 0);
    }
}
