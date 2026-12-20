// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-742`** B3b — client `fs.vidl` của `termsrv_desktop` + cài `FssrvAuditStore` làm sink
//! audit bền (`agent/JOURNAL/kt742-thiet-ke-20261218.md` §1.4, §2.2).
//!
//! # Đường đi
//!
//! * `map_buffer` — `Frame.Map` ô **32** (`FS_BUF_SLOT`) vào `DATA_VA = 0x6070_0000` (ngoài
//!   `CLIENT_BUF_VA = 0x6060_0000`, ring `0x4300_0000`, BAR/DMA) **trước** mọi `Call(FS)`.
//! * `GuestFs` — hiện thực `FsVidl` bằng `Call(FS_EP = 31)` + stub `vifast_idl::fs` (khuôn
//!   `fsbridge_qemu.rs`); `read`/`write` ≤ 512 B (staging của `fs_qemu`), không có `seek`
//!   (`off` tường minh trong `read`/`write` của `fs.vidl`).
//! * `attach` — mở/tạo `/audit.log`, `stat` + `recover` (codec B1) ⇒ `next_seq`/offset, rồi
//!   cài `Policy::set_audit_sink` **sau** khi `GuestDesktop` đã dựng (gw đã `pub`).
//! * Sink **đồng bộ**: `append` = encode (stack, 0 heap/bản ghi) → `write` tại EOF → `sync(fd)`
//!   **xong mới trả** ⇒ audit bền trước khi `Gateway` sinh `Ack`/`Upsert`. Kết quả được đẩy
//!   vào ring nhỏ (atomic) để `flush_gateway_out` in `# [UIGW] audit-durable seq=<n> ok=1|0`
//!   (giữ nguyên gate `serial_line_open`).
//!
//! Fail-soft: `Frame.Map` lỗi (cap vắng do FS vắng) hay mở `/audit.log` lỗi ⇒ **không** cài
//! sink, `attach` trả `Err` để caller in marker chẩn đoán (`audit-fs ok=0 err=…`, **không**
//! chứa token `audit-durable`); `termsrv` vẫn phục vụ terminal.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use alloc::boxed::Box;

use vifast_gateway_core::audit_head::{write_head_marker, AuditHead};
use vifast_idl::fs as wire;
use vifast_uigw_guest::{
    AuditEntry, AuditSinkError, AuditStoreError, DesktopFs, FsVidl, FssrvAuditStore, GuestDesktop,
    ServiceDesktopFs,
};
use vifast_user_abi::{
    call, info, info_label, info_length, peek_u64, poke_u64, put, set_send_caps, syscall7, SYS_CALL,
};

/// Ô `Endpoint` FS trong cspace của `termsrv` (rig `proc_termsrv::build`: `FS_EP_SLOT = 31`).
pub const FS_EP: u64 = 31;
/// Ô `Frame` 4 KiB buffer cap cho `fs.vidl` (rig `FS_BUF_SLOT = 32`).
pub const DATA_CAP: u64 = 32;
/// VA map buffer cap — ngoài `CLIENT_BUF_VA`, ring UART, ECAM/BAR/DMA của desktop.
pub const DATA_VA: u64 = 0x6070_0000;
/// Ô `VSpace` self (đích `Frame.Map`; khớp `termsrv_qemu::SELF_VSPACE`).
const SELF_VSPACE: u64 = 35;
/// Cờ `Frame.Map` cho RAM: `R | W | U` (không `X`, không `DEVICE`).
const MAP_FLAGS: u64 = (1 << 0) | (1 << 1) | (1 << 3);
/// Method `Frame.Map` (`spec/abi.toml`).
const FRAME_MAP_METHOD: u32 = 0;
/// Reply thô khi IPC/id ép hỏng: `ERR | ABI(2) << 8` (khuôn `fsbridge_qemu`).
const RAW_ERR: u32 = 2 | (2 << 8);

/// Kết quả `recover` lúc cài sink (để caller in `# [UIGW] audit-recover …` + boot head).
pub struct Attached {
    pub records: u32,
    pub torn: bool,
    pub corrupt: u32,
    /// **`KT-866b`** — head sau `recover` (phát trước khi WS listener nhận kết nối).
    pub head: AuditHead,
}

/// KT-835: kết quả chuẩn bị FS trước khi dựng `GuestDesktop`.
pub struct Prepared {
    /// Files backend (nếu map được buffer ô 32).
    pub files: Option<Box<dyn DesktopFs>>,
    /// `Frame.Map` ô 32 thành công — audit sink có thể mở `/audit.log` sau đó.
    pub mapped: bool,
}

/// Map buffer `fs.vidl` (ô 32) **một lần** và trả Files backend; phải gọi **trước**
/// `GuestDesktop::new_with_files` vì `DesktopBackend::init` sẽ đọc `/` thật.
pub fn prepare() -> Prepared {
    let mapped = map_buffer();
    let files = if mapped {
        Some(Box::new(ServiceDesktopFs::new(GuestFs)) as Box<dyn DesktopFs>)
    } else {
        None
    };
    Prepared { files, mapped }
}

/// Lỗi fail-soft khi cài sink — **không** làm `termsrv` ngừng phục vụ.
pub enum AttachError {
    /// Không map được `Frame` buffer (ô 32 vắng/không phải `Frame`/quyền sai).
    Map,
    /// `open`/`stat`/`recover` `/audit.log` lỗi.
    Store(AuditStoreError),
}

impl AttachError {
    /// Slug ổn định cho marker `audit-fs ok=0 err=<slug>`.
    pub fn slug(&self) -> &'static str {
        match self {
            AttachError::Map => "map",
            AttachError::Store(error) => error.slug(),
        }
    }
}

/// `Frame.Map(DATA_CAP, self_vspace, DATA_VA, R|W|U)` — map ô 32 vào VSpace của `termsrv`.
fn map_buffer() -> bool {
    let r = syscall7(
        SYS_CALL,
        DATA_CAP,
        info(FRAME_MAP_METHOD, 0, false, 3),
        SELF_VSPACE,
        DATA_VA,
        MAP_FLAGS,
        0,
    );
    r[0] == 0
}

fn pack24(path: &[u8]) -> [u8; 24] {
    let mut out = [0u8; 24];
    let n = path.len().min(24);
    out[..n].copy_from_slice(&path[..n]);
    out
}

/// Chép `bytes` vào data frame tại `off` (word LE qua shim — không deref thô).
fn frame_store(off: usize, bytes: &[u8]) {
    let mut i = 0usize;
    while i < bytes.len() {
        let mut word = [0u8; 8];
        let take = (bytes.len() - i).min(8);
        word[..take].copy_from_slice(&bytes[i..take + i]);
        poke_u64(DATA_VA + (off + i) as u64, u64::from_le_bytes(word));
        i += 8;
    }
}

/// Đọc `out.len()` byte từ data frame tại `off`.
fn frame_load(off: usize, out: &mut [u8]) {
    let mut i = 0usize;
    while i < out.len() {
        let word = peek_u64(DATA_VA + (off + i) as u64).to_le_bytes();
        let take = (out.len() - i).min(8);
        out[i..i + take].copy_from_slice(&word[..take]);
        i += 8;
    }
}

/// Một `Call(FS_EP)`: đặt send caps (buffer cap ô 32 khi method cần), gọi, giải reply thô
/// `status | value << 8` bằng stub sinh (sai label/length ⇒ [`RAW_ERR`], fail-closed).
fn call_fs(raw_info: u64, mr: [u64; 4], with_buffer: bool) -> u32 {
    if with_buffer {
        set_send_caps(&[DATA_CAP]);
    } else {
        set_send_caps(&[]);
    }
    let r = call(FS_EP, raw_info, mr);
    if r[0] != 0 {
        return RAW_ERR;
    }
    let reply = [r[3], r[4], r[5], r[6]];
    match wire::decode_reply(info_label(r[2]), info_length(r[2]), &reply) {
        Some((_, value)) => value as u32,
        None => RAW_ERR,
    }
}

/// Backend `fs.vidl` thật của `termsrv_desktop` (đủ 10 method của trait để `KT-835` cắm
/// `FilesService` sau này không phải sửa lại cap/client).
pub struct GuestFs;

impl FsVidl for GuestFs {
    fn open(&mut self, path: &[u8]) -> u32 {
        let (raw, mr) = wire::encode_open(pack24(path), path.len() as u32);
        call_fs(raw, mr, false)
    }
    fn read(&mut self, fd: u32, off: u64, buf: &mut [u8]) -> u32 {
        let (raw, mr) = wire::encode_read(fd, off, buf.len() as u32);
        let reply = call_fs(raw, mr, true);
        if reply & 0xFF == 0 {
            let n = ((reply >> 8) & 0xFF_FFFF) as usize;
            let cap = buf.len();
            frame_load(0, &mut buf[..n.min(cap)]);
        }
        reply
    }
    fn write(&mut self, fd: u32, off: u64, buf: &[u8]) -> u32 {
        frame_store(0, buf);
        let (raw, mr) = wire::encode_write(fd, off, buf.len() as u32);
        call_fs(raw, mr, true)
    }
    fn close(&mut self, fd: u32) -> u32 {
        let (raw, mr) = wire::encode_close(fd);
        call_fs(raw, mr, false)
    }
    fn mkdir(&mut self, path: &[u8]) -> u32 {
        let (raw, mr) = wire::encode_mkdir(pack24(path), path.len() as u32);
        call_fs(raw, mr, false)
    }
    fn unlink(&mut self, path: &[u8]) -> u32 {
        let (raw, mr) = wire::encode_unlink(pack24(path), path.len() as u32);
        call_fs(raw, mr, false)
    }
    fn rename(&mut self, from: &[u8], to: &[u8]) -> u32 {
        frame_store(0, &pack24(from));
        frame_store(24, &pack24(to));
        let (raw, mr) = wire::encode_rename(0, from.len() as u32, 24, to.len() as u32);
        call_fs(raw, mr, true)
    }
    fn readdir(&mut self, fd: u32, index: u32, name: &mut [u8]) -> u32 {
        let (raw, mr) = wire::encode_readdir(fd, index);
        let reply = call_fs(raw, mr, true);
        if reply & 0xFF == 0 {
            let n = ((reply >> 8) & 0xFF_FFFF) as usize;
            let cap = name.len();
            frame_load(0, &mut name[..n.min(cap)]);
        }
        reply
    }
    fn stat(&mut self, fd: u32, info: &mut [u8; 16]) -> u32 {
        let (raw, mr) = wire::encode_stat(fd);
        let reply = call_fs(raw, mr, true);
        if reply & 0xFF == 0 {
            frame_load(0, info);
        }
        reply
    }
    fn sync(&mut self, fd: u32) -> u32 {
        let (raw, mr) = wire::encode_sync(fd);
        call_fs(raw, mr, false)
    }
    /// **`KT-843`** (`DM-06`) — method append-only id 10: đọc generation counter (chỉ đọc, 1 IPC).
    /// Reply là `u64` trực tiếp ở `MR0` (không status|value), giải bằng stub sinh chuyên dụng;
    /// lỗi IPC/decode ⇒ `None` (watcher fail-soft, không làm sập desktop).
    fn generation(&mut self) -> Option<u64> {
        let (raw, mr) = wire::encode_generation();
        set_send_caps(&[]);
        let r = call(FS_EP, raw, mr);
        if r[0] != 0 {
            return None;
        }
        let reply = [r[3], r[4], r[5], r[6]];
        wire::decode_generation_reply(info_label(r[2]), info_length(r[2]), &reply)
    }
}

// ---------------------------------------------------------------------------------------------
// Marker `audit-durable` — ring nhỏ (0 heap) đọc bởi `flush_gateway_out`.
// ---------------------------------------------------------------------------------------------

/// Số marker chờ in tối đa. B2 chỉ một audit/phím; nhiều hơn thì đếm `dropped` (không panic).
const MARKER_CAP: usize = 16;
static MARKER_SEQ: [AtomicU64; MARKER_CAP] = [const { AtomicU64::new(0) }; MARKER_CAP];
static MARKER_CODE: [AtomicU64; MARKER_CAP] = [const { AtomicU64::new(0) }; MARKER_CAP];
/// **`KT-866b`** — head `(hash, len)` của bản ghi đã `append` + `sync` (0 nếu `ok=0`).
static MARKER_HASH: [AtomicU64; MARKER_CAP * 4] = [const { AtomicU64::new(0) }; MARKER_CAP * 4];
static MARKER_LEN: [AtomicU64; MARKER_CAP] = [const { AtomicU64::new(0) }; MARKER_CAP];
static MARKER_WRITE: AtomicU32 = AtomicU32::new(0);
static MARKER_READ: AtomicU32 = AtomicU32::new(0);
static MARKER_DROPPED: AtomicU32 = AtomicU32::new(0);
/// **`KT-866b`** — boot tag 32 B (CSPRNG RNG guest) trong TCB `termsrv`; `SET=0` ⇒ không có
/// RNG/không sinh được tag ⇒ **không** phát marker head (fail-closed).
static HEAD_TAG: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static HEAD_TAG_SET: AtomicU32 = AtomicU32::new(0);

const ERR_OPEN: u8 = 1;
const ERR_STAT: u8 = 2;
const ERR_ENCODE: u8 = 3;
const ERR_WRITE: u8 = 4;
const ERR_SHORT_WRITE: u8 = 5;
const ERR_SYNC: u8 = 6;
const ERR_TAMPER: u8 = 7;

fn error_index(error: AuditStoreError) -> u8 {
    match error {
        AuditStoreError::Open(_) => ERR_OPEN,
        AuditStoreError::Stat(_) => ERR_STAT,
        AuditStoreError::Encode => ERR_ENCODE,
        AuditStoreError::Write(_) => ERR_WRITE,
        AuditStoreError::ShortWrite => ERR_SHORT_WRITE,
        AuditStoreError::Sync(_) => ERR_SYNC,
        AuditStoreError::Tamper => ERR_TAMPER,
    }
}

/// Slug của mã lỗi đã xếp hàng (đối chiếu [`error_index`]).
pub fn err_slug(index: u8) -> &'static str {
    match index {
        ERR_OPEN => "open",
        ERR_STAT => "stat",
        ERR_ENCODE => "encode",
        ERR_WRITE => "write",
        ERR_SHORT_WRITE => "short-write",
        ERR_SYNC => "sync",
        ERR_TAMPER => "tamper",
        _ => "unknown",
    }
}

fn push_marker(seq: u64, ok: bool, err: u8, hash: &[u8; 32], len: u64) {
    let write = MARKER_WRITE.load(Ordering::Relaxed);
    let read = MARKER_READ.load(Ordering::Relaxed);
    if write.wrapping_sub(read) >= MARKER_CAP as u32 {
        MARKER_DROPPED.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let index = (write as usize) % MARKER_CAP;
    MARKER_SEQ[index].store(seq, Ordering::Relaxed);
    MARKER_CODE[index].store((u64::from(err) << 1) | u64::from(ok), Ordering::Relaxed);
    let base = index * 4;
    for word in 0..4 {
        let mut chunk = [0u8; 8];
        chunk.copy_from_slice(&hash[word * 8..word * 8 + 8]);
        MARKER_HASH[base + word].store(u64::from_le_bytes(chunk), Ordering::Relaxed);
    }
    MARKER_LEN[index].store(len, Ordering::Relaxed);
    MARKER_WRITE.store(write.wrapping_add(1), Ordering::Relaxed);
}

/// Một marker `audit-durable` đã bền (`ok`) kèm head `(hash, len)` khi thành công.
pub struct DurableMarker {
    pub seq: u64,
    pub ok: bool,
    pub err: u8,
    pub hash: [u8; 32],
    pub len: u64,
}

/// Lấy marker đã bền khỏi ring theo FIFO. `None` khi rỗng.
pub fn pop_marker() -> Option<DurableMarker> {
    let read = MARKER_READ.load(Ordering::Relaxed);
    let write = MARKER_WRITE.load(Ordering::Relaxed);
    if read == write {
        return None;
    }
    let index = (read as usize) % MARKER_CAP;
    let seq = MARKER_SEQ[index].load(Ordering::Relaxed);
    let code = MARKER_CODE[index].load(Ordering::Relaxed);
    let mut hash = [0u8; 32];
    let base = index * 4;
    for word in 0..4 {
        let bytes = MARKER_HASH[base + word]
            .load(Ordering::Relaxed)
            .to_le_bytes();
        hash[word * 8..word * 8 + 8].copy_from_slice(&bytes);
    }
    let len = MARKER_LEN[index].load(Ordering::Relaxed);
    MARKER_READ.store(read.wrapping_add(1), Ordering::Relaxed);
    Some(DurableMarker {
        seq,
        ok: code & 1 == 1,
        err: (code >> 1) as u8,
        hash,
        len,
    })
}

/// **`KT-866b`** — đặt boot tag 32 B (hoặc xoá nếu không có RNG) vào TCB.
pub fn set_head_tag(tag: Option<[u8; 32]>) {
    match tag {
        Some(tag) => {
            for word in 0..4 {
                let mut chunk = [0u8; 8];
                chunk.copy_from_slice(&tag[word * 8..word * 8 + 8]);
                HEAD_TAG[word].store(u64::from_le_bytes(chunk), Ordering::Relaxed);
            }
            HEAD_TAG_SET.store(1, Ordering::Relaxed);
        }
        None => HEAD_TAG_SET.store(0, Ordering::Relaxed),
    }
}

fn head_tag() -> Option<[u8; 32]> {
    if HEAD_TAG_SET.load(Ordering::Relaxed) != 1 {
        return None;
    }
    let mut tag = [0u8; 32];
    for word in 0..4 {
        let bytes = HEAD_TAG[word].load(Ordering::Relaxed).to_le_bytes();
        tag[word * 8..word * 8 + 8].copy_from_slice(&bytes);
    }
    Some(tag)
}

/// **`KT-866b`** — phát marker `# [UIGW] audit-head v=1 tag=… seq=… hash=… len=…` nếu có tag;
/// trả `false` khi fail-closed (không RNG/không tag) và **không** in gì.
pub fn emit_head(seq: u64, hash: &[u8; 32], len: u64) -> bool {
    let Some(tag) = head_tag() else {
        return false;
    };
    let head = AuditHead {
        seq,
        hash: *hash,
        len,
    };
    let mut buf = [0u8; 224];
    let Some(n) = write_head_marker(&tag, &head, &mut buf) else {
        return false;
    };
    put(&buf[..n]);
    true
}

/// Số marker bị bỏ do ring đầy (chẩn đoán).
pub fn markers_dropped() -> u32 {
    MARKER_DROPPED.load(Ordering::Relaxed)
}

/// Map buffer cap (ô 32) → mở/tạo `/audit.log` + `recover` → cài sink đồng bộ vào `Gateway`.
///
/// Gọi **một lần** sau khi `GuestDesktop` dựng xong (xem `Desktop::init`). Trả `Err` ⇒ sink
/// **không** được cài và gateway chuyển **read-only** (D-06: mọi action ghi bị từ chối trước
/// backend; caller in marker `audit-fs ok=0`). **`KT-866`** — sink trả `Err` khi append/sync
/// thất bại ⇒ `Policy` tự chuyển read-only + `record_audit` trả lỗi ⇒ gateway không Ack.
pub fn attach_audit(
    desktop: &mut GuestDesktop,
    mapped: bool,
    tag: Option<[u8; 32]>,
) -> Result<Attached, AttachError> {
    // **`KT-866b`** — tag chỉ ở TCB + serial marker; vắng RNG ⇒ xoá tag (không phát head).
    set_head_tag(tag);
    if !mapped {
        desktop.set_audit_read_only("map");
        return Err(AttachError::Map);
    }
    let mut store = match FssrvAuditStore::open(GuestFs) {
        Ok(store) => store,
        Err(error) => {
            desktop.set_audit_read_only(error.slug());
            return Err(AttachError::Store(error));
        }
    };
    let recovery = *store.recovery();
    let head = AuditHead {
        seq: recovery.last_seq,
        hash: recovery.tail_hash,
        len: recovery.valid_end,
    };
    desktop
        .gw
        .set_audit_sink(Box::new(move |entry: &AuditEntry| {
            let result = store.append(entry);
            match result {
                Ok(seq) => {
                    // **`KT-866b`** — head chỉ tiến sau append + sync thành công.
                    push_marker(seq, true, 0, &store.tail_hash(), store.durable_len());
                    Ok(())
                }
                Err(error) => {
                    let next = store.next_seq();
                    push_marker(next, false, error_index(error), &[0u8; 32], 0);
                    // **`KT-866`** — sink lỗi ⇒ `Policy` read-only; gateway không Ack/Allowed.
                    Err(AuditSinkError(error.slug()))
                }
            }
        }));
    Ok(Attached {
        records: recovery.valid_records,
        torn: recovery.torn_tail,
        corrupt: recovery.corrupt,
        head,
    })
}
