// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-420g`** (`D2-275` §3) — [`open`]: `PciReport` + cửa sổ BAR + token DMA ⇒ bộ ba mà driver
//! W9 cần: [`Transport`] (địa chỉ bốn vùng capability), [`BarWindow`] (`MmioBus`), [`DmaArena`]
//! (`DmaPool`).
//!
//! # Vì sao có đúng một hàm `open`
//!
//! Ba driver (`netsrv`/`blksrv`/`gpusrv`) khởi tạo **giống nhau** 4 bước: kiểm capability nằm
//! trong BAR → `Transport::from_report` → dựng cửa sổ MMIO → dựng arena DMA. Chép 4 bước đó 3 lần
//! là 3 chỗ để lệch (`D2-110A`); `open` gộp lại và **kiểm một lần**:
//!
//! | Kiểm | `Err` | Vì sao fail-closed |
//! |---|---|---|
//! | `report.bar_size == 0` | [`OpenError::EmptyBar`] | BAR chưa được gán (firmware/`discover` hỏng) |
//! | `report.bar_base == 0` | [`OpenError::BarBaseZero`] | PA 0 là "chưa map", không phải BAR hợp lệ |
//! | capability khác BAR của báo cáo | [`OpenError::CapWrongBar`] | `Transport` sẽ trỏ sang BAR khác ⇒ đọc rác |
//! | `cap.offset + cap.length > bar_size` | [`OpenError::CapOutOfBar`] | cửa sổ BAR không phủ capability ⇒ truy cập ngoài vùng đã map |
//! | `bar.len() < bar_size` | [`OpenError::BarTooSmall`] | cửa sổ `MmioRegion` hẹp hơn BAR vật lý ⇒ mất thanh ghi |
//! | arena DMA < 1 trang / base 0 | [`OpenError::ArenaTooSmall`]/[`OpenError::ArenaBaseZero`] | mọi driver `alloc(4096, 4096)` ở dòng đầu `init` |
//!
//! `PciReport` đến từ [`vifast_virtio::pcibus`] (`discover`/`probe_assigned`) hoặc từ `pcidrv`;
//! `bar` là [`MmioRegion`] do `pcidrv::claim` map từ cap `Frame` device (VA tuỳ ý — `BarWindow`
//! dịch theo `report.bar_base`); `dma` là token từ
//! [`vifast_user_abi::dma::DmaRegion::map_from_cap`] (`KT-420g`).
#![forbid(unsafe_code)]

use vifast_user_abi::dma::DmaBuf as Token;
use vifast_user_abi::mmio::MmioRegion;
use vifast_virtio::blkdev::Transport;
use vifast_virtio::pcibus::PciReport;

use crate::bus::BarWindow;
use crate::pool::DmaArena;

/// Lỗi [`open`] — **mỗi biến thể là một bất biến bị vi phạm**, không có "lỗi khác".
///
/// `#[repr(u8)]` để evidence W9 in được mã số ổn định (`open_err=…`) mà không cần `Display`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum OpenError {
    /// `report.bar_size == 0` — BAR chưa được gán.
    EmptyBar = 1,
    /// `report.bar_base == 0` — PA 0 là giá trị dành riêng "chưa map".
    BarBaseZero = 2,
    /// Một capability khai BAR khác `report.bar_index` (driver chỉ map **một** BAR).
    CapWrongBar = 3,
    /// `cap.offset + cap.length` vượt `report.bar_size` — capability không nằm trong BAR.
    CapOutOfBar = 4,
    /// Cửa sổ [`MmioRegion`] hẹp hơn `report.bar_size`.
    BarTooSmall = 5,
    /// Arena DMA rỗng (không thể qua `DmaBuf::new`; phòng thủ).
    ArenaEmpty = 6,
    /// Arena DMA có địa chỉ thiết bị gốc `0`.
    ArenaBaseZero = 7,
    /// Arena DMA nhỏ hơn một trang DMA ([`vifast_virtio::dma::DMA_PAGE_BYTES`]).
    ArenaTooSmall = 8,
}

/// **Mở một thiết bị virtio-pci** trong U-mode: kiểm capability/BAR rồi dựng transport + cửa sổ
/// MMIO + arena DMA.
///
/// Trả `(transport, window, arena)` — dùng ngay với driver của `vifast-virtio`:
///
/// ```text
/// let (transport, mut bus, mut dma) = vifast_virtio_u::open(&report, &bar, token)?;
/// net.init(&mut bus, &transport, &mut dma)?;      // netdev::Net
/// blk.init(&mut bus, &transport, &mut dma)?;      // blkdev::Blk
/// gpu.init(&mut bus, &transport, &mut dma)?;      // gpudev::Gpu
/// ```
///
/// `open` **không** chạm thiết bị (0 MMIO read/write): chỉ kiểm số học trên `PciReport` và dựng
/// giá trị. Nhờ vậy host test kiểm được toàn bộ đường lỗi mà không cần BAR thật.
///
/// `dma` **bị tiêu thụ kể cả khi `Err`**: token là `!Copy` và mọi lỗi ở đây là lỗi lập trình/cấu
/// hình phần cứng — trả token lại để "thử lại" trên vùng mơ hồ là đúng thứ fail-closed muốn tránh.
pub fn open<'a>(
    report: &PciReport,
    bar: &'a MmioRegion,
    dma: Token,
) -> Result<(Transport, BarWindow<'a>, DmaArena), OpenError> {
    if report.bar_size == 0 {
        return Err(OpenError::EmptyBar);
    }
    if report.bar_base == 0 {
        return Err(OpenError::BarBaseZero);
    }
    // Cả bốn capability phải nằm trong **cùng** BAR mà báo cáo chọn, và trong `bar_size`.
    let caps = report.caps;
    for cap in [caps.common, caps.notify, caps.isr, caps.device] {
        if cap.bar != report.bar_index {
            return Err(OpenError::CapWrongBar);
        }
        let end = (cap.offset as u64)
            .checked_add(cap.length as u64)
            .ok_or(OpenError::CapOutOfBar)?;
        if end > report.bar_size {
            return Err(OpenError::CapOutOfBar);
        }
    }
    // Cửa sổ phải phủ **toàn bộ** BAR: `Transport` tính địa chỉ từ `bar_base` + offset của
    // capability, nên thiếu byte nào của BAR là thiếu thanh ghi (không thể bù bằng đọc lẻ).
    if (bar.len() as u64) < report.bar_size {
        return Err(OpenError::BarTooSmall);
    }
    let transport = Transport::from_report(report);
    let window = BarWindow::new(bar, report.bar_base);
    let arena = DmaArena::new(dma)?;
    Ok((transport, window, arena))
}

#[cfg(test)]
mod tests {
    use super::{open, OpenError};
    use vifast_user_abi::dma::{DmaBuf as Token, DmaRegion};
    use vifast_user_abi::mmio::MmioRegion;
    use vifast_user_abi::page::Frame;
    use vifast_virtio::dma::DmaPool;
    use vifast_virtio::mmio::MmioBus;
    use vifast_virtio::pci::{BarKind, VirtioCap, VirtioCaps};
    use vifast_virtio::pcibus::PciReport;

    const BAR_BASE: u64 = 0x3000_0000;
    const BAR_SIZE: u64 = 0x4000;
    const BAR_INDEX: u8 = 4;

    /// Bộ đệm "BAR" 16 KiB căn 8 trên host (identity về **offset**, không phải về PA).
    #[repr(align(8))]
    struct Bar([u8; 16 * 1024]);

    fn bar() -> Bar {
        Bar([0u8; 16 * 1024])
    }

    fn region(bar: &Bar) -> MmioRegion {
        match MmioRegion::new(bar.0.as_ptr() as usize, BAR_SIZE as usize) {
            Ok(region) => region,
            Err(error) => panic!("cửa sổ BAR host phải hợp lệ: {error:?}"),
        }
    }

    const fn cap(offset: u32, length: u32) -> VirtioCap {
        VirtioCap {
            cap_type: vifast_virtio::pci::CapType::Common,
            bar: BAR_INDEX,
            offset,
            length,
        }
    }

    fn caps() -> VirtioCaps {
        VirtioCaps {
            common: cap(0x0000, 0x40),
            notify: cap(0x1000, 0x100),
            device: cap(0x2000, 0x100),
            isr: cap(0x3000, 0x10),
            notify_off_multiplier: 2,
            bar: BAR_INDEX,
        }
    }

    fn report() -> PciReport {
        PciReport {
            access: 1,
            ecam_base: 0x3000_0000,
            functions_seen: 1,
            bus: 0,
            dev: 6,
            func: 0,
            vendor: 0x1af4,
            device: 0x1001,
            class: 0x01_00_00,
            revision: 0,
            subclass: 0,
            prog_if: 0,
            header_type: 0,
            bar_index: BAR_INDEX,
            bar_kind: BarKind::Memory64,
            bar_size: BAR_SIZE,
            bar_base: BAR_BASE,
            bar_assigned: BAR_BASE,
            bar_readback: BAR_BASE,
            command: 0x0006,
            caps: caps(),
            ecam_addr: 0,
            ecam_pa: 0,
            ecam_va: 0,
            other_bars: 0,
            reserved_ranges: 0,
            overlap_checked: true,
            cap_ranges_ok: true,
        }
    }

    /// Token 4 KiB trên khung host, iova = `pa` (vắng IOMMU).
    #[repr(align(4096))]
    struct Page([u8; 4096]);

    fn token(page: &mut Page) -> Token {
        let base = page.0.as_mut_ptr() as usize;
        let frame = Frame::new(base, 1).expect("khung 4 KiB căn trang");
        let region = DmaRegion::from_frame(&frame, base).expect("token host");
        match Token::new(region, 0, 4096, 0x8000_0000) {
            Ok(token) => token,
            Err(error) => panic!("token host phải hợp lệ: {error:?}"),
        }
    }

    #[test]
    fn open_hop_le_tra_du_batransport_cua_so_arena() {
        let bar = bar();
        let region = region(&bar);
        let mut page = Page([0u8; 4096]);
        let (transport, mut window, mut arena) =
            open(&report(), &region, token(&mut page)).expect("báo cáo + BAR + token hợp lệ");
        // `Transport` = `from_report`: địa chỉ tuyệt đối = BAR base + offset capability.
        assert_eq!(transport.bar_base, BAR_BASE);
        assert_eq!(transport.common, BAR_BASE, "common = bar_base + 0");
        assert_eq!(transport.notify, BAR_BASE + 0x1000);
        assert_eq!(transport.device_cfg, BAR_BASE + 0x2000);
        assert_eq!(transport.isr, BAR_BASE + 0x3000);
        assert_eq!(transport.notify_mul, 2);
        assert_eq!(transport.vendor, 0x1af4);
        assert_eq!(transport.device, 0x1001);
        // Cửa sổ dịch PA → offset: ghi thanh ghi status (common + 0x14) chạm đúng `mem[0x14]`.
        window.write8(transport.common + 0x14, 0x0F);
        assert_eq!(window.read8(transport.common + 0x14), 0x0F);
        assert_eq!(
            bar.0[0x14], 0x0F,
            "offset trong BAR = caps.common.offset + 0x14"
        );
        assert_eq!(window.base_pa(), BAR_BASE);
        assert_eq!(window.faults(), 0);
        // Arena DMA: `base_pa` = iova của token; cấp được đúng một trang như driver thật.
        assert_eq!(arena.base_pa(), 0x8000_0000);
        let ring = arena.alloc(4096, 4096).expect("arena 4 KiB cấp một trang");
        assert_eq!(ring.pa, 0x8000_0000);
        assert_eq!(arena.faults(), 0);
    }

    #[test]
    fn open_tu_choi_cap_ngoai_bar() {
        let bar = bar();
        let region = region(&bar);
        let mut base = report();
        base.caps.common = cap(0x3FF0, 0x20); // 0x4010 > bar_size 0x4000
        let mut page = Page([0u8; 4096]);
        assert_eq!(
            open(&base, &region, token(&mut page)).err(),
            Some(OpenError::CapOutOfBar)
        );
        // Tràn `u32 offset + length` (dựng được từ PCI rác) cũng là `CapOutOfBar`, không wrap.
        let mut overflow = report();
        overflow.caps.notify = cap(u32::MAX, 0x1000);
        let mut page = Page([0u8; 4096]);
        assert_eq!(
            open(&overflow, &region, token(&mut page)).err(),
            Some(OpenError::CapOutOfBar)
        );
    }

    #[test]
    fn open_tu_choi_cap_khac_bar_va_bar_hep() {
        let bar = bar();
        let region = region(&bar);
        let mut wrong_bar = report();
        wrong_bar.caps.isr = VirtioCap {
            cap_type: vifast_virtio::pci::CapType::Isr,
            bar: BAR_INDEX + 1,
            offset: 0x3000,
            length: 0x10,
        };
        let mut page = Page([0u8; 4096]);
        assert_eq!(
            open(&wrong_bar, &region, token(&mut page)).err(),
            Some(OpenError::CapWrongBar)
        );
        // Cửa sổ MMIO hẹp hơn BAR vật lý ⇒ `BarTooSmall` (không cắt bớt BAR).
        let mut page = Page([0u8; 4096]);
        let small = match MmioRegion::new(bar.0.as_ptr() as usize, 0x1000) {
            Ok(region) => region,
            Err(error) => panic!("cửa sổ nhỏ phải hợp lệ: {error:?}"),
        };
        assert_eq!(
            open(&report(), &small, token(&mut page)).err(),
            Some(OpenError::BarTooSmall)
        );
    }

    #[test]
    fn open_tu_choi_bar_chua_gan_va_base_0() {
        let bar = bar();
        let region = region(&bar);
        let mut empty = report();
        empty.bar_size = 0;
        let mut page = Page([0u8; 4096]);
        assert_eq!(
            open(&empty, &region, token(&mut page)).err(),
            Some(OpenError::EmptyBar)
        );
        let mut no_base = report();
        no_base.bar_base = 0;
        let mut page = Page([0u8; 4096]);
        assert_eq!(
            open(&no_base, &region, token(&mut page)).err(),
            Some(OpenError::BarBaseZero)
        );
        // `bar_size` hợp lệ nhưng BAR 0 ⇒ `CapOutOfBar` (không đoán, không cắt).
        let mut zero = report();
        zero.bar_size = 0x10;
        let mut page = Page([0u8; 4096]);
        assert_eq!(
            open(&zero, &region, token(&mut page)).err(),
            Some(OpenError::CapOutOfBar)
        );
    }
}
