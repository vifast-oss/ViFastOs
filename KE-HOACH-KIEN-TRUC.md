# KẾ HOẠCH ĐẠI TU & PHÁT TRIỂN KIẾN TRÚC VIFASTOS (`KT-400..KT-424`, 78 task ≤ 3 h — cập nhật `D2-274`)

**Người ban hành**: **Agent 0** (theo chỉ đạo trực tiếp của người điều phối, **D2-259** `2026-11-24`, hiệu đính **D2-260** `2026-11-25`, **D2-261**, **D2-262** & **D2-263** `2026-11-26`, **D2-264** `2026-11-28`, **D2-265**, **D2-266**, **D2-267** `2026-11-30`, **D2-268**..**D2-274** `2026-12-01`).
**Trạng thái**: **HIỆU LỰC NGAY — KẾ HOẠCH DUY NHẤT ĐANG CHẠY** (**53/78 `DONE`** = **67,9 %** — Chặng 0 **9/9**, Chặng 1 **12/12**, Chặng 2 **28/28** [heavy PASS `L1-medium` 40k + `mutants 36/36` + `Miri 7530 s`]; Chặng 3 **4/29 `DONE`** [`KT-420d` + `KT-419` chốt vô điều kiện sau **T2 PASS `84/84` `@cf6c24ed` `816 s` `7de2fd3`**], **3 `READY`** [`KT-420c` đang chạy slot 2, tiếp **`KT-419c` ∥ `KT-419e`** 0 % chồng tệp!]; **22 `BLOCKED`** thuần DAG — **100 % PRE-APPROVED, 0 chờ duyệt tới tận cuối `KT-424`**; lịch chốt thực tế ~**T6–T7 2026-12-05/06**!). Toàn bộ các kế hoạch phát hành trước đây (`v2.0`, `v2.1`, `KT-348`, Chu kỳ 2/3 cũ) đã được **huỷ bỏ hoàn toàn** và lưu trữ tại `v2/agent/archive/reports/`.
**Nguồn sự thật**: [`AGENTS.md`](AGENTS.md), [`v2/AGENTS.md`](v2/AGENTS.md), [`docs/QUYET-DINH-sau-review.md`](docs/QUYET-DINH-sau-review.md), [`v2/agent/DECISIONS.md`](v2/agent/DECISIONS.md) (**D2-259**..**D2-274**), [`v2/agent/QUEUE.md`](v2/agent/QUEUE.md).
**Nhãn số liệu (QD §2.2 & §9 Q12)**: mọi hằng số thiết kế/ngân sách trong kế hoạch này mang nhãn `[TK]` (mặc định), giả thuyết `[GT]`, ước lượng `[ƯL]`; tuyệt đối không chứa số đo hiệu năng viết tay (mọi số đo chỉ dẫn từ nhật ký máy đo trong `v2/agent/JOURNAL/`).

> **Tuyên ngôn chỉ đạo (`D2-259`, cập nhật `D2-274`)**: **Bỏ toàn bộ áp lực phát hành (`v2.0` / `v2.1` / tag / báo cáo phát hành / `nightly --soak` 1.000×3 trên nền cũ).** Tập trung **100 % vào tái cấu trúc và hoàn thiện kiến trúc Microkernel sạch, minh bạch, dễ bảo trì và dễ mở rộng** — giữ vững kỷ luật kiểm chứng kỹ thuật (`T0`/`T1`/`T2` 84/84 gồm bước 86–87 `hardening-max` `HARDENING_REQUIRE_FULL=1` 50/50 SMEP+SMAP, bước 88 `product-riscv64` 71/71 + quét ELF `u1a.elf` 0 lệnh đặc quyền, `validator-fixtures` 21/9/10/8, khoá đo `# measure-key:` F12, `step_l0_kernel` đủ lõi, `lib/tap-parity.sh`, `mutants --all` 100 % KILLED, test đỏ-trước, `forbid(unsafe_code)` cả ở lõi lẫn mọi crate driver U-mode qua `MmioRegion`/`DmaBuf`+`DmaRegion`/`pcidrv`, tối ưu cấu trúc thay vì global `static` hay nới trần `184.832 B`/`196.608 B`, giữ cứng `MAX_OBJECTS=256` & `Machine = 180.112 B` → `181.424 B` ở `KT-419b` [`+816 IoTable +496 VM_MAX_UNTYPEDS 4→6`, `PARTS=32`, `scalars=311`, `padding=1`, dư `3.408 B` dưới `184.832 B`], giữ cứng trần General `32 KiB`/`640 KiB` và ratchet `B1.1`, không retry `D2-07`, không GitHub Actions `D2-241`, lịch giờ DeepSeek `D2-256`).

---

## 1. Kiến trúc Đích 5 tầng (Rõ ràng — 1 Nguồn sự thật — 0 Nhân bản)

Mọi task trong kế hoạch này đều phục vụ trực tiếp việc đưa cây mã về đúng **Kiến trúc Đích 5 tầng** dưới đây — chấm dứt dứt điểm **11 nút thắt** đã đo được trên mã nguồn:

```mermaid
flowchart TD
  subgraph L5["Tầng 5 — Hệ sinh thái User Space (Workspace Cargo thật: v2/user/)"]
    apps["Shell / ViShell (KT-424b) / PoC Rust std PAL U1b (KT-424c)"]
    rt["vifast-rt + vifast-urt (stub .vidl typed, PageSource/Frame thật DONE, BootCapLayout v2→v3, MmioRegion/DmaBuf+DmaRegion DONE, pcidrv)"]
    srvs["Dịch vụ & Driver U-mode (forbid unsafe): procsrv/namesrv, netsrv (vifast-net), blksrv + fssrv (vifast-fs/vfs), gpusrv, inputsrv, rngsrv, nvmesrv (exec từ đĩa = 0 dòng kernel!)"]
  end

  subgraph L4["Tầng 4 — Hợp đồng Giao tiếp (1 Nguồn sự thật)"]
    abi["spec/abi.toml (abi_version=1, boot_abi=2 → 3 ở KT-420e ô 35..39) + spec/kernel.toml (0 [limits.plat]) → vifast-abi (16 syscall, 19 lỗi, 1 bảng object)"]
    vidl["spec/protocols/*.vidl → vifast-idl (ns, proc, fs, blk, socket, term, meminfo, fsstat)"]
  end

  subgraph L3["Tầng 3 — Lõi Microkernel Thuần (v2/kernel/vifast-core — #![no_std], #![forbid(unsafe_code)])"]
    core["Machine<S: KernelStore, O: CoreObserver>\n• ĐÚNG 1 Cây Capability/MDB duy nhất (TCB, CNode, IPC, SC, Frame, PageTable, VSpace, IrqHandler DONE, IOSpace) qua ArchVmOps/IommuOps\n• Cap 32 B (−12 KiB) + VmTables (A3 20 B, VM_MAX_UNTYPEDS 4→6 ở KT-419b) + IrqTable (288 B DONE) + IoTable (816 B) = 181.424 ≤ 184.832 B (0 global static, 100 % Copy)\n• Lõi Kép: StaticStore (Mission ≤ 184.832 B) & UntypedStore (General ≤ 640 KiB, RAM động thật ≥512 TCB)\n• PerHartState tách rời Global Store + CoreObserver (NoopObserver 0 B sản phẩm / TestObserver sim & ktest)"]
  end

  subgraph L2["Tầng 2 — HAL Tối giản & Khởi động (v2/kernel/vifast-plat-* & vifast-kbin-*)"]
    pcommon["vifast-plat-common: ArchIrq, IrqMcsLock, CoreBridge, BootInfo v1, BootArena, FpuTracker, IommuOps, iommu_wire, conchan, pci_wire, ElfLoader"]
    parch["vifast-plat-{riscv64,aarch64,x86_64}: CHỈ CÒN boot, trap/syscall, MMU/VSpace, IRQ, timer, SMP/IPI, FPU, console nguyên tử — 0 driver (driver_files=0, 0 vifast-virtio)!"]
    kbin["vifast-kbin-{riscv64,aarch64,x86_64}: 2 mode gọn (product / ktest) + kernel_service_files=2 ({loop_svc,mem_svc}) + vifast-ktest chung 3 arch"]
    uefi["v2/boot/uefi-{x86_64,aarch64} (nạp BootInfo v1)"]
  end

  subgraph L1["Tầng 1 — Kiểm chứng & Công cụ (1 Oracle + Build + Harness tất định)"]
    sim["vifast-sim (1 Oracle độc lập duy nhất — đã gỡ vifast-model) + SimHeapStore"]
    tools["vifast-kbuild + v2 mutants (37→39 mục, 100 % KILLED) + vifast-bench + telemetry + check-boot-abi (Ratchet Sunset) + hardening-max (50/50 SMEP+SMAP) + product-riscv64 T2 bước 88"]
  end

  apps --> rt --> srvs
  srvs --> vidl
  rt --> abi
  srvs --> abi
  abi --> core
  kbin --> parch --> pcommon --> core
  uefi -. BootInfo v1 .-> kbin
  sim -. kiểm vi sai .-> core
```

### Bảng 11 nút thắt gốc & tiến độ giải quyết (cập nhật `D2-274`)

| # | Nút thắt gốc (đo trực tiếp từ mã nguồn) | Giải pháp đích trong kế hoạch | Trạng thái & Task |
|---|---|---|---|
| **1** | **2 Object/Capability Layer tách đôi trong kernel**: `vifast-core` vs bảng thứ hai `vm::Machine<A>` + `core_foreign.rs` | Đã hoàn tất 100 %: `KT-417..417l` **DONE** (`KT-417k` @ `0ff739ad` `aobj::machine() 87→0` + tách `ktest-pager`, `KT-417l` @ `0f5acc9f` **7/7 đích B7 = 0**, heavy PASS `L1-medium` 40k + `mutants 36/36` + `Miri 7530 s`) | **DONE 100 % (`KT-417..417l`)** |
| **2** | **Driver & dịch vụ phình trong kernel (`B1`)**: `3` cạnh `vifast-net` + `23` tệp driver đóng băng | Ratchet `B1.1` giữ cứng; `KT-419` & `KT-420d` **DONE** → `KT-419c ∥ KT-419e` → `KT-419b` (`IoTable` + `VM_MAX_UNTYPEDS 4→6`) → `KT-419d ∥ KT-419f` → `KT-420e` (`rv`/`pcidrv`) → `KT-420f` (`a64`/`x64`) ∥ W9 crate thuần → 3 cutover tuần tự (`421c → 422c → 423i → 423f`: **`driver_files=0, kernel_service_files=2, 0 vifast-virtio`**) + **`nvmesrv`** (nạp qua `exec(path)` = **0 dòng `v2/kernel/` thật**!) | **`KT-403`/`419`/`420d` DONE → `KT-419c/e..420f` → `KT-421..423h`** |
| **3** | **`v2/user/` chưa là workspace Cargo thật (`B4`) + nợ `N-7` P20 + `build.rs` lặp** | Cargo workspace thật (`clippy` + host test trong `v2 check`), `vifast-kbuild`, 3 lockfile đồng bộ, `check-boot-abi.py`, đóng `N-7` P20 | **DONE (`KT-404`, `KT-404c`, `KT-404d`)** |
| **4** | **Trộn dữ liệu Oracle/Test vào `Machine`/`TcbData`** (`TcbData = 824 B > 512 B` ABI) | Tách `CoreObserver` (`NoopObserver` 0 B) + thân ABI in-place (`TcbCore ≤ 496 B`, `EndpointCore ≤ 48 B`) | **DONE (`KT-405`, `KT-408`)** |
| **5** | **Bảng tĩnh cố định khóa cứng `64 TCB / 256 Obj / 192 CNode slot`** | **Lõi Kép `Machine<S: KernelStore>`**: `StaticStore` (`Mission`, `Copy`, `180.112 → 181.424 ≤ 184.832 B`) + `UntypedStore` (`General`, `621.696 ≤ 655.360 B`, `BootArena`, `≥ 512 TCB / ≥ 1.024 Cap` + `VmTables` đa hình) | **DONE 100 % (`KT-405`, `KT-408`, `KT-410`, `KT-417f`)** |
| **6** | **Big Kernel Lock (`IrqMcsLock<Machine>`) toàn cục cản SMP & IRQ** | Tách `PerHartState` + đo tranh khoá BKL 4 hart (`KT-415`: ngưỡng S3 kích hoạt ở 93,5 % tải bão hoà) + `Tier2Mailbox` | **Tiền đề DONE (`KT-405`, `KT-412..415`); khoá Per-Hart + `HartSched` General = #1 hậu `KT-424`** |
| **7** | **17 hằng số `EP_*` (+ 8 `SLOT_*`/`LOOP_*`) hardcode giữa kernel & userland** | `BootCapLayout` v2 (`boot_abi=2`, 3 trường 6 B) + Ratchet Sunset `EP_NAMES ≤ 17` + 6 `.vidl` + `namesrv` + `PageSource` Frame thật + `MmioRegion`/`DmaBuf` **DONE** → `Tcb.Exec` (`KT-420c`) & `boot_abi=3` ô `35..39`/`pcidrv` (`KT-420e`/`420f`), hạ dần theo `KT-421c..424` | **`KT-404d`/`417`/`420`/`420b`/`420d` DONE → `KT-420c`/`420e`/`420f`** |
| **8** | **3 mô hình kernel song song (`B2`)**: `vifast-core`, `vifast-sim`, `vifast-model` | Đúng **2 thực thể**: `vifast-sim` (oracle độc lập) + `vifast-core` (sản phẩm) + `SimHeapStore`; **đã gỡ `vifast-model`** | **DONE (`KT-410`)** |
| **9** | **Test trong kernel phân mảnh (`B5`) & `kbin-riscv64` 14 `[[bin]]` (`32,7k` LOC)** | Crate `vifast-ktest` generic đa arch + gom `kbin-riscv64` 14 `[[bin]]` → 2 + hợp nhất `smp_suite` 3 arch + gỡ trọn 2.162 LOC `sched.rs` x64 | **DONE (`KT-411`, `KT-411b`, `KT-413b`, `KT-413c`)** |
| **10** | **HAL lặp + dev-dep ngược + Sv39/PLIC lẫn trong `plat-common` + toàn bộ điểm mù cổng** | `TableMemory`/Sv39 → `vifast-pte`, `plat-riscv64-logic`, nối `clippy` kernel, `step_l0_kernel` đủ lõi, `hardening-max` bước 86–87, `product-riscv64` bước 88, `G1/G2/G5/G7/G8/G9/G10 + F7/F8/F12` đóng 100 % | **DONE 100 % (`KT-409/409b/411/408f/420b`)** |
| **11** | **Rác v1, mutants, flake `persist`, lệch SSOT `soak`, UART chen byte `a64`, deadlock `SMAP` `-cpu max`** | Gỡ v1, 3 lockfile, `mutants --all` **36/36 KILLED** (+ `mut-irq-no-ack` KILLED), `persist --crash` tất định, `lib/tap-parity.sh`, `x86_64` `syscall`/`sysret` 7/7 MINOR/NIT, console nguyên tử `a64` (`KT-408g`), và **vá 4 điểm SMAP `-cpu max` (`KT-418d`, `HARDENING_REQUIRE_FULL=1`, `soak-x86_64 -cpu max 600/600`!)** | **DONE 100 % (`KT-400/407/408c..g/417c/418..418d`)** |

---

## 2. Nguyên tắc vận hành cho chương trình Đại tu (không có gánh nặng phát hành)

1. **Tập trung kiến trúc sạch, KHÔNG chạy soak phát hành lãng phí**: bỏ hoàn toàn `KT-348`, báo cáo `R2-v2`, tag `v2.0`/`v2.1` và `nightly --soak` 1.000×3 trên nền kiến trúc cũ đang bị thay thế (`D2-259`/`D2-265`).
2. **Giữ vững kỷ luật an toàn & tối ưu cấu trúc khi refactor mạnh**:
   - Mọi task `≤ 3 h`, mã task hợp lệ `^KT-[0-9]+[a-z]?$` (`KT-400..KT-424`), **0 % chồng chéo tệp** ở các đợt song song (W9 tách sạch theo **R2 `D2-274`**: các crate U-mode song song giữ **0 chạm `v2/kernel/` & 0 chạm `v2/test/boot/`** + 3 tệp dùng chung `v2/user/Cargo.{toml,lock}` + `b1.1-ratchet.toml` do Lead sở hữu lúc merge; nối ảnh QEMU chỉ chạy ở 3 cutover tuần tự; `nvmesrv` chạy qua `exec(path)` = 0 dòng `v2/kernel/` thật!) và **tối đa 1 cửa sổ sửa `spec/abi.toml` mỗi đợt**. **Cấm tạo/xoá worktree trong lúc T2 chạy** (`git-guard` — `t-infra-t2-wiring.txt`).
   - **Không dùng global `static` cho trạng thái chính thức của lõi** (`D2-262`..`D2-274`): mọi bảng chính thức (`Cap`, `Meta`, `VmTables<MAP,FLUSH,UNT,NT>` với A3 `VmObjMeta` 20 B × `MAX_OBJECTS` và `VM_MAX_UNTYPEDS 4→6` ở `KT-419b`, `IrqTable` 288 B, `IoTable` 816 B) thuộc `Machine<S, O>`, giữ `scalars == 311`; giữ cứng trần KT-312 **`184.832 B`** (`181.424 B` sau `KT-419b`, dư `3.408 B`!), pin D2-84 **`196.608 B`**, và trần General `[TK]` **`GENERAL_VM_BUDGET = 32 KiB`** / **`GENERAL_MODEL_BUDGET = 640 KiB`**.
   - **Định nghĩa trần LOC `vifast-core` (`Q3`, `D2-262`)**: giữ nguyên mục tiêu **≤ 25.000 dòng mã sản phẩm `[ƯL]`** (loại trừ `*_tests.rs`/`test_lock.rs`/`tests/`/`#[cfg(test)]`), giữ cứng R1 `≤ 1.500` dòng/tệp.
   - **Ràng buộc `unsafe` driver U-mode (`D2-17`/`D2-101`/`D2-264`/`D2-269`/`D2-273`)**: mọi crate driver User Space trong `v2/user/` **giữ `#![forbid(unsafe_code)]`** (`grep -rc "unsafe"` = 0); mọi truy cập MMIO/DMA đi qua `MmioRegion`/`DmaBuf` (`DmaBuf::new` đòi token `DmaRegion` `!Copy`/`!Clone`, backend volatile `pub(crate)`) do `v2/user/runtime/{mmio,dma}.rs` cung cấp và `vifast-rt` tái xuất (`KT-420d` DONE).
   - **Nguồn seed `EntropyPool` hậu `KT-423d` (`D2-264`/`D2-271`/`D2-274` R3)**: `vifast-core/Cargo.toml` đã sạch 0 dep `vifast-virtio`; `KT-423d` độc quyền dọn 2 doc-comment trong `entropy.rs` & giữ nguồn HAL tối giản (jitter/`RDRAND`/`RNDR`/DTB), cấm `KT-423f` sửa `vifast-core/**`.
   - Sub-agent chỉ chạy **T0 (`v2 t0`) + T1 (`v2 gate --dev`)** ở Giờ Thấp điểm DeepSeek (`0,5×`); Lead gom lô chạy **T2 (`v2 gate --fast`) + `L1-medium`/`L1-full` + Miri + `v2 mutants --all` + `vifast-bench`** ở Giờ Cao điểm (`2×`, 0 token LLM, `D2-256`).
   - Không nới ngưỡng, không nới `b1.1-ratchet.toml` (PA B chỉ phân loại 2 dịch vụ kernel `loop_svc.rs`/`mem_svc.rs` sang `kernel_service_files=2`, mục mới = 0, `stale=0` bắt buộc sau merge), không retry `D2-07`, không GitHub Actions `D2-241`.
   - **Cửa sổ sửa `spec/` được Agent 0 cấp phép tường minh (`D2-261`..`D2-274`, giữ `abi_version = 1`, `min_compat = 1`, `boot_abi 2 → 3` ở `KT-420e`)**:
     - *Đã DONE & ĐÓNG*: `KT-417`, `KT-417b`, `KT-417d`, `KT-417c`, `KT-420`, `KT-420b`, **`KT-419`**.
     - *0 chạm `spec/`*: **`KT-419e`**, **`KT-419d`**, **`KT-419f`**, `KT-420d` (DONE), **`KT-420f`**, **`KT-421..KT-424c`**.
     - *Còn mở (1 chủ `spec/abi.toml` / đợt, ĐÃ CẤP PHÉP TRƯỚC)*: **`KT-420c`** (đang chạy: `Tcb.Exec` + `errors 4/9/10`), **`KT-419c`** (`IrqControl.GetMsi`), **`KT-419b`** (`IOSpace` + `Frame.{MapIo,UnmapIo}` + 4 `[method_signature]` F6), **`KT-420e`** (`boot_abi 2→3` ô `35..39` + `Frame.GetAddress`). Mọi task khác cấm sửa `spec/`.

---

## 3. Đồ thị Sóng thi công (`KT-400..KT-424` — 78 task, 4 Chặng, cập nhật `D2-274`)

```text
[CHƯƠNG TRÌNH ĐẠI TU KIẾN TRÚC VIFASTOS (D2-259 .. D2-274 — 0 chờ duyệt tới hết KT-424!)]
  │
  ═══════════════════════════════════════════════════════════════════════════════
  CHẶNG 0 — DỌN MẶT BẰNG, RATCHET & USER WORKSPACE         [DONE 100 % — 9/9 task]
  ═══════════════════════════════════════════════════════════════════════════════
  ✓ W1–W2: KT-400, KT-401, KT-401b, KT-402, KT-403, KT-404, KT-405, KT-406, KT-407
  │
  ═══════════════════════════════════════════════════════════════════════════════
  CHẶNG 1 — LÕI KÉP, HAL SẠCH, KTEST CHUNG & UEFI          [DONE 100 % — 12/12 task]
  ═══════════════════════════════════════════════════════════════════════════════
  ✓ W3–W4: KT-402b, KT-404c, KT-404d, KT-408, KT-408b, KT-409, KT-409b,
           KT-410, KT-411, KT-411b, KT-414, KT-414b
  │
  ═══════════════════════════════════════════════════════════════════════════════
  CHẶNG 2 — SMP 4 HART, 1 CÂY CAP DUY NHẤT & ABI SẠCH        [28/28 DONE — 100 % 🎉]
  ═══════════════════════════════════════════════════════════════════════════════
  ✓ W5–W8g-4: KT-412, KT-413/413b/413c, KT-415, KT-416/416b, KT-417..417l [heavy PASS: L1-med 40k + mutants 36/36 + Miri 7530 s!],
              KT-408c..g, KT-418..418d [Nút thắt #11 DONE 100 %!]
  │
  ═══════════════════════════════════════════════════════════════════════════════
  CHẶNG 3 — MICROKERNEL ĐÚNG NGHĨA: ĐẨY SẠCH DRIVER & DỊCH VỤ RA USER SPACE (B1.2)
  ═══════════════════════════════════════════════════════════════════════════════
  ✓ W8a/c/h-1 [DONE — 4/29]: KT-420, KT-420b, KT-420d [F1 DmaRegion + 43 test + objdump u1a.elf], KT-419 [IrqTable 288 B + rv PLIC + Q5 + mut-irq-no-ack; T2 PASS 84/84 @cf6c24ed 816 s!]
  │
  ▼ ĐỢT W8j-1 [ĐANG CHẠY — slot 2 `task/kt420c` từ `cf6c24ed`, chủ `spec/abi.toml`!]
  └── [Slot 2 — P0 ĐANG CHẠY]   KT-420c [READY] (spec Tcb.Exec + errors 4/9/10 + invoke_exec.rs + rv thật + a64/x64=18 + ktest_exec + rt::exec_at)
        └──► [Lead merge + T2 trước 09:50 JST → Cao điểm 1 10:00 JST chạy L1-full 400k phủ gộp 417l+W8h-1+420c §6.3!]
  │
  ▼ ĐỢT W8h-2 [READY (`D2-273`) — 2 Slot song song 0 % CHỒNG TỆP | 1 chủ spec/abi.toml]
  ├── [Slot 1 — P0 spec/]       KT-419c [READY] (a64 GIC SPI + x64 IOAPIC comirq→apic + a64 MAIR-device + IrqControl.GetMsi PCI MSI/MSI-X + TAP a64/x64)
  └── [Slot 2 — P0 0 spec/]     KT-419e [READY] (suite-irq/ktest-irq rv + irq_mmio.rs forbid(unsafe): Device Untyped UART0 → MmioRegion::read_u8(LSR) + DEVICE+EXEC ⇒ WxViolation)
        └──► [Lead merge + T2 | Cao điểm 2 chạy v2 mutants --all (37 mục gồm mut-irq-no-ack)!]
  │
  ▼ ĐỢT W8i-1 [1 chủ spec/abi.toml — gộp VM_MAX_UNTYPEDS 4→6 giải P0 KT-420e (`D2-274`)]
  └── [Slot 1 — P0 ĐƯỜNG GĂNG]  KT-419b (2,5 h: spec IOSpace + MapIo/UnmapIo + 4 F6 + core IoTable 816 B + VM_MAX_UNTYPEDS 4→6 [+496 B] ⇒ 1 lần tái neo 8 pin lên 181.424 B + 6 móc revoke + 2 móc mut-io + FakeIommu/NoopIommu)
        └──► [Lead merge + T2]
  │
  ▼ ĐỢT W8i-2 [2 Slot song song 0 % CHỒNG TỆP (`D2-274`) — 0 chạm spec/, 0 chạm vifast-core!]
  ├── [Slot 1 — P0]             KT-419d (3 h: plat-common/iommu_wire.rs + glue 3 arch + ca âm #2 ktest-iommu rv & negative boot a64/x64)
  └── [Slot 2 — P0]             KT-419f (0,75 h: G5 4 chữ ký check_abi.py 31→33 + 2 mutant mutants.toml 56→58 + Miri)
        └──► [Lead merge + T2]
  │
  ▼ ĐỢT W8j-3 [1 chủ spec/abi.toml — MỞ KHOÁ W9 (`D2-274`: 0 tái neo pin vì khe 5 & 6 mở ở 419b!)]
  └── [Slot 1 — Device Handoff] KT-420e (2,5 h: spec boot_abi 2→3 ô 35..39 + Frame.GetAddress + rv caps thật khe 5/6 + pci_probe.rs 0 ảnh mới + v2/user/pcidrv/ 6 host test)
        └──► [Lead merge + đăng ký vifast-pcidrv + T2]
  │
  ▼ ĐỢT W9 — CRATE U-MODE SONG SONG (0 chạm v2/kernel/ & v2/test/boot/, R2 `D2-274`) & TUẦN TỰ 3 CUTOVER + 0 DÒNG KERNEL NVMe
  ├── [Đợt A — 4 Slot 0 % chồng] KT-420f (a64/x64 MCFG/MAIR/BAR) ∥ KT-421 (netsrv drv) ∥ KT-422 (blksrv) ∥ KT-423 (gpusrv)
  ├── [Đợt B — 4 Slot 0 % chồng] KT-421b (netsrv stack) ∥ KT-422b (fssrv+rt::exec(path)) ∥ KT-423c (inputsrv) ∥ KT-423b (nvmesrv proto)
  ├── [Đợt C — 1 Slot entropy]   KT-423d (rngsrv + độc quyền entropy.rs, 0 boot)
  └── [Tuần tự Cutover & Wire]   KT-421c (nối netsrv QEMU + xoá net/tcp/net_svc, stale=11→0, EP 17→11)
                              →  KT-422c (nối blksrv+fssrv QEMU + xoá blk/proc_fs, stale=5→0, EP 11→10)
                              →  [Lead prep kernel_service_files=[]] + [Song song: KT-423i (conchan+pci_wire → plat-common) ∥ KT-424b (ViShell) ∥ KT-424c (PoC std U1b)]
                              →  KT-423f (nối gpu/input/rng QEMU + xoá 8 tệp cuối & 0 vifast-virtio trong 6 Cargo.toml kernel, drv=0, kernel_service_files=2!)
                              →  KT-423g (nvmesrv.elf nạp qua exec(path) từ đĩa trên QEMU -device nvme = 0 DÒNG v2/kernel/ THẬT!)
                              →  KT-423h (nvmesrv blk.vidl+namesrv+fssrv trên NVMe = tổng 0 DÒNG v2/kernel/!)
        └──► [Cao điểm: Lead merge hạ ratchet stale=0 + T2 + v2 mutants --all]
  │
  ▼ ĐỢT W10c [Chốt Kiến trúc Sạch — KHÔNG soak phát hành, chốt ~T6–T7 2026-12-05/06]
  └── [Chốt Kiến trúc Sạch]      KT-424 (2,5 h: sunset EP_* cuối → namesrv + tích hợp vishell/u1b + T2 + L1-medium 40k 2 Store + Miri + mutants + bench + 5 bất biến máy!)
```

---

## 4. Bảng đặc tả chi tiết 78 task (`KT-400..KT-424`, mọi task ≤ 3 h)

### Chặng 0, Chặng 1 & Chặng 2 — 🎉 ĐÃ HOÀN TẤT 100 % (49/49 task `DONE`!)

- **Chặng 0 (`9/9 DONE`)**: `KT-400` (dọn kho/v1), `KT-401` (xả R1 + ELF 32 KiB + `NBSend` một luật + `.corespace` NOLOAD rv), `KT-401b` (W^X 4 KiB rv + `.corespace` NX 3 arch), `KT-402` (`BootInfo` v1 + DTB/ACPI), `KT-403` (ratchet `B1.1` + `v2 mutants` + telemetry + `vifast-trace` + `vifast-bench`), `KT-404` (`v2/user/` Cargo workspace + `vifast-kbuild` + `N-7` + 9 crate `forbid(unsafe_code)`), `KT-405` (`CoreObserver` + `PerHartState` + intrusive ready queue + `TcbCore`/`EndpointCore` + dọn clippy `vifast-core`), `KT-406` (UART RX IRQ 3 arch + `LD_PRELOAD`), `KT-407` (tooling + `run-common.sh` + vá `guard_selftest` case 9 + `B3` lockfile).
- **Chặng 1 (`12/12 DONE`)**: `KT-402b` (harness `a64 -dtb` + `x64 fw_cfg` + ca âm), `KT-404c` (3 lockfile + gom `build.rs` 698→534), `KT-404d` (`check-boot-abi.py` bước cổng 85), `KT-408` (`KernelStore` + `Machine<S,O>` + ring trace `.corespace`), `KT-408b` (`pmemsave` đầu-cuối + vá `#[used]` `RING` + 3 đột biến `mut-ring-*`), `KT-409`/`KT-409b` (đại tu HAL + `TableMemory`/Sv39 → `vifast-pte` + `vifast-plat-riscv64-logic` + nối `clippy` kernel vào `v2 check`), `KT-410` (`UntypedStore` + `BootArena` + `SimHeapStore` + gỡ `vifast-model` `B2`), `KT-411`/`KT-411b` (`vifast-ktest` generic + `IrqMcsLock<T,S>` chung + gom 14 `[[bin]]` → 2), `KT-414`/`KT-414b` (UEFI `x86_64` OVMF & `aarch64` AAVMF + `BootSource::Uefi`).
- **Chặng 2 (`28/28 DONE — 100 %`)**: `KT-412`, `KT-413`/`413b`/`413c`, `KT-415`, `KT-416`/`416b`, `KT-417`/`417b`/`417d` p1/`417c`/`417e`/`417f`/`417g`/`417h`/`417i`/`417j`/**`417k`** (`0ff739ad`, T2 `84/84` `769 s`, product `71/71`, `aobj::machine()` `87→0`, Lối 4 `ktest-pager` 9 TAP + `ktest-user` 29 TAP)/**`417l`** (`0f5acc9f`/`3a6dbb8`, T2 `84/84` `780 s`, **7/7 đích B7 = 0**, heavy PASS `c54a7fb`: `L1-medium 40k 165 s` + `mutants 36/36 KILLED` + `Miri 7530 s dirty=0`), `KT-408c`/`408d`/`408e`/`408f`/`408g`, `KT-418`/`418b`/`418c`/`418d` (**Nút thắt #11 DONE 100 %**, `soak-x86_64 -cpu max 600/600`!).

### Chặng 3 — Microkernel Đúng nghĩa: Đẩy sạch Driver & Dịch vụ ra User Space (`B1.2`, `4 DONE` + `3 READY` [`KT-420c` đang chạy, `KT-419c`, `KT-419e`] + `22 BLOCKED` — ĐỀU ≤ 3 h & 100 % PRE-APPROVED!)

- **Đã `DONE` trong Chặng 3 (`4 task`)**:
  - **`KT-420`**: 6 `.vidl` chuẩn + stub `vifast-idl` typed + `namesrv` + trait `PageSource` `vifast-rt`.
  - **`KT-420b`**: `BootCapLayout` v2 `boot_abi=2` 3 trường 6 B + PA (a) Ratchet Sunset `EP_NAMES ≤ 17` + đóng `G5` + `# build:` ktest `a64`/`x64`.
  - **`KT-420d`** (`4cbe520f` → `057260c` → `cf6c24e`, T2 PASS `84/84` `816 s` `7de2fd3`, chốt vô điều kiện `D2-273`): `MmioRegion`/`DmaBuf` (`DmaRegion` `!Copy`/`!Clone`, backend `pub(crate)`, 4 rào chắn, `vifast-urt` 43/43 PASS) + `PageSource` `FramePages<2>` (`heap_bytes=8192`, `src=frame frames=2`) + quét ELF thật `u1a.elf` 0 lệnh đặc quyền.
  - **`KT-419`** (`5a9420da` → `a43c268`, T2 PASS `84/84` `816 s` `7de2fd3`, chốt vô điều kiện `D2-273`): `spec/abi.toml` `IrqControl`/`IrqHandler` → `core` (giữ `GetMsi` tới `KT-419c`), `IrqTable` 288 B (`Machine 180.112 B`, `PARTS=31`, `scalars=311`, `padding=1`), `rv` PLIC, 4 bản vá review (hook nguyên tử, biên 0/1024, Q5 `ObjId` thật, `Delete/Revoke` finalise), `mut-irq-no-ack` KILLED `14,6 s` (`vifast-core` 209/209 PASS, `check_abi` 31/31); gạch (4b) MMIO `UART0` U-mode tách sang `KT-419e`.

| Mã | Ưu tiên | Task | Phụ thuộc | Ngân sách | Tiêu chí xong (DoD) & Phán quyết `D2-269`..`D2-274` |
|---|---|---|---|---|---|
| **KT-419e** | P0 | **Driver Infra P1a-2 (W8h-2 — `READY` SONG SONG `KT-419c` 0 % CHỒNG TỆP `D2-273`): Bằng chứng ảnh thật U-mode Device Untyped MMIO `UART0_BASE` (`MmioRegion::read_u8(LSR)` + `DEVICE+EXEC ⇒ WxViolation`)** | `KT-419, KT-420d` | 1,5 h | **`READY` (`D2-273` PA (a), 0 `spec/`/`vifast-core`/`v2/user/Cargo.{toml,lock}`, 0 % chồng `KT-419c`!)**: `suite-irq`/`ktest-irq` `rv` + `v2/user/programs/irq_mmio.rs` (`#![forbid(unsafe_code)]`, `--cfg rt_alloc`): Device Untyped `UART0_BASE` → `Frame.Map(device=true, RW)` → `MmioRegion::read_u8(5)` (`LSR & 0x60 != 0`) + ca âm `DEVICE+EXEC ⇒ WxViolation (4)` + `expected.txt`/`ktest.sh` (`selftest.sh` PASS) + `objdump` 0 đặc quyền; T2 PASS. |
| **KT-419c** | P0 | **Driver Infra P1b (W8h-2 — `READY` SONG SONG `KT-419e` 0 % CHỒNG TỆP!): `aarch64` GIC SPI + `x86_64` IOAPIC (`comirq→apic`) + `a64` MAIR-device + `IrqControl.GetMsi` (PCI MSI/MSI-X) + TAP IRQ `a64`/`x64`** | `KT-419` | 2,5 h | **`READY` (`D2-269`/`D2-273`, chủ `spec/abi.toml` chỉ gỡ `GetMsi`; KHÔNG song song `KT-420c`!)**: `a64` GIC SPI + MAIR-device; `x64` IOAPIC `comirq→apic`; gỡ `unsupported` `IrqControl.GetMsi` + routing PCI MSI/MSI-X; TAP IRQ `a64`/`x64` đồng bộ `tap-parity.sh`; T2 PASS. |
| **KT-419b** | P0 | **Driver Infra P2a (W8i-1 — gộp `VM_MAX_UNTYPEDS 4→6` giải P0 `420e` `D2-274`): `spec/abi.toml` `IOSpace` + `Frame.{MapIo,UnmapIo}` + Core `IoTable` (816 B) + `VM_MAX_UNTYPEDS 4→6` (+496 B) + 1 lần tái neo 8 pin (`181.424 B`) + 6 móc revoke** | `KT-419c, KT-419e` | 2,5 h | **(PRE-APPROVED `D2-269`/`D2-274`, chủ `spec/abi.toml` W8i-1)**: 4 chữ ký F6 (`MapIo`/`UnmapIo`/`Attach→[domain]`/`Flush`), **1 `IOSpace` ↔ 1 BDF** (`Busy 14`), `domain=0..=3` core cấp trả `a1` chỉ đọc, **thiếu IOMMU ⇒ `NotSupported 18` fail-closed**; `IoTable` (816 B) + **`VM_MAX_UNTYPEDS 4→6`** (+496 B ⇒ `StaticStore::Vm=7.896 ≤ 12.288 B`, 1 lần tái neo 8 pin lên **`181.424 B`**, `PARTS=32`, `scalars=311`, `padding=1`, `budget-common` `181.423`, dư `3.408 B` dưới `184.832 B`, `VmObjMeta=20 B`); 6 móc revoke (thân trong `core_io.rs`) + đặt sẵn 2 móc `mut-io-*`; host `FakeIommu`+`NoopIommu`; T2 PASS. |
| **KT-419d** | P0 | **Driver Infra P2b (W8i-2 — SONG SONG `KT-419f` 0 % CHỒNG TỆP!): Codec `plat-common/src/iommu_wire.rs` + Glue 3 arch + Ca âm #2 DMA ngoài `IOSpace` trên QEMU 3 arch (`D2-271`/`D2-274`)** | `KT-419b` | 3 h | **(PRE-APPROVED `D2-269`/`D2-271`/`D2-274`, 0 `spec/`/`vifast-core`/`vifast-virtio`)**: `plat-common/src/iommu_wire.rs` (`forbid(unsafe)`) + glue 3 arch (khoá ngoài `Machine`) + ca âm #2 `ktest-iommu` `rv` & negative boot `a64`/`x64` (`reason=UNMAPPED abi=NotMapped(11) canary_intact=1`, 0 đổi `TAP_TESTS=50`); T2 PASS. |
| **KT-419f** | P0 | **Driver Infra P2c (W8i-2 — SONG SONG `KT-419d` 0 % CHỒNG TỆP `D2-274`): G5 4 chữ ký `check_abi.py` (`31→33`) + 2 mutant `mutants.toml` (`56→58`) + Miri** | `KT-419b` | 0,75 h | **(PRE-APPROVED `D2-274`, 0 `spec/`/`vifast-core`, 0 % chồng `KT-419d`!)**: mở rộng G5 `check_abi.py` cho `core_io.rs`/`invoke_io.rs` (`31→33`) + khai báo & kiểm KILLED `mut-io-attach-no-busy` & `mut-io-frame-free-gate` (`56→58`) + Miri `core_io`; T1/T2 PASS. |
| **KT-420c** | P0 | **User Space P2b-1 (`READY` ĐANG CHẠY — slot 2 `task/kt420c`, KHOÁ `spec/abi.toml` & `kbin-riscv64`): `spec/abi.toml` `Tcb.Exec(elf_frame)` + `invoke_exec.rs` + `rv` thật (`a64`/`x64` = 18) + `ktest_exec` + `vifast_rt::exec::exec_at`** | `KT-417l, KT-420b` | 2,5 h | **`READY` ĐANG CHẠY (`D2-269`/`D2-272`/`D2-273`)**: gỡ `unsupported` `Tcb.Exec` + `errors 4/9/10`; `invoke_exec.rs` (0 trường mới `TcbCore`); `rv` thật (`a64`/`x64`=18); `ktest_exec` + `rt::exec_at`; T2 PASS. |
| **KT-420e** | P0 | **Mở khoá W9 (W8j-3 — cắt ≤ 2,5 h, 0 tái neo pin `D2-274`): `boot_abi 2→3` (ô `35..39`) + `Frame.GetAddress` + `rv` thật (khe 5/6) + `v2/user/pcidrv/` (`forbid(unsafe)`)** | `KT-419d, KT-419e, KT-419f, KT-420c, KT-420d` | 2,5 h | **(PRE-APPROVED `D2-271`/`D2-274`, chủ `spec/abi.toml` W8j-3, 0 tái neo pin!)**: `boot_abi 2→3` ô `35..39` (`self_vspace`, `ram_untyped` khe 6 riêng, `irq_ctrl`, `pci_ecam` boot Frame 2 MiB, `pci_mmio` khe 5 Device Untyped; app thường `0xFFFF` có ca âm); `Frame.GetAddress` (`4 errors`, mọi `Frame` có `RIGHT_READ`); `pci_probe.rs` trong ảnh sản phẩm `rv` (0 ảnh ktest mới, 1 `pv_need`); `v2/user/pcidrv/` (`forbid(unsafe)`, 6 host test, Lead đăng ký lúc merge); T2 PASS. |
| **KT-420f** | P0 | **W9-0 (SONG SONG W9 Đợt A `0 %` chồng tệp `D2-274`): Cấp cap thiết bị thật `aarch64` (MAIR-device e2e) & `x86_64` (ACPI MCFG runtime + `-M pc` `0xFFFF` + BAR 12 MiB)** | `KT-420e` | 1,5 h | **(PRE-APPROVED `D2-274`, 0 `spec/`/`vifast-core`, 0 % chồng W9 Đợt A!)**: `a64` ô `35..39` + MAIR e2e QEMU; `x64` ACPI MCFG runtime + ca âm `-M pc ⇒ 0xFFFF` fail-closed + `pci_mmio` BAR 12 MiB + PCD; test `pcidrv` BAR đa kích thước; T2 PASS. |
| **KT-421** | P0 | **W9-1a (song song, 0 kernel/boot) — `netsrv` p1: Driver `virtio-net` U-mode trong `v2/user/netsrv/` (`forbid(unsafe)`)** | `KT-420e, KT-406` | 2,5 h | **(PRE-APPROVED `D2-271`/`D2-274` R2, 0 `spec/`/`v2/kernel/`/`v2/test/boot/`/3 tệp Lead)**: `virtio-net` trên `pcidrv`/`MmioRegion`/`DmaBuf`/`IOSpace`/`IrqHandler` (`0 unsafe`), `cargo check` bare-metal + `objdump` + host tests RX/TX; T1 PASS. |
| **KT-421b** | P0 | **W9-1b (song song, 0 kernel/boot) — `netsrv` p2: Ngăn xếp `vifast-net` + `socket.vidl` (`ping`/`ifconfig`) + `namesrv` + host e2e** | `KT-421` | 2,5 h | **(PRE-APPROVED `D2-271`/`D2-274` R2, 0 `spec/`/`v2/kernel/`/`v2/test/boot/`/3 tệp Lead)**: DHCP/ARP/ICMP/UDP/DNS/TCP + `socket.vidl` + `namesrv` (`0 unsafe`), bare-metal check + `objdump` + host e2e (QEMU ở `421c`); T1 PASS. |
| **KT-421c** | P0 | **W9-1c (TUẦN TỰ cutover #1) — Nối `netsrv` QEMU thật & xoá `virtio-net`/`tcp`/`net_svc` khỏi kernel (`stale=11→0`, `EP_NAMES 17→11`)** | `KT-421b` | 2,5 h | **(PRE-APPROVED `D2-271`/`D2-274` R2/R4)**: nối `netsrv` vào `build.rs` + QEMU `ping`/`ifconfig`; xoá 8 tệp + 3 `dep_edges` + 6 `EP_NET*` (kèm bản sao U-mode, `17→11`); nhánh `stale=11`, sau merge **`dep_edges=0, driver_files=15, stale=0`**; ca âm `B1.1-DRIVER`; T2 PASS. |
| **KT-422** | P0 | **W9-2a (song song, 0 kernel/boot) — `blksrv`: Driver `virtio-blk` U-mode (`blk.vidl`) trong `v2/user/blksrv/` (`forbid(unsafe)`)** | `KT-420e` | 2,5 h | **(PRE-APPROVED `D2-271`/`D2-274` R2, 0 `spec/`/`v2/kernel/`/`v2/test/boot/`/3 tệp Lead)**: `virtio-blk` trên `pcidrv` (`0 unsafe`), `blk.vidl` + bare-metal check + `objdump` + host tests (QEMU ở `422c`); T1 PASS. |
| **KT-422b** | P0 | **W9-2b (song song, 0 kernel/boot) — `fssrv` (`vifast-fs`/`vfs` qua `blk.vidl` → `fs.vidl`) + `vifast_rt::exec::exec(path)`** | `KT-422, KT-420c` | 2,5 h | **(PRE-APPROVED `D2-271`/`D2-274` R2, 0 `spec/`/`v2/kernel/`/`v2/test/boot/`/3 tệp Lead)**: `v2/user/fssrv/` (`0 unsafe`, đủ lệnh FS + persist) + `namesrv` + `rt::exec::exec(path)` + bare-metal check + `objdump` + host e2e; T1 PASS. |
| **KT-422c** | P0 | **W9-2c (TUẦN TỰ cutover #2) — Nối `blksrv`+`fssrv` QEMU thật & xoá `virtio-blk`/`proc_fs` khỏi kernel (`stale=5→0`, `EP_NAMES 11→10`)** | `KT-421c, KT-422b` | 2,5 h | **(PRE-APPROVED `D2-271`/`D2-274` R2/R4)**: nối `blksrv`+`fssrv` vào `build.rs` + QEMU `ls`/`cat`/`write`/`exec(path)` + persist; xoá 5 tệp + `proc_fs.rs` + gỡ `vifast-fs`/`vfs` + xoá `EP_FS` (kèm bản sao U-mode, `11→10`); nhánh `stale=5`, sau merge **`driver_files=10, stale=0`**; T2 PASS. Sau merge, Lead prep `kernel_service_files=[]`. |
| **KT-423** | P1 | **W9-3a (song song, 0 kernel/boot) — `gpusrv`: Driver `virtio-gpu` U-mode trong `v2/user/gpusrv/` (`forbid(unsafe)`, PPM 23/23)** | `KT-420e` | 2,5 h | **(PRE-APPROVED `D2-271`/`D2-274` R2, 0 `spec/`/`v2/kernel/`/`v2/test/boot/`/3 tệp Lead)**: `virtio-gpu` (`0 unsafe`), 23/23 PPM golden host tests + bare-metal check + `objdump` (QEMU ở `423f`); T1 PASS. |
| **KT-423c** | P1 | **W9-3b (song song, 0 kernel/boot) — `inputsrv`: Driver `virtio-input` U-mode trong `v2/user/inputsrv/` (`forbid(unsafe)`)** | `KT-420e` | 2 h | **(PRE-APPROVED `D2-271`/`D2-274` R2, 0 `spec/`/`v2/kernel/`/`v2/test/boot/`/3 tệp Lead)**: `virtio-input` (`0 unsafe`) + bare-metal check + `objdump` + host tests sự kiện (QEMU ở `423f`); T1 PASS. |
| **KT-423d** | P1 | **W9-3c (độc quyền `entropy.rs`, 0 boot) — `rngsrv` (`virtio-rng` U-mode `forbid(unsafe)`) + tối giản `EntropyPool` HAL kernel (`D2-274` R3)** | `KT-420e` | 2 h | **(PRE-APPROVED `D2-271`/`D2-274` R3, 0 `spec/`/`kbin-*/build.rs`/`v2/test/boot/`/3 tệp Lead)**: `v2/user/rngsrv/` (`0 unsafe`) + dọn 2 doc-comment `vifast_virtio` trong `vifast-core/src/entropy.rs` (`vifast-core/Cargo.toml` đã sạch) & giữ HAL jitter/RDRAND/DTB; cấm `423f` sửa `vifast-core`; T1 PASS. |
| **KT-423i** | P1 | **W9-3d-prep (`D2-274` R1 PA (a), trước `KT-423f`) — Dời `conchan.rs` (125 LOC) + trích `pci_wire.rs` (~180 LOC) sang `vifast-plat-common`** | `KT-422c` | 2,5 h | **(PRE-APPROVED `D2-274` R1, 0 `spec/`/`vifast-core`)**: dời `conchan.rs` + 7 điểm gọi UART console và trích `pci_wire.rs` + đường boot/IOMMU `plat-*/src/pci.rs` khỏi `vifast-virtio` ⇒ mở đường `KT-423f` đạt `grep "vifast-virtio" v2/kernel/*/Cargo.toml = 0` trong ≤ 2,5 h; T2 PASS. |
| **KT-423f** | P1 | **W9-3d (TUẦN TỰ cutover #3) — Nối `gpu`/`input`/`rng` QEMU thật & xoá `virtio_{gpu,input,console}` + 0 `vifast-virtio` khỏi kernel (`driver_files=0`, `kernel_service_files=2`!)** | `KT-422c, KT-423, KT-423c, KT-423d, KT-423i` | 2,5 h | **(PRE-APPROVED `D2-271`/`D2-274` R1/R2/R3, cấm sửa `vifast-core/**`)**: nối `gpusrv`/`inputsrv`/`rngsrv` QEMU thật; xoá 8 tệp cuối (`stale=8`), gỡ sạch `vifast-virtio` khỏi cả 6 `v2/kernel/*/Cargo.toml` (**0 dòng**!); sau merge **`dep_edges=0, driver_files=0, kernel_service_files=2, stale=0`**; ca âm `B1.1-DRIVER`; T2 PASS. |
| **KT-423b** | P1 | **W9b-1 (song song, 0 kernel/boot) — `nvmesrv` p1: Lõi giao thức NVMe + MSI-X thuần (`v2/user/nvmesrv/`, `forbid(unsafe)`)** | `KT-420e` | 2,5 h | **(PRE-APPROVED `D2-271`/`D2-274` R2)**: Admin/IO SQ+CQ, `Identify`, `CreateIOCQ/SQ`, `Read/Write` PRP + MSI-X + bare-metal check + `objdump` + host tests (`0 unsafe`); **`git diff -- v2/kernel/ v2/test/boot/` = 0 dòng**; T1 PASS. |
| **KT-423g** | P1 | **W9b-2 (0 DÒNG `v2/kernel/` THẬT QUA `exec(path)`!) — `nvmesrv` p2: Driver chạy thật trên QEMU `-device nvme` (`pcidrv`/`MmioRegion`/`DmaBuf`/`IOSpace`/`GetMsi`) + ca âm DMA** | `KT-423b, KT-422c, KT-419d` | 2,5 h | **(PRE-APPROVED `D2-271`/`D2-274` R2)**: đóng gói `nvmesrv.elf` lên ảnh đĩa (`v2/test/boot/`) & nạp từ User Space qua `exec(path)`/`Tcb.Exec` trên QEMU `-device nvme` (`# nvme:` TAP + ca âm DMA ngoài `IOSpace`); **`git diff -- v2/kernel/` = 0 dòng (kể cả `build.rs`!)**, `0 unsafe`; T1 PASS. |
| **KT-423h** | P1 | **W9b-3 (0 DÒNG `v2/kernel/` THẬT!) — `nvmesrv` p3: Nối `blk.vidl` + `namesrv` + `fssrv` trên NVMe & Chứng nhận cuối Kiến trúc 5 tầng** | `KT-423f, KT-423g` | 2 h | **(PRE-APPROVED `D2-271`/`D2-274`)**: `fssrv` đọc/ghi bền trên NVMe QEMU (nạp qua `exec(path)`); **tổng cả 3 task `KT-423b/g/h`: 0 dòng `v2/kernel/`**, `0 unsafe`, giữ cứng `dep_edges=0, driver_files=0, kernel_service_files=2, stale=0`; T2 PASS. |
| **KT-424b** | P1 | **W10a (SONG SONG `KT-424c` `0 %` chồng tệp `D2-274` R5) — `ViShell` (`v2/user/vishell/`, `forbid(unsafe)`) trên `vifast-rt` + `.vidl` + `exec(path)` + ViScript** | `KT-422c` | 3 h | **(PRE-APPROVED `D2-274` R5, 0 `spec/`/`vifast-core`)**: shell tương tác + chạy kịch bản ViScript gọn trên `vifast-rt` + `.vidl` + `viscript-vifast.sh` (0 CI) + host tests + `objdump` 0 đặc quyền; T1 PASS. |
| **KT-424c** | P1 | **W10b (SONG SONG `KT-424b` `0 %` chồng tệp `D2-274` R5) — PoC Rust `std` PAL `U1b` (`v2/user/u1b-std/`: `write`/`clock`/`alloc`/`fs`/`thread`)** | `KT-422c` | 2,5 h | **(PRE-APPROVED `D2-274` R5, 0 `spec/`/`vifast-core`)**: lớp PAL `sys::pal::vifast` trên `WaitAddr`/`ClockRead`/`PageSource`/`fs.vidl` + nhị phân PoC + `objdump` 0 đặc quyền + host tests; T1 PASS. |
| **KT-424** | P1 | **W10c (CHỐT ĐẠI TU `D2-274` R4/R5) — Dọn sạch `EP_*` legacy sang `namesrv` + Tinh gọn `plat-*` & Kiểm toán Kiến trúc Chốt chặng (không soak)** | `KT-414, KT-414b, KT-417c, KT-408f, KT-408g, KT-418d, KT-420f, KT-421c, KT-422c, KT-423f, KT-423h, KT-424b, KT-424c` | 2,5 h | **(PRE-APPROVED `D2-259`..`D2-274`)**: sunset nốt `EP_*` (`proc_abi.rs` + `check-boot-abi.py` + bản sao U-mode) → `namesrv`; tích hợp `vishell`+`u1b-std`; Kiểm toán kiến trúc sạch (KHÔNG soak): T2 PASS (`HARDENING_REQUIRE_FULL=1` SMEP+SMAP 50/50) + `L1-medium` 40k (2 Store) + Miri + `mutants --all` (100 % KILLED) + `vifast-bench --bkl` + đủ **5 bất biến máy** (`driver_files=0`, `kernel_service_files=2`, `0` `vifast-virtio` trong `v2/kernel/*/Cargo.toml`, `0` `[limits.plat]`, `0` `core_foreign`/`static mut MACHINE`/`aobj::machine()`). |

---

## 5. Đường mở rộng dài hạn sau `KT-424` (khi kiến trúc đã vững tuyệt đối)

Nhờ kiến trúc 5 tầng sạch 100 % sau `KT-424`, mọi mở rộng về sau đều là plug-in hoặc server User Space — **không bao giờ phải refactor lõi hay phá vỡ ABI lần nữa**:
1. **Ưu tiên #1 hậu `KT-424` — Hiệu năng, Đa cụm & Lập lịch General toàn diện (`S3` / `F1`, ĐÃ KÍCH HOẠT NGƯỠNG bởi `KT-415`)**: `bench-bkl` (`v2/agent/JOURNAL/kt415-smp-tier2.md`) đã đo tranh chấp Big Kernel Lock bão hoà **39,6 % ở 2 hart và 92,7–93,5 % ở 4 hart** — vượt xa ngưỡng 10 %. Ngay sau khi `KT-424` chốt nền 0 driver trong kernel: (i) tách khoá theo `PerHartState` (đã cách ly sẵn từ `KT-405`), (ii) tham số hoá `HartSched::next` theo `KernelStore` (đóng nợ `store.rs:373-380` để chế độ `General` lập lịch đầy đủ mọi TCB `ObjId > 256` tới `GENERAL_MAX_OBJECTS = 1024`), (iii) nối `HartTier2` (`KT-415`) vào đường IPI nóng 3 arch, mở rộng đa cụm L3/NUMA (`Machine<UntypedStore>` theo cụm — khả thi nhờ bảng VM nằm hoàn toàn trong `KernelStore`, 0 global `static` theo `D2-262`/`D2-265`), và (iv) thêm `ipc_fastpath` `F1`.
2. **Phần cứng vật lý thật (`HW1`)**: nối bước nhảy `e_entry` UEFI (`KT-414`/`414b`), cài backend IOMMU vật lý Intel VT-d (`x86_64`) & ARM SMMUv3 (`aarch64`) sau trait `IommuOps` (`KT-419b`), bật `CR4.PCIDE` + `INVPCID` theo PCID trên CPU hỗ trợ thật (`KT-413b`), thay hàm trộn `EntropyPool` bằng ChaCha20 mật mã (`KT-418b`), boot `ViFastOs-General` qua USB UEFI (NVMe + xHCI USB + GOP) và `ViFastOs-Mission` (`StaticStore` + TMR-ready) cho nhúng an toàn cao.
3. **Ảo hóa (`VCpu` `H1..H2`) & Desktop (`G1..G5`)**: mở `VCpu` + `VSpace` khách (Linux guest), Compositor U-mode, `ViTerm`, bộ gõ `ViFastKey`, và âm thanh thời gian thực — và chỉ khi mọi thứ thật sự ổn định mới bàn tới kế hoạch đóng gói/phát hành.

