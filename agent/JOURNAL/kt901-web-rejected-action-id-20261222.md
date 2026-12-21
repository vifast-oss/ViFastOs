<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-901 — Web TextField: chỉ bỏ draft lạc quan khi `Rejected` đúng `action_id`

**Ngày:** 2026-12-22 (JST) · **Người ghi:** Lead · **Trạng thái:** **DONE** (merge
`c722ba3c4`; docs/evidence `82a1278fe`; T1 PASS trên main; theo `D2-371` không cần T2 cho closure UI Gateway) · **Phạm
vi:** `tools/vifast-uigw/web/app.js`, `tools/vifast-uigw/tests/web_app_harness.js`,
`tools/vifast-uigw/tests/web_app.rs`; **0 đổi** `spec/`/ABI/kernel/guest ELF.

## 1. Vấn đề / nợ

- Nợ `KT-880b` §4.4 (ghi trong `docs/guides/limits.md`): Web xoá **mọi** draft lạc quan của
  TextField đang focus khi nhận bất kỳ `Rejected` nào, không đối chiếu `action_id`. Một
  action khác bị từ chối (vd. lease của `Invoke`, lỗi `SetValue` của ô khác) làm mất chữ
  người dùng vừa gõ trong ô đang chờ xác nhận.
- Vùng sửa là Web client trong closure Headless UI Gateway (`tools/vifast-uigw`;
  `D2-371`) ⇒ không cần T2; kiểm bằng harness Node + host Rust + T0/`check`/T1.

## 2. Sửa

- Theo dõi `fieldSetAid: Map(nodeId → action_id)` cho SetValue lạc quan gần nhất của từng
  TextField (`applyFieldText` cho Commit/PassThrough/Backspace và nhánh `Replace`).
- `Rejected`: chỉ bỏ draft + hiển thị lại giá trị node khi `ev.action_id` khớp action_id
  SetValue đang chờ của đúng node đó; `Rejected` của action khác **không** chạm draft.
  `Upsert`/`Remove`/`Snapshot` dọn action_id tương ứng (giữ hành vi cũ với draft).
- Thêm case **P** vào `tools/vifast-uigw/tests/web_app_harness.js`:
  `Commit "tiếng"` ⇒ draft `ViFastOstiếng`; `Rejected {action_id: aid+1000, NoWriteLease}`
  ⇒ draft còn; `Rejected {action_id: aid, VersionMismatch}` ⇒ bỏ draft, hiển thị lại
  `ViFastOs`. Cập nhật `web_app.rs` đòi đủ `A..P` (không nới assertion cũ).

## 3. Đỏ-trước / xanh-sau

- **Đỏ-trước** trên `app.js` cũ: `node web_app_harness.js` → `webapp-case-P FAIL`, 1 case
  đỏ, `expected 'ViFastOstiếng' actual 'ViFastOs'` — log
  [`red-web.log`](kt901-web-rejected-action-id-20261222/red-web.log).
- **Xanh**: `webapp-ok A B C D E F G H I J K L M N O P` —
  [`green-web.log`](kt901-web-rejected-action-id-20261222/green-web.log); host test
  `web_app` **2 passed** —
  [`tools-webapp.log`](kt901-web-rejected-action-id-20261222/tools-webapp.log); toàn bộ
  `tools/vifast-uigw` tests xanh —
  [`tools-all.log`](kt901-web-rejected-action-id-20261222/tools-all.log).
- **T0** (không phải cổng): **PASS `1 crate`** —
  [`t0.log`](kt901-web-rejected-action-id-20261222/t0.log).
- **`check`** trên cây branch: **PASS** `252876 ms` —
  [`check-branch.log`](kt901-web-rejected-action-id-20261222/check-branch.log).
- **T1 `gate --dev`** trên main sau merge: **PASS**
  `gate-steps registered=119 ran=79 skipped=40 failed=0`, wall `655118 ms` —
  [`t1-pass.log`](kt901-web-rejected-action-id-20261222/t1-pass.log). Không chạy T2 theo
  `D2-371` (chỉ Web client trong `tools/vifast-uigw`; 0 đổi guest/kernel/ABI); T2 kế tiếp
  sẽ phủ khi có đợt tích hợp khác.
- **`check` sau tài liệu**: **PASS** `190924 ms` —
  [`check-docs.log`](kt901-web-rejected-action-id-20261222/check-docs.log).

## 4. Phạm vi / giới hạn còn lại

- Chỉ Theo dõi action_id SetValue **gần nhất** mỗi node; nếu action cũ bị từ chối sau khi
  đã có action mới hơn, bỏ qua (không xoá draft mới). Nếu action mới nhất bị từ chối thì
  bỏ draft và hiển thị lại node (giữ ngữ nghĩa an toàn cũ; draft của action trước chưa
  xác nhận không được giữ lại).
- Không sửa `Surrounding`/cursor giữa chuỗi/chuyển focus Web (nợ `KT-880b` còn lại).
- Không đổi server/guest; `action_id` đã có sẵn trong `Event::Rejected`, không cần protocol.
