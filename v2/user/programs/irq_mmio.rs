// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-419e`** (`D2-273` PA (a)) — `irq_mmio.elf`: bằng chứng **ảnh thật** rằng U-mode nhận
//! **Device `Untyped`** phủ `UART0_BASE` (`0x1000_0000`, 4 KiB), tự `Untyped.Retype(Frame, 12)`,
//! tự `Frame.Map(..., device=true, RW)` vào **VSpace của chính nó**, rồi đọc thanh ghi **`LSR`**
//! (`offset 5`) của ns16550a thật trên QEMU `riscv64` qua [`MmioRegion`] — và ca âm
//! **`DEVICE+EXEC ⇒ WxViolation (4)`** không cài PTE.
//!
//! # Vì sao chương trình này tồn tại (gạch (4b) của `KT-419`)
//!
//! `KT-420d` đã đóng `MmioRegion`/`DmaBuf` **an toàn** nhưng bằng chứng mới là host test +
//! `u1a.elf` (không có cap thiết bị). `KT-419e` là mắt xích còn thiếu: **U-mode thật** trên QEMU
//! thật, đi trọn chuỗi `Device Untyped → Retype → Map → LSR` — đúng đường mà `KT-423b`/`423g`
//! (`nvmesrv`) và `pcidrv` sẽ dùng ở W9 (`D2-273` mục 2).
//!
//! # Hợp đồng với kernel (ảnh `ktest-irq`, `src/ktest_irq_image.rs`)
//!
//! CSpace của chương trình do rig kernel dựng **đúng ba cap** (khe cố định, cùng nguồn với
//! `ktest_con`/`ktest_user`: `Untyped` ở khe **0** của CNode gốc):
//!
//! | khe | cap | quyền |
//! |---|---|---|
//! | 0 | `Untyped` **Device** phủ `UART0` (`0x1000_0000`, 4 KiB) | `RIGHTS_ALL` |
//! | 1 | `VSpace` của **chính chương trình** (cap `WRITE`) | `RIGHTS_ALL` |
//! | 2 | **trống** — đích của `Untyped.Retype` (Frame) | — |
//!
//! `Retype`/`Map` đi qua **invocation** (`Call` trên cap khác Endpoint, `label` = method —
//! `D2-97`), đúng kênh ABI `spec/abi.toml` `[method_signature."Untyped.Retype"]` /
//! `[method_signature."Frame.Map"]`; `WxViolation` lấy **số** từ `vifast_abi::ERRORS` (không chép
//! tay — `D2-11`).
//!
//! # Bằng chứng in ra (runner `ktest.sh` bắt buộc)
//!
//! ```text
//! # irq mmio: retype err=0 slot=2
//! # irq mmio: map err=0 va=0x50000000
//! # irq mmio: lsr=0x60 tx_empty=1
//! # irq mmio neg: wx=4 atomic=1
//! # irq mmio: done ok=1
//! ```
//!
//! * `tx_empty=1` ⇔ `LSR & 0x60 != 0` (`THRE|TEMT`) — **đọc thật** từ thanh ghi, không hardcode.
//! * `atomic=1` ⇔ ca âm trả đúng `WxViolation` **và** lần `Frame.Map` thử lại trên **cùng VA**
//!   với cờ hợp lệ trả `0` — nếu ca âm đã cài PTE, lần thử lại phải là `AlreadyMapped (10)`.
//!
//! Không `unsafe`, không `asm!`: mọi truy cập MMIO đi qua `vifast_rt::MmioRegion` (`KT-420d`),
//! mọi `ecall` qua shim `vifast_user_abi` (R5).
#![no_std]
#![no_main]
#![forbid(unsafe_code)]

extern crate vifast_abi;
extern crate vifast_irq_entry;
extern crate vifast_rt;
extern crate vifast_user_abi;

use core::fmt::{self, Write};

use vifast_rt::{BumpAlloc, MmioRegion};
use vifast_user_abi::{call, exit, info, init_ipc_buffer, put};

/// `#[global_allocator]` — bắt buộc khi link `vifast-rt` với `--cfg rt_alloc` (cùng khuôn
/// `u1a.rs`): arena bump 8 KiB của shim. Phần `unsafe` của `GlobalAlloc` nằm ở
/// `v2/user/runtime/lib.rs` (allowlist `D2-17`), **không** ở tệp này — nhờ vậy
/// `#![forbid(unsafe_code)]` ở trên là bằng chứng biên dịch, không phải lời hứa.
#[global_allocator]
static ALLOC: BumpAlloc = BumpAlloc;

// `_start` (ký hiệu `ENTRY(_start)` của `init/init.ld`) do shim `vifast_irq_entry` phát ra:
// `#[no_mangle]` là thuộc tính unsafe nên không viết được **trong** crate `forbid(unsafe_code)`
// — macro từ crate khác thì được (xem đầu `irq_mmio_entry.rs`).
vifast_irq_entry::entry!(rt_start);

// ---------------------------------------------------------------------------------------------
// Bố cục CSpace do rig kernel dựng — **hằng chia sẻ** với `kbin-riscv64/src/ktest_irq_image.rs`
// (cùng khe `Untyped` = 0 của `ktest_con`/`ktest_user`; `KT-419e`).
// ---------------------------------------------------------------------------------------------

/// Khe cap `Untyped` **Device** phủ `UART0_BASE` (cap được gọi của `Untyped.Retype`).
const SLOT_DEVICE_UNTYPED: u64 = 0;
/// Khe cap `VSpace` của chính chương trình — `MR0` của `Frame.Map`/`Frame.Unmap`.
const SLOT_VSPACE: u64 = 1;
/// Khe **trống** — đích của `Untyped.Retype` (kernel kiểm PTE sau khi chương trình thoát).
const SLOT_FRAME: u64 = 2;

/// VA chương trình tự map thiết bị vào — trong cửa sổ user `[0x4000_0000, 0x8000_0000)`
/// (root index 1 của Sv39), ngoài mọi segment ELF/stack/IPC buffer.
pub const MMIO_VA: u64 = 0x5000_0000;
/// VA của ca âm `DEVICE+EXEC` — **khác VA** trên để lỗi là `WxViolation` (không phải
/// `AlreadyMapped`); kernel đi lại PTE sau khi chương trình thoát và đòi **không** map.
pub const MMIO_NEG_VA: u64 = 0x5000_1000;
/// Cỡ cửa sổ MMIO chương trình đòi map (một khung 4 KiB — phủ 8 thanh ghi 16550).
pub const MMIO_BYTES: usize = 4096;

/// `size_bits` của `Frame` 4 KiB (`Untyped.Retype`).
const SIZE_BITS_4K: u64 = 12;

// Bit cờ `Frame.Map` — **cùng** định nghĩa với `vifast_core::invoke::{MAP_*, DEVICE}`
// (`KT-419e` chỉ đọc các bit này qua ABI, không mở cờ mới).
const MAP_READ: u64 = 1 << 0;
const MAP_WRITE: u64 = 1 << 1;
const MAP_EXEC: u64 = 1 << 2;
const MAP_USER: u64 = 1 << 3;
const MAP_DEVICE: u64 = 1 << 4;

/// Offset thanh ghi **`LSR`** (Line Status Register) của ns16550a.
const LSR_OFFSET: usize = 5;
/// `THRE | TEMT` — transmitter holding/empty: bộ phát rảnh ⇒ đọc được **giá trị thật** của
/// thanh ghi (không phải 0 do bus chưa map: bus chưa map sẽ fault, không trả 0x60).
const LSR_TX_EMPTY: u8 = 0x60;

/// Bộ đệm **một dòng** trên stack (không cấp phát): mỗi dòng bằng chứng đi qua **đúng một**
/// `DebugPutStr`, nên dòng `# sys: …` mà kernel in **sau** mỗi syscall không chen vào giữa
/// (runner so dòng nguyên vẹn bằng `grep -E '^…$'`).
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

/// In **một** dòng bằng chứng bằng **một** syscall (`DebugPutStr`) — xem [`Line`].
fn say(args: fmt::Arguments<'_>) {
    let mut line = Line::new();
    let _ = line.write_fmt(args);
    // `\n` nằm **trong cùng** lượt `DebugPutStr`: kernel in `# sys: …` theo từng syscall, nên nếu
    // xuống dòng bằng lượt thứ hai thì dòng kernel chen vào giữa.
    let _ = line.write_str("\n");
    line.flush();
}

/// `id` của object **`Frame`** lấy từ `spec/abi.toml` qua `vifast-abi` (D2-11) — không chép số.
fn object_id(want: &str) -> u64 {
    for (name, id) in vifast_abi::CORE_OBJECTS {
        if name == want {
            return u64::from(id);
        }
    }
    // Không có trong spec ⇒ giá trị không thể là object hợp lệ; `Retype` sẽ từ chối.
    u64::MAX
}

/// Số hiệu lỗi ABI lấy từ `spec/abi.toml` (`vifast_abi::ERRORS`) — không chép tay `4`.
fn error_id(want: &str) -> u64 {
    for (name, id) in vifast_abi::ERRORS {
        if name == want {
            return u64::from(id);
        }
    }
    u64::MAX
}

/// Entry của chương trình (gọi từ `_start` do shim phát ra): dựng IPC buffer, chạy thân, rồi
/// `Exit(0/1)` — mã thoát được kernel kiểm (`user::enter` trả `exit_code`), không thoát "mù".
fn rt_start() -> ! {
    init_ipc_buffer();
    let ok = rt_main();
    exit(if ok { 0 } else { 1 })
}

/// Thân chương trình; trả `true` ⇔ **mọi** bước xanh (để mã thoát phản ánh đúng).
fn rt_main() -> bool {
    let mut ok = true;

    // ------------------------------------------------------------------ 1) Device Untyped → Frame
    //
    // `Untyped.Retype`: MR0 = khe đích (2, đang trống), MR1 = type `Frame` (11), MR2 = size_bits
    // (12 ⇒ 4 KiB), MR3 = flags (0). Trả `a1` = khe đích. Cap nguồn là cap **được gọi** (khe 0).
    let frame = call(
        SLOT_DEVICE_UNTYPED,
        info(vifast_abi::UNTYPED_RETYPE, 0, false, 4),
        [SLOT_FRAME, object_id("Frame"), SIZE_BITS_4K, 0],
    );
    let retype_ok = frame[0] == 0 && frame[1] == SLOT_FRAME;
    ok &= retype_ok;
    say(format_args!(
        "# irq mmio: retype err={} slot={}",
        frame[0], frame[1]
    ));

    // ------------------------------------------------------------------ 2) Frame.Map(device, RW)
    //
    // `Frame.Map`: MR0 = CPTR cap `VSpace` (1), MR1 = VA, MR2 = flags (R|W|U|Device ⇒ 27).
    // Đây là map **thiết bị** thật: `device=true` (W^X: cấm `Device+EXEC`) + `user=true`.
    let mapped = call(
        SLOT_FRAME,
        info(vifast_abi::FRAME_MAP, 0, false, 3),
        [
            SLOT_VSPACE,
            MMIO_VA,
            MAP_READ | MAP_WRITE | MAP_USER | MAP_DEVICE,
            0,
        ],
    );
    let map_ok = mapped[0] == 0;
    ok &= map_ok;
    say(format_args!(
        "# irq mmio: map err={} va=0x{:x}",
        mapped[0], MMIO_VA
    ));

    // ------------------------------------------------------------------ 3) Đọc LSR **thật**
    //
    // Nếu PTE thiếu/sai quyền, dòng này **không bao giờ** in được (U-mode fault ⇒ kernel halt).
    match MmioRegion::new(MMIO_VA as usize, MMIO_BYTES) {
        Ok(region) => match region.read_u8(LSR_OFFSET) {
            Ok(lsr) => {
                let tx_empty = lsr & LSR_TX_EMPTY != 0;
                ok &= tx_empty;
                say(format_args!(
                    "# irq mmio: lsr=0x{:02x} tx_empty={}",
                    lsr,
                    u8::from(tx_empty)
                ));
            }
            Err(_) => {
                ok = false;
                say(format_args!("# irq mmio: lsr doc loi"));
            }
        },
        Err(_) => {
            ok = false;
            say(format_args!("# irq mmio: cua so loi"));
        }
    }

    // ------------------------------------------------------------------ 4) Ca âm DEVICE+EXEC
    //
    // Cùng **Frame** (cap khe 2), VA khác: `device=true, exec=true` ⇒ `WxViolation (4)`,
    // **trước** mọi thay đổi PTE. `atomic=1` chỉ khi (a) mã lỗi đúng 4 và (b) map lại **cùng VA**
    // với cờ hợp lệ (R|W|U|Device) trả **0** — nếu ca âm đã cài PTE, lần này phải `AlreadyMapped`.
    let neg = call(
        SLOT_FRAME,
        info(vifast_abi::FRAME_MAP, 0, false, 3),
        [
            SLOT_VSPACE,
            MMIO_NEG_VA,
            MAP_READ | MAP_EXEC | MAP_USER | MAP_DEVICE,
            0,
        ],
    );
    let wx = neg[0];
    let wx_ok = wx == error_id("WxViolation");
    let probe = call(
        SLOT_FRAME,
        info(vifast_abi::FRAME_MAP, 0, false, 3),
        [
            SLOT_VSPACE,
            MMIO_NEG_VA,
            MAP_READ | MAP_WRITE | MAP_USER | MAP_DEVICE,
            0,
        ],
    );
    let atomic = wx_ok && probe[0] == 0;
    ok &= atomic;
    say(format_args!(
        "# irq mmio neg: wx={} atomic={}",
        wx,
        u8::from(atomic)
    ));
    // Dọn mapping của phép thử nguyên tử (không để lại trạng thái lạ) — lỗi ở đây chỉ làm `ok`
    // sai nếu chính nó thất bại.
    if probe[0] == 0 {
        let unmap = call(
            SLOT_FRAME,
            info(vifast_abi::FRAME_UNMAP, 0, false, 2),
            [SLOT_VSPACE, MMIO_NEG_VA, 0, 0],
        );
        ok &= unmap[0] == 0;
    }

    say(format_args!("# irq mmio: done ok={}", u8::from(ok)));
    ok
}
