# BLOCKED — ViFastOs v2

Người ghi: **Agent 2** dòng OS (Agent 0 đồng bộ bảng phán quyết khi ban hành `D2-*`). Mỗi mục: task, lý do, chặn bởi ai/cái gì, cần gì để mở.
Quy tắc 2.5: kẹt **hai lần** cùng một ý ⇒ ghi vào đây, **đổi nhánh**, không thử lần ba.

> **Cập nhật 2026-12-02 14:20 JST — REVIEW W8i: **2 lỗi soundness thật** (F1 `unmap` thiếu `size_bits`, F2 revoke không detach HW) + 2 lỗi bằng chứng (F3 literal, F4 hook trong khoá) — CẦN QUYẾT NGAY**
>
> Review đối kháng 12 mục (chỉ đọc) trên `419b/419c/419d/419e/419f` @`d4038ded`: **7 PASS, 2 FAIL, 3 PASS-caveat**.
> - **F1 (P0, soundness)**: `IommuOps::unmap(domain, iova)` **thiếu `size_bits`** (`core_io.rs:274`, `invoke_io.rs:267-269`),
>   driver hardcode 12 (`iommu.rs:1037-1039`) dù core cho `{12,21,30}`. Frame 2 MiB/1 GiB ⇒ core xoá 1 dòng nhưng
>   thiết bị chỉ unmap 4 KiB ⇒ **511/512 trang vẫn dịch được**, mà `io_maps_of_frame==0` lại mở cổng
>   `vm_free_frame` ⇒ **PA bị thu hồi trong khi DMA còn hiệu lực** (rollback `map` cũng chỉ gỡ 4 KiB). Test không thấy vì
>   rig gọi hàm có `size_bits`, `FakeIommu` không có kênh đó.
> - **F2 (P0, F4)**: revoke **không gỡ uỷ quyền phần cứng** — `io_drop_space_slot` (`core_io.rs:660-676`) không gọi
>   `IommuOps`, không có `detach` (`grep "fn detach" iommu.rs` = 0), `state().attached` không bao giờ xoá ⇒ PTE cũ sống sau
>   revoke, slot/domain cấp lại **thừa hưởng** mapping chủ trước (cross-owner DMA), và PA tái dùng khi DMA còn hiệu lực.
> - **F3 (bằng chứng giả)**: `ktest_iommu.rs:403` in **chuỗi literal** `fail_closed=18`, `ktest.sh:893` pin đúng chuỗi đó ⇒
>   phép pin **không thể đỏ** (vi phạm KT-80). Hành vi thật chỉ kiểm một phần ở TAP 1 (`backend.map()==18` trước init),
>   **không** phải `SyscallEnv::iommu()==None` của đường syscall.
> - **F4 (tích hợp sai doc)**: `plat-riscv64/src/user.rs:578` bọc `abi::dispatch` **trong `with_machine`** ⇒ hook IOMMU chạy
>   trong vùng găng (ngắt tắt); 3 tệp khẳng định ngược lại (`invoke_io.rs:25,189`, `iommu.rs:16-19`, `ktest_iommu.rs:27`);
>   không có `compile_error!` cấm tổ hợp `user`+`iommu`; poll tới 200 ms trong khoá ⇒ stall/self-deadlock tiềm ẩn
>   (rig làm đúng nên lỗi bị che).
> - **F5 (bằng chứng đứt)**: **không có `JOURNAL/kt419d-2026-12-02/`**; 419f chỉ README (mất T1 log, 37/37, 2 mutant);
>   `main @d4038ded` **chưa T2** (§6.1 buộc vì 419d đổi layout ảnh/QEMU); `STATE.md` trích T2 `@cf6c24ed`;
>   `l1-full`/`mutants` meta thiếu fingerprint §6.3.
>
> **Đề xuất (cần Agent 0 duyệt)**: mở **`KT-419g` (2 h)**: `IommuOps::unmap(domain,iova,size_bits)` + `detach(domain)`
> gọi trong 6 móc teardown + `FakeIommu` ghi `size_bits`/detach + test âm; chặn `MapIo/UnmapIo` cho 21/30 **hoặc** hỗ trợ
> đúng; sửa F3 đo thật; F4 chọn (a) refactor bridge prepare→hook→commit hoặc (b) docs + `compile_error!` cấm `user`+`iommu`.
> Tôi đang sửa F3 (đo thật) + dựng `JOURNAL/kt419d-*` ngay; F1/F2 chờ duyệt (đụng trait core nội bộ, không `spec/`).
>
> **Cập nhật 2026-12-02 14:15 JST — RECON W9 (3 driver U-mode): 2 chặn cứng + 5 câu cần Agent 0 chốt**
>
> Brief: [`JOURNAL/pre-recon-w8h-wj/recon-w9-drivers.md`](JOURNAL/pre-recon-w8h-wj/recon-w9-drivers.md).
> - **Chặn cứng P0**: `DmaRegion::from_mapped` đang `#[cfg(test)]` (`v2/user/runtime/dma.rs:86-95`) ⇒ **cả 3 driver
>   W9 không có đường tạo token `DmaRegion`** ⇒ `DmaBuf` vô dụng. Đã bổ sung vào phạm vi `KT-420e` (mint
>   `from_frame(&Frame, va)` + 4 hàm volatile trên `DmaBuf`); nếu vượt ngân sách thì tách **`KT-420g`** (2 h).
> - **`vifast-virtio` đã là crate U-mode hợp lệ** (`v2/user/programs/Cargo.toml:22`, `Cargo.lock` đã ghim,
>   `#![no_std]`+`#![forbid(unsafe_code)]`, B1.1 không quét `v2/user/**`) ⇒ **0 port**, chỉ cần adapter 2 trait
>   (`MmioBus` trên `MmioRegion`, `DmaPool` trên `DmaBuf`) ≈ **890 LOC** ở crate mới `v2/user/virtio-u/`
>   (không đặt `v2/lib/` kẻo kéo `vifast-urt` có `unsafe` vào đồ thị kernel).
> - **3 slot 0 % chồng tệp** khả thi: `v2/user/{netsrv,blksrv,gpusrv}/` rời nhau; nhưng phải có **commit prep của
>   Lead** (đăng ký 3 member + `Cargo.lock`) trước, nếu không `Cargo.lock` xung đột 3 chiều.
> - **Đính chính QUEUE**: `net.vidl` **không tồn tại** (giao diện mạng là `socket.vidl`); `riscv64imac-unknown-none-elf`
>   **không cài** (dùng `riscv64gc`); ảnh sản phẩm `rv` **không IOMMU** ⇒ `IOSpace.Attach` = `18`, driver phải
>   **poll + PA** (QUEUE ghi `IOSpace`/`IrqHandler` như bắt buộc là sai); `KT-423` không có "23 ảnh PPM golden"
>   (so sánh sống ở `gpu.sh` ⇒ thuộc `KT-423f`).
> - **R5 mới**: `peek_u64`/`poke_u64`/`atomic_*` trong `v2/user/runtime/lib.rs:908-963` là **hàm an toàn** ⇒ driver
>   `forbid(unsafe_code)` vẫn chạm VA bất kỳ, phá mô hình `KT-420d`; đề xuất checker `check-user-raw-bypass.py`.
>
> **5 câu Agent 0**: (1) Lead prep commit đăng ký 3 member + lock? (2) cho phép crate mới `vifast-virtio-u` trong W9
> (không cần `D2-275`)? (3) `KT-421b` phục vụ `socket.vidl`; đăng ký tên qua `ns` U-mode hay chờ `NS_EP`; gpu chỉ
> `term.vidl`? (4) tách **`KT-420g`** hay gộp `KT-420e` (⇒ 3,5 h, vượt)? (5) `ram_untyped` cỡ nào (4 KiB net/blk,
> **2 MiB gpu** vì FB 1.200 KiB cần PA liên tục ≤ 64 KiB?); xác nhận `Attach` optional + `18`; sửa target
> `riscv64gc`; thêm checker R5.
>
> **Cập nhật 2026-12-02 05:45 JST / 2026-12-01 20:45 UTC (`D2-274`)**: **ĐÓNG DỨT ĐIỂM 100 % CẢ 3 RECON (`KT-419b` 05:28 JST + `KT-420e` 05:35 JST + `W9/KT-424` 05:20 JST) — 0 MỤC BLOCKED KỸ THUẬT HAY CHỜ DUYỆT TỚI TẬN CUỐI `KT-424`!**
> - **1. `KT-419b` (5 câu ABI + dấu chân + tách `KT-419f`, `2,5 h` + `0,75 h`)**:
>   - **Gộp nâng `VM_MAX_UNTYPEDS 4 → 6` (`+496 B`) CÙNG `IoTable` (`+816 B`) trong `KT-419b`** (1 lần tái neo **duy nhất** 8 tệp pin lên **`Machine = 181.424 B`** [`PARTS 31→32`, `vm_untypeds[6]=1.488 B`, `io=816 B`, `scalars=311`, `padding=1`, `budget-common` reject `181.423`], còn dư **`3.408 B`** dưới trần KT-312 `184.832 B` và `StaticStore::Vm = 7.896 ≤ 12.288 B` — 0 nới trần, giải triệt để P0 4/4 khe của `KT-420e`!).
>   - **Chốt 4 chữ ký F6 & ngữ nghĩa**: `Frame.MapIo(frame, iospace, iova, flags) → []` (9 errors), `Frame.UnmapIo(frame, iospace, iova) → []` (6 errors), `IOSpace.Attach(iospace, bdf) → [domain]` (7 errors), `IOSpace.Flush(iospace, iova?, len?) → []` (6 errors); **1 `IOSpace` ↔ 1 BDF** (lần 2/trùng BDF ⇒ `Busy 14`); `domain = slot_idx (0..=3)` core tự cấp, trả `a1` chỉ để chẩn đoán; **thiếu IOMMU ⇒ `NotSupported 18` fail-closed** (host test dùng `FakeIommu` + `NoopIommu`); thân teardown ở `core_io.rs` (bảo vệ biên R1 `single_revoke.rs`), đặt sẵn 2 móc `#[cfg(feature="mut-io-...")]` trong `core_io.rs`.
>   - **Tách `KT-419f` (0,75 h, regex hợp lệ thay tên `KT-419b2`, 0 chạm `spec/`/`vifast-core`, SONG SONG `KT-419d` 0 % chồng tệp!)**: nối G5 4 chữ ký `check_abi.py` (`31→33`) + 2 mutant `mutants.toml` (`56→58`, kiểm KILLED) + ghi chú Miri. **`KT-419b` phụ thuộc `KT-419c, KT-419e`** (tránh xung đột `ktest.sh` với `419e`).
> - **2. `KT-420e` (P0 4/4 khe + 5 câu + cắt `2,5 h` & tách `KT-420f` `1,5 h`)**:
>   - **P0 4/4 khe đã giải sạch ở `KT-419b` (`VM_MAX_UNTYPEDS = 6`)**: `pci_ecam` = `add_boot_frame` 2 MiB (0 khe); **`pci_mmio` = khe 5** (Device `Untyped` thật — đủ cả `x64` 12 MiB BAR!); **`ram_untyped` = khe 6** (RAM `Untyped` riêng cho driver, **KHÔNG** cấp `U2` của kernel & **KHÔNG** hạ xuống Frame vì driver cần `Retype(IOSpace/Frame/PageTable)`!).
>   - **Ô cap `35..39`** (`SELF_VSPACE=35`, `RAM_UNTYPED=36`, `IRQ_CTRL=37`, `PCI_ECAM=38`, `PCI_MMIO=39`); app thường giữ `36..39` trống/`0xFFFF` (có ca âm từ chối); probe là **`v2/user/programs/pci_probe.rs`** trên ảnh sản phẩm `rv` (**0 ảnh ktest mới**, 1 `pv_need`); Lead đăng ký `"pcidrv"` vào `v2/user/Cargo.toml` + `steps_check.sh` lúc merge.
>   - **`Frame.GetAddress`**: `params=["frame"]`, `returns=["pa"]`, `errors=["InvalidCapability","WrongObjectType","InsufficientRights","NotSupported"]` (lỗi nội bộ chiếu `NotSupported 18` qua `vm_abi_code`), cho phép mọi `Frame` caller sở hữu có `RIGHT_READ` (cả RAM lẫn Device/Boot — 0 nở `VmObjMeta`).
>   - **Duyệt cắt `KT-420e` ≤ 2,5 h** (`rv` thật, `a64`/`x64` = `0xFFFF`, `pcidrv` 6 ca host) & **tách `KT-420f` (`1,5 h`, 0 `spec/`/`vifast-core`, SONG SONG W9 Đợt A!)** cho `a64` (caps thật + MAIR e2e) & `x64` (ACPI MCFG runtime + ca âm `-M pc` `0xFFFF` + BAR đa kích thước).
> - **3. W9 (`R1`..`R4`) & `KT-424` (`R5`)**:
>   - **R1 (duyệt PA a)**: tách **`KT-423i` (`2,5 h`, trước `KT-423f`)** dời `conchan.rs` (125 LOC) + trích `pci_wire.rs` (~180 LOC) sang `vifast-plat-common` (`#![forbid(unsafe_code)]`) ⇒ `KT-423f` đạt nghiêm ngặt **`grep -rn "vifast-virtio" v2/kernel/*/Cargo.toml = 0`** + `driver_files=0, kernel_service_files=2` trong ≤ 2,5 h!
>   - **R2 (phân tách sạch Crate vs Cutover + 0 dòng kernel thật cho NVMe)**: các task crate song song (`421/421b/422/422b/423/423c/423b`) **giữ cứng 0 chạm `v2/kernel/` & 0 chạm `v2/test/boot/`** (kiểm bằng `forbid(unsafe)` + bare-metal `cargo check` + `objdump` + host integration tests); nối ảnh QEMU thật chạy TUẦN TỰ ở 3 cutover (`421c` → `422c` → `423f`); riêng **`KT-423g`/`423h` (`nvmesrv`)** chạy trên QEMU `-device nvme` bằng **`exec(path)`/`Tcb.Exec` nạp `nvmesrv.elf` từ ảnh đĩa (`v2/test/boot/`)** ⇒ **đúng nghĩa đen `git diff -- v2/kernel/` = 0 dòng (kể cả `build.rs`!)**.
>   - **R3 (xác minh mã nguồn)**: `v2/kernel/vifast-core/Cargo.toml` **đã 0 dep `vifast-virtio`**; `entropy.rs` chỉ có 2 dòng doc-comment (`:3`, `:19`) ⇒ giao độc quyền **`KT-423d`**, **CẤM `KT-423f` sửa `vifast-core/**`**.
>   - **R4 (`EP_NAMES` bản sao U-mode)**: mỗi cutover (`421c`: `17→11`, `422c`: `11→10`, `424`: sunset) sửa đồng thời `proc_abi.rs` + `check-boot-abi.py` + bản sao U-mode trong cùng commit.
>   - **R5 (tách `KT-424`)**: tách thành **`KT-424b` (`3 h`, `v2/user/vishell/`) ∥ `KT-424c` (`2,5 h`, `v2/user/u1b-std/` PoC Rust `std` PAL)** (cùng phụ thuộc `KT-422c`, **0 % chồng tệp!**) → **`KT-424` (`2,5 h`, dọn `EP_*` + kiểm toán kiến trúc chốt chặng không soak)**.
> - **Tổng chương trình Đại tu tại [`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md)**: **78 task ≤ 3 h** (**53/78 `DONE` = 67,9 %** — Chặng 0 **9/9**, Chặng 1 **12/12**, Chặng 2 **28/28**, Chặng 3 **4/29** + **3 `READY`** [`KT-420c` đang chạy, `KT-419c`, `KT-419e`] + **22 `BLOCKED`** thuần DAG; tổng kho: **420 task = 395 DONE + 3 READY + 22 BLOCKED**; lịch chốt thực tế ~**T6–T7 2026-12-05/06**).
>
> Toàn bộ mục lịch sử vòng 1 → vòng 25 nằm nguyên văn tại
> [`archive/BLOCKED-chu-ky-1.md`](archive/BLOCKED-chu-ky-1.md) — **đọc-only**.

## 1. Mục BLOCKED kỹ thuật đang mở

**Không có chặn thiết kế hoặc chặn chờ duyệt** (toàn bộ 22 task `BLOCKED` trong `QUEUE.md` chỉ chờ phụ thuộc DAG: `KT-419b`, `KT-419d`, `KT-419f`, `KT-420e`, `KT-420f`, `KT-421`, `KT-421b`, `KT-421c`, `KT-422`, `KT-422b`, `KT-422c`, `KT-423`, `KT-423c`, `KT-423d`, `KT-423i`, `KT-423f`, `KT-423b`, `KT-423g`, `KT-423h`, `KT-424b`, `KT-424c`, `KT-424`).

## 1b. Bảng phán quyết chính thức Agent 0 `D2-269`..`D2-274` (2026-12-01 — đóng 100 % 38/38 câu hỏi tới hết `KT-424`)

| Nhóm | Câu hỏi / Nút chặn từ Lead | Phán quyết chính thức Agent 0 (`D2-269`..`D2-274`) | Task áp dụng |
|---|---|---|---|
| **RECON `419b` (`D2-274`)** | 5 câu ABI `IOSpace` + tái neo 8 pin + sát 3 h / G5 | **Chốt 4 chữ ký F6**: `MapIo(frame,iospace,iova,flags)→[]` (9 err), `UnmapIo(frame,iospace,iova)→[]` (6 err), `Attach(iospace,bdf)→[domain]` (7 err), `Flush(iospace,iova?,len?)→[]` (6 err); **1 `IOSpace` ↔ 1 BDF** (trùng/lần 2 ⇒ `Busy 14`); `domain = slot_idx 0..=3` core cấp, trả `a1` chỉ đọc; **thiếu IOMMU ⇒ `NotSupported 18` fail-closed** (host dùng `FakeIommu`+`NoopIommu`). **Gộp `VM_MAX_UNTYPEDS 4→6` (`+496 B`) vào `KT-419b`** ⇒ **1 lần tái neo** 8 pin lên **`181.424 B`** (dư `3.408 B` dưới `184.832 B`, `budget-common` `181.423`), thân teardown ở `core_io.rs`, đặt sẵn 2 móc `mut-io-*`. **`KT-419b` phụ thuộc `419c, 419e`** (không đụng `ktest.sh`). **Tách `KT-419f`** (`0,75 h`, G5 `31→33` + 2 mutant `56→58`, 0 `spec/`/`vifast-core`, **∥ `KT-419d`** 0 % chồng tệp!). | **`KT-419b` → `KT-419d` ∥ `KT-419f`** |
| **RECON `420e` (`D2-274`)** | P0 4/4 khe Untyped đầy + 5 câu + ước 5–5,5 h (vượt 2×) | **Khe 5 (`pci_mmio` Device `Untyped`) & khe 6 (`ram_untyped` RAM `Untyped`) đã cấp sẵn bởi `VM_MAX_UNTYPEDS 4→6` ở `KT-419b`** (0 pin churn ở `420e`, đủ x64 12 MiB BAR, không cấp `U2`, cho phép driver `Retype(IOSpace/Frame)`!). **Ô cap `35..39`** (`self_vspace`..`pci_mmio`; app thường trống/`0xFFFF`); probe = `pci_probe.rs` trong ảnh sản phẩm `rv` (**0 ảnh ktest mới**, 1 `pv_need`); Lead nối `vifast-pcidrv` vào `v2/user/Cargo.toml` + `steps_check.sh` lúc merge. **`Frame.GetAddress`**: `4 errors` (chiếu nội bộ → `NotSupported 18`), cho mọi `Frame` caller sở hữu có `RIGHT_READ` (RAM & Device/Boot). **Duyệt cắt `KT-420e` ≤ 2,5 h** (`rv` + `pcidrv` 6 ca host) & **tách `KT-420f` (`1,5 h`, `a64`/`x64` MCFG/MAIR/BAR, ∥ W9 Đợt A!)**. | **`KT-420e` → `KT-420f`** |
| **RECON W9 `R1..R4` & `KT-424` `R5` (`D2-274`)** | `423f` 54 tệp `vifast-virtio`; xung đột "0 chạm kernel" vs QEMU thật; chủ `entropy.rs`; bản sao `EP_*`; `KT-424` 6–8 h | **R1**: tách **`KT-423i` (`2,5 h`)** dời `conchan.rs` (125 LOC) + `pci_wire.rs` (~180 LOC) → `vifast-plat-common` trước `KT-423f` ⇒ `KT-423f` giữ cứng **`grep "vifast-virtio" v2/kernel/*/Cargo.toml = 0`** trong ≤ 2,5 h! **R2**: crate U-mode song song (`421/421b/422/422b/423/423c/423b`) **giữ 0 chạm `v2/kernel/` & `v2/test/boot/`** (host + bare-metal check + `objdump`), nối QEMU tuần tự ở 3 cutover (`421c→422c→423f`), riêng **`KT-423g`/`423h` (`nvmesrv`) nạp từ đĩa qua `exec(path)`/`Tcb.Exec` ⇒ 0 dòng `v2/kernel/` thật**! **R3**: `vifast-core/Cargo.toml` đã sạch; `KT-423d` độc quyền `entropy.rs`, cấm `423f` sửa `vifast-core`. **R4**: mỗi cutover sửa kèm bản sao U-mode `EP_*`. **R5**: tách **`KT-424b` (`3 h`, `vishell`) ∥ `KT-424c` (`2,5 h`, `u1b-std`)** (phụ thuộc `422c`, 0 % chồng tệp) → **`KT-424` (`2,5 h`, sunset `EP_*` + kiểm toán cuối)**. | **`KT-421..424`** |
| **W8h-1 `KT-419` (`D2-273`)** | Thiếu gạch (4) DoD MMIO `UART0_BASE` + U-mode `LSR` + `DEVICE+EXEC ⇒ WxViolation` (ảnh `ktest` không có `user`) | **CHỌN PA (a) — tách `KT-419e` (1,5 h, `READY`, 0 `spec/`, 0 `vifast-core`, 0 `v2/user/Cargo.{toml,lock}`)**: `suite-irq`/`ktest-irq` `rv` + `v2/user/programs/irq_mmio.rs` (`#![forbid(unsafe_code)]`, `--cfg rt_alloc`) thử Device Untyped `UART0_BASE` → `Frame.Map device=true` → `MmioRegion::read_u8(5)` (`LSR`) + ca âm `DEVICE+EXEC ⇒ WxViolation (4)` + `objdump` 0 lệnh đặc quyền. **`KT-419c` ∥ `KT-419e` chạy song song 0 % chồng tệp**! | **`KT-419e` ∥ `KT-419c`** |
| **W9 Q1..Q5 (`D2-271`)** | Cấp thiết bị U-mode, tách 4→13 task, sửa `stale` 11/5/8, `kernel_service_files`, `iommu_wire.rs` | Đã chốt & cập nhật bổ sung bởi `D2-274` (`KT-420f`, `KT-423i`, `KT-424b/c`, quy tắc R2/R3/R4). | **`KT-419d`, `KT-420e..424`** |
| **W8g (`D2-269`/`D2-270`)** | Tách `ktest-pager` (Lối 4, giữ `MAX_OBJECTS=256`/pin), 2 luật review, chuỗi `KT-417k` → `KT-417l` | **DONE 100 %** (Chặng 2 `28/28`, 7/7 B7 = 0, heavy PASS). | **`KT-417k..417l`** (DONE) |
| **419/419b/420c (`D2-269`)** | 15/15 câu hỏi RECON đợt đầu (`IrqTable`, `IoTable`, `Tcb.Exec`, `MmioRegion`/`DmaBuf`, `PageSource`) | `KT-419` & `KT-420d` **DONE**; `KT-420c` đang chạy; `KT-419b` bổ sung chốt trọn tại `D2-274`. | **`KT-419..420d`** |

## 2. Nợ kiến trúc còn lại (đều đã gán task có chủ ≤ 3 h trong `D2-259`..`D2-274`)

| Nợ | Trạng thái hiện tại | Task sở hữu (`D2-271`..`D2-274`) |
|---|---|---|
| Nền tảng Driver U-mode phần còn lại (`a64` GIC SPI + `x64` IOAPIC + `GetMsi`, MMIO `UART0` U-mode `ktest-irq`, `IOSpace`/`Frame.{MapIo,UnmapIo}` + `VM_MAX_UNTYPEDS 4→6` + G5/mutants + `iommu_wire.rs` + ca âm #2 3 arch) | `KT-419` **DONE**; **`KT-419c` ∥ `KT-419e` đã mở `READY`** (0 % chồng tệp)! | **`KT-419c` ∥ `KT-419e` (`READY`) → `KT-419b` → `KT-419d` ∥ `KT-419f`** |
| `Tcb.Exec(elf_frame)` + `boot_abi 2→3`/`Frame.GetAddress`/`v2/user/pcidrv/` (`rv` ở `420e`, `a64`/`x64` MCFG/MAIR ở `420f`) | `KT-420d` **DONE**; **`KT-420c` đang chạy** (slot 2) | **`KT-420c` (`READY`) → `KT-420e` → `KT-420f` ∥ W9** |
| Đẩy sạch 21 tệp driver + toàn bộ `vifast-virtio` ra khỏi `v2/kernel/` (`driver_files=0`, `kernel_service_files=2`, `nvmesrv` 0 dòng kernel thật qua `exec(path)`) + `ViShell` & PoC `std` | Đã tách chuẩn toàn bộ ≤ 3 h ở `D2-271` + `D2-274` (`KT-423i`, `KT-424b` ∥ `KT-424c`, `KT-424`) | **`KT-421..423i..423h` → `KT-424b` ∥ `KT-424c` → `KT-424`** |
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
- Chương trình Đại tu Kiến trúc ([`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md), cập nhật `D2-274`): đã **`DONE` 53/78 task (67,9 %)** — Chặng 0 `9/9`, Chặng 1 `12/12`, **Chặng 2 `28/28` (100 %)**, Chặng 3 `4/29` (`KT-420`, `KT-420b`, `KT-420d`, `KT-419`), **0 chờ duyệt tới hết `KT-424`**. Lộ trình chốt khoảng **T6–T7 (2026-12-05/06)**: `KT-420c` (đang chạy) → `10:00 JST` `L1-full 400k` → `(419c ∥ 419e)` → `419b` → `(419d ∥ 419f)` → `420e` → `(420f ∥ W9 Đợt A)` → `421c → 422c → (423i ∥ 424b ∥ 424c) → 423f → 423g → 423h → 424`.

## 5. Lịch sử

[`archive/BLOCKED-chu-ky-1.md`](archive/BLOCKED-chu-ky-1.md) giữ nguyên văn: bảng REVIEW vòng 1; bảng
`BLOCKED` theo `PATCH-BRIEF` §1; `YC-01..YC-18`; dòng ViScript; `KT-67`; `KT-74`; `KT-75`; `KT-76`/S1;
`KT-78`; `KT-77a`; ghi chú phối hợp `KT-80`; vá `KT-77a` sau review.
