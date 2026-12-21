<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-895 — Processes hiển thị tên state đọc được (trả `DEBT-1`)

**Ngày:** 2026-12-21 (JST) · **Người ghi:** Lead · **Trạng thái:** **DONE** (merge `7e9555752`;
host + kt884/kt872 xanh; kt861 còn check12 tồn tại sẵn ngoài phạm vi) ·
**Phạm vi:** chỉ `user/uigw/src/proc_panel.rs` (nhãn production dùng `proc_state_name`), test host
`user/uigw/src/tests/{proc_panel,elm_desktop}.rs`, regex kỳ vọng của harness
`kt861-web-parity`/`kt872_app_ws`/`kt884`; 0 đổi ABI/`spec/`/kernel; 0 byte ELF tăng.

## 1. Nợ `DEBT-1` và vì sao trả ở đây

- `KT-884` từng giữ nhãn `pid=<pid> state=<mã 0..=10>` để tiết kiệm trang ELF; bảng tên
  `proc_state_name`/`format_proc_label_named` chỉ ở host-test. Sau `KT-888` (cap 160 trang) và
  `KT-873` (Processes qua SDK Elm), điều kiện trần trang không còn là lý do: bảng tên đã nằm
  trong ảnh (ELF `termsrv_desktop.elf` vẫn 116 PT_LOAD + 7 stack + 1 IPC = 124/160, 406.024 B,
  sha256_16 `b6e40f26b8a02300` — đo bởi `kt861`/`kt884`), nên trả nợ không cần nới trang.
- Thay đổi hành vi có chủ đích: nhãn production đổi từ mã số sang **tên state đọc được**, cùng
  bảng với shell `ps` (`Inactive`, `Ready`, `Running`, `BlockedOnSend`, `BlockedOnRecv`,
  `BlockedOnReply`, `BlockedOnNotification`, `BlockedOnAddress`, `Sleeping`, `Stopping`, `Dead`).

## 2. Sửa

- `user/uigw/src/proc_panel.rs`: `format_proc_label()` dùng `proc_state_name(entry.state)` (thay
  `push_u32(state)`); `format_proc_label_named()` thành bí danh tương thích của nó; cập nhật tài
  liệu biên bộ đệm (`pid=` + 10 chữ số + ` state=` + tên dài nhất 20 B = 41 B; 48 B đủ) và ghi rõ
  production dùng tên (`KT-895`).
- Test host: `tests/proc_panel.rs` + `tests/elm_desktop.rs` đổi kỳ vọng sang tên (ví dụ
  `pid=49 state=BlockedOnRecv`, `pid=51 state=BlockedOnReply`, `pid=53 state=Inactive`,
  `pid=61 state=Ready`); không đổi logic decode/refresh/NodeId.
- Harness: regex state trong `test/boot/kt884-processes.sh`, `test/boot/lib/kt884_proc_snapshot.js`,
  `test/boot/lib/kt861_web_parity.js`, `test/boot/lib/kt872_app_ws.js` đổi sang tập tên TCB hợp lệ
  (siết đúng dạng tên, không nới); `kt861-web-parity.sh` cập nhật chú thích. Ca kt872 app-fault
  đòi `state=Inactive` (thay `state=0`).

## 3. Đỏ-trước / xanh-sau

- **Đỏ-trước** (mã cũ, test đã đổi kỳ vọng): `cargo test --manifest-path user/Cargo.toml -p
  vifast-uigw-guest` → `40 passed; 3 failed`; cả 3 đỏ ở kỳ vọng tên, ví dụ:
  `left: "pid=49 state=4"` / `right: "pid=49 state=BlockedOnRecv"` —
  [`host-red.log`](kt895-process-states-20261221/host-red.log).
- **Xanh-sau** (cùng lệnh): lib **43 passed**, integration **11/7/4/2/5/5** (34) — tổng **77**,
  0 failed, 0 ignored — [`host-green.log`](kt895-process-states-20261221/host-green.log).
- **KT-884 QEMU** (`KT884_TARGET=/tmp/kt895-kt884-target`): **15/15**; checks 4/5 (Snapshot
  PROCITEM), 8/9 (PROCCHANGE), 10 (sau refresh) đều xanh với tên; ELF **124/160**; heap
  `32136/65536`; `0 parse ps`; halt sạch. Log:
  [`kt884-processes.log`](kt895-process-states-20261221/kt884-processes.log) + serial.
- **KT-872 QEMU**: normal **35/35** (check 3/6 thấy `pid=250 state=Ready`), `--fault` **31/31**
  (check 6 thấy `pid=250 state=Inactive` sau fault) — log
  [`kt872-normal.log`](kt895-process-states-20261221/kt872-normal.log),
  [`kt872-fault.log`](kt895-process-states-20261221/kt872-fault.log).
- **KT-861 QEMU**: các check process (4/5/6 …) xanh với tên, nhưng **check12
  `static-host-off-ws-alive` đỏ** ở cả 2 lượt sạch:
  - lượt 1 `5/17`: `confirm-native-approve` timeout do termsrv `# u1a: alloc fail size=1560
    align=8 used=50064/65536` (heap fragmentation/flake), các check sau đỏ dây chuyền —
    [`kt861-web-parity-run1.log`](kt895-process-states-20261221/kt861-web-parity-run1.log) +
    [`kt861-run1-serial.log`](kt895-process-states-20261221/kt861-run1-serial.log);
  - lượt 2/3 (cùng ảnh): **16/17**, chỉ check12 timeout `Upsert notes A sau tắt host`
    (`events=4 mới`) — [`rerun`](kt895-process-states-20261221/kt861-web-parity-rerun.log),
    [`rerun2`](kt895-process-states-20261221/kt861-web-parity-rerun2.log).
  - **Đối chứng base main `157dc9112` (không chứa KT-895)**: cùng kết quả **16/17**, cùng check12
    timeout (`events=4 mới`) — [`kt861-base-main-157dc9112.log`](kt895-process-states-20261221/kt861-base-main-157dc9112.log).
    ⇒ check12 là lỗi/kỳ vọng cũ **không do KT-895**; chẩn đoán sơ bộ: `open` lại `notes.txt` sau
    `KT-873` (Elm keyed diff) là no-op nên không phát `Upsert` notes; cần task riêng (đề xuất
    `KT-896`, không sửa kỳ vọng trong KT-895 để tránh trộn phạm vi/không che lỗi).
- **`check`** trên cây staged của task: **PASS** (259.745 ms; log
  [`check-pass.log`](kt895-process-states-20261221/check-pass.log)); sau merge `7e9555752` sẽ chạy
  lại `check` trên main.

## 4. Nợ / giới hạn

- `termsrv_desktop.elf` không tăng trang (124/160); không thêm bước T2 (`expected.txt` 118); không
  nới ngưỡng; `docs/releases/v0.1.0.md`/tag `v0.1.0` giữ nguyên.
- KT-861 check12 (và heap OOM thoáng qua) **tồn tại trên base main** — không thuộc KT-895; không
  che bằng cách bỏ check; mở task riêng nếu tiếp tục.
- Tên state dài làm nhãn dài hơn ~18 B/entry; heap desktop đo được 32.136–37.248/65.536 B, dưới
  trần 60.000 B; chưa thấy rò ràng buộc.
