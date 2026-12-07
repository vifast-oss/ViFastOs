// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-451`** (`D2-314` Đợt 3) — `iommu_user.elf`: **tiến trình U-mode thật** gọi **bốn**
//! syscall IOMMU trên QEMU `-device virtio-iommu-pci`:
//! `IOSpace.Attach` → `Frame.MapIo` → `IOSpace.Flush` → `Frame.UnmapIo`, cả bốn phải trả
//! **`Ok (0)`** (không `NotSupported(18)`), cộng **ca âm** `UnmapIo` lần hai ⇒ `NotMapped (11)`.
//!
//! # Vì sao chương trình này tồn tại
//!
//! `KT-419d` chứng minh glue `virtio-iommu` bằng **rig kernel** (hook gọi thẳng, không qua
//! syscall). `KT-451` đóng nợ `F4`: hook phải chạy **ngoài** `with_machine` trên **đường syscall
//! sản phẩm**, và bằng chứng phải là **U-mode thật** — chương trình này là phía U-mode của phép
//! chứng minh đó. Rig kernel (`kbin-riscv64/src/ktest_iommu_user.rs`) cấp cap + kiểm **độc lập**
//! (bảng `IoTable` core, bộ đếm hook, PTE/PA, ca âm DMA).
//!
//! # Hợp đồng với kernel (ảnh `ktest-iommu-user`)
//!
//! | khe CSpace | cap | quyền |
//! |---|---|---|
//! | 0 | `Untyped` **RAM** (16 KiB) — nguồn `Retype(Frame, 12)` | `RIGHTS_ALL` |
//! | 1 | **trống** — đích `Retype(Frame, 12)` (chương trình tự tạo `Frame` của nó) | — |
//! | 2 | `IOSpace` — rig kernel tạo (`Untyped.Retype` từ U-mode **chỉ** cho `Frame`/`PageTable`/
//!   `VSpace`, `vifast-core::invoke::retype_target`; quyết định của core, **không** đổi ở đây) | `RIGHTS_ALL` |
//!
//! `a0` của `_start` = **BDF nén** của `virtio-rng` (thiết bị DMA sau IOMMU) — rig quét ECAM
//! (`iommu::find_rng_bdf`) rồi truyền qua `user::enter(loaded, bdf)`. Chương trình **không** tự
//! quét PCI (U-mode không có quyền chạm ECAM ở ảnh này).
//!
//! # Bằng chứng in ra (runner `iommu-user.sh` bắt buộc)
//!
//! ```text
//! # iommu u: retype frame=0 iospace=0
//! # iommu u: attach err=0 domain=0
//! # iommu u: map err=0 iova=0x10001000
//! # iommu u: flush err=0
//! # iommu u: unmap err=0
//! # iommu u: unmap2 err=11
//! # iommu u: done ok=1
//! ```
//!
//! Mọi số in ra là **giá trị trả về thật** của syscall (`a0`/`a1`), không hardcode; `iova` in từ
//! hằng [`IOVA`] (một nguồn với rig: rig `assert` hằng này bằng `iommu::RNG_IOVA_DATA`).
//!
//! Không `unsafe`, không `asm!`: mọi `ecall` qua shim `vifast_user_abi` (R5), mọi hằng ABI lấy
//! từ `vifast_abi` (sinh từ `spec/abi.toml`, `D2-11`).
#![no_std]
#![no_main]
#![forbid(unsafe_code)]

extern crate vifast_abi;
extern crate vifast_iommu_entry;
extern crate vifast_user_abi;

use core::fmt::{self, Write};

use vifast_user_abi::{call, exit, info, init_ipc_buffer, put};

// `_start(a0 = bdf)` do shim `vifast_iommu_entry` phát ra (`#[no_mangle]` là thuộc tính unsafe
// nên phải nằm ở crate khác — xem `init/iommu_arg_entry.rs`).
vifast_iommu_entry::entry_arg!(rt_start);

// ---------------------------------------------------------------------------------------------
// Bố cục CSpace do rig dựng — **hằng chia sẻ** với `kbin-riscv64/src/ktest_iommu_user.rs`.
// ---------------------------------------------------------------------------------------------

/// Khe cap `Untyped` RAM (cap được gọi của `Untyped.Retype`).
const SLOT_UNTYPED: u64 = 0;
/// Khe **trống** — đích `Retype(Frame, 12)`.
const SLOT_FRAME: u64 = 1;
/// Khe cap `IOSpace` do **rig kernel** cấp (`Unix` không tự tạo được — xem đầu tệp).
const SLOT_IOSPACE: u64 = 2;

/// IOVA chương trình map `Frame` của chính nó vào **đúng** chỗ driver `virtio-rng` sẽ DMA tới
/// (`iommu::RNG_IOVA_DATA`, `0x1000_1000`). Rig `assert` hằng này để hai phía không trôi.
const IOVA: u64 = 0x1000_1000;
/// Cỡ trang của `Frame` (`Untyped.Retype`).
const SIZE_BITS: u64 = 12;
/// Cờ `Frame.MapIo` thô: `READ | WRITE` (cùng bit `Frame.Map`).
const IO_RW: u64 = 0b11;
/// Mã `NotMapped` (11) của ABI — lấy từ `spec/abi.toml` qua `vifast_abi`, không chép tay.
fn not_mapped() -> u64 {
    let mut i = 0usize;
    while i < vifast_abi::ERRORS.len() {
        if vifast_abi::ERRORS[i].0 == "NotMapped" {
            return u64::from(vifast_abi::ERRORS[i].1);
        }
        i += 1;
    }
    u64::MAX
}

/// `id` của object (`Frame` = 11, `IOSpace` = 14) — từ `spec/abi.toml`, không chép số (D2-11).
fn object_id(want: &str) -> u64 {
    let mut i = 0usize;
    while i < vifast_abi::CORE_OBJECTS.len() {
        if vifast_abi::CORE_OBJECTS[i].0 == want {
            return u64::from(vifast_abi::CORE_OBJECTS[i].1);
        }
        i += 1;
    }
    // Không có trong spec ⇒ giá trị không thể là object hợp lệ; `Retype` sẽ từ chối.
    u64::MAX
}

/// Bộ đệm **một dòng** trên stack (không cấp phát): mỗi dòng bằng chứng đi qua **đúng một**
/// `DebugPutStr`, nên dòng `# sys: …` do kernel in **sau** mỗi syscall không chen vào giữa
/// (runner so dòng nguyên vẹn).
struct Line {
    buf: [u8; 96],
    len: usize,
}

impl Line {
    fn new() -> Self {
        Self {
            buf: [0; 96],
            len: 0,
        }
    }

    fn flush(&self) {
        put(&self.buf[..self.len]);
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

/// In **một** dòng bằng chứng bằng **một** syscall (`DebugPutStr`).
fn say(args: fmt::Arguments<'_>) {
    let mut line = Line::new();
    let _ = line.write_fmt(args);
    let _ = line.write_str("\n");
    line.flush();
}

/// Entry (gọi từ `_start` của shim): dựng IPC buffer, chạy thân, `Exit(0/1)`.
fn rt_start(rng_bdf: u64) -> ! {
    init_ipc_buffer();
    let ok = rt_main(rng_bdf);
    exit(if ok { 0 } else { 1 })
}

/// Thân chương trình — trả `true` ⇔ **cả bốn** syscall trả `Ok (0)` **và** ca âm đúng mã.
fn rt_main(rng_bdf: u64) -> bool {
    let mut ok = true;

    // ------------------------------------------------------------------ 1) Untyped → Frame/IOSpace
    //
    // `Untyped.Retype`: MR0 = khe đích, MR1 = type, MR2 = size_bits, MR3 = flags (0).
    let frame = call(
        SLOT_UNTYPED,
        info(vifast_abi::UNTYPED_RETYPE, 0, false, 4),
        [SLOT_FRAME, object_id("Frame"), SIZE_BITS, 0],
    );
    let retype_frame = frame[0] == 0 && frame[1] == SLOT_FRAME;
    ok &= retype_frame;
    say(format_args!(
        "# iommu u: retype frame={} iospace=rig",
        u8::from(retype_frame)
    ));

    // ------------------------------------------------------------------ 2) IOSpace.Attach(bdf)
    //
    // Cap được gọi = `IOSpace` (khe 2); `a1` = `domain` core cấp (chỉ chẩn đoán).
    let attach = call(
        SLOT_IOSPACE,
        info(vifast_abi::IOSPACE_ATTACH, 0, false, 1),
        [rng_bdf, 0, 0, 0],
    );
    let domain = attach[1];
    ok &= attach[0] == 0;
    say(format_args!(
        "# iommu u: attach err={} domain={}",
        attach[0], domain
    ));

    // ---------------------------------------------------------------- 3) Frame.MapIo(IOVA→PA)
    //
    // Cap được gọi = `Frame` (khe 1); MR0 = CPTR `IOSpace` (khe 2), MR1 = IOVA, MR2 = cờ thô.
    let map = call(
        SLOT_FRAME,
        info(vifast_abi::FRAME_MAPIO, 0, false, 3),
        [SLOT_IOSPACE, IOVA, IO_RW, 0],
    );
    ok &= map[0] == 0;
    say(format_args!(
        "# iommu u: map err={} iova=0x{:x}",
        map[0], IOVA
    ));

    // ---------------------------------------------------------------- 4) IOSpace.Flush
    //
    // Arity 0 = xả **toàn domain** (không đổi bảng IOVA; `virtio-iommu` áp MAP/UNMAP đồng bộ).
    let flush = call(
        SLOT_IOSPACE,
        info(vifast_abi::IOSPACE_FLUSH, 0, false, 0),
        [0, 0, 0, 0],
    );
    ok &= flush[0] == 0;
    say(format_args!("# iommu u: flush err={}", flush[0]));

    // ---------------------------------------------------------------- 5) Frame.UnmapIo
    let unmap = call(
        SLOT_FRAME,
        info(vifast_abi::FRAME_UNMAPIO, 0, false, 2),
        [SLOT_IOSPACE, IOVA, 0, 0],
    );
    ok &= unmap[0] == 0;
    say(format_args!("# iommu u: unmap err={}", unmap[0]));

    // ------------------------------------------- 6) Ca âm: lần gỡ thứ hai ⇒ `NotMapped` (11)
    //
    // Chứng minh `commit` của core kiểm **trạng thái thật** (không `Ok` giả) và hook `unmap`
    // không bị gọi lần hai (rig kiểm `unmap` của driver tăng đúng **một** cho IOVA này).
    let again = call(
        SLOT_FRAME,
        info(vifast_abi::FRAME_UNMAPIO, 0, false, 2),
        [SLOT_IOSPACE, IOVA, 0, 0],
    );
    let expected = not_mapped();
    ok &= again[0] == expected;
    say(format_args!(
        "# iommu u: unmap2 err={} expect={}",
        again[0], expected
    ));

    say(format_args!("# iommu u: done ok={}", u8::from(ok)));
    ok
}
