// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-769`** — công bố **ack shootdown TLB** theo luật **đơn điệu không giảm**.
//!
//! # Vì sao cần một hàm riêng cho một dòng
//!
//! Mỗi hart có một ô `ACKED[hart]: AtomicU64` ghi `seq` **lớn nhất** đã xử lý. Người chờ đọc ô
//! đó và coi `ack >= seq` là đã ack (xem `kernel/vifast-plat-riscv64/src/tlb.rs`, phần đầu tệp).
//! Bất biến sống còn: **ô này chỉ được tăng**.
//!
//! Có **hai** đường ghi:
//!
//! 1. **Nhận yêu cầu** từ hart khác — đã đúng: `fetch_max(seq)`.
//! 2. **Tự ack ngầm** cho hart gọi (D2-68: hart gọi luôn flush cục bộ trước, không gửi message
//!    cho chính mình) — đường này **từng** dùng `store(seq)`.
//!
//! `store` ở đường (2) phá bất biến khi hart bị ngắt giữa đường:
//!
//! ```text
//! hart H: seq = SEQ.fetch_add(1) = 10      // lấy seq cho lần tự flush của mình
//! hart B: post yêu cầu seq = 12 tới H      // B lấy seq sau, nên 12 > 10
//! hart H: (drain trong lúc chờ)  ACKED[H] = 12   // fetch_max — đúng
//! hart H: tiếp tục lần tự flush    ACKED[H] = 10  // store — HẠ ack xuống!
//! hart B: chờ ack của 12, thấy ACKED[H] = 10 < 12 ⇒ TimedOut, dù H ĐÃ flush
//! ```
//!
//! Hệ quả đo được: `# tlb timeouts=1` và `acks = targets − 1` (mất đúng một ack mỗi lần trúng
//! cửa sổ) — đúng dấu hiệu của `product-smp` (`DM-09`).
//!
//! Vì vậy **mọi** đường ghi đi qua [`ack_publish`]; test dưới đây khẳng định cả hai tính chất:
//! đơn điệu (không hạ) **và** vẫn tiến (seq cao hơn thì ghi).

use core::sync::atomic::{AtomicU64, Ordering};

/// Công bố `seq` đã xử lý vào `cell` theo luật **đơn điệu không giảm**.
///
/// Dùng `fetch_max` — **không** `store`: một hart có thể đã ack một `seq` **cao hơn** (yêu cầu
/// nhận từ hart khác) rồi mới tự flush với `seq` **thấp hơn** (lấy trước khi bị ngắt giữa
/// đường). `store` sẽ hạ ack và làm người chờ `seq` cao hơn bị `TimedOut` oan.
///
/// `Ordering::SeqCst` giữ nguyên như bản cũ: ack là điểm đồng bộ giữa các hart, và mọi đường
/// đọc đã dùng `Acquire`/`SeqCst`.
pub fn ack_publish(cell: &AtomicU64, seq: u64) {
    cell.fetch_max(seq, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **Ca đỏ-trước của `KT-769`**: tự flush với `seq` **thấp hơn** ack đã có **không** được hạ
    /// ack. Với bản `store` cũ, `load` trả `10` ⇒ test này ĐỎ (và đó đúng là lỗi mất ack).
    #[test]
    fn ack_publish_khong_ha_ack_xuong() {
        let cell = AtomicU64::new(0);
        // Hart đã nhận và xử lý yêu cầu seq = 12 từ hart khác.
        ack_publish(&cell, 12);
        assert_eq!(cell.load(Ordering::SeqCst), 12);
        // Rồi tự flush với seq = 10 (lấy trước khi bị ngắt) — **không** được hạ ack.
        ack_publish(&cell, 10);
        assert_eq!(
            cell.load(Ordering::SeqCst),
            12,
            "ack bị hạ từ 12 xuống 10 ⇒ người chờ seq 12 sẽ TimedOut oan (DM-09)"
        );
    }

    /// Vẫn phải **tiến**: seq cao hơn thì ack tăng (không phải chỉ giữ nguyên).
    #[test]
    fn ack_publish_tien_khi_seq_cao_hon() {
        let cell = AtomicU64::new(0);
        ack_publish(&cell, 5);
        assert_eq!(cell.load(Ordering::SeqCst), 5);
        ack_publish(&cell, 9);
        assert_eq!(cell.load(Ordering::SeqCst), 9);
        // Bằng nhau: giữ nguyên, không lỗi.
        ack_publish(&cell, 9);
        assert_eq!(cell.load(Ordering::SeqCst), 9);
        // seq = 0 (chưa có gì) không làm hỏng trạng thái.
        ack_publish(&cell, 0);
        assert_eq!(cell.load(Ordering::SeqCst), 9);
    }

    /// Chuỗi thật của một cửa sổ đua: ack cao rồi thấp rồi cao — kết quả là **max**, không phải
    /// giá trị cuối cùng ghi vào.
    #[test]
    fn ack_publish_la_max_cua_chuoi() {
        let cell = AtomicU64::new(0);
        for seq in [3u64, 7, 4, 11, 2, 11, 1] {
            ack_publish(&cell, seq);
        }
        assert_eq!(cell.load(Ordering::SeqCst), 11);
    }
}
