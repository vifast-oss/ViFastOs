<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-900 — modal Confirm native vẽ ngay khi Web/Agent mở phiếu (đóng `DEBT-12`)

**Ngày:** 2026-12-22 (JST) · **Người ghi:** Lead · **Trạng thái:** **DONE** (merge
`5cbb511f3`; T2 pass3 118/118 @`5cbb511f3`) · **Phạm vi:**
`user/programs/termsrv_qemu/desktop_ws.rs`, `test/boot/lib/kt861_web_parity.js`,
`test/boot/kt861-web-parity.sh`; **0 đổi** `spec/`/ABI/kernel; ELF vẫn **124/160**.

## 1. Vấn đề / nợ

- `DEBT-12` phần 2 (sau `KT-899` trả phần `run`): khi Web/Agent `Invoke delete` mở phiếu
  `NeedsConfirmation`, `after_ws_feed` gọi `sync_confirm_from_gateway()` đặt `ui.confirm`
  nhưng **không vẽ** khung; modal chỉ hiện ở lần render kế tiếp (`render_if_quiet` sau
  output shell ~3 s). `kt861` check7 trước đây phải gõ `echo kt861-render-1` trước khi gửi
  delete để ép render — workaround ghi rõ trong journal KT-861 §5.

## 2. Sửa

- `after_ws_feed` (`desktop_ws.rs`): ghi nhận `confirm_before = ui.confirm.is_some()`, gọi
  `sync_confirm_from_gateway()`, nếu vừa mở modal (`None → Some`) thì **`render_now()`**
  ngay (vẽ+flush framebuffer) rồi log `desktop: confirm=open panel=<tên> index=<n>` (cùng
  khuôn marker với modal local trong `desktop_ui::apply_ui_action`).
- `kt861` check7: **bỏ workaround `echo kt861-render-1`**; wait `confirm=pending` + marker
  `desktop: confirm=open panel=Files index=…` ngay sau khi delete; giữ nguyên các kiểm
  ConfirmRequest/Remove/hello.txt còn; vẫn 17/17 checks.
- Không sửa policy/ABI/`spec`; không nới heap/thời gian/kỳ vọng; render thêm một lần khi
  mở phiếu (không thay đổi trạng thái gateway).

## 3. Đỏ-trước / xanh-sau

- **Đỏ-trước QEMU** (ảnh `/tmp/kt899-kt861-target`, mã KT-899 chưa có sửa modal, harness
  KT-900): check7 timeout 7000 ms chờ `desktop: confirm=open panel=Files`; **7/17 đỏ**
  (check7 đỏ kéo theo 8/9/10/11 vì thiếu ticket/phiếu; nguyên nhân gốc check7) — log
  [`red-kt861.log`](kt900-confirm-modal-render-20261222/red-kt861.log) +
  [`red-kt861-driver.out`](kt900-confirm-modal-render-20261222/red-kt861-driver.out).
- **Xanh QEMU** (worktree KT-900, ảnh `/tmp/kt900-kt861-target`): **17/17**; check7
  `Agent Invoke delete hello.txt (node=6) ⇒ Rejected(NeedsConfirmation) ticket=1; marker
  confirm=pending + native confirm=open ngay (không echo); không ConfirmRequest tới 2 Web
  client; không Remove; hello.txt còn`; heap `36320/65536`, 0 alloc fail/PANIC; ELF
  **124/160** — log
  [`kt861-green.log`](kt900-confirm-modal-render-20261222/kt861-green.log) +
  [`kt861-green-driver.out`](kt900-confirm-modal-render-20261222/kt861-green-driver.out).
  (Lượt đầu marker in `# term: desktop: …`; regex harness sửa từ `# desktop:` sang
  `desktop:` — lỗi harness, không phải lỗi sản phẩm.)
- **Host**: `cargo test --manifest-path user/Cargo.toml -p vifast-uigw-guest` **46 lib +
  11/7/4/2/5/5**, 0 fail — [`host.log`](kt900-confirm-modal-render-20261222/host.log).
- **`check`** trên cây branch: **PASS** `263455 ms` —
  [`check-branch.log`](kt900-confirm-modal-render-20261222/check-branch.log).
- **T2 `gate --fast`** (main `5cbb511f3`, `build-inputs=d83f3bda84fed44d`,
  `kernel-inputs=096650bb570d662d`, dirty=0):
  - pass1 FAIL 1 bước `QEMU product-smp (KT-473c)`: `smp8` `# tlb remote=… timeouts=1` /
    `acks=308 ≠ 315`; smp1/2/4 xanh, smp8 chỉ timeout 1 (cùng chữ ký flake KT-894 trước
    đây). Log
    [`t2-pass1-flake-product-smp.log`](kt900-confirm-modal-render-20261222/t2-pass1-flake-product-smp.log).
    Chạy riêng `product-smp.sh --no-build` treo ở smp1 rồi phải dừng (log
    [`product-smp-alone-hang.log`](kt900-confirm-modal-render-20261222/product-smp-alone-hang.log))
    — phân loại dựa vào pass2/pass3 cùng ảnh: T2 pass2/pass3 `product-smp` xanh, smp8
    `timeouts=0`, `acks=315`. Ghi nhận là **flaky T-INFRA còn tái diễn** (xem §5).
  - pass2 FAIL 1 bước `QEMU desktop sync (KT-831)`: `desktop-sync.sh` 1/16, check15 timeout
    10 s chờ `# shell: echo h05` (mất phím serial — T-INFRA đã biết); chạy riêng cùng ảnh
    **16/16** (`RESULT 15 ok … heap=36160/65536`) — log
    [`t2-pass2-flake-desktop-sync.log`](kt900-confirm-modal-render-20261222/t2-pass2-flake-desktop-sync.log)
    + [`desktop-sync-alone-pass.log`](kt900-confirm-modal-render-20261222/desktop-sync-alone-pass.log).
  - pass3 **PASS**: `gate-steps registered=118 ran=118 skipped=0 failed=0`;
    `# step-time-total 1725705 ms TỔNG gate --fast (T2)`; `v2 gate --fast: PASS` — log
    [`t2-pass3-pass.log`](kt900-confirm-modal-render-20261222/t2-pass3-pass.log).
    Hai lỗi pass1/pass2 độc lập, đều là flake đã phân loại; không đổi code giữa các lượt.

## 4. Cổng, phạm vi, rủi ro

- Thay đổi `termsrv_qemu` (user ELF) ⇒ **T2** bắt buộc; pass3 xanh sau 2 flake T-INFRA có
  log + phân loại. Không chạy nightly lại (`kernel-inputs` giữ `096650bb570d662d`, không đổi
  kernel/`spec`/ABI; evidence core/soak cũ còn hiệu lực §6.3).
- Không thêm bước T2 (118); `kt861` vẫn 17 checks; không nới ngưỡng.
- Thay đổi chỉ một hàm WS feed + marker; modal local (`desktop_ui`) không đổi; `render_now`
  chỉ chạy khi `ui.confirm` chuyển `None → Some` (một lần mở phiếu); heap kiểm `kt861` vẫn
  dưới 60 000/65 536.

## 5. Nợ / phần còn lại

- **`DEBT-12` đã đóng hoàn toàn**: `run` (KT-899) + modal render (KT-900); cập nhật
  `BLOCKED.md`/`NOW.md`/`docs` và `DEBT-12` thành đã trả.
- **Flake TLB `product-smp` smp8 `timeouts=1` tái diễn** ở T2 pass1 của KT-900 (smp1/2/4
  xanh; 1 timeout; T2 pass2/pass3 xanh). Đây là vấn đề còn mở của `DEBT-15`/KT-894: guard
  `SIE=0` chưa xoá hết cửa sổ hiếm; không thuộc thay đổi UI KT-900. Ghi nhận, không nới
  kỳ vọng; cần task riêng nếu tái diễn.
- `DEBT-11` heap termsrv 64 KiB/`freelist` vẫn mở; `DEBT-14` `procsrv wait` pid tái dùng vẫn
  mở; T0 hạ tầng `vifast-programs` clippy test lỗi khi chạm `user/programs` (không phải cổng).
