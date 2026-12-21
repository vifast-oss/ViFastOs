<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-899 — Web Terminal `run`: nối `Invoke run` → shell thật (trả một phần `DEBT-12`)

**Ngày:** 2026-12-21/22 (JST) · **Người ghi:** Lead · **Trạng thái:** **DONE** (merge
`9709e3981`; T2 pass2 118/118 @`9709e3981`) · **Phạm vi:** `user/uigw/src/{backend,guest}.rs`,
`user/uigw/src/tests/desktop.rs`, `user/programs/termsrv_qemu/desktop.rs`,
`test/boot/lib/kt861_web_parity.js` + comment `test/boot/kt861-web-parity.sh`; **0 đổi**
`spec/`/ABI/kernel/policy; `termsrv_desktop.elf` vẫn **124/160**.

## 1. Vấn đề / nợ

- `DEBT-12` (một phần): Web client gửi `Invoke run` trên node Terminal nhưng cây
  `product-desktop` chỉ khai báo `actions=["set_value"]`, và `DesktopBackend::handle` không
  có nhánh `run` ⇒ `Rejected(App("unknown action"))`. `kt861` check6 trước đây chỉ chứng minh
  shell chạy bằng phím native + Upsert Terminal tới Web, không chứng minh Web/Agent gõ được
  lệnh vào shell thật.
- `KT-861` journal §5 ghi nợ; `agent/BLOCKED.md` `DEBT-12` chờ guest/product. `KT-899` chỉ
  trả phần `run`; phần **modal Confirm native cần render mark** vẫn còn mở (`DEBT-12` chưa
  đóng hoàn toàn — xem §5).

## 2. Sửa

- `DesktopBackend` (`user/uigw/src/backend.rs`):
  - Terminal khai báo `actions=["run","set_value"]`.
  - Hàng đợi cố định `MAX_TERMINAL_RUN = 160`: `pending_run: [u8; 160]` +
    `pending_run_len` (0 heap thêm cho hàng đợi).
  - `Invoke run` trên đúng node Terminal: nhận `Value::Text(cmd)`, thêm `'\n'`, nối vào hàng
    đợi; node khác ⇒ `unknown action`, rỗng ⇒ `InvalidArgument`, vượt trần ⇒ `too_long`
    (fail-closed, không ghi đè lệnh đang chờ). Quyền/lease/Confirm/audit vẫn do gateway
    (`run` đã có trong policy Agent/Local; summary audit `run` đã cắt ≤200 B; Remote read-only
    bị policy chặn).
  - `pending_run()` / `consume_run(n)` cho caller bỏ đúng số byte `TermSrv::push_input` nhận.
- `GuestDesktop` (`guest.rs`): `pending_terminal_run()` trả slice mượn;
  `consume_terminal_run(n)` bỏ đúng `n` byte đã bơm.
- `termsrv_qemu` (`desktop.rs`): `poll_gateway` gọi `flush_terminal_run(srv)` trước khi sync
  terminal/gateway; lấy chunk tối đa 32 B, `TermSrv::push_input`, bỏ đúng số byte nhận; nếu
  ring đầy (`accepted == 0`) giữ phần còn lại cho lượt sau (không mất lệnh).
- Harness `kt861` check6 thêm: sau native `echo parity-ok`, A (Agent(2), lease) `Invoke run`
  `echo web-run-ok` ⇒ chờ `Ack`, serial `# shell: echo web-run-ok`, và Upsert Terminal chứa
  `web-run-ok` tới **cả A và B**; vẫn 17/17 checks, không nới kỳ vọng nào.

## 3. Đỏ-trước / xanh-sau

- **Đỏ-trước host (mã nền `be57a1d25`)**: test mới
  `kt899_terminal_run_action_duoc_gateway_chap_nhan` dùng API cũ, chạy trên mã nền:
  `Rejected { action_id: 2, reason: UnknownAction }`, 0/1 pass — log
  [`red-host.log`](kt899-web-terminal-run-20261221/red-host.log).
- **Đỏ-trước QEMU (ảnh cũ `/tmp/kt897-kt861-target`, commit `c18aacb63` dirty=1)**: harness mới
  check6 không nhận `Ack Invoke run` (timeout 7000 ms); **1/17 đỏ** — log
  [`red-kt861.log`](kt899-web-terminal-run-20261221/red-kt861.log) +
  [`red-kt861-driver.out`](kt899-web-terminal-run-20261221/red-kt861-driver.out).
- **Xanh host**: `cargo test --manifest-path user/Cargo.toml -p vifast-uigw-guest` trên main
  sau merge: **46 lib + 11/7/4/2/5/5 integration**, 0 fail — log
  [`host-postmerge.log`](kt899-web-terminal-run-20261221/host-postmerge.log);
  `tools/vifast-uigw` toàn bộ test cũng xanh —
  [`tools-all.log`](kt899-web-terminal-run-20261221/tools-all.log).
- **Xanh QEMU**: `kt861-web-parity.sh` trên worktree KT-899 (build commit `be57a1d25` dirty=5):
  **17/17**; check6 chứng minh `A Invoke run 'echo web-run-ok' ⇒ Ack + shell chạy thật, Upsert
  tới A seq=34 & B seq=34; cùng cây/seq=34`; heap `36376/65536` (<60000), 0 alloc fail/PANIC;
  ELF `124/160` — log
  [`kt861-green.log`](kt899-web-terminal-run-20261221/kt861-green.log) +
  [`kt861-green-driver.out`](kt899-web-terminal-run-20261221/kt861-green-driver.out).
- **`check`** trên cây branch: **PASS** (`TỔNG check 260714 ms`) — log
  [`check-branch.log`](kt899-web-terminal-run-20261221/check-branch.log).
- **T2 `gate --fast`** trên main sau merge (`9709e3981`, `build-inputs=d76bfbe007169544`,
  `kernel-inputs=096650bb570d662d`, dirty=0, untracked=0):
  - **pass1 FAIL** đúng 1 bước `QEMU desktop sync (KT-831)` — `desktop-sync.sh` 1/16, check15
    timeout 10 s chờ `# shell: echo h05` sau 4 chu kỳ `echo h01..h04`; heap vẫn `36xxx/65536`,
    0 `alloc fail`/`PANIC`. Đây là flake mất phím serial đã biết (T-INFRA, `desktop-sync`
    từng flake; không phải OOM). Log
    [`t2-pass1-flake-desktop-sync.log`](kt899-web-terminal-run-20261221/t2-pass1-flake-desktop-sync.log).
  - **Phân loại flake**: chạy riêng `desktop-sync.sh` với cùng ảnh: 1 lượt đỏ cùng h05
    ([`desktop-sync-alone-fail.log`](kt899-web-terminal-run-20261221/desktop-sync-alone-fail.log)
    + [`desktop-sync-alone-driver.out`](kt899-web-terminal-run-20261221/desktop-sync-alone-driver.out)),
    lượt kế **16/16**
    ([`desktop-sync-alone-pass-new2.log`](kt899-web-terminal-run-20261221/desktop-sync-alone-pass-new2.log));
    ảnh cũ KT-897 (`/tmp/kt897-kt861-target`) **16/16**
    ([`desktop-sync-old-image-pass.log`](kt899-web-terminal-run-20261221/desktop-sync-old-image-pass.log)).
    Không sửa harness/ngưỡng; chạy lại T2 đầy đủ một lượt sau phân loại (giữ cả hai log).
  - **pass2 PASS**: `gate-steps registered=118 ran=118 skipped=0 failed=0`; `# step-time-total
    1770565 ms TỔNG gate --fast (T2)`; `v2 gate --fast: PASS`; log
    [`t2-pass2-pass.log`](kt899-web-terminal-run-20261221/t2-pass2-pass.log).
- **T0 (không phải cổng)**: chạy trên worktree KT-899 đỏ ở crate `vifast-programs` (clippy test
  host của các binary bare-metal `spin`/`bigfile`/`u1a`/`procsrv`: unresolved
  `vifast_user_abi::dma`/`vifast_rt::heap_stats`, duplicate `panic_impl`) — lỗi hạ tầng T0
  có sẵn khi chạm `user/programs`, không do thay đổi `termsrv_qemu/desktop.rs`; ghi nhận,
  không sửa T0 trong task này. Log
  [`t0-baseline-programs-fail.log`](kt899-web-terminal-run-20261221/t0-baseline-programs-fail.log).

## 4. Cổng, phạm vi, rủi ro

- Thay đổi `termsrv_qemu` (user ELF) ⇒ cần **T2**; đã chạy pass2 sau phân loại T-INFRA. Không
  chạy nightly lại: `kernel-inputs` giữ `096650bb570d662d`, không đổi kernel/`spec`/ABI;
  evidence nightly cũ còn hiệu lực theo §6.3. `check` PASS; T0 lỗi hạ tầng riêng.
- Không thêm bước T2 (`expected.txt` giữ 118); không nới heap/thời gian/kỳ vọng; không sửa
  `accept()` cũ. `kt861` vẫn 17 checks; chỉ thêm bước `run` trong check6.
- Không đổi protocol/ABI/cấu trúc tin cậy: quyền `run` đi qua policy/lease/audit của gateway
  như cũ; lệnh chỉ được đưa vào shell sau khi gateway Ack.

## 5. Nợ / phần còn lại

- `DEBT-12` **còn một phần**: modal Confirm native chỉ sync khi có render; Web action `delete`
  chưa đánh thức render ngay (`sync_confirm_from_gateway` chạy trong `after_ws_feed` nhưng
  `render_if_quiet` có thể chờ 3 s). Phần `run` đã trả; cập nhật `BLOCKED.md`/`NOW.md`.
- `DEBT-11`: heap termsrv 64 KiB; KT-899 thêm ~162 B field cố định trong `DesktopBackend`
  (hàng đợi `run`), đo `kt861` heap `36376/65536`; T2 pass. Chưa sửa `freelist`/trần.
- `DEBT-14` (`procsrv wait` pid tái dùng) vẫn mở; `DEBT-15` drain IPI nền khác vẫn mở.
- T0 hạ tầng `vifast-programs` lỗi clippy test khi chạm `user/programs` (ghi nợ riêng; không
  ảnh hưởng `check`/T2).
