# K6R-02 — đo parity trên HEAD (2026-12-10) + **đính chính KT-700** (2026-12-11)

## Đính chính (KT-700)

Vòng K6R-02 (commit `dfef2757`) chạy `bash test/parity/run.sh` **mặc định** và thu được
`total=28 ok=4 not_ok=24`, exit 3. Hai câu mô tả kết quả đó **sai ảnh**, và đã bị đính chính:

1. **README này từng viết** "ảnh `product-shell` hiện chỉ chạy 7 lệnh `help/echo/ps/wait/kill/exit`
   trong `proc_demo`" (dòng cũ). **Sai**: runner mặc định dùng `--mode transcript --image
   ktest-proc` (xem `parity-run-20261210.log:2`: `mode=transcript image=ktest-proc`); `proc_demo`
   là **script nội bộ kernel** chỉ có trong ảnh test (`kernel/vifast-kbin-riscv64/src/ktest_proc.rs`),
   **không** phải shell sản phẩm.
2. **`baseline.toml` từng ghi** `ok=4` là "khoảng trống NĂNG LỰC của ảnh demo". Đúng với ảnh
   **ktest-proc**, nhưng **sai** khi dùng để kết luận về shell sản phẩm: shell sản phẩm đăng ký
   **đủ 28 lệnh** của `spec/v1-parity.toml` khi ảnh bật `product-all`
   (`user/programs/shell.rs:173`: `CMDS = 28 + 3` lệnh phụ `wait`/`write`/`exit`; bảng đăng ký
   `:768-786`). Vì vậy "4/28" là **lỗi đường đo** (sai ảnh + sai mode), không phải lỗi spec và
   không phải năng lực shell.

## Đo đúng ảnh sản phẩm (KT-700, 2026-12-11)

- Ảnh: `cargo build -p vifast-kbin-riscv64 --release --features product-all`; sha
  `26dc2892999274f4650a8793d96b42ee01728c4f19d8612744743c5039f0dbde`, `936120` B, dòng danh tính
  `# build: algo=kt134-v6 inputs=b749dd93095618b1 dirty=0`; kernel in `# shell: up cmds=...` (đủ
  lệnh) ngay trong log đo.
- Lệnh đo: `bash test/parity/run.sh --mode serial --image product --send-delay-ms 3000
  --timeout-ds 400`.
- Kết quả máy: `# parity: total=28 ok=16 deferred=0 active=28 spec_total=28 extra=0
  (active_da_chay=28)`, `not_ok=12 timeout=12 khong_co_shell=0`, `KET_LUAN=timeout (exit 4)`.
- 16 lệnh PASS: `help`, `echo`, `ps`, `kill`, `pwd`, `time`, `free`, `uptime`, `uname`, `run`,
  `runfs`, `exec`, `jobs`, `loop`, `history`, `!!`. (`run`/`runfs`/`exec` là PASS **yếu**: shell in
  dòng neo `# shell: <verb> path=...` trước khi kiểm FS.)
- 12 lệnh FAIL: `cd`, `ls`, `cat`, `mkdir`, `rm`, `mv`, `ln`, `stat`, `sync`, `truncate`, `fsck`,
  `df` — **đúng nhóm cần FS**. QEMU của runner **không có `-drive`** nên `fs_qemu` in
  `# fs: no device` rồi thoát (sau KT-422c FS U-mode không còn volume RAM); shell in
  `# shell: fs khong san sang ...`. Đây là **nợ đường đo**, không phải thiếu lệnh.
- Log đầy đủ: `parity-product-20261211.log` (3891 dòng). Nợ `--disk` + seed: xem
  `agent/reports/KT-700-parity-product.md`.

## Bằng chứng cũ (giữ lịch sử, KHÔNG phải baseline hiện hành)

- `parity-run-20261210.log` — vòng K6R-02: `--mode transcript --image ktest-proc`, `total=28
  ok=4 not_ok=24`; đây là số của `proc_demo`, không phải shell sản phẩm.
- `boot-kt77a-20261210.log` — log boot của vòng đó.

## Việc phải làm tiếp

- (KT-700 đã làm) baseline trỏ log mới + `tools/check-parity-baseline.py` so cả `mode`/`image`/
  `negative`; README + `docs/guides/k6-parity.md` đính chính.
- (Nợ) `--disk` + `fsutil mkfs --blocks` + seed cho runner parity để đo nhóm FS; ca âm `no-fs`;
  SMP nhiều hart; KT-84 đóng băng `artifacts/<sha>.bin`.
