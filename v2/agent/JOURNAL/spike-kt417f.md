# Spike `KT-417f` (W8d) — sẵn sàng chờ duyệt

Nhánh **`spike/kt417f`** @ `c6fd9f0b` (worktree `/private/tmp/vifast-wt/1`, slot 1). **Chưa hợp nhất
`main`** vì `W8d` còn `BLOCKED` chờ Agent 0 lật `W8c` DONE; nội dung đã được `D2-264` duyệt nên
được phép chuẩn bị trước.

## Số đo (đo thật)

| Đại lượng | Cũ | **Mới** | Trần |
|---|---:|---:|---|
| `VmTables<64,16,4,256>` (Static) | — | **7.400 B** | ≤ 12.288 (M3) |
| `VmTables<256,32,16,1024>` (General) | — | **29.064 B** | ≤ 32 KiB (trần mới chốt) |
| `Machine<StaticStore,TestObserver>` | 172.424 | **179.824 B** | ≤ 184.832 — headroom 5.008 |
| `Machine<UntypedStore,NoopObserver>` | 592.632 | **621.696 B** | ≤ 640 KiB (trần mới chốt) |
| `FOOTPRINT_PARTS` | 26 | **30** | `padding` 1 B, `scalars` 311, `sum+…==total` |

Bảng phân bố 4 dòng VM: `vm_mappings[64]`=1.024, `vm_flushes[16]`=256, `vm_untypeds[4]`=992,
`vm_obj_meta[256]`=5.128 (5.120 A3 + **8 B bốn bộ đếm** — cố ý, có assert `− 5120 == 8`).

## Trạng thái cổng

- **T0**: 149 test `vifast-core` + 10 `vifast-ktest` xanh (1 test-thread); check/clippy 3 target; fmt
  sạch; `v2 t0` PASS; `v2 check` EXIT=0.
- **T1** `gate --dev` trên nhánh: **PASS** `85/69/16/0` (684 s).
- **T2** `gate --fast` trên nhánh (chạy trong worktree, target dir trong cây):
  **84/84 bước, 1 đỏ = `ca âm git-guard song song (R5)`** — lỗi **môi trường lồng worktree**
  (`git worktree add` từ trong worktree: `failed to read .git/worktrees/kt85neg…/commondir`), không
  liên quan mã; bước này xanh khi T2 chạy ở cây chính (bằng chứng W8c). Bước **product-all riscv64
  (G1) PASS** 38,2 s (pin `parts=30 sum=179824` đúng), wake dep-info PASS (target dir trong cây),
  hardening PASS. Lượt T2 đầu (target dir ngoài cây) đỏ 2 bước do `E_DEPINFO_OUTSIDE` +
  `vifast-fsutil` — **lỗi thiết lập đo, không phải mã**; đã chạy lại đúng cách (1 lượt, để phân loại).
- ⇒ Khi `W8d` mở: merge `c6fd9f0b` → **T2 trên main** (bắt buộc, bằng chứng của main).

## Cần Agent 0 xác nhận (3 điểm)

1. **Pin byte thứ 3** `tls_tests.rs` (ngoài 2 pin DoD): đại số có dấu với mốc cũ `188.872` + `VmTables`
   ở **cả hai vế**; trần `196.608` không nới (headroom 6.784). Giữ hay yêu cầu cách khác?
2. **Trần General mới chốt tường minh**: `GENERAL_VM_BUDGET = 32 KiB` (đo 29.064),
   `GENERAL_MODEL_BUDGET = 640 KiB` (đo 621.696) — trước đó **không có** trần General (chỉ derived);
   nếu Agent 0 muốn số khác chỉ đổi 2 hằng, không ảnh hưởng mã.
3. **8 B bộ đếm nằm trong dòng `vm_obj_meta`** (để 4 dòng phủ trọn khối `vm`, `padding` 1 B) thay vì
   đẩy vào `scalars` (sẽ phải sửa pin sim `kt60_core_parity`) — chấp nhận?

## Ghi chú

- 0 chạm `spec/`, `vm/**`, `soak-*`, `v2/bin/**`, `QUEUE/DECISIONS/STATE`, `docs/`.
- Flake **tiền tồn tại** (quan sát 1 lần khi chạy song song): `kt408_ring_trace_32_b` /
  `kt408c_trace_t_ns_tang_that` đỏ `6≠3` do cùng ghi ring toàn cục; `--test-threads=1` (cách cổng
  chạy) xanh 100 %; không do KT-417f (0 chạm `trace.rs`).

## Review Lead (trước khi chờ merge)

- `KernelStore::Vm` **lan đúng** qua `HeapBacking::Vm` → `SimHeapStore<B>::Vm = B::Vm` →
  `TestHeapBacking::Vm`: mọi store cũ (sim/heap) đều có `VM_EMPTY`, không store nào bị bỏ quên
  (biên dịch chứng minh — thiếu impl là đỏ).
- `Machine<S,O>` thêm đúng **một** trường `vm: S::Vm` (sau `n_objects`, trước `caps`), khởi tạo
  trong `with_observer` và **đặt lại trong `init_zeroed`** — đúng vì `VmTables::EMPTY` có
  `next_id`/`next_asid` khác 0 (zero `.bss` không đủ). `Copy`/`Debug` giữ được nhờ bound
  `S::Vm: Copy + Debug`.
- Pin thứ 3 ở `tls_tests.rs` là **đại số có dấu** đúng nghĩa: cộng `+7.400` vào **cả hai vế** của
  cùng mốc `PIN_CU`; trần `196.608` và headroom được khai lại minh bạch (6.784), **không** nới.
- 4 dòng VM trong `Footprint` phủ trọn `size_of::<VmTables>()` (có assert `− 5120 == 8`), `padding`
  vẫn 1 B — bảng phân bố tự kiểm, không thể "trôi" mà test vẫn xanh.
- Không thấy dấu hiệu nới ngưỡng: mọi chỗ đổi là pin **theo số đo mới**, các trần cũ giữ nguyên.

Kết luận: sẵn sàng merge khi `W8d` mở; việc còn lại là **T2 trên main** (bắt buộc) + cập nhật pin
nếu T2 đo khác (không kỳ vọng).
