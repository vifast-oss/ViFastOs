# BLOCKED — ViFastOs v2

Người ghi: **Agent 2** dòng OS (Agent 0 đồng bộ bảng phán quyết khi ban hành `D2-*`). Mỗi mục: task, lý do, chặn bởi ai/cái gì, cần gì để mở.
Quy tắc 2.5: kẹt **hai lần** cùng một ý ⇒ ghi vào đây, **đổi nhánh**, không thử lần ba.

> **Cập nhật 2026-11-30 23:15 UTC (`D2-267`)**: **KHÔNG CÒN BẤT KỲ MỤC BLOCKED KỸ THUẬT HAY CHỜ DUYỆT NÀO!**
> Đợt **`W8f`** (**`KT-417h`** + **`KT-418d`** — merge `--no-ff` vào `main` @ `ec10c46d`) đã chính thức chốt **`DONE`**
> dưới **T2 PASS `84/84 failed=0`** (`774,9 s`, gồm **`x86_64 -cpu max` 50/50 TAP + marker + halt** dưới SMEP+SMAP
> thật với `HARDENING_REQUIRE_FULL=1`), **L1-medium 10k**, **L1-full 400k**, **`mutants --all` 36/36 KILLED**,
> **Miri PASS `7493 s` (`dirty=0`)**, **`soak-aarch64 1000/1000`**, **`soak-x86_64 600/600`**, và lần đầu tiên đo được
> **`soak-x86_64 -cpu max 600/600 lỗi=0`**!
> Agent 0 đã giải quyết dứt điểm **toàn bộ 5 nút chặn `B1` / `B4` / `B2-B3` / `B6` / `B7`** của `KT-417i`, **tách chuẩn
> đúng regex `^KT-[0-9]+[a-z]?$` thành 3 task ≤ 3 h** (**`KT-417i`** [`READY` NGAY — gộp sẵn 2 spike `35f296d9` +
> `2a136fd4`!] → **`KT-417j`** → **`KT-417k`**), và cấp đường băng liền mạch tới hết `W8j`!
> Toàn bộ chương trình Đại tu Kiến trúc nằm tại [`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md)
> (**58 task** trong dải `KT-400..KT-424`: **47 DONE [81,0 %]**, **1 READY** [`KT-417i`], **10 BLOCKED** thuần theo DAG;
> Chặng 2 đạt **24/27 DONE** — chỉ còn chuỗi cắt đổi cuối `KT-417i → KT-417j → KT-417k` là khép **100 % Chặng 2**!).
> Toàn bộ mục lịch sử vòng 1 → vòng 25 nằm nguyên văn tại
> [`archive/BLOCKED-chu-ky-1.md`](archive/BLOCKED-chu-ky-1.md) — **đọc-only**.

## 1. Mục BLOCKED kỹ thuật đang mở

**Không có chặn thiết kế hoặc chặn chờ duyệt** (toàn bộ 10 task `BLOCKED` trong `QUEUE.md` chỉ chờ phụ thuộc DAG: `KT-417j`, `KT-417k`, `KT-419`, `KT-419b`, `KT-420c`, `KT-421`, `KT-422`, `KT-423`, `KT-423b`, `KT-424`).

## 1b. Phán quyết Agent 0 `D2-267` (2026-11-30 23:15 UTC — Chốt W8f `DONE` & Đóng sạch 5 nút chặn `KT-417i`)

| # | Nút chặn / Báo cáo từ Lead (`8cb9b88`) | Phán quyết chính thức Agent 0 (`D2-267`) | Áp vào Task |
|---|---|---|---|
| **1** | Đợt **`W8f`** (`KT-417h` + `KT-418d` @ `ec10c46d`) + đủ bộ heavy §6.3 | **CHỐT `DONE` 2/2**: lật `KT-417h` & `KT-418d` → `DONE` (xác nhận trực tiếp `kt417h_tests` 4/4, `footprint` 6/6 = `179.824 B`, `T2 84/84`, `soak-x86_64 -cpu max 600/600`!). **Nút thắt #11 hoàn tất 100 %!** | `KT-417h`, `KT-418d` = **`DONE`** |
| **2** | **Tách task `KT-417i` (vượt 3 h)** & quy tắc đặt mã `vifast-agentctl` | **TỪ CHỐI** tên sai regex `KT-417i-a`/`i-b`/`i-c` (`^KT-[0-9]+[a-z]?$`). **DUYỆT tách 3 task ≤ 3 h**: **`KT-417i`** (`READY` NGAY, 2 h — gộp trọn `spike/kt417i-a` @ `35f296d9` + B1/B4 lõi từ `spike/kt417i-b-proto` @ `2a136fd4`, 0 đụng call-site) → **`KT-417j`** (3 h — đường sản phẩm + `invoke_vm` + `user_run` + sửa 5 nhánh `vm_map` Frame boot + 100 % `a64`/`x64` `add_boot_*` + 23 điểm `aobj::machine()` runtime `rv`) → **`KT-417k`** (3 h — 11 tệp ktest `rv` [66 điểm] + xoá `vm::Machine<A>`/`VmObjHead`/`obj.rs:94`/`core_foreign.rs` + B6 + B7 = 0). Chuyển phụ thuộc `KT-419` & `KT-420c` → **`KT-417k`**. | **`KT-417i` (`READY`) → `KT-417j` → `KT-417k`** |
| **3** | **B1 — Hợp đồng `SyscallEnv<S>`** | **DUYỆT khuyến nghị tối ưu**: thêm **`fn arch_vm(&mut self) -> Option<&mut dyn ArchVmOps> { None }`** vào `SyscallEnv<S>` (`ArchVmOps` đã xác nhận 100 % object-safe; hàm VM lõi nhận `&mut (impl ArchVmOps + ?Sized)`). **0 sửa `dispatch` & 0 sửa 19+ impl cũ**; `invoke_vm.rs` (tách mô-đun con giữ `invoke.rs` 1.373 < 1.500 LOC) chạy thẳng trên `&mut Machine` + `arch` (`lock_entries=1, reentries=0`, 0 `unsafe`). | **`KT-417i`** (trait) → **`KT-417j`** (`invoke_vm`) |
| **4** | **B4 — Neo object boot (`add_boot_frame` / `add_boot_vspace`) cả 3 arch** | **DUYỆT thiết kế 0 byte tăng**: `Meta{untyped: None, offset: pa}` + `VmObjMeta` thật, **KHÔNG thêm khe Untyped thứ 5** (giữ cứng `MAX_UNTYPED_SLOTS = 4`, `Machine = 179.824 B`). Bắt buộc kiểm căn trang (`pa & ((1<<bits)-1) == 0`, `root_pa & 0xfff == 0` fail-closed `InvalidArgument`); `a64`/`x64` `coretest.rs` truyền `root_pa` căn trang (`0x338b_5000`/`0x340c_5000` hoặc root thật) & trả `NotSupported` qua `arch_vm() == None` (không cần stub `ArchVmOps`). `KT-417j` sửa đủ 5 nhánh `vm_map` cho Frame boot (`Meta.untyped == None`). | **`KT-417i`** (API) → **`KT-417j`** (5 nhánh `vm_map` + 3 arch) |
| **5** | **B2/B3 — Mô hình `CapId` & xoá `foreign_key`** | **1 danh tính duy nhất = `ObjId` + `CapId` (1-based, không tái dùng) của core**: `cap_key` trả `ObjId` (0 byte thêm); `user_run.rs:333` `resolve_vspace(obj)` gọi thẳng `m.vspace_root_and_asid_by_obj(obj)` trên `Machine` duy nhất (xoá `foreign_key` + `decode_key` + `aobj::machine()`); `vm::CapId(u16)` gỡ trọn ở `KT-417k`. | **`KT-417i`** (helper) → **`KT-417j`** (`user_run`) → **`KT-417k`** (xoá `vm::CapId`) |
| **6** | **B6 — Cấp phép cập nhật bằng chứng `ktest.sh` (kèm bảng before/after)** | **Dòng 608 (`bytes=179824 parts=30`): KHÔNG ĐỔI.** Khuyến nghị giữ `ktest_core` reset `Machine` sạch ⇒ **0 đổi dòng 609/610**. **DUYỆT TƯỜNG MINH** cập nhật có bảng before/after trong `JOURNAL/kt417k-*.md` (chỉ ở `KT-417k`, giữ cứng mọi `check_*=1`/`atomic=1`/`resolve=1`): dòng `616` (`owner=obj` → `owner=core-vm`, giữ `Machine::retype` trả `NotSupported` 3/3!), dòng `626` (`key=` = `ObjId`, `obj_cap=` = core `CapId`), dòng `681` (nếu slot dịch khi bỏ `core_foreign`). | **`KT-417k`** |
| **7** | **B7 — Đính chính phạm vi `grep` tiêu chí máy** | Đính chính từ `v2/` (chứa `v2/agent/**` lịch sử) sang **`v2/kernel/`**: (1) `aobj::machine()` = **0**; (2) `core_foreign` = **0** + xoá tệp `core_foreign.rs`; (3) `add_foreign_object` = **0**; (4) `foreign_key` = **0**; (5) `VmObjHead` = **0**; (6) `static mut MACHINE` = **0 dòng ngoài `vifast-plat-*/src/core_bridge.rs`** (xoá hẳn `obj.rs:94`, giữ đúng 5 dòng `.corespace` NOLOAD của lõi duy nhất); (7) 0 `pub struct Machine<A: PhysMem>` trong `vifast-core/src/vm/`. | **`KT-417k`** |

## 2. Nợ kiến trúc còn lại (đều đã gán task có chủ trong `D2-259`..`D2-267`)

| Nợ | Trạng thái hiện tại | Task sở hữu (`D2-267`) |
|---|---|---|
| Cắt đổi hoàn toàn sang 1 Cây Cap/MDB duy nhất (xoá `vm::Machine<A>`, `VmObjHead`, `obj.rs:94`, `core_foreign.rs`, 89 `aobj::machine()`, 46 `add_foreign_object`) | `KT-417..417h` **DONE** (`Machine = 179.824 B`); 2 spike `i-a` & `i-b-proto` đã T1 PASS — chỉ còn 3 bước chuẩn ≤ 3 h | **`KT-417i` (`READY`) → `KT-417j` → `KT-417k`** |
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
- Chương trình Đại tu Kiến trúc ([`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md), cập nhật `D2-267`): đã **`DONE` 47/58 task (81,0 %)**! Lead hợp nhất ngay `KT-417i` (từ 2 spike đã T1 PASS) trước biên `00:50 UTC` → chạy T2 `main` ở Cao điểm 1 (`01:00–04:00 UTC`) → đi liền mạch **`KT-417j` → `KT-417k` (khép 100 % Chặng 2!) → `W8h` (`KT-419`) → `W8i` (`KT-419b`) → `W8j` (`KT-420c`)** — không còn cửa sổ nào bị treo chờ duyệt.

## 5. Lịch sử

[`archive/BLOCKED-chu-ky-1.md`](archive/BLOCKED-chu-ky-1.md) giữ nguyên văn: bảng REVIEW vòng 1; bảng
`BLOCKED` theo `PATCH-BRIEF` §1; `YC-01..YC-18`; dòng ViScript; `KT-67`; `KT-74`; `KT-75`; `KT-76`/S1;
`KT-78`; `KT-77a`; ghi chú phối hợp `KT-80`; vá `KT-77a` sau review.
