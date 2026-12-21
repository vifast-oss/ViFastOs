<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-904 — Web TextField: vùng chọn (Shift+Arrow/End, Commit thay vùng chọn, thu gọn)

**Ngày:** 2026-12-22 (JST) · **Người ghi:** Lead · **Trạng thái:** **DONE** (merge
`f31a3a561`; docs/evidence `b358d85b1`; T1 PASS; **T2 pass2 118/118** @`f31a3a561`) · **Phạm vi:**
`tools/vifast-uigw/web/app.js`, `tools/vifast-uigw/tests/web_app_harness.js`,
`tools/vifast-uigw/tests/web_app.rs`; **0 đổi** `spec/`/ABI/kernel/guest.

## 1. Vấn đề / nợ

- Nợ `KT-880b`/`KT-903`: TextField Web mới có con trỏ (caret); Shift+Arrow/kéo chuột chưa
  tạo vùng chọn, Commit/Backspace chưa thay/xoá vùng chọn, Arrow không Shift chưa thu gọn.
- Web client trong closure Headless UI Gateway (`tools/vifast-uigw`); vẫn không gửi
  `InputAction::Surrounding`.

## 2. Sửa

- Thêm `fieldFocus.anchor` (đầu kia vùng chọn) + `fieldSelectionAt(node)`; `selectionStart/End`
  đọc từ click (kéo chuột) vào anchor/caret; `setInputSelection` ghi `setSelectionRange` sau
  mỗi render.
- Arrow/Home/End: có Shift ⇒ mở rộng/thu vùng chọn (`anchor` giữ); không Shift ⇒ thu gọn về
  biên trái/phải theo chiều phím (như browser); vẫn gửi `RawKey`.
- `applyFieldText`: Commit/PassThrough thay vùng chọn; Backspace xoá vùng chọn hoặc code point
  trước con trỏ; `Replace` cập nhật con trỏ và bỏ anchor.
- Harness Node thêm case **R**: chọn `[2,4)` bằng Shift+ArrowRight ×2; Commit `Y` ⇒
  `ViYstOs`; kéo chọn `[2,5)` rồi ArrowLeft ⇒ thu gọn tại 2; Backspace ⇒ `VYstOs`;
  Shift+End + Commit `Z` ⇒ `VYZ`. `web_app.rs` đòi đủ `A..R`.

## 3. Đỏ-trước / xanh-sau

- **Đỏ-trước** trên `app.js` KT-903 (`96aaca2df`): case R đỏ
  `đầu vùng chọn phải giữ tại 2` (nhận 4) —
  [`red-web.log`](kt904-web-selection-20261222/red-web.log).
- **Xanh**: `webapp-ok A B C D E F G H I J K L M N O P Q R` —
  [`green-web.log`](kt904-web-selection-20261222/green-web.log); host `web_app` **2 passed**
  — [`tools-webapp.log`](kt904-web-selection-20261222/tools-webapp.log).
- **`check`** branch: **PASS** `267906 ms` —
  [`check-branch.log`](kt904-web-selection-20261222/check-branch.log); **`check`** sau tài liệu: **PASS**
  `206257 ms` — [`check-docs.log`](kt904-web-selection-20261222/check-docs.log); **T1 `gate --dev`**
  branch: **PASS** `registered=119 ran=79 skipped=40 failed=0`, wall `633019 ms` —
  [`t1-pass.log`](kt904-web-selection-20261222/t1-pass.log).

### T2 trên main `f31a3a561` (sạch)

- **Lần 1 — pre-flight TỪ CHỐI** (không chạy bước nào): `đĩa trống 3 GiB < 5 GiB`; đã dọn 6
  worktree đã merge (`git worktree remove --force`) ⇒ trống 23 GiB; log
  [`t2-pass1-preflight-disk-fail.log`](kt904-web-selection-20261222/t2-pass1-preflight-disk-fail.log).
- **Lần 2 — 1 bước đỏ** `QEMU spawn(path,argv) (Q-12)`: TAP 26/27 (spawn #1 reap/wait) thiếu
  marker `# product spawn reap: pid=140 ...` và `wait pid=140 code=0`; các check còn lại xanh.
  Chạy riêng `Q12_LOGDIR=/tmp/kt904-spawn-alone bash test/boot/spawn.sh --no-build` trên cùng
  ảnh `target-task/kt731` ⇒ **93/93**, `checks=93 fails=0` — phân loại **flake T-INFRA**
  (mất marker serial/thời điểm), không sửa harness/ngưỡng; log
  [`t2-pass1-flake-spawn.log`](kt904-web-selection-20261222/t2-pass1-flake-spawn.log),
  [`spawn-alone-pass.log`](kt904-web-selection-20261222/spawn-alone-pass.log).
- **Lần 3 — PASS**: `gate-steps registered=118 ran=118 skipped=0 failed=0`, wall `1735861 ms`,
  `commit=f31a3a561`, `build-inputs=d83f3bda84fed44d`, `kernel-inputs=096650bb570d662d`,
  `dirty=0 untracked=0`; `spawn.sh` 93/93 trong cổng — log
  [`t2-pass2-pass.log`](kt904-web-selection-20261222/t2-pass2-pass.log). Không retry để lấy xanh;
  chạy lại full gate sau khi phân loại flake, giữ cả log.

## 4. Phạm vi / giới hạn còn lại

- **Chưa gửi `Surrounding`**; engine vẫn không biết con trỏ/vùng chọn; `Replace` fallback theo
  giá trị node. Vùng chọn chỉ cục bộ trong Web (không phải selection của guest/app).
- Chưa hỗ trợ double-click chọn từ, kéo chọn hai chiều chính xác (anchor lấy theo
  `selectionStart/End`), `Delete` phía sau, clipboard; chưa chuyển focus ô/cửa sổ bằng Tab.
- Không đổi native/guest/ABI; T2 vẫn 118 bước (`expected.txt` giữ 118).
