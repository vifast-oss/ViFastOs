# BLOCKED — ViFastOs v2

Người ghi: **Agent 2** dòng OS (Agent 0 đồng bộ bảng phán quyết khi ban hành `D2-*`). Mỗi mục: task, lý do, chặn bởi ai/cái gì, cần gì để mở.
Quy tắc 2.5: kẹt **hai lần** cùng một ý ⇒ ghi vào đây, **đổi nhánh**, không thử lần ba.

> **Cập nhật 2026-11-30 06:00 UTC (`D2-266`)**: **không còn bất kỳ task nào bị chặn kỹ thuật hay chờ duyệt**;
> Đợt **`W8d/e`** (**`KT-417f`**, **`KT-417g`**, **`KT-408g`** — merge `spike/integration` vào `main` @ `f55cbef4`)
> đã chính thức chốt **`DONE`** dưới **T2 PASS `84/84 failed=0` trên `main`** (`811,4 s`) và kiểm chứng trực tiếp
> `footprint = 179.824 B` (`parts=30`, `padding=1`, `Meta=48`), `kt417g_tests` `3/3`, `pl011.rs` an toàn panic.
> Đợt **`W8f`** mở **`READY` NGAY** (**2 slot song song, 0 % chồng tệp, 0 chạm `spec/`**: **`KT-417h`** ∥ **`KT-418d`**)
> kèm **bản đồ tiền thi công rà trực tiếp trên mã nguồn** từ Agent 0 (đã chỉ đích danh cả **4 điểm SMAP `US=1`** của `KT-418d`
> và **3 bẫy cấu trúc** của `KT-417h`) để mở ngay lúc **`10:00 UTC`** (Thấp điểm chính `0,5×`, sau khi Lead chạy Miri
> trong Cao điểm 2 `06:00–10:00 UTC`!).
> Toàn bộ chương trình Đại tu Kiến trúc nằm tại [`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md)
> (**56 task** trong dải `KT-400..KT-424`: **45 DONE [80,4 %]**, **2 READY**, **9 BLOCKED** thuần theo DAG;
> Chặng 2 đạt **22/25 DONE** — chỉ còn đúng `KT-417h`, `KT-418d`, `KT-417i` là khép trọn Chặng 2!).
> Toàn bộ mục lịch sử vòng 1 → vòng 25 nằm nguyên văn tại
> [`archive/BLOCKED-chu-ky-1.md`](archive/BLOCKED-chu-ky-1.md) — **đọc-only**.

> **Đợt `W8f` XONG (`2026-11-30 11:25 UTC`)**: **`KT-417h`** (`feat/kt417h` @`ad5d27a6`) + **`KT-418d`**
> (`fix/kt418d` @`32f0e42b`) đã merge `--no-ff` vào `main` = **`ec10c46d`**, **T2 PASS `84/84 failed=0`**
> (774,9 s) — gồm bước hardening **`x86_64 -cpu max` 50/50 TAP + marker + halt** dưới SMEP+SMAP thật
> (nợ `KT-418c` đóng, không còn `# known-blocker:`). Chờ Agent 0 lật `QUEUE` ⇒ Đại tu **47/56 = 83,9 %**,
> Chặng 2 còn đúng `KT-417i`. Chi tiết: [`JOURNAL/w8f-2026-11-30/`](JOURNAL/w8f-2026-11-30/README.md).

> **`KT-417i` (W8g) — CẦN AGENT 0 QUYẾT TRƯỚC KHI THI CÔNG (`2026-11-30 11:45 UTC`)**. Sub-agent recon
> trên `feat/kt417i` @`3721d4c0`, **0 dòng mã đã sửa** (cây sạch): task như đặc tả **vượt 3 h** (ước 8–15 h)
> và có **3 mâu thuẫn đặc tả** + **2 điểm cần cấp phép**:
>
> 1. **B1 — hợp đồng `SyscallEnv<S>`** (`KT-417g`): hook chỉ nhận `&mut S::Vm`, không có `caps`/`Meta`/`arch`,
>    nhưng engine mới (`retype_vm`/`vm_map`… trên `Machine<S,O>`) cần cả ba; hook chạy trong vùng găng
>    `with_machine` nên **không** được gọi lại. ⇒ cần **mở rộng hợp đồng** (đề xuất `SyscallEnv::with_arch_vm`)
>    hoặc truyền `&mut Machine` — **đổi hợp đồng kiến trúc, phải Agent 0 duyệt**.
> 2. **B4 — neo object boot**: `add_boot_frame`/`add_boot_vspace` chưa có trong core; `VmTables` chỉ 4 khe
>    Untyped; `ArchVmOps` **chỉ riscv64** cài; "VSpace giả" a64/x64 (`0x338b_5653`) không phải PA. ⇒ cần
>    quyết chính sách (khe Untyped boot + stub `ArchVmOps` cho a64/x64).
> 3. **B2/B3 — mô hình cap & `foreign_key`**: `vm::CapId(u16)` 0-based tái dùng vs core `CapId` 1-based
>    không tái dùng; `foreign_key` đang là **danh tính VSpace** cho đường `satp` (`user_run.rs:334`). Bỏ key
>    phải có danh tính core thay thế — đổi hành vi, cần quyết.
> 4. **B6 — cấp phép sửa evidence**: harness ghim số cứng (`ktest.sh:608` `bytes=179824 parts=30`,
>    `:609/:610` `objects/caps`, `:626` `key=0x… resolve=1`, `:681` slot ids). Một cây duy nhất **đổi** các
>    số này ⇒ phải sửa kỳ vọng (trái §4.2 nếu không được duyệt tường minh, kèm before/after).
> 5. **B7 — phạm vi grep DoD**: literal `v2/` = 0 là **bất khả thi** vì `v2/agent/**` (cấm sửa) chứa
>    35 `aobj::machine()`, 42 `core_foreign`, 16 `add_foreign_object`, 11 `foreign_key`, 16 `static mut MACHINE`,
>    11 `VmObjHead`. Đề nghị phạm vi **`v2/kernel/vifast-*/src/`**; `static mut MACHINE` chỉ tiêu `obj.rs:94`
>    (5 chỗ `.corespace` của core là kiến trúc KT-61/KT-339a/KT-341, không xoá).
>
> **Đề xuất tách (QD §5.1)**: **`KT-417i-a`** (1,5–2 h) hoàn tất API core + `add_boot_frame/vspace` + test host,
> không đụng call-site ⇒ `vifast-core` xanh, `Machine` vẫn 179.824; **`KT-417i-b`** (3–4 h) migrate đường sản
> phẩm riscv64 + `panel SyscallEnv` + boot a64/x64; **`KT-417i-c`** (3–4 h) migrate 13 suite ktest + xoá
> `vm::Machine<A>`/`VmObjHead`/`core_foreign.rs`/`static mut MACHINE` + 4 grep scoped = 0 + T1/T2.
> Chi tiết + bảng call-site/engine cũ: báo cáo sub-agent (bản đầy đủ trong phiên) và journal W8f.
>
> **Lead đã chạy thêm SPIKE `KT-417i-b-proto`** (nhánh `spike/kt417i-b-proto` @ `2a136fd4`, **T1 PASS `85/69/16/0`**,
> 769,0 s) — nguyên mẫu 2 nút chặn, **0 đụng 89 call-site**, pin 0 đổi (`Machine` 179.824 B):
> - **B1**: `SyscallEnv::with_arch_vm(&mut Machine<S>, &mut dyn ArchVmOps)` **có thân default `NotSupported`**
>   ⇒ **19 impl cũ không phải sửa**; 1 override riscv64 chạy `Untyped.Retype`+Frame **trên chính `&mut Machine`**,
>   không `with_machine`/`aobj::machine()` (test chứng minh `lock_entries=1, reentries=0`). Khuyến nghị: dùng
>   `arch_vm() -> Option<&mut dyn ArchVmOps>` (default `None`) để **0 call-site `dispatch` phải sửa**.
> - **B4**: `add_boot_frame`/`add_boot_vspace` dùng `Meta{untyped=None, offset=PA}` + `VmObjMeta` thật,
>   **không cần khe Untyped thứ 5** (vẫn 4), a64/x64 trả `NotSupported` tường minh; 3 ca host + revoke sạch.
>   Điều kiện: i-b phải sửa **5 điểm `vm_map`** cho nhánh Frame boot.
> - Chi tiết + 2 khuyến nghị: [`JOURNAL/spike-kt417i-b/`](JOURNAL/spike-kt417i-b/README.md) (README nằm trên nhánh
>   spike; bản trên `main` có log T1).
>
> **Lead đã chạy SPIKE `KT-417i-a`** (nhánh `spike/kt417i-a` @ `35f296d9`): **ĐÃ XONG, T1 PASS `85/69/16/0`**
> (764,4 s) — chỉ **thêm** API core còn thiếu (`retype_vm_cap`, `revoke_cap_with_vm`, `protect`,
> `counts`/`obj_stats`/`check_objmem_stats`, 10 truy vấn, `read/write_phys_u64`, `drain_flushes`), `+593` dòng
> `vm/compat.rs` + 810 dòng test (8 ca); pin **không đổi** (`Machine` 179.824 B); **0** đụng call-site.
> Chi tiết [`JOURNAL/spike-kt417i-a/`](JOURNAL/spike-kt417i-a/README.md). Không hợp nhất khi chưa có quyết định;
> nếu Agent 0 duyệt tách `i-a` thì nhánh này là bản thi công sẵn cho phần API.

## 1. Mục BLOCKED kỹ thuật đang mở

**Không có chặn thiết kế hoặc chặn chờ duyệt** (toàn bộ 9 task `BLOCKED` trong `QUEUE.md` chỉ chờ phụ thuộc DAG: `KT-417i`, `KT-419`, `KT-419b`, `KT-420c`, `KT-421`, `KT-422`, `KT-423`, `KT-423b`, `KT-424`).

## 1b. Phán quyết & Tối ưu Tiền thi công Agent 0 `D2-266` (2026-11-30 06:00 UTC)

| # | Mục / Phát hiện trực tiếp từ mã nguồn | Phán quyết & Chỉ dẫn Agent 0 (`D2-266`) | Task & Khung giờ |
|---|---|---|---|
| **1** | Merge `spike/integration` @ `f55cbef4` + T2 `main` PASS `84/84` | **CHỐT `DONE` 3/3**: lật `KT-417f`, `KT-417g`, `KT-408g` → `DONE` (**45/56 = 80,4 %** Đại tu); xác nhận trực tiếp `footprint` `179.824 B` (`parts=30`, `padding=1`), `tls_tests` `khop=1 duoi_pin=1`, `kt417g_tests` `3/3`, và `pl011.rs` an toàn panic | `KT-417f`, `KT-417g`, `KT-408g` = **`DONE`** |
| **2** | Khung Cao điểm 2 (`06:00–10:00 UTC`, `2×`, 0 token LLM) | Lead chạy `./v2/bin/v2 nightly --step miri` trên `main` (`f55cbef4`, cùng `build-inputs`) để hoàn thiện bằng chứng nặng cho thay đổi `vifast-core`; **không** mở sub-agent mới trong `06:00–10:00 UTC` (`D2-256`) | Lead chạy **Miri** ngay ở Cao điểm 2 |
| **3** | Rà mã tiền thi công **`KT-417h`** — 3 bẫy đã gỡ trước | **(a) Giữ nguyên `Machine::retype`** (`lifecycle.rs:54` vẫn trả `NotSupported` cho VM để bảo toàn 100 % parity L1 với `vifast-sim` 400k seed); cài API riêng `add_vm_untyped`, `retype_vm(..., arch: &mut impl ArchVmOps)`, `vm_{map,unmap,pt_map,pt_unmap,walk}`, `revoke_with_vm(..., arch)` (giữ `Machine::revoke` ⇒ `mut-state-before-cap` KILLED); **(b) Ghép 1 `Untyped` qua `Meta.region = Some(r)` + `vm.untypeds[u_idx].object = u_obj_idx as u16`** (0 byte tăng ở `Meta`/`VmTables`/`Machine`, 1 MDB tree thu hồi sạch 4 loại + reset cả 2 watermark); **(c) Chặn fail-closed `vs_idx < usize::from(VS_NONE)` (`255`)** cho `VmObjMeta.owner: u8` | **`KT-417h` (`READY`, W8f Slot 1, mở `10:00 UTC`)** |
| **4** | Rà mã tiền thi công **`KT-418d`** — đã định vị đủ **4 điểm SMAP `US=1`**! | **(a) Thủ phạm gốc deadlock sau TAP 13**: `plat-x86_64/src/syscall_env.rs:337-342` (`X86_64Env::put_str`) gọi `asm::read_u8(ptr + index)` trên VA user **không có `UserAccess::begin()`** trong lúc đang giữ `com::COM1.lock()` ⇒ `#PF` cố in COM1 ⇒ tự deadlock ngay cả `-smp 1`! Vá chuẩn: chép từng khối `[u8; 128]` dưới `UserAccess::begin()`, `drop` (`clac`), **rồi mới** khoá `COM1` để ghi/capture; **(b) 3 điểm SMAP ẩn kế sau TAP 13**: `kbin-x86_64/src/tlbshoot.rs:182,183,282` (`TLB_VA`/`CHAIN_VA` là `Perms::USER_RW`) và `plat-x86_64/src/ipi.rs:819` (`MODE_OBSERVE` đọc `va` trong handler IPI) — bọc `UserAccess::begin()` + kiểm `CR4.SMAP` trên AP; **(c) Lật mặc định `HARDENING_REQUIRE_FULL=1`** ở `hardening-max.sh` + `V2_X64_CPU=max soak-x86_64.sh --smoke` PASS | **`KT-418d` (`READY`, W8f Slot 2, mở `10:00 UTC`, 0 % chồng tệp `KT-417h`)** |

## 2. Nợ kiến trúc còn lại (đều đã gán task có chủ trong `D2-259`..`D2-266`)

| Nợ | Trạng thái hiện tại | Task sở hữu (`D2-266`) |
|---|---|---|
| Bảng VM thứ hai (`vm::Machine<A>`, `VmObjHead`, `static mut MACHINE`, `core_foreign.rs`) + 89 `aobj::machine()` + F4 | `KT-417..417g` **DONE** (`Machine = 179.824 B`, hook `&mut S::Vm` trên `main`); còn đúng 2 bước lõi (`417h`) → cắt đổi (`417i`) | **`KT-417h` (`READY`) → `KT-417i`** |
| Deadlock `CR4.SMAP=1` trên `x86_64 -cpu max` (đã chỉ đích danh 4 điểm `US=1` ở `syscall_env.rs:339`, `tlbshoot.rs:182/183/282`, `ipi.rs:819`) | Mở `READY` chạy song song `KT-417h` ở W8f (0 % chồng tệp, 0 chạm `spec/`) | **`KT-418d` (`READY`)** |
| `Tcb.Exec(elf_frame)` 3 arch + `PageSource` thật + `MmioRegion`/`DmaBuf` an toàn (`forbid(unsafe_code)` W9) | `KT-420` + `KT-420b` DONE (`boot_abi=2` 3 trường 6 B + Ratchet Sunset `EP_NAMES ≤ 17` + `G5`) | **`KT-420c` → `KT-421..424`** |
| `IrqControl`/`IrqHandler` → `Notification` (`Q5`), cặp `IOSpace` + `Frame.{MapIo,UnmapIo}` (`virtio-iommu-pci`), đẩy sạch 21 tệp driver ra User Space | Ratchet `B1.1` giữ cứng (`23` → `15` → `10` → `2` → `0` + `kernel_service_files=2`, `forbid(unsafe_code)`) | **`KT-419` → `KT-419b` → `KT-421..423b`** |
| Tranh chấp BKL 4 hart (`KT-415`: 0 % → 39,6 % → 93,5 %) + `HartSched::next` (`store.rs:373-380`, `ObjId > 256` General) | **Ngưỡng S3 đã kích hoạt**; tham số hoá `PerHartState`/`HartSched` + khoá Per-Hart + `HartTier2` + `ipc_fastpath` `F1` | **Hậu `KT-424` (#1 `S3`/`F1`)** |
| Nhánh chết `cfg!(feature="product-net")` ở `riscv64/build.rs:206` (`KT-404c`) | Giữ nguyên có chủ đích — biến mất hoàn toàn khi `KT-421` gỡ `net_svc`/`proc_net` | **`KT-421`** |

*(Toàn bộ nợ Chặng 0, Chặng 1, W5–W8e, **100 % nợ audit cổng** `G1`/`G2`/`G5`/`G7`/`G8`/`G9`/`G10` + `F7`/`F8`/`F12` + 7 mục `KT-417c`, và defect log UART `aarch64` `KT-408g` đã **ĐÓNG SẠCH** dưới T2 PASS `84/84` @ `f55cbef4`.)*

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
- Chương trình Đại tu Kiến trúc ([`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md), cập nhật `D2-266`): đã **`DONE` 45/56 task (80,4 %)**! Cao điểm 2 (`06:00–10:00 UTC`): Lead chạy Miri trên `main`; `10:00 UTC` (Thấp điểm chính `0,5×`, 15 h liên tục): mở ngay **`W8f` (`KT-417h` ∥ `KT-418d`)** rồi đi thẳng **`W8g` (`KT-417i`) → `W8h` (`KT-419`) → `W8i` (`KT-419b`) → `W8j` (`KT-420c`)** — không còn cửa sổ nào bị treo chờ duyệt.

## 5. Lịch sử

[`archive/BLOCKED-chu-ky-1.md`](archive/BLOCKED-chu-ky-1.md) giữ nguyên văn: bảng REVIEW vòng 1; bảng
`BLOCKED` theo `PATCH-BRIEF` §1; `YC-01..YC-18`; dòng ViScript; `KT-67`; `KT-74`; `KT-75`; `KT-76`/S1;
`KT-78`; `KT-77a`; ghi chú phối hợp `KT-80`; vá `KT-77a` sau review.
