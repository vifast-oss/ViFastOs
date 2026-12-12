// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`Q-11`** — **nấc A** của hotplug PCIe trên QEMU `virt` riscv64: phát hiện **mức cầu/thiết bị**
//! (không driver, không cấp động tài nguyên).
//!
//! # Đường đi (một lần, có trần, trước khi shell lên)
//!
//! 1. Quét **bus 0** tìm `pcie-root-port` cold-plug: header kiểu 1 + PCIe capability có
//!    `Slot Implemented` + port type **root port** (4) + `Slot Capabilities.HPC`. Không có cầu ⇒ in
//!    `# hotplug: fail-closed reason=no-rootport` rồi đi tiếp (0 PANIC, 0 treo).
//! 2. Bật `Slot Control.HPIE|PDCE` ([`wire::enable_slot_hotplug`]) và xoá sự kiện cũ; in marker
//!    `# hotplug: wait slot=<n> pds=0 dllla=0 wait_ms=<n>` để harness (HMP `device_add`) gửi thiết bị.
//! 3. Chờ **có trần** [`WAIT_MS`] (timebase 10 MHz, poll `Slot Status.PDS` + `Link Status.DLLLA`
//!    mỗi mili-giây). Không có MSI (`-machine virt,aia=none`) nên đường này **không** dùng ngắt —
//!    QEMU vẫn bắn INTx của root port nhưng kernel chỉ cần poll; ack `PDC|ABP|DLLSC` để hạ đường.
//! 4. Lập trình cầu: `secondary = subordinate = 1`, `command.MEMORY` (QEMU chỉ map cửa sổ khi bit
//!    này bật), cửa sổ memory 32-bit + cửa sổ **prefetchable 64-bit** phủ **leaf 0** của hai cửa sổ
//!    MMIO runtime ([`crate::pci::PCI_MAP_LEAF_BYTES`]) — đọc lại từ config, không tin giá trị ghi.
//! 5. `discover` **bus 0..=1** với policy leaf 0 ([`crate::pci::discover_behind_bridge`]): gán BAR
//!    cho thiết bị sau cầu, đọc lại BAR; kiểm BAR nằm trong cửa sổ **đọc lại** của cầu rồi mới chạm
//!    MMIO.
//! 6. Đọc **hằng số đã biết** qua BAR memory của thiết bị sau cầu — chứng minh **cầu + BAR +
//!    MMU** cùng đúng (cửa sổ cầu chưa lập trình ⇒ đọc ra `0xffff_ffff`/không truy cập được ⇒
//!    phép kiểm ĐỎ):
//!    * `cap` = `device` config của `virtio-blk` = **số sector 512 B** của đĩa rig (runner tạo
//!      đĩa 1 MiB ⇒ `0x800` = 2048 sector) — 8 byte little-endian tại `BAR + device.offset`;
//!    * `numq` = `num_queues` của common config (16 bit tại `common.offset + 0x14`, QEMU
//!      `VIRTIO_PCI_COMMON_NUMQ` = 18) — `virtio-blk` có **một** queue ⇒ `0x1`.
//!
//! # Vì sao **không** đọc magic `0x74726976`
//!
//! `0x74726976` là `MagicValue` của transport **virtio-MMIO** (spec virtio 1.2 §4.2.2.1: "The device
//! MUST return 0x74726976 in MagicValue"), **không** phải thanh ghi của virtio-PCI: common config
//! hiện đại bắt đầu bằng `device_feature_select` (QEMU `VIRTIO_PCI_COMMON_DFSELECT` = 0 —
//! `include/standard-headers/linux/virtio_pci.h`; `virtio_pci_common_read` không có case magic) và
//! BAR I/O legacy bắt đầu bằng `VIRTIO_PCI_HOST_FEATURES` = 0 (`virtio_ioport_read`). Vì vậy nấc A
//! chứng minh bằng **hai hằng số đọc được qua BAR** (số sector của đĩa + số queue), mỗi hằng số đều
//! phụ thuộc cửa sổ cầu + leaf MMU — **không** bịa một magic không tồn tại (đo được: đọc
//! `BAR + 0x0` ra `0x0`, `BAR + 0x2000` ra `0x800` = capacity).
//!
//! # Fail-closed, có tên
//!
//! Mọi hỏng hóc in **một** dòng `# hotplug: … reason=<tên>` rồi chạy tiếp; không PANIC, không
//! treo vô hạn, không "đoán" giá trị. Nấc **B** (attach driver, cấp cap động sau boot) **ngoài**
//! phạm vi: thiết bị được gán BAR nhưng **không** có TCB/cspace/Untyped riêng.

use core::fmt::Write;

use vifast_plat_common::pci_wire as wire;
use vifast_plat_common::PlatformWriter;

use crate::pci::{self, Ecam, VirtioKind};
use crate::platcfg;
use crate::timer;
use crate::Riscv64Virt;

/// Trần chờ `PDS|DLLLA` — **bounded**, 10 s (timebase 10 MHz). Không có ngắt ⇒ poll, không treo.
///
/// Giá trị là **thiết kế** của phép đo này, không phải ngưỡng cổng: hết hạn ⇒ in
/// `reason=no-device` rồi boot tiếp (harness đỏ theo dòng evidence, không theo thời gian).
pub const WAIT_MS: u64 = 10_000;
/// `VIRTIO_PCI_COMMON_NUMQ` — 16 bit `num_queues` trong common config (QEMU/Linux:
/// `VIRTIO_PCI_COMMON_NUMQ` = 18 = 0x12).
pub const VIRTIO_PCI_COMMON_NUMQ: u64 = 0x12;
/// Số queue của `virtio-blk` trên rig (một queue request) — hằng số **đã biết** của phép đo.
pub const RIG_BLK_QUEUES: u16 = 1;
/// Bus thứ cấp cấp cho cầu cold-plug **duy nhất** của rig (ECAM driver map 2 MiB = bus 0..2).
pub const ROOT_PORT_SECONDARY_BUS: u8 = 1;

/// Một **cầu gốc** (root port) cold-plug đọc được trên bus 0.
#[derive(Clone, Copy, Debug)]
pub struct RootPort {
    /// Device trên bus 0.
    pub dev: u8,
    /// Function trên bus 0.
    pub func: u8,
    /// Vendor id (bằng chứng).
    pub vendor: u16,
    /// Device id (bằng chứng).
    pub device: u16,
    /// PCIe slot đọc lúc tìm thấy.
    pub slot: wire::PcieSlot,
}

impl RootPort {
    /// Config space của cầu (bus 0).
    fn cfg(self) -> Ecam {
        Ecam {
            bus: 0,
            dev: self.dev,
            func: self.func,
        }
    }
}

/// Lỗi nấc A — **tên** để in fail-closed (không PANIC, không đoán).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotplugError {
    /// Bus 0 không có cầu PCIe nào (rig không cold-plug `pcie-root-port`).
    NoRootPort,
    /// Có cầu nhưng không phải cổng có khe / thiếu PCIe capability.
    NoSlot,
    /// Khe không khai báo hot-plug capable (HPC) — `device_add` sẽ bị QEMU từ chối.
    NotHotplug,
    /// Slot Control không nhận `HPIE|PDCE`.
    SlotControl,
    /// Hết hạn chờ: `PDS`/`DLLLA` không lên (không có thiết bị trong khe).
    NoDevice,
    /// Cửa sổ MMIO runtime (32-bit hoặc 64-bit) không dùng được — không lập trình cầu.
    NoWindow,
    /// Leaf 0 đã bị thiết bị **boot** chiếm — lập trình cửa sổ sẽ che BAR của thiết bị đó.
    WindowBusy,
    /// Cầu không nhận cấu hình (đọc lại không khớp kế hoạch).
    Bridge,
    /// `discover` sau cầu hỏng (in kèm `err=`/`stage=` của [`pci::PciFail`]).
    Discover,
    /// Bus 1 đã thuộc một cầu khác, hoặc thiết bị tìm được **không** nằm sau cầu.
    Bus,
    /// BAR đã gán **không** nằm trong cửa sổ đọc lại của cầu ⇒ **không** chạm MMIO.
    Window,
    /// PA của BAR không nằm trong leaf identity đã map (MMU) — không đọc MMIO.
    Mmio,
    /// Capability `common`/`device` quá nhỏ để đọc hằng số (không đọc tràn).
    Caps,
    /// Đọc được hằng số nhưng **sai** (cầu/cửa sổ/MMU/thiết bị không đúng).
    Known,
}

impl HotplugError {
    /// Tên để in evidence (`reason=<tên>`).
    pub const fn name(self) -> &'static str {
        match self {
            HotplugError::NoRootPort => "no-rootport",
            HotplugError::NoSlot => "no-slot",
            HotplugError::NotHotplug => "not-hotplug",
            HotplugError::SlotControl => "slotctl",
            HotplugError::NoDevice => "no-device",
            HotplugError::NoWindow => "no-window",
            HotplugError::WindowBusy => "window-busy",
            HotplugError::Bridge => "bridge",
            HotplugError::Discover => "discover",
            HotplugError::Bus => "bus",
            HotplugError::Window => "window",
            HotplugError::Mmio => "mmio-unmapped",
            HotplugError::Caps => "caps",
            HotplugError::Known => "known",
        }
    }
}

/// Ánh xạ lỗi **thuần** của wire PCIe sang lỗi nấc A (giữ tên để in).
fn map_bridge(why: wire::BridgeError) -> HotplugError {
    match why {
        wire::BridgeError::NoSlotCap => HotplugError::NoSlot,
        wire::BridgeError::NotHotplug => HotplugError::NotHotplug,
        wire::BridgeError::SlotControl => HotplugError::SlotControl,
        wire::BridgeError::NoWindow => HotplugError::NoWindow,
        wire::BridgeError::BusRange => HotplugError::Bus,
        wire::BridgeError::Readback => HotplugError::Bridge,
    }
}

/// Số đo **đọc lại** của một lần thử nấc A — nguồn duy nhất của dòng evidence.
#[derive(Clone, Copy, Debug)]
struct Evidence {
    /// `Slot Status.PDS`.
    pds: bool,
    /// `Link Status.DLLLA`.
    dllla: bool,
    /// Số khe vật lý (`Slot Capabilities` bits 31:19).
    slot: u16,
    /// Bus thứ cấp đọc lại từ cầu (0 ⇔ chưa lập trình).
    sec: u8,
    /// Bus cuối đọc lại từ cầu.
    sub: u8,
    /// Đầu cửa sổ **đang chứa** BAR (0 ⇔ không cửa sổ nào).
    mem_base: u64,
    /// Cuối cửa sổ **bao gồm** (0 ⇔ không cửa sổ nào).
    mem_limit: u64,
    /// Tên cửa sổ đang chứa BAR: `mem32`/`pref64`/`none`.
    mem_kind: &'static str,
    /// Số sector 512 B đọc từ `device` config (0 ⇔ chưa đọc được).
    cap: u64,
    /// `num_queues` đọc từ common config (`0xffff` ⇔ chưa đọc).
    numq: u16,
    /// PA **đã gán** cho BAR (0 ⇔ chưa có thiết bị).
    bar_pa: u64,
    /// PA **đọc lại** từ thanh BAR sau khi gán (phải bằng `bar_pa`).
    readback: u64,
    /// Cỡ BAR đo từ mask (0 ⇔ chưa có thiết bị).
    bar_size: u64,
    /// Chỉ số BAR chứa capability.
    bar_index: u8,
    /// Tên loại BAR (`mem32`/`mem64`/`none`).
    kind: &'static str,
    /// Bus của thiết bị tìm được.
    bus: u8,
    /// Device của thiết bị tìm được.
    dev: u8,
}

impl Evidence {
    /// Bằng chứng rỗng của một lần thử (mọi trường "chưa đo" = 0/none).
    const fn new(slot: wire::PcieSlot) -> Self {
        Self {
            pds: false,
            dllla: false,
            slot: slot.physical_slot(),
            sec: 0,
            sub: 0,
            mem_base: 0,
            mem_limit: 0,
            mem_kind: "none",
            cap: 0,
            numq: 0xffff,
            bar_pa: 0,
            readback: 0,
            bar_size: 0,
            bar_index: 0,
            kind: "none",
            bus: 0,
            dev: 0,
        }
    }
}

/// In **một** dòng bằng chứng: `ok=1` khi mọi phép kiểm đạt, `ok=0 reason=<tên>` khi hỏng.
fn emit(w: &mut PlatformWriter<'_, Riscv64Virt>, ev: &Evidence, verdict: Result<(), HotplugError>) {
    let tail = match verdict {
        Ok(()) => "ok=1",
        Err(_) => "ok=0",
    };
    let reason = match verdict {
        Ok(()) => "",
        Err(why) => why.name(),
    };
    let _ = write!(
        w,
        "# hotplug: pds={} dllla={} sec={} sub={} mem=0x{:x}..0x{:x} mem_kind={} magic=absent cap=0x{:x} numq={} bar_pa=0x{:x} readback=0x{:x} bar_size=0x{:x} bar_index={} kind={} bus={} dev={} slot={} {}",
        ev.pds as u8,
        ev.dllla as u8,
        ev.sec,
        ev.sub,
        ev.mem_base,
        ev.mem_limit,
        ev.mem_kind,
        ev.cap,
        ev.numq,
        ev.bar_pa,
        ev.readback,
        ev.bar_size,
        ev.bar_index,
        ev.kind,
        ev.bus,
        ev.dev,
        ev.slot,
        tail
    );
    if verdict.is_ok() {
        let _ = writeln!(w);
    } else {
        let _ = writeln!(w, " reason={reason}");
    }
}

/// In dòng fail-closed **trước** khi có bằng chứng slot (không có cầu/khe/cửa sổ).
fn fail_closed(w: &mut PlatformWriter<'_, Riscv64Virt>, why: HotplugError) {
    let _ = writeln!(
        w,
        "# hotplug: fail-closed reason={} (chay tiep khong hotplug)",
        why.name()
    );
}

/// Quét bus 0 tìm cầu gốc cold-plug (header kiểu 1 + PCIe root port + khe có HPC).
///
/// Có cầu nhưng thiếu HPC ⇒ [`HotplugError::NotHotplug`] (không lẫn với "không có cầu").
pub fn find_root_port() -> Result<RootPort, HotplugError> {
    let mut saw_port = false;
    for dev in 0..pci::SCAN_DEVICES {
        for func in 0..pci::SCAN_FUNCTIONS {
            let cfg = Ecam { bus: 0, dev, func };
            let vendor = cfg.read16(wire::CFG_VENDOR_ID);
            if vendor == 0xffff {
                continue;
            }
            if !wire::header_is_bridge(cfg.read8(wire::CFG_HEADER_TYPE)) {
                continue;
            }
            let slot = match wire::read_pcie_slot(&cfg) {
                Ok(slot) => slot,
                // Bridge không có PCIe cap (PCI-to-PCI thường) — không phải cổng hotplug.
                Err(_) => continue,
            };
            if !slot.slot_implemented() || !slot.root_port() {
                continue;
            }
            saw_port = true;
            if !slot.hotplug_capable() {
                continue;
            }
            return Ok(RootPort {
                dev,
                func,
                vendor,
                device: cfg.read16(wire::CFG_DEVICE_ID),
                slot,
            });
        }
    }
    if saw_port {
        Err(HotplugError::NotHotplug)
    } else {
        Err(HotplugError::NoRootPort)
    }
}

/// Đọc `(PDS, DLLLA)` hiện tại của cầu — lỗi đọc ⇒ `(false, false)` (không đoán).
fn read_presence(rp: &RootPort) -> (bool, bool) {
    match wire::read_pcie_slot(&rp.cfg()) {
        Ok(slot) => (slot.presence(), slot.link_active()),
        Err(_) => (false, false),
    }
}

/// Chờ `PDS && DLLLA` **có trần** [`WAIT_MS`]: poll mỗi mili-giây theo timebase, không ngắt.
fn wait_presence(rp: &RootPort) -> (bool, bool) {
    let ticks_per_ms = (timer::timebase_hz() / 1000).max(1);
    let start = timer::now_ticks();
    let deadline = start.saturating_add(WAIT_MS.saturating_mul(ticks_per_ms));
    let mut next_poll = start;
    loop {
        let now = timer::now_ticks();
        if now >= deadline {
            return read_presence(rp);
        }
        if now >= next_poll {
            let (pds, dllla) = read_presence(rp);
            if pds && dllla {
                return (pds, dllla);
            }
            next_poll = now.saturating_add(ticks_per_ms);
        }
        core::hint::spin_loop();
    }
}

/// `true` ⇔ `bus` đã nằm trong dải của một **cầu khác** trên bus 0 (không chiếm lại bus).
fn bus_in_use(rp: &RootPort, bus: u8) -> bool {
    for dev in 0..pci::SCAN_DEVICES {
        if dev == rp.dev {
            continue;
        }
        let cfg = Ecam {
            bus: 0,
            dev,
            func: 0,
        };
        if cfg.read16(wire::CFG_VENDOR_ID) == 0xffff {
            continue;
        }
        if !wire::header_is_bridge(cfg.read8(wire::CFG_HEADER_TYPE)) {
            continue;
        }
        let sec = cfg.read8(wire::CFG_SECONDARY_BUS);
        let sub = cfg.read8(wire::CFG_SUBORDINATE_BUS);
        if sec <= bus && bus <= sub {
            return true;
        }
    }
    false
}

/// Ghi cấu hình cầu — **một dòng** có chủ đích: ca ĐỎ "bỏ lập trình cửa sổ cầu" thay đúng lời gọi
/// này trên **bản sao** của cây (khuôn `tools/mutants.py`); mã sản phẩm **không** có switch đột biến.
fn write_bridge(
    cfg: &mut Ecam,
    plan: &wire::BridgePlan,
) -> Result<wire::BridgeState, wire::BridgeError> {
    wire::program_bridge(cfg, plan)
}

/// Đọc một `u32` tại `addr` **chỉ** khi PA nằm trong leaf identity đã map (MMU).
///
/// Trả `None` khi căn sai/không map — caller in `reason=mmio-unmapped`; không bao giờ đọc một PA
/// chưa chứng minh đã map.
fn read_u32_mapped(addr: u64) -> Option<u32> {
    if addr & 0x3 != 0 {
        return None;
    }
    let walk = crate::mmu::walk_sw(addr);
    if !walk.valid || !walk.leaf {
        return None;
    }
    let leaf_bytes = 4096u64 << (9 * walk.level as u32);
    if walk.phys > addr || addr - walk.phys >= leaf_bytes {
        return None;
    }
    // SAFETY: `addr` nằm trong leaf **identity** đã map Device RW (kiểm `walk_sw` ngay trên) và
    // caller chỉ gọi sau khi cửa sổ cầu **đọc lại** chứa trọn BAR ⇒ đây là MMIO, không phải RAM;
    // căn 4 đã kiểm (D2-17: `unsafe` thuộc crate arch).
    Some(unsafe { core::ptr::read_volatile(addr as *const u32) })
}

/// Đọc `u16` little-endian tại `addr` — cùng điều kiện an toàn với [`read_u32_mapped`].
fn read_u16_mapped(addr: u64) -> Option<u16> {
    if addr & 0x1 != 0 {
        return None;
    }
    let walk = crate::mmu::walk_sw(addr);
    if !walk.valid || !walk.leaf {
        return None;
    }
    let leaf_bytes = 4096u64 << (9 * walk.level as u32);
    if walk.phys > addr || addr - walk.phys >= leaf_bytes {
        return None;
    }
    // SAFETY: như `read_u32_mapped`: leaf identity Device RW đã kiểm, caller đã kiểm cửa sổ cầu.
    Some(unsafe { core::ptr::read_volatile(addr as *const u16) })
}

/// Đọc `u64` little-endian tại `addr` (hai lần `read_u32_mapped`) — `None` nếu một nửa không đọc
/// được (căn/không map).
fn read_u64_mapped(addr: u64) -> Option<u64> {
    let lo = read_u32_mapped(addr)?;
    let hi = read_u32_mapped(addr.checked_add(4)?)?;
    Some(u64::from(lo) | (u64::from(hi) << 32))
}

/// **Nấc A** — một lần thử hotplug, in bằng chứng, **không PANIC**, **không treo vô hạn**.
///
/// Gọi **một lần** trên đường boot sản phẩm (sau mọi `pci::init_for`, trước vòng shell). Rig không
/// cold-plug cầu ⇒ in `# hotplug: fail-closed reason=no-rootport` rồi đi tiếp (0 đổi hành vi).
pub fn probe(platform: &Riscv64Virt) {
    let mut w = PlatformWriter(platform);
    let rp = match find_root_port() {
        Ok(rp) => rp,
        Err(why) => {
            fail_closed(&mut w, why);
            return;
        }
    };
    let mut ev = Evidence::new(rp.slot);
    let mut cfg = rp.cfg();
    // (1) Bật HPIE|PDCE rồi xoá sự kiện cũ (QEMU chỉ báo khi hai bit này bật).
    if let Err(why) = wire::enable_slot_hotplug(&mut cfg) {
        fail_closed(&mut w, map_bridge(why));
        return;
    }
    wire::ack_slot_events(&mut cfg);
    // (4) Cửa sổ: leaf 0 của hai cửa sổ runtime — đúng leaf mà `bar_leaf_index(Blk) = 0` và
    // `assign_at_for(Blk)` sẽ gán BAR vào. Leaf 0 đã bị thiết bị boot chiếm ⇒ không lập trình.
    let leaf = pci::PCI_MAP_LEAF_BYTES;
    let win32 = wire::MmioWindow {
        base: platcfg::pci_mmio_base(),
        size: leaf,
    };
    let win64 = wire::MmioWindow {
        base: pci::pci_mmio64_window_base(),
        size: leaf,
    };
    if !win32.encodable_32() || platcfg::pci_mmio_bytes() < leaf {
        fail_closed(&mut w, HotplugError::NoWindow);
        return;
    }
    if win64.base == 0 || !win64.encodable_64() || pci::pci_mmio64_window_bytes() < leaf {
        fail_closed(&mut w, HotplugError::NoWindow);
        return;
    }
    if pci::assigned_bar(VirtioKind::Blk).is_some() {
        fail_closed(&mut w, HotplugError::WindowBusy);
        return;
    }
    if bus_in_use(&rp, ROOT_PORT_SECONDARY_BUS) {
        fail_closed(&mut w, HotplugError::Bus);
        return;
    }
    let plan = wire::BridgePlan {
        bus: match wire::BusRange::new(ROOT_PORT_SECONDARY_BUS, ROOT_PORT_SECONDARY_BUS) {
            Some(bus) => bus,
            None => {
                fail_closed(&mut w, HotplugError::Bus);
                return;
            }
        },
        mem32: win32,
        pref64: win64,
    };
    let state = write_bridge(&mut cfg, &plan);
    let state = match state {
        Ok(state) => state,
        Err(why) => {
            fail_closed(&mut w, map_bridge(why));
            return;
        }
    };
    ev.sec = state.bus.secondary;
    ev.sub = state.bus.subordinate;
    // Mốc **cầu đã lập trình** (đọc lại): bus con + **cả hai** cửa sổ memory (không đoán cửa sổ
    // nào sẽ dùng — BAR quyết định sau ở `discover`, và evidence cuối in `mem_kind` thật).
    let _ = writeln!(
        w,
        "# hotplug: bridge sec={} sub={} mem32=0x{:x}..0x{:x} pref64=0x{:x}..0x{:x}",
        state.bus.secondary,
        state.bus.subordinate,
        state.mem32.base,
        state.mem32.limit(),
        state.pref64.base,
        state.pref64.limit()
    );
    // (2) Marker để harness gửi HMP `device_add` **sau** khi khách đã sẵn sàng poll.
    let (mut pds, mut dllla) = read_presence(&rp);
    let _ = writeln!(
        w,
        "# hotplug: wait slot={} pds={} dllla={} wait_ms={}",
        ev.slot, pds as u8, dllla as u8, WAIT_MS
    );
    // (3) Chờ **có trần**.
    if !(pds && dllla) {
        let (p, d) = wait_presence(&rp);
        pds = p;
        dllla = d;
    }
    ev.pds = pds;
    ev.dllla = dllla;
    if !(pds && dllla) {
        wire::ack_slot_events(&mut cfg);
        emit(&mut w, &ev, Err(HotplugError::NoDevice));
        return;
    }
    // Mốc **phát hiện** (hotplug thật): PDS + DLLLA đọc từ slot, in **trước** khi lập trình cầu
    // để ca cắm nóng có bằng chứng riêng dù bước sau fail-closed (runner Q-11 khẳng định dòng này).
    let _ = writeln!(
        w,
        "# hotplug: slot pds={} dllla={} slot={}",
        pds as u8, dllla as u8, ev.slot
    );
    // (5) `discover` bus 0..=1 — policy leaf 0 (cùng nguồn với `init_for`).
    let report = match pci::discover_behind_bridge(VirtioKind::Blk) {
        Ok(report) => report,
        Err(fail) => {
            let _ = writeln!(
                w,
                "# hotplug: fail-closed reason=discover err={} stage={}",
                fail.error.name(),
                fail.stage()
            );
            return;
        }
    };
    ev.bus = report.bus;
    ev.dev = report.dev;
    ev.bar_pa = report.bar_assigned;
    ev.readback = report.bar_readback;
    ev.bar_size = report.bar_size;
    ev.bar_index = report.bar_index;
    ev.kind = pci::bar_kind_name(report.bar_kind);
    if report.bus != state.bus.secondary {
        // Thiết bị tìm được **không** nằm sau cầu (bus 0) ⇒ bằng chứng không nói gì về cầu.
        emit(&mut w, &ev, Err(HotplugError::Bus));
        return;
    }
    // (6) Đọc **lại** cầu **sau** `discover` (đo BAR ghi config) rồi mới quyết định chạm MMIO.
    let state = wire::read_bridge_state(&cfg);
    ev.sec = state.bus.secondary;
    ev.sub = state.bus.subordinate;
    let window_kind = match state.window_containing(report.bar_assigned, report.bar_size) {
        Some(kind) => kind,
        // BAR **không** nằm trong cửa sổ đọc lại ⇒ cửa sổ chưa lập trình/không nhận: **không** đọc
        // MMIO (fail-closed; ca ĐỎ "bỏ lập trình cửa sổ cầu" dừng đúng ở đây).
        None => {
            emit(&mut w, &ev, Err(HotplugError::Window));
            return;
        }
    };
    ev.mem_kind = window_kind;
    let window = if window_kind == "mem32" {
        state.mem32
    } else {
        state.pref64
    };
    ev.mem_base = window.base;
    ev.mem_limit = window.limit();
    // (7) Hai **hằng số đã biết** đọc qua BAR memory của thiết bị sau cầu — bằng chứng cầu + BAR
    // + MMU: capacity (số sector 512 B của đĩa rig) và `num_queues` (blk = một queue).
    if report.caps.device.length < 8 || report.caps.common.length < 0x16 {
        emit(&mut w, &ev, Err(HotplugError::Caps));
        return;
    }
    let cap = match read_u64_mapped(
        match report
            .bar_assigned
            .checked_add(u64::from(report.caps.device.offset))
        {
            Some(addr) => addr,
            None => {
                emit(&mut w, &ev, Err(HotplugError::Mmio));
                return;
            }
        },
    ) {
        Some(cap) => cap,
        None => {
            emit(&mut w, &ev, Err(HotplugError::Mmio));
            return;
        }
    };
    let numq_addr = match report
        .bar_assigned
        .checked_add(u64::from(report.caps.common.offset))
        .and_then(|addr| addr.checked_add(VIRTIO_PCI_COMMON_NUMQ))
    {
        Some(addr) => addr,
        None => {
            emit(&mut w, &ev, Err(HotplugError::Mmio));
            return;
        }
    };
    let numq = match read_u16_mapped(numq_addr) {
        Some(word) => word,
        None => {
            emit(&mut w, &ev, Err(HotplugError::Mmio));
            return;
        }
    };
    ev.cap = cap;
    ev.numq = numq;
    // Fail-closed: BAR đọc ra `0xffff_ffff`/0 hoặc số queue lạ ⇒ cầu/cửa sổ/thiết bị không đúng.
    if cap == 0 || cap == 0xffff_ffff_ffff_ffff || numq == 0 || numq != RIG_BLK_QUEUES {
        emit(&mut w, &ev, Err(HotplugError::Known));
        return;
    }
    wire::ack_slot_events(&mut cfg);
    emit(&mut w, &ev, Ok(()));
}
