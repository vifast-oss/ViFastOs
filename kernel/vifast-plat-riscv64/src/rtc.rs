// SPDX-License-Identifier: MIT OR Apache-2.0
//! **Q-5** — **RTC/wall clock** trên QEMU `virt` riscv64: đọc epoch từ **node RTC của DTB**
//! (QEMU `virt` khai `rtc@101000` với `compatible = "google,goldfish-rtc"`) **một lần** lúc
//! boot, in `# rtc:` và chuyển epoch cho phía U-mode qua trang IPC buffer.
//!
//! # Vì sao ở đây (D2-49(h), D2-83)
//!
//! Core **không** được đọc wall clock (`Machine::now` là tick ảo — `D2-49(h)`, `machine.rs:208`).
//! Đồng hồ thật là **dữ kiện nền tảng**: crate arch đọc MMIO, giữ `static` epoch, còn lời gọi
//! `ClockRead` (11) vẫn là `rdtime` đơn điệu **không đổi một byte**. Vì vậy Q-5 **không** thêm
//! syscall, không sửa `spec/`, không sửa `vifast-core`.
//!
//! # Nguồn số (không bịa)
//!
//! - `google,goldfish-rtc`: thanh ghi 32-bit little-endian tại `RTC_TIME_LOW` (`+0x00`) rồi
//!   `RTC_TIME_HIGH` (`+0x04`) — đọc LOW **trước** để QEMU chốt HIGH của cùng thời điểm (đúng
//!   thứ tự tài liệu goldfish và `hw/rtc/goldfish_rtc.c`); giá trị là **nanosecond kể từ epoch
//!   Unix** ⇒ epoch = `ns / 1e9`.
//! - `arm,pl031` (không có trên `virt` riscv64, giữ để không khoá cứng một `compatible`): thanh
//!   ghi `RTC_DR` (`+0x00`) là **giây** kể từ epoch.
//! - Không có node / DTB hỏng / giá trị 0 ⇒ **fail-closed** `err=18` (`NotSupported`, sinh từ
//!   `spec/abi.toml` `[error]` qua `KError::NotSupported.id()`), **không PANIC**, boot chạy tiếp
//!   không wall clock (`D2-259`: không đoán, không thay bằng hằng).
//!
//! # Chuyển epoch sang U-mode (0 syscall)
//!
//! Trang **IPC buffer** (4 KiB, VA cố định `USER_IPC_BUFFER_VA`, loader map `R|W|U|NX` cho **mọi** ELF
//! U-mode) chỉ dùng tới byte `IPC_BUFFER_CONFIGURE_OFFSET + 32 = 640`; vùng `[640, 4096)` là
//! `[TK]` chưa đóng băng (`spec/abi.toml` `[ipc_buffer]`, `D2-242`). Loader ghi **một** `u64`
//! epoch (giây) tại [`USER_BOOT_OFFSET`]; shell đọc **cùng VA + offset** (không syscall). `0` =
//! không có RTC. Hằng offset nằm ở **hai** phía (kernel ↔ shell) như bố cục cspace
//! `ns_layout.rs`; phép kiểm `test/boot/rtc.sh` canh bằng hành vi (giá trị 0 ⇒ `date err=18`).

use core::fmt::Write;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// Byte offset trong trang **IPC buffer** của epoch wall-clock lúc boot — ngay sau vùng
/// `configure` (`IPC_BUFFER_CONFIGURE_OFFSET` = 608, 4 word = 32 B). Trùng hằng trong
/// `user/programs/shell.rs`; vùng này **không** thuộc ABI đóng băng (`D2-242`).
pub const USER_BOOT_OFFSET: usize = 640;

/// `google,goldfish-rtc` — thiết bị QEMU `virt` tạo tại `rtc@101000` (DTB thật, `dumpdtb`).
pub const GOLDFISH_COMPATIBLE: &str = "google,goldfish-rtc";
/// `arm,pl031` — RTC dòng PL031; `virt` riscv64 không có, giữ để không khoá cứng một nguồn.
pub const PL031_COMPATIBLE: &str = "arm,pl031";

/// Nanosecond trong một giây (goldfish đếm bằng ns).
const NS_PER_SEC: u64 = 1_000_000_000;
/// Trần DTB đọc được — cùng trần `MAX_FDT_BYTES` của parser chung (1 MiB).
const MAX_FDT_BYTES: usize = 1 << 20;
/// Trần độ sâu cây FDT khi dò node RTC (QEMU `virt` sâu dưới 8).
const MAX_DEPTH: usize = 12;

const FDT_MAGIC: u32 = 0xd00d_feed;
const FDT_BEGIN_NODE: u32 = 1;
const FDT_END_NODE: u32 = 2;
const FDT_PROP: u32 = 3;
const FDT_NOP: u32 = 4;
const FDT_END: u32 = 9;

/// Epoch + nguồn đã đọc được — bằng chứng cho dòng `# rtc:` (không chứa số đoán).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RtcInfo {
    /// Giây kể từ epoch Unix (UTC), đọc từ thiết bị.
    pub epoch: u64,
    /// PA của node RTC trong DTB (`reg` đầu tiên).
    pub pa: u64,
    /// `compatible` đã khớp — `google,goldfish-rtc` hoặc `arm,pl031`.
    pub source: &'static str,
    /// Giá trị thô của thanh ghi thời gian (ns với goldfish, giây với PL031) — evidence.
    pub raw: u64,
}

/// Lý do không có wall clock — **có tên**, đều chiếu về `err=18` (`NotSupported`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RtcError {
    /// DTB không có node `compatible` RTC nào (ca âm chính của Q-5).
    NoNode,
    /// DTB hỏng/không đọc được (magic/totalsize/cấu trúc) — không đoán.
    BadDtb,
    /// Node RTC có nhưng `reg` rỗng/sai `#address-cells`/lệch căn.
    BadReg,
    /// Thiết bị trả 0 (chưa được đặt giờ) — không nhận là epoch thật.
    ZeroEpoch,
}

impl RtcError {
    /// Tên ổn định cho log/`reason=`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::NoNode => "no-node",
            Self::BadDtb => "bad-dtb",
            Self::BadReg => "bad-reg",
            Self::ZeroEpoch => "zero-epoch",
        }
    }

    /// Mã lỗi ABI — `spec/abi.toml` `[error]` 18 = `NotSupported` (một nguồn: `KError`).
    pub const fn code(self) -> u16 {
        vifast_core::KError::NotSupported.id()
    }
}

/// `0` = chưa gọi [`capture`], `1` = đã có epoch, `2` = đã kết luận **không có** RTC.
static RTC_STATE: AtomicU32 = AtomicU32::new(0);
/// Epoch giây đọc lúc boot (chỉ hợp lệ khi `RTC_STATE == 1`).
static BOOT_EPOCH: AtomicU64 = AtomicU64::new(0);

/// Epoch wall-clock lúc boot (giây, UTC) — `None` ⇔ chưa [`capture`] hoặc không có RTC.
pub fn boot_epoch() -> Option<u64> {
    if RTC_STATE.load(Ordering::Acquire) == 1 {
        Some(BOOT_EPOCH.load(Ordering::Acquire))
    } else {
        None
    }
}

/// Đọc RTC từ DTB tại `dtb_pa` **một lần**; lưu static cho loader và trả kết quả có tên.
///
/// Gọi **trước** `mmu::init()` (paging tắt ⇒ `dtb_pa` là PA đọc trực tiếp, MMIO đọc trực tiếp);
/// nếu MMU đã bật thì DTB đi qua physmap như [`crate::bootinfo`].
pub fn capture(dtb_pa: u64) -> Result<RtcInfo, RtcError> {
    match read_from_dtb(dtb_pa) {
        Ok(info) => {
            BOOT_EPOCH.store(info.epoch, Ordering::Release);
            RTC_STATE.store(1, Ordering::Release);
            Ok(info)
        }
        Err(e) => {
            BOOT_EPOCH.store(0, Ordering::Release);
            RTC_STATE.store(2, Ordering::Release);
            Err(e)
        }
    }
}

/// In **một** dòng `# rtc:` từ kết quả [`capture`] — có epoch hoặc `err=18` có tên.
///
/// Khuôn (harness `test/boot/rtc.sh` đọc):
///
/// ```text
/// # rtc: epoch=<s> src=google,goldfish-rtc pa=0x101000 raw_ns=<n>
/// # rtc: none err=18 name=NotSupported reason=no-node (chay tiep khong wall clock)
/// ```
pub fn write_log<W: Write>(result: &Result<RtcInfo, RtcError>, w: &mut W) {
    match result {
        Ok(info) => {
            let _ = writeln!(
                w,
                "# rtc: epoch={} src={} pa=0x{:x} raw_ns={}",
                info.epoch, info.source, info.pa, info.raw
            );
        }
        Err(e) => {
            let _ = writeln!(
                w,
                "# rtc: none err={} name=NotSupported reason={} (chay tiep khong wall clock)",
                e.code(),
                e.name()
            );
        }
    }
}

/// Ghi epoch lúc boot vào trang IPC buffer của **một** tiến trình U-mode vừa nạp (Q-5).
///
/// Gọi từ loader ngay sau khi trang IPC buffer được zero (`user/load.rs`); `ipc_pa` là PA của
/// Frame đó. Không có RTC ⇒ ghi `0` (trang đã zero nên giá trị không đổi, nhưng ghi tường minh
/// giữ bất biến "vùng 640 luôn là epoch hoặc 0").
#[cfg(feature = "user")]
pub(crate) fn write_user_boot(ipc_pa: u64) {
    let Some(offset) = ipc_pa.checked_add(USER_BOOT_OFFSET as u64) else {
        return;
    };
    let Some(va) = crate::mmu::physmap_alias(offset) else {
        return;
    };
    let epoch = boot_epoch().unwrap_or(0);
    // SAFETY: `va` là alias physmap của RAM thật chứa Frame IPC buffer; 8 byte tại offset 640
    // nằm trong cùng trang 4 KiB vừa được loader zero (`write_page(ipc_pa, &[])`). Ghi đúng
    // một `u64` không chồng vùng header/MR/extra-caps/configure (< 640) mà phía user dùng.
    unsafe {
        core::ptr::write_volatile(va as *mut u64, epoch);
    }
}

// ---------------------------------------------------------------------------------------------
// DTB → (PA, compatible) → epoch
// ---------------------------------------------------------------------------------------------

fn read_from_dtb(dtb_pa: u64) -> Result<RtcInfo, RtcError> {
    let pa = translate_pa(dtb_pa).ok_or(RtcError::BadDtb)?;
    let mut header = [0u8; 40];
    // SAFETY: `pa` là PA của DTB do OpenSBI/QEMU truyền (đã được `bootinfo::detect` kiểm magic
    // trước đó); đọc đúng 40 byte header FDT, không giữ con trỏ sau khi trả.
    unsafe {
        core::ptr::copy_nonoverlapping(pa as *const u8, header.as_mut_ptr(), header.len());
    }
    if be32(&header, 0) != Some(FDT_MAGIC) {
        return Err(RtcError::BadDtb);
    }
    let totalsize = be32(&header, 4).ok_or(RtcError::BadDtb)? as usize;
    if totalsize < header.len() || totalsize > MAX_FDT_BYTES {
        return Err(RtcError::BadDtb);
    }
    // SAFETY: `totalsize` đã kiểm `>= 40` và `<= MAX_FDT_BYTES`; DTB nằm trong RAM vật lý.
    let bytes = unsafe { core::slice::from_raw_parts(pa as *const u8, totalsize) };
    let (node_pa, source) = find_rtc_node(bytes)?;
    let raw = read_time_regs(node_pa, source)?;
    let epoch = if source == GOLDFISH_COMPATIBLE {
        raw / NS_PER_SEC
    } else {
        raw
    };
    if epoch == 0 {
        return Err(RtcError::ZeroEpoch);
    }
    Ok(RtcInfo {
        epoch,
        pa: node_pa,
        source,
        raw,
    })
}

/// PA của DTB theo trạng thái MMU — cùng quy ước [`crate::bootinfo`].
fn translate_pa(dtb_pa: u64) -> Option<u64> {
    if dtb_pa == 0 {
        return None;
    }
    if crate::mmu::mmu_enabled() {
        crate::mmu::physmap_alias(dtb_pa)
    } else {
        Some(dtb_pa)
    }
}

/// Đọc thanh ghi thời gian của node đã khớp `compatible`; trả giá trị thô.
fn read_time_regs(base: u64, source: &'static str) -> Result<u64, RtcError> {
    if base == 0 || !base.is_multiple_of(4) {
        return Err(RtcError::BadReg);
    }
    // SAFETY: MMIO 32-bit little-endian của thiết bị RTC do DTB khai (`reg` đã kiểm căn 4).
    // Goldfish: LOW trước để QEMU chốt HIGH cùng thời điểm (tài liệu goldfish + QEMU
    // `hw/rtc/goldfish_rtc.c`); PL031: `RTC_DR` = giây kể từ epoch.
    let raw = unsafe {
        if source == GOLDFISH_COMPATIBLE {
            let low = core::ptr::read_volatile(base as *const u32);
            let high = core::ptr::read_volatile((base + 4) as *const u32);
            (u64::from(high) << 32) | u64::from(low)
        } else {
            u64::from(core::ptr::read_volatile(base as *const u32))
        }
    };
    Ok(raw)
}

/// `(PA, compatible)` của node RTC đầu tiên trong FDT; `NoNode` nếu cây không có.
fn find_rtc_node(data: &[u8]) -> Result<(u64, &'static str), RtcError> {
    if data.len() < 40 {
        return Err(RtcError::BadDtb);
    }
    let off_struct = be32(data, 8).ok_or(RtcError::BadDtb)? as usize;
    let off_strings = be32(data, 12).ok_or(RtcError::BadDtb)? as usize;
    let size_strings = be32(data, 32).ok_or(RtcError::BadDtb)? as usize;
    let size_struct = be32(data, 36).ok_or(RtcError::BadDtb)? as usize;
    let struct_end = off_struct
        .checked_add(size_struct)
        .ok_or(RtcError::BadDtb)?;
    let strings_end = off_strings
        .checked_add(size_strings)
        .ok_or(RtcError::BadDtb)?;
    if struct_end > data.len() || strings_end > data.len() || size_struct < 4 {
        return Err(RtcError::BadDtb);
    }
    let structs = &data[off_struct..struct_end];
    let strings = &data[off_strings..strings_end];

    // `cells[d]` = `#address-cells` của node ở độ sâu `d` (áp cho **con** của nó). Node gốc mặc
    // định 2 (cùng mặc định của parser chung `DEFAULT_CELLS`); mỗi node con thừa kế cha rồi có
    // thể ghi đè bằng prop của chính nó.
    let mut cells = [2u32; MAX_DEPTH + 1];
    let mut depth = 0usize;
    let mut started = false;
    let mut kind: Option<&'static str> = None;
    let mut reg: Option<&[u8]> = None;
    let mut pos = 0usize;

    loop {
        let token = be32(structs, pos).ok_or(RtcError::BadDtb)?;
        pos += 4;
        match token {
            FDT_BEGIN_NODE => {
                let name = cstr(structs, pos)?;
                pos = align4(pos.checked_add(name.len() + 1).ok_or(RtcError::BadDtb)?);
                if started {
                    depth += 1;
                    if depth > MAX_DEPTH {
                        return Err(RtcError::BadDtb);
                    }
                }
                started = true;
                cells[depth] = if depth == 0 { 2 } else { cells[depth - 1] };
                kind = None;
                reg = None;
            }
            FDT_PROP => {
                let len = be32(structs, pos).ok_or(RtcError::BadDtb)? as usize;
                let name_off = be32(structs, pos + 4).ok_or(RtcError::BadDtb)? as usize;
                pos = pos.checked_add(8).ok_or(RtcError::BadDtb)?;
                let value = structs.get(pos..pos + len).ok_or(RtcError::BadDtb)?;
                pos = align4(pos + len);
                let prop = cstr(strings, name_off)?;
                if prop == b"#address-cells" && len == 4 {
                    cells[depth] = be32(value, 0).ok_or(RtcError::BadDtb)?;
                } else if prop == b"compatible" {
                    kind = compatible_kind(value);
                } else if prop == b"reg" {
                    reg = Some(value);
                }
            }
            FDT_END_NODE => {
                if let (Some(k), Some(value)) = (kind, reg) {
                    let parent = if depth == 0 { 2 } else { cells[depth - 1] };
                    if let Some(base) = first_reg_base(value, parent) {
                        return Ok((base, k));
                    }
                    return Err(RtcError::BadReg);
                }
                if depth == 0 {
                    return Err(RtcError::NoNode);
                }
                depth -= 1;
            }
            FDT_NOP => {}
            FDT_END => return Err(RtcError::NoNode),
            _ => return Err(RtcError::BadDtb),
        }
    }
}

/// `compatible` có chứa một trong hai tên đã biết ⇒ trả tên chuẩn; ngược lại `None`.
fn compatible_kind(value: &[u8]) -> Option<&'static str> {
    for part in value.split(|&b| b == 0) {
        if part == GOLDFISH_COMPATIBLE.as_bytes() {
            return Some(GOLDFISH_COMPATIBLE);
        }
        if part == PL031_COMPATIBLE.as_bytes() {
            return Some(PL031_COMPATIBLE);
        }
    }
    None
}

/// Base của entry `reg` đầu tiên theo `#address-cells` của node **cha**.
fn first_reg_base(reg: &[u8], addr_cells: u32) -> Option<u64> {
    if addr_cells == 0 || addr_cells > 2 {
        return None;
    }
    let words = addr_cells as usize;
    if reg.len() < words * 4 {
        return None;
    }
    let mut base = 0u64;
    for index in 0..words {
        base = (base << 32) | u64::from(be32(reg, index * 4)?);
    }
    Some(base)
}

fn be32(bytes: &[u8], off: usize) -> Option<u32> {
    let raw = bytes.get(off..off + 4)?;
    Some(u32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]]))
}

fn cstr(bytes: &[u8], off: usize) -> Result<&[u8], RtcError> {
    let tail = bytes.get(off..).ok_or(RtcError::BadDtb)?;
    let len = tail.iter().position(|&b| b == 0).ok_or(RtcError::BadDtb)?;
    Ok(&tail[..len])
}

const fn align4(value: usize) -> usize {
    (value + 3) & !3
}
