# BLOCKED — ViFastOs v2

Người ghi: **Agent 2** dòng OS (Agent 0 đồng bộ bảng phán quyết khi ban hành `D2-*`). Mỗi mục: task, lý do, chặn bởi ai/cái gì, cần gì để mở.
Quy tắc 2.5: kẹt **hai lần** cùng một ý ⇒ ghi vào đây, **đổi nhánh**, không thử lần ba.

> **Cập nhật 2026-12-01 17:48 JST / 08:48 UTC (`D2-270`)**: **ĐÃ MỞ KHOÁ NGAY `KT-417k` — CHỌN LỐI (4) TÁCH `ktest-pager` (`suite-pager`, 9 TAP 1..9) KHỎI `ktest-user` (29 TAP 1..29)!**
> - **Bác bỏ dứt khoát Lối (1), (2), (3)**: (1) thu hồi slot chết phá bất biến `ObjId` đơn điệu không tái dùng (`machine.rs:34`, parity `vifast-sim` 400k); (2) **nâng `MAX_OBJECTS` 256 → ≥288 BỊ CẤM TUYỆT ĐỐI** theo [`AGENTS.md`](../../AGENTS.md) §4.4 (cấm nới `MAX_OBJECTS`), phá trực tiếp `footprint.rs:209` (`MAX_OBJECTS - 1 <= u8::MAX`), phá `Meta.untyped: Option<u8>` (48 B) & `VmObjMeta.owner: u8` (`VS_NONE=255`, Bẫy C `D2-266`), phá `objects.rs:88` (`5.120 B`), và ăn mất 2,5–4,5 KiB trong phần dư `5.008 B` đã cấp cho `KT-419` (`IrqTable`) & `KT-419b` (`IoTable`); (3) giảm client phá `AGENTS.md` §4.3 & KT-157 (`const:clients=4`).
> - **DUYỆT Lối (4) — tiền lệ chính thức `KT-66` (`ktest-proc`, `D2-87 §8.6`) & `KT-411b`**: giữ cứng **2 `[[bin]]`**, chỉ thêm feature `suite-pager = ["ktest", "user"]` vào `kbin-riscv64/Cargo.toml` + `src/ktest.rs` + `src/ktest_pager.rs` (dời nguyên văn 8 TAP pager `30..37 → 1..8` + 1 TAP FPU `38 → 9`, tổng `29 + 9 = 38` TAP = **100 % độ phủ**, 0 đổi `id_reuse`/pin `179.824 B`/`MAX_OBJECTS=256`). Duyệt cập nhật `expected.txt` (`ktest-user 29 29` + `ktest-pager 9 9`) và 8 mốc tham số của `ktest.sh` (giữ nguyên 100 % mọi regex `# pager:`/`# fpu:` và giữ cứng dòng `608`).
> - **DUYỆT bản vá `revoke_with_vm` theo loại** (`Untyped` giữ cap gốc; `Frame` chỉ `revoke_children`; `VSpace`/`PageTable` teardown + giết cap gốc giữ F4; 191 core test); `review-kt417k` lúc `19:00 JST` rà kỹ F4 + 2 luật `D2-269`.
> - Tổng chương trình Đại tu tại [`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md): **62 task** (**49 DONE [79,0 %]**, Chặng 2: **26/28 DONE**, **1 READY** [`KT-417k`], **12 BLOCKED** thuần DAG; tổng kho: **404 task = 391 DONE + 1 READY + 12 BLOCKED**).
>
> **Cập nhật 2026-12-01 17:58 JST — W9 (`KT-421`/`422`/`423`/`423b`): RECON đo được, cả 4 VƯỢT TRẦN 3 h + 1 chặn kiến trúc; Agent 0 đang thẩm định cho `D2-271`**
>
> Brief đầy đủ: [`JOURNAL/pre-recon-w8h-wj/recon-w9.md`](JOURNAL/pre-recon-w8h-wj/recon-w9.md). Tóm:
> - Ước lượng: `KT-421` **14–20 h**, `KT-422` **12–17 h**, `KT-423` **13–18 h**, `KT-423b` **9–13 h**; đề xuất tách
>   **12 task ≤ 3 h** (`KT-421b/c`, `KT-422b/c`, `KT-423c/d/e/f`, `KT-423g/h`) ≈ **32–42 h**.
> - **Chặn kiến trúc (P0, chặn cả 4)**: driver U-mode **không có đường nhận thiết bị** — `boot_caps` 3 trường,
>   không `Untyped`/`Frame`; `IOSpace.Attach(bdf)` chỉ nhận BDF, không phát hiện BDF. 3 phương án: (a) `boot_abi 3`
>   + `dev_ecam` (task `KT-420e`, 2,5 h, trước W9 — **recon đề xuất**); (b) kernel mint cap `Frame(ECAM/BAR)` lúc
>   `Tcb.Exec` (phá đích 0 dòng `KT-423b`); (c) bỏ đích "0 dòng kernel".
> - **2 lỗi số học DoD**: `stale` của `KT-421`/`KT-423` phải là **11** (không phải 8) nếu baseline chưa hạ ở bước trước;
>   chỉ `KT-422` (`stale=5`) đúng. Cần chốt: **tuần tự + sửa số** hay **song song + số theo base chung**.
> - **Sở hữu tệp dùng chung**: `check-boot-abi.py`/`check-api-boundary.py`/`expected.txt`/`proc_abi.rs`/6 `Cargo.toml`
>   bị cả 3 task sửa — cần Agent 0 chốt Lead sở hữu lúc merge (như hiện nay) hay task được sửa block của mình.
> - **`kernel_service_files`**: baseline phải có khoá **trước** `KT-423` (đề xuất Lead thêm khoá rỗng ở commit riêng),
>   nếu không checker fail-closed ĐỎ trên nhánh task.
> - W9 **buộc tuần tự** (chồng tệp), khác W8h–W8j nơi `KT-419 ∥ KT-420d` còn ghép cặp được.
>
> Toàn bộ mục lịch sử vòng 1 → vòng 25 nằm nguyên văn tại
> [`archive/BLOCKED-chu-ky-1.md`](archive/BLOCKED-chu-ky-1.md) — **đọc-only**.

## 1. Mục BLOCKED kỹ thuật đang mở

**Không có chặn thiết kế hoặc chặn chờ duyệt** (toàn bộ 12 task `BLOCKED` trong `QUEUE.md` chỉ chờ phụ thuộc DAG: `KT-417l`, `KT-419`, `KT-419c`, `KT-419b`, `KT-419d`, `KT-420c`, `KT-420d`, `KT-421`, `KT-422`, `KT-423`, `KT-423b`, `KT-424`).

## 1b. Bảng phán quyết chính thức Agent 0 `D2-269`..`D2-270` (2026-12-01 — đóng 17/17 câu hỏi)

| Nhóm | Câu hỏi / Nút chặn từ Lead (`14:25` & `17:45 JST`) | Phán quyết chính thức Agent 0 (`D2-269`..`D2-270`) | Task áp dụng |
|---|---|---|---|
| **W8g (`D2-270`)** | Bảng object 256/256 kín ở `ktest-user` (pager+FPU thiếu ~26 slot) & vá `revoke_with_vm` theo loại | **CHỌN LỐI (4) — tách `ktest-pager` (`suite-pager`, 9 TAP `1..9`) khỏi `ktest-user` (29 TAP `1..29`)** (tiền lệ `KT-66` `ktest-proc` & `KT-411b`, giữ 2 `[[bin]]`, 0 đổi `MAX_OBJECTS=256`/pin `179.824 B`/`id_reuse`, giữ 100 % `29+9=38` TAP + mọi regex `# pager:`/`# fpu:`). **Bác bỏ Lối (1)** (phá `ObjId` đơn điệu/parity L1), **Lối (2)** (vi phạm `AGENTS.md` §4.4 `MAX_OBJECTS`, vỡ `footprint.rs:209` `Option<u8>` & Bẫy C `VS_NONE=255` & ăn mất headroom `IrqTable`/`IoTable`), và **Lối (3)** (giảm phủ §4.3). **Duyệt** vá `revoke_with_vm` theo loại + `expected.txt`/`ktest.sh` (kiểm `selftest.sh` xanh) cùng commit `[KT-417k]`. | **`KT-417k`** (mở khoá ngay!) |
| **W8g (`D2-269`)** | Chuyển 5 tệp ktest `rv` (9 điểm `aobj::machine()`) sang `KT-417k` (`87→0`, 3,5–4 h) & lịch heavy | **DUYỆT** gộp vào `KT-417k` (ngoại lệ 3,5–4 h 1 lần cho luồng đang chạy từ `14:39 JST`, **cấm mở sub-agent mới** tới `19:00 JST`). **2 luật T0-review bắt buộc**: (i) khi thống nhất sổ byte `Machine::retype` (`regions[r]` ↔ `vm.untypeds[u]`), `lifecycle.rs:54` **BẮT BUỘC giữ `NotSupported`** cho `VSpace/PageTable/Frame` (bảo toàn 100 % parity L1 400k!); (ii) giữ nguyên `Machine::revoke` (`mut-state-before-cap` KILLED). **Tiết kiệm ~2,5 h (§6.3)**: xong `KT-417k` chỉ chạy **T2 `main`** (KHÔNG chạy lặp `mutants`/`L1-full`), mở **`KT-417l`** lúc `19:00 JST` rồi chạy **1 đợt heavy hợp nhất** trên `KT-417l`! | **`KT-417k` → `KT-417l`** |
| **419 Q1** | Nguồn `IrqControl` (mọi Untyped hay kernel-owned)? | **KHÔNG mở `Untyped.Retype(IrqControl)`** (chống leo thang đặc quyền chiếm UART/timer) & **giữ `boot_abi = 2`**. Dùng hàm sẵn có **`Machine::add_kernel_object(ObjType::IrqControl)`** (`machine/init.rs:76`) cài vào CSpace đặc quyền; `Machine::retype` trả `NotSupported`. | **`KT-419`** |
| **419 Q2** | `IrqHandler` có phải đích `Untyped.Retype`? | **KHÔNG** (chuẩn seL4): `IrqHandler` chỉ sinh từ `IrqControl.GetLine`/`GetMsi`; line đã bị chiếm ⇒ **`Busy` 14**. | **`KT-419`** |
| **419 Q3+Q4** | Phạm vi 3 arch & `GetMsi` x86_64 (> 3 h)? | **Tách 2 task ≤ 2,5 h**: **`KT-419`** (core `IrqTable` ~288 B trong `Machine`, `FOOTPRINT_PARTS 30→31`, giữ `scalars == 311` + `rv` PLIC + MMIO `UART0_BASE` + ca âm #1 `mut-irq-no-ack` + Q5 TAP; giữ `GetMsi` `unsupported=true, install_at="KT-419c"`) → **`KT-419c`** (`a64` GIC SPI + `x64` IOAPIC dời `comirq→apic` + `a64` MAIR-device + gỡ `unsupported` `IrqControl.GetMsi` cài PCI MSI/MSI-X để **`KT-423b` giữ 0 dòng `v2/kernel/`** + TAP IRQ `a64`/`x64`). | **`KT-419` → `KT-419c`** |
| **419 Q5** | Chạm `expected.txt` + `ktest.sh` + `mutants.toml`? | **DUYỆT** trong cùng commit `[KT-419]` (tuân luật `KT-54`, giữ `trap nested panic` cuối manifest, `declarations 55→56`, ghi `git diff --name-only` vào JOURNAL). | **`KT-419`** |
| **419b Q1** | Bảng IOVA nằm trong `Machine` hay ngoài? | **`IoTable` lõi TRONG `Machine`** (`MAX_IOSPACES=4`, `MAX_IO_MAPPINGS=32`, ~816 B, `FOOTPRINT_PARTS +1`, giữ `scalars == 311` & **`VmObjMeta == 20 B`** bằng cách đếm `io_maps` qua quét 32 mục ⇒ tổng `Machine ~180.928 B ≪ 184.832 B`!) để `revoke_with_vm` + Miri bảo toàn DMA 0 UAF; virtqueue/PCI đặt ở **`v2/lib/vifast-virtio/src/iommu.rs`** (ngoài ratchet B1.1) + glue `plat-*/src/iommu.rs` (khoá NGOÀI khoá `Machine`). | **`KT-419b` → `KT-419d`** |
| **419b Q2** | `errors` chính xác của 4 chữ ký IOMMU (Q4-F6)? | **`Frame.MapIo`**: `[InvalidCapability, WrongObjectType, InsufficientRights, InvalidArgument, Alignment, NotEnoughMemory, AlreadyMapped, IllegalOperation, NotSupported]`; **`Frame.UnmapIo`**: `[InvalidCapability, WrongObjectType, InsufficientRights, Alignment, NotMapped, NotSupported]`; **`IOSpace.Attach`**: `[InvalidCapability, WrongObjectType, InsufficientRights, InvalidArgument, Busy, IllegalOperation, NotSupported]`; **`IOSpace.Flush`**: `[InvalidCapability, WrongObjectType, InsufficientRights, InvalidArgument, Alignment, NotSupported]`. | **`KT-419b`** |
| **419b Q3** | Tham số `IOSpace.Attach` & `IOSpace.Flush`? | `Attach(iospace, device)`: **`device` = PCI BDF nén `u16`** `(bus << 8) + (dev << 3) + fn` (bit `63..16 == 0` khác ⇒ `InvalidArgument`, trùng BDF ⇒ `Busy 14`); `Flush(iospace, iova?, len?)`: 0 tham số phụ = flush cả domain, 2 tham số phụ = dải căn 4 KiB (khác ⇒ `Alignment 6`, arity khác ⇒ `InvalidArgument 5`). | **`KT-419b`** |
| **419b Q4+Q5** | Tên lỗi ca âm #2, vị trí TAP & `virtio-iommu-pci` trên `rv`? | **Tách 2 task ≤ 3 h**: **`KT-419b`** (spec + core `IoTable`/`IommuOps`/revoke/host+Miri) → **`KT-419d`** (driver `vifast-virtio/src/iommu.rs` + 3 arch glue + ca âm #2). In **cả** reason + ABI (`# iommu: fault reason=UNMAPPED abi=NotMapped(11) ... canary_intact=1`). Đặt trong **`ktest-iommu` (`qextra` riêng ở `ktest.sh` `rv`, KHÔNG sửa `run.sh`)** + negative boot ở `run-{aarch64,x86_64}.sh` (**0 đổi `TAP_TESTS=50`**!). | **`KT-419b` → `KT-419d`** |
| **420c Q1** | `D2-101` vs `from_raw_parts` trong `DmaBuf`? | **DUYỆT** `from_raw_parts`/`from_raw_parts_mut` chỉ trong `v2/user/runtime/dma.rs` (đã trong allowlist `D2-17`) với **4 rào chắn**: (i) kiểm `va!=0`, `len>0`, `len<=isize::MAX`, không tràn `va+len`/`iova+len`; (ii) **`DmaBuf` KHÔNG `Copy`/`Clone`**; (iii) `// SAFETY:` + kiểm `llvm-objdump` **0 lệnh đặc quyền** (`D2-101`); (iv) cache non-coherent `a64` ghi nợ `HW1`. | **`KT-420d`** |
| **420c Q2** | Phạm vi 3 arch của `Tcb.Exec`? | **DUYỆT**: mở whitelist core 3 arch + cài thật **`riscv64`**; `a64`/`x64` trả **`NotSupported 18`** (có trong `errors`, tiền lệ `tcb_vspace`), ghi nợ động cơ `a64`/`x64`. | **`KT-420c`** |
| **420c Q3** | `exec(path)` khi FS còn ở kernel? | **DUYỆT**: `KT-420c` cài `vifast_rt::exec::exec_at(elf_frame, vspace, entry_arg)` (`#![forbid(unsafe_code)]`); chuyển `exec(path)` sang **`KT-422`** (`fssrv`), **không** tạo endpoint kernel tạm. | **`KT-420c` → `KT-422`** |
| **420c Q4** | Thêm `WxViolation`/`NotEnoughMemory`/`AlreadyMapped` vào `Tcb.Exec.errors`? | **DUYỆT** bổ sung `WxViolation` (4), `NotEnoughMemory` (9), `AlreadyMapped` (10) vào `[method_signature."Tcb.Exec"].errors` ngay trong cửa sổ `spec/abi.toml` của `KT-420c`. | **`KT-420c`** |
| **420c Q5** | Pin `heap_bytes=8192` & tách phạm vi `KT-420c`? | **CHỌN Phương án (a)** giữ `heap_bytes=8192` (đổi nguồn sang `Frame` thật + `alloc_pages(n)` + in thêm `src=frame frames=2`) **VÀ tách 2 task ≤ 2,5 h**: **`KT-420c`** (`spec/abi.toml` `Tcb.Exec` + `invoke_exec.rs` + `rv` thật + `rt/exec.rs`) & **`KT-420d`** (0 `spec/`, **chạy song song 0 % chồng tệp với `KT-419`/`KT-419c` ngay sau `KT-417l`!**: `runtime/{mmio,dma,page}.rs` + `vifast-rt`). | **`KT-420c` & `KT-420d`** |

## 2. Nợ kiến trúc còn lại (đều đã gán task có chủ ≤ 3 h trong `D2-259`..`D2-269`)

| Nợ | Trạng thái hiện tại | Task sở hữu (`D2-269`) |
|---|---|---|
| Cắt đổi hoàn toàn sang 1 Cây Cap/MDB duy nhất (xoá `vm::Machine<A>`, `VmObjHead`, `obj.rs:94`, `core_foreign.rs`, `aobj::machine()` `87→0`) | `KT-417..417j` **DONE** (T2 `84/84` @ `64fa4286`, `a64`/`x64` 0 `add_foreign_object`); **`KT-417k`** đang chạy cắt đổi nguyên tử `87→0` | **`KT-417k` (`READY` đang chạy) → `KT-417l` (khép 100 % Chặng 2)** |
| Nền tảng Driver U-mode (`IrqControl`/`IrqHandler` → `Notification` 3 arch + `GetMsi` + Q5 + `IOSpace`/`Frame.{MapIo,UnmapIo}` + `virtio-iommu-pci` 3 arch) | Đã đóng 10/10 câu hỏi RECON ở `D2-269`, tách sạch 4 bước ≤ 3 h | **`KT-419` → `KT-419c` → `KT-419b` → `KT-419d`** |
| `Tcb.Exec(elf_frame)` + `vifast-rt` `PageSource`/`Frame` thật + `MmioRegion`/`DmaBuf` an toàn (`forbid(unsafe_code)` W9) | Đã đóng 5/5 câu hỏi RECON ở `D2-269`, tách sạch 2 bước ≤ 2,5 h (`KT-420d` chạy song song W8h!) | **`KT-420c` & `KT-420d` → `KT-421..424`** |
| Đẩy sạch 21 tệp driver ra User Space (`driver_files 23→15→10→2→0` + `kernel_service_files=2` + `nvmesrv` 0 dòng kernel) | Ratchet `B1.1` giữ cứng; `exec(path)` gắn vào `KT-422` (`fssrv`) | **`KT-421` ∥ `KT-422` ∥ `KT-423` → `KT-423b` → `KT-424`** |
| Tranh chấp BKL 4 hart (`KT-415`: 0 % → 39,6 % → 93,5 %) + `HartSched::next` (`store.rs:373-380`, `ObjId > 256` General) | **Ngưỡng S3 đã kích hoạt**; tham số hoá `PerHartState`/`HartSched` + khoá Per-Hart + `HartTier2` + `ipc_fastpath` `F1` | **Hậu `KT-424` (#1 `S3`/`F1`)** |
| Nhánh chết `cfg!(feature="product-net")` ở `riscv64/build.rs:206` (`KT-404c`) | Giữ nguyên có chủ đích — biến mất hoàn toàn khi `KT-421` gỡ `net_svc`/`proc_net` | **`KT-421`** |

*(Toàn bộ nợ Chặng 0, Chặng 1, W5–W8g-2 [`KT-417i` + `KT-417j`], **100 % nợ audit cổng**, console nguyên tử `aarch64` `KT-408g`, và **deadlock `CR4.SMAP=1` `x86_64 -cpu max` `KT-418d`** [`HARDENING_REQUIRE_FULL=1`, `soak-x86_64 -cpu max 600/600`] đã **ĐÓNG SẠCH**!)*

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
- Chương trình Đại tu Kiến trúc ([`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md), cập nhật `D2-269`): đã **`DONE` 49/62 task (79,0 %)**, **Chặng 2 đạt 26/28 DONE**. Đang chạy duy nhất 1 luồng **`KT-417k`** (slot 2 từ 14:39 JST, `aobj::machine()` `87→0`) ⇒ xong T0-review → T1 → merge → **T2 `main` (chỉ T2, tiết kiệm ~2,5 h §6.3)** → `19:00 JST` mở **`KT-417l`** (2 h, phá dỡ + `git rm core_foreign.rs` + B7 = 0, **KHÉP 100 % CHẶNG 2** + 1 đợt heavy hợp nhất `T2` + `L1-medium` 40k + `mutants --all` + Miri) → đường băng **đã chốt 100 %**: **`W8h-1` (`KT-419` ∥ `KT-420d` [0 % chồng tệp!]) → `W8h-2` (`KT-419c`) → `W8i-1` (`KT-419b`) → `W8i-2` (`KT-419d`) → `W8j-1` (`KT-420c`) → `W9..W10`**.

## 5. Lịch sử

[`archive/BLOCKED-chu-ky-1.md`](archive/BLOCKED-chu-ky-1.md) giữ nguyên văn: bảng REVIEW vòng 1; bảng
`BLOCKED` theo `PATCH-BRIEF` §1; `YC-01..YC-18`; dòng ViScript; `KT-67`; `KT-74`; `KT-75`; `KT-76`/S1;
`KT-78`; `KT-77a`; ghi chú phối hợp `KT-80`; vá `KT-77a` sau review.
