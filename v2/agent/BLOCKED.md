# BLOCKED — ViFastOs v2

Người ghi: **Agent 2** dòng OS (Agent 0 đồng bộ bảng phán quyết khi ban hành `D2-*`). Mỗi mục: task, lý do, chặn bởi ai/cái gì, cần gì để mở.
Quy tắc 2.5: kẹt **hai lần** cùng một ý ⇒ ghi vào đây, **đổi nhánh**, không thử lần ba.

> **Cập nhật 2026-12-02 05:35 JST — RECON `KT-420e`: CHẶN CỨNG 4/4 khe Untyped; ước 5,0–5,5 h (vượt 2×); 5 câu cần chốt**
>
> Brief: [`JOURNAL/pre-recon-w8h-wj/recon-kt420e-2026-12-02.md`](JOURNAL/pre-recon-w8h-wj/recon-kt420e-2026-12-02.md).
> - **Chặn cứng mới**: `Machine` chỉ có **4 khe Untyped gốc** và ảnh sản phẩm riscv64 **đã dùng 4/4**
>   (`obj.rs` U0+U1, `core_bridge.rs`, `proc_rt.rs` U2); khe 5 ⇒ `vm_untyped_init` trả `false`.
>   `pci_ecam` = `add_boot_frame` ⇒ **0 B** ✅; `pci_mmio` = Untyped ⇒ cần khe 5 ⇒ **+~260 B** + tái neo 4 tệp pin;
>   `ram_untyped` **không thể** là con (giới hạn 4 KiB) ⇒ cần khe 6 hoặc đổi thành boot Frame 2 MiB.
> - **Ước LOC**: ≈1.300–1.600 dòng ⇒ **5,0–5,5 h, vượt ~2×** ngân sách 2,5 h. Cắt ≤ 2,5 h: **chỉ rv** cấp cap thật;
>   `pci_mmio` = boot Frame 2 MiB (hoặc nới `UNT` **gộp `419b`**); probe là chương trình boot (0 ảnh ktest mới);
>   GetAddress 1 dương + 1 âm; pcidrv 6 ca host. Phần a64/x64 ⇒ **`KT-420f` 1–1,5 h**.
> - **5 câu**: (1) khe Untyped cho `pci_mmio` (a nới 4→5 gộp `419b` / b boot Frame / c additive ~80 LOC);
>   (2) `ram_untyped` (boot Frame / cap `U2` / nới 6); (3) 5 cap vào ô nào + tiến trình nào + ai đăng ký `vifast-pcidrv`;
>   (4) `Frame.GetAddress` `RangeError` → chiếu `NotSupported` hay thêm vào spec; có cho PA Frame RAM?
>   (5) duyệt cắt 2,5 h + tách `KT-420f`, hay nới 420e lên 4–5 h.
>
> **Cập nhật 2026-12-02 05:28 JST — RECON `KT-419b` làm mới: khả thi nhưng sát 3 h; 5 câu ABI cần chốt**
>
> Brief: [`JOURNAL/pre-recon-w8h-wj/recon-kt419b-2026-12-02.md`](JOURNAL/pre-recon-w8h-wj/recon-kt419b-2026-12-02.md).
> - **Dấu chân**: `+816 B` ⇒ `Machine 180.928`, `PARTS 31→32`, `scalars` **giữ 311**, dư 3.904 B; **8 tệp pin**
>   phải tái neo cùng commit (gồm selftest `budget-common` "180.111 bị từ chối" → **180.927**).
> - **~26 tệp, 1.200–1.400 LOC** ⇒ **3 h sát**; `single_revoke.rs` chỉ còn **43 dòng R1** ⇒ thân teardown **bắt buộc**
>   ở `core_io.rs`; nếu cần tách **`KT-419b2`** (G5 4 chữ ký + 2 mutant, 0,75 h, 0 chạm `spec`/`vifast-core`).
> - **6 móc revoke/teardown** đã chỉ đích danh (`revoke_vm_tree`, `revoke_one_with_vm`, `revoke_cap_with_vm`,
>   `vm_free_frame`, `vm_reset_untyped`, `check_objmem`/`check_ios`).
> - **5 câu ABI**: (1) `params`/`returns` 4 chữ ký; (2) không có IOMMU ⇒ `NotSupported 18` (fail-closed) hay `Ok`;
>   (3) 1 `IOSpace` ↔ 1 BDF hay nhiều; (4) `domain` core cấp hay trả qua ABI; (5) cho tái neo 8 tệp pin trong commit
>   `[KT-419b]` và xác nhận thứ tự `419e` → `419b` (vì `419e` cũng sửa `ktest.sh`).
>
> **Cập nhật 2026-12-02 05:20 JST — RECON W9 + `KT-424`: 3 rủi ro P0 cần Agent 0 quyết TRƯỚC khi mở W9**
>
> Brief: [`JOURNAL/pre-recon-w8h-wj/recon-w9-424.md`](JOURNAL/pre-recon-w8h-wj/recon-w9-424.md). Tóm:
> 1. **`KT-423f` bị ước thấp (P0)**: đích `grep "vifast-virtio" v2/kernel/*/Cargo.toml = 0` **không thể** đạt bằng 8 tệp
>    ratchet — `v2/kernel` còn **54 tệp/233 dòng/19 module** dùng `vifast_virtio::` (~35 tệp không khớp mẫu ratchet),
>    wire thật ~**2,2k LOC** không feature-gate ⇒ cần tách `*_wire.rs` (tiền lệ `iommu_wire.rs`) ⇒ **6–8 h, không 2,5 h**.
>    Đề xuất: (a) tách **`KT-423i`** (wire `vifast-virtio` → `vifast-plat-common`, 3 h) chạy **trước** `423f`, hoặc
>    (b) nâng `423f` lên 6–8 h, hoặc (c) thu hẹp `grep = 0` còn `vifast-{plat,kbin}-*`.
> 2. **"0 chạm `v2/kernel/`" vs DoD "QEMU thật"**: 6 task (`421b/422/423/423c/423g/423b`) muốn vào ảnh phải sửa
>    `kbin-*/build.rs` + `ktest.sh` + `expected.txt` + `budget*.sh` ⇒ chồng 4 tệp, QEMU **1 làn**.
>    Cần chốt: nới "0 chạm kernel" hoặc hạ DoD xuống "host test + nối ở cutover".
> 3. **`KT-424` vượt trần 3 h** (ViShell greenfield + U1b ≈ **2.600–4.000 LOC, 6–8 h**) ⇒ đề xuất tách
>    `KT-424` (audit + dọn `EP_*`, 3 h) / `KT-424b` (ViShell, 3 h) / `KT-424c` (PoC std U1b, 3 h).
> 4. **Chủ `vifast-core/Cargo.toml` + `entropy.rs`**: `KT-423d` phải bỏ `vifast-virtio::{rng,rngdev}` khỏi core thì
>    `423f` mới xanh — cần giao dứt điểm và **cấm** `423f` sửa `vifast-core`.
>
> **Lịch thực tế (đo lại)**: đường găng W8j ~11 h + W9 ~24–30 h + `KT-424` 6–8 h ⇒ chốt **khoảng T6–T7
> (2026-12-05/06)**, không phải "20–24 h" như `D2-271` §2.
>
> **Cập nhật 2026-12-02 04:55 JST / 2026-12-01 19:55 UTC (`D2-273`)**: **ĐÓNG MỤC CHẶN `KT-419` (02:35 JST) — DUYỆT PA (a) TÁCH `KT-419e` (1,5 h, 0 `spec/`), CHỐT VÔ ĐIỀU KIỆN W8h-1 (`KT-420d` & `KT-419` `DONE`, T2 PASS `84/84` `@cf6c24ed` `816 s` `7de2fd3`) & MỞ `3 READY` (`KT-420c` đang chạy, tiếp `KT-419c` ∥ `KT-419e`) — 0 MỤC BLOCKED KỸ THUẬT HAY CHỜ DUYỆT!**
> - **Xác nhận `KT-417l` heavy PASS 100 % (`c54a7fb`)**: `L1-medium` 40k `165 s`, **`mutants --all` `36/36 KILLED`** (`survived=0 wrong-reason=0 stale=0`), **`Miri` `7530 s dirty=0`**.
> - **Phán quyết `KT-419` gạch (4) MMIO `UART0` U-mode (02:35 JST)**: **CHỌN PA (a) — tách `KT-419e` (1,5 h, `READY`, 0 chạm `spec/`, 0 chạm `vifast-core`, 0 chạm `v2/user/Cargo.{toml,lock}`)**: `suite-irq`/`ktest-irq` `rv` + `v2/user/programs/irq_mmio.rs` (`#![forbid(unsafe_code)]`, `--cfg rt_alloc`) kiểm Device Untyped `UART0_BASE` → `Untyped.Retype(Frame)` → `Frame.Map device=true` → `MmioRegion::read_u8(5)` (`LSR & 0x60 != 0`) + ca âm `DEVICE+EXEC ⇒ WxViolation (4)` + `objdump-no-privileged.sh` + `expected.txt`/`ktest.sh` + `selftest.sh` PASS. Bác bỏ (b), (c), (d). **`KT-420e` phụ thuộc `KT-419e`**; `KT-419c` chỉ phụ thuộc `KT-419` ⇒ **`KT-419c` ∥ `KT-419e` chạy song song 0 % chồng tệp** (triệt tiêu hoàn toàn 1,5 h phát sinh!).
> - **Thẩm định độc lập trên `cf6c24e`/`7de2fd3` & CHỐT VÔ ĐIỀU KIỆN `KT-420d` + `KT-419` = `DONE`** (**T2 cuối PASS `84/84 failed=0` `@cf6c24ed`, `816 s`, `04:33:15–04:46:50 JST`**):
>   - **`KT-420d`** (`4cbe520f` → `057260c` → `cf6c24e` → T2 `7de2fd3`): vá F1 soundness (xoá `MmioAccess`/`VolatileBus` `pub`, backend `pub(crate)`, `DmaBuf::new` đòi token `DmaRegion` `!Copy`/`!Clone`), F3 nối cổng (`steps_check` `cargo test -p vifast-urt`, `product-riscv64` `pv_need heap src=frame frames=2` + quét ELF thật `u1a.elf` `insns=2783 privileged=0`, `red-selftest` 21/21); kiểm độc lập **`vifast-urt` 43/43 PASS**, `objdump --selftest` PASS, T1 `792 s`.
>   - **`KT-419`** (`5a9420da` → `a43c268` → T2 `7de2fd3`): vá đủ 4 lỗi `review-w8h1` (`GetLine(0/1024) → RangeError`, hook-before-commit nguyên tử + rollback, Q5 in `ObjId` thật, `Delete/Revoke` finalise handler, pin `scalars=311 padding=1`), `mut-irq-no-ack` KILLED `14,6 s`; kiểm độc lập **`vifast-core` 209/209 PASS**, **`Machine = 180.112 B`** (`PARTS=31`, `irqs=288`, headroom `4.720 B` dưới `184.832 B`), `check_abi` **31/31**, `check_reserved` **5/5**, `spec/abi.toml` chỉ `IrqControl`/`IrqHandler` trừ `GetMsi`, T1 `685 s`.
> - **Tổng chương trình Đại tu tại [`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md)**: **73 task ≤ 3 h** (**53/73 `DONE` = 72,6 %** — Chặng 0 **9/9**, Chặng 1 **12/12**, Chặng 2 **28/28**, Chặng 3 **4/24** + **3 `READY`** [`KT-420c` đang chạy, `KT-419c`, `KT-419e`] + **17 `BLOCKED`** thuần DAG; tổng kho: **415 task = 395 DONE + 3 READY + 17 BLOCKED**).
>
> Toàn bộ mục lịch sử vòng 1 → vòng 25 nằm nguyên văn tại
> [`archive/BLOCKED-chu-ky-1.md`](archive/BLOCKED-chu-ky-1.md) — **đọc-only**.

## 1. Mục BLOCKED kỹ thuật đang mở

**Không có chặn thiết kế hoặc chặn chờ duyệt** (toàn bộ 17 task `BLOCKED` trong `QUEUE.md` chỉ chờ phụ thuộc DAG: `KT-419b`, `KT-419d`, `KT-420e`, `KT-421`, `KT-421b`, `KT-421c`, `KT-422`, `KT-422b`, `KT-422c`, `KT-423`, `KT-423c`, `KT-423d`, `KT-423f`, `KT-423b`, `KT-423g`, `KT-423h`, `KT-424`).

## 1b. Bảng phán quyết chính thức Agent 0 `D2-269`..`D2-273` (2026-12-01 — đóng 23/23 câu hỏi)

| Nhóm | Câu hỏi / Nút chặn từ Lead | Phán quyết chính thức Agent 0 (`D2-269`..`D2-273`) | Task áp dụng |
|---|---|---|---|
| **W8h-1 `KT-419` (`D2-273`)** | Thiếu gạch (4) DoD MMIO `UART0_BASE` + U-mode `LSR` + `DEVICE+EXEC ⇒ WxViolation` (ảnh `ktest` không có `user`) | **CHỌN PA (a) — tách `KT-419e` (1,5 h, `READY`, 0 `spec/`, 0 `vifast-core`, 0 `v2/user/Cargo.{toml,lock}`)**: `suite-irq`/`ktest-irq` `rv` + `v2/user/programs/irq_mmio.rs` (`#![forbid(unsafe_code)]`, `--cfg rt_alloc`) thử Device Untyped `UART0_BASE` → `Frame.Map device=true` → `MmioRegion::read_u8(5)` (`LSR`) + ca âm `DEVICE+EXEC ⇒ WxViolation (4)` + `objdump` 0 lệnh đặc quyền. **`KT-420e` phụ thuộc `KT-419e`**; `KT-419c` chỉ phụ thuộc `KT-419` ⇒ **`KT-419c` ∥ `KT-419e` chạy song song 0 % chồng tệp** (triệt tiêu 100 % 1,5 h phát sinh)! | **`KT-419e` ∥ `KT-419c`** |
| **W9 Q1 / P0 (`D2-271`)** | Driver U-mode không có đường nhận thiết bị (`boot_caps` 3 trường, `Attach(bdf)` không khám phá BDF) | **CHỌN PA (a) — mở `KT-420e` (2,5 h, trước W9)**: nâng `spec/abi.toml` **`boot_abi 2→3`** (8×`u16` = 16 B: giữ `self_tcb`/`self_cspace`/`ns_ep` + thêm `self_vspace`, `ram_untyped`, `irq_ctrl`, `pci_ecam` [`add_boot_frame` 2 MiB], `pci_mmio` [Device `Untyped` vì BAR x64 `0xFE00_0000..0xFEBD_1000` trải ~12 MiB]; app thường nhận `0xFFFF` theo nguyên lý đặc quyền tối thiểu) + gỡ `unsupported` **`Frame.GetAddress`** (method `2`, trả PA của `Frame` mình sở hữu — 0 địa chỉ cứng trong U-mode) + dựng **`v2/user/pcidrv/`** (`#![forbid(unsafe_code)]`, dùng `vifast-virtio::pcibus`). Bác bỏ (b) & (c) để **`KT-423b/g/h` giữ cứng 0 dòng `v2/kernel/`**. | **`KT-420e`** |
| **W9 Tách & Song song (`D2-271`)** | 4 task W9 ước 9–20 h vượt trần 3 h; tách & thứ tự chạy? | **Tách chuẩn 4 task → 13 task ≤ 2,5 h** (+ `KT-420e` = 14 task, ròng +10 task): **song song 2–3 slot** các crate `v2/user/<srv>/` thuần (`KT-421`/`422`/`423`/`423c`/`423d`/`423b` → `421b`/`422b`/`423g`), còn **3 bước cutover kernel chạy TUẦN TỰ nghiêm ngặt** (`KT-421c` → `KT-422c` → `KT-423f` → `KT-423h`). Rút lịch đồng hồ W9 từ ~36 h xuống ~20–24 h mà 0 xung đột merge! | **`KT-421..423h`** |
| **W9 Q2+Q5 (`D2-271`)** | Hai lỗi số học `stale` trong DoD W9 | **Sửa đúng theo thứ tự tuần tự** (Lead hạ `b1.1-ratchet.toml` sau mỗi merge cutover): `KT-421c` trên nhánh **`stale = 11`** (3 `dep_edges` + 8 `driver_files` → sau merge `0 / 15 / stale=0`); `KT-422c` **`stale = 5`** (`0 / 10 / stale=0`); **`KT-423f` `stale = 8`** (đính chính `recon-w9`: vì chạy sau `KT-421c` nên `dep_edges` đã = 0 sẵn! Xoá 8 tệp + chuyển `{loop_svc.rs, mem_svc.rs}` sang `kernel_service_files=2` → sau merge `driver_files=0, kernel_service_files=2, stale=0`). | **`KT-421c`, `KT-422c`, `KT-423f`** |
| **W9 Q3 (`D2-271`)** | `kernel_service_files` chưa có trong `b1.1-ratchet.toml` & `check-api-boundary.py` | **DUYỆT**: Lead thêm trước khoá rỗng `kernel_service_files = []` vào `b1.1-ratchet.toml` + mở rộng `check-api-boundary.py` (`RATCHET_KEYS`/`load_ratchet`/`check_ratchet`/`MINI_BASELINE_HEAD`/selftest — ràng buộc `kernel_service_files ⊆ {loop_svc.rs, mem_svc.rs}` và `found_files ⊆ driver_files ∪ kernel_service_files`) trong 1 commit hạ tầng sạch ngay trước khi mở `KT-423f`. | **Lead prep → `KT-423f`** |
| **W9 Q4 & Bonus IOMMU (`D2-271`)** | Quyền sở hữu tệp dùng chung & tránh xung đột `vifast-virtio` giữa `KT-419d` với `KT-423f` | (1) **3 tệp Lead sở hữu duy nhất lúc merge**: `v2/user/Cargo.{toml,lock}`, `v2/test/baseline/b1.1-ratchet.toml` (nhánh song song `diff = 0 dòng`). (2) **Nhóm tệp cutover** (`Cargo.toml` plat/kbin, `proc_abi.rs`, `check-boot-abi.py`, `expected.txt`, `product-riscv64.sh`) do **đúng 1 nhánh cutover tuần tự** (`KT-421c`/`422c`/`423f`) sửa. (3) **Chốt trước W8i**: đặt codec `virtio-iommu` thuần (~180 LOC, `#![forbid(unsafe_code)]`) của `KT-419d` ở **`v2/kernel/vifast-plat-common/src/iommu_wire.rs`** (không khớp `virtio_*` B1.1, không cần dep `vifast-virtio`) để `KT-423f` đạt nghiêm ngặt `grep -rn "vifast-virtio" v2/kernel/*/Cargo.toml = 0`! | **`KT-419d`, `KT-421c..423f`** |
| **W8g (`D2-270`)** | Bảng object 256/256 kín ở `ktest-user` (pager+FPU thiếu ~26 slot) & vá `revoke_with_vm` theo loại | **CHỌN LỐI (4) — tách `ktest-pager` (`suite-pager`, 9 TAP `1..9`) khỏi `ktest-user` (29 TAP `1..29`)** (tiền lệ `KT-66` `ktest-proc` & `KT-411b`, giữ 2 `[[bin]]`, 0 đổi `MAX_OBJECTS=256`/pin `179.824 B`/`id_reuse`, giữ 100 % `29+9=38` TAP + mọi regex `# pager:`/`# fpu:`). **Bác bỏ Lối (1)** (phá `ObjId` đơn điệu/parity L1), **Lối (2)** (vi phạm `AGENTS.md` §4.4 `MAX_OBJECTS`, vỡ `footprint.rs:209` `Option<u8>` & Bẫy C `VS_NONE=255` & ăn mất headroom `IrqTable`/`IoTable`), và **Lối (3)** (giảm phủ §4.3). **Duyệt** vá `revoke_with_vm` theo loại + `expected.txt`/`ktest.sh` (kiểm `selftest.sh` xanh) cùng commit `[KT-417k]`. | **`KT-417k`** (DONE) |
| **W8g (`D2-269`)** | Chuyển 5 tệp ktest `rv` (9 điểm `aobj::machine()`) sang `KT-417k` (`87→0`, 3,5–4 h) & lịch heavy | **DUYỆT** gộp vào `KT-417k` + 2 luật T0-review (`lifecycle.rs:54` giữ `NotSupported` cho VM, `Machine::revoke` giữ nguyên) + gộp heavy sang `KT-417l`. | **`KT-417k` → `KT-417l`** (DONE) |
| **419 Q1..Q5 (`D2-269`)** | `IrqControl` nguồn `add_kernel_object`, `IrqHandler` chỉ từ `GetLine`, tách `KT-419` → `KT-419c`, chạm manifest cùng commit | Đã hoàn thành `KT-419` (trừ gạch 4b tách `KT-419e` theo `D2-273`). | **`KT-419` (DONE) → `KT-419c`/`KT-419e`** |
| **419b Q1..Q5 (`D2-269`)** | `IoTable` trong `Machine` (~816 B, `VmObjMeta == 20 B`), 4 chữ ký F6 `errors`, `Attach` BDF `u16`, `Flush` `iova?/len?`, tách `KT-419b` → `KT-419d` (`ktest-iommu` + negative boot `a64`/`x64`, 0 đổi `TAP_TESTS=50`, codec tại `plat-common/src/iommu_wire.rs` theo `D2-271`) | Đã đóng 5/5 câu hỏi RECON; giữ nguyên. | **`KT-419b` → `KT-419d`** |
| **420c Q1..Q5 (`D2-269`)** | `DmaBuf` 4 rào chắn + F1 `DmaRegion`, `Tcb.Exec` `rv` thật (`a64`/`x64`=18), `exec_at()` ở `KT-420c` (`exec(path)` → `KT-422b`), thêm `errors 4/9/10`, PA (a) `heap_bytes=8192` + tách `KT-420c` & `KT-420d` | `KT-420d` đã **DONE**; `KT-420c` **`READY`**! | **`KT-420d` (DONE) & `KT-420c` (`READY`)** |

## 2. Nợ kiến trúc còn lại (đều đã gán task có chủ ≤ 3 h trong `D2-259`..`D2-273`)

| Nợ | Trạng thái hiện tại | Task sở hữu (`D2-271`..`D2-273`) |
|---|---|---|
| Nền tảng Driver U-mode phần còn lại (`a64` GIC SPI + `x64` IOAPIC + `GetMsi`, MMIO `UART0` U-mode `ktest-irq`, `IOSpace`/`Frame.{MapIo,UnmapIo}` + `iommu_wire.rs` + ca âm #2 3 arch) | `KT-419` (`rv` PLIC + `IrqTable` + `mut-irq-no-ack` + Q5) **DONE**; **`KT-419c` ∥ `KT-419e` đã mở `READY`** (0 % chồng tệp)! | **`KT-419c` ∥ `KT-419e` (`READY`) → `KT-419b` → `KT-419d`** |
| `Tcb.Exec(elf_frame)` + `boot_abi 2→3`/`Frame.GetAddress`/`v2/user/pcidrv/` | `KT-420d` (`MmioRegion`/`DmaBuf`/`DmaRegion` + `PageSource` Frame thật) **DONE**; **`KT-420c` `READY`** (khoá `spec/abi.toml` với `KT-419c`!) | **`KT-420c` (`READY`) → `KT-420e` → W9** |
| Đẩy sạch 21 tệp driver ra User Space (`driver_files 23→15→10→2→0` + `kernel_service_files=2` + `nvmesrv` 0 dòng kernel) | Đã tách chuẩn 13 task ≤ 2,5 h ở `D2-271`; Ratchet `B1.1` giữ cứng; `exec(path)` gắn vào `KT-422b` (`fssrv`) | **`KT-421..423h` (song song crate U-mode, tuần tự 3 cutover) → `KT-424`** |
| Tranh chấp BKL 4 hart (`KT-415`: 0 % → 39,6 % → 93,5 %) + `HartSched::next` (`store.rs:373-380`, `ObjId > 256` General) | **Ngưỡng S3 đã kích hoạt**; tham số hoá `PerHartState`/`HartSched` + khoá Per-Hart + `HartTier2` + `ipc_fastpath` `F1` | **Hậu `KT-424` (#1 `S3`/`F1`)** |
| Nhánh chết `cfg!(feature="product-net")` ở `riscv64/build.rs:206` (`KT-404c`) | Giữ nguyên có chủ đích — biến mất hoàn toàn khi `KT-421c` gỡ `net_svc`/`proc_net` | **`KT-421c`** |

*(Toàn bộ nợ Chặng 0, Chặng 1, **100 % Chặng 2 [28/28 `DONE` — 1 Cây Cap/MDB duy nhất `KT-417..417l`, 7/7 đích B7 = 0, heavy PASS `L1-medium` 40k + `mutants 36/36` + `Miri 7530 s`]**, W8h-1 [`KT-420d` + `KT-419`], **100 % nợ audit cổng**, console nguyên tử `aarch64` `KT-408g`, và **deadlock `CR4.SMAP=1` `x86_64 -cpu max` `KT-418d`** đã **ĐÓNG SẠCH**!)*

## 3. Giới hạn có văn bản (không phải chặn)

- **`KT-75`** — ca âm `flush` là **mô hình cache** (QEMU ghi thẳng file ảnh), không phải mất dữ liệu thật;
  `ktest-persist` không nằm trong matrix vì một pha là hai boot trên cùng ảnh đĩa. Chi tiết: archive §KT-75,
  `v2/docs/k6-persist.md`.
- **`KT-78`** — harness QEMU phụ thuộc `perl` cho `setpgrp` (fail-closed nếu thiếu); `loadavg` chỉ là
  lưới phụ, bộ đếm QEMU mới là detector chính. Chi tiết: archive §KT-78, `v2/docs/k6-harness.md` §7.
- **`KT-408g`** — dòng UART aarch64 dài > 256 B bị chia khối (không có call site kernel nào ở đường soak in > 256 B; nhánh panic đã kiểm chứng an toàn khoá ở `merge-d2-265-2026-11-30/README.md`).
- **Phụ lục `nightly --all`** (`JOURNAL/heavy-20261129/README.md`) — hiện tượng 1 lượt chỉ chạy 3 bước chưa tái hiện được (`--dry-run` đúng 10 dòng); nếu tái diễn, Lead được phép thêm kiểm cứng đếm dòng `plan.tsv` trong `v2/bin/**` theo `D2-253`.

## 4. Chuyển tiếp theo lịch (không phải chặn)

- Kế hoạch phát hành `KT-348` (`v2.0`) đã được **huỷ bỏ (`superseded`, `D2-259`)** theo chỉ đạo của người điều phối.
- Chương trình Đại tu Kiến trúc ([`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md), cập nhật `D2-273`): đã **`DONE` 53/73 task (72,6 %)** — Chặng 0 `9/9`, Chặng 1 `12/12`, **Chặng 2 `28/28` (100 %)**, Chặng 3 `4/24` (`KT-420`, `KT-420b`, `KT-420d`, `KT-419`). Sau T2 `@cf6c24e` PASS `84/84`: chạy **`KT-419c` ∥ `KT-419e`** (0 % chồng tệp) và **`KT-420c`** (khoá `spec/abi.toml` với `KT-419c`) → `10:00–13:00 JST` Cao điểm 1 **`L1-full 400k`** → `KT-419b` → `KT-419d` → `KT-420e` → W9 → `KT-424`.

## 5. Lịch sử

[`archive/BLOCKED-chu-ky-1.md`](archive/BLOCKED-chu-ky-1.md) giữ nguyên văn: bảng REVIEW vòng 1; bảng
`BLOCKED` theo `PATCH-BRIEF` §1; `YC-01..YC-18`; dòng ViScript; `KT-67`; `KT-74`; `KT-75`; `KT-76`/S1;
`KT-78`; `KT-77a`; ghi chú phối hợp `KT-80`; vá `KT-77a` sau review.
