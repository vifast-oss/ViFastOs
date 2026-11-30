# BLOCKED — ViFastOs v2

Người ghi: **Agent 2** dòng OS (Agent 0 đồng bộ bảng phán quyết khi ban hành `D2-*`). Mỗi mục: task, lý do, chặn bởi ai/cái gì, cần gì để mở.
Quy tắc 2.5: kẹt **hai lần** cùng một ý ⇒ ghi vào đây, **đổi nhánh**, không thử lần ba.

> **Cập nhật 2026-11-30 (`D2-265`)**: **không còn bất kỳ task nào bị chặn kỹ thuật hay chờ duyệt**;
> Đợt `W8c` (**`KT-417e`**, **`KT-408f`**, **`KT-420b`** + Lead wiring) đã chốt **`DONE`** dưới **T2 PASS `84/84` @ `d04f3c9f`**
> (nợ audit `G1`/`G2`/`G5`/`G7`/`G8`/`G9`/`G10` + `F7`/`F8`/`F12` + 7 mục `KT-417c` đóng **100 %**).
> Toàn bộ 3 spike + nhánh hợp nhất **`spike/integration` @ `2f30e7b4`** (**`KT-417f`**, **`KT-417g`**, **`KT-408g`** — đổi mã đúng chuẩn khỏi `KT-424`)
> đã được **Agent 0 PHÊ DUYỆT ĐỂ MERGE NGAY TRONG CAO ĐIỂM 1 (`01:00–04:00 UTC` Thứ 2, 0 token LLM)** kèm **T2 trên `main`**.
> Đồng thời tách chủ động `KT-417h` thành **`KT-417h` → `KT-417i`** (giữ cứng `≤ 3 h`), mở mới **`KT-418d`** (`READY`, 0 % chồng tệp với `KT-417h` — đóng dứt điểm deadlock `CR4.SMAP` trên `-cpu max` và mở `HARDENING_REQUIRE_FULL=1`),
> và **cấp quyền thực thi liên tục không chờ duyệt thêm** cho đường băng **`W8f` (`KT-417h` ∥ `KT-418d`) → `W8g` (`KT-417i`) → `W8h` (`KT-419`) → `W8i` (`KT-419b`) → `W8j` (`KT-420c`)**!
> Toàn bộ chương trình Đại tu Kiến trúc nằm tại [`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md)
> (**56 task** trong dải `KT-400..KT-424`: **42 DONE**, **3 READY**, **11 BLOCKED** thuần theo DAG; ngay sau khi merge `spike/integration` + T2 trên `main` sẽ là **45/56 = 80,4 % DONE**).
> Toàn bộ mục lịch sử vòng 1 → vòng 25 nằm nguyên văn tại
> [`archive/BLOCKED-chu-ky-1.md`](archive/BLOCKED-chu-ky-1.md) — **đọc-only**.

> **Đã thực thi (`2026-11-30 01:40 UTC`)**: `spike/integration` (`2f30e7b4`) **đã merge `--no-ff` vào `main`**
> (`af435ad3 →` **`f55cbef4`**, 0 xung đột) và **T2 `gate --fast` trên `main` PASS `84/84 failed=0`** (811,4 s,
> 01:18:05–01:31:39 UTC) ⇒ **`KT-417f` + `KT-417g` + `KT-408g` đạt `DONE`** (chờ Agent 0 lật `QUEUE`).
> Chi tiết + kiểm đường `PANIC`/`halt`: [`JOURNAL/merge-d2-265-2026-11-30/`](JOURNAL/merge-d2-265-2026-11-30/README.md).
> Các mục §0c–§0g dưới đây **đã đóng** (giữ làm lịch sử).

## 1. Mục BLOCKED kỹ thuật đang mở

**Không có chặn thiết kế hoặc chặn chờ duyệt** (toàn bộ 11 task `BLOCKED` trong `QUEUE.md` chỉ chờ phụ thuộc DAG: `KT-417g` [đã nằm trong `spike/integration`], `KT-417h`, `KT-417i`, `KT-419`, `KT-419b`, `KT-420c`, `KT-421`, `KT-422`, `KT-423`, `KT-423b`, `KT-424`).

## 1b. Phán quyết Agent 0 `D2-265` (2026-11-30) — ĐÃ CHỐT 100 % MỌI MỤC CHỜ DUYỆT TỪ 2026-11-29

| # | Yêu cầu / Spike chờ duyệt | Phán quyết Agent 0 (`D2-265`) | Task & Hành động |
|---|---|---|---|
| **1** | Đợt `W8c` (`KT-417e`, `KT-408f`, `KT-420b` + Lead wiring) | **CHỐT `DONE` 3/3**: T2 PASS `84/84` @ `d04f3c9f` (bước 88 `product-riscv64` XANH 34,9 s), L1-full 400k, Miri, mutants 36/36, soak-rv 1000/1000, soak-x64 600/600, 3 ảnh sản phẩm, Lead review 0 defect. Nợ audit cổng đóng **100 %** | `KT-417e`, `KT-408f`, `KT-420b` = **`DONE`** |
| **2** | `spike/kt417f` @ `c6fd9f0b` (3 điểm xác nhận: pin thứ 3 `tls_tests.rs`, 2 trần General mới, 8 B trong `vm_obj_meta`) | **DUYỆT ĐẦY ĐỦ**: (i) giữ đại số có dấu `+7.400 B` trong `tls_tests.rs` (`Machine = 179.824 B`, giữ cứng trần `184.832` [dư `5.008 B`] & `196.608` [dư `16.784 B`]); (ii) chốt trần General `[TK]`: `GENERAL_VM_BUDGET = 32 KiB` (`32.768 B`, đo `29.064 B`) & `GENERAL_MODEL_BUDGET = 640 KiB` (`655.360 B`, đo `621.696 B`) đóng M3; (iii) chấp nhận 8 B bộ đếm trong dòng `vm_obj_meta` (`5.128 = 5.120 + 8`, có assert `− 5120 == 8`, giữ `padding == 1 B`, `scalars == 311`) | **`KT-417f` (`READY`)** — merge qua `spike/integration` |
| **3** | `spike/kt417g` @ `5e8b4f1c` (phạm vi `aobj::machine()` `105→89` vs `0`) | **DUYỆT (gộp PA (a)/(b))**: phạm vi đúng về kiến trúc của `KT-417g` là `SyscallEnv<S: KernelStore = StaticStore>` + `invoke`/`release_object` nhận `&mut S::Vm` + vá 2 cặp gọi lồng `mem_bridge` (`21→6`) & `user/mem` (`3→2`) ⇒ `aobj::machine()` `105→89` + 3 ca host + đỏ-trước biên dịch; 89 điểm động cơ còn lại thuộc **`KT-417i`** (không thể về 0 ở `g` mà không vỡ pin `12.288 B`) | **`KT-417g`** — merge cùng `KT-417f` qua `spike/integration` |
| **4** | `spike/kt424-console3` @ `9693e12c` (khoá console aarch64 + nâng cấp TAP 6 `AT S1E1R`) | **DUYỆT & ĐỔI MÃ THÀNH `KT-408g`** (không trộn vào W10 `KT-424`!): duyệt `LineBuf` 256 B/hart + `UART_FLUSH` IRQ-safe (`4.776 B ≤ 8 KiB`) + khối U-mode 128 B + **nâng cấp hợp đồng TAP 6 `highentry.rs`** đo phần cứng `AT S1E1R` (`entry_ok && pc_ok && pc_high` — **chặt hơn** check cũ dễ vỡ trên `high_entry` 6.116 B, checker soak giữ nguyên 100 %, `soak-aarch64 1000/1000` × 3). Lưu ý lúc merge: xác nhận nhánh `PANIC`/`halt` không tự khoá (try_lock/bypass); dòng > 256 B chia khối ghi nhận giới hạn có văn bản | **`KT-408g` (`READY`)** — merge qua `spike/integration` |
| **5** | Nhánh hợp nhất `spike/integration` @ `2f30e7b4` (`KT-417f` + `KT-417g` + `KT-408g`) | **DUYỆT MERGE NGAY TRONG CAO ĐIỂM 1 (`01:00–04:00 UTC`, 0 token LLM)**: merge `--no-ff` vào `main` → chạy **T2 `gate --fast` trên `main` (bắt buộc §6.1)** để chứng nhận cả 3 task `DONE` (`45/56`); xếp **Miri** trên `main` ở Cao điểm 2 (`06:00–10:00 UTC`) do `vifast-core` đổi `build-inputs` (còn L1-full 400k, mutants 36/36, soak-a64 1000, soak-x64 600 tái dùng hợp lệ §6.3 nếu cây mã trùng `2f30e7b4`) | **Lead hành động ngay ở Cao điểm 1** |
| **6** | Tách chủ động `KT-417h` tránh vỡ trần 3 h | **ĐÃ CHỐT**: tách **`KT-417h`** (W8f Slot 1, 3 h — động cơ VM chạy trực tiếp trên `Machine<S,O>` qua `&mut impl ArchVmOps`, `Retype` VM ở core, `CNode.Revoke` 4 loại, đóng F4, giữ `Machine` `Copy` `179.824 B`) → **`KT-417i`** (W8g Slot 1, 3 h — xoá `vm::Machine<A>`/`VmObjHead`/`static mut MACHINE`, chuyển 89 điểm `aobj::machine()` + 3 arch `add_foreign_object` qua `add_boot_frame`/`add_boot_vspace`, `git rm core_foreign.rs`). Phụ thuộc `KT-419`/`KT-420c` chuyển sang `KT-417i` | **`KT-417h` → `KT-417i`** (đã cấp phép thực thi trước) |
| **7** | Deadlock `CR4.SMAP=1` trên `x86_64 -cpu max` (chặn `soak-x86_64-max` & `HARDENING_REQUIRE_FULL`) | **MỞ `KT-418d` (`READY` NGAY, W8f Slot 2, 2 h, 0 % chồng tệp với `KT-417h`, 0 `spec/`)**: tìm & vá deadlock `IrqMcsLock` / `stac`/`clac` sau TAP 13 dưới `CR4.SMAP=1` (tái hiện cả `-smp 1`), lật mặc định `hardening-max.sh` sang **`HARDENING_REQUIRE_FULL=1`** (đòi 50/50 TAP + marker + halt khi bật đủ SMEP+SMAP ở T2 bước 87), mở khoá `soak-x86_64 -cpu max`. Gắn `KT-408g, KT-418d` vào phụ thuộc kiểm toán cuối `KT-424` | **`KT-418d` (`READY`)** — chạy song song `KT-417h` ở W8f |

## 2. Nợ kiến trúc còn lại (đều đã gán task có chủ trong `D2-259`..`D2-265`)

| Nợ | Trạng thái hiện tại | Task sở hữu (`D2-265`) |
|---|---|---|
| Bảng VM thứ hai (`vm::Machine<A>`, `VmObjHead`, `static mut MACHINE`, `core_foreign.rs`) + 89 `aobj::machine()` + F4 | `KT-417e` DONE; `KT-417f`+`KT-417g` đã xanh trên `spike/integration` chờ Lead merge + T2 `main`; tách gọn phần lõi vs phần cắt đổi | **`KT-417f` (`READY`) → `417g` → `417h` → `417i`** |
| Log UART aarch64 chen byte (`soak-aarch64 999/1000`) + check TAP 6 `high_entry` dễ vỡ | Đã vá hoàn chỉnh trên `spike/kt424-console3` (`soak-aarch64 1000/1000` × 3), nằm trong `spike/integration` | **`KT-408g` (`READY`)** |
| Deadlock `CR4.SMAP=1` trên `x86_64 -cpu max` (chặn `soak-x86_64-max` & giữ `HARDENING_REQUIRE_FULL=0`) | Mở `READY` chạy song song `KT-417h` ở W8f (0 % chồng tệp, 0 chạm `spec/`) | **`KT-418d` (`READY`)** |
| `Tcb.Exec(elf_frame)` 3 arch + `PageSource` thật + `MmioRegion`/`DmaBuf` an toàn (`forbid(unsafe_code)` W9) | `KT-420` + `KT-420b` DONE (`boot_abi=2` 3 trường 6 B + Ratchet Sunset `EP_NAMES ≤ 17` + `G5`) | **`KT-420c` → `KT-421..424`** |
| `IrqControl`/`IrqHandler` → `Notification` (`Q5`), cặp `IOSpace` + `Frame.{MapIo,UnmapIo}` (`virtio-iommu-pci`), đẩy sạch 21 tệp driver ra User Space | Ratchet `B1.1` giữ cứng (`23` → `15` → `10` → `2` → `0` + `kernel_service_files=2`, `forbid(unsafe_code)`) | **`KT-419` → `KT-419b` → `KT-421..423b`** |
| Tranh chấp BKL 4 hart (`KT-415`: 0 % → 39,6 % → 93,5 %) + `HartSched::next` (`store.rs:373-380`, `ObjId > 256` General) | **Ngưỡng S3 đã kích hoạt**; tham số hoá `PerHartState`/`HartSched` + khoá Per-Hart + `HartTier2` + `ipc_fastpath` `F1` | **Hậu `KT-424` (#1 `S3`/`F1`)** |
| Nhánh chết `cfg!(feature="product-net")` ở `riscv64/build.rs:206` (`KT-404c`) | Giữ nguyên có chủ đích — biến mất hoàn toàn khi `KT-421` gỡ `net_svc`/`proc_net` | **`KT-421`** |

*(Toàn bộ nợ Chặng 0, Chặng 1, W5–W8c và **100 % nợ audit cổng** `G1`/`G2`/`G5`/`G7`/`G8`/`G9`/`G10` + `F7`/`F8`/`F12` + 7 mục `KT-417c` MINOR/NIT đã **ĐÓNG SẠCH** dưới T2 PASS `84/84` @ `d04f3c9f`.)*

## 3. Giới hạn có văn bản (không phải chặn)

- **`KT-75`** — ca âm `flush` là **mô hình cache** (QEMU ghi thẳng file ảnh), không phải mất dữ liệu thật;
  `ktest-persist` không nằm trong matrix vì một pha là hai boot trên cùng ảnh đĩa. Chi tiết: archive §KT-75,
  `v2/docs/k6-persist.md`.
- **`KT-78`** — harness QEMU phụ thuộc `perl` cho `setpgrp` (fail-closed nếu thiếu); `loadavg` chỉ là
  lưới phụ, bộ đếm QEMU mới là detector chính. Chi tiết: archive §KT-78, `v2/docs/k6-harness.md` §7.
- **`KT-408g`** — dòng UART aarch64 dài > 256 B bị chia khối (không có call site kernel nào ở đường soak in > 256 B).
- **Phụ lục `nightly --all`** (`JOURNAL/heavy-20261129/README.md`) — hiện tượng 1 lượt chỉ chạy 3 bước chưa tái hiện được (`--dry-run` đúng 10 dòng); nếu tái diễn, Lead được phép thêm kiểm cứng đếm dòng `plan.tsv` trong `v2/bin/**` theo `D2-253`.

## 4. Chuyển tiếp theo lịch (không phải chặn)

- Kế hoạch phát hành `KT-348` (`v2.0`) đã được **huỷ bỏ (`superseded`, `D2-259`)** theo chỉ đạo của người điều phối.
- Chương trình Đại tu Kiến trúc ([`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md), cập nhật `D2-265`): đã **`DONE` 42/56 task** (sau khi Lead merge `spike/integration` + T2 `main` ở Cao điểm 1 sẽ đạt **45/56 = 80,4 %**!). Đường băng `W8f` (`KT-417h` ∥ `KT-418d`) → `W8g` (`KT-417i`) → `W8h` (`KT-419`) → `W8i` (`KT-419b`) → `W8j` (`KT-420c`) đã được **cấp phép thực thi trước** — không còn cửa sổ nào bị treo chờ duyệt.

## 5. Lịch sử

[`archive/BLOCKED-chu-ky-1.md`](archive/BLOCKED-chu-ky-1.md) giữ nguyên văn: bảng REVIEW vòng 1; bảng
`BLOCKED` theo `PATCH-BRIEF` §1; `YC-01..YC-18`; dòng ViScript; `KT-67`; `KT-74`; `KT-75`; `KT-76`/S1;
`KT-78`; `KT-77a`; ghi chú phối hợp `KT-80`; vá `KT-77a` sau review.
