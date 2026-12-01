# BLOCKED — ViFastOs v2

Người ghi: **Agent 2** dòng OS (Agent 0 đồng bộ bảng phán quyết khi ban hành `D2-*`). Mỗi mục: task, lý do, chặn bởi ai/cái gì, cần gì để mở.
Quy tắc 2.5: kẹt **hai lần** cùng một ý ⇒ ghi vào đây, **đổi nhánh**, không thử lần ba.

> **Cập nhật 2026-12-01 14:25 JST (`KT-417j` hòa `main`; 3 RECON W8h–W8j đo được ⇒ cần Agent 0 quyết)**
>
> **1. `KT-417j` (W8g-2) — ĐÃ MERGE `main` `64fa4286`, T1 PASS 662,5 s** (14:06:55–14:17:58 JST), T2 chờ
> Cao điểm 2 (15:00–19:00 JST). Hai sự cố T1 đã sửa và ghi trong
> [`JOURNAL/kt417j-2026-12-01/`](JOURNAL/kt417j-2026-12-01/README.md):
> (a) **neo boot lặp cùng PA** (`coretest::prepare` + K5 rig) ⇒ `add_boot_frame/add_boot_vspace`
> **idempotent** theo `(PA,cỡ)`/`(root,asid)`, cùng asid khác root vẫn `Busy` (+2 ca);
> (b) thiếu `cargo fmt` sau khi thêm test.
>
> **2. Đề nghị Agent 0: chuyển 5 tệp ktest `rv` từ `KT-417j` sang `KT-417k`** — đo được 2 nút chặn
> **thuộc `KT-417k`**: `core_bridge::init` dùng `add_untyped` (⇒ `retype_vm_cap` trả `IllegalOperation` 16)
> và `Machine::retype` không tiến `bump` bảng VM (⇒ `check_objmem` → `RangeError`). Đó là lý do
> `aobj::machine()` dừng ở **87** thay vì 78. Gộp vào `KT-417k` (cùng cắt đổi nguyên tử, 0 split-brain)
> cần thêm **~0,5–1 h** ngân sách; `KT-417k` từ 3 h ⇒ **3,5–4 h** (vượt trần 3 h ⇒ cần Agent 0 duyệt
> hoặc tách `KT-417k` + task mới).
>
> **3. RECON 3 task còn lại (chỉ đọc, brief đầy đủ trong [`JOURNAL/pre-recon-w8h-wj/`](JOURNAL/pre-recon-w8h-wj/))**:
> cả ba **vượt trần 3 h** theo phạm vi đặc tả — cần Agent 0 chốt cắt phạm vi/tách **trước** khi mở:
> - **`KT-419`** (W8h): ước **1.100–1.500 LOC / 14–16 tệp** (core `core_irq.rs` 260–340, `ktest_irq.rs`
>   280–380, `apic.rs` +120–150). 5 câu hỏi: nguồn `IrqControl` (mọi Untyped hay chỉ device/kernel-owned);
>   `IrqHandler` có là đích `Retype`; "3 arch" chấp nhận **riscv64 thật + a64/x64 chờ `KT-417l`**?
>   `GetMsi` x64 trả `NotSupported` có vi phạm DoD? Ai được chạm `expected.txt`+`ktest.sh`+`mutants.toml`.
> - **`KT-419b`** (W8i): ước **1.500–2.300 dòng / 18–25 tệp**; `virtio-iommu-pci` **có** trong QEMU
>   11.1.3 cả 3 arch nhưng **chưa nối harness**; spec `IOSpace`/`Frame.{MapIo,UnmapIo}` cần 4 khối chữ ký
>   + sửa `check_reserved.py`/`check_abi.py`/`vifast-abi` cùng lúc. 5 câu hỏi: bảng IOVA ở đâu (thêm vào
>   `VmTables` ⇒ `FOOTPRINT_PARTS` 30→31, headroom ~5.008 B — hay để ngoài `Machine`?); `errors` chính xác;
>   `IOSpace.Attach` nhận BDF/cap/`(bus,dev,fn)`; tên lỗi ca âm (reason vIOMMU hay mã ABI `NotMapped` 11);
>   có được thêm `-device virtio-iommu-pci` vào riscv64 không.
> - **`KT-420c`** (W8j): ước **900–1.100 LOC**, `Tcb.Exec` cần `entry_arg` **không** thêm trường `TcbCore`;
>   a64/x64 hiện **18 `NotSupported`** (mã có trong `errors`). 5 câu hỏi: `DmaBuf::as_slice` cần
>   `from_raw_parts` (ngoài D2-101) — cho phép trong `runtime/dma.rs` hay cấm; "3 arch" thật hay
>   riscv64 + 18? `exec(path)` hoãn sang `KT-422` (FS còn ở kernel); thêm `WxViolation(4)`/
>   `NotEnoughMemory(9)` vào `errors`; pin heap `8192` giữ nguyên nhưng đổi nguồn?
>
> Tạm thời **không mở** `KT-419`/`419b`/`420c` cho tới khi Agent 0 trả lời (đúng Quy tắc 2.5 + ngân sách);
> trong lúc chờ tôi chạy T2/heavy trên `main` và mở `KT-417k` khi được duyệt (kèm quyết định mục 2).
>
> **Cập nhật 2026-12-01 09:42 JST (`D2-268`)**: **KHÔNG CÒN BẤT KỲ MỤC BLOCKED KỸ THUẬT HAY CHỜ DUYỆT NÀO!**
> **`KT-417i`** (`fb9ba7a0` / `37c1e40`) đã **thẩm định độc lập trên mã nguồn** (**170/170** test `vifast-core` PASS,
> mọi tệp `< 1.500` LOC, pin `179.824 B` không đổi, T1 PASS `85/69/16/0` — giữ `READY` chờ **T2 Cao điểm 1
> `10:00–13:00 JST`** đúng §6.1). Đồng thời Agent 0 đã **rà mã tiền thi công sâu** cho chuỗi cắt đổi cuối và
> **gỡ trước 4 bẫy chết người** (chống split-brain `user/load` ↔ 7 suite ktest U-mode, bẫy `satp`/physmap trên
> `UserMemAccess::arch_vm()`, bẫy self-deadlock `resolve_addr` trong `with_machine`, và `CNode.Revoke` trong
> `invoke.rs:1005`), tinh chỉnh ranh giới cắt đổi thành **3 bước 0 split-brain ≤ 3 h**:
> **`KT-417j`** (lõi + `a64`/`x64` 100 % + `KernelRootArchVm` + `resolve_addr`/`trap` qua `satp` + 5 ktest độc lập)
> → **`KT-417k`** (cắt đổi nguyên tử toàn bộ U-mode `rv` + 7 ktest U-mode, `aobj::machine()` `78→0`)
> → **`KT-417l`** (phá dỡ động cơ cũ + `git rm core_foreign.rs` + B7 = 0, khép **100 % Chặng 2**!).
> Toàn bộ chương trình Đại tu Kiến trúc nằm tại [`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md)
> (**59 task** trong dải `KT-400..KT-424`: **47 DONE [79,7 %; 48/59 = 81,4 % ngay sau T2 `KT-417i` lúc `10:00 JST`]**,
> **1 READY** [`KT-417i` chờ T2], **11 BLOCKED** thuần theo DAG).
> Toàn bộ mục lịch sử vòng 1 → vòng 25 nằm nguyên văn tại
> [`archive/BLOCKED-chu-ky-1.md`](archive/BLOCKED-chu-ky-1.md) — **đọc-only**.

## 1. Mục BLOCKED kỹ thuật đang mở

**Không có chặn thiết kế hoặc chặn chờ duyệt** (toàn bộ 11 task `BLOCKED` trong `QUEUE.md` chỉ chờ phụ thuộc DAG: `KT-417j`, `KT-417k`, `KT-417l`, `KT-419`, `KT-419b`, `KT-420c`, `KT-421`, `KT-422`, `KT-423`, `KT-423b`, `KT-424`).

## 1b. Phán quyết & Rà mã Tiền thi công Agent 0 `D2-268` (2026-12-01 09:42 JST — Thẩm định `KT-417i` & Gỡ 4 bẫy cắt đổi `KT-417j`/`k`/`l`)

| # | Phát hiện trực tiếp từ mã nguồn (`37c1e40`) | Phán quyết & Chỉ dẫn Agent 0 (`D2-268`) | Áp vào Task |
|---|---|---|---|
| **1** | **`KT-417i` (`fb9ba7a0`)**: T1 PASS `85/69/16/0`, `vifast-core` 170/170 PASS, pin `179.824 B` | **ĐẠT THẨM ĐỊNH KỸ THUẬT — GIỮ `READY` CHỜ T2 CAO ĐIỂM 1 (`10:00 JST`)** đúng `AGENTS.md` §6.1 (T1 ≠ T2). Lưu ý chữ ký thật ở `vm/boot.rs:92,149`: `add_boot_frame(pa, size_bits: u8) -> Result<CapId>` & `add_boot_vspace(root_pa, asid: u16) -> Result<CapId>` (`asid` ∈ `1..=254`, đã gọi `push_cap` sẵn ⇒ **KHÔNG gọi `m.root_cap()`**). | **`KT-417i`** (T2 lúc `10:00 JST`) |
| **2** | **Bẫy #1 — Split-brain `user/load.rs`/`mem_bridge.rs` ↔ 7 suite ktest U-mode** | 7 tệp ktest U-mode (`ktest_{ring,capa,vfs,vfs_rig,inv,capx,ipc_rig}`) dùng chung `obj::init()`/`user/load.rs`/`mem_bridge.rs`/`UserMemAccess`. Nếu chuyển `user/load` trước 7 suite ⇒ vỡ 7/13 suite! **Tách ranh giới 0 split-brain**: `KT-417j` chỉ chuyển lõi + `a64`/`x64` (100 %) + 5 ktest **độc lập hoàn toàn** (`ktest_{obj,fault,conf,core64,bridge}` = 9 điểm); `KT-417k` chuyển **nguyên tử** toàn bộ lớp U-mode `rv` + 7 ktest U-mode (`aobj::machine()` → 0); **`KT-417l`** (mới, 2 h) phá dỡ động cơ cũ + `core_foreign.rs` + test lõi (`B7 = 0`). | **`KT-417j` → `KT-417k` → `KT-417l`** |
| **3** | **Bẫy #2 — `satp` user không có `physmap` khi gọi `UserMemAccess::arch_vm()` (`user/mem.rs:165,197`)** | Trong syscall U-mode `riscv64`, `satp` đang trỏ root user (không map `physmap`). **Bắt buộc** cài `KernelRootArchVm` trong `plat-riscv64/src/arch_vm.rs`: lưu `cur_satp = read_satp()`, chuyển về root kernel quanh `read_u64`/`write_u64` (mà `pte_load`/`pte_store` gọi), rồi trả lại `cur_satp` — **không** tra `aobj::machine()` và giữ nguyên `SUM=1` cho `put_str`/`ipc_header`. | **`KT-417j`** (cài `KernelRootArchVm`) → **`KT-417k`** (nối `arch_vm`) |
| **4** | **Bẫy #3 — Self-deadlock `UserMemAccess::resolve_addr` (`user/mem.rs:89-129`) & `classify_u_fault` (`user/trap.rs:262`)** | `resolve_addr` chạy **bên trong** khoá `core_bridge::with_machine` (`WaitAddr`/`WakeAddr`) ⇒ gọi `with_machine` sẽ **tự deadlock tức thì**! Giải pháp sạch: đọc `root_pa`/`asid` trực tiếp từ CSR `satp`, tạm `restore_kernel_root()`, walk bằng `vifast_pte::sv39::walk_with(root, va, ...)` + `PhysmapMem.pte_load`, rồi trả `satp` ⇒ **0 khoá `Machine`, 0 `aobj::machine()`**! Áp dụng cùng khuôn cho `user/trap.rs:262`. | **`KT-417j`** (−2 điểm `aobj::machine()` ngay) |
| **5** | **Bẫy #4 — `CNode.Revoke` trong `invoke.rs:1005` & `&mut dyn ArchVmOps`** | `invoke.rs:1005` đang gọi cứng `m.revoke(target, slot)`. Trong `KT-417j`, **`invoke_vm.rs` BẮT BUỘC nối đủ cả 6 phép** khi `env.arch_vm() == Some(arch)`: `Untyped.Retype` (VM), `Frame.{Map,Unmap}`, `PageTable.{Map,Unmap}`, **và `CNode.Revoke` → `m.revoke_with_vm(arch, target, slot)`** (cùng `impl PhysMem/ArchVmOps for &mut dyn ArchVmOps` hoặc `+ ?Sized`). | **`KT-417j`** |

## 2. Nợ kiến trúc còn lại (đều đã gán task có chủ trong `D2-259`..`D2-268`)

| Nợ | Trạng thái hiện tại | Task sở hữu (`D2-268`) |
|---|---|---|
| Cắt đổi hoàn toàn sang 1 Cây Cap/MDB duy nhất (xoá `vm::Machine<A>`, `VmObjHead`, `obj.rs:94`, `core_foreign.rs`, 89 `aobj::machine()`, 46 `add_foreign_object`) | `KT-417..417h` **DONE**; **`KT-417i`** đã merge `fb9ba7a0` + T1 PASS (chờ T2 `10:00 JST`); còn 3 bước 0 split-brain ≤ 3 h | **`KT-417i` (`READY` chờ T2) → `KT-417j` → `KT-417k` → `KT-417l`** |
| `Tcb.Exec(elf_frame)` 3 arch + `PageSource` thật + `MmioRegion`/`DmaBuf` an toàn (`forbid(unsafe_code)` W9) | `KT-420` + `KT-420b` DONE (`boot_abi=2` 3 trường 6 B + Ratchet Sunset `EP_NAMES ≤ 17` + `G5`) | **`KT-420c` → `KT-421..424`** |
| `IrqControl`/`IrqHandler` → `Notification` (`Q5`), cặp `IOSpace` + `Frame.{MapIo,UnmapIo}` (`virtio-iommu-pci`), đẩy sạch 21 tệp driver ra User Space | Ratchet `B1.1` giữ cứng (`23` → `15` → `10` → `2` → `0` + `kernel_service_files=2`, `forbid(unsafe_code)`) | **`KT-419` → `KT-419b` → `KT-421..423b`** |
| Tranh chấp BKL 4 hart (`KT-415`: 0 % → 39,6 % → 93,5 %) + `HartSched::next` (`store.rs:373-380`, `ObjId > 256` General) | **Ngưỡng S3 đã kích hoạt**; tham số hoá `PerHartState`/`HartSched` + khoá Per-Hart + `HartTier2` + `ipc_fastpath` `F1` | **Hậu `KT-424` (#1 `S3`/`F1`)** |
| Nhánh chết `cfg!(feature="product-net")` ở `riscv64/build.rs:206` (`KT-404c`) | Giữ nguyên có chủ đích — biến mất hoàn toàn khi `KT-421` gỡ `net_svc`/`proc_net` | **`KT-421`** |

*(Toàn bộ nợ Chặng 0, Chặng 1, W5–W8f, **100 % nợ audit cổng**, console nguyên tử `aarch64` `KT-408g`, và **deadlock `CR4.SMAP=1` `x86_64 -cpu max` `KT-418d`** [`HARDENING_REQUIRE_FULL=1`, `soak-x86_64 -cpu max 600/600`] đã **ĐÓNG SẠCH** dưới T2 PASS `84/84` @ `ec10c46d`!)*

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
- Chương trình Đại tu Kiến trúc ([`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md), cập nhật `D2-268`): đã **`DONE` 47/59 task** (**48/59 = 81,4 %** ngay sau T2 Cao điểm 1 cho `KT-417i` @ `10:00 JST`!). Cao điểm 1 (`10:00–13:00 JST`): Lead chạy T2 `main` cho `KT-417i` → Khe thấp điểm trưa (`13:00–15:00 JST`): mở **`KT-417j`** (0 split-brain!) → Cao điểm 2 (`15:00–19:00 JST`): T2 `KT-417j` → Thấp điểm chính (`19:00–10:00 JST +1`): **`KT-417k` → `KT-417l` (khép 100 % Chặng 2!) → `W8h` (`KT-419`) → `W8i` (`KT-419b`) → `W8j` (`KT-420c`)** — không còn cửa sổ nào bị treo chờ duyệt.

## 5. Lịch sử

[`archive/BLOCKED-chu-ky-1.md`](archive/BLOCKED-chu-ky-1.md) giữ nguyên văn: bảng REVIEW vòng 1; bảng
`BLOCKED` theo `PATCH-BRIEF` §1; `YC-01..YC-18`; dòng ViScript; `KT-67`; `KT-74`; `KT-75`; `KT-76`/S1;
`KT-78`; `KT-77a`; ghi chú phối hợp `KT-80`; vá `KT-77a` sau review.
