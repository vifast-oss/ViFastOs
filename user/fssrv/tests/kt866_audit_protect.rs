// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-866`** (`AUD-20`, `D-10`) — `fssrv` bảo vệ `/audit.log` **không sửa `spec/`**:
//! chặn `unlink`/`rename`/`link`/`mkdir` và **ghi đè/ghi giữa** (chỉ cho append tại EOF);
//! tệp thường vẫn ghi đè/đổi tên/xoá được. Không dựa vào badge (hiện badge = 0 mọi client).

use vifast_fssrv::disk::{MemDisk, SectorDisk};
use vifast_fssrv::server::FsServer;
use vifast_fssrv::status::{ERR, OK};
use vifast_fssrv::AUDIT_LOG_PATH;

const DISK_BYTES: usize = 4 * 1024 * 1024;

fn fresh<'a>(bytes: &'a mut [u8]) -> FsServer<SectorDisk<MemDisk<'a>>> {
    assert_eq!(bytes.len(), DISK_BYTES);
    let device = SectorDisk::new(MemDisk::new(bytes));
    FsServer::format(device).expect("format+mount")
}

fn status(reply: u32) -> u32 {
    reply & 0xFF
}
fn value(reply: u32) -> u32 {
    (reply >> 8) & 0xFF_FFFF
}
fn err_code(reply: u32) -> u32 {
    assert_eq!(status(reply), ERR, "phải ERR, reply={reply:#x}");
    value(reply)
}
fn ok_value(reply: u32) -> u32 {
    assert_eq!(status(reply), OK, "phải OK, reply={reply:#x}");
    value(reply)
}

fn open(server: &mut FsServer<SectorDisk<MemDisk<'_>>>, path: &[u8]) -> u32 {
    ok_value(server.open(1, path))
}

/// Ghi `data` tại `off` — trả reply thô (caller kiểm OK/ERR).
fn write(server: &mut FsServer<SectorDisk<MemDisk<'_>>>, fd: u32, off: u64, data: &[u8]) -> u32 {
    server.write(1, fd, off, data.len() as u32, data)
}

#[test]
fn aud20_audit_log_chi_append_khong_ghi_de_unlink_rename() {
    let mut bytes = vec![0u8; DISK_BYTES];
    let mut server = fresh(&mut bytes);
    assert_eq!(AUDIT_LOG_PATH, b"/audit.log");

    // Tạo + append tại EOF (offset 0, size 0) ⇒ OK; generation không đổi cho kênh audit.
    let g0 = server.generation();
    let audit = open(&mut server, b"/audit.log");
    assert!(audit > 0);
    assert_eq!(ok_value(write(&mut server, audit, 0, b"abc")), 3);
    assert_eq!(
        server.generation(),
        g0,
        "append audit không bump generation"
    );

    // Ghi đè từ đầu / ghi giữa / vượt EOF ⇒ NoAccess (3), dữ liệu giữ nguyên.
    assert_eq!(err_code(write(&mut server, audit, 0, b"X")), 3);
    assert_eq!(err_code(write(&mut server, audit, 1, b"Y")), 3);
    assert_eq!(err_code(write(&mut server, audit, 9, b"Z")), 3);
    assert_eq!(ok_value(write(&mut server, audit, 3, b"def")), 3);
    let mut got = [0u8; 6];
    assert_eq!(ok_value(server.read(1, audit, 0, 6, &mut got)), 6);
    assert_eq!(&got, b"abcdef");

    // unlink / rename nguồn-đích / link / mkdir lên /audit.log ⇒ NoAccess (3).
    assert_eq!(err_code(server.unlink(b"/audit.log")), 3);
    assert_eq!(err_code(server.mkdir(b"/audit.log")), 3);
    let x = open(&mut server, b"/x.txt");
    assert_eq!(ok_value(write(&mut server, x, 0, b"hello")), 5);
    assert_eq!(err_code(server.rename(b"/audit.log", b"/audit.bak")), 3);
    assert_eq!(err_code(server.rename(b"/x.txt", b"/audit.log")), 3);
    assert_eq!(err_code(server.link(b"/audit.log", b"/alias")), 3);
    assert_eq!(err_code(server.link(b"/x.txt", b"/audit.log")), 3);

    // Audit vẫn còn nguyên + append tiếp được sau các nỗ lực phá.
    let mut again = [0u8; 6];
    assert_eq!(ok_value(server.stat(1, audit, &mut [0u8; 16])), 0);
    assert_eq!(ok_value(server.read(1, audit, 0, 6, &mut again)), 6);
    assert_eq!(&again, b"abcdef");
    assert_eq!(ok_value(write(&mut server, audit, 6, b"!")), 1);

    // Tệp thường: ghi đè cùng kích thước, rename, unlink vẫn hoạt động (rule không quá rộng).
    assert_eq!(ok_value(write(&mut server, x, 0, b"world")), 5);
    assert_eq!(ok_value(server.rename(b"/x.txt", b"/y.txt")), 0);
    let y = open(&mut server, b"/y.txt");
    let mut buf = [0u8; 5];
    assert_eq!(ok_value(server.read(1, y, 0, 5, &mut buf)), 5);
    assert_eq!(&buf, b"world");
    assert_eq!(ok_value(server.unlink(b"/y.txt")), 0);
    assert_eq!(ok_value(server.close(1, y)), 0);
    assert_eq!(ok_value(server.close(1, audit)), 0);
}

#[test]
fn aud20_audit_log_khong_bi_xoa_qua_mount_lai_va_hardlink_that() {
    // Chuẩn bị trên `Fs` trực tiếp (như host tool): tạo `/audit.log` + hard-link `/alias` cùng
    // inode để kiểm `FsServer` nhận diện alias theo **inode**, không chỉ theo đường dẫn.
    let mut bytes = vec![0u8; DISK_BYTES];
    {
        let device = SectorDisk::new(MemDisk::new(&mut bytes[..DISK_BYTES]));
        let mut dev = device;
        vifast_fs::format(&mut dev).expect("format");
        let mut fs = vifast_fs::Fs::mount(dev).expect("mount");
        let ino = fs
            .create(b"/audit.log", 0, vifast_fs::INODE_FILE)
            .expect("create");
        fs.write(ino, 0, b"abc", 0).expect("write");
        fs.link(b"/audit.log", b"/alias", 0).expect("hard link");
        fs.fsync().expect("fsync");
    }
    let device = SectorDisk::new(MemDisk::new(&mut bytes[..DISK_BYTES]));
    let mut server = FsServer::mount(device).expect("mount lại");
    let alias = open(&mut server, b"/alias");
    assert!(alias > 0);
    // Qua alias cùng inode: ghi đè bị chặn, append tại EOF được.
    assert_eq!(err_code(write(&mut server, alias, 0, b"X")), 3);
    assert_eq!(ok_value(write(&mut server, alias, 3, b"d")), 1);
    // unlink /audit.log vẫn bị chặn dù có alias.
    assert_eq!(err_code(server.unlink(b"/audit.log")), 3);
}
