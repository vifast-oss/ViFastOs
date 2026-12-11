<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-702 — parity trên **ảnh sản phẩm có đĩa** (G2/G3)

**Trạng thái**: staged `git add -A`, **chưa commit**; T2 **không chạy** (theo yêu cầu task).
Toàn bộ số đo, cách tạo đĩa seed, lệnh chạy và phân tích:
[`agent/JOURNAL/kt702-parity-disk.md`](../JOURNAL/kt702-parity-disk.md).

## Kết quả

- **G2 (đóng nợ đường đo của KT-700)**: runner parity có **`--disk`** (+ `--disk-blocks`,
  `--snapshot`); QEMU nhận `-drive` virtio-blk như ảnh sản phẩm thật. Mỗi boot dùng **bản sao**
  của ảnh seed (hoặc `-snapshot`), nên lệnh ghi của spec không phá seed; runner in sha256 ảnh gốc
  **trước/sau** và `unchanged=` — ảnh gốc bị ghi thì kết luận riêng, phép đo không hợp lệ.
- **Đĩa seed tất định** (`tools/kt702-parity-seed.sh`): volume **chín mươi sáu block** (vùng dữ
  liệu **sáu mươi sáu** block) với **sáu block đã dùng** — đúng hình học mà `expect` của `df`
  ghim; `/README` bảy byte cho `stat`/`truncate`; `/parity`//`p.txt`//`a.txt` để trống cho spec tự
  tạo. Hai lần tạo độc lập cho **cùng** sha256; script tự kiểm `fsck`, `ls`, `stat`, hình học.
- **Số máy** — trích nguyên văn từ log mới:

```text scope=agent/JOURNAL/k6r02/parity-product-disk-20261211.log
# shell: up cmds=help/echo/ps/wait/kill/ls/cd/pwd/cat/write/time/uptime/sync/stat/truncate/jobs/mkdir/rm/mv/ln/fsck/uname/free/df/loop/run/runfs/exec/exit
# fs: medium=virtio-blk sectors=96 formatted=1 used=6 total=66
# parity: disk=/tmp/kt702/seed-96b.img disk_sha256=287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73 disk_bytes=49152 disk_blocks=96 seed_copy_per_boot=1 snapshot=0
# parity: total=28 ok=28 deferred=0 active=28 spec_total=28 extra=0 (active_da_chay=28)
# parity: not_ok=0 timeout=0 khong_co_shell=0 qemu_rc=124
# parity: disk_master_sha256_before=287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73 disk_master_sha256_after=287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73 unchanged=1 boots=28 mode=copy
# parity: KET_LUAN=ok (exit 0)
```

- **Toàn bộ** mục `active` của `spec/v1-parity.toml` đạt, gồm **mười hai lệnh nhóm FS** từng đỏ ở
  KT-700 (vì runner không có `-drive`): `cd`, `ls`, `cat`, `mkdir`, `rm`, `mv`, `ln`, `stat`,
  `sync`, `truncate`, `fsck`, `df`. **Không** sửa `spec/`, `kernel/`, `lib/`, `user/`; **không**
  nới `expect`/`serial_min_count`/ngưỡng thời gian. `run`/`runfs`/`exec` vẫn là PASS **theo dòng
  neo** (yếu như đã ghi ở KT-700) — có đĩa không làm điều đó mạnh hơn.
- **G3 ca âm `--negative wrong-expect` trên ảnh sản phẩm CÓ đĩa**: kết luận `not_ok`, runner đếm
  được dấu hiệu byte đã vào shell (`# shell: ?`), log ca âm:

```text scope-red=agent/JOURNAL/k6r02/parity-product-disk-neg-wrong-expect-20261211.log
# fs: medium=virtio-blk sectors=96 formatted=1 used=6 total=66
# parity: disk=/tmp/kt702/seed-96b.img disk_sha256=287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73 disk_bytes=49152 disk_blocks=96 seed_copy_per_boot=1 snapshot=0
not ok 1 - help: byte da vao shell (co 9 dong 'shell: ?') nhung expect khong khop sau 2000 ms (^# shell: echo KHONG-BAO-GIO$)
# parity: total=28 ok=0 deferred=0 active=28 spec_total=28 extra=0 (active_da_chay=28)
# parity: not_ok=28 timeout=0 khong_co_shell=0 qemu_rc=124
# parity: disk_master_sha256_before=287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73 disk_master_sha256_after=287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73 unchanged=1 boots=28 mode=copy
# parity: KET_LUAN=not_ok (exit 3)
```

## Đã sửa (đường đo + sổ + máy kiểm)

- `test/parity/run.sh`: thêm `--disk <img>` / `--disk-blocks N` / `--snapshot`; `-drive
  file=…,if=none,id=d0,format=raw` + `-device virtio-blk-pci,drive=d0`; bản sao đĩa **mỗi boot**;
  dòng `# run.sh:` có `disk=`/`disk_blocks=` (máy kiểm so với baseline); dòng
  `disk_master_sha256_before/after` + `unchanged=`; ảnh gốc bị ghi ⇒ `disk_seed_bi_ghi` (mã lỗi cấu hình).
- `tools/kt702-parity-seed.sh` (mới): tạo/kiểm đĩa seed tất định — `mkfs` + seed + **vá superblock
  về chín mươi sáu block + CRC32** + cắt ảnh (vì `fsutil mkfs` chưa có `--blocks`, và `lib/`
  ngoài phạm vi task).
- `agent/JOURNAL/k6r02/baseline.toml`: `status=green`, số mới theo log, `run_log` mới, thêm
  `disk` (sha256 seed), `disk_blocks`, `seed`.
- `tools/check-parity-baseline.py`: `disk`/`disk_blocks`/`seed` thành trường bắt buộc; so
  `disk=`/`disk_blocks=` của log với baseline; kiểm nhất quán đĩa ⇔ seed ⇔ số block;
  `--selftest` **hai mươi tư → hai mươi tám ca** (thêm bốn ca âm về đĩa/seed).
- `bin/lib/steps_check.sh`: chỉ cập nhật **chú thích** bước `step_parity_baseline` (log mới,
  trường đĩa, số ca tự kiểm); không đổi lời gọi/bước cổng.
- `agent/JOURNAL/k6r02/README.md` và `docs/guides/k6-parity.md`: cập nhật phép đo hiện hành
  (ảnh `product-all` **có đĩa**), khối `scope=` trích nguyên văn từ log mới; log/log cũ giữ làm
  lịch sử.

## Kiểm đã chạy

- `bash -n` cho `test/parity/run.sh`, `tools/kt702-parity-seed.sh`, `bin/lib/steps_check.sh` ⇒ OK.
- `python3.12 tools/check-parity-baseline.py --selftest` ⇒ PASS (đủ số ca đã chốt).
- `python3.12 tools/check-parity-baseline.py --root .` ⇒ PASS (baseline khớp log đã stage; trước
  khi cập nhật baseline thì checker **đỏ** vì thiếu trường đĩa — đúng fail-closed).
- `python3.12 tools/verify-numbers.py --root .` (luật số một) ⇒ PASS.
- Ca phụ `--snapshot` (một boot `write` trên ảnh seed): ảnh gốc `unchanged=`, `write` đạt ⇒ cả
  bản-sao-mỗi-boot lẫn `-snapshot` đều giữ seed nguyên vẹn.
- `qg_infra` trước/sau các lượt `verdict=OK`, không QEMU mồ côi.
- Không chạy T2 (`gate --fast`) theo yêu cầu task.

## Nợ

- `vifast-fsutil mkfs --blocks` (nợ `lib/`): hiện seed phải vá superblock ở host; khi có cờ thì
  thay bằng cờ (một nguồn định dạng).
- Chú thích `df` trong `spec/` còn giải thích theo volume RAM của KT-345b (đã bị KT-422c bỏ);
  đề nghị Agent 0 cập nhật **chú thích** (không đổi `expect`) — task này không sửa `spec/`.
- Ca âm `no-fs` vẫn chưa có cờ; SMP nhiều hart; KT-84 đóng băng `artifacts/<sha>.bin`.
- `agent/JOURNAL/K6-EVIDENCE-CURRENT.md` (dòng G2/G3) do lead đồng bộ sau merge (task này không
  sửa `agent/{QUEUE,DECISIONS,STATE}.md`).
