// SPDX-License-Identifier: MIT OR Apache-2.0
//! Test **host** cho **`KT-827`** (`DM-14`) — watchdog theo **tiến bộ hoạt động**.
//!
//! Vì sao cần: `proc_rt.rs` cũ đo từ lúc **boot** (`start`, đặt một lần) nên một phiên tương tác
//! dài hơn 600 s bị PANIC oan dù người dùng vẫn gõ. Bản sửa đổi sang đo **thời gian bất động
//! không có tiến bộ** (`last_activity`), ngưỡng `WATCHDOG_SECS = 600` **giữ nguyên**; logic thuần
//! ở `vifast_plat_riscv64_logic::watchdog` để chạy được trên host (không cần QEMU).
//!
//! Chạy:
//!
//! ```text
//! cargo test --manifest-path kernel/Cargo.toml -p vifast-plat-riscv64-logic --test watchdog
//! ```

use vifast_plat_riscv64_logic::timer::TIMEBASE_HZ;
use vifast_plat_riscv64_logic::watchdog::Watchdog;

/// Ngưỡng 600 s đổi sang tick timebase 10 MHz — **chỉ đọc**, không nới: `DM-14`/`AGENTS.md §4.4`.
fn limit_ticks() -> u64 {
    600 * TIMEBASE_HZ
}

/// Hạn ngưỡng của logic cũ: `now.wrapping_sub(start) > WATCHDOG_SECS * hz`, `start` = mốc **boot**
/// **không bao giờ đặt lại**. Hàm cục bộ này mô tả đúng vế đỏ của mã cũ để đối chứng hành vi.
fn old_from_boot(now: u64, boot: u64, limit: u64) -> bool {
    now.wrapping_sub(boot) > limit
}

#[test]
fn hoat_dong_deu_dan_tren_600s_khong_het_han() {
    // Người dùng gõ ở giây 300 và 550; đồng hồ đã vượt 600 s kể từ boot (700 s).
    let limit = limit_ticks();
    let mut w = Watchdog::new(0);
    w.note_progress(300 * TIMEBASE_HZ);
    w.note_progress(550 * TIMEBASE_HZ);
    let now = 700 * TIMEBASE_HZ;
    assert!(!w.expired(now, limit));
    assert_eq!(w.last_progress(), 550 * TIMEBASE_HZ);

    // Logic cũ (tuyệt đối từ boot) sẽ trả **Expired** cho chính kịch bản này — vế đỏ `DM-14`.
    assert!(old_from_boot(now, 0, limit));

    // Tiến bộ đều mỗi 5 s trong một giờ: không lần nào hết hạn, dù đồng hồ boot rất lớn.
    let mut w = Watchdog::new(0);
    for sec in (5..=3600).step_by(5) {
        w.note_progress(sec * TIMEBASE_HZ);
        assert!(!w.expired(sec * TIMEBASE_HZ + TIMEBASE_HZ, limit));
    }
    assert!(old_from_boot(3600 * TIMEBASE_HZ, 0, limit));
}

#[test]
fn im_lang_vuot_600s_van_het_han() {
    // Không có tiến bộ nào: fail-closed như cũ.
    let limit = limit_ticks();
    let w = Watchdog::new(0);
    assert!(!w.expired(limit, limit));
    assert!(w.expired(limit + 1, limit));
    assert!(w.expired(601 * TIMEBASE_HZ, limit));
    assert!(w.expired(10_000 * TIMEBASE_HZ, limit));
}

#[test]
fn bien_dung_600s_giu_nguyen_ngu_nghia_tuyet_doi() {
    // Mã cũ dùng `>` (không phải `>=`): đúng 600 s **chưa** hết hạn, 600 s + 1 tick mới hết hạn.
    let limit = limit_ticks();
    let w = Watchdog::new(1_000_000);
    let start = 1_000_000;
    assert!(!w.expired(start + limit, limit));
    assert!(w.expired(start + limit + 1, limit));
    assert_eq!(w.stalled_ticks(start + limit), limit);
    // Đối chứng với logic cũ tại đúng biên (cùng `>`).
    assert!(!old_from_boot(start + limit, start, limit));
    assert!(old_from_boot(start + limit + 1, start, limit));
}

#[test]
fn tien_bo_dat_lai_moc_va_do_bat_dong() {
    let limit = limit_ticks();
    let mut w = Watchdog::new(0);
    let t = 12_345 * TIMEBASE_HZ;
    w.note_progress(t);
    assert_eq!(w.last_progress(), t);
    assert_eq!(w.stalled_ticks(t), 0);
    assert_eq!(w.stalled_ticks(t + 123), 123);
    // Bất động quá hạn kể từ **lần tiến bộ gần nhất**, không phải từ boot.
    assert!(!w.expired(t + limit, limit));
    assert!(w.expired(t + limit + 1, limit));
    // Tiến bộ mới sau một khoảng bất động (dưới hạn) đặt lại mốc.
    let later = t + 500 * TIMEBASE_HZ;
    w.note_progress(later);
    assert_eq!(w.last_progress(), later);
    assert!(!w.expired(later + limit, limit));
    assert!(w.expired(later + limit + 1, limit));
}

#[test]
fn moc_tick_wrapping_van_dung() {
    // `rdtime` là bộ đếm mô-đun 2^64: `wrapping_sub` phải giữ đúng khoảng bất động qua mốc tràn.
    let limit = limit_ticks();
    let boot = u64::MAX - 100 * TIMEBASE_HZ;
    let mut w = Watchdog::new(boot);
    let progress = boot.wrapping_add(250 * TIMEBASE_HZ);
    w.note_progress(progress);
    let now = progress.wrapping_add(limit);
    assert!(!w.expired(now, limit));
    assert!(w.expired(now.wrapping_add(1), limit));
}
