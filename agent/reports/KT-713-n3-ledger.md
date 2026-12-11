<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-713 — N3 (T31): sổ "pager giao đúng một lần" trên ảnh `product-pager`

**Trạng thái**: đã `git add -A`, **chưa** commit. Nhánh `task/kt713-n3-ledger`, worktree
`/private/tmp/vifast-wt/1`, base `bb2ed1b3`. Không chạm `spec/`, `kernel/vifast-core`, `lib/`,
`agent/{QUEUE,DECISIONS,STATE}.md`; không nới ngưỡng; không chạy T2. Nhật ký đầy đủ:
[`kt713.md`](../JOURNAL/kt713.md).

## 1. Kết luận (đề xuất — Lead/Agent 0 quyết)

- **Vế (ii) đạt trên ảnh**: mỗi `pager.fault(client, va)` được giao **đúng một** lần ở đầu nhận
  và được pager xử lý **đúng một** lần; dòng `once` có `duplicates` bằng không, `clients` bằng
  ba, `ok` bằng một. Không PANIC, không `pager fail`.
- **Vế (iii) đạt**: đột biến "phát lại Call khi Resume" trong `proc_pager.rs` làm `duplicates`
  khác không và `ok` bằng không; runner ĐỎ đúng phép kiểm `once:`. Revert sạch rồi chạy lại thì
  xanh — log của cả hai lượt đều lưu trong repo.
- **Vế (i) chỉ đạt một phần**: đỏ-cũ đo được ở **mức logic** trên mã v1 r308 (`git archive` của
  `6f6ab5b1^`, test đỏ-trước của r309 áp lên hành vi cũ trích nguyên văn) — **không** phải log
  ảnh v1. Đường giao lặp cụ thể vẫn chưa tìm ra (đúng như `docs/v1/KNOWN-ISSUES.md:12`).
- Theo luật K7, **N3 vẫn MỞ** nếu Agent 0/Lead không chấp nhận vế (i) mức logic + bằng chứng
  lịch sử. Nếu chấp nhận, N3 đóng được ở **phạm vi ảnh `product-pager`** với nợ ghi ở §7.
- **Đề xuất**: hoặc (a) chấp nhận đóng N3 ở phạm vi ảnh với vế (i) ghi rõ "đỏ-logic, chưa đo
  lại ảnh v1"; hoặc (b) giữ N3 MỞ và mở task "tìm đường giao lặp thật trên v1". Không hạ tiêu
  chí nào trong cả hai lựa chọn.

## 2. Sổ đếm — vì sao đo được ở đầu nhận

`OnceLedger` trong `kernel/vifast-kbin-riscv64/src/proc_pager.rs` là mảng cố định (trần tám ô)
theo cặp `(client, va)` cộng bộ đếm tổng; tràn sổ ⇒ fail-closed. Cách ghi:

- **Giao** (`delivery`): sau `recv` thành công, `take_last_fault` trả danh tính `(pid, FaultKind)`
  **của core**; nếu là fault `Vm` thì ghi một lần giao cho `(pid, va)`. Ngay sau đó đọc hàng gửi
  của `fault_ep` — phải rỗng, còn Call thì fail-closed (giao lặp hoặc chưa nhận).
- **Xử lý** (`processing`): chỉ tăng khi pager áp chính sách xong cho đúng fault đó — `Frame.Map`
  + `Reply`, hoặc `transition_tcb` sang `Inactive`.
- **Trùng** (`duplicates`): mỗi lần một cặp vượt mức một (giao hoặc xử lý). `ok` bằng một chỉ khi
  không tràn, không trùng, `faults` bằng `delivered` bằng `processed`, **mọi** cặp có giao một /
  xử lý một, và hàng gửi `fault_ep` rỗng lúc kết thúc.
- **Phạm vi**: chỉ `pager.fault` (`FaultKind::Vm`). Fault `Exit(14)` cũng đi `fault_ep` nhưng
  pager chỉ `drain` (không có VA, không áp chính sách) nên **không** vào sổ; nếu tính chung sẽ
  đụng khoá `(client, 0x0)` của ca đọc `NULL`. Các dòng `fault_after` sẵn có vẫn chứng minh mỗi
  tác vụ thoát có đúng một fault `Exit` được rút.
- Ảnh có **ba** cặp: A `(tcb A, 0x60000000)`, B `(tcb B, 0x60000000)`, kill `(tcb kill, 0x0)`.
  A và B cùng VA nhưng khác TCB/VSpace nên khác client — đúng khoá `(client, va)`.

## 3. Bằng chứng xanh trên ảnh (QEMU, lượt sau revert)

```text scope=agent/JOURNAL/kt713/product-fault-final/positive.log
# build: algo=kt134-v6 inputs=56e6890b164bec12 dirty=1
# pager: multi clients=2 same_pa=1 pa=0x86000000 backend_reads=1 hits=1 frames=1 maps=2 read_ok=1 shared_write=1 ok=1
# pager: once faults=3 delivered=3 processed=3 duplicates=0 clients=3 ok=1
# pager: summary faults=3 demand_mapped=2 backend_reads=1 hits=1 killed=1 live_exit=0 objects=19 caps=20
# pager: ok=1
```

```text scope=agent/JOURNAL/kt713/product-fault-final/positive.log
# pager halt: ok=1
```

Runner chấm đủ phép kiểm, gồm phép kiểm `once:` và hai ca âm không QEMU của chính nó:

```text scope=agent/JOURNAL/kt713/product-fault-final/runner.out
ok 11 - once: pager giao đúng một lần (delivered=3 processed=3 duplicates=0 clients=3)
ok 22 - âm once duplicates: duplicates=1 ⇒ checker ĐỎ đúng phép kiểm once
ok 23 - âm once delivered: delivered=F+1 ⇒ checker ĐỎ đúng phép kiểm once
# product-fault: log=agent/JOURNAL/kt713/product-fault-final/positive.log checks=23 fails=0
```

## 4. Đột biến đỏ — vế (iii)

Đột biến tạm trong nhánh demand: sau `Reply` bình thường, pager `inject_fault` **lại** đúng Call
đó (phát lại lúc Resume), `recv` lại, ghi sổ giao qua đúng hàm `take_delivered_fault`, rồi
`Reply` **không** áp chính sách — mô phỏng server phát lại Call khi Resume. Hai client demand
cùng VA mỗi cặp bị giao hai lần, nên sổ once báo trùng; các bất biến khác (`multi`, `summary`)
vẫn xanh vì đột biến không đổi `hits`/`backend_reads` — đúng mục tiêu "chỉ sổ once bắt được".
QEMU ghi:

```text scope-red=agent/JOURNAL/kt713/mutation-red/red-positive.log
# pager: once faults=3 delivered=5 processed=3 duplicates=2 clients=3 ok=0
# pager: once detail overflow=0 queue_after=0
# pager fail: bat bien 'pager giao dung mot lan' khong dat (xem '# pager: once')
```

Bản chấm lại **không QEMU** trên chính log đột biến (`--check-only`) — checker ĐỎ đúng phép kiểm:

```text scope-red=agent/JOURNAL/kt713/mutation-red/red-checker.out
not ok 11 - once: thiếu dòng '# pager: once … duplicates=0 … ok=1'
# product-fault: check-only log=agent/JOURNAL/kt713/mutation-red/red-positive.log checks=19 fails=5
```

Sau đột biến: `grep` dấu đột biến không còn, `git diff` chỉ còn ba tệp chủ đích; lượt QEMU thứ
ba (mục §3) xanh lại — đúng yêu cầu revert sạch rồi chạy lại.

## 5. Vế (i) — đỏ-cũ, đo được ở mức logic

Đã giải nén `git archive '6f6ab5b1^'` (r308, trước r309/T31) ra `/tmp/kt713-old`, **không sửa
repo**. Trong thư mục tạm, thêm test đỏ-trước của r309
(`pager2_third_delivery_is_flagged_not_relabelled`) áp lên hành vi cũ **nguyên văn** trích từ
`crates/vifast-root/src/main.rs:383-395`: lần đầu `First`, mọi lần còn lại `Evict`. Chạy
`cargo +1.100.0 test -p vifast-abi --lib … --offline`:

```text scope-red=agent/JOURNAL/kt713/old-v1-red/red-old-test.log
test kt713_red_before_v1::pager2_third_delivery_is_flagged_not_relabelled ... FAILED
  left: Evict
 right: Dup
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 16 filtered out; finished in 0.00s
EXIT=101
```

Đổi hàm mô hình sang bảng của r309 (vẫn trong thư mục tạm) thì test xanh — chứng minh test có
răng, không phải test giả:

```text scope=agent/JOURNAL/kt713/old-v1-red/fixed-green-test.log
test kt713_red_before_v1::pager2_third_delivery_is_flagged_not_relabelled ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 16 filtered out; finished in 0.00s
EXIT=0
```

**Giới hạn phải nói rõ**: đây là **đỏ mức logic** (hành vi cũ không thoả bất biến "lần thứ ba là
`Dup`"), **không** phải log ảnh v1 và **không** chứng minh đường giao lặp cụ thể. Chưa đo lại
được trên ảnh v1 trong ngân sách ba phiên QEMU; không bịa.

## 6. Kiểm tĩnh

- `cargo fmt --all` (workspace kernel) sạch; `cargo check -p vifast-kbin-riscv64 --target
  riscv64gc-unknown-none-elf --features product-pager` xanh, không cảnh báo mới.
- `cargo clippy` đúng tổ hợp cổng cho `product-pager` với `-D warnings`: xanh (một `#[allow]` có
  lý do cho `run_until_end`; build lại release cho ảnh **giống từng byte** nên log QEMU vẫn đúng
  cây staged — xem nhật ký).
- `bash -n test/boot/product-fault.sh` xanh.
- `tools/verify-numbers.py` (luật một) xanh (biên bản cuối của task).
- Không chạy T2 (đúng ràng buộc); QEMU đúng ba phiên, chỉ PID do script của task này tạo.

## 7. Hạn chế và nợ

- **Phạm vi client hẹp hơn tiêu chí gốc**: ảnh có **hai** client demand (A, B) + **một** client
  kill, không phải rig **bốn** client mức kernel (`ktest_vfs*` đã xoá ở `KT-422c`). "Server" là
  pager của kernel (`D2-321`), không phải `pager_server.elf` U-mode.
- **Vế (i) chưa đúng chữ luật K7** (đỏ trên ảnh v1) — xem §5; đây là điều kiện quyết định N3
  đóng hay còn MỞ.
- Fault `Exit(14)` không nằm trong sổ once (có lý do ở §2); nếu Agent 0 muốn sổ phủ cả đường
  thoát thì cần khoá `(client, loại)` riêng, không gộp vào `(client, va)`.
- Giữ nguyên ngưỡng, không thêm `#[ignore]`, không sửa `spec/`, `kernel/vifast-core`, `lib/`,
  `agent/{QUEUE,DECISIONS,STATE}.md`.
