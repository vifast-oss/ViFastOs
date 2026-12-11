<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-702 — parity trên **ảnh sản phẩm có đĩa** (G2: 28/28)

**Trạng thái**: `git add -A`, **chưa commit** (worktree `/private/tmp/vifast-wt/1`, nhánh
`task/kt702-parity-disk`, base `1cb2746c`). T2 **không chạy** (theo yêu cầu task).

## 0. Nguồn đọc trước + mục tiêu

Đọc trước: `agent/JOURNAL/kt700-parity.md` (G2 đo 16/28 trên `product-all`, 12 đỏ nhóm FS vì
runner **không** `-drive`), `agent/JOURNAL/k6r02/parity-product-20261211.log`, `test/parity/run.sh`,
`test/parity/stdin_wrap.sh`, `tools/kt703-double-indirect.sh`, `agent/JOURNAL/kt703-c5/c5-double.log`
(`# fs: medium=virtio-blk sectors=8192 … used=607 total=8162` — đĩa 4 MiB **không** cho `6/66`),
`docs/guides/k6-parity.md`, `tools/check-parity-baseline.py`.

**Mục tiêu G2**: đóng nợ **đường đo** — thêm `--disk` cho runner + đĩa seed tất định để đo lại
**cả** mục `active` của `spec/v1-parity.toml` trên ảnh sản phẩm `product-all` (mục tiêu 28/28),
**không** sửa `spec/`, `kernel/`, `lib/`, `user/`, không nới `expect`/`serial_min_count`/ngưỡng.

## 1. Đĩa seed 96 block (`tools/kt702-parity-seed.sh`)

**Vì sao phải là 96 block** — `spec/v1-parity.toml` mục `df` ghim `# shell: df 6/66 block`:
`66` = `96 − DATA_START(30)` block **dữ liệu**; `6` = số block đã dùng. `ktest-c5` đo trên đĩa
4 MiB (8192 sector) ra `used=607 total=8162`, nên **không** thể dùng đĩa 4 MiB cho kỳ vọng `6/66`
(muốn `6/8162` thì phải sửa `expect` — trái luật).

**Vì sao phải vá superblock thay vì `mkfs --blocks 96`** — `vifast-fsutil mkfs` luôn
`set_len(TOTAL_BLOCKS * BLOCK_SIZE)` = 4 MiB và **không** có cờ `--blocks`
(`lib/vifast-fsutil/src/main.rs:105`); thêm cờ ấy là sửa `lib/` — **ngoài phạm vi** KT-702. Đường
tối thiểu dùng đúng crate `vifast-fs` (một nguồn định dạng):

1. `fsutil mkfs` trên ảnh 4 MiB (total=8192, đúng `vifast_fs::format`);
2. seed bằng `fsutil put`/`mkdir` (thứ tự cố định);
3. ghi lại **cùng** superblock với `total_blocks = 96` + CRC32 đúng `vifast_fs::crc32`
   (`zlib.crc32` khớp: CRC-32/ISO-HDLC, init `0xffffffff`, xor cuối) rồi cắt ảnh về
   `96 × 512` B = `49152` B. QEMU đọc **96 sector**; `Fs::mount` validate `total(96) ≤ capacity(96)`;
   `usage()` = `(6, 66)`.

**Seed (tất định; đo bằng bitmap của chính ảnh)**:

| mục | loại | block dữ liệu | vì sao |
|---|---|---:|---|
| `/` | dir | 1 | 5 entry ⇒ block đầu của thư mục gốc (thư mục rỗng **không** cấp block) |
| `/README` | file 7 B `hello77` | 1 | `stat /README`, `truncate /README 4` của spec |
| `/f1` | file 1 B | 1 | ghim `used` = 6 |
| `/f2` | file 1 B | 1 | ghim `used` = 6 |
| `/d1` | dir | 1 | có `/d1/x` ⇒ 1 block thư mục |
| `/d1/x` | dir rỗng | 0 | ép `/d1` có block |
| `/d2` | dir | 1 | có `/d2/y` ⇒ 1 block thư mục |
| `/d2/y` | dir rỗng | 0 | ép `/d2` có block |

Tổng **6 block dữ liệu** (3 thư mục có entry + 3 tệp). `/parity`, `/p.txt`, `/a.txt` **cố ý
trống** — `mkdir /parity`, `write /p.txt`, `write /a.txt` của spec tự tạo trong mỗi boot.

**Tất định**: chạy script hai lần vào hai tệp khác nhau ⇒ **cùng** sha256
`287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73` (49152 B). Seed này là danh
tính in ở `disk=` của log và trong `baseline.toml`.

**Tự kiểm của script** (`--out` in 8 dòng `ok`, `--verify` chỉ đọc): đúng 96 block · `fsck` sạch ·
hình học đọc từ superblock (`blocks=96 total=96 data_total=66 used=6`) · `ls /` đúng 5 mục ·
`/README` size=7 · `/parity`//`p.txt`//`a.txt` trống.

**Lệnh tái tạo**:

```bash
bash tools/kt702-parity-seed.sh --out /tmp/kt702/seed-96b.img

# # kt702 seed: disk=/tmp/kt702/seed-96b.img blocks=96 data_blocks=66 used=6 sha256=287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73
```

## 2. Runner `test/parity/run.sh` — `--disk` / `--disk-blocks` / `--snapshot`

- **`-drive` khớp driver sản phẩm**: `-drive file=<đĩa>,if=none,id=d0,format=raw` +
  `-device virtio-blk-pci,drive=d0` (cùng dạng `test/boot/product-riscv64.sh:888`,
  `test/boot/c5-double.sh:202`). Boot log in `# blk: bdf=0:1.0 vendor=0x1af4 device=0x1001` rồi
  `# fs: medium=virtio-blk sectors=96 formatted=1 used=6 total=66`.
- **Mỗi boot một bản sao** (mặc định): `cp -f` ảnh seed → `$LOGDIR/kt77a-disk-<id>.img`; lệnh ghi
  của spec (`write`/`mkdir`/`rm`/`mv`/`ln`/`truncate`) chỉ chạm bản sao. `--snapshot` thay bản sao
  bằng `-snapshot` của QEMU (khách vẫn thấy đĩa ghi được, ảnh gốc không đổi).
- **Bằng chứng seed không bị ghi**: mỗi boot in `disk_copy=<tên>` + `disk_copy_sha256=<sha>`
  (**sau boot**, của bản sao: boot chỉ đọc giữ đúng sha seed; boot có lệnh ghi ra sha khác ⇒ lệnh
  ghi chỉ chạm bản sao); cuối lượt in `disk_master_sha256_before=… disk_master_sha256_after=…`
  + `unchanged=1 boots=… mode=copy`; nếu ảnh gốc đổi ⇒ `KET_LUAN=disk_seed_bi_ghi` (exit 2, phép
  đo không hợp lệ).
- **Danh tính cho máy kiểm**: dòng `# run.sh:` đầu log có thêm
  `disk=<sha256|none> disk_blocks=<N>`; `tools/check-parity-baseline.py` so **cả** hai với baseline
  (thiếu ⇒ `E_LOG_DISK_MISSING`/`E_LOG_DISK_BLOCKS_MISSING`, khác ⇒ `..._MISMATCH`).
- **Không đổi ngưỡng đo**: `expect`, `serial_min_count`, `timeout_ms` của spec giữ nguyên;
  `--send-delay-ms`/`--timeout-ds` chỉ là **thời điểm bơm byte** và **hạn tối đa mỗi boot** (đã
  dùng ở KT-700, lý do bất biến). Không thêm/bớt mục `active`; không retry.

## 3. Kết quả đo (G2)

**Lệnh đo** (chạy thật; 28 mục = 28 boot tuần tự, ~86 s/boot):

```bash
bash test/parity/run.sh --mode serial --image product \
  --disk /tmp/kt702/seed-96b.img --disk-blocks 96 \
  --send-delay-ms 3000 --timeout-ds 400 --logdir /tmp/kt702/run1
```

**Danh tính phép đo**: ảnh `product-all` sha256
`26dc2892999274f4650a8793d96b42ee01728c4f19d8612744743c5039f0dbde` (936120 B), dòng
`# build: algo=kt134-v6 inputs=b749dd93095618b1 dirty=0` — **trùng KT-700** (cùng build inputs);
seed sha256 `287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73` (49152 B, 96 block,
`used=6`). Không `--extra`, không `--extra-only`: đúng 28 mục `active` của spec.

**Kết quả máy** (log đầy đủ: `agent/JOURNAL/k6r02/parity-product-disk-20261211.log`, 4415 dòng,
243787 B):

- `# parity: total=28 ok=28 deferred=0 active=28 spec_total=28 extra=0 (active_da_chay=28)`
- `# parity: not_ok=0 timeout=0 khong_co_shell=0 qemu_rc=124`
- `# parity: disk_master_sha256_before=287ea1a4… disk_master_sha256_after=287ea1a4… unchanged=1 boots=28 mode=copy`
- `# parity: KET_LUAN=ok (exit 0)`
- hạ tầng: `# infra before … verdict=OK`, `# infra after … verdict=OK`,
  `# parity: qemu_con_sot_total=0 qemu_cua_script=0` (không QEMU mồ côi).
- mọi boot nhóm FS in `# fs: medium=virtio-blk sectors=96 formatted=1 used=6 total=66` — đĩa 96
  sector, 66 block dữ liệu, 6 block dùng, đúng `expect` của `df`.
- **28/28 TAP của runner** (`ok 1 - help` … `ok 28 - !!`), gồm 12 mục từng đỏ ở KT-700:
  `cd`(5), `ls`(8), `cat`(9), `mkdir`(10), `rm`(11), `mv`(12), `ln`(13), `stat`(14), `sync`(15),
  `truncate`(16), `fsck`(17), `df`(19).
- **Lệnh ghi chỉ chạm bản sao**: `disk_copy_sha256` của boot `cat`/`mkdir`/`rm`/`mv`/`ln`/`truncate`
  **khác** sha seed (ví dụ `cat` → `41d00d7d92a17c0b4707cc6f5df56d97d102e3a2489201a5079d0e23d5e6bc84`,
  `truncate` → `2881912d7599c0ac46a373634d334ef67da0d1bc87b858716fe214270144577d`), các boot chỉ
  đọc giữ đúng sha seed; `unchanged=1` chứng minh ảnh gốc không đổi.

**So với KT-700**: 16/28 → **28/28**, đúng 12 lệnh nhóm FS; không thêm/bớt mục `active`, không đổi
`expect`/`serial_min_count`/`timeout_ms` của spec, không sửa `kernel/`/`user/`. `run`/`runfs`/`exec`
vẫn PASS **yếu** (dòng neo in trước khi đọc FS; `/hello.elf` không có trên seed).

**Vì sao `df` đạt**: seed là volume 96 block đúng như ghi chú KT-345b của spec (66 block dữ liệu);
phép đo dùng **đĩa thật** (không phải volume RAM), số `6/66` do seed tất định ghim, không nới.


## 4. Ca âm `--negative wrong-expect` **có đĩa** (G3)

**Lệnh đo** (chạy thật; 28 mục = 28 boot tuần tự):

```bash
bash test/parity/run.sh --mode serial --image product \
  --disk /tmp/kt702/seed-96b.img --disk-blocks 96 --negative wrong-expect \
  --send-delay-ms 3000 --timeout-ds 400 --logdir /tmp/kt702/run2
```

**Kết quả máy** (log đầy đủ:
`agent/JOURNAL/k6r02/parity-product-disk-neg-wrong-expect-20261211.log`, 4523 dòng, 235190 B;
runner thoát mã 3):

- `# parity: total=28 ok=0 deferred=0 active=28 spec_total=28 extra=0 (active_da_chay=28)`
- `# parity: not_ok=28 timeout=0 khong_co_shell=0 qemu_rc=124`
- `# parity: disk_master_sha256_before=287ea1a4… after=287ea1a4… unchanged=1 boots=28 mode=copy`
- `# parity: KET_LUAN=not_ok (exit 3)`
- Cả 28 mục `not ok` với lý do "byte da vao shell (co 9 dong 'shell: ?') nhung expect khong khop
  sau … ms (`^# shell: echo KHONG-BAO-GIO$`)" — **không** mục nào bị xếp `timeout`/`khong_co_shell`;
  ca âm chứng minh đường phân loại `not ok` trên ảnh sản phẩm **có đĩa**.
- Đĩa vẫn mount trong ca âm: `# fs: medium=virtio-blk sectors=96 formatted=1 used=6 total=66`.
- Hạ tầng: `# infra before … verdict=OK`, `# infra after … verdict=OK`,
  `# parity: qemu_con_sot_total=0 qemu_cua_script=0` (không QEMU mồ côi).


## 5. Sổ + máy kiểm + tài liệu

- `agent/JOURNAL/k6r02/baseline.toml`: `status=green`, số mới theo log (28/28), `run_log` mới,
  `mode=serial`/`image=product`, thêm **ba trường đĩa** `disk` (sha256 seed
  `287ea1a4…`), `disk_blocks=96`, `seed` = `tools/kt702-parity-seed.sh`.
- `tools/check-parity-baseline.py`: `disk`/`disk_blocks`/`seed` thành trường **bắt buộc**; so
  `disk=`/`disk_blocks=` của dòng `# run.sh:` với baseline; kiểm nhất quán đĩa⇔seed⇔số block;
  `--selftest` **24 → 28 ca** (thêm: log thiếu `disk=`, baseline khai sha khác, khác số block,
  có đĩa mà `seed=none`).
- `agent/JOURNAL/k6r02/README.md`: mục "đo đúng ảnh sản phẩm" cập nhật theo log mới (giữ log cũ
  làm lịch sử).
- `docs/guides/k6-parity.md`: §3 thay bằng phép đo KT-702 (ảnh product-all **có đĩa**), các khối
  `scope=` trích **nguyên văn** từ log mới; bỏ khối số cũ khỏi vị trí "kết quả"; thêm
  `--disk`/`--disk-blocks`/`--snapshot` ở §2; §4 thêm ca âm **có đĩa**; §5/§7 cập nhật nợ.
- `bin/lib/steps_check.sh`: **chỉ cập nhật chú thích** của bước `step_parity_baseline` (đường dẫn
  log mới + trường đĩa + 28 ca tự kiểm); lời gọi và hành vi cổng **không đổi**.
- `agent/reports/KT-702-parity-disk.md`: báo cáo ngắn, số chỉ nằm trong khối `scope=`.
- Kiểm đã chạy: xem §6.

## 6. Kiểm đã chạy

- `bash -n test/parity/run.sh`, `bash -n tools/kt702-parity-seed.sh`,
  `bash -n bin/lib/steps_check.sh` ⇒ OK; `python3.12 -m py_compile tools/check-parity-baseline.py`
  ⇒ OK.
- `python3.12 tools/check-parity-baseline.py --selftest` ⇒ **28 ca PASS** (24 ca cũ + 4 ca mới về
  đĩa/seed: log thiếu `disk=`, baseline khai sha khác, khác số block, có đĩa mà `seed=none`).
- `python3.12 tools/check-parity-baseline.py --root .` ⇒ **PASS**: `status=green total=28 ok=28
  not_ok=0 deferred=0 disk_blocks=96 run_log=agent/JOURNAL/k6r02/parity-product-disk-20261211.log
  (tracked)`; `W_TAP_BOOT` bỏ 28 dòng TAP boot của kernel. (Trước khi cập nhật baseline, chạy
  `--root .` **đỏ** `E_BASELINE_KEY: thiếu trường bắt buộc: disk_blocks, disk, seed` — đúng
  fail-closed.)
- `python3.12 tools/verify-numbers.py --root . --law 1` ⇒ **PASS** (`docs_checked=78`) — khối
  `scope=`/`scope-red=` trong `docs/guides/k6-parity.md` + `agent/reports/KT-702-parity-disk.md`
  trích nguyên văn từ log đã stage.
- **Đĩa seed tất định**: hai lần `tools/kt702-parity-seed.sh --out` độc lập ⇒ **cùng** sha256
  `287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73` (49152 B); `--verify` sau khi
  đo ⇒ cùng sha.
- **Runner tự kiểm cuối lượt**: lượt dương `unchanged=1 boots=28 mode=copy`; lượt âm
  `unchanged=1 boots=28 mode=copy`; ca phụ `--snapshot` (`write /p.txt hi`, `--extra-only`) ⇒
  `snapshot=1 seed_copy_per_boot=0`, `write` đạt, `unchanged=1` — cả **hai** chế độ đều không ghi
  ảnh gốc.
- `qg_infra` trước/sau cả ba lượt `verdict=OK`; `qemu_con_sot_total=0` (không QEMU mồ côi); không
  `pkill` toàn cục; mỗi thời điểm chỉ một QEMU (boot tuần tự trong runner).
- **Không chạy T2** (`gate --fast`) theo yêu cầu task.


## 7. Nợ / việc chưa làm

1. **`fsutil mkfs --blocks`** vẫn chưa có (là `lib/` — ngoài phạm vi KT-702). Seed script vá
   superblock + CRC bằng Python; nếu chủ `lib/` thêm cờ thì thay bước vá bằng cờ (một nguồn).
2. **Ghi chú `df` trong `spec/`** còn giải thích theo volume RAM 96 block của KT-345b (đã bị
   KT-422c bỏ); `expect 6/66` vẫn đúng và nay đạt bằng **đĩa seed 96 block**. `spec/` là
   read-only với task này — đề nghị Agent 0 cập nhật chú thích (không đổi `expect`).
3. **Ca âm `no-fs`** (shell có, FS tắt) vẫn chưa có cờ; ca `wrong-expect` **có đĩa** đã chạy.
4. **SMP nhiều hart** cho parity (nợ P4 hiện có); **KT-84** đóng băng `artifacts/<sha>.bin`.
5. `agent/JOURNAL/K6-EVIDENCE-CURRENT.md` (dòng G2/G3) chưa cập nhật — tệp điều khiển do lead
   đồng bộ sau merge (task này không sửa `agent/{QUEUE,DECISIONS,STATE}.md`).
6. Ảnh đĩa seed **không** commit (tái tạo bằng script + sha trong baseline); log aggregate của
   lượt đo mới được `git add` làm bằng chứng.
