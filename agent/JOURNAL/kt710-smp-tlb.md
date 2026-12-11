<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-710 — `product-smp`: boot `-smp 2` mất dòng `# tlb: remote=` (T2 run14)

Trạng thái: **điều tra xong, đã `git add -A`, KHÔNG commit**. Nhánh `task/kt710-smp-tlb`,
worktree `/private/tmp/vifast-wt/2`, base `90b5697a` (`[KT-708] Hợp nhất: N1/N7 re-evidence`),
HEAD = base. Không sửa `kernel/`, `lib/`, `user/`, `spec/`, `agent/{QUEUE,DECISIONS,STATE}.md`;
chỉ sửa `test/boot/product-smp.sh` (bỏ neo `^` cho dòng `# tlb:` + thêm `--check-log`) và ghi
`agent/JOURNAL/kt710-smp-tlb/`, `agent/reports/KT-710-smp-tlb.md`. Không chạy T2.

Mọi log nằm ở [`agent/JOURNAL/kt710-smp-tlb/`](kt710-smp-tlb/): `runs/` (bốn mươi lượt nghỉ),
`runs-load/` (lượt dưới tải), `fixtures/` (log thật run14 + ba biến thể ca âm), `history-scan.log`,
`check-log-cases.log`, `check-idle-40.log`, `t2-run14-excerpt.log`, `artifact-baseline.log`.

## 0. Kết luận trước

- **`T-INFRA`**, không phải `T-KERNEL`: đường shootdown chạy đúng và có ack; dòng bằng chứng
  **có thật** nhưng bị hart phụ chèn ký tự vào đầu dòng nên mất neo `^`.
- Artifact `kt473c-product-smp.62164/smp2.log` (đúng lượt T2 run14) có dòng 189:

  ```text
   code=# tlb: remote=1 shootdowns=45 targets=45 tlb_shootdown_acks=45 timeouts=0 busy=0
  ```

  tức `remote=1`, `shootdowns=45`, `acks=45` — không hề thiếu shootdown.
- Dòng `# tlb: remote=0 shootdowns=0 acks=0 timeouts=0` ở `/tmp/t2-run14.log:6534` là của
  **smp1** (một hart), không phải smp2. smp2 ở `t2-run14.log` chỉ có `# product-smp: smp=2 …`
  (dòng 6544) rồi `not ok 21` (6548); không có dòng tlb nào ở đầu dòng.
- `remote` là cờ **đã arm** (`tlb::flush_evidence().armed`), không phải "đã có shootdown".
  Với `-smp 2`, `# smp: boot … online=0x3` in trước, rồi `arm_remote(online_count() > 1)` ⇒
  `remote=1`. Nếu vì lý do nào đó `remote=0` trên smp2 thì đó là **chưa arm** (lỗi thật), và
  `shootdowns=0` sẽ làm phép kiểm hiện tại đỏ; không có lượt nào như vậy trong mẫu.
- Ảnh tái lập **đúng byte** với ảnh của lượt T2: `image-positive` (artifact) và ảnh cây chính
  cùng sha256 `b1e5c25220d44c0c4c2af57b9d1cac73e2488a9ffd2af0efa20fd9802f439b57`;
  dòng build `algo=kt134-v6 inputs=b749dd93095618b1 dirty=0`.

## 1. Đọc mã (chỉ đọc) — vì sao dòng bị chèn

- BSP in khối bằng chứng cuối trong `kernel/vifast-kbin-riscv64/src/proc_rt.rs:1344-1357`
  (`# preempt`, `# smp`, `# perhart`, `# tlb`) rồi `# product halt`; procsrv trên hart phụ in
  `# proc: recv exit pid=… code=…` bằng **nhiều** lời gọi `put` liên tiếp
  (`user/programs/procsrv.rs:130-134`: literal + `put_u64(pid)` + literal + `put_u64(code)` +
  newline).
- `put` đi qua syscall `DebugPutStr` → `vifast_plat_riscv64::lib::debug_put_str`
  (`kernel/vifast-plat-riscv64/src/lib.rs:868-872`) ghi **từng byte** vào THR 16550, **không**
  giữ khoá in. `PlatformWriter` cũng gọi đúng `put_str` (`kernel/vifast-plat-common/src/lib.rs:243-249`),
  và mỗi `writeln!` bị chẻ thành nhiều `write_str` (literal/số).
- Đã có `debug_lock_do` (`kernel/vifast-plat-riscv64/src/lib.rs:764-777`) nhưng chỉ dùng ở
  ktest (`ktest_smp.rs:94`, `ktest_tlb.rs:181`) và `ipi.rs:247`; khối in sản phẩm cuối **không**
  dùng. Vì vậy hai hart có thể chèn byte của nhau giữa các `write_str`.
- `kernel/vifast-plat-riscv64/src/tlb.rs`: `flush_evidence()` trả `armed` (khoảng dòng 680),
  `flush_arch()` chỉ flush cục bộ khi chưa arm (khoảng 691), `shootdown_broadcast()` mới post
  IPI + chờ ack (khoảng 709); `TimedOut` được đếm vào `timeouts` và vẫn an toàn theo chú thích
  (mọi đường vào U-mode đều `sfence` toàn bộ trước `sret`).
- Với `procsrv_on_ap`, BSP **không chờ** procsrv trước khi halt (`proc_rt.rs:1361-1363`:
  `if procsrv_on_ap { break; }`), nên lời in của AP là tuỳ chọn theo lịch — đây là gốc của
  flake đo, không phải gốc shootdown.

## 2. Artifact T2 run14 — dòng có thật, chỉ mất neo

`nl -ba` vùng cuối `smp2.log` (nguyên văn, `cat -v`):

```text
186  # preempt: u_timer=2445 preempt_u_count=27 switch=1 ret=26 refuse=0
187  # smp: u_harts=2 switch=1 u_timer=2445 preempt=27 ret=26 refuse=0 next=# proc: recv exit pid=113
188  43# perhart: base=0x80364e80 stride=128 bytes=23520
189   code=# tlb: remote=1 shootdowns=45 targets=45 tlb_shootdown_acks=45 timeouts=0 busy=0
190  0
191  # product halt: shell_exit=0 fault_seen=0 events=1 ps_replies=0 ps_n=0 kill_suspend=0 proc_up=1 rx_windows=5949 rx_irqs=1 rx_bytes=18 rx_late=0 ring_used=0 ring_head=1 ring_tail=1 ring_ok=1
```

Lời in của procsrv (`# proc: recv exit pid=43 code=0`) bị chẻ thành bốn mảnh
`# proc: recv exit pid=` / `43` / ` code=` / `0`, mỗi mảnh rơi vào một chỗ khác của khối BSP:
`187` (sau `next=`), `188` (đầu dòng), `189` (đầu dòng, ngay trước `# tlb:`), `190` (một mình).
Vì vậy `grep -E '^# tlb: remote='` không thấy, còn `grep -E '# tlb: remote='` thấy đúng dòng
có `remote=1 shootdowns=45 acks=45`. Cùng lượt, `smp4.log` dòng 189 **nguyên dòng**
`# tlb: remote=1 shootdowns=45 targets=135 tlb_shootdown_acks=135 timeouts=0 busy=0`, và
`smp1.log` dòng 186 `remote=0 shootdowns=0 acks=0` (đúng đường một hart). Đây là đối chứng
trong cùng một lượt: cùng ảnh, cùng kernel, chỉ khác thời điểm lịch của hart phụ.

`/tmp/t2-run14.log` (nguyên văn):

```text
6532  # product-smp: smp=1 u_harts=1 switch=1 refuse=0
6534  # product-smp: tlb remote=0 shootdowns=0 acks=0 timeouts=0
...
6544  # product-smp: smp=2 u_harts=2 switch=1 refuse=0
6548  not ok 21 - smp2: thiếu dòng '# tlb: remote='
...
6560  # product-smp: tlb remote=1 shootdowns=45 acks=135 timeouts=0
```

Dòng `remote=0` ở 6534 nằm **dưới** `smp=1` (6532), không phải smp2.

## 3. Tái lập

- **Ảnh**: dùng lại đúng ảnh của lượt T2 (sha như §0), không build lại; ELF `u1b-demo.elf`
  `33120` byte; fsutil của cây chính. Kịch bản y hệt `product-smp.sh`: QEMU
  `-machine virt,aia=none,aclint=on -cpu rv64 -m 128M -smp 2`, chờ `shell>`, gõ
  `run /u1b-demo.elf`, chờ `# product halt:`.
- **Nghỉ (runs/)**: bốn mươi lượt, tuần tự một QEMU. Kết quả: toàn bộ `intact`; không lượt nào
  `prefixed`/`split`/`absent`/`remote=0`; không lượt nào có `# proc: recv exit` (AP không kịp in
  trước halt). Thời lượng mỗi boot `20-30 s`.
- **Tải (runs-load/)**: ba mươi lượt dưới tám tiến trình đợi CPU (mỗi boot ~65–68 s): `intact=30`, `prefixed=0`,
  `split=0`, `absent=0`, không lượt nào `remote=0`; **ba** lượt có `timeouts` khác không
  (`run-11` 1, `run-26` 3, `run-28` 1) — hiện tượng deadline ack dưới tải, khác run14; xem
  quan sát phụ.
- **Quan sát phụ dưới tải**: ba lượt (`runs-load/run-11.log` timeouts=1/acks=44, `run-26.log`
  timeouts=3/acks=42, `run-28.log` timeouts=1/acks=44) có dòng tlb **nguyên dòng** nhưng một
  số shootdown hết deadline 20 ms dưới tải. Đây là hiện tượng **khác** run14 (run14 có
  `timeouts=0`, `acks=45`); `--check-log` cho log run-11 ĐỎ ở `timeouts=1 ≠ 0`, tức phép kiểm
  vẫn có răng. Không nới ngưỡng; ghi nợ theo dõi.
- **Lịch sử máy này** (`history-scan.log`): hai mươi thư mục `kt473c-product-smp.*`; mười tám
  thư mục đúng định dạng hiện hành (smp1 có `# tlb: remote=`); trong mười tám đó, **một** smp2
  bị `prefixed` (chính `kt473c-product-smp.62164` của run14), **không** thư mục nào
  `remote=0`/`split`/`absent`; smp4 cả mười tám đều `intact`. Hai thư mục còn lại là bản cũ
  PANIC trước KT-473, không tính.
- **Tần suất**: lịch sử `1/18` thư mục (mỗi thư mục có một boot smp2 + một smp4) ≈ `1/36` boot
  trong mẫu tiện lợi; tại chỗ nghỉ `0/40`; dưới tải `0/30` prefixed (ba lượt timeout khác loại). Không đủ mẫu để nói tỉ lệ
  chính xác; đủ để nói "hiếm, phụ thuộc lịch hart phụ", và artifact chứng minh cơ chế.

## 4. Sửa tối thiểu trong `test/boot/product-smp.sh`

1. **Bỏ neo `^`** khi đọc dòng bằng chứng (dòng `tlb_line=...`):
   `line "$log" '# tlb: remote='`. Ngưỡng **giữ nguyên**: vẫn đòi `timeouts=0`, và với `-smp 2/4`
   vẫn đòi `shootdowns>0` + `acks>0`; dòng thiếu hẳn vẫn đỏ.
2. Thêm `--check-log <smp> <log>` (không QEMU, không build) để chấm lại log đã có và chạy ca
   âm; không nằm trên đường cổng. Không đổi số TAP/ngưỡng của đường chạy thật.
3. Không sửa kernel (ràng buộc). Đề xuất nợ: bọc **cả dòng** bằng chứng (cả `writeln!`, không
   chỉ `put_str`) trong `debug_lock_do` ở khối cuối `proc_rt.rs`, hoặc chờ procsrv AP xong trước
   khi halt — khi đó phép đo tất định và không cần đọc "không neo".

Ca âm (chạy bằng `--check-log`, log ở `check-log-cases.log`):

| log | kỳ vọng | kết quả |
|---|---|---|
| `fixtures/smp2-run14.log` (log thật run14, dòng bị chèn tiền tố) | xanh | `checks=12 fails=0` |
| `fixtures/smp2-unarmed.log` (sửa counter thành `remote=0 shootdowns=0`) | đỏ | `not ok … shootdowns=0 acks=0 (mong > 0)` |
| `fixtures/smp2-missing.log` (xoá dòng tlb) | đỏ | `not ok … thiếu dòng '# tlb: remote='` |
| `fixtures/smp2-split.log` (chèn `ZZ` vào giữa marker) | đỏ (fail-closed) | `not ok … thiếu dòng` |
| `smp1.log` thật | xanh | `remote=0 acks=0`, 10/10 |
| `smp4.log` thật | xanh | `remote=1 shootdowns=45 acks=135`, 12/12 |

Ba ca đầu chứng minh phép kiểm còn răng: nó **không** nhận log thiếu bằng chứng hoặc
`shootdowns=0`. Ca `split` là giới hạn còn lại: nếu hart phụ chèn ngay **giữa** marker
`# tlb:`/`remote=`, bản sửa vẫn đỏ (fail-closed) — nợ kernel lock ở trên.

## 5. Kiểm

- `bash -n test/boot/product-smp.sh` → OK.
- `--check-log` trên bốn mươi log nghỉ → `pass=40 fail=0` (`check-idle-40.log`).
- Chạy thật lại runner (không build, `--negative none`) sau khi sửa → PASS `checks=34 fails=0` (smp1/2/4; `live-check.out`, log ở `live-check/`).
- `python3.12 tools/verify-numbers.py --root . --law 1` → `ok=1 fail=0` (log `verify-law1.log`: 81 tài liệu kiểm, 0 lỗi trước đó).
- Không chạy T2; không `pkill` QEMU; mọi QEMU do `repro-smp2.sh` tạo, PID ghi ở `runs/pid-*`
  (đã xoá sau mỗi lượt) và kill đúng PID.

## 6. Nợ / giới hạn

- **Gốc flake**: khối in cuối sản phẩm không dùng `debug_lock_do`; AP procsrv in xen. Sửa test
  chỉ chữa **triệu chứng đã quan sát** (tiền tố trước dòng). Nếu byte bị chèn **trong** dòng
  `# tlb:` hoặc trong các dòng khác (`# smp:`, `# product halt:`, `# u1b:`) thì runner vẫn đỏ;
  cần task kernel riêng (bọc `writeln!` bằng khoá in hoặc đồng bộ với procsrv AP trước halt).
- Các phép kiểm khác vẫn neo `^` (`# smp: u_harts=`, `# product halt:`…): cùng lớp rủi ro, chưa
  đụng để giữ diff tối thiểu; ghi thành nợ.
- `--check-log` là đường chẩn đoán, không thay T2; T2 vẫn phải chạy trên ứng viên tích hợp.
- Tần suất dưới tải chỉ là mẫu nhỏ; không tuyên bố tỉ lệ chính xác.
