// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423j`** (`D2-271` cutover #3, `D2-274` R2, `D2-275` Q3/Q5) — `input_qemu.elf`: driver
//! **`virtio-keyboard` chạy hoàn toàn ở U-mode** trên ảnh sản phẩm riscv64 thật.
//!
//! # Vì sao chương trình này tồn tại
//!
//! `KT-423f` đã xoá `virtio_input.rs` khỏi kernel, nên bằng chứng "bàn phím hoạt động" **chỉ** có
//! thể do U-mode in ra. `KT-423j` nối crate `vifast-inputsrv` (`KT-423c`) vào ảnh thật bằng chương
//! trình này: probe PCI → claim BAR → DMA → `InputSrv::init` → **poll có trần** cho tới khi có
//! `EV_KEY` thật, rồi in **một** dòng `# input: key a code=30 ascii=0x61 value=1` mà runner
//! `v2/test/boot/input.sh` chấm (byte `a` đến từ `sendkey a` của HMP monitor, không phải hằng).
//!
//! # `KT-436` — vì sao **không** đăng ký `namesrv` (khác `net`)
//!
//! `KT-436` yêu cầu các dịch vụ còn lại (`net`, `gpu`, `input`, `rng`) đăng ký tên qua
//! `NS_EP`. Với chương trình này, **chưa thể** và **chưa nên**, vì ba lý do đo được:
//!
//! 1. **Không có `Endpoint` nào để đăng ký**: đây là driver **một lượt** (bring-up → in evidence
//!    → `Exit`), không có hợp đồng request/reply trong `spec/protocols/` ⇒ không tồn tại object
//!    `Endpoint` mang tên dịch vụ. `ns.vidl` `register` **bắt buộc** mang cap `Endpoint` — gửi
//!    rỗng là request sai hợp đồng, namesrv trả `InvalidCapability` (1).
//! 2. **Cspace riêng không có `NS_EP`**: rig `proc_input` chỉ cấp `35..39` (+ DMA frame), **không** copy
//!    ô `28`; `Call(28)` trả `InvalidCapability` **ngay** (`KT-436b`, phần kernel — ngoài phạm vi
//!    user-space của task này).
//! 3. **namesrv không tồn tại trong ảnh này**: ảnh bật feature `product-input`, **không** bật
//!    `product-fs`/`product-exec` nên `namesrv` (nạp **trễ sau `exec` đầu tiên**, `KT-425`)
//!    không bao giờ lên.
//!
//! Vì vậy chương trình **cố ý không** gọi `ns.register`: thêm một lời gọi luôn hỏng chỉ tạo dòng
//! evidence giả. Đường đúng là `KT-436b` (kernel: cấp `NS_EP` + `Endpoint` dịch vụ) và định
//! nghĩa `spec/protocols/<tên>.vidl` trước — khi đó client `ns` sẽ được thêm vào crate và
//! chương trình này đăng ký **một** lần ngay sau bring-up.
//!
//! # Hợp đồng với kernel ([`crate::proc_input`], `BootCapLayout` **v3**)
//!
//! | ô | cap |
//! |---:|---|
//! | 35 | `VSpace` của chính input (`MR0` của `Frame.Map`) |
//! | 36 | `Untyped` **RAM** 2 MiB (nguồn `Retype(Frame, 21)` cho DMA) |
//! | 37 | `IrqControl` (không dùng: poll — `D2-275` Q5 #2) |
//! | 38 | `Frame` 2 MiB của ECAM |
//! | 39 | `Untyped` **Device** phủ leaf BAR đầu cửa sổ MMIO PCI (nguồn `Retype(Frame, 21)`) |
//!
//! # Vì sao **không** chờ `# input: ready` rồi mới gửi phím
//!
//! `virtio-input` của QEMU **đệm** sự kiện khi chưa có descriptor (`virtio_input_send` →
//! `virtio_input_fill` hỏng ⇒ `QTAILQ_INSERT_TAIL(&vinput->queue, …)`), nên `sendkey a` gửi **ngay
//! sau khi QEMU khởi động** là an toàn và **không** phụ thuộc thời điểm driver arm đệm. Runner vì
//! thế gửi phím **trước** khi khách boot xong (không có cửa sổ thời gian nào để trượt), đúng bài
//! học `KT-348b` ("chờ dòng ready rồi mới gửi" là nguồn flake dưới tải).
//!
//! # Poll **có trần**, không treo
//!
//! [`SpinClock::new`] với trần `POLL_SPINS` vòng: vắng phím thì hết ngân sách và chương trình in
//! `# input: none` rồi `Exit` — **không** treo ảnh (cùng lý do `D2-275` Q5 #2: U-mode không có cap
//! timer nên ngân sách phải là **vòng lặp** đo được, không phải deadline).
#![no_std]
#![no_main]
// Không `forbid(unsafe_code)` Ở TỆP CHƯƠNG TRÌNH: `#[no_mangle]` cho `_start` là thuộc tính
// `unsafe` trong edition 2021 (cùng lý do `pci_probe.rs`/`rng_qemu.rs`). Toàn bộ logic nằm trong
// `vifast-inputsrv` (`#![forbid(unsafe_code)]`).

extern crate alloc;
extern crate vifast_abi;
extern crate vifast_inputsrv;
extern crate vifast_pcidrv;
extern crate vifast_rt;
extern crate vifast_user_abi;
extern crate vifast_virtio;

use core::fmt::{self, Write};

use vifast_inputsrv::dev::{self, Layout};
use vifast_inputsrv::{InputSrv, Poll, SpinClock};
use vifast_pcidrv::cap::BootCaps;
use vifast_pcidrv::invoke::{Invoke, SysInvoke, RETYPE, SIZE_BITS_4K};
use vifast_rt::{entry, BumpAlloc};
use vifast_user_abi::{recv, syscall7, REPLY_NONE};
use vifast_virtio::input::{InputEvent, EV_KEY, EV_SYN};
use vifast_virtio::mmio::MmioBus;

/// `#[global_allocator]` — `vifast-rt` (`--cfg rt_alloc`); `unsafe` của `GlobalAlloc` nằm ở shim
/// (`v2/user/runtime/lib.rs`, allowlist `D2-17`), **không** ở tệp này.
#[global_allocator]
static ALLOC: BumpAlloc = BumpAlloc;

/// Ô cap `VSpace` của chính input (`BootCapLayout.self_vspace`).
const SELF_VSPACE: u16 = 35;
/// Ô cap `Untyped` RAM 2 MiB (`BootCapLayout.ram_untyped`).
const RAM_UNTYPED: u16 = 36;
/// Ô cap `IrqControl` (`BootCapLayout.irq_ctrl`).
const IRQ_CTRL: u16 = 37;
/// Ô cap `Frame` 2 MiB ECAM (`BootCapLayout.pci_ecam`).
const PCI_ECAM: u16 = 38;
/// Ô cap `Untyped` Device leaf BAR (`BootCapLayout.pci_mmio`).
const PCI_MMIO: u16 = 39;

/// Ô nháp `Retype(Frame, 21)` cho BAR, `Retype(Frame, 21)` cho DMA, `Retype(IOSpace)`.
const SLOT_BAR_FRAME: u64 = 40;
const SLOT_DMA_FRAME: u64 = 41;
const SLOT_IOS: u64 = 42;
/// **`KT-474`** — ô cap `Notification` **do kernel rig cấp** (`proc_input::NTFN_SLOT`): kênh
/// **duy nhất** `IrqHandler` báo ngắt tới driver (`IrqHandler.SetNotification` rồi `Recv`).
const NTFN_SLOT: u64 = 43;
/// Byte `Interrupt Pin` của config space PCI (PCI Local Bus 3.0 §6.2.2): `1..=4` = INTx A..D.
const CFG_INTERRUPT_PIN: u8 = 0x3D;
/// Trần số ngắt xử lý trước khi bỏ — thiết bị bắn liên tục **không** giữ tiến trình vô hạn.
const IRQ_MAX: u32 = 64;

/// **`KT-474`** — kết quả **bind** line ngắt thật của bàn phím (`IrqControl.GetLine` +
/// `IrqHandler.SetNotification`). Lỗi **có tên** từng bước: ca âm của đường ngắt là "không bind
/// được thì fail-closed" — không bao giờ im lặng chờ.
enum BindIrq {
    /// Bind xong: line PLIC, pin INTx của config space, ô cap handler (để `Ack` = unmask).
    Bound { line: u16, pin: u8, handler: u64 },
    /// Không bind được: `stage` = bước hỏng, `code` = mã/giá trị chẩn đoán (ABI hoặc pin).
    Failed { stage: &'static str, code: u64 },
}

/// Bind ngắt của `virtio-keyboard` (`KT-474`): đọc `Interrupt Pin` từ **config space thật**, đổi
/// sang line PLIC theo `interrupt-map` của QEMU `virt` ([`dev::intx_line`]), rồi `GetLine` +
/// `SetNotification`. Kernel bật line ở PLIC **trong cùng invocation** `SetNotification`
/// (`KT-419-fix`: hook phần cứng trước, commit core sau) — bind không tự bật nguồn dữ liệu.
fn bind_irq(
    inv: &mut SysInvoke,
    ecam: &vifast_pcidrv::Ecam,
    bdf: vifast_pcidrv::scan::Bdf,
) -> BindIrq {
    use vifast_abi::{IRQCONTROL_GETLINE, IRQHANDLER_SETNOTIFICATION};
    use vifast_virtio::pci::PciCfg;
    let pin = ecam.cfg(bdf).read8(CFG_INTERRUPT_PIN) & 0x07;
    let Some(line) = dev::intx_line(bdf.dev, pin) else {
        return BindIrq::Failed {
            stage: "interrupt_pin",
            code: u64::from(pin),
        };
    };
    let handler = match inv.invoke(
        u64::from(IRQ_CTRL),
        IRQCONTROL_GETLINE,
        [u64::from(line), 0, 0, 0],
    ) {
        Ok((_, slot)) => slot,
        Err(code) => {
            return BindIrq::Failed {
                stage: "get_line",
                code,
            }
        }
    };
    match inv.invoke(handler, IRQHANDLER_SETNOTIFICATION, [NTFN_SLOT, 0, 0, 0]) {
        Ok(_) => BindIrq::Bound { line, pin, handler },
        Err(code) => BindIrq::Failed {
            stage: "set_notification",
            code,
        },
    }
}

/// VA (root index 1 của Sv39) **ngoài** mọi segment/stack/IPC buffer của loader.
const ECAM_VA: u64 = 0x5000_0000;
/// VA căn 2 MiB của BAR (một Frame Device 2 MiB).
const BAR_VA: u64 = 0x5020_0000;
/// VA căn 2 MiB của arena DMA (`Retype(Frame, 21)` — virtqueue + đệm sự kiện trong một trang).
const DMA_VA: u64 = 0x5040_0000;

/// Cỡ khung DMA cấp cho driver: **một** trang 4 KiB (`vifast_virtio::dma::DMA_PAGE_BYTES`) — đủ
/// cho cả hai virtqueue + 16 đệm sự kiện.
const DMA_BYTES: usize = 4096;
/// Ngân sách poll **mỗi** lượt (vòng đọc `used->idx`) — đo được và tất định, không phải deadline.
const POLL_SPINS: u64 = 4_000_000;
/// Số lượt poll rồi `Yield` để kernel kịp chạy vòng của nó (mỗi `Yield` là một `turn`).
const POLL_ROUNDS: usize = 8;
/// Mã syscall `Yield` của shim U-mode (`D2-274` §2: `SYS_YIELD`).
const SYS_YIELD: u64 = 12;

/// Đệm một dòng ≤ 176 B và in bằng **một** syscall `DebugPutStr`.
struct Line {
    buf: [u8; 176],
    len: usize,
}

impl Line {
    fn new() -> Self {
        Self {
            buf: [0; 176],
            len: 0,
        }
    }

    fn flush(&self) {
        vifast_user_abi::put(&self.buf[..self.len]);
    }
}

impl Write for Line {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let room = self.buf.len() - self.len;
        let bytes = text.as_bytes();
        let take = room.min(bytes.len());
        self.buf[self.len..self.len + take].copy_from_slice(&bytes[..take]);
        self.len += take;
        if take < bytes.len() {
            Err(fmt::Error)
        } else {
            Ok(())
        }
    }
}

/// In **một** dòng `# input: …`.
macro_rules! input_line {
    ($($arg:expr),* $(,)?) => {{
        let mut line = Line::new();
        let _ = write!(line, "# input: ");
        let _ = write!(line, $($arg),*);
        let _ = writeln!(line);
        line.flush();
    }};
}
use input_line;

/// In **một** dòng `# term: …` (`KT-435` — nửa **input** của terminal: phím → byte `term.vidl`).
macro_rules! term_line {
    ($($arg:expr),* $(,)?) => {{
        let mut line = Line::new();
        let _ = write!(line, "# term: ");
        let _ = write!(line, $($arg),*);
        let _ = writeln!(line);
        line.flush();
    }};
}
use term_line;

#[no_mangle]
pub extern "C" fn _start() -> ! {
    entry(rt_main)
}

/// `true` ⇔ sự kiện là **phím thật** (`EV_KEY`) chứ không phải `EV_SYN`/`EV_LED` của thiết bị.
fn is_key(event: InputEvent) -> bool {
    event.event_type == EV_KEY
}

/// In byte ASCII dưới dạng `0x61` trong evidence `# term:` (không cần `format!` ở `no_std`).
struct EchoByte(u8);

impl fmt::Display for EchoByte {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "0x{:02x}", self.0)
    }
}

fn rt_main() {
    let caps = BootCaps::new(SELF_VSPACE, RAM_UNTYPED, IRQ_CTRL, PCI_ECAM, PCI_MMIO);
    let mut inv = SysInvoke;
    let layout = Layout::new(ECAM_VA, BAR_VA, DMA_VA, SLOT_BAR_FRAME, SLOT_DMA_FRAME);

    // (1) ECAM map + tìm `0x1af4:0x1052|0x1012` (class `09:00:00`) + đọc toàn bộ số đo PCI.
    let (ecam, found, report) = match dev::probe(&mut inv, &caps, &layout) {
        Ok(triple) => triple,
        Err(error) => {
            input_line!("no device stage=probe reason={}", error.name());
            vifast_user_abi::exit(0);
        }
    };
    let _ = &ecam;
    // (2) BAR `Frame` 2 MiB + khung DMA 2 MiB (token mint bởi `DmaRegion::map_from_cap`).
    let bar_claimed = match dev::claim_bar(
        &mut inv,
        &caps,
        found.bdf,
        layout.bar_va,
        layout.bar_slot,
    ) {
        Ok(claimed) => claimed,
        Err(error) => {
            input_line!("no device stage=claim_bar reason={}", error.name());
            vifast_user_abi::exit(0);
        }
    };
    // (2b) Khung DMA **4 KiB** — `InputSrv::init` chỉ cần **một** trang (`DMA_PAGE_BYTES`) cho cả
    // hai virtqueue + 16 đệm sự kiện (`RING_OFF`/`STATUS_RING_OFF`/`BUF_OFF` đều trong 4 KiB).
    //
    // **Vì sao không `Retype(Frame, 21)` như `dev::dma_frame`**: `FrameArena` của kernel là bump
    // allocator **không đệm căn lề** (`vifast-alloc`: `want != used ⇒ Alignment`), mà `ram_untyped`
    // này đã bị loader dùng cho ảnh ELF + PageTable trước đó ⇒ watermark **không** còn căn 2 MiB.
    // `Retype(Frame, 12)` (4 KiB) luôn căn đúng và đủ cho driver; **không** nới hằng số nào của
    // driver (`DMA_FRAME_BYTES` vẫn là cỡ **tối đa** nó nhận, chỉ cấp ít hơn).
    let (_, dma_slot) = match inv.invoke(
        u64::from(RAM_UNTYPED),
        RETYPE,
        [SLOT_DMA_FRAME, dev::FRAME_OBJECT, SIZE_BITS_4K, 0],
    ) {
        Ok(pair) => pair,
        Err(code) => {
            input_line!("no device stage=dma_frame abi={}", code);
            vifast_user_abi::exit(0);
        }
    };
    let dma_va = usize::try_from(DMA_VA).unwrap_or(0);
    let (dma_region, dma_pa_raw) = match vifast_user_abi::dma::DmaRegion::map_from_cap(
        u64::from(SELF_VSPACE),
        dma_slot,
        dma_va,
        DMA_BYTES,
    ) {
        Ok(pair) => pair,
        Err(error) => {
            input_line!("no device stage=mint detail={:?}", error);
            vifast_user_abi::exit(0);
        }
    };
    let dma_token = match vifast_user_abi::dma::DmaBuf::new(dma_region, 0, DMA_BYTES, dma_pa_raw) {
        Ok(token) => token,
        Err(error) => {
            input_line!("no device stage=dma_buf detail={:?}", error);
            vifast_user_abi::exit(0);
        }
    };
    let reserved = vifast_inputsrv::dev::Reserved {
        bar: bar_claimed,
        token: dma_token,
        dma_pa: dma_pa_raw,
    };
    let bar_pa = reserved.bar.pa;
    let dma_pa = reserved.dma_pa;
    // (3) Dịch mọi offset xuống gốc khung đã claim (watermark `Retype` không cho chọn offset).
    let pci = match dev::bind_bar(&report, &reserved.bar) {
        Ok(pci) => pci,
        Err(error) => {
            input_line!("no device stage=bind reason={}", error.name());
            vifast_user_abi::exit(0);
        }
    };
    let region = match dev::bar_region(&reserved.bar) {
        Ok(region) => region,
        Err(error) => {
            input_line!("no device stage=region reason={}", error.name());
            vifast_user_abi::exit(0);
        }
    };
    let (mut bus, mut dma) = match dev::attach_device(&region, &pci, reserved.token) {
        Ok(pair) => pair,
        Err(error) => {
            input_line!("no device stage=attach reason={}", error.name());
            vifast_user_abi::exit(0);
        }
    };
    // (4) `IOSpace.Attach` **tuỳ chọn**: `NotSupported 18` = vắng IOMMU ⇒ đường `IOVA = PA`.
    let ioas = dev::attach_optional(&mut inv, &caps, found.bdf, SLOT_IOS).unwrap_or(None);
    let mut srv = InputSrv::new();
    let srv_report = match srv.init(&mut bus, &mut dma, &pci) {
        Ok(report) => report,
        Err(error) => {
            // Chẩn đoán: đọc lại 8 byte header device-config **bằng** cửa sổ BAR để phân biệt
            // "địa chỉ sai" với "thiết bị không trả select/subsel".
            let dev_off = pci.caps.device.offset as u64;
            let at = usize::try_from(BAR_VA + dev_off).unwrap_or(0);
            let mut raw = [0u8; 8];
            let mut probe_ok = 1u8;
            if let Ok(window) = vifast_user_abi::mmio::MmioRegion::new(at, 8) {
                for (index, slot) in raw.iter_mut().enumerate() {
                    *slot = window.read_u8(index).unwrap_or(0xee);
                }
                probe_ok = 0;
            }
            input_line!(
                "no device stage=init reason={} detail={} bar_base=0x{:x} report_bar=0x{:x} report_size={} claim_pa=0x{:x} dev_off=0x{:x} status=0x{:02x} raw={:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}{:02x} probe_ok={}",
                error.name(),
                error.detail(),
                pci.bar_base,
                report.bar_base,
                report.bar_size,
                bar_pa,
                dev_off,
                srv.device_status(&bus),
                raw[0],
                raw[1],
                raw[2],
                raw[3],
                raw[4],
                raw[5],
                raw[6],
                raw[7],
                probe_ok
            );
            vifast_user_abi::exit(0);
        }
    };
    // `# input: ready` — driver đã arm đủ đệm; runner/người đọc biết phím gửi **sau** dòng này là
    // chắc chắn vào ring (QEMU **đệm** sự kiện khi ring rỗng, nên gửi trước cũng không mất).
    //
    // Dòng marker phải **đúng** `# input: ready` (không kèm trường): `lib/monitor-sendkey.py`
    // chờ đúng chuỗi `# input: ready\n` trong log để gửi phím — gộp trường vào cùng dòng làm nó
    // không bao giờ khớp (đo được ở lượt chạy đầu của `KT-423j`: `fail reason=ready-timeout`).
    input_line!("ready");
    input_line!(
        "dev device=0x{:04x} vendor=0x{:04x} bar_pa=0x{:x} bar_size={} dma_pa=0x{:x} queues=2 event_q={} status_q={} ioas={}",
        srv_report.device,
        srv_report.vendor,
        bar_pa,
        srv_report.bar_size,
        dma_pa,
        srv.event_queue_size(),
        srv.status_queue_size(),
        match ioas {
            Some(domain) => domain as i64,
            None => -1,
        }
    );

    // (5) **`KT-474`** — đường **ngắt thật**: bind line PCI INTx của bàn phím rồi chặn trên
    // `Notification` (`Recv` = `Notification.Wait`). Kernel chỉ mở **cửa sổ ngắt** S-mode trong
    // lúc driver chặn (`proc_irq.rs`); driver **không** poll thiết bị để chờ dữ liệu.
    //
    // Thứ tự xử lý **bắt buộc** (ack/re-arm an toàn, PLIC level-triggered):
    //   đọc ISR (xoá nguồn INTx, QEMU `virtio_pci_isr_read` gọi `pci_irq_deassert`) →
    //   vét ring → **`IrqHandler.Ack`** (kernel mới bật lại line PLIC).
    // Ack trước khi đọc ISR ⇒ nguồn còn mức cao ⇒ PLIC báo lại ngay (bão ngắt).
    let mut clock = SpinClock::new(POLL_SPINS);
    let mut key: Option<InputEvent> = None;
    let mut rounds = 0usize;
    let mut irq_count = 0u32;
    let mut isr_hits = 0u32;
    let mut acks = 0u32;
    let mut word = 0u64;
    let mut badge = 0u64;
    let mut irq_bound = false;
    match bind_irq(&mut inv, &ecam, found.bdf) {
        BindIrq::Bound { line, pin, handler } => {
            irq_bound = true;
            while irq_count < IRQ_MAX && key.is_none() {
                // `Notification.Wait` thật: TCB chặn (`BlockedOnNotification`) tới khi kernel
                // `irq_deliver` → `notification_signal`; payload `(word, badge)` do core giao.
                let r = recv(NTFN_SLOT, REPLY_NONE);
                if r[0] != 0 {
                    input_line!("irq none stage=recv abi={}", r[0]);
                    break;
                }
                irq_count += 1;
                if irq_count == 1 {
                    word = r[1];
                    badge = r[4];
                }
                // **Đọc ISR trước** — 1 byte, xoá nguồn INTx (không đọc = bão ngắt khi Ack).
                let isr = bus.read8(srv.isr_addr());
                if isr != 0 {
                    isr_hits += 1;
                }
                // Vét ring **không chờ** (ngắt đã báo có dữ liệu): `poll` một lượt/sự kiện.
                while key.is_none() {
                    match srv.poll(&mut bus, &mut dma) {
                        Poll::Event(event) => {
                            if is_key(event) {
                                key = Some(event);
                            }
                        }
                        Poll::NoInput => break,
                    }
                }
                // **Ack = unmask**: chỉ sau khi ISR đã xoá ⇒ line không tự bắn lại.
                if inv.invoke(handler, vifast_abi::IRQHANDLER_ACK, [0; 4]).is_ok() {
                    acks += 1;
                }
            }
            rounds = 1;
            let lost = irq_count.saturating_sub(isr_hits);
            let handled = u8::from(key.is_some() && acks > 0);
            input_line!(
                "irq line={} pin={} irq_count={} isr_hits={} handled={} lost={} acks={} word=0x{:x} badge=0x{:x} events={} errors={}",
                line,
                pin,
                irq_count,
                isr_hits,
                handled,
                lost,
                acks,
                word,
                badge,
                srv.stats().events,
                srv.stats().errors
            );
        }
        BindIrq::Failed { stage, code } => {
            // Ca âm **fail-closed**: không có đường ngắt ⇒ in lý do có tên rồi rơi về poll có
            // trần (dữ liệu vẫn đọc được ⇒ không "mất" gì; không bao giờ chờ vô vọng).
            input_line!("irq none stage={} code={}", stage, code);
        }
    }
    if !irq_bound {
        // (5b) Đường **cũ** (poll có trần) — giữ cho ca âm `input-no-irq`/thiết bị không INTx.
        while rounds < POLL_ROUNDS && key.is_none() {
            rounds += 1;
            loop {
                match srv.poll_bounded(&mut bus, &mut dma, &mut clock) {
                    Poll::Event(event) => {
                        if is_key(event) {
                            key = Some(event);
                            break;
                        }
                        // `EV_SYN`/`EV_REL` không phải phím — đếm rồi đọc tiếp (không bỏ lượt).
                        let _ = EV_SYN;
                    }
                    Poll::NoInput => break,
                }
            }
            if key.is_none() {
                let _ = syscall7(SYS_YIELD, 0, 0, 0, 0, 0, 0);
            }
        }
    }
    let stats = srv.stats();
    match key {
        Some(event) => {
            let shift = false;
            let ascii = vifast_virtio::input::key_to_ascii(event.code, shift);
            match ascii {
                Some(byte) => input_line!(
                    "key {} code={} ascii=0x{:02x} value={} rounds={} events={} syncs={} key_downs={} errors={} len_mismatch={} id_mismatch={} notifies={}",
                    core::str::from_utf8(&[byte]).unwrap_or("?"),
                    event.code,
                    byte,
                    event.value,
                    rounds,
                    stats.events,
                    stats.syncs,
                    stats.key_downs,
                    stats.errors,
                    stats.len_mismatch,
                    stats.id_mismatch,
                    stats.notifies
                ),
                None => input_line!(
                    "key ? code={} value={} ascii=none rounds={} events={}",
                    event.code,
                    event.value,
                    rounds,
                    stats.events
                ),
            }
        }
        None => input_line!(
            "none rounds={} events={} timeouts={} errors={} key_downs={}",
            rounds,
            stats.events,
            stats.timeouts,
            stats.errors,
            stats.key_downs
        ),
    }
    // **`KT-435`** — phím → **byte terminal** qua đúng hợp đồng `term.vidl` (`D2-262`): `TermIn`
    // dịch sự kiện virtio-input thành byte rồi `term.get` trả `status | (len << 8)`. Đây là nửa
    // **input** của terminal (nửa hiển thị là `gpusrv::term`, chấm bằng ảnh PPM trong `gpu.sh`):
    // rig `product-input` **không** có cap `virtio-gpu`, nên khâu "phím → pixel" trong **một**
    // tiến trình cần rig mở **cả hai** thiết bị — việc của `v2/kernel` (`build.rs`/`proc_input`),
    // đã ghi trong báo cáo `KT-435`.
    match key {
        Some(event) => {
            let mut terminal = vifast_inputsrv::term::TermIn::new();
            let fed = terminal.feed(event);
            let mut echo = [0u8; 8];
            let status = terminal.get(echo.len(), &mut echo);
            let bytes = usize::try_from((status >> 8) & 0x00FF_FFFF).unwrap_or(0).min(echo.len());
            let text = core::str::from_utf8(&echo[..bytes]).unwrap_or("?");
            let ascii = vifast_virtio::input::key_to_ascii(event.code, false);
            term_line!(
                "key {} code={} ascii={} echo={} fed={} get=0x{:x} bytes={} pending={} drops={} ok=1",
                text,
                event.code,
                match ascii {
                    Some(byte) => EchoByte(byte),
                    None => EchoByte(0),
                },
                text,
                fed,
                status,
                bytes,
                terminal.pending(),
                terminal.dropped()
            );
        }
        None => term_line!("key none echo= reason=no-key ok=0"),
    }
    let _ = syscall7(SYS_YIELD, 0, 0, 0, 0, 0, 0);
    vifast_user_abi::exit(0);
}
