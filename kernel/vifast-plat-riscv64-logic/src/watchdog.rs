// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-827`** (`DM-14`) — ngữ nghĩa **watchdog theo tiến bộ hoạt động** của vòng chạy sản phẩm
//! (`vifast-kbin-riscv64::proc_rt::run`), thuần và host-testable.
//!
//! # Vì sao tách khỏi `proc_rt.rs`
//!
//! `proc_rt.rs` là crate ảnh bare-metal (không build được trên host) nên phép quyết định
//! "đã bất động quá hạn chưa" không thể test trực tiếp ở đó. Crate này đã là nhà của các **ngữ
//! nghĩa** nền tảng tách khỏi asm/MMIO (xem đầu `lib.rs`) và được `cargo test` của cổng kernel
//! chạy trên host; `tests/watchdog.rs` là vế đỏ→xanh của `DM-14`.
//!
//! # Ngữ nghĩa
//!
//! - Mã cũ so **tuyệt đối từ lúc boot**: `now.wrapping_sub(start) > WATCHDOG_SECS * hz` với
//!   `start` đặt một lần ⇒ phiên tương tác > 600 s bị PANIC oan dù người dùng vẫn gõ.
//! - Nay [`Watchdog`] giữ `last_progress` = tick của **lần tiến bộ thật gần nhất** (khởi tạo bằng
//!   `start` tại lúc vòng chạy mở) và hết hạn khi **thời gian bất động liên tiếp** vượt hạn.
//! - Hạn `limit_ticks` được truyền tường minh: `WATCHDOG_SECS = 600` giữ nguyên trong
//!   `proc_rt.rs` (`DM-14`, `AGENTS.md` §4.4 — **cấm nới ngưỡng**); module này không chứa hằng
//!   ngưỡng nào để không thành nguồn thứ hai.
//! - Dùng `wrapping_sub` như mã cũ vì `rdtime` là bộ đếm timebase mô-đun 2^64.
//! - Giữ đúng `>` của mã cũ: bất động **đúng bằng** hạn vẫn chưa hết hạn; quá 1 tick mới hết hạn
//!   (không nới, không siết ngưỡng).

/// Trạng thái watchdog theo **tiến bộ**: mốc tick của lần hoạt động thật gần nhất.
///
/// `Copy` + giá trị thuần (không `static`, không atomic): `proc_rt::run` giữ nó trong **ô cục
/// bộ** của vòng chạy trên BSP (một người ghi, một người đọc — 0 tranh chấp, 0 thêm `.bss`, 0
/// thay đổi thứ tự bộ nhớ/SMP). Các bộ đếm tiến bộ mà vòng chạy đọc là bộ đếm atomic **đã có**
/// của core/arch (`sys_calls`, `rx_epoch`, `u_timer_count`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Watchdog {
    last_progress: u64,
}

impl Watchdog {
    /// Khởi tạo tại `now` (tick timebase): chưa có tiến bộ nào kể từ mốc này.
    pub const fn new(now: u64) -> Self {
        Self { last_progress: now }
    }

    /// Ghi nhận **tiến bộ thật** tại `now`: đặt lại mốc bất động.
    pub fn note_progress(&mut self, now: u64) {
        self.last_progress = now;
    }

    /// Mốc tiến bộ gần nhất (tick timebase).
    pub const fn last_progress(&self) -> u64 {
        self.last_progress
    }

    /// Số tick đã bất động tính tới `now`, mô-đun 2^64 (`rdtime` bọc).
    pub const fn stalled_ticks(&self, now: u64) -> u64 {
        now.wrapping_sub(self.last_progress)
    }

    /// `true` ⇔ đã bất động **quá** `limit_ticks` (cùng `>` của mã cũ: đúng biên `==` **chưa**
    /// hết hạn). Caller truyền `WATCHDOG_SECS * timebase_hz()`.
    pub const fn expired(&self, now: u64, limit_ticks: u64) -> bool {
        self.stalled_ticks(now) > limit_ticks
    }
}
