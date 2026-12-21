<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-902 — Bảo vệ log launcher chứa token Local (LOGDIR 0700, log 0600)

**Ngày:** 2026-12-22 (JST) · **Người ghi:** Lead · **Trạng thái:** **DONE** (merge
`07c10cbbb`; docs/evidence `e4ba2c88c`; T1 PASS; **T2 118/118** @`07c10cbbb`) · **Phạm vi:**
`tools/uigw-desktop.sh`, `tools/test-uigw-desktop-log-perms.sh` (mới); **0 đổi**
`spec/`/ABI/kernel/guest; không đổi harness/kỳ vọng T2.

## 1. Vấn đề / nợ

- Nợ công khai `docs/guides/limits.md` §5.9 / `docs/guides/security-model.md`: serial log của
  launcher (`$LOGDIR/serial.desktop.log`) chứa token Local plaintext một lần + head marker; launcher
  chỉ ghi tệp, người dùng tự đọc, nhưng tệp/thư mục được tạo mặc định **0644/0755** ⇒ người khác
  cùng máy đọc được token/head. Cần bảo vệ quyền (vẫn nên xoá log sau khi dùng).
- Vùng sửa là launcher sản phẩm (`tools/uigw-desktop.sh`), không chạm guest/ABI/kernel.

## 2. Sửa

- `tools/uigw-desktop.sh`:
  - `umask 077` từ đầu script ⇒ thư mục log **mới** tạo 0700, tệp mới 0600 (kể cả ảnh đĩa seed
    nếu launcher tạo; quyền chặt hơn, không đổi nội dung).
  - `: >"$SERIAL_LOG"` + `chmod 600 "$SERIAL_LOG"` trước khi QEMU mở; `: >"$QEMU_LOG"` +
    `chmod 600 "$QEMU_LOG"` trước QEMU; `: >"$STATIC_LOG"` + `chmod 600 "$STATIC_LOG"` trước
    host tĩnh ⇒ **tệp cũ để lại 0644 cũng được chmod lại** trước khi ghi token.
  - Usage ghi rõ quyền 0600/0700 (KT-902).
- `tools/test-uigw-desktop-log-perms.sh` (mới, host-only, không cần QEMU thật): stub
  `qemu-system-riscv64` + `vifast-uigw` + ảnh/fsutil/đĩa giả; chạy launcher hai lần:
  1. `LOGDIR` mới: đòi thư mục **0700**, cả ba log **0600**;
  2. log cũ 0644: đòi launcher chmod lại cả ba **0600**.
  Không nới/đổi test cũ; test đứng riêng (không thêm bước T2; `expected.txt` giữ 118).

## 3. Đỏ-trước / xanh-sau

- **Đỏ-trước** trên launcher cũ: test mới → `FAIL: LOGDIR mới phải 0700, thấy 755` —
  [`red.log`](kt902-launcher-log-perms-20261222/red.log).
- **Xanh**: `kt902-perms: PASS (logdir 0700, serial/qemu/static 0600; tệp cũ 0644 → 0600)` —
  [`green.log`](kt902-launcher-log-perms-20261222/green.log).
- **`check`** trên cây branch: **PASS** `268957 ms` —
  [`check-branch.log`](kt902-launcher-log-perms-20261222/check-branch.log).
- **T1 `gate --dev`** trên branch: **PASS** `registered=119 ran=79 skipped=40 failed=0`, wall
  `711398 ms` — [`t1-pass.log`](kt902-launcher-log-perms-20261222/t1-pass.log).
- **T2 `gate --fast`** trên main sau merge (`07c10cbbb`, sạch): **PASS**
  `registered=118 ran=118 skipped=0 failed=0`, wall `1716994 ms`,
  `build-inputs=d83f3bda84fed44d`, `kernel-inputs=096650bb570d662d`, `dirty=0`,
  `untracked=0` — [`t2-pass.log`](kt902-launcher-log-perms-20261222/t2-pass.log). T2 phủ cả
  `guest-direct-web.sh`/`kt861` launcher-product-scan; lần này pass1 xanh, không flake.
- **`check` sau tài liệu**: **PASS** `184775 ms` —
  [`check-docs.log`](kt902-launcher-log-perms-20261222/check-docs.log).

## 4. Phạm vi / giới hạn còn lại

- Token Local vẫn ở serial log plaintext để người dùng đọc (không đổi luồng cặp token); quyền
  mới chỉ bảo vệ khỏi người dùng khác cùng máy. Vẫn nên xoá log sau khi dùng; không commit log.
- Test quyền là test shell đứng riêng, chưa gắn vào `bin/vifast check`/T2 (không thêm bước T2;
  `expected.txt` giữ 118). Chạy tay: `bash tools/test-uigw-desktop-log-perms.sh`.
- `umask 077` áp cho mọi tệp do launcher tạo (gồm đĩa seed nếu launcher seed); đĩa đã tồn tại
  không bị đổi quyền.
