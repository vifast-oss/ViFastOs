# K6R-04 / KT-696 — khôi phục `test-persist` bảy pha (tiêu chí C8 của K6)

Trạng thái: **DONE phần runner + đo QEMU** trên nhánh `task/k6r04-persist7` (base `9f1e2296`),
đã `git add -A`, **không** commit. C8 **đo được PASS trên nhánh này**; **không** tuyên bố K6 ĐẠT
(các tiêu chí khác còn nợ).

## 1. Thay đổi

- `test/boot/persist-umode.sh`:
  - thêm chế độ `--phases 7` (tám boot QEMU trên **một** ảnh đĩa, bảy pha ghi/sửa + một boot đọc
    lại toàn bộ + ca âm);
  - thêm `verify_phases` dùng **cùng** bộ kiểm cho đường chạy thật và `--red-selftest` (D2-269);
  - `--red-selftest` thêm 12 ca đột biến cho bộ bằng chứng bảy pha (**0 QEMU, 0 build**);
  - giữ **nguyên** đường mặc định: 2 boot / 9 TAP; không đổi `READY_DS`/`TIMEOUT_DS`/`SMP`;
  - `boot()` ghi thêm PID QEMU vào `BOOT_PIDS` (chỉ để tổng kết 8 tiến trình khác nhau).
- Không sửa `spec/`, `kernel/`, `lib/`, `agent/QUEUE|DECISIONS|STATE`,
  `bin/lib/steps_check.sh`; không thêm/bớt worktree.
- Đã nối `--phases 7` vào bước cổng T2 (id 100, `bin/lib/gate.sh`) (ngoài phạm vi task): chạy qua cổng T2 id 100 (`KT-698`).

## 2. Thiết kế bảy pha (ghi ở boot này, đọc ở boot **sau**)

| Pha | Boot ghi | Hành vi | Boot đọc lại |
|---|---|---|---|
| 1 | `b1` | tạo `/p1.txt` = `alpha-one` | `b2` |
| 2 | `b2` | tạo `/p2.txt` = `bravo-two` | `b3` |
| 3 | `b3` | ghi mở rộng `/p1.txt` = `alpha-one-append-two` | `b4` |
| 4 | `b4` | `truncate /p2.txt 5` rồi `sync` | `b5` |
| 5 | `b5` | tạo `/p3.txt` = `delta-three` | `b6` |
| 6 | `b6` | `mv /p3.txt /p3-renamed.txt` rồi `sync` | `b7` |
| 7 | `b7` | `rm /p2.txt` rồi tạo lại cùng tên = `echo-four` | `b8` |
| — | `b8` | đọc lại toàn bộ trạng thái cuối + ca âm `/p4-never.txt` | — |

Mỗi boot còn chạy `fsck` **trong khách**; sau mỗi boot runner chạy `vifast-fsutil get` (so từng
byte) + `fsck` trên **chính ảnh đĩa** (độc lập kernel). Vì boot đọc là **tiến trình QEMU mới** trên
cùng file ảnh, payload chỉ có thể đến từ byte trên đĩa.

Bảy pha in 63 dòng `ok` (6 cho boot 1 + 8 × 6 cho boot 2..7 + 8 cho boot 8 + 1 tổng kết); hằng
`PHASES_TAP_WANT=63` chốt số này, lệch là đỏ.

## 3. Lệnh chạy và kết quả

```text
$ bash test/boot/persist-umode.sh --phases 7
...
# persist-umode --phases 7: checks=63 fails=0 boots=8 pids=8 distinct=8
exit=0            (wall 35,206 s)
```

```text
$ bash test/boot/persist-umode.sh          # mặc định, sau thay đổi
...
# persist-umode: checks=9 fails=0
exit=0            (wall 33,859 s)
```

```text
$ bash test/boot/persist-umode.sh --red-selftest
...
# persist-umode --red-selftest: 30 kiểm, 0 lỗi
exit=0
```

Log: `agent/JOURNAL/k6r04-persist7.log` (TAP đầy đủ), `k6r04-persist7-default.log`,
`k6r04-persist7-red-selftest.log`; log thô tám boot + host trong `agent/JOURNAL/k6r04-persist7/`
(xem `README.md` ở đó).

## 4. Trích bằng chứng (dòng cụ thể)

- Pha 1 ghi: `agent/JOURNAL/k6r04-persist7/b1.log:151`
  (`# shell: write /p1.txt bytes=9 sync=ok`); pha 2 đọc lại: `b2.log:152`
  (`# shell: cat ok bytes=9 first=alpha-on`).
- Pha 2 ghi: `b2.log:154`; pha 3 đọc: `b3.log:152`; pha 3 ghi mở rộng: `b3.log:157`
  (`bytes=20`) và đọc ngay trong boot: `b3.log:160`.
- Pha 4 truncate: `b4.log:157` (`truncate path=/p2.txt size=5`) + `b4.log:159` (`sync ok`);
  pha 5 đọc 5 byte: `b5.log:155` (`cat ok bytes=5 first=bravo`).
- Pha 5 ghi `/p3.txt`: `b5.log:157`; pha 6 đọc: `b6.log:158`; rename: `b6.log:160`; tên cũ vắng
  trong khách: `b6.log:164` (`fs loi code=5`).
- Pha 7 xoá + tạo lại: `b7.log:160` (`rm path=/p2.txt ok`), `b7.log:162`
  (`write /p2.txt bytes=9 sync=ok`); boot 8 đọc `echo-four`: `b8.log:155`.
- Boot 8 ca âm: `b8.log:160` (`fs loi code=5` cho `/p4-never.txt`).
- Host (độc lập kernel), sau boot 6: `b6.host:3` (`p3-renamed` `delta-three` `match=1`),
  `b6.host:4` (`/p3.txt` `absent=1 err=NotFound`), `b6.host:5` (`fsck clean=1`).
- Host sau boot 8: `b8.host:1` … `b8.host:3` (ba tệp `match=1`), `b8.host:4` (`/p3.txt` vắng),
  `b8.host:5` (`/p4-never.txt` vắng), `b8.host:6` (`fsck clean=1`).
- Tổng kết tám PID khác nhau: `agent/JOURNAL/k6r04-persist7/summary.txt:1`
  (`phases=7 boots=8 pids=8 pids_distinct=8`).
- TAP cuối: `agent/JOURNAL/k6r04-persist7/kt696-persist7.tap` dòng cuối `1..63`.

## 5. Ca âm / `--red-selftest` (0 QEMU)

Bộ bằng chứng "tốt" bảy pha dựng tay được **chấp nhận**; 12 đột biến đều bị **từ chối đúng lý do
có tên**:

- thiếu log một boot (`thieu_log_b3`), thiếu host của boot 1 (`thieu_host_b1`);
- host `fsck` lỗi (`host_fsck_loi_b4`);
- đọc sai trong khách (`doc_sai_b5`), `get` sai/thiếu (`get_sai_b5`), thiếu dòng `cat`
  (`cat_thieu_b6`);
- rename thấy tên cũ (`rename_get_sai_b6`), mất dữ liệu cũ (`mat_du_lieu_cu_b7`), thiếu dòng
  thao tác (`action_thieu_b2`);
- PANIC (`panic_b4`), ca âm bị "có" (`negative_co_mat_b8`), PID trùng (`summary_pid_trung`).

## 6. Giới hạn — không claim quá bằng chứng

- Shell sản phẩm **không** có thao tác append ở API FS (`write` ghi từ offset 0 rồi truncate). Pha 3
  là **ghi mở rộng** (tiền tố cũ nằm trong nội dung mới), không phải `O_APPEND`.
- Bảy pha phủ **vòng đời** (a)-(g) của task; **không** tái lập pha double-indirect của `KT-75`:
  shell U-mode chỉ nhận dòng ≤ `MAX_LINE=64` và `write` luôn ghi từ offset 0. C5 vẫn là bằng chứng
  riêng (host test + nợ phép đo QEMU L2), không gộp vào C8 này.
- Ca âm (g) là "**chưa từng ghi** thì vắng" sau tám boot; **không** phải ca "ghi nhưng không
  `sync`" — ca cắt điện giữa lúc ghi là `--crash` riêng, không đổi trong task này.
- `SMP=1` như đường mặc định; không thêm ca SMP/ngắt (nợ P4 của `k6-persist.md` vẫn mở).
- Chưa nối vào T1/T2; chưa chạy `gate --fast` (task này chỉ thêm runner + đo).
- Chưa sửa `agent/JOURNAL/K6-EVIDENCE-CURRENT.md` dòng C8 (ngoài phạm vi); đề nghị Lead cập nhật
  sau khi duyệt nhánh. **Không** tuyên bố K6 ĐẠT.
- Không còn tiến trình QEMU nào sau khi chạy (đã kiểm).
