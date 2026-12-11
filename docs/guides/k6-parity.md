<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# K6 — parity v1 ở mức người dùng (KT-77a): `spec/v1-parity.toml` + runner serial

- **Task gốc:** KT-77a (Agent 2 dòng OS), thi hành **OD-K6-2** của Agent 0 (uỷ quyền **D2-121**).
- **Phép đo hiện hành:** **KT-717** (2026-12-12) — đo lại trên **kernel cuối** (sau
  KT-715/KT-711b/KT-713) bằng ảnh **sản phẩm hợp nhất** (`product-all`) dựng từ cây hiện tại và
  **`--mode serial`** **có đĩa seed** (`--disk`): byte của kịch bản bơm từ ngoài vào stdin QEMU,
  còn dữ liệu FS nằm trên **đĩa chín mươi sáu block** do `tools/kt702-parity-seed.sh` tạo
  **tất định** (cùng sha256 như KT-702). Số và log ở §3. Số của KT-702 (cùng đường đo nhưng ảnh
  **trước** các thay đổi nói trên) và của KT-77a/KT-700 chỉ còn là **lịch sử đọc kèm**, không
  phải kết quả hiện hành.
- **Ca âm hiện hành:** **KT-717** (2026-12-12) — (i) `--negative wrong-expect` trên **cùng ảnh +
  cùng đĩa**; (ii) `--negative no-shell` với ảnh dựng **không** feature `product-shell`/
  `product-pager` (đường `# k3 halt`) trên **cùng** kịch bản, cùng đĩa seed. Kỳ vọng **đỏ**
  (`not_ok` / `khong_co_shell`); số và log ở §4. Đây là đối chứng âm của phép đo dương ở §3,
  **không** nới ngưỡng nào.
- **Không chạm ở KT-717:** `spec/**`, `kernel/**`, `lib/**`, `user/**` (chỉ đọc để dẫn nguồn; ảnh
  không shell dựng bằng **feature**, không sửa mã); không đổi `expect`/`serial_min_count`/
  `timeout_ms` của spec.

## §1. Nguồn sự thật: `spec/v1-parity.toml`

- **Hai mươi tám mục**, **tất cả** `status = 'active'` trên HEAD. Nguồn duy nhất của trạng thái là
  trường `status` trong spec — tệp này **không chép lại bảng trạng thái** để không lệch (các mục
  từng `deferred-K7` đã được các task shell lật sang `active`: KT-114, KT-125, KT-130, KT-137,
  KT-343).
- Mỗi mục có kịch bản serial: `send`, `expect`, `timeout_ms`, `serial_min_count`. Khác biệt
  newline: v1 nhận `\r`, shell v2 nhận `\n`.
- Nguồn gốc danh sách (lịch sử): **hai mươi hai builtin** của shell v1 (bảng sinh tự động ở tag
  `v1-archive`, mục SHELL-TABLE) + **sáu applet ngoài** (`ps`, `free`, `df`, `uname`, `uptime`,
  `jobs`). `args` không đưa vào (applet debug).

## §2. Runner: `test/parity/run.sh`

- **`--mode transcript`**: boot **một** lần, đối chiếu script do **kernel** bơm
  (`proc_demo::build_script`); chỉ dùng cho ảnh test (`ktest-proc`). **Không** phải đường đo ảnh
  sản phẩm.
- **`--mode serial`**: mỗi lệnh `active` một lần boot; byte bơm từ **stdin QEMU** qua
  `stdin_wrap.sh` (FIFO, bơm lặp). Đây là đường đo **ảnh sản phẩm**.
- **Shell U-mode cần byte tới muộn hơn ảnh test**: `--send-delay-ms` phải nâng lên khoảng ba
  giây (KT-243). Đây là **thời điểm bơm byte**, không phải ngưỡng đạt; `expect`/`serial_min_count`
  **không đổi**. Mặc định (dùng cho ảnh test) làm mất byte của shell U-mode.
- **`--disk <img>`** (**KT-702**): QEMU nhận thêm
  `-drive file=<đĩa>,if=none,id=d0,format=raw` + `-device virtio-blk-pci,drive=d0` — đúng driver
  `virtio-blk` của ảnh sản phẩm (`test/boot/product-riscv64.sh`). **Mặc định mỗi boot dùng một bản
  sao** của ảnh seed, nên lệnh ghi của spec (`write`/`mkdir`/`rm`/`mv`/`ln`/`truncate`) không phá
  seed; `--snapshot` thay bản sao bằng `-snapshot` của QEMU. `--disk-blocks N` (tuỳ chọn) chỉ để
  **khẳng định + ghi log** số block suy từ cỡ tệp. Runner in `disk=<sha256|none>` +
  `disk_blocks=<N>` ở dòng `# run.sh:` đầu log (máy kiểm so với baseline), mỗi boot in
  `disk_copy=`/`disk_copy_sha256=`, cuối lượt in sha256 ảnh gốc **trước/sau** + `unchanged=`.
  Ảnh gốc bị ghi ⇒ runner kết luận riêng (`disk_seed_bi_ghi`, mã lỗi cấu hình): phép đo **không hợp lệ**,
  không được đọc là parity đỏ hay xanh.
- **Đĩa seed chuẩn** (`tools/kt702-parity-seed.sh`): ảnh chín mươi sáu block (chín mươi sáu trừ
  `DATA_START` = sáu mươi sáu block dữ liệu) với **sáu block đã dùng** (thư mục gốc + hai thư mục
  có entry + ba tệp), `/README` bảy byte, `/parity`//`p.txt`//`a.txt` **trống** để spec tự tạo.
  Đây đúng là hình học mà `expect` của `df` ghim. Tái tạo: `--out <img>`; tự kiểm: `--verify <img>`.
- **`--image product`** trỏ `kernel/target/<target>/release/vifast-kbin-riscv64`; `--image
  ktest-proc` trỏ ảnh test. Runner in `image_path`/`image_sha256`/`image_bytes` ở đầu log
  (D2-122; danh tính bền là dòng `# build:` của ảnh — **P20**).
- **`--negative no-shell`** (**KT-706**, chỉ đi với `--mode serial`): dùng cho ảnh **không** có
  shell. Với mỗi mục `active`, runner vẫn boot một lần; boot **không** in `# shell: up` bị xếp
  `not ok` + `khong_co_shell`, và kết luận là `khong_co_shell`. Cờ này **chỉ đánh dấu đường đo**
  (dòng `# run.sh:` ghi `negative=no-shell` để baseline/checker so được) + kiểm **tiền đề**: nếu
  log lại có `# shell: up` thì kết luận riêng "ca âm sai tiền đề" (mã lỗi cấu hình) — **không**
  được đọc là parity xanh. `expect`/`serial_min_count`/`timeout_ms` của spec **không** đổi.
- **Exit code**: đạt / lỗi cấu hình (kể cả đĩa seed bị ghi) / có mục `not ok` / timeout / không
  thấy shell; giá trị cụ thể ở dòng `KET_LUAN` cuối log.
- **TAP trong log aggregate**: mỗi boot in **một bộ TAP riêng của kernel** (`ok N - k3 boot`);
  máy kiểm `tools/check-parity-baseline.py` bỏ **đúng** dòng marker boot đó khi đếm thân TAP của
  runner (nếu đếm cả, số thứ tự TAP sẽ trùng giữa các boot).
- Mọi boot đi qua `qemu_guard.sh` (không sửa) + `qg_infra` trước/sau (D2-116/OD-K6-6), kể cả ca
  âm; bản sao đĩa chỉ nằm trong logdir của lượt đo (`kt77a-disk-<id>.img`), không đụng ảnh gốc.

## §3. Số hiện hành (KT-717, ảnh `product-all`, serial, **có đĩa seed**)

**Ảnh đo** — dựng từ **cây hiện tại** (kernel cuối sau KT-715/KT-711b/KT-713) bằng
`cargo build -p vifast-kbin-riscv64 --release --features product-all`. Dòng danh tính bền của ảnh
(băm theo build-inputs, **P20**) nằm trong log (`# build:` + `# parity: image_sha256=`). Log còn
dòng `# shell: up ...` chứng minh ảnh đo **có shell sản phẩm** và dòng `# fs: medium=virtio-blk ...`
chứng minh phép đo **có đĩa thật**.

Cách đo và tham số đầy đủ (kể cả vì sao chọn trễ bơm byte, hạn boot, cách tạo đĩa seed và vì sao
phải đo lại sau các thay đổi kernel) nằm ở [`agent/JOURNAL/kt717.md`](../../agent/JOURNAL/kt717.md)
và [`agent/JOURNAL/kt702-parity-disk.md`](../../agent/JOURNAL/kt702-parity-disk.md). Log đầy đủ:
`agent/JOURNAL/k6r02/parity-product-final-20261212.log`.

**Kết quả máy** — trích nguyên văn từ log trên:

```text scope=agent/JOURNAL/k6r02/parity-product-final-20261212.log
# build: algo=kt134-v6 inputs=c0750201a7eaf562 dirty=0
# shell: up cmds=help/echo/ps/wait/kill/ls/cd/pwd/cat/write/time/uptime/sync/stat/truncate/jobs/mkdir/rm/mv/ln/fsck/uname/free/df/loop/run/runfs/exec/exit
# fs: medium=virtio-blk sectors=96 formatted=1 used=6 total=66
# parity: disk=/private/tmp/kt717/seed-96b.img disk_sha256=287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73 disk_bytes=49152 disk_blocks=96 seed_copy_per_boot=1 snapshot=0
# parity: total=28 ok=28 deferred=0 active=28 spec_total=28 extra=0 (active_da_chay=28)
# parity: not_ok=0 timeout=0 khong_co_shell=0 qemu_rc=124
# parity: disk_master_sha256_before=287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73 disk_master_sha256_after=287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73 unchanged=1 boots=28 mode=copy
# parity: KET_LUAN=ok (exit 0)
```

**TAP của runner** (mỗi dòng là một mục `active`; trích nguyên văn cùng log):

```text scope=agent/JOURNAL/k6r02/parity-product-final-20261212.log
ok 1 - help (khop=16 >= 2, waited_ms=0)
ok 2 - echo (khop=8 >= 1, waited_ms=0)
ok 3 - ps (khop=16 >= 2, waited_ms=0)
ok 4 - kill (khop=8 >= 1, waited_ms=0)
ok 5 - cd (khop=8 >= 1, waited_ms=0)
ok 6 - pwd (khop=8 >= 1, waited_ms=0)
ok 7 - time (khop=8 >= 1, waited_ms=0)
ok 8 - ls (khop=8 >= 1, waited_ms=0)
ok 9 - cat (khop=8 >= 1, waited_ms=0)
ok 10 - mkdir (khop=1 >= 1, waited_ms=0)
ok 11 - rm (khop=8 >= 1, waited_ms=0)
ok 12 - mv (khop=8 >= 1, waited_ms=0)
ok 13 - ln (khop=1 >= 1, waited_ms=0)
ok 14 - stat (khop=8 >= 1, waited_ms=0)
ok 15 - sync (khop=8 >= 1, waited_ms=0)
ok 16 - truncate (khop=8 >= 1, waited_ms=0)
ok 17 - fsck (khop=8 >= 1, waited_ms=0)
ok 18 - free (khop=8 >= 1, waited_ms=0)
ok 19 - df (khop=8 >= 1, waited_ms=0)
ok 20 - uptime (khop=8 >= 1, waited_ms=0)
ok 21 - uname (khop=8 >= 1, waited_ms=0)
ok 22 - run (khop=8 >= 1, waited_ms=0)
ok 23 - runfs (khop=8 >= 1, waited_ms=0)
ok 24 - exec (khop=8 >= 1, waited_ms=0)
ok 25 - jobs (khop=8 >= 1, waited_ms=0)
ok 26 - loop (khop=8 >= 1, waited_ms=0)
ok 27 - history (khop=8 >= 1, waited_ms=0)
ok 28 - !! (khop=8 >= 1, waited_ms=0)
```

**Vì sao toàn bộ mục `active` đạt** — mười hai lệnh từng đỏ ở KT-700 đều thuộc **nhóm cần FS** và
nay có đĩa seed: `fs_qemu` mount được (`# fs: medium=virtio-blk ...`), mỗi lệnh có đúng đối tượng
mà spec ghim (`/README` cho `stat`/`truncate`, chỗ trống cho `mkdir`/`write`/`rm`/`mv`/`ln`), và
`df` khớp vì seed là volume chín mươi sáu block với sáu block dữ liệu đã dùng — **đúng** `expect`
của spec, không nới một ngưỡng nào. `run`/`runfs`/`exec` vẫn là PASS **theo dòng neo** (shell in
`# shell: <verb> path=...` **trước** khi đọc FS); có đĩa không làm điều đó mạnh hơn — `/hello.elf`
không có trên seed, nên đây vẫn là PASS **yếu** (ghi ở §5).

**Lịch sử (không phải kết quả hiện hành)**: KT-702 đo **cùng đường đo** trên ảnh dựng **trước**
KT-715/KT-711b/KT-713 và cũng đạt toàn bộ mục `active`; các thay đổi sau đó chạm pager/FS nên phép
đo được **làm lại** ở KT-717 trên kernel cuối. KT-700 đo cùng ảnh nhưng **không `-drive`** ⇒ cả
nhóm lệnh FS đỏ vì `fs_qemu` in `# fs: no device`; đó là nợ **đường đo**, đã đóng ở KT-702. Chi
tiết: `agent/JOURNAL/kt700-parity.md` và `agent/reports/KT-700-parity-product.md`.

## §4. Ca âm (D2-108B)

Runner có **ba** cờ ca âm; hai cờ đầu chạy trên **cùng ảnh sản phẩm** (và từ KT-702 dùng **cùng
đĩa seed**), cờ thứ ba dùng **ảnh không shell**. **KT-717** đo lại **cả ba** trên kernel cuối (cùng
kịch bản spec, cùng đĩa seed, cùng thời điểm bơm byte như lượt dương ở §3).

- **`--negative wrong-expect`** (**KT-717**): gửi một dòng hợp lệ ngắn (`echo K77A`) + một dòng
  sai (`zzz`), `expect` không thể khớp ⇒ shell in `# shell: ?` ⇒ mọi mục `not ok`, kết luận
  `not_ok`. Log đầy đủ:
  `agent/JOURNAL/k6r02/parity-product-final-neg-wrong-expect-20261212.log`; trích nguyên văn:

```text scope-red=agent/JOURNAL/k6r02/parity-product-final-neg-wrong-expect-20261212.log
# build: algo=kt134-v6 inputs=c0750201a7eaf562 dirty=0
# fs: medium=virtio-blk sectors=96 formatted=1 used=6 total=66
# parity: disk=/private/tmp/kt717/seed-96b.img disk_sha256=287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73 disk_bytes=49152 disk_blocks=96 seed_copy_per_boot=1 snapshot=0
not ok 1 - help: byte da vao shell (co 9 dong 'shell: ?') nhung expect khong khop sau 2000 ms (^# shell: echo KHONG-BAO-GIO$)
# parity: total=28 ok=0 deferred=0 active=28 spec_total=28 extra=0 (active_da_chay=28)
# parity: not_ok=28 timeout=0 khong_co_shell=0 qemu_rc=124
# parity: disk_master_sha256_before=287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73 disk_master_sha256_after=287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73 unchanged=1 boots=28 mode=copy
# parity: KET_LUAN=not_ok (exit 3)
```

- **`--negative no-send`**: không gửi byte nào ⇒ `expect` không xuất hiện đủ số lần ⇒ kết luận
  `timeout`. Ca này **không chạy lại** ở KT-717 (ca `wrong-expect` + ca `no-shell` đã chứng minh
  đường phân loại trên ảnh sản phẩm **có đĩa** và trên ảnh **không shell**); muốn có log mới thì
  chạy cùng runner, cùng ảnh, cùng đĩa seed.
- **`--negative no-shell`** (**KT-717**, ca "tắt shell"; trước đó là KT-706): ảnh dựng bằng
  `cargo build` **không** feature `product-shell`/`product-pager` ⇒ kernel in `# k3 halt` rồi dừng,
  **không** có `# shell: up`. Kết quả **phải đỏ**; trích nguyên văn từ log:

```text scope-red=agent/JOURNAL/k6r02/parity-product-final-noshell-20261212.log
# run.sh: task=KT-77a mode=serial image=custom smp=1 negative=no-shell disk=287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73 disk_blocks=96
# parity: image_path=/private/tmp/kt717/target-noshell/riscv64gc-unknown-none-elf/release/vifast-kbin-riscv64 image_sha256=74b94ce47f6a9d17be46498d82b294f5ddc393562514e3228cef0b0c8058714d image_bytes=297536
# build: algo=kt134-v6 inputs=c0750201a7eaf562 dirty=0
# k3 halt
not ok 1 - help: khong thay shell trong log (qemu_rc=0)
# parity: total=28 ok=0 deferred=0 active=28 spec_total=28 extra=0 (active_da_chay=28)
# parity: not_ok=28 timeout=0 khong_co_shell=28 qemu_rc=0
# parity: disk_master_sha256_before=287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73 disk_master_sha256_after=287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73 unchanged=1 boots=28 mode=copy
# parity: qemu_con_sot_total=1 qemu_cua_script=0
# parity: KET_LUAN=khong_co_shell (exit 5)
```

  Đọc khối trên: mọi mục `active` **đỏ** vì log **không** có `# shell: up`, không mục nào bị xếp
  `timeout`; đĩa seed **không đổi** và `qemu_cua_script` bằng không. Dòng `qemu_con_sot_total` ghi
  nhận **một** tiến trình QEMU không thuộc script tại thời điểm đếm cuối — hạ tầng trước/sau của
  lượt đo đều `verdict=OK` và tiến trình ấy không do task này tạo (như KT-706); muốn số QEMU toàn
  máy bằng không thì phải đo lại lúc máy trống (ghi ở §6/§7). Ảnh ca âm có danh tính bền ở dòng
  `# build:` (cùng build-inputs với ảnh dương, khác **feature**), sha tệp trong dòng
  `image_sha256` — **không** dùng sha ảnh ca âm làm danh tính ảnh sản phẩm (P20).
- **Thiếu ca "FS tắt"**: runner **không có** cờ `--negative no-fs`; ca âm "ảnh có shell nhưng
  không FS" hiện chỉ đo được bằng cách dựng ảnh `product-shell` riêng (không có ở runner này).
  Ghi thành **nợ**, không tuyên bố đã đóng (xem §7).
- **Ca "tắt shell" đã có ảnh + cờ riêng** (**KT-706**, đo lại ở KT-717): trước đây runner mô tả ca
  này bằng `--image product` ("ảnh sản phẩm chưa có shell") — mô tả đó **sai** từ KT-77b (ảnh sản
  phẩm đã có shell). Nay ca âm dùng ảnh dựng **không** feature shell + `--negative no-shell`, có
  log trong repo và mục `[negative_case.no-shell]` trong baseline để máy kiểm bắt buộc (kèm
  `build_inputs`/`build_dirty` từ KT-717).

## §5. Giới hạn đã đo (phải đọc trước khi tuyên bố "tương đương v1")

- **`df` ghim hình học của seed**: `expect` của spec là số block **vùng dữ liệu** của một volume
  chín mươi sáu block; runner đạt đúng số ấy bằng đĩa seed tất định, **không** nới `expect`. Ghi
  chú cũ trong `spec/` giải thích theo volume RAM của KT-345b (đã bị KT-422c bỏ) — chú thích ấy
  là **lịch sử**, `spec/` read-only với task này (đề nghị ở §7).
- **`run`/`runfs`/`exec`**: PASS theo dòng neo, **không** chứng minh đọc được ELF từ FS (chưa có
  ELF nào trên seed); muốn đo thật phải seed thêm ELF và ghim `expect` mới ở tầng quyết định.
- **SMP**: runner chạy một hart; ca SMP nhiều hart vẫn là nợ riêng (không thuộc KT-702/KT-717).
- **Chỉ riscv64**: K6 chỉ riscv64 (D2-10); hai arch còn lại giữ số reserved trong `spec/abi.toml`.
- **Ảnh đo phải ghim danh tính**: dùng dòng `# build:` (P20), không dùng sha ảnh làm danh tính
  xuyên thư mục. Từ KT-717 máy kiểm **bắt buộc** `build_inputs`/`build_dirty` của baseline khớp
  dòng `# build:` trong log, nên log của ảnh cũ (cùng đường đo) không được đọc như baseline này.
- **Phép đo hiện hành là phép đo lại**: KT-715/KT-711b/KT-713 chạm đường pager/FS, nên số của
  KT-702 (đo trước các thay đổi đó) chỉ là **lịch sử**; baseline hiện hành trỏ log của KT-717.
- **`ps`/`kill`/`jobs` trên ảnh sản phẩm** phụ thuộc procsrv/`proc_rt` của ảnh; nếu ảnh đổi cấu
  hình procsrv thì phải đo lại, không suy từ log cũ.
- **Ca âm "tắt shell" không đo năng lực shell** (cố ý): nó chứng minh phép đo parity **đỏ** khi
  ảnh không có shell, không chứng minh gì thêm về ảnh sản phẩm. Ảnh ca âm là build **khác
  feature** nhưng **cùng** build-inputs với ảnh dương; đừng dùng sha của nó làm danh tính ảnh
  sản phẩm.

## §6. D2-116 / OD-K6-6 — QEMU

- Mọi boot đi qua `qemu_guard.sh` (không sửa): `qg_init` + `qg_boot` + `qg_infra`.
- Cuối mỗi lần đo có dòng `# parity: qemu_con_sot_total=… qemu_cua_script=…` (số do runner đếm,
  chỉ QEMU của chính script; không `pkill` toàn cục).
- Log ghi verdict hạ tầng `verdict=OK` trước/sau; nếu có QEMU lạ thì phép đo **không hợp lệ**
  (D2-116) — không dùng số của lượt đó để kết luận, dù TAP vẫn là nội dung log.
- **KT-717 — một lượt bị huỷ vì T-INFRA**: lượt dương đầu tiên ghi `# infra before: … verdict=
  KHONG_HOP_LE` (QEMU ngoài script lúc bắt đầu) nên bị **huỷ ngay sau boot đầu**, không dùng làm
  bằng chứng; lượt đo lại trên máy trống có `verdict=OK` trước/sau (log ở §3). Không kill PID lạ.
- Mỗi task chỉ giữ **một** phiên QEMU; boot đi tuần tự, không song song trong runner này. Đĩa của
  khách là **bản sao** (hoặc `-snapshot`) nên ảnh seed không đổi trong suốt lượt đo — bằng chứng
  `disk_master_sha256_* unchanged=` ở §3.

## §7. Việc chưa làm

- **`vifast-fsutil mkfs --blocks`** (nợ `lib/`): hiện `mkfs` luôn tạo ảnh bốn MiB, nên seed chín
  mươi sáu block phải vá superblock + CRC ở host (`tools/kt702-parity-seed.sh`). Khi `lib/` có cờ
  thì thay bước vá bằng cờ — một nguồn định dạng.
- **Chú thích `df` trong `spec/`** còn nói theo volume RAM của KT-345b; đề nghị Agent 0 cập nhật
  chú thích (không đổi `expect`) — task này **không** sửa `spec/`.
- **Ca âm `no-fs`**: thêm cờ/mode cho runner (hoặc runner ảnh `product-shell` riêng). Ca
  `no-shell` đã đóng ở KT-706 và **đo lại ở KT-717**; `no-fs` vẫn mở.
- **QEMU ngoài script trong lúc đo ca âm** (KT-706, lặp lại ở KT-717): dòng đếm cuối ghi nhận
  **một** tiến trình không thuộc script (hạ tầng trước/sau OK, `qemu_cua_script` bằng không).
  Muốn ảnh chụp QEMU toàn máy bằng không phải đo lại trên máy trống; số đỏ của ca âm **không**
  phụ thuộc tiến trình ấy (mỗi boot vẫn có `not ok` + `khong_co_shell`).
- **SMP nhiều hart** cho parity (nợ P4 hiện có).
- **KT-84**: đóng băng `artifacts/<sha>.bin` cho ảnh đo + gắn nhãn canonical.
- **Lịch sử KT-77a**: vòng đo transcript trên ảnh `ktest-proc` từng bị đọc nhầm thành "năng lực
  ảnh sản phẩm"; KT-700 đính chính, KT-702 đóng nốt nợ **đường đo** bằng đĩa seed, KT-717 xác
  nhận lại trên kernel cuối. Log cũ vẫn nằm trong `agent/JOURNAL/k6r02/` để tra cứu lịch sử,
  **không** phải baseline hiện hành.
