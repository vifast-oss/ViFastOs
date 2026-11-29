# Review Lead — W8c (sau T2 84/84 @`d04f3c9f`)

Mục đích: rà các điểm rủi ro nhất của 3 task + wiring **trước khi** Agent 0 lật `DONE`. Đọc mã ở
`e2a786dc` (cùng cây mã `d04f3c9f`).

## Đã kiểm

| Điểm | Kết quả |
|---|---|
| `vm/objects.rs` — `VmObjMeta` A3 | 20 B: `u32` + **7** `u16` (`root/cap/maps/mapped_w/mapped_x/mapped_device/asid`) + **2** `u8` (`size_bits/owner`) = 20, canh 4; const-assert cả `[VmObjMeta; 256] == 5_120` chạy ở **cả** build bare-metal (không chỉ test). Không chép 6 trường của `Meta` ⇒ 3 pin `Meta == 48` không đổi. **Đúng A3/D2-264.** |
| `VmTables<MAP,FLUSH,UNT,NT>` | `NT` tham số hoá, không hard-code 96; 4 bảng + 4 bộ đếm; `VmTables::EMPTY` const (dựng được `static`). Thứ tự trường có đệm nhỏ (u8→align 4) nhưng tổng 7.400 B ≤ 12.288 như đặc tả. |
| M2 — cấm aliasing `PageTable` | `vspace.rs:332` chặn bảng thuộc VSpace khác (`Busy`); `:445` khi `owner == vs_idx` mà đích cài khác chỗ cũ hoặc thiếu tầng ⇒ `Busy` **trước** mọi ghi. Trả `ObjError::Busy` (ABI 14) có trong `PageTable.Map.errors`; không đụng `spec/`. Ca đỏ-trước `Corrupt`→`Busy` có trong `vm_engine.rs`. **Đúng.** |
| `ArchVmOps` riscv64 | `arch_vm.rs`: PTE qua physmap, `sfence.vma` qua `tlb`, `physmap` alias; 0 `unsafe` mới. Host `Ram` impl trong test (bắt buộc bởi bound `Machine<A: ArchVmOps>`), `plat-common/tests/obj.rs` chỉ +1 impl +import. |
| G1 delegation | 4 runner đọc `V2_MEASURE_LOCK_DELEGATED_BY` khớp PID chủ (hàm chỉ-đọc trong `measure-lock.sh`), env rỗng/sai ⇒ vẫn TỪ CHỐI (có ca âm trong selftest 18 ca). Cổng export `$$` đúng chỗ (sau `measure_lock_enter`, chỉ T2). T2 bước 88 log *“uỷ quyền”* xác nhận đường thật. |
| G5 | `check_abi.py` không còn `exact_errors` chép tay; kỳ vọng suy từ `abi_code()` + mã dispatch; ca âm đột biến **mã** (đổi mã lỗi, bỏ nhánh, đổi tên hàm) chứng minh răng; `SELFTEST_CASES_EXPECTED` 26→29. |
| BUILD_LINE | In sau `# conf image:` ở `main.rs` a64/x64 **trước** SMP; `run-*.sh` kiểm đúng **1** dòng theo định dạng `vbrev_parse`; T2 xanh (dirty=0, `inputs=e5bcd045`). |
| Sàn L0 | `L0_TESTS_MIN=1097` **không đổi**; KT-420b bù +2 ca (1098) — đúng luật, không hạ sàn. |
| Race bộ đếm | `step_l0_kernel` nay `--test-threads=1` (cùng lớp `4f6acb02`); T2/T1 xanh, `capalloc_tests` không tái phát. |

## Không tìm thấy lỗi mới

Không phát hiện defect nào trong phạm vi W8c. Hai điểm **có tên** (không do W8c) đã ghi ở
[`soak-aarch64-interleave-2026-11-29/`](soak-aarch64-interleave-2026-11-29/README.md) và `BLOCKED.md`
(log UART aarch64 chen byte; nợ `-cpu max`/SMAP).

## Ghi chú cho W8d (`KT-417f`)

- `VmObjMeta`/`VmTables` đã sẵn `NT` tham số ⇒ chỉ cần `type Vm` + `VM_EMPTY` cho 2 store, không sửa kiểu.
- `FOOTPRINT_PARTS` 26→30 phải thêm đúng 4 mục khớp tên bảng; `padding ≤ 8 B` giữ được nếu đặt
  `VmObjMeta` (canh 4) sau các `u8` — kiểm bằng log `footprint`.
