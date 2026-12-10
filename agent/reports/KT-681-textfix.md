<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-681 — sửa số headroom `store.rs` + dải TAP bất khả `run-aarch64.sh`

**Trạng thái**: DONE (Lead/Agent 0, `D2-343`). **Commit**: `78adf5df`.
**Chi tiết + bảng số học đầy đủ**: [`agent/JOURNAL/kt-681-textfix.md`](../JOURNAL/kt-681-textfix.md).

- Chỉ sửa **chú thích/thông điệp**; không đổi logic, không chạm `spec/`, không nới ngưỡng,
  không đổi dependency. Diff phi-comment của `run-aarch64.sh` chỉ là các chuỗi thông điệp TAP.
- Số đúng cho phong bì General suy **từ code** (`general_machine_range()` + các hằng có tên),
  không phải từ chú thích cũ; kỳ vọng cũ trong `D2-340` sai vì thiếu hạng tử `CORE_ARENA_BYTES`
  (đính chính tại `D2-343`; công thức + `tệp:dòng` ở journal).
- `run-aarch64.sh`: bỏ các dải TAP đánh số cũ bất khả, ghi danh sách đúng theo `TAP_TESTS` của
  ảnh; `EXPECT_TESTS` giữ nguyên giá trị đã đúng từ trước.
- Bằng chứng: `bash -n` xanh; `check` trên cây nhánh xanh; T2 trên cây hợp nhất có
  `run-aarch64` xanh và `tap-parity` xanh (xem `agent/JOURNAL/kt680-683-hop-nhat.md`).
