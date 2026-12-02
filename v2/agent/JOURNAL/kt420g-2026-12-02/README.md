# `KT-420g` (W9-0) — adapter `virtio-u` + `DmaRegion::map_from_cap` + checker R5 — 2026-12-02

Nhánh `task/kt420g` (slot 2) từ `25e9d5b1`; commit `a044737f`; **T1 PASS 789 s** (19:45:19–19:58:28 JST);
merge `1d73a57c`; Lead nối cổng `98c38da1`; **T2 PASS 84/84** (793 s, 20:03:00–20:16:11).

## `v2/user/virtio-u/` (`no_std`, `forbid(unsafe_code)`)
- `bus.rs` (361): `BarWindow` trên `MmioRegion` cài `vifast_virtio::mmio::MmioBus`; `offset = addr − bar_pa` (Transport mang
  **PA**, cửa sổ BAR là **VA**); biên/căn/tràn ⇒ `faults += 1` trả 0, **0 panic**; `write64` = 2×`write_u32` LE; `fence` SeqCst.
- `pool.rs` (300): `DmaArena` trên `DmaBuf` cài `DmaPool`; **dùng nguyên** `DmaArena::alloc/free`; `read_u8/16` **volatile**;
  `sync_for_*` kiểm dải; từ chối base 0.
- `open.rs` (316): `open(report, bar, dma)` — kiểm `bar_size/bar_base`, **4 cap cùng BAR** + `offset+length ≤ bar_size`
  (checked), `bar.len() ≥ bar_size`; token tiêu thụ **kể cả khi Err**.
- `fake.rs` (1.443 < 1.500, feature `fake`): `DeviceModel` private + `FakeBus` (common config) + `FakeDma` hoàn tất chain
  (ghi `used.elem` **trước** `used->idx`) + 3 hook `NetHook`/`BlkHook`/`GpuHook`.
- **20 ca host** (12 không fake + 8 fake, trong đó 3 ca chạy **driver THẬT** `netdev::Net`/`blkdev::Blk`/`gpudev::Gpu`,
  `dma.faults()==0`) ⇒ rig dùng được ngay cho `KT-421/422/423`.

## `DmaRegion::map_from_cap` — chặn soundness `D2-275` §3
`pub fn map_from_cap(vspace_cptr, frame_cptr, va, bytes) -> Result<(DmaRegion, u64), DmaError>`: tự gọi **`Frame.Map`**
(method 0, 3 MR `[vspace,va,R|W|U=0b1011]`) rồi **`Frame.GetAddress`** (method 2); **chỉ mint sau cả hai**; `GetAddress`
lỗi/`pa==0`/lệch căn ⇒ **rollback `Frame.Unmap`** (method 1, 2 MR) rồi `Err` (**0 token**); kiểm `va`/căn 4 KiB/căn cỡ
khung/`bytes ∈ {4K,2M,1G}`/tràn **trước** syscall; `from_frame` giữ nhưng doc-mark **nội bộ**; 6 ca host mới (đúng 2
invocation, Map lỗi 1 call, GetAddress lỗi 3 call, PA 0/lệch căn rollback, pin method/flags); `vifast-urt` **60 test**.

## Checker R5 — `v2/tools/check-user-raw-bypass.py` (333 dòng)
ĐỎ nếu 6 crate driver U-mode có `unsafe` / `peek_u64|poke_u64|read_volatile|write_volatile` / `atomic_load_*|atomic_store_*`;
bỏ comment+string; `--selftest` **17/17** (7 xanh + 10 đỏ); cây thật 16 tệp **0 vi phạm**. Lead nối `--selftest` + quét cây
vào `step_user_workspace`, xoá miễn trừ tạm, bỏ dep `vifast-rt` (panic_handler trùng) — **`v2 check` PASS 112 s**.

## Nợ trung thực
- 0 QEMU/ảnh (bằng chứng phần cứng thuộc `421c/422c/423f`).
- `from_frame` **vẫn tồn tại** (doc-mark nội bộ) và được `cfg(test)` của `virtio-u` dùng để mint token trên bộ đệm host;
  đường sản phẩm là `map_from_cap`; R5 chưa canh tên `from_frame`.
- `map_from_cap` rollback bằng `Frame.Unmap`: nếu chính `Unmap` lỗi vẫn `Err` (0 token) — chưa có ca giả lập.
