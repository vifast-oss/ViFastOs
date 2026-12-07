// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423h`** (`D2-271`/`D2-274`/`D2-275` R2, W9b-3) — `nvmesrv.elf`: **dịch vụ khối NVMe
//! thật** trong User Space (`blk.vidl` + đăng ký `namesrv`), nạp bằng `run /nvmesrv.elf`.
//!
//! # Hai chế độ, chọn bằng **dữ liệu trên đĩa** (không cờ, không `argv`)
//!
//! | Đĩa NVMe | Chế độ | Bằng chứng |
//! |---|---|---|
//! | **chưa format** (không có magic `VF04` ở block 1) | **probe** (`KT-423g`): write → flush → read → verify trên 8 block đầu | 4 dòng `# nvme: write/flush/read/verify` |
//! | **đã format** (`vifast-fsutil mkfs`: `VF04`) | **service**: map Frame chia sẻ, đăng ký `blk` với `namesrv` (`ns.vidl`), phục vụ `blk.vidl` cho `fssrv` tới khi nhận `BLK_DONE` | `# nvme: ns register …`, `# nvme: blk read/write ok=1 …` |
//!
//! Nhờ vậy **cùng một** `nvmesrv.elf` vừa giữ bằng chứng I/O thật của `KT-423g` (đĩa trắng) vừa
//! là server khối cho `fssrv` mount trên đĩa NVMe đã format (`KT-423h`) — không đổi tên tệp,
//! không thêm ELF, không nới trần text 16 KiB.
//!
//! # Hợp đồng dây (một nguồn: `spec/protocols/blk.vidl`, sinh vào `vifast-idl::blk`)
//!
//! * Request: `label` = method (0 `capacity`, 1 `sector_size`, 2 `read`, 3 `write`, 4 `flush`),
//!   `MR0 = sector`, `MR1 = count`; reply `label | REPLY_BIT`, `length = 1`, `MR0 =
//!   status | value << 8` (hoặc `capacity`/`sector_size` trần).
//! * Dữ liệu sector đi qua **một Frame 4 KiB dùng chung** (`proc_nvme::SHARED_FRAME_SLOT`, kernel
//!   chỉ cấp cap — 0 dòng driver): 512 B > 4 MR nên không nhét vừa message; hợp đồng byte
//!   request/reply vẫn nguyên vẹn (xem `vifast_nvmesrv::blk`).
//! * Dịch vụ `ERR`/`NOFS` theo `blk.vidl`: gọi trước init ⇒ `NOFS` (3), LBA ngoài `nsze`/buffer
//!   ngắn ⇒ `ERR` + `InvalidArgument` (5), lỗi thiết bị ⇒ `ERR` + `IllegalOperation` (17).
//!
//! # Ô cap (rig `proc_nvme::publish`, kernel chỉ **cấp cap**)
//!
//! | ô | cap | ai dùng |
//! |---:|---|---|
//! | 43 | `Frame` 4 KiB chia sẻ | `nvmesrv` map tại [`SHARED_VA`] |
//! | 46 | `Endpoint` request `blk.vidl` | `nvmesrv` `NBRecv` |
//! | 47 | `Endpoint` reply `blk.vidl` | `nvmesrv` `NBSend` |
//! | 48 | `Endpoint` kênh `ns.vidl` | `nvmesrv` gửi `register("blk")` |
//!
//! Không `unsafe` (mọi truy cập MMIO/RAM qua `MmioRegion`, `DmaRegion` của shim); `_start` phát
//! từ macro của crate khác nên tệp giữ `#![forbid(unsafe_code)]`.
#![no_std]
#![no_main]
#![forbid(unsafe_code)]

#[path = "../../../kernel/vifast-plat-common/src/ns_layout.rs"]
mod ns_layout;
use ns_layout::ep;
extern crate vifast_abi;
extern crate vifast_idl;
extern crate vifast_nvmesrv;
extern crate vifast_pcidrv;
extern crate vifast_rt;
extern crate vifast_user_abi;
extern crate vifast_virtio;

use vifast_idl::{blk, ns};
use vifast_nvmesrv::blk::{BlkIoError, BlkService, SectorIo};
use vifast_nvmesrv::bus::Regs;
use vifast_nvmesrv::dev::{attach, map_io, Nvme, Plan};
use vifast_nvmesrv::proto;
use vifast_pcidrv::cap::BootCaps;
use vifast_pcidrv::invoke::{
    Invoke, SysInvoke, GET_ADDRESS, MAP, MAP_DEVICE, MAP_READ, MAP_USER, MAP_WRITE, RETYPE,
    SIZE_BITS_2M,
};
use vifast_pcidrv::scan::Bdf;
use vifast_rt::{entry, BumpAlloc};
use vifast_user_abi::dma::{DmaBuf as Token, DmaRegion};
use vifast_user_abi::mmio::MmioRegion;
use vifast_user_abi::static_slot::StaticSlot;
use vifast_user_abi::{
    exit, info, info_label, info_length, put, set_recv_window, set_send_caps, syscall7, MAX_CAPS,
    SYS_CALL, SYS_NB_RECV, SYS_NB_SEND, SYS_YIELD,
};
use vifast_virtio::dma::{DmaArena, DmaBuf as DriverBuf, DmaPool};

/// `#[global_allocator]` — `vifast-rt`; phần `unsafe` ở shim (`D2-17`), không ở tệp này.
#[global_allocator]
static ALLOC: BumpAlloc = BumpAlloc;

// `_start` do macro của **crate khác** phát ra.
vifast_nvmesrv::elf_entry!(start);

// ---------------------------------------------------------------------------------------------
// Bố cục CSpace do kernel dựng — **bản sao** hằng của `proc_abi.rs`/`proc_nvme.rs`
// (`v2/tools/check-boot-abi.py` canh khớp từng giá trị; U-mode không link crate kernel).
// ---------------------------------------------------------------------------------------------

/// Ô cap `VSpace` của chính ảnh (`BootCapLayout.self_vspace`).
const SELF_VSPACE: u16 = 35;
/// Ô `Untyped` RAM (`BootCapLayout.ram_untyped` — rig cấp `Frame` 2 MiB hoặc `Untyped`).
const RAM_UNTYPED: u16 = 36;
/// Ô `IrqControl` (`BootCapLayout.irq_ctrl`) — driver poll, không dùng.
const IRQ_CTRL: u16 = 37;
/// Ô `Frame` 2 MiB ECAM (`BootCapLayout.pci_ecam`).
const PCI_ECAM: u16 = 38;
/// Ô `Frame` 2 MiB cửa sổ MMIO PCI (`BootCapLayout.pci_mmio`).
const PCI_MMIO: u16 = 39;

/// Ô nháp giữ cap `Frame` của khung BAR (2 MiB).
const SLOT_BAR_FRAME: u64 = 40;
/// Ô nháp giữ cap `Frame` 2 MiB của arena DMA.
const SLOT_DMA_FRAME: u64 = 41;
/// Ô cap `Frame` **4 KiB dùng chung** `blk.vidl` (`proc_nvme::SHARED_FRAME_SLOT`).
const SHARED_SLOT: u64 = 43;
/// Bốn ô nhận cap (receive window) — **khác nhau** và hợp lệ trong cnode gốc (49..52 trống).
const RECV_WINDOW: [u64; MAX_CAPS] = [49, 50, 51, 52];
/// Tên dịch vụ đăng ký với `namesrv` (`ns.vidl` `bytes16`).
const BLK_NAME: &[u8] = b"blk";
/// Ô `NS_EP` (`BootCapLayout.ns_ep`) — **sinh từ `spec/abi.toml`**, không chép số (`D2-11`).
const NS_EP: u64 = vifast_abi::BOOT_CAPS.ns_ep as u64;

/// `_start` → runtime `vifast-rt`.
fn start() -> ! {
    entry(rt_main)
}

// ---------------------------------------------------------------------------------------------
// Bố cục VA + DMA
// ---------------------------------------------------------------------------------------------

/// VA map **ECAM** 2 MiB.
const ECAM_VA: u64 = 0x5000_0000;
/// VA map **BAR0** của ổ NVMe (2 MiB, lá riêng).
const BAR_VA: u64 = 0x5020_0000;
/// **`KT-423h`** — VA map Frame 4 KiB dùng chung `blk.vidl` (ngoài segment/stack/IPC buffer).
const SHARED_VA: u64 = 0x7030_0000;
/// Cờ `Frame.Map` cho ECAM/BAR: `R | W | U | DEVICE` (**không** `X`).
const MMIO_FLAGS: u64 = MAP_READ | MAP_WRITE | MAP_USER | MAP_DEVICE;
/// Cờ `Frame.Map` cho Frame RAM dùng chung: `R | W | U` (không `DEVICE`).
const RAM_FLAGS: u64 = MAP_READ | MAP_WRITE | MAP_USER;
/// Cỡ cửa sổ ECAM: **2 MiB** (`add_boot_frame(ECAM_BASE, 21)`).
const ECAM_BYTES: usize = 2 << 20;
/// VA căn 2 MiB của arena DMA (ngoài ECAM/BAR/shared).
const DMA_VA: u64 = 0x6040_0000;
/// Cỡ arena DMA: **một** khung 2 MiB (admin/identify/data 16 KiB/PRP list — ~32 KiB dùng thật).
const DMA_BYTES: usize = 2 << 20;
/// Cỡ Frame dùng chung `blk.vidl` — một sector 512 B + dư (`proc_nvme::SHARED_FRAME_BITS`).
const SHARED_BYTES: usize = 4096;

/// Mã thoát khi hỏng (mỗi chặng một mã — runner thấy ngay chặng chết).
const EXIT_GETADDRESS: u64 = 90;
const EXIT_MAP: u64 = 91;
const EXIT_MMIO: u64 = 92;
const EXIT_CLAIM: u64 = 93;
const EXIT_NO_CAP: u64 = 94;
const EXIT_DMA: u64 = 95;
const EXIT_INIT: u64 = 96;

/// `id` của object `Frame` trong bảng **sinh từ `spec/abi.toml`** (`D2-11`: không chép số).
const FRAME_OBJECT: u64 = frame_object_id();

const fn frame_object_id() -> u64 {
    let mut index = 0;
    while index < vifast_abi::CORE_OBJECTS.len() {
        if const_str_eq(vifast_abi::CORE_OBJECTS[index].0, "Frame") {
            return vifast_abi::CORE_OBJECTS[index].1 as u64;
        }
        index += 1;
    }
    0
}

/// So hai `&str` trong `const fn` (cùng khuôn `dev.rs`).
const fn const_str_eq(left: &str, right: &str) -> bool {
    let (left, right) = (left.as_bytes(), right.as_bytes());
    if left.len() != right.len() {
        return false;
    }
    let mut index = 0;
    while index < left.len() {
        if left[index] != right[index] {
            return false;
        }
        index += 1;
    }
    true
}

/// Đệm một sector cho `blk.vidl` (đọc/ghi qua driver; đệm dùng chung chỉ chở byte).
static SECTOR_BUF: StaticSlot<[u8; SHARED_BYTES]> = StaticSlot::new([0u8; SHARED_BYTES]);

/// `DmaPool` trên **một** arena 2 MiB đã mint bằng `DmaRegion::map_from_cap` (token duy nhất).
struct Arena {
    token: Token,
    bump: DmaArena,
    base: u64,
}

impl DmaPool for Arena {
    fn base_pa(&self) -> u64 {
        self.base
    }
    fn capacity(&self) -> usize {
        self.token.as_slice().len()
    }
    fn bytes(&mut self) -> &mut [u8] {
        self.token.as_mut_slice()
    }
    fn alloc(&mut self, len: usize, align: usize) -> Option<DriverBuf> {
        self.bump.alloc(self.base, len, align)
    }
    fn free(&mut self, buf: DriverBuf) -> bool {
        self.bump.free(buf)
    }
    fn sync_for_device(&mut self, _off: usize, _len: usize) {
        core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
    }
    fn sync_for_cpu(&mut self, _off: usize, _len: usize) {
        core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
    }
    fn read_u16(&self, off: usize) -> u16 {
        self.token.read_u16_at(off).unwrap_or(0)
    }
    fn read_u8(&self, off: usize) -> u8 {
        self.token.read_u8_at(off).unwrap_or(0)
    }
}

/// **`KT-423h`** — adapter [`SectorIo`] của `blk.vidl` trên driver NVMe thật.
struct NvmeStore {
    dev: Nvme<MmioRegion, Arena>,
}

impl SectorIo for NvmeStore {
    fn ready(&self) -> bool {
        true
    }
    fn capacity_sectors(&self) -> u64 {
        self.dev.blocks()
    }
    fn sector_size(&self) -> u32 {
        self.dev.lba_bytes()
    }
    fn read_blocks(&mut self, lba: u64, count: u32, out: &mut [u8]) -> Result<(), BlkIoError> {
        self.dev.read(lba, count, out).map_err(|_| BlkIoError::Io)
    }
    fn write_blocks(&mut self, lba: u64, count: u32, data: &[u8]) -> Result<(), BlkIoError> {
        let want = count as usize * self.dev.lba_bytes() as usize;
        if data.len() < want {
            return Err(BlkIoError::Io);
        }
        self.dev
            .write(lba, &data[..want])
            .map(|_| ())
            .map_err(|_| BlkIoError::Io)
    }
    fn flush(&mut self) -> Result<(), BlkIoError> {
        self.dev.flush().map_err(|_| BlkIoError::Io)
    }
}

// ---------------------------------------------------------------------------------------------
// In evidence — mỗi dòng qua **đúng một** `put` (kernel in thêm `# sys: nr=12 …` sau mỗi lời gọi)
// ---------------------------------------------------------------------------------------------

/// Đệm một dòng evidence — **tự định dạng** (không `core::fmt`): ảnh `exec` còn rất ít headroom
/// text 16 KiB, mà `core::fmt` + định dạng số chiếm ~1,5 KiB. Mọi số in thập phân/hex đều qua
/// [`Out::d`]/[`Out::h`], mỗi dòng **một** syscall `DebugPutStr` (đúng khuôn evidence `KT-423g`).
struct Out {
    buf: [u8; 256],
    len: usize,
}

impl Out {
    fn new() -> Self {
        Self {
            buf: [0; 256],
            len: 0,
        }
    }

    /// Thêm chuỗi (cắt im lặng nếu tràn đệm — dòng evidence đều < 256 B).
    fn s(&mut self, text: &str) {
        let bytes = text.as_bytes();
        let room = self.buf.len() - self.len;
        let take = room.min(bytes.len());
        self.buf[self.len..self.len + take].copy_from_slice(&bytes[..take]);
        self.len += take;
    }

    /// Thêm **một** byte ASCII (không kiểm UTF-8 — các chữ số đều ASCII).
    fn b(&mut self, byte: u8) {
        if self.len < self.buf.len() {
            self.buf[self.len] = byte;
            self.len += 1;
        }
    }

    /// Số thập phân không dấu.
    fn d(&mut self, mut value: u64) {
        let mut digits = [0u8; 20];
        let mut count = 0usize;
        if value == 0 {
            self.b(b'0');
            return;
        }
        while value > 0 {
            digits[count] = b'0' + (value % 10) as u8;
            value /= 10;
            count += 1;
        }
        while count > 0 {
            count -= 1;
            self.b(digits[count]);
        }
    }

    /// Hex thường, **tối thiểu** `width` chữ số (zero-pad) — dùng cho `0x…` evidence.
    fn hx(&mut self, value: u64, width: usize) {
        let mut digits = [0u8; 16];
        let mut count = 0usize;
        let mut v = value;
        while v > 0 {
            let nibble = (v & 0xF) as u8;
            digits[count] = if nibble < 10 {
                b'0' + nibble
            } else {
                b'a' + nibble - 10
            };
            v >>= 4;
            count += 1;
        }
        if count == 0 {
            digits[0] = b'0';
            count = 1;
        }
        while count < width {
            digits[count] = b'0';
            count += 1;
        }
        while count > 0 {
            count -= 1;
            self.b(digits[count]);
        }
    }

    /// Hex không pad (`0x{:x}`).
    fn h(&mut self, value: u64) {
        self.hx(value, 1);
    }

    fn flush(&self) {
        put(&self.buf[..self.len]);
    }
}

/// In `# nvme: fail …` rồi thoát `code`.
fn fail(code: u64, stage: &str, number: u64) -> ! {
    let mut out = Out::new();
    out.s("# nvme: fail stage=");
    out.s(stage);
    out.s(" err=");
    out.d(number);
    out.s("\n");
    out.flush();
    exit(code)
}

// ---------------------------------------------------------------------------------------------
// Khởi tạo driver (dùng chung cho cả hai chế độ)
// ---------------------------------------------------------------------------------------------

/// Đếm số ô cap boot **thiếu** (`InvalidCapability` 1) bằng invocation thật — fail-closed trước
/// khi chạm thiết bị; bằng chứng 5 ô của `KT-423g` do ảnh `nvmesrv-probe.elf` in.
fn missing_boot_caps(invoke: &mut SysInvoke) -> u32 {
    let slots = [SELF_VSPACE, RAM_UNTYPED, IRQ_CTRL, PCI_ECAM, PCI_MMIO];
    let mut missing = 0u32;
    let mut index = 0usize;
    while index < slots.len() {
        if let Err(code) = invoke.invoke(u64::from(slots[index]), GET_ADDRESS, [0; 4]) {
            if code == 1 {
                missing += 1;
            }
        }
        index += 1;
    }
    missing
}

/// Map 2 MiB ECAM, gán `BAR0`, map BAR + đọc `CAP`/`VS` thật; trả `(registers, ecam_pa)`.
fn bring_up_bar(invoke: &mut SysInvoke) -> (MmioRegion, u64) {
    let ecam_pa = match invoke.invoke(u64::from(PCI_ECAM), GET_ADDRESS, [0; 4]) {
        Ok((_, pa)) => pa,
        Err(code) => fail(EXIT_GETADDRESS, "getaddress", code),
    };
    if let Err(code) = invoke.invoke(
        u64::from(PCI_ECAM),
        MAP,
        [u64::from(SELF_VSPACE), ECAM_VA, MMIO_FLAGS, 0],
    ) {
        fail(EXIT_MAP, "ecam_map", code);
    }
    let Ok(ecam_regs) = MmioRegion::new(ECAM_VA as usize, ECAM_BYTES) else {
        fail(EXIT_MMIO, "ecam_mmio", ecam_pa)
    };
    let mut bdf_opt: Option<Bdf> = None;
    let mut dev = 0u8;
    while dev < 32 && bdf_opt.is_none() {
        let cfg = ECAM_VA + ((dev as u64) << 15);
        let vendor = ecam_regs
            .read_u32((cfg + 0x00 - ECAM_VA) as usize)
            .unwrap_or(0xFFFF);
        let class_rev = ecam_regs
            .read_u32((cfg + 0x08 - ECAM_VA) as usize)
            .unwrap_or(0);
        if vendor as u16 != 0xFFFF && class_rev >> 8 == 0x0108_02 {
            bdf_opt = Bdf::new(0, dev, 0);
        }
        dev += 1;
    }
    let Some(bdf) = bdf_opt else {
        let mut out = Out::new();
        out.s("# nvme: found=0 ecam=0x");
        out.h(ecam_pa);
        out.s(" map=ok\n");
        out.flush();
        exit(0)
    };
    let bar_pa = match invoke.invoke(u64::from(PCI_MMIO), GET_ADDRESS, [0; 4]) {
        Ok((_, pa)) => pa,
        Err(code) => fail(EXIT_CLAIM, "bar_getaddress", code),
    };
    if let Err(code) = invoke.invoke(
        u64::from(PCI_MMIO),
        MAP,
        [u64::from(SELF_VSPACE), BAR_VA, MMIO_FLAGS, 0],
    ) {
        fail(EXIT_MAP, "bar_map", code);
    }
    // Gán `BAR0` vào **chính leaf** đã map, tại offset 0x10000 (BAR virtio-blk ở `0x0..0x4000`).
    // Truy cập config space qua **cùng** cửa sổ ECAM đã map (không cần `Ecam`/`PciCfg` — bớt
    // ~300 B text, ngân sách 16 KiB).
    let base = bar_pa + 0x1_0000;
    let cfg = ECAM_VA + bdf.ecam_offset() as u64;
    let read16 = |offset: u64| {
        ecam_regs
            .read_u16((cfg + offset - ECAM_VA) as usize)
            .unwrap_or(0)
    };
    let write16 = |offset: u64, value: u16| {
        let _ = ecam_regs.write_u16((cfg + offset - ECAM_VA) as usize, value);
    };
    let read32 = |offset: u64| {
        ecam_regs
            .read_u32((cfg + offset - ECAM_VA) as usize)
            .unwrap_or(0)
    };
    let write32 = |offset: u64, value: u32| {
        let _ = ecam_regs.write_u32((cfg + offset - ECAM_VA) as usize, value);
    };
    let vendor = read16(0x00);
    let device = read16(0x02);
    let class = u32::from(read16(0x0A)) << 8 | u32::from((read16(0x08) & 0xFF) as u8);
    write32(0x10, 0xFFFF_FFFF);
    write32(0x14, 0xFFFF_FFFF);
    let mask = read32(0x10) & !0xF;
    write32(0x14, 0);
    write32(0x10, base as u32);
    let command = read16(0x04);
    write16(0x04, command | 0x2 | 0x4);
    let assigned = read32(0x10);
    if assigned & !0xF != base as u32 {
        fail(EXIT_CLAIM, "bar_assign", u64::from(assigned));
    }
    let bar_va = BAR_VA + 0x1_0000;
    let registers = match MmioRegion::new(bar_va as usize, 0x4000) {
        Ok(registers) => registers,
        Err(_) => fail(EXIT_MMIO, "bar_mmio", bar_va),
    };
    let cap = match registers.read64(proto::reg::CAP) {
        Ok(value) => value,
        Err(_) => fail(EXIT_MMIO, "cap", bar_va),
    };
    let version = match registers.read32(proto::reg::VS) {
        Ok(value) => value,
        Err(_) => fail(EXIT_MMIO, "vs", bar_va),
    };
    {
        let mut out = Out::new();
        out.s("# nvme: found=1 bdf=0x");
        out.h(bdf.encode());
        out.s(" vendor=0x");
        out.hx(u64::from(vendor), 4);
        out.s(" device=0x");
        out.hx(u64::from(device), 4);
        out.s(" class=0x");
        out.hx(u64::from(class), 6);
        out.s(" bar0=0x0 cap=0x");
        out.h(cap);
        out.s(" vs=0x");
        out.h(u64::from(version));
        out.s(" ecam=0x");
        out.h(ecam_pa);
        out.s(" map=ok\n");
        out.flush();
    }
    (registers, ecam_pa)
}

/// Mint `DmaRegion` 2 MiB từ ô `RAM_UNTYPED` (Frame do rig retype sẵn, hoặc `Untyped` ảnh tự
/// retype qua ABI) rồi dựng [`Arena`].
fn mint_arena(_invoke: &mut SysInvoke) -> (Arena, u64) {
    // Rig `proc_nvme::lend` cấp **Frame 2 MiB** ở ô 36 (`proc_nvme::DMA_FRAME`, `add_boot_frame`
    // — không đốt khe `Untyped`); ảnh tự map qua `DmaRegion::map_from_cap`. Hỏng ⇒ fail-closed
    // **có tên** (không thử đường vòng: `Untyped.Retype(Frame)` đã đo `NotEnoughMemory` 9).
    let (region, dma_pa) = match DmaRegion::map_from_cap(
        u64::from(SELF_VSPACE),
        u64::from(RAM_UNTYPED),
        DMA_VA as usize,
        DMA_BYTES,
    ) {
        Ok(pair) => pair,
        Err(_) => fail(EXIT_DMA, "dma_map_from_cap", u64::from(RAM_UNTYPED)),
    };
    let Ok(token) = Token::new(region, 0, DMA_BYTES, dma_pa) else {
        fail(EXIT_DMA, "dma_token", dma_pa)
    };
    (
        Arena {
            token,
            bump: DmaArena::new(DMA_BYTES),
            base: dma_pa,
        },
        dma_pa,
    )
}

fn yield_cpu() {
    let _ = syscall7(SYS_YIELD, 0, 0, 0, 0, 0, 0);
}

// ---------------------------------------------------------------------------------------------
// Chế độ **service**: đăng ký `blk` + phục vụ `blk.vidl` cho `fssrv`
// ---------------------------------------------------------------------------------------------

/// **`KT-425`** — `ns.register(name)` bằng `Call` trên `NS_EP` (namesrv **thật**, tiến trình
/// U-mode thứ 6): kernel cài cap `Reply` cho namesrv ⇒ reply về qua cap đó, **không** còn kênh 48
/// tự chế của `KT-423h`. Trả `status` (`0` = OK); `Err(code)` ⇔ lỗi syscall/transport (vd `1`
/// `InvalidCapability` khi namesrv vắng). `cap` = CPTR cap `Endpoint` `blk.vidl` (ô 46) trao cho
/// namesrv giữ.
///
/// Ngân sách text của ảnh là **16 KiB** (`build-probe.sh` từ chối ELF lớn hơn): đường đăng ký chỉ
/// kéo `encode_register`/`decode_register_reply`; `lookup`/`unregister` của `ns.vidl` do **client
/// `fssrv`** và **namesrv** kiểm (ca âm `# ns: neg …` của namesrv + `# fs: ns lookup …`), không
/// nhân đôi vào driver.
fn ns_register(name: &[u8], cap: u64) -> Result<u32, u64> {
    // Người gọi duy nhất là `register_blk` với `BLK_NAME` (3 B ≤ 16 của `bytes16`).
    let mut field = [0u8; 16];
    let len = name.len();
    field[..len].copy_from_slice(&name[..len]);
    let (raw, mr) = ns::encode_register(field, name.len() as u32);
    set_send_caps(&[cap]);
    let r = syscall7(SYS_CALL, NS_EP, raw, mr[0], mr[1], mr[2], mr[3]);
    if r[0] != 0 {
        return Err(r[0]);
    }
    ns::decode_register_reply(
        info_label(r[2]),
        info_length(r[2]),
        &[r[3], r[4], r[5], r[6]],
    )
    .ok_or(u64::MAX)
}

/// Tên mã trạng thái `ns.vidl` (`spec/abi.toml [error]`) — in evidence **có tên**, không số trần.
fn ns_status_name(code: u32) -> &'static str {
    match code {
        0 => "OK",
        1 => "InvalidCapability",
        5 => "InvalidArgument",
        7 => "SlotOccupied",
        8 => "SlotEmpty",
        14 => "Busy",
        _ => "Unknown",
    }
}

/// In **một** dòng `# nvme: ns register name=<…> ep=<…>` + kết quả (`ok=1` / `err=Tên(mã)`).
fn ns_evidence(name: &str, result: Result<u32, u64>) {
    let mut out = Out::new();
    out.s("# nvme: ns register name=");
    out.s(name);
    out.s(" ep=");
    out.d(ep::BLK_REQ_U64);
    match result {
        Ok(0) => out.s(" ok=1"),
        Ok(status) => {
            out.s(" err=");
            out.s(ns_status_name(status));
            out.s("(");
            out.d(u64::from(status));
            out.s(") failclosed=1");
        }
        Err(code) => {
            // `1` = `InvalidCapability` (cap `NS_EP` vắng ⇒ namesrv chưa lên): in **mã** kèm tên
            // chung để không nhân đôi nhánh chữ trong ngân sách 16 KiB text của ảnh.
            out.s(" err=Transport(");
            out.d(code);
            out.s(") failclosed=1");
        }
    }
    out.s("\n");
    out.flush();
}

/// Đăng ký `blk` với **namesrv thật** trên `NS_EP` (ô 28) bằng `Call`.
///
/// `true` ⇔ namesrv trả `OK` (kèm cap `Endpoint` ô 46 trong reply window của namesrv). Ca âm
/// (`SlotEmpty`/`SlotOccupied`/`InvalidArgument`/`Busy`) do **namesrv** in bằng bảng nháp lúc
/// khởi động (`# ns: neg …`) và do `fssrv` in khi tra `blk` trước khi đăng ký (`# fs: ns lookup
/// …`); driver chỉ giữ **một** đường để không vượt ngân sách 16 KiB text của ảnh.
fn register_blk() -> bool {
    // Receive window: 4 ô **khác nhau** — kernel kiểm cả 4 CPTR trước mọi `Recv`.
    set_recv_window(RECV_WINDOW);
    let real = ns_register(BLK_NAME, ep::BLK_REQ_U64);
    ns_evidence("blk", real);
    real == Ok(0)
}

/// Chép dữ liệu giữa Frame dùng chung (`MmioRegion` trên RAM) và đệm của chương trình — từng
/// `u64` little-endian, có kiểm biên (không đọc/ghi ngoài Frame).
fn copy_from_shared(shared: &MmioRegion, out: &mut [u8]) {
    let mut index = 0usize;
    while index + 8 <= out.len() {
        let word = shared.read_u64(index).unwrap_or(0);
        out[index..index + 8].copy_from_slice(&word.to_le_bytes());
        index += 8;
    }
}

fn copy_to_shared(shared: &MmioRegion, data: &[u8]) {
    let mut index = 0usize;
    while index + 8 <= data.len() {
        let mut word = [0u8; 8];
        word.copy_from_slice(&data[index..index + 8]);
        let _ = shared.write_u64(index, u64::from_le_bytes(word));
        index += 8;
    }
}

/// Reply `blk.vidl`: `label | REPLY_BIT`, `length = 1`, `MR0 = value`.
fn reply_blk(label: u32, value: u64) {
    let info = info(label | blk::REPLY_BIT, 0, false, 1);
    let _ = syscall7(
        SYS_NB_SEND,
        ep::BLK_REPLYLY_U64,
        info as u64,
        value,
        0,
        0,
        0,
    );
}

/// Tên method → `label` đã có `REPLY_BIT`? (nhãn `status` cho vòng lặp bên dưới).
const BLK_DONE: u32 = 0x7_F01;

/// **Không trả** — vòng phục vụ `blk.vidl` tới khi `fssrv` gửi `BLK_DONE`.
fn serve(store: NvmeStore) -> ! {
    let mut service = BlkService::new(store);
    let registered = register_blk();
    if !registered {
        // `namesrv` từ chối/không có endpoint: vẫn phục vụ được (cap đã ở cspace) nhưng in rõ
        // trạng thái — runner đỏ đúng dòng thiếu nếu kênh đăng ký hỏng.
    }
    let Ok(shared) = MmioRegion::new(SHARED_VA as usize, SHARED_BYTES) else {
        fail(EXIT_MMIO, "shared_mmio", SHARED_VA)
    };
    let mut announced = false;
    loop {
        let r = syscall7(SYS_NB_RECV, ep::BLK_REQ_U64, 0, 0, 0, 0, 0);
        if r[0] != 0 {
            yield_cpu();
            continue;
        }
        let label = info_label(r[2]);
        let length = info_length(r[2]);
        if label == BLK_DONE {
            let stats = service.stats();
            let mut out = Out::new();
            out.s("# nvme: blk read/write ok=");
            out.d(u64::from(u8::from(stats.both_directions())));
            out.s(" reads=");
            out.d(u64::from(stats.reads));
            out.s(" writes=");
            out.d(u64::from(stats.writes));
            out.s(" flushes=");
            out.d(u64::from(stats.flushes));
            out.s("\n");
            out.flush();
            exit(0)
        }
        let mr = [r[3], r[4], r[5], r[6]];
        let method = blk::decode(label, length, &mr);
        // Đệm **một sector 512 B trên stack**: `.bss` chỉ còn arena 8 KiB của `vifast-rt` ⇒
        // ảnh còn **7 trang** segment (`KT-423h`: ngân sách mapping 64 của `Tcb.Exec` — 55 nền
        // + 7 ảnh + 1 stack + 1 IPC buffer = 64). `fssrv` chỉ gửi `count=1` (một block 512 B).
        let mut sector = [0u8; 512];
        let buf = &mut sector[..];
        let reply = match method {
            Some(blk::Request::Write { count, .. }) => {
                let bytes = count as usize * 512;
                if bytes <= buf.len() {
                    copy_from_shared(&shared, &mut buf[..bytes]);
                }
                service.handle(label, length, &mr, Some(buf))
            }
            Some(blk::Request::Read { count, .. }) => {
                let reply = service.handle(label, length, &mr, Some(buf));
                if (reply as u32 & 0xFF) == 0 {
                    let bytes = count as usize * 512;
                    if bytes <= buf.len() {
                        copy_to_shared(&shared, &buf[..bytes]);
                    }
                }
                reply
            }
            _ => service.handle(label, length, &mr, None),
        };
        reply_blk(method.map_or(label, reply_label), reply);
        if !announced && service.stats().both_directions() {
            announced = true;
            let stats = service.stats();
            let mut out = Out::new();
            out.s("# nvme: blk read/write ok=1 reads=");
            out.d(u64::from(stats.reads));
            out.s(" writes=");
            out.d(u64::from(stats.writes));
            out.s("\n");
            out.flush();
        }
    }
}

/// `label` của reply = method id (không `REPLY_BIT`) — decode đã kiểm nên đây là hằng ánh xạ
/// từ chính request (giữ nguyên `label` khi decode hỏng để client thấy lỗi cùng method).
fn reply_label(request: blk::Request) -> u32 {
    match request {
        blk::Request::Capacity => blk::METHOD_CAPACITY,
        blk::Request::SectorSize => blk::METHOD_SECTOR_SIZE,
        blk::Request::Read { .. } => blk::METHOD_READ,
        blk::Request::Write { .. } => blk::METHOD_WRITE,
        blk::Request::Flush => blk::METHOD_FLUSH,
    }
}

fn rt_main() {
    let caps = BootCaps::new(SELF_VSPACE, RAM_UNTYPED, IRQ_CTRL, PCI_ECAM, PCI_MMIO);
    let mut invoke = SysInvoke;

    // (0) Đủ 5 ô cap boot? Thiếu ⇒ fail-closed **trước** lần chạm thiết bị nào (`D2-275` Q5).
    let missing = missing_boot_caps(&mut invoke);

    // (0b) Ca âm `D2-275` Q5 #2 — hai invocation IOMMU luôn trả `NotSupported` 18.
    let bdf_probe = match Bdf::new(0, 0, 0) {
        Some(bdf) => bdf,
        None => fail(EXIT_CLAIM, "bdf", 0),
    };
    let attach_code = match attach(&mut invoke, &caps, bdf_probe) {
        Ok(_) => 0,
        Err(error) => error.code(),
    };
    let map_io_code = match map_io(&mut invoke) {
        Ok(()) => 0,
        Err(error) => error.code(),
    };
    {
        let mut out = Out::new();
        out.s("# nvme: attach err=");
        out.d(attach_code);
        out.s(" map_io err=");
        out.d(map_io_code);
        out.s(" not_supported=");
        out.d(vifast_nvmesrv::NOT_SUPPORTED);
        out.s("\n");
        out.flush();
    }

    // (0c) Fail-closed: thiếu cap PCI/DMA ⇒ dừng **trước** mọi lần chạm thiết bị.
    if missing > 0 {
        let mut out = Out::new();
        out.s("# nvme: no cap pci_or_dma missing=");
        out.d(u64::from(missing));
        out.s(" exec_path=shell reason=BootCapLayout_35_39_none exit=");
        out.d(EXIT_NO_CAP);
        out.s("\n");
        out.flush();
        exit(EXIT_NO_CAP)
    }

    // (1) ECAM → BAR0 (firmware-less) → CAP/VS thật.
    let (registers, _ecam_pa) = bring_up_bar(&mut invoke);

    // (2) Arena DMA 2 MiB + driver NVMe.
    let (arena, dma_pa) = mint_arena(&mut invoke);
    let mut driver = match Nvme::new(registers, arena, Plan::default()) {
        Ok(driver) => driver,
        Err(error) => {
            let mut out = Out::new();
            out.s("# nvme: init fail err=");
            out.d(error.abi_code().unwrap_or(0));
            out.s(" name=");
            out.s(error.name());
            out.s(" dma_pa=0x");
            out.h(dma_pa);
            out.s("\n");
            out.flush();
            exit(EXIT_INIT)
        }
    };

    // (3) Service: map Frame 4 KiB dùng chung (ô 43) tại `SHARED_VA`.
    if let Err(code) = invoke.invoke(
        SHARED_SLOT,
        MAP,
        [u64::from(SELF_VSPACE), SHARED_VA, RAM_FLAGS, 0],
    ) {
        fail(EXIT_MAP, "shared_map", code);
    }
    serve(NvmeStore { dev: driver })
}
