<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-710 — `product-smp`: dòng `# tlb: remote=` bị chèn tiền tố (flake hạ tầng đo)

**Trạng thái**: điều tra xong, đã `git add -A`, **chưa** commit. Nhánh `task/kt710-smp-tlb`,
worktree `/private/tmp/vifast-wt/2`, base `90b5697a`. Không chạy T2; không sửa `kernel/`, `lib/`,
`user/`, `spec/`, `agent/{QUEUE,DECISIONS,STATE}.md`; không nới ngưỡng. Số đo, lệnh và log đầy đủ:
[`agent/JOURNAL/kt710-smp-tlb.md`](../JOURNAL/kt710-smp-tlb.md) và
[`agent/JOURNAL/kt710-smp-tlb/`](../JOURNAL/kt710-smp-tlb/). Báo cáo này **không** chép số đo ra
prose; các con số nằm trong khối `scope=` dưới (trích nguyên văn log tổng hợp) và trong journal.

## Kết luận

**`T-INFRA`** — flake của phép đo, **không** phải thiếu shootdown. Dòng `# tlb:` có thật trong log
boot smp2 của lượt T2 đỏ; nó bị hart phụ (procsrv trên AP) chèn ký tự vào **đầu dòng**, nên mất
neo `^` mà runner đang dùng. Bản thân dòng bằng chứng vẫn đủ trường và cho `remote` bằng một,
`shootdowns`/`acks` dương — đường IPI TLB đã chạy và đã được ack.

Dòng `remote` bằng không trong `/tmp/t2-run14.log` là của **smp1** (một hart), không phải smp2;
smp2 chỉ có dòng `# smp: …` rồi báo thiếu dòng tlb. Trên smp2, `remote` bằng không sẽ là **chưa
arm** (lỗi thật), không phải "không có unmap chéo hart": `remote` là cờ armed, và lượt
`run /u1b-demo.elf` luôn có flush của `exec` nên `shootdowns` dương. Không lượt nào như vậy
trong mẫu lịch sử lẫn mẫu tái lập.

## Bằng chứng

Dòng bằng chứng trong log thật của lượt T2 run14 (bản sao nguyên văn ở fixture; sha trùng
artifact `smp2.log`):

```text scope=agent/JOURNAL/kt710-smp-tlb/fixtures/smp2-run14.log
 code=# tlb: remote=1 shootdowns=45 targets=45 tlb_shootdown_acks=45 timeouts=0 busy=0
```

Vùng cuối của cùng log (nguyên văn) cho thấy lời in của procsrv AP bị chẻ thành bốn mảnh và xen
vào khối bằng chứng của BSP:

```text scope=agent/JOURNAL/kt710-smp-tlb/fixtures/smp2-run14.log
# smp: u_harts=2 switch=1 u_timer=2445 preempt=27 ret=26 refuse=0 next=# proc: recv exit pid=113
43# perhart: base=0x80364e80 stride=128 bytes=23520
 code=# tlb: remote=1 shootdowns=45 targets=45 tlb_shootdown_acks=45 timeouts=0 busy=0
0
```

Lý do: `debug_put_str` ghi từng byte, không giữ khoá in; mỗi `put`/`writeln!` bị chẻ thành nhiều
`write_str`; khối in cuối sản phẩm không dùng `debug_lock_do` (chỉ ktest dùng). Với
`procsrv_on_ap`, BSP không chờ procsrv trước khi halt, nên lời in của AP là tuỳ chọn theo lịch.
Đây là gốc của flake đo, không phải gốc shootdown. Chi tiết mã ở journal §1.

Đối chứng trong cùng lượt: `smp4.log` có dòng tlb **nguyên dòng** với `remote` bằng một,
`shootdowns` và `acks` dương; `smp1.log` có các bộ đếm bằng không (đúng đường một hart).
`/tmp/t2-run14.log` cho thấy dòng `remote` bằng không nằm ngay dưới dòng `# product-smp: smp=`
của smp1:

```text scope=agent/JOURNAL/kt710-smp-tlb/t2-run14-excerpt.log
# product-smp: smp=1 u_harts=1 switch=1 refuse=0
# product-smp: tlb remote=0 shootdowns=0 acks=0 timeouts=0
# product-smp: smp=2 u_harts=2 switch=1 refuse=0
not ok 21 - smp2: thiếu dòng '# tlb: remote='
```

## Tái lập và tần suất

- **Nghỉ**: bốn mươi lượt boot hai hart tuần tự, đúng ảnh (sha trùng artifact), đúng kịch bản;
  toàn bộ `intact`, không có bộ đếm `remote` bằng không, không `split`/`absent`, không lượt nào
  có lời in procsrv AP.
- **Tải**: ba mươi lượt dưới tám tiến trình đợi CPU: không lượt nào mất neo, không `remote` bằng
  không; ba lượt có `timeouts` khác không (deadline ack bị trượt dưới tải) — hiện tượng
  **khác** run14, test vẫn đỏ đúng. Chi tiết ở journal.
- **Lịch sử máy này**: quét toàn bộ thư mục artifact `kt473c-product-smp.*`; chỉ tính các thư mục
  đúng định dạng hiện hành (smp1 có dòng tlb). Trong mẫu đó có đúng **một** smp2 bị chèn tiền tố
  — chính là lượt T2 run14; không có `remote` bằng không, không `split`/`absent`.
- Tần suất vì vậy là **hiếm** và phụ thuộc lịch hart phụ; mẫu nghỉ không tái hiện, mẫu lịch sử
  bắt đúng một lần. Artifact là bằng chứng trực tiếp của cơ chế; không tuyên bố tỉ lệ chính xác.

Tổng hợp (sinh từ `runs.tsv`, `runs-load/runs.tsv`, `history-scan.log`; không sửa tay):

```text scope=agent/JOURNAL/kt710-smp-tlb/summary.log
# KT-710 — summary (sinh từ runs/runs.tsv, runs-load/runs.tsv, history-scan.log)
KT710-idle runs=40 intact=40 prefixed=0 split=0 absent=0 remote0=0 timeouts_nonzero=0
KT710-load-hogs runs=30 intact=30 prefixed=0 split=0 absent=0 remote0=0 timeouts_nonzero=3
KT710-history current_dirs=18 prefixed=1 remote0=0 split=0 timeouts_nonzero=0
```

## Sửa tối thiểu (`test/boot/product-smp.sh`)

- Bỏ neo `^` khi đọc dòng bằng chứng tlb: `line "$log" '# tlb: remote='`. Ngưỡng **giữ nguyên**:
  vẫn đòi `timeouts` bằng không, và với `-smp` hai/bốn vẫn đòi `shootdowns` và `acks` dương;
  dòng thiếu hẳn vẫn đỏ. Đây là chữa đúng triệu chứng đã đo: tiền tố do hart khác chèn trước dòng.
- Thêm `--check-log <smp> <log>` (không QEMU, không build) để chấm lại log đã có và chạy ca âm;
  không nằm trên đường cổng, không đổi số TAP/ngưỡng của đường chạy thật.
- Ca âm chứng minh phép kiểm còn răng: log bị sửa counter thành các bộ đếm bằng không vẫn
  **đỏ**; log xoá dòng tlb vẫn **đỏ**; log smp1 thật chấm như smp2 (không shootdown) **đỏ**;
  log run-11 thật (dòng nguyên nhưng `timeouts` khác không) **đỏ**; log thật run14 (có tiền
  tố) **xanh**. Ca chèn ký tự vào giữa marker vẫn **đỏ** (fail-closed) — giới hạn còn lại,
  cần khoá in ở kernel.
- Không sửa kernel theo ràng buộc. Đề xuất nợ kernel: bọc **cả dòng** bằng chứng (cả `writeln!`,
  không chỉ `put_str`) trong `debug_lock_do`, hoặc chờ procsrv AP xong trước halt; khi đó phép đo
  tất định và không phải đọc "không neo".

## Phân loại và nợ

- **`T-INFRA`**: shootdown thật, ack thật; lỗi ở phép đo/khung dòng log do tranh chấp UART đa hart.
- **Nợ kernel**: khối in cuối sản phẩm chưa dùng `debug_lock_do`; procsrv AP in xen. Sửa test chỉ
  chữa triệu chứng đã quan sát. Nếu byte bị chèn **trong** dòng `# tlb:` (hoặc trong `# smp:`,
  `# product halt:`, các marker `# u1b:` vẫn neo `^`) thì runner vẫn đỏ.
- **Nợ test**: các phép kiểm khác vẫn neo `^`; giữ diff tối thiểu nên chưa đụng, ghi nhận cùng lớp
  rủi ro. `--check-log` là đường chẩn đoán, không thay T2 trên ứng viên tích hợp.
- **Quan sát phụ dưới tải nặng**: vài lượt có `timeouts` khác không (deadline ack bị trượt khi
  tám tiến trình đợi CPU chiếm máy). Đây là hiện tượng **khác** run14 (run14 `timeouts` bằng
  không, ack đủ); test vẫn đỏ đúng, không nới ngưỡng — ghi nợ theo dõi, không gộp vào kết luận
  KT-710.
- Không chạy T2; mọi QEMU do harness tạo, kill đúng PID (ghi ở `runs/pid-*` trong lúc chạy).
