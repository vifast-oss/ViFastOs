# K6R-02 — đo parity trên HEAD (2026-12-10) + đính chính KT-700 + **đo có đĩa KT-702**

## Đo hiện hành (KT-702, 2026-12-11) — ảnh sản phẩm, serial, **CÓ ĐĨA**

- **Đường đo**: `test/parity/run.sh` có **`--disk`** (ô `-drive if=none,id=d0,format=raw` +
  `-device virtio-blk-pci`), **mỗi boot một bản sao** của đĩa seed; `--snapshot` là lựa chọn thay
  thế. Đĩa seed: `tools/kt702-parity-seed.sh` — 96 block, vùng dữ liệu 66 block, `used=6`,
  `/README` 7 B, `/parity`//`p.txt`//`a.txt` trống; sha256
  `287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73` (49152 B, tất định).
- **Lệnh đo**: `bash test/parity/run.sh --mode serial --image product --disk <seed> --disk-blocks
  96 --send-delay-ms 3000 --timeout-ds 400`.
- **Kết quả máy**: `# parity: total=28 ok=28 deferred=0 active=28 spec_total=28 extra=0
  (active_da_chay=28)`, `not_ok=0 timeout=0 khong_co_shell=0`, `# parity: disk_master_sha256_before=
  … after=… unchanged=1 boots=28 mode=copy`, `KET_LUAN=ok (exit 0)`.
- **Toàn bộ 28 mục đạt**, gồm **12 lệnh nhóm FS** từng đỏ ở KT-700: `cd`, `ls`, `cat`, `mkdir`,
  `rm`, `mv`, `ln`, `stat`, `sync`, `truncate`, `fsck`, `df`. Không nới `expect`/`serial_min_count`
  và không sửa `spec/`, `kernel/`, `lib/`, `user/`. `run`/`runfs`/`exec` vẫn là PASS **yếu** (dòng
  neo in trước khi đọc FS; `/hello.elf` không có trên seed) — y như KT-700 đã ghi.
- **Log đầy đủ**: `parity-product-disk-20261211.log` (4415 dòng, 243787 B).
- **Ca âm G3 có đĩa**: `parity-product-disk-neg-wrong-expect-20261211.log` —
  `--negative wrong-expect` trên cùng ảnh + cùng đĩa, kết luận `not_ok` (exit 3), mỗi mục `not ok`
  vì byte đã vào shell (`# shell: ?`) nhưng `expect` không khớp.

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

## KT-700 — đo đúng ảnh nhưng **thiếu đĩa** (16/28), giữ làm lịch sử

- Ảnh `product-all` (`# build: algo=kt134-v6 inputs=b749dd93095618b1 dirty=0`), `--mode serial`,
  `--send-delay-ms 3000`, `--timeout-ds 400`, **không `--disk`**: `total=28 ok=16`, 12 đỏ đúng
  nhóm FS vì `fs_qemu` in `# fs: no device`; log `parity-product-20261211.log`.
- Đó là **nợ đường đo**, đã đóng ở KT-702 bằng `--disk` + seed; xem
  `agent/reports/KT-700-parity-product.md` và `agent/reports/KT-702-parity-disk.md`.

## Bằng chứng cũ (giữ lịch sử, KHÔNG phải baseline hiện hành)

- `parity-run-20261210.log` — vòng K6R-02: `--mode transcript --image ktest-proc`, `total=28
  ok=4 not_ok=24`; đây là số của `proc_demo`, không phải shell sản phẩm.
- `boot-kt77a-20261210.log` — log boot của vòng đó.

## Việc phải làm tiếp

- (KT-700/KT-702 đã làm) baseline trỏ log mới + checker so `mode`/`image`/`negative` **và**
  `disk`/`disk_blocks`; README + `docs/guides/k6-parity.md` cập nhật theo phép đo hiện hành.
- (Nợ) `vifast-fsutil mkfs --blocks` (nợ `lib/` — hiện seed vá superblock ở host); chú thích
  `df` trong `spec/` còn theo volume RAM cũ (đề nghị Agent 0 sửa chú thích); ca âm `no-fs`;
  SMP nhiều hart; KT-84 đóng băng `artifacts/<sha>.bin`.
