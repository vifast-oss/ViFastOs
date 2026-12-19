// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-422b`** (`D2-274` R1/R2, W9-2b) — **`fssrv`**: server hệ thống tệp **U-mode** phục vụ
//! `spec/protocols/fs.vidl` trên một phương tiện **sector** (`blk.vidl`).
//!
//! # Vì sao crate này tồn tại
//!
//! `KT-422c` sẽ xoá `proc_fs.rs` + `vifast-fs`/`vifast-vfs` khỏi `v2/kernel/`, nên hệ thống tệp
//! phải sống ở User Space với **0 dòng kernel**. Crate này là tầng **dịch vụ**: nó không biết
//! virtio/NVMe (đó là `blksrv`/`nvmesrv`), không biết IPC (đó là `KT-422c`), chỉ biết:
//!
//! ```text
//! fs.vidl  ──(wire.rs)──►  FsServer<D>  ──(server.rs)──►  vifast_fs::Fs<D>
//!                                                              │
//!                                                 disk.rs: SectorDisk<S: SectorDevice>
//!                                                              │
//!                                                     blk.vidl (KT-422c nối Blksrv)
//! ```
//!
//! # API
//!
//! | Tầng | Kiểu/hàm | Dùng ở đâu |
//! |---|---|---|
//! | Mount/format | [`FsServer::format`], [`FsServer::format_with`], [`FsServer::mount`] | ảnh sản phẩm (`KT-422c`) + host test |
//! | 10 method `fs.vidl` | [`FsServer::open`], [`FsServer::read`], [`FsServer::write`], [`FsServer::close`], [`FsServer::mkdir`], [`FsServer::unlink`], [`FsServer::rename`], [`FsServer::readdir`], [`FsServer::stat`], [`FsServer::sync`] | shell (`ls`/`cat`/`write`/`rm`/`mv`) |
//! | Ngoài dây | [`FsServer::link`], [`FsServer::fsck`], [`FsServer::statfs`] | `ln`, `fsck`, `df` |
//! | Chuyển dây | [`wire::handle`] | `KT-422c` bọc vòng `Recv/ReplyRecv` |
//! | Đăng ký tên | [`ns::register_request`], [`ns::NS_EP`] | `namesrv` (`ns_ep = 28`) |
//! | Phương tiện | [`disk::SectorDevice`], [`disk::SectorDisk`], [`disk::MemDisk`] | `KT-422c` nối `Blksrv`; volume RAM dự phòng |
//!
//! # Bất biến (đo được, không phải lời hứa)
//!
//! * **0 `unsafe`** — `#![forbid(unsafe_code)]` ở **crate**, nên "0 unsafe" là lỗi biên dịch chứ
//!   không phải luật cấu trúc (R5 `check-user-raw-bypass.py` vẫn chạy vì đây là crate U-mode).
//! * **0 cấp phát động**: bảng fd tĩnh [`server::MAX_FDS`], buffer là **của người gọi**; crate
//!   không `alloc`, không `Vec` (kiểm bằng `no_std` không `extern crate alloc`).
//! * **0 panic trên dữ liệu dây**: `decode` hỏng ⇒ `ERR` + `InvalidArgument` (5); mọi phép cắt
//!   `&buf[..len]` đều kiểm biên trước (`wire::sub`, `wire::inline`) — không `unwrap`, không
//!   index mù. Test `tests/fs.rs` bắn label/arity/`len` hỏng để chứng minh.
//! * **Mã lỗi ABI không bịa số**: [`status::code`] chiếu `FsError` sang bảng `[error]`; test
//!   `status::tests::ma_loi_khop_bang_abi` đối chiếu `vifast_abi::ERRORS` (sinh từ spec).
//!
//! # Vì sao **không** gắn `vifast-vfs` (pager/page-cache) trong task này
//!
//! `QUEUE` nhắc cặp "`vifast-fs`/`vifast-vfs`" vì đó là hai crate mà `KT-422c` gỡ khỏi
//! `v2/kernel/`. Nhưng `vifast-vfs` là **pager** (`PagerCore` + `PageCache` theo `(file_id,
//! page_no)`), phục vụ đường **page-fault/mmap** — `fs.vidl` **không** có method nào cho trang.
//! Gắn nó vào đây sẽ là **cache thứ hai** trên cùng thiết bị (FS đã có write-through cache 8 slot
//! qua `CachedDev`) mà **không** client nào dùng: thêm chỗ sai, không thêm chức năng.
//! Quyết định: **không** gắn; `KT-422c` gắn `PagerCore` trên **cùng** [`disk::SectorDisk`] khi có
//! đường page-fault thật (API của crate này không đổi — `SectorDisk` chỉ là một `BlockDev`).
//! Đây là quyết định **có ghi**, không phải bỏ sót.
//!
//! # Trạng thái (nói thẳng phần **chưa** xong)
//!
//! | Phần | Ở đâu |
//! |---|---|
//! | Host test trên `FakeDma`+`BlkHook`, đĩa in-memory **4 MiB** | `tests/fs.rs` (crate này) |
//! | `rt::exec(path)` đọc ELF qua FS rồi `Tcb.Exec` | `v2/user/rt/exec.rs` (tệp **duy nhất** sửa ngoài crate) |
//! | Nối `Blksrv` thật + vòng IPC + QEMU `ls`/`cat`/`write`/`exec(path)` | **`KT-422c`** (Lead, tuần tự sau `KT-421c`) |
//! | Ánh xạ badge → `uid` của FS (phân quyền tenant) | **`KT-422c`** — hôm nay [`server::SERVER_UID`] = 0, ghi rõ |
//! | `O_EXCL`/`O_TRUNC`/`pread` cho `open` | **đề xuất `fs.vidl` v2** — **không** tự sửa `spec/` |
//! | `objdump` trên ELF dịch vụ | **`KT-422c`** — nhánh này **chưa** có `[[bin]]`/ảnh để `objdump`; crate là lib `no_std` đã `cargo check` 3 target |
//! | Thêm `fssrv` vào phạm vi `check-user-raw-bypass.py` | **Lead/`KT-422c`** — danh sách crate của checker thuộc `v2/tools/` (ngoài phạm vi task này); `#![forbid(unsafe_code)]` đã khoá bằng biên dịch |
#![no_std]
#![forbid(unsafe_code)]

pub mod disk;
pub mod ns;
pub mod protect;
pub mod server;
pub mod status;
pub mod wire;

pub use disk::{DiskError, MemDisk, SectorDevice, SectorDisk, SECTOR_BYTES};
pub use ns::{NAME_MAX, NS_EP, SERVICE_NAME};
pub use protect::AUDIT_LOG_PATH;
pub use server::{FsServer, KIND_DIR, KIND_FILE, KIND_LINK, MAX_FDS, SERVER_UID, STAT_BYTES};
pub use status::{END, ERR, NOFS, OK};
pub use vifast_fs::{BlockDev, FsError, BLOCK_SIZE, MAX_NAME, MAX_PATH};
pub use wire::handle;
