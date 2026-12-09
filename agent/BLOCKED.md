# BLOCKED — ViFastOs v2

Người ghi: **Agent 2** dòng OS (Agent 0 đồng bộ bảng phán quyết khi ban hành `D2-*`). Mỗi mục: task, lý do, chặn bởi ai/cái gì, cần gì để mở.
Quy tắc 2.5: kẹt **hai lần** cùng một ý ⇒ ghi vào đây, **đổi nhánh**, không thử lần ba.

> **Cập nhật 2026-12-09 10:17 JST / 01:17 UTC (`D2-323`, Agent 0 chính thức) — PHÊ CHUẨN GĐ 4.5 (`7/7 DONE`) & GĐ 5 ĐỢT 1/2/3a (`KT-469`/`470`/`476`/`471`/`472`/`454`/`474`/`473` p1), GIẢI MÃ GỐC 4 DÒNG `OS_ROOT` MỞ `KT-476b` ∥ `KT-473a` ∥ `KT-456` (`3 SLOT READY 0 % CHỒNG TỆP`), MỞ `KT-474b` SONG SONG `KT-475` KHÉP 100 % CORE THẬT**:
> - **1. Phê chuẩn trên cây sạch `31f18a4`**: `B1.1 0/0/2/stale=0`, `check-boot-abi 0 EP_* / 525 tệp`, `R5 0 vi phạm / 85 tệp`, `mutants --lint 41/60/60/0`, `check-no-v2-prefix files=978 hits=0`, `verify-numbers ok=5 fail=0`, `git ls-files v2/ == 0`, `git diff 848793e..HEAD -- spec/` = `0` dòng. Phê chuẩn `KT-468` (7/7 GĐ 4.5), Đợt 1 (`469`/`470`/`476`), Đợt 2 (`471`/`472`/`454`), `KT-474`, và chốt `KT-473` Phần 1 (`@34131b1`: TLB shootdown IPI `-smp 2/4`). Hoãn nợ P2 `KT-469b` hậu GĐ 6.
> - **2. Phán quyết 3 mục chờ Agent 0 → Đợt 3c (`3 slot READY ngay` ở `13:00 JST`, `0 %` chồng tệp, 0 `spec/`, 0 GitHub Actions)**:
>   - **`KT-476b`** (`1,5 h`, `tools/mutants.py` + `bin/lib/nightly.sh`): gốc lỗi 22/41 `SURVIVED` trong `nightly` là `bin/lib/os-root.sh:107` `export OS_ROOT` trỏ repo thật và `_child_env()` không `pop` ⇒ xoá 4 biến `OS_ROOT`/`OS_SRC`/`V2_ROOT`/`REPO_ROOT` + ca đỏ-trước `--selftest` + bật lại `--jobs` song song (**41/41 KILLED ~19–22 phút**, **Mức D-Core ~70 phút**!).
>   - **`KT-473a`** (`2,5 h`, `plat-riscv64/src/{user*,tf_store,smp}.rs` + `proc_rt.rs` + runner mới `test/boot/product-smp.sh`): per-hart hoá 6 static U-mode vào NOLOAD (suy `hart_id` từ trap stack `sp`), xoá `proc_rt::turn()`/`spare_tcb_turn`, chứng minh `u_harts >= 2` + `switch >= 1` (đóng nợ `KT-471`!).
>   - **`KT-456`** (`2 h`, thay `KT-456b` — không `DONE` giả mã revert `225283b`): gốc gãy `ktest-iommu` là `mmu::map_mmio` chưa map leaf 1 dưới `#[cfg(feature="iommu")]` và `probe_virtio` khoá cứng leaf 1 làm `RNG_BAR_BASE` (leaf 0) trả `Err(Bar)` ⇒ vá 2 chỗ đó + hợp nhất lại `0c0764f` xanh cả `ktest-iommu 4/4` lẫn `product-general --negative iommu-dma` + T2 `87/87`.
> - **3. Đợt 3b Chốt Core (`KT-475` ∥ `KT-474b`, 0 % chồng tệp) & GĐ 6 (`KT-458` ∥ `KT-461` → `KT-460`)**: `KT-474b` hoàn tất IRQ thật cho `blksrv`/`netsrv`/UART (> 90 % giảm busy-poll) + nối `proc_pager.rs` vào `product-general`, chạy song song `KT-475` (`BootInfo`/DTB + `General` RAM động) → **Mức D đầy đủ** chốt 100 % Core thật → mở GĐ 6.
> - **Tổng kho**: **481 task = 473 `DONE` + 3 `READY` (`KT-476b`, `KT-473a`, `KT-456`) + 5 `BLOCKED` thuần DAG** (`0 REVIEW`, `0` chờ duyệt, `0` lỗi `agentctl lint --strict-state`).

> **Cập nhật 2026-12-08 09:42 JST / 00:42 UTC (`D2-322`, Agent 0 chính thức) — PHÊ CHUẨN GĐ 4 (`8/8 DONE`) & GĐ 4.5 (`6/7 DONE`, `v2/` = 0), ĐỒNG BỘ `KT-455`/`457`/`459` `DONE`, TÁCH `Mức D-Core` + MỞ `KT-476` SONG SONG HOÁ `mutants` & VÁ `selfbreak`, CHỐT LỊCH THỨ 3 CHO GĐ 5 CORE THẬT**:
> - **1. Phê chuẩn trên cây sạch `a17d31b`**: `B1.1 0/0/2/stale=0`, `check-boot-abi 0 EP_* / 516 tệp`, `R5 0 vi phạm / 85 tệp`, `mutants --lint 41/60/60/0`, `check-no-v2-prefix files=968 hits=0`, `verify-numbers ok=5 fail=0`, `git ls-files v2/ == 0`, và **`spec/{abi,kernel}.toml` 62 dòng path-only (`0 non-path diff`)**. Giữ đóng băng `spec/v1-parity.toml`. Đồng bộ **`KT-455`** (`@6027b6d`), **`KT-457`** (`@9f52f6b`), **`KT-459`** (`@68067e6`) sang **`DONE`** (đều đã qua Mức D đầy đủ `@68067e63` + T2 `87/87 PASS @ea43a1ff`).
> - **2. Tối ưu Mức D theo số đo A/B trung thực (`reports/KT-468-do-luong-cong.md`, 0 nới ngưỡng, 0 GitHub Actions)**: (a) tách **Mức D-Core** (`./bin/vifast nightly --core` + T2 = `L1-full + Miri [~30m] + mutants`, không chạy 42 phút soak `D2-314`) cho batch lõi giữa chặng; **Mức D đầy đủ** (`--all` có Soak 4 profile) chỉ chạy ở 3 mốc (`KT-468`, `KT-475`, `KT-460`); (b) mở **`KT-476`** (`← KT-468`, Đợt 1 Slot 3 song song `KT-469` ∥ `KT-470`, `0 %` chồng tệp!) cô lập `V2_RUN_TMP`/`CARGO_TARGET_DIR`/`KT407_TARGET_LINKS` theo slot mở lại `mutants --jobs` **41/41 KILLED (~18–22m)** + thêm `nightly --core` + vá triệt để bẫy `selfbreak`/`STATUS.md`.
> - **3. Lịch Thứ 3 (`10:00 JST+`)**: Cao điểm 1 (`10:00–13:00 JST`) chạy `KT-468` Mức D đầy đủ trên `VBREV_ALGO kt134-v6` → tự chốt `DONE`; Khe trưa (`13:00–15:00 JST`) chạy **Đợt 1 GĐ 5 (`KT-469` ∥ `KT-470` ∥ `KT-476`)** → Cao điểm 2 (`15:00–19:00 JST`) chạy 1 lượt **Mức D-Core** → Thấp điểm tối (`19:00 JST+`) chạy Đợt 2 (`KT-471` ∥ `KT-472` ∥ `KT-454`) → Đợt 3a (`KT-473` ∥ `KT-474` ∥ `KT-456`) → Đợt 3b (`KT-475` + Mức D đầy đủ) → GĐ 6 (chỉ còn 3 task: `KT-458` ∥ `KT-461` → `KT-460`).
> - **Tổng kho**: **478 task = 464 `DONE` + 1 `READY` (`KT-468`) + 13 `BLOCKED` thuần DAG** (`0 REVIEW`, `0` chờ duyệt, `0` lỗi `agentctl lint --strict-state`).

> **Cập nhật 2026-12-07 15:35 JST / 06:35 UTC (`D2-321`, Agent 0 chính thức) — TÁI ĐỊNH HƯỚNG GIAI ĐOẠN 5 SANG "CORE KERNEL MÔI TRƯỜNG THẬT TRƯỚC" (`KT-469..KT-475` + `KT-454`/`455`/`456`, 10 TASK XOÁ SẠCH 7 ĐƯỜNG TẮT DEMO), DỜI PARITY `a64`/`x64`/UEFI SANG GIAI ĐOẠN 6 (`KT-457..KT-461`)**:
> - **1. 7 bức tường demo trong lõi phát hiện tại `549f3ca`**: (1) `objects[]`/`caps[]` tăng đơn điệu không tái chế (`lifecycle.rs:785,862`); (2) không có Timer Preemption U-mode (`lib.rs:536`) & `product` chạy vòng quay tay demo 1 hart `proc_rt::turn()`; (3) U-mode fault làm PANIC cả OS (`user/trap.rs:190`); (4) driver U-mode busy-poll `SPIN_LIMIT` thay vì `IrqHandler` → `Notification::Wait`; (5) quét `O(N)` ở `set_now`/`unlink_tcb_queues`; (6) `UntypedStore` tĩnh 16 endpoints / 256 mappings & địa chỉ QEMU cứng; (7) thiếu TLB shootdown IPI thật khi U-mode SMP.
> - **2. Lộ trình 3 tầng (100 % PRE-APPROVED, 0 chạm `spec/` ngoài cửa sổ path-only `KT-467`, 0 GitHub Actions)**: **GĐ 4.5 (`KT-462..468`, chạy trước)** → **GĐ 5 Core thật** (Đợt 1: `KT-469` tái chế slot 10k vòng ∥ `KT-455` fastpath ∥ `KT-470` `O(1)` → Đợt 2: `KT-471` Timer Preemption ∥ `KT-472` Fault Isolation + Demand Paging ∥ `KT-454` IPI nóng → Đợt 3a: `KT-473` SMP scheduler 2–4 hart + TLB shootdown ∥ `KT-474` driver IRQ thật ∥ `KT-456` DMA IOMMU thật → Đợt 3b: `KT-475` `BootInfo`/DTB + RAM động) → **GĐ 6 Đa kiến trúc & HW (`KT-457..461`)**.
> - **Tổng kho**: **477 task = 453 `DONE` + 6 `READY` + 18 `BLOCKED` thuần DAG** (`0 REVIEW`, `0` chờ duyệt).

> **Cập nhật 2026-12-07 15:20 JST / 06:20 UTC (`D2-320`, Agent 0 chính thức) — MỞ GIAI ĐOẠN 4.5 "TĂNG TỐC CỔNG 4× & TÁI CẤU TRÚC REPO GỌN SẠCH (`v2/` → GỐC, 0 GITHUB ACTIONS)" (`KT-462..KT-468`, 7 TASK ≤ 2,5 H, 100 % PRE-APPROVED, 0 CHỜ DUYỆT!)**:
> - **1. 4 nút cổ chai đo được trên `162440d`**: Mức D = **264 phút** (Miri tuần tự 27 target = `126 phút`; `mutants` copy 50 MB `JOURNAL` × 41 + tuần tự = `65 phút`; T2 = `17 phút` do `selftest.sh` boot lại 9 ảnh QEMU `353 s` + 9 QEMU dồn vào `sau6` + tranh `.cargo-lock` 3 arch + `soak --selftest` `236 s` + `wake` `320 s`); gốc repo tồn 15 tệp `.md` lịch sử + `review/`, `v2/agent/` nặng 53 MB.
> - **2. Đợt A mở `READY` ngay (4 slot song song 0 % chồng tệp, 0 đổi đường dẫn `v2/`)**: **`KT-462`** (Miri 5×) ∥ **`KT-463`** (`mutants` 5×) ∥ **`KT-464`** (T2/T1 3× + §6.3 cache + `v2 report-check`) ∥ **`KT-465`** (dọn 15 tệp `.md` gốc + nén `agent/` `53 MB → < 5 MB`).
> - **3. Đợt B (`BLOCKED` thuần DAG — đẩy toàn bộ `v2/` ra gốc repo)**: **`KT-466`** (`OS_ROOT` + `check-no-v2-prefix`) → **`KT-467`** (`git mv v2/* .` + root `Cargo.toml` + `./bin/vifast` + 1 cửa sổ `spec/` path-only 0 đổi ABI + 19 `[[legacy]]` path 0 đổi SHA + xoá `v2/`) → **`KT-468`** (kiểm toán + đo A/B Mức D `--no-cache` + cập nhật tài liệu) → tự động mở khoá Giai đoạn 5 (`KT-454..KT-461`).
> - **Tổng kho**: **470 task = 453 `DONE` + 6 `READY` + 11 `BLOCKED` thuần DAG** (`0 REVIEW`, `0` lỗi `vifast-agentctl lint`, **0 GitHub Actions `D2-241`**).

> **Cập nhật 2026-12-06 21:43 JST / 12:43 UTC (`D2-318`, Agent 0 chính thức) — PHÊ CHUẨN `D2-315..D2-317`, UỶ QUYỀN CHỐT MỨC D `KT-449`/`KT-451` KHÉP 100 % GIAI ĐOẠN 4, NỐI CỔNG `product-general`/`iommu-user`, MỞ GIAI ĐOẠN 5 (`KT-454..KT-461`, 8 TASK ≤ 2,5 H, 0 CHỜ DUYỆT!)**:
> - **1. Phê chuẩn Giai đoạn 4 (`a504db0`, cây sạch)**: xác nhận độc lập `B1.1` `0/0/2/stale=0`, `check-boot-abi` `0 EP_*` / 511 tệp, `R5 0 vi phạm` / 85 tệp, `mutants --lint 41/60/60/0`, `verify-numbers ok=5 fail=0`. Phê chuẩn chính thức `D2-315..D2-317` (6/8 `DONE`, Mức D `39b88b00`).
> - **2. Khép Giai đoạn 4 (`KT-449`, `KT-451`)**: `KT-449` chạm 6 tệp `vifast-core` ⇒ giữ `READY` chờ `reports/KT-449-nghiem-thu.md` + 1 bộ Mức D hợp nhất cùng `KT-455` ở Cao điểm Thứ 2 (`10:00–13:00` / `15:00–19:00 JST`), **uỷ quyền Lead chốt thẳng `DONE`** sau Mức D! Chỉ thị Lead (`D2-253`) nối `iommu-user.sh` + `product-general.sh` vào `v2/bin/lib/steps_gate.sh`.
> - **3. Giai đoạn 5 (`KT-454..KT-461`, 0 `spec/`, 0 nới `StaticStore` `181.424 B`) — 0 mục chờ duyệt**:
>   - **Đợt 1 `READY` ngay (3 slot 0 % chồng tệp)**: **`KT-455`** (`F1` `ipc_fastpath` `vifast-core`, 0 B tăng `Mission`) ∥ **`KT-457`** (`aarch64` `bootmem::free_frame` thật + `create_low_only` + xả R1 `ipc2c.rs` `1.495→<900`) ∥ **`KT-459`** (`x86_64` mốc 2b TCB riêng + resume `shellpath` CPL3, TAP 46).
>   - **Đợt 2 `BLOCKED` thuần DAG**: **`KT-454`** (`S3` p2 nối `PerHartLock`+`Tier2` vào IPI nóng `rv`) ∥ **`KT-458`** (`aarch64` mốc 3 `namesrv` EL0 thật trả cap `RIGHT_GRANT`, TAP 39) ∥ **`KT-461`** (`HW1` p1 nhảy `e_entry` UEFI thật trên OVMF `x86_64`).
>   - **Đợt 3 `BLOCKED` thuần DAG**: **`KT-456`** (`product-general` + `virtio-iommu` DMA thật `iova != pa` + `Retype(IOSpace)`) ∥ **`KT-460`** (`x86_64` mốc 2c 2 tiến trình CPL3 đổi `CR3` thật + IPC, TAP 47).
> - **Tổng kho**: **463 task = 453 `DONE` + 5 `READY` + 5 `BLOCKED` thuần DAG** (`0 REVIEW`, `0` lỗi `vifast-agentctl lint`).

> **Cập nhật 2026-12-06 10:17 JST / 01:17 UTC (`D2-314`, Agent 0 chính thức) — PHÊ CHUẨN CÓ HIỆU ĐÍNH `D2-276..D2-313` TRÊN `6d7c70e`, UỶ QUYỀN CHỐT T2 `KT-443..445`, ĐÓNG `KT-436c`, MỞ GIAI ĐOẠN 4 (`KT-446..KT-453`, 8 TASK ≤ 2,5 H, 0 CHỜ DUYỆT!)**: *(ĐÃ THỰC THI 6/8 `DONE` + 2 ĐÃ MERGE `a504db0` CHỜ MỨC D HỢP NHẤT)*
> - **1. Phê chuẩn & hiệu đính chuỗi thay quyền (`6d7c70e`, cây sạch)**: xác nhận độc lập `B1.1` `0/0/2/stale=0`, `check-boot-abi` `0 EP_*` / 498 tệp, `R5 0 vi phạm` / 85 tệp, `mutants --lint 41/60/60/0`, `git diff 11c14dae..6d7c70e -- vifast-core spec/` = `0` dòng (tái dùng Miri/L1-full/mutants hợp lệ), và chính thức phê chuẩn `D2-290` (`RIGHT_GRANT` qua IPC).
> - **2. `KT-443..445` & `KT-436c` & `D2-295`**: giữ `KT-443..445` `READY` chờ 1 lượt `T2 84/84` + `l1-tier medium` trên `6d7c70e` (§6.1) — **uỷ quyền Lead chốt thẳng `DONE`** sau T2; đóng **`KT-436c` (`DONE`, closed-by-decision, 0 mã)**; chuẩn hoá `KT-432c` = mốc 2a `aarch64`; hiệu đính `D2-295` thành **4 mức A/B/C/D** (ngừng chạy thừa soak 1000×3 mỗi batch nhỏ; gom core `KT-448 + KT-450` vào 1 bộ Mức D ở Cao điểm Thứ 2).
> - **3. Giai đoạn 4 (`KT-446..KT-453`, 0 `spec/`, 0 nới `StaticStore` `181.424 B`) — 0 mục chờ duyệt**:
>   - **Đợt 1 `READY` ngay (3 slot 0 % chồng tệp)**: **`KT-446`** (xả R1 `proc_rt.rs` `1.489→<900`) ∥ **`KT-448`** (Core `HartSched<N>` General + fail-closed `ObjId<255` + xả R1 `single_revoke.rs`) ∥ **`KT-452`** (`x86_64` mốc 2a ramdisk + `run <tên>` CPL3).
>   - **Đợt 2 `BLOCKED` thuần DAG**: **`KT-447`** (`Reply` cap + bật `Call` chặn `fs.vidl` + A/B `bench-fs` vs `KT-445`) ∥ **`KT-450`** (**Ưu tiên #1 `S3` p1**: `PerHartLock` giảm tranh chấp 4 hart `< 5 %` đo A/B) ∥ **`KT-453`** (`aarch64` mốc 2c: 2 TCB/VSpace EL0 + IPC thật).
>   - **Đợt 3 `BLOCKED` thuần DAG**: **`KT-449`** (`product-general` `Machine<UntypedStore>` chạy đồng thời `namesrv`+`netsrv`+`fs_qemu`+`vishell`+`bigfile`, giữ `Mission` 0 B đổi) ∥ **`KT-451`** (`F4` PA (a) tách pha `user.rs` + gỡ `compile_error!` `user+iommu`).
> - **Tổng kho**: **455 task = 444 `DONE` + 6 `READY` + 5 `BLOCKED` thuần DAG** (`0 REVIEW`, `0` lỗi `vifast-agentctl lint`).

> **Cập nhật 2026-12-04 06:15 JST / 2026-12-03 21:15 UTC — CHẶNG 3 ĐÓNG (cutover #1/#2/#3 + `KT-424`): 6 đề xuất cần Agent 0 phán quyết** *(ĐÃ CHỐT & PHÊ CHUẨN TẠI `D2-278..D2-314`)*
> 1. **`D2-278` (kiến trúc, đã đo)**: `exec(path)`/`Tcb.Exec` **giữ CSpace của shell** ⇒ 5 ô `BootCapLayout 35..39`
>    = `InvalidCapability` (đo: `missing=5`, fail-closed `exit=94`). Vì vậy driver U-mode cần **rig kernel cấp cap lúc boot**
>    (`proc_net/fs_srv/nvme/rng/input/gpu` — mỗi rig ≤ 165 dòng, chỉ cấp cap + policy, **0 dòng logic driver**).
>    Đề nghị định nghĩa: *"0 dòng `v2/kernel/`"* áp cho **logic driver**; rig cấp cap là **chính sách nền tảng**, có tên + test.
>    (`KT-423g`/`423h` đã đi theo hướng này sau khi đo được chặn cứng.)
> 2. **`D2-279` (sunset `EP_*`)**: đã xoá **toàn bộ** 12 hằng `EP_*` + bản sao U-mode/a64/x64 ⇒ **0 token `EP_`**.
>    Thay bằng **bảng tên có biên** `v2/kernel/vifast-plat-common/src/ns_layout.rs` (14 dòng, `const fn lookup/must`,
>    tên sai = lỗi biên dịch) + `ns.register` runtime cho dịch vụ (`blk`, `rng`, `net`, `fs`). Đề nghị chốt hướng này
>    thay vì chờ tiến trình `namesrv` độc lập (xem mục 3).
> 3. **`KT-425` (đề xuất, 2,5 h)**: `namesrv` thành **tiến trình độc lập** (`ns.vidl` server thật, cấp `MAX_PROCS`)
>    để bỏ `NameTable` bounded trong `fssrv`/`nvmesrv`; hiện đã đối chiếu chéo ngữ nghĩa với `vifast-namesrv`.
> 4. **`KT-426` (đề xuất, 1,5 h)**: dọn **51 hàm `pub` 0-caller** trong `plat-*` (audit `KT-424` đo được; toàn bộ là API
>    chẩn đoán `pub`, **không xoá** trong `KT-424` vì không có T2 chứng minh).
> 5. **`KT-427` (đề xuất, 2 h)**: viết **mutant cho crate U-mode** (`fssrv`/`netsrv`/`nvmesrv`) thay 2 mutant đã xoá
>    (`mut-df-round-up` vá `proc_fs.rs` đã xoá, `mut-net-one-caller` vá `build.rs` net đã xoá) ⇒ khôi phục độ phủ
>    `mutants` cho đường đã ra U-mode (hiện 39/39 KILLED nhưng **không còn** phủ `df`/`net-one-caller`).
> 6. **`KT-428` (đề xuất, 2,5 h)**: `u1b-std` mới có `pal_public` + demo; cần `fs.vidl` client + **thread spawn cap** +
>    clock/alloc dưới `u1b` thật trên QEMU.
>
> **Bằng chứng chốt Chặng 3** (đo, không viết tay): `check-api-boundary --ratchet` = `dep_edges=0 driver_files=0
> kernel_service_files=2 stale=0`; `grep -rn "vifast-virtio" v2/kernel/*/Cargo.toml` = 0; `grep -c "[limits.plat]"
> spec/kernel.toml` = 0; `core_foreign|static mut MACHINE|aobj::machine()` = 5 dòng (4 khai báo + 1 doc, toàn bộ
> `core_bridge.rs`); `cargo metadata --no-deps` (v2/user) OK; `grep -rn "EP_"` = 0; `mutants --all` **39/39 KILLED,
> 0 survived, 0 stale**; `l1-tier --tier medium` **PASS 40.000 seed / 178 s**; `bench-bkl` **PASS**; T2 **83/83**;
> Miri đang chạy. Báo cáo đầy đủ: `reports/KT-424-nghiem-thu-chang3.md`.

> **Cập nhật 2026-12-02 14:30 JST / 05:30 UTC (`D2-275`) — ĐÓNG DỨT ĐIỂM 100 % `REVIEW W8i` (`a0f4e18` F1..F5) & `RECON W9` (`8e3d25b` Q1..Q5 + BẮT LỖI SOUNDNESS `DmaRegion`) — 0 CHỜ DUYỆT TỚI TẬN CUỐI `KT-424`!**
> - **1. Chứng nhận T2 & trạng thái trung thực (`AGENTS.md` §6.1)**: chốt vô điều kiện **`DONE`** 4 task (`KT-420c`, `KT-419e`, `KT-419c`, `KT-419b` — T2 `84/84` + `L1-full 400k` `1234 s` + `mutants 38/38 KILLED` + `Machine = 181.424 B`); **giữ `KT-419f` & `KT-419d` = `READY`** chờ **T2 gộp `15:00–19:00 JST`** (cùng `KT-420e` + vá F3 + `JOURNAL/kt419d-*` + fingerprint §6.3); **duyệt Lead thêm Miri `vifast-core --lib io419b` vào `v2/bin/lib/steps_nightly.sh` (`D2-253`)**.
> - **2. Phán quyết `REVIEW W8i` (`a0f4e18` F1..F5) ⇒ `KT-419g` (`2,5 h`, `0 spec/`, `PRE-APPROVED`, chạy `19:00 JST ∥ KT-420g`)**:
>   - **F1**: hỗ trợ đúng `IommuOps::unmap(domain,iova,size_bits)` cho `{12,21,30}` (KHÔNG chặn 21/30 — `gpusrv` cần 2 MiB!), sửa `iommu.rs:1039` + rollback + `FakeIommu` 12/21/30.
>   - **F2**: thêm `IommuOps::{attach,detach}` + `invoke_io::attach` trước commit + teardown phần cứng cho đủ 6 móc revoke/delete (thứ tự F4 `unmap→detach→bảng→PA`, giữ `single_revoke.rs ≤ 1.500`) + `iommu.rs::detach` xoá `state().attached` + ca âm cross-owner/PA-reclaim + `ktest_iommu` TAP 2/4.
>   - **F3**: Lead vá NGAY trước T2 gộp `15:00 JST` (đo thật `SyscallEnv::iommu()==None → 18` + kiểm đỏ-trước!).
>   - **F4**: **CHỐT PA (b)** — `#[cfg(all(feature="user", feature="iommu"))] compile_error!(...)` + đính chính 3 doc (`invoke_io.rs`/`iommu.rs`/`ktest_iommu.rs`); tách pha `user.rs` khi ảnh thật cần cả hai (fail-closed biên dịch!).
>   - **`mut-iommu-no-fault`** (`59→60`) vào `KT-419g`; **`a64`/`x64` IOMMU glue + negative boot** (`06d8891` `CHƯA` #3) gộp gọn vào **`KT-420f`** (`2,5 h`, deps `420e, 419g`, sở hữu trọn `plat-{a64,x64}`/`run-{a64,x64}.sh` — 0 % chồng tệp!).
> - **3. Phán quyết `RECON W9` (`8e3d25b` Q1..Q5 + 6 đính chính QUEUE) ⇒ `KT-420g` (`2,5 h`, `0 spec/`, `0 kernel/boot`, `PRE-APPROVED`, chạy `19:00 JST ∥ KT-419g`)**:
>   - **Q1**: **DUYỆT Lead prep commit** (`[KT-00] Lead prep`) đăng ký khung 4 member `v2/user/{virtio-u,netsrv,blksrv,gpusrv}/` + `[workspace.dependencies]` + `Cargo.lock` trước khi mở `KT-420g`/Đợt A ⇒ 0 xung đột 3 chiều!
>   - **Q2**: **DUYỆT 4 crate U-mode mới** (`#![no_std] #![forbid(unsafe_code)]`; `vifast-virtio-u` đặt ở `v2/user/`, CẤM đặt `v2/lib/`).
>   - **Q3**: `KT-421b` phục vụ `socket.vidl` (`0` `.vidl` mới), đăng ký qua `vifast_idl::ns` (`ns_ep=28`); `KT-423` chỉ driver + `flush_rect` + 6 lệnh 2D (`term.vidl`/`namesrv` ở `KT-423f`).
>   - **Q4 + BẮT LỖI SOUNDNESS `DmaRegion`**: **CHỐT PA A tách `KT-420g` (`2,5 h`)**, giữ `KT-420e` gọn `2,5 h`! **CẤM `DmaRegion::from_frame(&page::Frame, va)`** vì `page::Frame::new(base,pages)` (`page.rs:202`) nhận VA thô (lặp F1 `KT-420d`) ⇒ **BẮT BUỘC `DmaRegion::map_from_cap(vspace_cptr, frame_cptr, va, bytes) -> Result<(DmaRegion, u64), DmaError>`** gọi đồng thời `Frame.Map` + `Frame.GetAddress` rồi mới mint! Cộng 4 hàm volatile `DmaBuf`, `v2/user/virtio-u/` (`bus`/`pool`/`open`/`fake` `DeviceModel` + ≥ 6 host tests), và checker R5 `v2/tools/check-user-raw-bypass.py`!
>   - **Q5**: (1) **`ram_untyped` (khe 6)** = 1 profile căn 2 MiB (`pa_base & 0x1F_FFFF == 0`), ≥ `2 MiB` (`KT-420e`) / `8 MiB` (W9 sản phẩm) + `arena_bytes ≥ 16 KiB`; (2) **`IOSpace`/`IrqHandler` tuỳ chọn** trên `421/422/423/423c/423g` (mặc định poll + `IOVA=PA` + ca âm `18`); bỏ claim sai 23 `.ppm` golden host ở `423` (thuộc `423f`); (3) sửa target `riscv64imac` → **`riscv64gc-unknown-none-elf`** + checker R5 **`check-user-raw-bypass.py`** (Lead nối `steps_check.sh` lúc merge `KT-420g`).
> - **Tổng chương trình Đại tu**: **80 task ≤ 3 h** (**57/80 `DONE` = 71,3 %**; tổng kho **422 task = 399 DONE + 2 READY + 21 BLOCKED** — **0 chờ duyệt!**).
>
> **Cập nhật 2026-12-02 14:20 JST — REVIEW W8i: **2 lỗi soundness thật** (F1 `unmap` thiếu `size_bits`, F2 revoke không detach HW) + 2 lỗi bằng chứng (F3 literal, F4 hook trong khoá) — CẦN QUYẾT NGAY** *(ĐÃ CHỐT 100 % TẠI `D2-275` TRÊN)*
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
> **Cập nhật 2026-12-02 14:15 JST — RECON W9 (3 driver U-mode): 2 chặn cứng + 5 câu cần Agent 0 chốt** *(ĐÃ CHỐT 100 % TẠI `D2-275` TRÊN)*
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
> - **Tổng chương trình Đại tu tại [`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md)**: **80 task ≤ 3 h** (**57/80 `DONE` = 71,3 %** — Chặng 0 **9/9**, Chặng 1 **12/12**, Chặng 2 **28/28**, Chặng 3 **8/31** + **2 `READY`** [`KT-419d`, `KT-419f` chờ T2 gộp `15:00`] + **21 `BLOCKED`** thuần DAG; tổng kho: **422 task = 399 DONE + 2 READY + 21 BLOCKED**; lịch chốt thực tế ~**T6–T7 2026-12-05/06**).
>
> Toàn bộ mục lịch sử vòng 1 → vòng 25 nằm nguyên văn tại
> [`archive/BLOCKED-chu-ky-1.md`](archive/BLOCKED-chu-ky-1.md) — **đọc-only**.

## 1. Mục BLOCKED kỹ thuật đang mở

**Không có chặn thiết kế hoặc chặn chờ duyệt** (toàn bộ 18 task `BLOCKED` trong `QUEUE.md` chỉ chờ phụ thuộc DAG — 100 % PRE-APPROVED tại `D2-318`..`D2-321`: GĐ 4.5B `KT-466..468` → GĐ 5 Core thật `KT-469`, `KT-455`, `KT-470`, `KT-471`, `KT-472`, `KT-454`, `KT-473`, `KT-474`, `KT-456`, `KT-475` → GĐ 6 Đa kiến trúc & HW `KT-457`, `KT-459`, `KT-458`, `KT-461`, `KT-460`). Hai task cuối GĐ 4 (`KT-449`, `KT-451`) đã qua T2 `86/86` (`@b704ddc0`) và nằm ở `READY` chờ Lead vá 29 lỗi Luật 1 ở `KT-449-nghiem-thu.md` + chốt Mức D (Lead đã được uỷ quyền tự chốt `DONE`).

## 1b. Bảng phán quyết chính thức Agent 0 `D2-269`..`D2-275` (2026-12-02 — đóng 100 % mọi review & recon tới hết `KT-424`)

| Nhóm | Câu hỏi / Nút chặn từ Lead | Phán quyết chính thức Agent 0 (`D2-269`..`D2-275`) | Task áp dụng |
|---|---|---|---|
| **REVIEW W8i `F1..F5` (`a0f4e18`, `D2-275`)** | F1 `unmap` thiếu `size_bits`; F2 revoke không detach HW; F3 literal `fail_closed=18`; F4 `user.rs` khoá quanh `dispatch`; F5 thiếu journal/T2 + 3 mục `CHƯA` `06d8891` | **Mở `KT-419g` (`2,5 h`, `0 spec/`, `PRE-APPROVED`, chạy `19:00 JST ∥ KT-420g`)**: **F1** hỗ trợ đủ `unmap(domain,iova,size_bits)` `{12,21,30}` + rollback + `iommu.rs:1039` + `FakeIommu`; **F2** `IommuOps::{attach,detach}` + 6 móc teardown phần cứng (F4 `unmap→detach→bảng→PA`) + `iommu.rs::detach` xoá `state().attached` + test cross-owner/PA-reclaim; **F3** Lead vá NGAY trước T2 gộp `15:00` (đo thật `iommu()==None → 18` + đỏ-trước); **F4** **CHỐT PA (b)** `compile_error!` cấm `user`+`iommu` + sửa 3 doc; **F5** giữ `419d`/`419f` `READY` chờ T2 gộp + dựng `JOURNAL/kt419d-*` + fingerprint §6.3; nối `mut-iommu-no-fault` (`59→60`); gộp glue `a64`/`x64` IOMMU vào **`KT-420f`** (`2,5 h`). Duyệt Lead thêm Miri `io419b` vào `steps_nightly.sh`. | **`KT-419d`/`419f` (T2 `15:00`) → `KT-419g` → `KT-420f`** |
| **RECON W9 `Q1..Q5` (`8e3d25b`, `D2-275`)** | P0 `DmaRegion::from_mapped` `#[cfg(test)]`; `vifast-virtio-u`; Q1 prep commit; Q2 4 crate mới; Q3 `socket.vidl`/`ns_ep`/gpu; Q4 tách `KT-420g`; Q5 `ram_untyped`/IOMMU vắng/`riscv64gc`/R5 bypass | **Mở `KT-420g` (`2,5 h`, `0 spec/`, `0 kernel/boot`, `PRE-APPROVED`, chạy `19:00 JST ∥ KT-419g`)** — giữ `KT-420e` gọn `2,5 h`! **Q1**: duyệt Lead prep commit (`virtio-u,netsrv,blksrv,gpusrv` + `Cargo.lock`). **Q2**: duyệt 4 crate mới (`forbid(unsafe)`, `virtio-u` ở `v2/user/`). **Q3**: `421b` phục vụ `socket.vidl` + `ns_ep=28`; `423` chỉ driver + `flush_rect` + 6 lệnh 2D (`term.vidl`/PPM ở `423f`). **Q4 + BẮT LỖI SOUNDNESS**: **CẤM `from_frame(&page::Frame, va)`** (`Frame::new(base,pages)` nhận VA thô!) ⇒ **BẮT BUỘC `DmaRegion::map_from_cap(vspace,frame,va,bytes)`** gọi đồng thời `Frame.Map`+`Frame.GetAddress` rồi mới mint + 4 hàm volatile `DmaBuf` + `v2/user/virtio-u/` (`bus`/`pool`/`open`/`fake`). **Q5**: `ram_untyped` 1 profile căn 2 MiB (`≥2 MiB` `420e` / `8 MiB` W9 + `arena ≥ 16 KiB`); `IOSpace`/`IrqHandler` tuỳ chọn (poll + `IOVA=PA` + ca âm `18`, cả `423g`); target **`riscv64gc-unknown-none-elf`**; checker R5 **`check-user-raw-bypass.py`** (`--selftest`, Lead nối `steps_check.sh`). | **`KT-420g` ∥ `KT-419g` → `KT-420f` ∥ `421..423`** |
| **RECON `419b` (`D2-274`)** | 5 câu ABI `IOSpace` + tái neo 8 pin + sát 3 h / G5 | **DONE (`KT-419b` @ `ea55e8e8` T2 `84/84` + `L1-full 400k` + `mutants 38/38`, `Machine = 181.424 B`!)**; `KT-419f` T1 PASS chờ T2 `15:00`. | **`KT-419b` (DONE), `KT-419f` (READY)** |
| **RECON `420e` (`D2-274`)** | P0 4/4 khe Untyped đầy + 5 câu + ước 5–5,5 h (vượt 2×) | Khe 5/6 đã sẵn từ `KT-419b`; `KT-420e` (`2,5 h`, `rv` + `pcidrv`, ô `35..39`, `Frame.GetAddress`) đang chạy slot dev; `a64`/`x64` (+ IOMMU glue `D2-275`) ở `KT-420f` (`2,5 h`, ∥ W9 Đợt A). | **`KT-420e` → `KT-420f`** |
| **RECON W9 `R1..R4` & `KT-424` `R5` (`D2-274`)** | `423f` 54 tệp `vifast-virtio`; "0 chạm kernel" vs QEMU thật; chủ `entropy.rs`; bản sao `EP_*`; `KT-424` 6–8 h | R1 `KT-423i` (`2,5 h`); R2 crate U-mode 0 chạm kernel/boot + `nvmesrv` nạp qua `exec(path)` = 0 dòng kernel; R3 `KT-423d` độc quyền `entropy.rs`; R4 cutover sửa kèm bản sao U-mode `EP_*`; R5 tách `KT-424b` ∥ `KT-424c` → `KT-424`. | **`KT-421..424`** |
| **W8h-1 `KT-419` (`D2-273`)** | Thiếu gạch (4) DoD MMIO `UART0_BASE` + U-mode `LSR` + `WxViolation` | **DONE (`KT-419e` @ `fe7e69d` + `KT-419c` @ `12096db`, T2 gộp `84/84` `788 s`!)**. | **`KT-419e`, `KT-419c` (DONE)** |
| **W8g (`D2-269`/`D2-270`)** | Tách `ktest-pager` (Lối 4, giữ `MAX_OBJECTS=256`/pin), 2 luật review, chuỗi `KT-417k` → `KT-417l` | **DONE 100 %** (Chặng 2 `28/28`, 7/7 B7 = 0, heavy PASS). | **`KT-417k..417l` (DONE)** |

## 2. Nợ kiến trúc còn lại (đều đã gán task có chủ ≤ 3 h trong `D2-259`..`D2-275`)

| Nợ | Trạng thái hiện tại | Task sở hữu (`D2-271`..`D2-275`) |
|---|---|---|
| Hoàn tất chứng nhận T2 IOMMU `rv` (`419d`/`419f`) + đóng lỗi soundness F1/F2/F4 (`419g`) + cấp cap & IOMMU `a64`/`x64` (`420f`) | `KT-419`/`419e`/`419c`/`419b` **DONE**; `419d`/`419f` T1 chờ T2 `15:00` (+ vá F3); `KT-419g` mở `19:00` | **`KT-419d`/`419f` (`READY`) → `KT-419g` → `KT-420f`** |
| `boot_abi 2→3`/`Frame.GetAddress`/`v2/user/pcidrv/` (`420e`) + mint `DmaRegion::map_from_cap`/`vifast-virtio-u`/checker R5 (`420g`) | `KT-420c`/`420d` **DONE**; **`KT-420e` đang chạy** (slot dev); `KT-420g` mở `19:00 ∥ 419g` | **`KT-420e` → `KT-420g` ∥ `KT-419g`** |
| Đẩy sạch 21 tệp driver + toàn bộ `vifast-virtio` ra khỏi `v2/kernel/` (`driver_files=0`, `kernel_service_files=2`, `nvmesrv` 0 dòng kernel thật qua `exec(path)`) + `ViShell` & PoC `std` | Đã chốt 100 % blueprint & câu hỏi ở `D2-271`/`D2-274`/`D2-275` (`420f ∥ 421 ∥ 422 ∥ 423` mở ~22:00 JST) | **`KT-421..423i..423h` → `KT-424b` ∥ `KT-424c` → `KT-424`** |
| Nợ F4 có rào chắn `compile_error!`: tách pha khoá `plat-riscv64/src/user.rs` (`prepare→unlock→hook→lock→commit`) nếu ảnh bật đồng thời `user` + `iommu` | Fail-closed ở thời điểm biên dịch tại `KT-419g`; ảnh sản phẩm `rv` chưa bật `iommu` | **Hậu `KT-424` (khi bật IOMMU trên ảnh sản phẩm)** |
| Tranh chấp BKL 4 hart (`KT-415`: 0 % → 39,6 % → 93,5 %) + `HartSched::next` (`store.rs:373-380`, `ObjId > 256` General) | **Ngưỡng S3 đã kích hoạt**; tham số hoá `PerHartState`/`HartSched` + khoá Per-Hart + `HartTier2` + `ipc_fastpath` `F1` | **Hậu `KT-424` (#1 `S3`/`F1`)** |
| Nhánh chết `cfg!(feature="product-net")` ở `riscv64/build.rs:206` (`KT-404c`) | Giữ nguyên có chủ đích — biến mất hoàn toàn khi `KT-421c` gỡ `net_svc`/`proc_net` | **`KT-421c`** |

*(Toàn bộ nợ Chặng 0, Chặng 1, **100 % Chặng 2 [28/28 `DONE`]** và 8/31 Chặng 3 [`420`/`420b`/`420d`/`419`/`420c`/`419e`/`419c`/`419b`] đã **ĐÓNG SẠCH**!)*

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
- Chương trình Đại tu Kiến trúc ([`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md), cập nhật `D2-275`): đã **`DONE` 57/80 task (71,3 %)** — Chặng 0 `9/9`, Chặng 1 `12/12`, **Chặng 2 `28/28` (100 %)**, Chặng 3 `8/31` (`KT-420`, `420b`, `420d`, `419`, `420c`, `419e`, `419c`, `419b`), **0 chờ duyệt tới hết `KT-424`**. Lộ trình chốt khoảng **T6–T7 (2026-12-05/06)**: T2 gộp `419f+419d+F3+420e` + Miri (`15:00 JST`) → Lead prep + `(419g ∥ 420g)` (`19:00 JST`) → `(420f ∥ 421 ∥ 422 ∥ 423)` (`~22:00 JST`) → `(421b ∥ 422b ∥ 423c)` → `(423b ∥ 423d)` → `421c → 422c → (423i ∥ 424b ∥ 424c) → 423f → 423g → 423h → 424`.

## 5. Lịch sử

[`archive/BLOCKED-chu-ky-1.md`](archive/BLOCKED-chu-ky-1.md) giữ nguyên văn: bảng REVIEW vòng 1; bảng
`BLOCKED` theo `PATCH-BRIEF` §1; `YC-01..YC-18`; dòng ViScript; `KT-67`; `KT-74`; `KT-75`; `KT-76`/S1;
`KT-78`; `KT-77a`; ghi chú phối hợp `KT-80`; vá `KT-77a` sau review.

## 2026-12-03 — Lead trình Agent 0 (sau cutover #2 + W10a/b)

### 1. Trạng thái cần ghi vào `QUEUE.md`
| Task | Trạng thái đề xuất | Bằng chứng |
|---|---|---|
| `KT-421c` | **DONE** (Lead cập nhật ở mục trước) | T2 PASS 82/82 @`efad62ab`; `product-riscv64` 75/0 |
| `KT-422c` | **REVIEW** (không DONE trọn — xem §2) | FS U-mode mount/ls/cat/write + `exec(path)` + persist 9/9 + `--crash` 15/15; `EP_NAMES 10`; ratchet `driver_files=14 stale=0`; T2 PASS 82/82 @`main` 15:29 JST |
| `KT-424b` | **DONE** (chờ Agent 0 xác nhận) | 38 host ca, QEMU 28/28, `v2 check`+T1+T2 PASS |
| `KT-424c` | **DONE** (chờ Agent 0 xác nhận) | 42 host ca, `u1b-demo` QEMU, `v2 check`+T1+T2 PASS |
| `KT-423i` | **READY** (dep `KT-422c` đã đạt phần cần) | — |
| `KT-423f` | **BLOCKED thêm** — cần `KT-423i` + commit Lead `kernel_service_files = []` + mở rộng `check-api-boundary.py` (`D2-271` Q3) trước khi mở | — |
| `KT-423g`, `KT-423h`, `KT-424` | giữ BLOCKED theo dep | — |

### 2. `KT-422c` — DoD #3 KHÔNG đạt (đề nghị tách task)
- DoD ghi `driver_files=10, stale=5`; **số thật `driver_files=14, stale=0`** (sau khi Lead hạ ratchet 15→14).
- 4 tệp còn: `plat-{aarch64,x86_64}/src/virtio_blk.rs` + hai `tests/virtio_blk.rs` — phục vụ **ảnh ktest riêng** của aarch64/x86_64 (TAP 19/20/21 a64, 24/25 x64). Xoá kéo theo renumber ~20 TAP + 2 runner + ca âm.
- **Đề nghị**: mở **`KT-422d`** (1,5 h) "xoá `virtio_blk` a64/x64 + renumber TAP 2 ảnh ktest + ratchet `driver_files=10`" (không chặn `KT-423f` vì 423f chỉ cần `v2/kernel/vifast-virtio` = 0 ở **rv**).
- Nợ khác: `product-exec` một mình không build (pre-existing); soak thật a64 còn TCP/DNS cũ (KT-300) — dọn trong `KT-424`.

### 3. Ghi chú `D2` cần Agent 0 ban hành
- `D2-276` (đề nghị): `ktest` rv dồn số TAP 76→71 và `ktest-pager` 9→1 (bỏ pha FS `KT-71`/`KT-77c` cùng `vifast-vfs`) — đổi **hợp đồng đếm TAP** của 2 ảnh ktest; `expected.txt` + `manifest_*` + `evidence_for` đã theo.
- `D2-277` (đề nghị): `persist.sh` cũ **xoá**, thay bằng `persist-umode.sh` (2 chế độ `--red-selftest` 16 ca + `--crash` 15/15); bước cổng `sau 49/50` đã trỏ runner mới.

## KT-473 (một phần) — cần Agent 0 mở `KT-473a` (2026-12-09 00:15 JST)

**Đạt**: Tường #7 (TLB shootdown IPI thật) — `tlb::flush_arch` + broadcast + `ack_mask`;
`-smp 2`: `shootdowns=37 targets=37 acks=37 timeouts=0`; `-smp 4`: `acks=111`; `-smp 1`: 0 IPI;
`product-general` 12/12 ở cả 3 cấu hình, `core 298` + `sim 79` test xanh, `check` 52/52.

**Chưa đạt DoD chính**: `u_harts = 1` (U-mode vẫn chỉ hart boot), `preempt switch = 0`,
`proc_rt::turn()` + `spare_tcb_turn` còn. Lý do: trạng thái U-mode đang là **static/asm toàn cục**
(`user::ACTIVE_SLOT/CORE_TCB/STOP_*`, `tf_store::SAVED_TF`, `preempt::REG/FRAMES`, `USER_KERNEL_CTX`)
⇒ cần per-hart hoá ~8 tệp + asm, kèm workload đốt budget để `switch>=1`. Ngoài ngân sách 2,5 h.

**Đề nghị**: mở **`KT-473a`** = per-hart U-mode state + vòng `pick(hart) → enter_user → trap/syscall/timer/IPI → dispatch`
+ kịch bản `spin`/thread-demo trong `vishell` để chứng minh `u_harts>=2`, `switch>=1`;
giữ phần TLB shootdown đã xong (không cần làm lại).

## KT-456 — cần `KT-456b` trước khi hợp nhất lại (2026-12-09 04:55 JST)

**Đã xong trên nhánh `task/kt456-gd5` (`0c0764f0`)**: `retype_target` mở `IOSpace` (+ test 3 ca),
`IOMMU_BAR_BASE` dời sang leaf 1, `blksrv` đi IOVA≠PA, ca `--negative iommu-dma` chứng minh
`iova=0x20000000 ≠ pa=0x82c1c000 distinct=1`, `canary_intact=1`, `product-riscv64 75/75`.

**Phải revert khỏi main**: dời BAR + đổi ngữ nghĩa IOVA làm **rig `ktest-iommu`** gãy
(`dma len=0 wrote=0`, `canary_intact=0`, `fail_closed=18`) ⇒ T2 đỏ dây chuyền 7 bước.
Merge đã revert (`225283b8`); branch giữ nguyên.

**Đề nghị**: mở **`KT-456b`** = cập nhật rig `ktest-iommu` + `mmu::map_mmio` leaf 1 + ca âm,
rồi hợp nhất lại branch; đồng thời ghi nợ `T-INFRA` "virtio-net + blk cùng bus ⇒ FEATURES_OK bị xoá"
(hiện tách ca `--negative iommu-dma`).

## KT-473a — ĐÃ TÁCH thành `KT-473b`/`KT-473c` theo `D2-324` (2026-12-09 14:57 JST)

Thiết kế đọc-mã (`kt473a-design`, HEAD `cac87a50`) ước lượng **13 tệp, ~+470/−125 dòng mã + ~230 dòng
runner** ⇒ ~5 h, vượt ngân sách 3 h/task ⇒ đề nghị Agent 0 tách:

- **`KT-473b` (≈2,5 h)** = S1–S4: `.perhart (NOLOAD)` + per-hart hoá 6 static (`USER_KERNEL_CTX`
  bằng `slli t1, tp, 7`, `ACTIVE_SLOT`, `CORE_TCB`, `STOP_*`, `SAVED_TF`) + `fpu::CURRENT_TCB`
  (**static thứ 7 tài liệu bỏ sót**) + `mmu::trap_owner` suy hart từ `sp` trên **một cửa trap** (vá
  luôn lỗi IPI/PLIC từ U-mode đang đọc `tp` user) + probe `# smp:`/`# perhart:` + `budget.sh` Δ`.bss`=0.
  DoD: `-smp 1/2/4` xanh, `# trap: hart=` đúng, Δ`.bss`=0, 0 PANIC.
- **`KT-473c` (≈2,5 h)** = S5–S7: `tcb_set_affinity` → `tcb_set_home` trước `start_tcb`, hart phụ vào
  `run_hart`, thay `proc_rt::turn()` bằng `pick_and_run`, hạ priority `T_KERN`/`T_VICTIM` (nâng
  priority luồng con) để **`switch>=1`**, runner `test/boot/product-smp.sh` + nối cổng
  (`GATE_FAST_EXTRA_EXPECTED` 35→36), ca `--negative single-hart`.

**Phát hiện chặn DoD** (phải nằm trong `KT-473c`): `build_rig` đặt cả 4 TCB priority 5 và `start_tcb`
cả 4 ⇒ `T_KERN`/`T_VICTIM` vĩnh viễn Ready+budget, `slot_of(next)=None` ⇒ `switch_to` trả `false`
⇒ `refuse=1` đúng như `KT-471` đo. Vì vậy `switch>=1` **không thể** đạt chỉ bằng per-hart hoá.

## KT-476b — ĐÃ VÁ + ĐÃ CHỐT `DONE` theo `D2-324` (2026-12-09)

- Bản gốc `cac87a50`: `_child_env` bỏ `OS_ROOT/OS_SRC/V2_ROOT/REPO_ROOT`; ca đỏ-trước selftest
  **19/19**; `nightly --core` **PASS 3/3 `@1704a3a6`** (mutants 41/41 3.463 s). Bản `env -i` trước đó
  cũng PASS 3/3 `@cacd58f6` — hai bằng chứng độc lập.
- **Còn nợ kiểm**: bật lại **`--jobs` song song** (D2-323 mục tiêu ~20 phút/bước đột biến) chưa đo
  trong `nightly` sau bản vá; lần đo gần nhất vẫn `jobs=1` (3463 s). Cần 1 lượt `nightly --core`
  với `V2_MUT_JOBS=11` ở giờ cao điểm.
