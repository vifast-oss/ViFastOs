<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-687 — hằng `GENERAL_ENVELOPE_BYTES` + test pin headroom

**Trạng thái**: DONE (Lead/Agent 0, `D2-343`). **Commit**: `2b9ff399`, merge `577cac5e`.
**Chi tiết + công thức/tệp:dòng**: [`agent/JOURNAL/kt-687-headroom-envelope.md`](../JOURNAL/kt-687-headroom-envelope.md).

- Thêm `GENERAL_ENVELOPE_BYTES` với công thức suy từ các hằng bố cục có tên (cửa sổ NOLOAD kế ảnh trừ per-hart,
  page arena, object arena, khe, core arena), comment `GENERAL_MODEL_BUDGET` dùng hằng này.
- Khoá headroom bằng `const _` tại **biên dịch** (áp cả ảnh `profile-general`) và bằng test
  trong `kt448_tests`; giá trị `GENERAL_MODEL_BUDGET` **không đổi**.
- Bằng chứng: `cargo test -p vifast-core` xanh toàn bộ; test `kt448` xanh; `cargo fmt --check`
  và clippy `--all-targets -- -D warnings` xanh.
- Giới hạn: test host chỉ pin **số học**; `general_machine_range()` là runtime/linker symbol,
  phần runtime do T2/QEMU nghiệm thu (không tuyên bố quá mức).
