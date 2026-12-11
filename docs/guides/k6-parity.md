<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# K6 — parity v1 ở mức người dùng (KT-77a): `spec/v1-parity.toml` + runner serial

- **Task gốc:** KT-77a (Agent 2 dòng OS), thi hành **OD-K6-2** của Agent 0 (uỷ quyền **D2-121**).
- **Phép đo hiện hành:** **KT-700** (2026-12-11) — ảnh **sản phẩm hợp nhất** (`product-all`) đo
  bằng **`--mode serial`** (byte bơm từ ngoài vào stdin QEMU). Số và log ở §3. Các số của vòng
  KT-77a còn nhắc trong tệp này là **lịch sử** (đo ảnh test `ktest-proc` bằng transcript), **không**
  dùng để kết luận về shell sản phẩm.
- **Không chạm ở KT-700:** `spec/**`, `kernel/**`, `lib/**`, `user/**` (chỉ đọc để dẫn nguồn).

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
- **`--image product`** trỏ `kernel/target/<target>/release/vifast-kbin-riscv64`; `--image
  ktest-proc` trỏ ảnh test. Runner in `image_path`/`image_sha256`/`image_bytes` ở đầu log
  (D2-122; danh tính bền là dòng `# build:` của ảnh — **P20**).
- **Hạn chế đã biết (nợ của KT-700):** runner **chưa có `--disk`**, nên QEMU không có `-drive`
  ⇒ `fs_qemu` in `# fs: no device` rồi thoát; mọi lệnh cần FS in `# shell: fs khong san sang ...`.
  Đây là **thiếu đường đo**, không phải thiếu lệnh trong shell: `user/programs/shell.rs:173` đăng
  ký đủ lệnh của spec khi ảnh bật `product-all`.
- **Exit code** (giá trị cụ thể ở dòng `KET_LUAN` cuối log): đạt / lỗi cấu hình / có mục `not ok`
  / timeout / không thấy shell.
- **TAP trong log aggregate**: mỗi boot in **một bộ TAP riêng của kernel** (`ok N - k3 boot`);
  máy kiểm `tools/check-parity-baseline.py` bỏ **đúng** dòng marker boot đó khi đếm thân TAP của
  runner (nếu đếm cả, số thứ tự TAP sẽ trùng giữa các boot).
- Mọi boot đi qua `qemu_guard.sh` (không sửa) + `qg_infra` trước/sau (D2-116/OD-K6-6), kể cả ca
  âm.

## §3. Số hiện hành (KT-700, ảnh `product-all`, `--mode serial`)

**Ảnh đo** — dựng bằng `cargo build -p vifast-kbin-riscv64 --release --features product-all`.
Dòng danh tính bền của ảnh (băm theo `build-inputs`, **P20**) và sha của tệp nằm trong log
(`# build:` + `# parity: image_sha256=`). Log còn một dòng `# shell: up ...` chứng minh ảnh đo
**có shell sản phẩm**; dòng này do kernel in lúc boot, không phải viết tay.

Cách đo và tham số đầy đủ (kể cả vì sao chọn trễ bơm byte và hạn boot) nằm ở
[`agent/JOURNAL/kt700-parity.md`](../../agent/JOURNAL/kt700-parity.md).

**Kết quả máy** — trích nguyên văn từ
`agent/JOURNAL/k6r02/parity-product-20261211.log`:

```text scope=agent/JOURNAL/k6r02/parity-product-20261211.log
# shell: up cmds=help/echo/ps/wait/kill/ls/cd/pwd/cat/write/time/uptime/sync/stat/truncate/jobs/mkdir/rm/mv/ln/fsck/uname/free/df/loop/run/runfs/exec/exit
# parity: total=28 ok=16 deferred=0 active=28 spec_total=28 extra=0 (active_da_chay=28)
# parity: not_ok=12 timeout=12 khong_co_shell=0 qemu_rc=124
# parity: KET_LUAN=timeout (exit 4)
```

**TAP của runner** (mỗi dòng là một mục `active`; trích nguyên văn cùng log):

```text scope=agent/JOURNAL/k6r02/parity-product-20261211.log
ok 1 - help (khop=16 >= 2, waited_ms=0)
ok 2 - echo (khop=8 >= 1, waited_ms=0)
ok 3 - ps (khop=16 >= 2, waited_ms=0)
ok 4 - kill (khop=8 >= 1, waited_ms=0)
not ok 5 - cd: timeout sau 2000 ms — expect khong xuat hien du 1 lan (# shell: cd /)
ok 6 - pwd (khop=8 >= 1, waited_ms=0)
ok 7 - time (khop=8 >= 1, waited_ms=0)
not ok 8 - ls: timeout sau 4000 ms — expect khong xuat hien du 1 lan (^# shell: ls n=[0-9]+ path=/)
not ok 9 - cat: timeout sau 4000 ms — expect khong xuat hien du 1 lan (^# shell: cat ok bytes=7 first=hello77$)
not ok 10 - mkdir: timeout sau 2000 ms — expect khong xuat hien du 1 lan (^# shell: mkdir path=/parity ok$)
not ok 11 - rm: timeout sau 2000 ms — expect khong xuat hien du 1 lan (^# shell: rm path=/p\.txt ok$)
not ok 12 - mv: timeout sau 2000 ms — expect khong xuat hien du 1 lan (^# shell: mv /a\.txt -> /b\.txt ok$)
not ok 13 - ln: timeout sau 2000 ms — expect khong xuat hien du 1 lan (^# shell: ln /a\.txt -> /b\.txt ok$)
not ok 14 - stat: timeout sau 2000 ms — expect khong xuat hien du 1 lan (^# shell: stat path=/README kind=[0-9]+ size=[0-9]+ ino=[0-9]+$)
not ok 15 - sync: timeout sau 2000 ms — expect khong xuat hien du 1 lan (^# shell: sync ok$)
not ok 16 - truncate: timeout sau 2000 ms — expect khong xuat hien du 1 lan (^# shell: truncate path=/README size=4$)
not ok 17 - fsck: timeout sau 2000 ms — expect khong xuat hien du 1 lan (^# shell: fsck ok$)
ok 18 - free (khop=8 >= 1, waited_ms=0)
not ok 19 - df: timeout sau 4000 ms — expect khong xuat hien du 1 lan (^# shell: df 6/66 block$)
ok 20 - uptime (khop=8 >= 1, waited_ms=0)
ok 21 - uname (khop=8 >= 1, waited_ms=0)
ok 22 - run (khop=7 >= 1, waited_ms=0)
ok 23 - runfs (khop=7 >= 1, waited_ms=0)
ok 24 - exec (khop=8 >= 1, waited_ms=0)
ok 25 - jobs (khop=8 >= 1, waited_ms=0)
ok 26 - loop (khop=8 >= 1, waited_ms=0)
ok 27 - history (khop=8 >= 1, waited_ms=0)
ok 28 - !! (khop=8 >= 1, waited_ms=0)
```

**Danh sách PASS/FAIL** (cùng nguồn trên; tên lệnh, không chép số):

| PASS | FAIL |
|---|---|
| `help`, `echo`, `ps`, `kill` | `cd`, `ls`, `cat` |
| `pwd`, `time`, `uptime` | `mkdir`, `rm`, `mv`, `ln` |
| `free`, `uname`, `jobs` | `stat`, `sync`, `truncate` |
| `run`, `runfs`, `exec` | `fsck`, `df` |
| `loop`, `history`, `!!` | |

**Vì sao các mục FAIL** — tất cả đều thuộc **nhóm cần FS**, không phải thiếu lệnh:

- QEMU của runner **không có đĩa** (thiếu `-drive`); sau KT-422c FS U-mode (`fs_qemu`) **không
  còn volume RAM**, nên nó in `# fs: no device` rồi thoát. Shell vẫn lên và in
  `# shell: fs khong san sang ...` cho từng lệnh cần FS — TAP ghi `not ok`/timeout, đúng như log.
- `run`/`runfs`/`exec` **đạt** vì shell in dòng neo `# shell: run path=...` **trước** khi kiểm FS;
  đây là PASS **yếu**, không chứng minh đọc được ELF từ FS.
- `df` còn ghim dung lượng volume RAM cũ (`spec/v1-parity.toml`), thứ đã bị KT-422c xoá; muốn
  đạt phải có đĩa + seed đúng, không được nới `expect`.

**Cách đóng nợ (đề xuất task tối thiểu, chưa làm ở KT-700):** thêm `--disk` (kèm `-snapshot` hoặc
bản sao đĩa mỗi boot) cho runner, thêm `--blocks` cho `fsutil mkfs`, seed đúng số block dữ liệu
mà `df` ghim, rồi đo lại. Khi đó kỳ vọng **toàn bộ** mục `active` đạt — nhưng chỉ được tuyên bố
khi có log mới. Chi tiết ở `agent/reports/KT-700-parity-product.md`.

## §4. Ca âm (D2-108B)

Runner có hai cờ ca âm trên **cùng ảnh sản phẩm**:

- **`--negative wrong-expect`**: gửi một dòng hợp lệ ngắn (`echo K77A`) + một dòng sai (`zzz`),
  `expect` không thể khớp ⇒ shell in `# shell: ?` ⇒ mọi mục `not ok`, kết luận `not_ok` — trích
  nguyên văn từ `agent/JOURNAL/k6r02/parity-product-neg-wrong-expect-20261211.log`:

```text scope-red=agent/JOURNAL/k6r02/parity-product-neg-wrong-expect-20261211.log
not ok 1 - help: byte da vao shell (co 9 dong 'shell: ?') nhung expect khong khop sau 2000 ms (^# shell: echo KHONG-BAO-GIO$)
# parity: total=28 ok=0 deferred=0 active=28 spec_total=28 extra=0 (active_da_chay=28)
# parity: not_ok=28 timeout=0 khong_co_shell=0 qemu_rc=124
# parity: KET_LUAN=not_ok (exit 3)
```

- **`--negative no-send`**: không gửi byte nào ⇒ `expect` không xuất hiện đủ số lần ⇒ kết luận
  `timeout`. Ca này **không chạy lại** ở KT-700 (đã có ca `wrong-expect` chứng minh đường phân
  loại `not ok`); muốn có log mới thì chạy cùng runner, cùng ảnh.
- **Thiếu ca "FS tắt"**: runner **không có** cờ `--negative no-fs`; ca âm "ảnh có shell nhưng
  không FS" hiện chỉ đo được bằng cách dựng ảnh `product-shell` riêng (không có ở runner này).
  Ghi thành **nợ**, không tuyên bố đã đóng (xem §7).

## §5. Giới hạn đã đo (phải đọc trước khi tuyên bố "tương đương v1")

- **Không có đĩa** ⇒ nhóm lệnh FS chưa đo được (lý do ở §3); đây là giới hạn **đường đo**, đã
  ghi nợ + đề xuất task tối thiểu.
- **SMP**: runner chạy một hart; ca SMP nhiều hart vẫn là nợ riêng (không thuộc KT-700).
- **Chỉ riscv64**: K6 chỉ riscv64 (D2-10); hai arch còn lại giữ số reserved trong `spec/abi.toml`.
- **Ảnh đo phải ghim danh tính**: dùng dòng `# build:` (P20), không dùng sha ảnh làm danh tính
  xuyên thư mục.
- **`ps`/`kill`/`jobs` trên ảnh sản phẩm** phụ thuộc procsrv/`proc_rt` của ảnh; nếu ảnh đổi cấu
  hình procsrv thì phải đo lại, không suy từ log cũ.

## §6. D2-116 / OD-K6-6 — QEMU

- Mọi boot đi qua `qemu_guard.sh` (không sửa): `qg_init` + `qg_boot` + `qg_infra`.
- Cuối mỗi lần đo có dòng `# parity: qemu_con_sot_total=… qemu_cua_script=…` (số do runner đếm,
  chỉ QEMU của chính script; không `pkill` toàn cục).
- Log ghi verdict hạ tầng `verdict=OK` trước/sau; nếu có QEMU lạ thì phép đo **không hợp lệ**
  (D2-116) — không dùng số của lượt đó để kết luận, dù TAP vẫn là nội dung log.
- Mỗi task chỉ giữ **một** phiên QEMU; boot đi tuần tự, không song song trong runner này.

## §7. Việc chưa làm

- **`--disk` + seed cho parity** (nợ KT-700): thêm cờ cho runner + `--blocks` cho
  `vifast-fsutil` + seed; đo lại để đóng nhóm lệnh FS. **Không** sửa `spec/` nếu chưa có quyết
  định của Agent 0.
- **Ca âm `no-fs`**: thêm cờ/mode cho runner (hoặc runner ảnh `product-shell` riêng).
- **SMP nhiều hart** cho parity (nợ P4 hiện có).
- **KT-84**: đóng băng `artifacts/<sha>.bin` cho ảnh đo + gắn nhãn canonical.
- **Lịch sử KT-77a**: vòng đo transcript trên ảnh `ktest-proc` (bốn trên hai mươi tám mục) đã bị
  K6R-02 đọc nhầm thành "năng lực ảnh sản phẩm"; KT-700 đính chính. Log cũ vẫn nằm trong
  `agent/JOURNAL/k6r02/` để tra cứu lịch sử, **không** phải baseline hiện hành.
