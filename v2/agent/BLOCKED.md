# BLOCKED — ViFastOs v2

Người ghi: **Agent 2** dòng OS (Agent 0 đồng bộ bảng phán quyết khi ban hành `D2-*`). Mỗi mục: task, lý do, chặn bởi ai/cái gì, cần gì để mở.
Quy tắc 2.5: kẹt **hai lần** cùng một ý ⇒ ghi vào đây, **đổi nhánh**, không thử lần ba.

> **Cập nhật 2026-11-28 (`D2-264`)**: **không còn bất kỳ task nào bị chặn kỹ thuật hay chờ duyệt**;
> toàn bộ 5 câu trong gói `reports/GOI-DUYET-AGENT0-2026-11-28/` cùng 4 điều chỉnh tối ưu của Agent 0
> đã được **CHỐT DỨT ĐIỂM**, đồng bộ **+7 task `DONE`** (`W7b`/`W8a`/`W8b`, gồm `KT-417c` đóng đủ 3/3 MAJOR
> bằng bằng chứng chạy thật tại `5f48f92a`+`cc405ead`), mở khoá ngay **3/4 slot song song Đợt `W8c`**
> (**`KT-417e`**, **`KT-408f`**, **`KT-420b`**, 0 % chồng tệp, 1 chủ `spec/abi.toml`).
> Toàn bộ chương trình Đại tu Kiến trúc nằm tại [`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md)
> (**53 task** trong dải `KT-400..KT-424`: **39 DONE**, **3 READY**, **11 BLOCKED** thuần theo DAG).
> Toàn bộ mục lịch sử vòng 1 → vòng 25 nằm nguyên văn tại
> [`archive/BLOCKED-chu-ky-1.md`](archive/BLOCKED-chu-ky-1.md) — **đọc-only**.

## 0b. Cập nhật 2026-11-29 — W8c đã giao, nợ audit đã đóng

- **W8c xong** (Lead thực thi theo `D2-264`, T2 PASS `84/84` @`d04f3c9f`): `KT-417e` (động cơ VM bảng rời),
  `KT-408f` (đóng `G1`/`G10` + 7 mục `KT-417c`), `KT-420b` (`BootCapLayout` v2 + Ratchet Sunset `EP_*` + `G5`
  + `# build:` a64/x64). Chi tiết: [`JOURNAL/w8c-2026-11-29.md`](JOURNAL/w8c-2026-11-29.md).
- **G1**: runner sản phẩm đã đọc uỷ quyền khoá máy đo; `product-riscv64.sh` là **bước 88 của T2** (đã xanh);
  `product-aarch64/x86_64` + `pmemsave-ring` vào `nightly --soak/--all` (phase `product`).
- **G5/G10**: đã đóng (G5 trong `KT-420b`: kỳ vọng suy từ mã, không pin tay; G10 đủ 5/5 bất biến + ca âm).
- **`KT-417c`**: 7 mục MINOR/NIT đã đóng ở `KT-408f`.
- Chờ Agent 0: lật 3 task W8c sang `DONE` và mở **`W8d` (`KT-417f`)**; không còn chặn kỹ thuật nào khác.

## 0c. Hai điểm lộ khi chạy nặng W8c (2026-11-29) — cần Agent 0 mở task

1. **Log aarch64 bị chen byte giữa các hart** (phát hiện ở soak-aarch64 `999/1000`): `pl011::write_str`
   không giữ khoá, nhiều hart in đồng thời (IPI handler, hart phụ) ⇒ thỉnh thoảng dòng bằng chứng bị
   chẻ đôi. Guest chạy đúng; đỏ là do **checker đòi một dòng**. Cần task sửa **tính nguyên tử ghi
   console** (khoá IRQ-safe hoặc buffer theo dòng) + ca âm in đa hart; **không** nới checker soak.
   Bằng chứng: [`JOURNAL/soak-aarch64-interleave-2026-11-29/`](JOURNAL/soak-aarch64-interleave-2026-11-29/).
2. **`soak-x86_64 -cpu max` không chạy được**: probe `rc=124` ngay sau TAP 13 khi `V2_X64_CPU=max` —
   đúng nợ `CR4.SMAP` + `IrqMcsLock` đã ghi trong `hardening-max.sh` (đề xuất `KT-418d`). Đây là lý do
   profile `soak-x86_64-max` của nightly chưa từng đạt 1000; **không** phải hồi quy W8c.

## 0g. **Nhánh hợp nhất 3 spike sẵn sàng** — `spike/integration` @ `2f30e7b4` (2026-11-29)

Ba spike (`KT-417f`, `KT-417g`, `KT-424`) hợp nhất **không xung đột** trên nhánh `spike/integration`;
đã chạy trên cây hợp nhất: `v2 check` rc=0, **T1 PASS `85/69/16/0`**, **T2 PASS `84/84 failed=0`**,
**L1-full 400k PASS**, **soak-aarch64 1000/1000**, **soak-x86_64 600/600**, **mutants 36/36 KILLED**. Nếu Agent 0 duyệt cả ba: merge nhánh này vào `main` → chạy **T2
trên main** là xong (bằng chứng riêng từng nhánh vẫn còn nếu duyệt từng phần). Chi tiết
[`JOURNAL/integration-spikes-2026-11-29/`](JOURNAL/integration-spikes-2026-11-29/README.md).

## 0f. Spike `KT-417g` (W8e) — **cần Agent 0 quyết phạm vi** (2026-11-29)

Nhánh **`spike/kt417g` @ `5e8b4f1c`**: hook `SyscallEnv<S>` + `invoke/release_object` nhận
`&mut S::Vm` (không `with_machine` lại), vá **2 cặp gọi lồng** `mem_bridge.rs` (21→6) / `user/mem.rs`
(3→2); **T1 PASS 85/69/16/0** + **T2 PASS 84/84 failed=0** (gồm ktest riscv64), 3 ca test mới.
**Chưa đạt `aobj::machine() == 0`**: còn **89 điểm** gọi động cơ đọc `caps`+`heads` — `VmTables`
không có hai bảng đó, nên hạ tiếp phải chạm `vm/**`/`KT-417h` hoặc nới pin 12.288 B (trái luật).

Agent 0 chọn: **(a)** `g` = hook + vá cặp lồng (89 điểm để `h` xử khi xoá `static MACHINE`); hoặc
**(b)** đổi phạm vi `g` thành "hợp đồng hook + vá cặp lồng", chuyển 105 điểm sang `h`. Chi tiết
[`JOURNAL/spike-kt417g/`](JOURNAL/spike-kt417g/README.md).

## 0e. Spike `KT-424` (khoá console aarch64) — **cần Agent 0 quyết 1 điểm** (2026-11-29)

Nhánh **`spike/kt424-console`** @ `586b9597`: buffer dòng theo hart + khoá IRQ-safe trong
`pl011::write_str` (0 đổi call site, T0 xanh, 10 ca host, ngân sách +4.776 B). **T1 ĐỎ 1 bước**
`QEMU aarch64` — nhưng không phải lỗi console: check TAP 6 `high: PC at high VA…` dùng
`(pc>>12)==(expect_va>>12)` nên **vỡ khi layout dịch** (`high_entry` từ offset 0xa80 → 0xfe4, hàm vắt
trang; text ảnh −2.476 B). Base chạy lại xanh 39/39.

**Bản đầy đủ** trên nhánh **`spike/kt424-console3` @ `9693e12c`** (gồm cả đường U-mode
`DebugPutStr`): **T1 PASS**, **T2 nhánh PASS 84/84 (failed=0)**, **soak-aarch64 1000/1000 lỗi=0**
(`BUILD_ID=839af49c38a2002c`). Chỉ còn: Agent 0 duyệt thay đổi kỳ vọng test (TAP 6) → merge →
**T2 trên main**. Chi tiết
[`JOURNAL/spike-kt424-console/`](JOURNAL/spike-kt424-console/README.md).

**Bản trước** (chưa có U-mode) nhánh **`spike/kt424-console2` @ `2720ce0f`**: TAP 6 đo
bằng phần cứng `AT S1E1R` trang chứa PC (`high_entry` = 6.116 B nên align trang **không** cứu được);
**T1 PASS 85/69/16/0** + **soak-aarch64 1000/1000 lỗi=0** (878 s, checker không nới) — hết defect
chen byte. Cần Agent 0 duyệt **thay đổi kỳ vọng test** rồi merge → **T2 trên main**. Chi tiết
[`JOURNAL/spike-kt424-console/`](JOURNAL/spike-kt424-console/README.md). Khi có quyết định: T1+T2
trên main + `soak-aarch64 1000/1000` (checker không nới) mới tính nghiệm thu.

## 0d. Spike `KT-417f` (W8d) đã sẵn sàng — chờ duyệt (2026-11-29)

Nhánh **`spike/kt417f`** @ `c6fd9f0b` (đã commit, **chưa hợp nhất**): `type Vm`/`VM_EMPTY` cho 2 store,
`Machine<S,O>` mang `vm`, `FOOTPRINT_PARTS` 30, tái neo pin 172.424→**179.824** + 10 vị trí runner;
T0/T1 xanh, **T2 nhánh PASS `84/84 failed=0`** (lượt chạy lại sạch; lượt đầu chỉ đỏ môi trường
worktree lồng). Chi tiết + số đo: [`JOURNAL/spike-kt417f.md`](JOURNAL/spike-kt417f.md).

Cần Agent 0: (1) lật `W8c` DONE + mở `W8d`; (2) xác nhận **pin byte thứ 3** `tls_tests.rs`; (3) xác
nhận 2 trần General mới chốt (`GENERAL_VM_BUDGET=32 KiB`, `GENERAL_MODEL_BUDGET=640 KiB`) và 8 B bộ
đếm nằm trong dòng `vm_obj_meta`. Khi mở: merge → **T2 trên `main`** (bắt buộc).

## 1. Mục BLOCKED kỹ thuật đang mở

**Không có chặn thiết kế hoặc chặn chờ duyệt** (toàn bộ 11 task `BLOCKED` trong `QUEUE.md` chỉ chờ phụ thuộc DAG: `KT-417f`, `KT-417g`, `KT-417h`, `KT-419`, `KT-419b`, `KT-420c`, `KT-421`, `KT-422`, `KT-423`, `KT-423b`, `KT-424`).

## 1b. Gói duyệt 2026-11-28 (5 câu chặn + 4 tối ưu Agent 0) — ĐÃ CHỐT 100 % Ở `D2-264`

| # | Yêu cầu / Phát hiện | Phán quyết Agent 0 (`D2-264`) | Task sở hữu |
|---|---|---|---|
| **1** | Tách `KT-417d` p2/2 (11 h `[ƯL]`) & vá DAG | **ĐÃ CHỐT**: chốt `KT-417d` = `DONE` (p1/2: 3/5 mục + đóng cửa sổ `spec/`); tách p2/2 thành **`KT-417e` (`READY`) → `KT-417f` → `KT-417g` → `KT-417h`** (0 chạm `spec/`); chuyển phụ thuộc `KT-419`/`KT-420c` sang `KT-417h`; vá M2 ở `e`, đóng M3 ở `f`, đóng F4 ở `h` | **`KT-417e..h`** |
| **2** | Tái neo 2 pin byte `Machine` (bảng VM tối thiểu +2.284 B > 172.544) | **ĐÃ CHỐT (KHÔNG nới trần `184.832`/`196.608`)**: giữ chứng minh `Cap == 32 B` & `caps[512] == 16.384 B`; đổi `footprint.rs:335` sang `total ≤ 184_832` **kèm `VmTables ≤ 12_288`**; tái neo `kt408_tests.rs:105` + 10 vị trí harness về cỡ mới đo | **`KT-417f`** |
| **3** | `VmObjMeta`: bảng riêng hay gộp `Meta`? | **ĐÃ CHỐT (A3)**: bảng riêng hẹp **20 B × `MAX_OBJECTS`** (`256`/`1.024`, **cấm 96**, `const` assert == 20) trong `VmTables<MAP,FLUSH,UNT,NT>`, giữ nguyên `Meta == 48 B` (0 sửa 3 pin `Meta`), tổng `≈ 179.828 B [ƯL]` (headroom `≈ 5.004 B`) | **`KT-417e` → `KT-417f`** |
| **4** | `BootCapLayout` v2 (3 hay 4 trường) + 17 `EP_*` ((a) hay (b)) + tách `KT-420b` quá tải 3 h | **ĐÃ CHỐT**: **3 trường** (`boot_abi = 2`, 6 B, 1 profile, không thêm trường 4; `IOSpace` tạo lúc chạy) + **PA (a)** giữ `proc_abi.rs` `// LEGACY` & biến `check-boot-abi.py` thành **Ratchet Sunset `EP_NAMES ≤ 17`**; tách **`KT-420b`** (`READY` ngay W8c Slot 3, 2,5 h, gồm `G5` + `# build:` a64/x64) và **`KT-420c`** (`Tcb.Exec` 3 arch + `PageSource` thật + `MmioRegion`/`DmaBuf` an toàn) | **`KT-420b` (`READY`) → `KT-420c`** |
| **5** | DoD W9 đo được (`driver_files` 23 mục, `unsafe` driver, `EntropyPool` seed) | **ĐÃ CHỐT (PA B)**: `driver_files` **23→15→10→2→0** + khoá mới **`kernel_service_files = 2`** (`{loop_svc.rs, mem_svc.rs}`, mục mới = 0, **`stale=0` sau merge**); chồng tệp có chủ đo bằng `git diff --name-only` (3 tệp dùng chung do Lead sở hữu); mọi driver U-mode giữ **`#![forbid(unsafe_code)]`** qua `MmioRegion`/`DmaBuf` (`v2/user/runtime/`); `EntropyPool` kernel giữ seed HAL (timer jitter/RDRAND/DTB `rng-seed`) | **`KT-420c` → `KT-421..424`** |
| **6** | Sửa cặp nguyên tử `KT-419` / `KT-419b` (phát hiện Agent 0 theo §4.12) | **ĐÃ CHỐT**: `Frame.MapIo(frame, iospace, iova, rights)` cần cap `IOSpace` (`ViFastOs-v2-thiet-ke.md:377`) ⇒ chuyển **`Frame.{MapIo,UnmapIo}` sang `KT-419b`** cùng `IOSpace.{Attach,Flush}`; `KT-419` tập trung `IrqControl`/`IrqHandler` → `Notification` + MMIO CPU-side (`Frame.Map` `device`) + ca âm #1 + `Q5` | **`KT-419` → `KT-419b`** |
| **7** | `KT-417c` 3 MAJOR & nợ Audit `G1`/`G5`/`G10` + 7 mục `MINOR/NIT` | **ĐÃ CHỐT**: `KT-417c` = **`DONE` ĐẦY ĐỦ** (3/3 MAJOR đã đóng thật tại `5f48f92a`+`cc405ead`, bỏ gánh nặng #0 khỏi `KT-424`); đóng **`G1` + `G10` + 7 mục doc/test `KT-417c`** bằng **`KT-408f`** (`READY` ngay W8c Slot 2, 2 h); đóng **`G5`** trong **`KT-420b`** | **`KT-408f` (`READY`), `KT-420b` (`READY`)** |

## 2. Nợ kiến trúc còn lại (đều đã gán task có chủ trong `D2-259`..`D2-264`)

| Nợ | Trạng thái hiện tại | Task sở hữu (`D2-264`) |
|---|---|---|
| Bảng VM thứ hai (`vm::Machine<M>`, `static mut MACHINE`, `core_foreign.rs`) + M2/M3/F4 | `KT-417`+`417b`+`417d` p1/2 DONE; tách sạch 4 bước tuần tự 0 chạm `spec/` | **`KT-417e` (`READY`) → `417f` → `417g` → `417h`** |
| Nợ Audit Test `G1` (4 runner sản phẩm/pmemsave: delegation khoá + `--red-selftest`), `G5` (`check_abi.py` pin tay), `G10` (`syscall_fast`) + 7 mục doc/test `KT-417c` | Mở ngay ở Đợt `W8c` song song `KT-417e`, 0 % chồng tệp | **`KT-408f` (`READY`)** & **`KT-420b` (`READY`)** |
| `BootCapLayout` v2 (`boot_abi=2`, 3 trường) + 17 `EP_*` Ratchet Sunset + `Tcb.Exec` + `MmioRegion`/`DmaBuf` + `# build:` a64/x64 | `KT-420` DONE; tách sạch 2 bước ≤ 3 h (kéo `KT-420b` lên chạy song song ngay ở W8c!) | **`KT-420b` (`READY`) → `KT-420c` → `KT-421..424`** |
| `IrqControl`/`IrqHandler` → `Notification` (`Q5`), cặp `IOSpace` + `Frame.{MapIo,UnmapIo}` (`virtio-iommu-pci`), đẩy sạch 21 tệp driver ra User Space | Ratchet `B1.1` giữ cứng (`23` → `15` → `10` → `2` → `0` + `kernel_service_files=2`, `forbid(unsafe_code)`) | **`KT-419` → `KT-419b` → `KT-421..423b`** |
| Tranh chấp BKL 4 hart (`KT-415`: 0 % → 39,6 % → 93,5 %) + `HartSched::next` (`store.rs:373-380`, `ObjId > 256` General) | **Ngưỡng S3 đã kích hoạt**; tham số hoá `PerHartState`/`HartSched` + khoá Per-Hart + `HartTier2` + `ipc_fastpath` `F1` | **Hậu `KT-424` (#1 `S3`/`F1`)** |
| Nhánh chết `cfg!(feature="product-net")` ở `riscv64/build.rs:206` (`KT-404c`) | Giữ nguyên có chủ đích — biến mất hoàn toàn khi `KT-421` gỡ `net_svc`/`proc_net` | **`KT-421`** |

*(Các nợ cũ ở Chặng 0, Chặng 1, W5–W8b & gói audit lớn đã **ĐÓNG 100 %**: dọn kho v1 `KT-400`, `BootInfo` v1 + DTB/ACPI 3 arch `KT-402/402b`, ratchet `B1.1` + `v2 mutants` **36/36 KILLED** `KT-403/408c` + khoá build ktest `f5f39f6d`, `v2/user/` + `vifast-kbuild` + 3 lockfile + `check-boot-abi` + `N-7` `KT-404/404c/404d`, W^X 4 KiB + `.corespace` NX 3 arch `KT-401/401b`, Lõi Kép `KernelStore`/`UntypedStore`/gỡ `vifast-model` + `Machine::now` + `persist --crash` tất định + `lib/tap-parity.sh` `KT-405/408..408e/410`, UART RX IRQ + `LD_PRELOAD` `KT-406`, tooling `KT-407`, HAL + `clippy` kernel + `step_l0_kernel` đủ lõi `KT-409/409b`, `vifast-ktest` + gom 14 bin `KT-411/411b`, SMP 4 hart 3 arch + `N-3` + `Tier2Mailbox` + gỡ 2.162 LOC `sched.rs` x64 `KT-412..413c/415`, UEFI `x64`/`a64` `KT-414/414b`, `spec/` ABI sạch + `Cap` 32 B + `PageTable.{Map,Unmap}` + xoá `[limits.plat]`/shim + Q4 F6 + `x86_64` `syscall`/`sysret` đóng 3/3 MAJOR `KT-417/417b/417d/417c`, FPU/SIMD + `SMEP`/`SMAP`/`PAN`/`SUM` + `hardening-max` vào T2 (G2) `KT-418/418b/418c`, 6 `.vidl` + `namesrv` + `PageSource` `KT-420`, hạ tầng F7/F8/F12 & test-gap G7/G8/G9.)*

## 3. Giới hạn có văn bản (không phải chặn)

- **`KT-75`** — ca âm `flush` là **mô hình cache** (QEMU ghi thẳng file ảnh), không phải mất dữ liệu thật;
  `ktest-persist` không nằm trong matrix vì một pha là hai boot trên cùng ảnh đĩa. Chi tiết: archive §KT-75,
  `v2/docs/k6-persist.md`.
- **`KT-78`** — harness QEMU phụ thuộc `perl` cho `setpgrp` (fail-closed nếu thiếu); `loadavg` chỉ là
  lưới phụ, bộ đếm QEMU mới là detector chính. Chi tiết: archive §KT-78, `v2/docs/k6-harness.md` §7.

## 4. Chuyển tiếp theo lịch (không phải chặn)

- Kế hoạch phát hành `KT-348` (`v2.0`) đã được **huỷ bỏ (`superseded`, `D2-259`)** theo chỉ đạo của người điều phối.
- Chương trình Đại tu Kiến trúc ([`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md), cập nhật `D2-264`): đã **`DONE` 39/53 task** (Chặng 0 & Chặng 1 xong 100 %, Chặng 2 xong 17/22, Chặng 3 xong `KT-420`, Đợt `W8c` mở sẵn **3/4 slot `READY`**: `KT-417e`, `KT-408f`, `KT-420b`). Không còn cửa sổ nào bị treo chờ duyệt.

## 5. Lịch sử

[`archive/BLOCKED-chu-ky-1.md`](archive/BLOCKED-chu-ky-1.md) giữ nguyên văn: bảng REVIEW vòng 1; bảng
`BLOCKED` theo `PATCH-BRIEF` §1; `YC-01..YC-18`; dòng ViScript; `KT-67`; `KT-74`; `KT-75`; `KT-76`/S1;
`KT-78`; `KT-77a`; ghi chú phối hợp `KT-80`; vá `KT-77a` sau review.
