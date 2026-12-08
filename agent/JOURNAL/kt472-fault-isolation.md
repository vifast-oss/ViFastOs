# `KT-472` — Cách ly lỗi U-mode thật + Demand Paging (`D2-321` Tường #3)

Nhánh **`task/kt472-gd5`**, worktree `/private/tmp/vifast-wt/2`, base `main @ 6f08d1f1`. 0 chạm
`spec/`, 0 đổi ABI, 0 dependency mới, 0 `unsafe` mới, 0 nới ngưỡng.

## 1. Vấn đề (đo được, không suy đoán)

`plat-riscv64/src/user/trap.rs` kết thúc mọi fault U-mode bằng
`report_u_fault(…)` → `PANIC: u-mode fault …` + `DebugHalt(1)`: **một app lỗi giết cả OS**. Đường
`Machine::inject_fault` → `fault_ep` (đã có trong core từ `KT-26`) **chưa từng** được nối vào trap
của đường sản phẩm.

## 2. Thay đổi

| Tệp | Nội dung |
|---|---|
| `kernel/vifast-plat-riscv64/src/user/trap.rs` | Khi runtime **đã cài chính sách fault** (`pager_faults()`): **mọi** fault U-mode (VM **và** `UserException`) giữ trapframe (`sepc` = instruction lỗi) + `Stop::Fault` → runtime `Machine::inject_fault` → `fault_ep`. **Không** PANIC. Ảnh **không** cài chính sách giữ nguyên chính sách fatal của ảnh test (runner `ktest.sh` không bị nới). |
| `kernel/vifast-plat-riscv64/src/pager_fault.rs` | `to_core(kind, vspace_obj)`: ánh xạ **tường minh** `FaultKind` ABI (`vspace` = nhãn ASID) → `FaultKind` của core (`vspace: ObjId`) — thêm biến thể mà quên ánh xạ thì **không biên dịch**. |
| `kernel/vifast-plat-riscv64/src/user.rs` | `write_frame_page(pa, data)` (một nguồn với `load::write_page`); `user_run::tcb_state_name` → `pub` (một nguồn tên trạng thái). |
| `kernel/vifast-kbin-riscv64/src/proc_pager.rs` (mới) | Pager **của kernel**: (a) demand page fault → `Untyped.Retype(Frame)` + ghi mẫu + `Frame.Map(R\|W\|U\|NX)` vào **đúng** VSpace của tác vụ lỗi + `Reply`; (b) va ngoài cửa sổ (`NULL`) → `transition_tcb → Inactive` **đúng** TCB lỗi. Runtime ảnh `product-pager`: 3 tác vụ U-mode/boot (demand, kill, live) + evidence + `halt(0)`. |
| `kernel/vifast-kbin-riscv64/init/pager_{demand,kill,live}_user.rs` (mới) + `build.rs` | Ba chương trình U-mode thật (chỉ shim ABI): chạm VA chưa map / đọc `NULL` / chạy sống sót sau ca kill. |
| `kernel/vifast-kbin-riscv64/Cargo.toml`, `src/main.rs` | Feature `product-pager = ["user"]` + dispatch `rust_main` (loại trừ nhau với `product-shell`; ảnh không feature giữ nguyên byte). |
| `test/boot/product-fault.sh` (mới) | Runner QEMU: build ảnh `product-pager`, **một** boot, chấm 14 phép kiểm (gồm **0 PANIC**), ca âm `--negative panic` chèn một dòng `PANIC` vào bản sao log ⇒ checker **phải** đỏ đúng lý do. |

## 3. Đỏ-trước (cùng ảnh, cùng app — chỉ thiếu chính sách fault)

`/tmp/kt472-t0/red-before.log` (cùng cây, `user::set_pager_faults(true)` bị comment):

```text
# pager: image=product pager=1 demand_va=0x60000000 magic=0x344b473537324444 apps=3 max_turns=32
# pager app: demand touch va=0x60000000
# u-mode fault: scause=0xd stval=0x60000000 sepc=0x400000d4 from_u=1 kernel_addr=0 recover=0 faultkind=Vm{vspace=0, va=0x60000000, access=Read, reason=NotMapped}
PANIC: u-mode fault scause=0xd stval=0x60000000 sepc=0x400000d4 sstatus=0x8000000200006000 from_u=1
# regs ra=0x4000002c sp=0x400fffe0 gp=0x0 tp=0x0
```

⇒ **app đọc VA chưa map làm kernel PANIC**, không có `# pager: ok=1`.

## 4. Xanh-sau (`bash test/boot/product-fault.sh`, log `positive.log`)

```text
# pager: armed=1 route=core set_pager_faults=1
# pager app: demand touch va=0x60000000
# pager: fault kind=Vm va=0x60000000 asid=0 access=Read reason=NotMapped sepc=0x400000d4
# u-mode fault route: to=core policy=pager faultkind=some sepc=0x400000d4
# pager: demand map name=demand va=0x60000000 pa=0x86000000 flags=rw_user sepc_fault=0x400000d4 sepc_resume=0x400000d4 same=1 reply=ok
# pager app: demand resumed exact instr ok
# pager: demand_fault_resumed=1 va=0x60000000 access=Read reason=NotMapped maps=1 exit=0
# pager app: kill read null
# u-mode fault: scause=0xd stval=0x0 sepc=0x40000062 from_u=1 kernel_addr=0 recover=0 faultkind=Vm{vspace=0, va=0x0, access=Read, reason=NotMapped}
# pager: kill name=kill pid=14 va=0x0 state=Inactive kernel_alive=1
# pager: fault_killed=1 va=0x0 pid=14 state=Inactive killed=1
# pager app: live survives after kill
# pager: live exit=0 fault_after=1
# pager: summary faults=2 demand_mapped=1 killed=1 live_exit=0 objects=17 caps=18
# pager: ok=1
# pager halt: ok=1
```

Runner: `checks=14 fails=0`; ca âm `--negative panic`: `ok 1 - âm PANIC: chèn dòng PANIC ⇒ checker ĐỎ đúng lý do (có răng)`.

## 5. T0

- `cargo test -p vifast-core`: **294 passed, 0 failed**.
- `cargo test -p vifast-sim`: xem `agent/reports/` của Lead (chạy T0 trong worktree, log
  `/tmp/kt472-t0/`).
- `./bin/vifast check`: xem log `/tmp/kt472-t0/check.log` (chốt 52/52).
- `tools/mutants.py --lint`: `mutants=41 feature=40 declarations=60 covered=60 leftover=0 suites=17 problems=0`.
- `tools/check-api-boundary.py --ratchet`: `dep_edges=0 driver_files=0 kernel_service_files=2 stale=0` (XANH).
- `tools/check-user-raw-bypass.py`: `85 tệp, 0 vi phạm`.
- `product-fault.sh`: 14/14 + ca âm PANIC.
- Đo độc lập: `product-shell` (ảnh **có sẵn**, không phải của task này) chạy `clippy … -D warnings`
  trên target cũng ra **12 lỗi cũ** (unused `PteFacts`, dead-code `enter_loaded`, …) — bộ feature
  sản phẩm **không** nằm trong lượt clippy của `check` (kbin/plat bị `--exclude`; plat target chỉ
  `--lib` không feature), nên ảnh mới **không thêm** nợ lint nào.

## 6. Rủi ro / việc Lead chạy sau hợp nhất

1. **T2 `gate --fast`** (bắt buộc): thay đổi chạm page table/quyền truy cập + boot/ảnh ⇒ cần T2.
   Đánh giá rủi ro thấp: `set_pager_faults(true)` **chỉ** có trong runtime mới ⇒ mọi ảnh/test cũ
   đi đúng nhánh cũ từng byte; feature `product-pager` không nằm trong ảnh nào khác.
2. **Tích hợp `product-general`** (`vishell`/`fs_qemu` chạy tiếp): pager hiện là runtime **riêng**
   (3 tác vụ U-mode, không shell) để T0 rẻ và không đụng 6/6 khe `Untyped` của `product-all`. Nối
   `proc_pager::service_fault` vào `proc_rt` cho `product-general` là việc của đợt sau (cần thêm
   khe `Untyped`/TCB cho pager — chạm `MAX_UNTYPEDS`).
3. **Fault `UserException` (không phải VM)**: đã đi cùng đường route (khi armed) ⇒ pager kết liễu
   tác vụ lỗi. Chưa có app U-mode cố tình tạo `illegal instruction` trong ảnh này (chỉ VM fault
   được phủ bằng ca thật); thêm ca đó là mở rộng rẻ.
4. **Nhãn `vspace`**: `classify_u_fault` bản **không-ktest** truyền nhãn `0` (không có PTE walk);
   pager lấy **ObjId VSpace** từ cap của tác vụ (`cap_obj`) nên fault kind gửi core vẫn đúng danh
   tính. Dòng evidence in `asid=0` — số **đo** từ bản phân loại hiện hành, không phải hằng giả.
5. **Không** sửa `agent/QUEUE.md`/`DECISIONS.md`/`spec/`; commit bị hook chặn vì thiếu
   `VIFAST_ROLE` (đúng luật) ⇒ Lead commit + push.
