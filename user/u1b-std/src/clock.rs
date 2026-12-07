// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`clock`** — PAL thời gian đơn điệu của U-mode: `ClockRead` (11) → [`ClockRead`] (ns) →
//! [`Instant`]/[`Duration`].
//!
//! # "vDSO" nói thẳng
//!
//! Kế hoạch dài hạn gọi lớp này là **vDSO** (`docs/v2/ViFastOs-v2-thiet-ke.md` §7.1). Hôm nay
//! **chưa** có trang thời gian map read-only; `ClockRead` là **syscall** (11) đã có trong
//! `spec/abi.toml` — PAL chỉ bọc lại thành kiểu thời gian an toàn. Khi kernel mở trang vDSO,
//! `ClockRead` đổi **thân** (đọc trang) mà **không đổi API** của module này — đó là mục đích của
//! lớp PAL.
//!
//! # Không panic, không tràn
//!
//! Mọi phép cộng/trừ thời gian dùng `checked_*`/`saturating_*`: đồng hồ đơn điệu không lùi, nhưng
//! PAL **không** giả định điều đó để tính đúng — `saturating_duration_since` trả 0 khi thời điểm
//! "sau" nhỏ hơn thời điểm "trước" (fail-closed, không panic).
//!
//! # Mã lỗi
//!
//! `ClockRead` trên kernel hiện luôn trả `0`; nhánh `Err` giữ **nguyên** mã ABI kernel trả
//! (`spec/abi.toml [error]`, 1..19) — PAL không bịa mã.

use vifast_user_abi::{syscall7, SYS_CLOCK_READ};

/// Lỗi của đồng hồ: giữ **nguyên** mã ABI kernel trả, không đoán nghĩa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockError {
    /// Kernel trả mã lỗi `[error]` (1..19) từ `ClockRead`.
    Abi(u64),
}

/// Nguồn thời gian **đơn điệu** (ns). Host test cài bằng mock; ảnh thật dùng [`ClockRead`].
pub trait Clock {
    /// Nanosecond kể từ mốc đơn điệu (không hứa mốc wall-clock).
    fn now_ns(&mut self) -> Result<u64, ClockError>;
}

/// `ClockRead` (11) — nguồn thời gian của U-mode.
#[derive(Clone, Copy, Debug, Default)]
pub struct ClockRead;

impl ClockRead {
    /// Gọi syscall 11 và giải mã reply. Tách khỏi [`Clock::now_ns`] để host test kiểm **đúng**
    /// ánh xạ `[error, value]` mà không cần kernel.
    pub fn read_ns() -> Result<u64, ClockError> {
        decode_reply(syscall7(SYS_CLOCK_READ, 0, 0, 0, 0, 0, 0))
    }
}

impl Clock for ClockRead {
    fn now_ns(&mut self) -> Result<u64, ClockError> {
        Self::read_ns()
    }
}

/// Giải mã reply `[error, value, …]` của `ClockRead` (một nguồn: `spec/abi.toml` dòng 11).
pub fn decode_reply(reply: [u64; 7]) -> Result<u64, ClockError> {
    if reply[0] == 0 {
        Ok(reply[1])
    } else {
        Err(ClockError::Abi(reply[0]))
    }
}

/// Một thời điểm đơn điệu (ns).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Instant(u64);

impl Instant {
    /// Từ nanosecond.
    pub const fn from_ns(ns: u64) -> Self {
        Self(ns)
    }

    /// Số nanosecond.
    pub const fn as_ns(self) -> u64 {
        self.0
    }

    /// Cộng một khoảng; `None` khi tràn `u64` (fail-closed).
    pub const fn checked_add(self, duration: Duration) -> Option<Self> {
        match self.0.checked_add(duration.0) {
            Some(ns) => Some(Self(ns)),
            None => None,
        }
    }

    /// Khoảng từ `earlier` tới `self`; **0** khi `earlier > self` (đồng hồ lùi — không panic).
    pub const fn saturating_duration_since(self, earlier: Instant) -> Duration {
        Duration(self.0.saturating_sub(earlier.0))
    }
}

/// Một khoảng thời gian (ns).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Duration(u64);

impl Duration {
    /// `0` ns.
    pub const ZERO: Self = Self(0);

    /// Từ nanosecond.
    pub const fn from_ns(ns: u64) -> Self {
        Self(ns)
    }

    /// Từ microsecond (`saturating` — không panic/không tràn).
    pub const fn from_micros(micros: u64) -> Self {
        Self(micros.saturating_mul(1_000))
    }

    /// Từ mili giây (`saturating`).
    pub const fn from_millis(millis: u64) -> Self {
        Self(millis.saturating_mul(1_000_000))
    }

    /// Số nanosecond.
    pub const fn as_ns(self) -> u64 {
        self.0
    }

    /// Số mili giây (làm tròn xuống).
    pub const fn as_millis(self) -> u64 {
        self.0 / 1_000_000
    }

    /// Cộng `saturating` (không tràn).
    pub const fn saturating_add(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Đồng hồ giả: trả lần lượt các mốc trong bảng (hết bảng ⇒ lỗi).
    struct MockClock {
        ticks: &'static [u64],
        next: usize,
    }

    impl Clock for MockClock {
        fn now_ns(&mut self) -> Result<u64, ClockError> {
            match self.ticks.get(self.next) {
                Some(ns) => {
                    self.next += 1;
                    Ok(*ns)
                }
                None => Err(ClockError::Abi(17)),
            }
        }
    }

    #[test]
    fn giai_ma_reply_thanh_cong_va_loi_abi() {
        assert_eq!(decode_reply([0, 12345, 0, 0, 0, 0, 0]), Ok(12345));
        assert_eq!(
            decode_reply([17, 0, 0, 0, 0, 0, 0]),
            Err(ClockError::Abi(17))
        );
    }

    #[test]
    fn instant_va_duration_tinh_dung_va_khong_tran() {
        let a = Instant::from_ns(1_000);
        let b = Instant::from_ns(3_500);
        assert_eq!(b.saturating_duration_since(a), Duration::from_ns(2_500));
        assert_eq!(
            a.saturating_duration_since(b),
            Duration::ZERO,
            "đồng hồ lùi ⇒ 0, không panic"
        );
        assert_eq!(
            Instant::from_ns(u64::MAX).checked_add(Duration::from_ns(1)),
            None
        );
        assert_eq!(Duration::from_millis(2).as_millis(), 2);
        assert_eq!(Duration::from_micros(3).as_ns(), 3_000);
    }

    #[test]
    fn mock_clock_lai_tao_duoc_thu_tu_do_luong() {
        let mut clock = MockClock {
            ticks: &[10, 40],
            next: 0,
        };
        let start = Instant::from_ns(clock.now_ns().expect("tick 1"));
        let end = Instant::from_ns(clock.now_ns().expect("tick 2"));
        assert_eq!(end.saturating_duration_since(start), Duration::from_ns(30));
        assert_eq!(clock.now_ns(), Err(ClockError::Abi(17)));
    }
}
