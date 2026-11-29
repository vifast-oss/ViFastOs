# Brief thi công `W8d` — `KT-417f` (chuẩn bị, chưa mở)

Task còn `BLOCKED` (chờ Agent 0 lật `W8c` DONE). Brief này chỉ để lượt sau chạy nhanh, **không** thay
đổi mã. Nguồn: `KE-HOACH-KIEN-TRUC.md` dòng 183 + `D2-264` (2).

## Phạm vi (2 h, 0 chạm `spec/`)

1. `type Vm` + `const VM_EMPTY` cho **hai** store trong `v2/kernel/vifast-core/src/store.rs`:
   - `StaticStore`: `VmTables<64, 16, 4, 256>` (Mission).
   - `UntypedStore`: `VmTables<256, 32, 16, 1024>` (General).
   - Thêm `const` assert kiểu **M3** (tổng byte `UntypedStore::Vm` ≤ trần đã chốt; `StaticStore::Vm`
     ≤ 12_288 B thu hồi từ `Cap` 32 B).
2. `FOOTPRINT_PARTS` 26 → **30** (`footprint.rs:32`), thêm 4 phần bảng VM (`mappings/flushes/untypeds/
   obj_meta`), giữ `padding ≤ 8 B`; **0 sửa** 3 pin `Meta == 48 B`.
3. **Tái neo 2 pin byte, KHÔNG nới trần**:
   - `footprint.rs:335` — `total ≤ 184_832` **kèm** điều kiện `VmTables ≤ 12_288` (giữ `Cap == 32 B`).
   - `kt408_tests.rs:105` — `size_of::<Machine<StaticStore, TestObserver>>()` về **số đo mới**
     (hiện `172_424`; sau khi thêm `Vm` phải đo lại, cập nhật đúng số, không nới trần).
   - **10 vị trí runner** đang pin cỡ cũ → cỡ mới: `v2/test/boot/lib/budget-common.sh`,
     `v2/test/boot/ktest.sh`, `run-aarch64.sh`, `run-x86_64.sh` (grep `172424`/`172.424`/`184832`/
     `196608`/`VM tables` để lấy đủ danh sách thực tế).
4. T2 PASS (bắt buộc — chạm layout/pin).

## Bản đồ tệp (đã đọc ở `6a0711da`)

| Tệp | Vai trò |
|---|---|
| `v2/kernel/vifast-core/src/vm/objects.rs` | `VmTables<MAP,FLUSH,UNT,NT>` + `VM_EMPTY`? (`VmTables::EMPTY` có sẵn), `VmObjMeta` 20 B, `Cap`/`Mapping`/`Flush` |
| `v2/kernel/vifast-core/src/vm/mod.rs:535` | `pub struct Machine<A: ArchVmOps>` — **chưa** mang `S: KernelStore`; KT-417f là bước đưa `Vm` vào store, chưa gộp hết (g/h làm) |
| `v2/kernel/vifast-core/src/machine.rs:79` | `pub struct Machine<S: KernelStore = StaticStore, O: CoreObserver = TestObserver>` — nơi pin `172_424` |
| `v2/kernel/vifast-core/src/store.rs:168,271,422` | `KernelStore` trait + `StaticStore`/`UntypedStore` |
| `v2/kernel/vifast-core/src/footprint.rs:32,335` | `FOOTPRINT_PARTS`, pin trần |
| `v2/kernel/vifast-core/src/kt408_tests.rs:105` | pin `172_424` |
| `v2/test/boot/…` | pin cỡ trong log/runner (grep khi làm) |

## Rủi ro đã biết

- `Machine<A>` (VM) và `Machine<S,O>` (kernel-store) **vẫn là hai kiểu**; KT-417f chỉ đưa `Vm` vào
  store, **không** gộp — tránh hiểu nhầm là gộp luôn (g/h).
- `UntypedStore::Vm = VmTables<256,32,16,1024>`: `VmObjMeta` 20 B × 1024 = 20.480 B + `VmObjHead`
  6 trường × 1024; cần const-assert M3 và kiểm `UntypedStore` không vượt trần General đã chốt.
- 10 vị trí runner pin cỡ: phải đổi **đúng số đo mới**, không nới ngưỡng; nếu số mới vượt
  `184_832`/`196_608` ⇒ dừng, báo Agent 0 (đó là tín hiệu thiết kế sai, không phải sửa ngưỡng).
- Giữ `Cap == 32 B`, `Meta == 48 B` (3 pin), `padding ≤ 8 B`.

## Câu hỏi mở (chỉ Agent 0)

1. Trần của `UntypedStore::Vm` (General) có giữ đúng số trong `D2-264` không? Nếu đo vượt, có được
   tăng `MAX_*` của General (không phải trần `KERNEL_STATIC_BUDGET`) không?
2. 10 vị trí runner: chấp nhận đổi số pin theo số đo mới (kèm log chứng minh) — đúng ý `D2-264`?
