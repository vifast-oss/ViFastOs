// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`Q-12`** (`KT-731`) — **chuỗi bằng chứng của vòng chạy U-mode** (dời khỏi
//! [`crate::proc_rt`]): tên trạng thái [`Stop`], dòng `# product thread:` của luồng con và bốn
//! dòng `# preempt:`/`# smp:`/`# perhart:`/`# tlb:` in lúc halt.
//!
//! # Vì sao phải tách (không phải viết lại cho đẹp)
//!
//! `proc_rt.rs` **đúng** trần R1 (`bin/lib/util.sh`: ≤ 1.500 dòng/tệp) — thêm một call-site
//! `spawn` là ĐỎ cổng luật. Luật dời hàm nói rõ: **dời trước, thêm sau**, giữ hành vi. Vì vậy
//! khối **thuần trình bày** ở đây (0 trạng thái, 0 quyết định, 0 khoá) chuyển nguyên văn: cùng
//! thứ tự in, cùng định dạng, cùng nguồn số. Đường dẫn công khai **không đổi** —
//! `crate::proc_rt::{stop_name, stop_code}` là `pub(crate) use` của hai hàm dưới đây.
//!
//! `proc_rt` giữ **vòng chạy** (`turn`/`service`/`run`); tệp này chỉ in.

use core::fmt::Write;

use vifast_core::ObjId;
use vifast_plat_common::PlatformWriter;
use vifast_plat_riscv64::user::{self, Stop};
use vifast_plat_riscv64::Riscv64Virt;

/// Tên [`Stop`] cho dòng evidence — không in `{:?}` để log ổn định.
// Hai hàm tên trạng thái dùng chung bởi `run_device_srv` + probe/exec của nhiều ảnh feature.
// `KT-435b`: `allow(dead_code)` thay `#[cfg(any(...))]` (5 feature); linker GC bỏ khi vắng người gọi.
#[allow(dead_code)]
pub(crate) fn stop_name(stop: Option<Stop>) -> &'static str {
    match stop {
        Some(Stop::Exit { .. }) => "exit",
        Some(Stop::Yield) => "yield",
        Some(Stop::Blocked(_)) => "blocked",
        Some(Stop::Halt { .. }) => "halt",
        Some(Stop::Fault) => "fault",
        // **`KT-471`** — bị cắt lượt vì cạn budget (không phải lỗi/kết thúc).
        Some(Stop::Preempt) => "preempt",
        None => "none",
    }
}

/// Mã thoát/kết thúc của probe nếu có (`exit`/`halt`), ngược lại `0`.
#[allow(dead_code)]
pub(crate) fn stop_code(stop: Option<Stop>) -> u64 {
    match stop {
        Some(Stop::Exit { code }) | Some(Stop::Halt { code }) => code,
        _ => 0,
    }
}

/// **`KT-434`** — dòng `# product thread:` của **luồng con** do ảnh `exec` `Tcb.Resume` (cặp
/// TCB/SC dự phòng của bundle), gồm `parent_sp` của ảnh cha để chứng minh hai `sp` **khác** nhau
/// trong **một** trang stack.
#[allow(dead_code)]
pub(crate) fn thread_line(
    platform: &Riscv64Virt,
    tcb_obj: ObjId,
    child_sp: u64,
    parent_sp: u64,
    stop: Option<Stop>,
) {
    let mut w = PlatformWriter(platform);
    let _ = writeln!(
        w,
        "# product thread: tcb={} sp=0x{:x} parent_sp=0x{:x} stop={} code={}",
        tcb_obj,
        child_sp,
        parent_sp,
        stop_name(stop),
        stop_code(stop)
    );
}

/// **`KT-471`** (`D2-321`, Tường #2a) — bằng chứng **đo được** của ngắt timer preemption thật
/// (in cả khi 0 để runner phân biệt "không có ca" với "ca chạy mà không cắt").
pub(crate) fn preempt_line(platform: &Riscv64Virt) {
    let mut w = PlatformWriter(platform);
    let _ = writeln!(
        w,
        "# preempt: u_timer={} preempt_u_count={} switch={} ret={} refuse={}",
        user::preempt::u_timer_count(),
        user::preempt::preempt_u_count(),
        user::preempt::preempt_u_switch(),
        user::preempt::preempt_u_return(),
        user::preempt::preempt_u_refuse()
    );
}

/// **`KT-473b`** (`D2-324` Đợt 3c) — probe SMP của U-mode: `u_harts` = số hart **thật sự** đã
/// `sret` xuống U-mode (bitmask `USER_TASK` của hart), `next` = TCB `dispatch` chọn ở lần cắt lượt
/// gần nhất (`-1` ⇔ chưa cắt lượt lần nào).
pub(crate) fn smp_line(platform: &Riscv64Virt) {
    let next = user::preempt::last_next().map_or(-1i64, i64::from);
    let mut w = PlatformWriter(platform);
    let _ = writeln!(
        w,
        "# smp: u_harts={} switch={} u_timer={} preempt={} ret={} refuse={} next={}",
        user::u_hart_count(),
        user::preempt::preempt_u_switch(),
        user::preempt::u_timer_count(),
        user::preempt::preempt_u_count(),
        user::preempt::preempt_u_return(),
        user::preempt::preempt_u_refuse(),
        next
    );
}

/// **`KT-473b`** — `# perhart: base=… stride=… bytes=…` của vùng NOLOAD `.perhart` (địa chỉ
/// linker thật). `bytes>0` ⇔ per-hart static đã nằm trong `.perhart` (`.bss` **không** phình);
/// `stride` = bước `USER_KERNEL_CTX` mà asm dùng (`slli t1, tp, 7`).
pub(crate) fn perhart_line(platform: &Riscv64Virt) {
    let (base, bytes) = user::perhart_range();
    let mut w = PlatformWriter(platform);
    let _ = writeln!(
        w,
        "# perhart: base=0x{base:x} stride={} bytes={bytes}",
        user::PERHART_CTX_STRIDE
    );
}

/// **`KT-473`** (`D2-321`, Tường #7) — bằng chứng **đo được** của TLB shootdown liên hart thật:
/// `shootdowns` > 0 ⇔ đường `ArchVmOps::flush` đã phát IPI; `tlb_shootdown_acks` > 0 ⇔ hart khác
/// đã `sfence` + ack. In cả khi 0 để runner phân biệt "không có ca" với "ca chạy mà không ack".
pub(crate) fn tlb_line(platform: &Riscv64Virt) {
    let ev = vifast_plat_riscv64::tlb::flush_evidence();
    let mut w = PlatformWriter(platform);
    let _ = writeln!(
        w,
        "# tlb: remote={} shootdowns={} targets={} tlb_shootdown_acks={} timeouts={} busy={}",
        ev.armed as u8, ev.shootdowns, ev.targets, ev.acks, ev.timeouts, ev.busy
    );
}
