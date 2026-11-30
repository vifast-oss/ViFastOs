# KẾ HOẠCH ĐẠI TU & PHÁT TRIỂN KIẾN TRÚC VIFASTOS (`KT-400..KT-424`, 56 task ≤ 3 h — cập nhật `D2-265`)

**Người ban hành**: **Agent 0** (theo chỉ đạo trực tiếp của người điều phối, **D2-259** `2026-11-24`, hiệu đính **D2-260** `2026-11-25`, **D2-261**, **D2-262** & **D2-263** `2026-11-26`, **D2-264** `2026-11-28`, **D2-265** `2026-11-30`).
**Trạng thái**: **HIỆU LỰC NGAY — KẾ HOẠCH DUY NHẤT ĐANG CHẠY** (**42/56 `DONE`** = **75,0 %** — Chặng 0 & Chặng 1 xong 100 %, **W8c khép sạch 3/3 + đóng 100 % nợ audit cổng** dưới **T2 PASS 84/84 @ `d04f3c9f`**, L1-full 400k PASS, Miri PASS, `mutants --all` 36/36 KILLED, `soak-riscv64` 1000/1000, `soak-x86_64` 600/600; **3 `READY`** [`KT-417f`, `KT-408g`, `KT-418d`]; **11 `BLOCKED`** thuần DAG; **0 chờ duyệt** — và ngay sau khi Lead merge `spike/integration` `@2f30e7b4` + T2 `main` ở Cao điểm 1 sẽ đạt **45/56 = 80,4 % `DONE`**!). Toàn bộ các kế hoạch phát hành trước đây (`v2.0`, `v2.1`, `KT-348`, Chu kỳ 2/3 cũ) đã được **huỷ bỏ hoàn toàn** và lưu trữ tại `v2/agent/archive/reports/`.
**Nguồn sự thật**: [`AGENTS.md`](AGENTS.md), [`v2/AGENTS.md`](v2/AGENTS.md), [`docs/QUYET-DINH-sau-review.md`](docs/QUYET-DINH-sau-review.md), [`v2/agent/DECISIONS.md`](v2/agent/DECISIONS.md) (**D2-259**..**D2-265**), [`v2/agent/QUEUE.md`](v2/agent/QUEUE.md).
**Nhãn số liệu (QD §2.2 & §9 Q12)**: mọi hằng số thiết kế/ngân sách trong kế hoạch này mang nhãn `[TK]` (mặc định), giả thuyết `[GT]`, ước lượng `[ƯL]`; tuyệt đối không chứa số đo hiệu năng viết tay (mọi số đo chỉ dẫn từ nhật ký máy đo trong `v2/agent/JOURNAL/`).

> **Tuyên ngôn chỉ đạo (`D2-259`, cập nhật `D2-265`)**: **Bỏ toàn bộ áp lực phát hành (`v2.0` / `v2.1` / tag / báo cáo phát hành / `nightly --soak` 1.000×3 trên nền cũ).** Tập trung **100 % vào tái cấu trúc và hoàn thiện kiến trúc Microkernel sạch, minh bạch, dễ bảo trì và dễ mở rộng** — giữ vững kỷ luật kiểm chứng kỹ thuật (`T0`/`T1`/`T2` 84/84 gồm bước 86–87 `hardening-max` `-cpu max`, bước 88 `product-riscv64`, `validator-fixtures` 21/9/10/8, khoá đo `# measure-key:` F12, `step_l0_kernel` đủ lõi, `lib/tap-parity.sh`, `mutants --all` 36/36 KILLED, test đỏ-trước, `forbid(unsafe_code)` cả ở lõi lẫn mọi crate driver U-mode qua `MmioRegion`/`DmaBuf`, tối ưu cấu trúc thay vì global `static` hay nới trần `184.832 B`/`196.608 B`, giữ cứng trần General `32 KiB`/`640 KiB` và ratchet `B1.1`, không retry `D2-07`, không GitHub Actions `D2-241`, lịch giờ DeepSeek `D2-256`).

---

## 1. Kiến trúc Đích 5 tầng (Rõ ràng — 1 Nguồn sự thật — 0 Nhân bản)

Mọi task trong kế hoạch này đều phục vụ trực tiếp việc đưa cây mã về đúng **Kiến trúc Đích 5 tầng** dưới đây — chấm dứt dứt điểm **11 nút thắt** đã đo được trên mã nguồn:

```mermaid
flowchart TD
  subgraph L5["Tầng 5 — Hệ sinh thái User Space (Workspace Cargo thật: v2/user/)"]
    apps["Shell / ViShell (ViScript) / App Rust no_std & std (U1a/U1b)"]
    rt["vifast-rt + vifast-urt (stub .vidl typed, PageSource/Frame thật, BootCapLayout v2 6 B 3 trường DONE, MmioRegion/DmaBuf an toàn)"]
    srvs["Dịch vụ & Driver U-mode (forbid unsafe): procsrv/namesrv, netsrv (vifast-net), blksrv + fssrv (vifast-fs/vfs), gpusrv, inputsrv, rngsrv, nvmesrv"]
  end

  subgraph L4["Tầng 4 — Hợp đồng Giao tiếp (1 Nguồn sự thật)"]
    abi["spec/abi.toml (abi_version=1, boot_abi=2 DONE) + spec/kernel.toml (0 [limits.plat]) → vifast-abi (16 syscall, 19 lỗi, 1 bảng object)"]
    vidl["spec/protocols/*.vidl → vifast-idl (ns, proc, fs, blk, socket, term, meminfo, fsstat)"]
  end

  subgraph L3["Tầng 3 — Lõi Microkernel Thuần (v2/kernel/vifast-core — #![no_std], #![forbid(unsafe_code)])"]
    core["Machine<S: KernelStore, O: CoreObserver>\n• ĐÚNG 1 Cây Capability/MDB duy nhất (TCB, CNode, IPC, SC, Frame, PageTable, VSpace, IrqHandler, IOSpace) qua ArchVmOps\n• Cap 32 B (−12 KiB) + VmTables<MAP,FLUSH,UNT,NT> (A3: VmObjMeta 20 B × MAX_OBJECTS, 0 global static, 100 % Copy, đa cụm S3-ready)\n• Lõi Kép: StaticStore (Mission, 179.824 ≤ 184.832 B) & UntypedStore (General, ≤ 640 KiB, RAM động thật ≥512 TCB)\n• PerHartState tách rời Global Store + CoreObserver (NoopObserver 0 B sản phẩm / TestObserver sim & ktest)"]
  end

  subgraph L2["Tầng 2 — HAL Tối giản & Khởi động (v2/kernel/vifast-plat-* & vifast-kbin-*)"]
    pcommon["vifast-plat-common: ArchIrq, IrqMcsLock, CoreBridge, BootInfo v1, BootArena, FpuTracker, IommuOps, ElfLoader"]
    parch["vifast-plat-{riscv64,aarch64,x86_64}: CHỈ CÒN boot, trap/syscall, MMU/VSpace, IRQ, timer, SMP/IPI, FPU, console nguyên tử — 0 driver (driver_files=0)!"]
    kbin["vifast-kbin-{riscv64,aarch64,x86_64}: 2 mode gọn (product / ktest) + kernel_service_files=2 ({loop_svc,mem_svc}) + vifast-ktest chung 3 arch"]
    uefi["v2/boot/uefi-{x86_64,aarch64} (nạp BootInfo v1)"]
  end

  subgraph L1["Tầng 1 — Kiểm chứng & Công cụ (1 Oracle + Build + Harness tất định)"]
    sim["vifast-sim (1 Oracle độc lập duy nhất — đã gỡ vifast-model) + SimHeapStore"]
    tools["vifast-kbuild + v2 mutants (36/36 KILLED) + vifast-bench + telemetry + check-boot-abi (Ratchet Sunset) + hardening-max + product-riscv64 T2 bước 88"]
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

### Bảng 11 nút thắt gốc & tiến độ giải quyết (cập nhật `D2-265`)

| # | Nút thắt gốc (đo trực tiếp từ mã nguồn) | Giải pháp đích trong kế hoạch | Trạng thái & Task |
|---|---|---|---|
| **1** | **2 Object/Capability Layer tách đôi trong kernel**: `vifast-core` vs bảng thứ hai `vm::Machine<A>` + `core_foreign.rs` | `Cap` 32 B (`KT-417b`), `PageTable.{Map,Unmap}` & xoá `[limits.plat]`/`plat-common::obj` (`KT-417d`), bảng rời `VmTables`/`VmObjMeta` A3/`ArchVmOps`/M2 (`KT-417e`) DONE → đưa vào `KernelStore` + `SyscallEnv` (`KT-417f/g` sẵn trên `spike/integration`) → động cơ VM trên `Machine<S,O>` + `Revoke` 4 loại + F4 (`KT-417h`) → xoá bảng thứ hai/89 caller/`core_foreign.rs` (`KT-417i`) | **`KT-417..417e` DONE → `KT-417f` (READY) / `417g` → `417h` → `417i`** |
| **2** | **Driver & dịch vụ phình trong kernel (`B1`)**: `3` cạnh `vifast-net` + `23` tệp driver đóng băng | Ratchet `B1.1` giữ cứng; tách sạch **`netsrv` (`23→15`) → `blksrv`/`fssrv` (`15→10`) → `gpusrv`/`inputsrv`/`rngsrv` (`10→2→0` + `kernel_service_files=2` PA B)** với `forbid(unsafe_code)` + chứng minh mở rộng bằng **`nvmesrv`** (0 dòng kernel) | **`KT-403` DONE → `KT-419`/`419b`/`420c` → `KT-421..423b`** |
| **3** | **`v2/user/` chưa là workspace Cargo thật (`B4`) + nợ `N-7` P20 + `build.rs` lặp** | Cargo workspace thật (`clippy` + 22 host test trong `v2 check`), `vifast-kbuild`, 3 lockfile đồng bộ, `check-boot-abi.py`, đóng `N-7` P20 | **DONE (`KT-404`, `KT-404c`, `KT-404d`)** |
| **4** | **Trộn dữ liệu Oracle/Test vào `Machine`/`TcbData`** (`TcbData = 824 B > 512 B` ABI) | Tách `CoreObserver` (`NoopObserver` 0 B) + thân ABI in-place (`TcbCore ≤ 496 B`, `EndpointCore ≤ 48 B`) | **DONE (`KT-405`, `KT-408`)** |
| **5** | **Bảng tĩnh cố định khóa cứng `64 TCB / 256 Obj / 192 CNode slot`** | **Lõi Kép `Machine<S: KernelStore>`**: `StaticStore` (`Mission`, `Copy`, `179.824 ≤ 184.832 B`) + `UntypedStore` (`General`, `≤ 640 KiB`, `BootArena`, `≥ 512 TCB / ≥ 1.024 Cap`) | **DONE (`KT-405`, `KT-408`, `KT-410`) + `VmTables` đa hình (`KT-417f` READY)** |
| **6** | **Big Kernel Lock (`IrqMcsLock<Machine>`) toàn cục cản SMP & IRQ** | Tách `PerHartState` + đo tranh khoá BKL 4 hart (`KT-415`: ngưỡng S3 kích hoạt ở 93,5 % tải bão hoà) + `Tier2Mailbox` | **Tiền đề DONE (`KT-405`, `KT-412..415`); khoá Per-Hart + `HartSched` General = #1 hậu `KT-424`** |
| **7** | **17 hằng số `EP_*` (+ 8 `SLOT_*`/`LOOP_*`) hardcode giữa kernel & userland** | `BootCapLayout` v2 (`boot_abi=2`, 3 trường 6 B, 1 profile) + Ratchet Sunset `EP_NAMES ≤ 17` + 6 `.vidl` + `namesrv` + `PageSource` **DONE** → `Tcb.Exec` + `MmioRegion`/`DmaBuf` (`KT-420c`), hạ dần theo `KT-421..424` | **`KT-404d`/`KT-417`/`KT-420`/`KT-420b` DONE → `KT-420c`** |
| **8** | **3 mô hình kernel song song (`B2`)**: `vifast-core`, `vifast-sim`, `vifast-model` | Đúng **2 thực thể**: `vifast-sim` (oracle độc lập) + `vifast-core` (sản phẩm) + `SimHeapStore`; **đã gỡ `vifast-model`** | **DONE (`KT-410`)** |
| **9** | **Test trong kernel phân mảnh (`B5`) & `kbin-riscv64` 14 `[[bin]]` (`32,7k` LOC)** | Crate `vifast-ktest` generic đa arch + gom `kbin-riscv64` 14 `[[bin]]` → 2 + hợp nhất `smp_suite` 3 arch + gỡ trọn 2.162 LOC `sched.rs` x64 | **DONE (`KT-411`, `KT-411b`, `KT-413b`, `KT-413c`)** |
| **10** | **HAL lặp + dev-dep ngược + Sv39/PLIC lẫn trong `plat-common` + toàn bộ điểm mù cổng** | `TableMemory`/Sv39 → `vifast-pte`, `plat-riscv64-logic`, nối `clippy` kernel, `step_l0_kernel` đủ lõi, `hardening-max` bước 86–87, `product-riscv64` bước 88, `G1/G2/G5/G7/G8/G9/G10 + F7/F8/F12` đóng 100 % | **DONE 100 % (`KT-409/409b/411/408f/420b`)** |
| **11** | **Rác v1, mutants, flake `persist`, lệch SSOT `soak`, UART chen byte `a64`, deadlock `SMAP` `-cpu max`** | Gỡ v1, 3 lockfile, `mutants --all` **36/36 KILLED**, `persist --crash` tất định, `lib/tap-parity.sh`, `x86_64` `syscall`/`sysret` 7/7 MINOR/NIT DONE; còn 2 mục cứng hoá cuối: console nguyên tử `a64` (`KT-408g` READY trên `spike/integration`) & deadlock SMAP `-cpu max` (`KT-418d` READY) | **9/11 DONE → `KT-408g` (READY) & `KT-418d` (READY)** |

---

## 2. Nguyên tắc vận hành cho chương trình Đại tu (không có gánh nặng phát hành)

1. **Tập trung kiến trúc sạch, KHÔNG chạy soak phát hành lãng phí**: bỏ hoàn toàn `KT-348`, báo cáo `R2-v2`, tag `v2.0`/`v2.1` và `nightly --soak` 1.000×3 trên nền kiến trúc cũ đang bị thay thế (`D2-259`/`D2-265`).
2. **Giữ vững kỷ luật an toàn & tối ưu cấu trúc khi refactor mạnh**:
   - Mọi task `≤ 3 h`, mã task hợp lệ `^KT-[0-9]+[a-z]?$` (`KT-400..KT-424`), **0 % chồng chéo tệp** ở các đợt song song (riêng W9 dùng quy ước **"chồng tệp có chủ đo bằng `git diff --name-only`"** với 3 tệp dùng chung `v2/user/Cargo.{toml,lock}` + `b1.1-ratchet.toml` do Lead sở hữu lúc merge) và **tối đa 1 cửa sổ sửa `spec/abi.toml` mỗi đợt**.
   - **Không dùng global `static` cho trạng thái chính thức của lõi** (`D2-262`/`D2-264`/`D2-265`): mọi bảng chính thức (`Cap`, `Meta`, `VmTables<MAP,FLUSH,UNT,NT>` với A3 `VmObjMeta` 20 B × `MAX_OBJECTS`, **cấm 96**) thuộc `KernelStore` bên trong `Machine<S, O>`; giữ cứng trần KT-312 **`184.832 B`**, pin D2-84 **`196.608 B`**, và trần General `[TK]` **`GENERAL_VM_BUDGET = 32 KiB`** / **`GENERAL_MODEL_BUDGET = 640 KiB`**.
   - **Định nghĩa trần LOC `vifast-core` (`Q3`, `D2-262`)**: giữ nguyên mục tiêu **≤ 25.000 dòng mã sản phẩm `[ƯL]`** (loại trừ `*_tests.rs`/`test_lock.rs`/`tests/`/`#[cfg(test)]`), giữ cứng R1 `≤ 1.500` dòng/tệp.
   - **Ràng buộc `unsafe` driver U-mode (`D2-17`/`D2-264`)**: mọi crate driver User Space trong `v2/user/` **giữ `#![forbid(unsafe_code)]`** (`grep -rc "unsafe"` = 0); mọi truy cập MMIO/DMA đi qua `MmioRegion`/`DmaBuf` an toàn do `v2/user/runtime/` (đã nằm trong allowlist `D2-17`) cung cấp và `vifast-rt` tái xuất (`KT-420c`).
   - **Nguồn seed `EntropyPool` hậu `KT-423` (`D2-264`)**: kernel giữ nguồn HAL tối giản (timer/cycle jitter + `RDRAND`/`RNDR` CPUID-gated + DTB `rng-seed`), không để `virtio-rng` trong kernel; `rngsrv` U-mode phục vụ User Space.
   - Sub-agent chỉ chạy **T0 (`v2 t0`) + T1 (`v2 gate --dev`)** ở Giờ Thấp điểm DeepSeek (`0,5×`); Lead gom lô chạy **T2 (`v2 gate --fast`) + `L1-medium` + Miri + `v2 mutants --all` + `vifast-bench`** ở Giờ Cao điểm (`2×`, 0 token LLM, `D2-256`).
   - Không nới ngưỡng, không nới `b1.1-ratchet.toml` (PA B chỉ phân loại 2 dịch vụ kernel `loop_svc.rs`/`mem_svc.rs` sang `kernel_service_files=2`, mục mới = 0, `stale=0` bắt buộc sau merge), không retry `D2-07`, không GitHub Actions `D2-241`.
   - **Cửa sổ sửa `spec/` được Agent 0 cấp phép tường minh (`D2-261`..`D2-265`, giữ `abi_version = 1`, `min_compat = 1`, `boot_abi = 2`)**:
     - *Đã DONE & ĐÓNG*: `KT-417`, `KT-417b`, `KT-417d`, `KT-417c`, `KT-420`, **`KT-420b`**.
     - *0 chạm `spec/`*: `KT-417e`, `KT-417f`, `KT-417g`, `KT-417h`, **`KT-417i`**, `KT-408f`, **`KT-408g`**, **`KT-418d`**, `KT-421..KT-424`.
     - *Còn mở (1 chủ `spec/abi.toml` / đợt, ĐÃ CẤP PHÉP TRƯỚC)*: **`KT-419`** (`IrqControl`/`IrqHandler` → `core` & gỡ `unsupported` cho `Irq*`), **`KT-419b`** (`IOSpace` → `core` & gỡ `unsupported` cặp `IOSpace.{Attach,Flush}` + `Frame.{MapIo,UnmapIo}`), **`KT-420c`** (gỡ `unsupported` `Tcb.Exec`). Mọi task khác cấm sửa `spec/`.

---

## 3. Đồ thị Sóng thi công (`KT-400..KT-424` — 56 task, 4 Chặng, cập nhật `D2-265`)

```text
[CHƯƠNG TRÌNH ĐẠI TU KIẾN TRÚC VIFASTOS (D2-259 / D2-260 / D2-261 / D2-262 / D2-263 / D2-264 / D2-265)]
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
  CHẶNG 2 — SMP 4 HART, 1 CÂY CAP DUY NHẤT & ABI SẠCH      [19 DONE / 3 READY / 3 BLOCKED]
  ═══════════════════════════════════════════════════════════════════════════════
  ✓ W5–W8b: KT-412, KT-413/413b/413c, KT-415, KT-416/416b, KT-417/417b/417d/417c,
            KT-408c/408d/408e, KT-418/418b/418c, KT-420 [Chặng 3]
  ✓ W8c   : KT-417e (VmTables/VmObjMeta A3/ArchVmOps/M2), KT-408f (G1+G10+7 mục KT-417c + bước 88),
            KT-420b [Chặng 3] (boot_abi=2 3 trường 6 B + Ratchet Sunset EP_* + G5 + # build: a64/x64)
            [T2 PASS 84/84 @ d04f3c9f, L1-full 400k, Miri, mutants 36/36, soak-rv 1000, soak-x64 600, 0 nợ audit!]
  │
  ▼ ĐỢT W8d/e [MERGE NGAY TRONG CAO ĐIỂM 1 (01:00–04:00 UTC, 0 token LLM) — ĐÃ DUYỆT TRỌN spike/integration @2f30e7b4]
  ├── KT-417f [READY]   (VmTables vào KernelStore 256/1024 + 3 pin byte 179.824 + trần General 32K/640K + 10 runner parts=30)
  ├── KT-417g [BLOCKED] (SyscallEnv<S=StaticStore>::{invoke,release_object}(&mut S::Vm) + vá 2 cặp lồng 105→89)
  └── KT-408g [READY]   (Console UART aarch64 nguyên tử + nâng cấp TAP 6 AT S1E1R → soak-aarch64 1000/1000 × 3)
        └──► [Cao điểm 1: Lead merge spike/integration → T2 PASS trên main (45/56 = 80,4 %!) | Cao điểm 2: Miri trên main]
  │
  ▼ ĐỢT W8f [Thấp điểm 0,5× | 2 Slot song song | 0 % chồng tệp | 0 chạm spec/ — ĐÃ CẤP PHÉP TRƯỚC]
  ├── [Slot 1 — P0 ĐƯỜNG GĂNG]  KT-417h (Động cơ VM chạy trực tiếp trên Machine<S,O> qua ArchVmOps + Retype VM + Revoke 4 loại + đóng F4)
  └── [Slot 2 — P1 Hardening]   KT-418d [READY] (Vá deadlock CR4.SMAP=1 trên x86_64 -cpu max + HARDENING_REQUIRE_FULL=1 + soak-x64-max)
        └──► [Lead merge + T2 (bước 87 đòi đủ SMEP+SMAP 50/50!)]
  │
  ▼ ĐỢT W8g [P0 ĐƯỜNG GĂNG — 0 chạm spec/ — MỞ KHOÁ TOÀN BỘ CHẶNG 3 — ĐÃ CẤP PHÉP TRƯỚC]
  └── [Slot 1] KT-417i (Chuyển nốt 89 caller aobj::machine() + 3 arch add_foreign_object + xoá vm::Machine/VmObjHead/static mut MACHINE + git rm core_foreign.rs)
        └──► [Cao điểm: Lead merge + T2 + L1-medium 40k + Miri]
  │
  ═══════════════════════════════════════════════════════════════════════════════
  CHẶNG 3 — MICROKERNEL ĐÚNG NGHĨA: ĐẨY SẠCH DRIVER & DỊCH VỤ RA USER SPACE (B1.2)
  ═══════════════════════════════════════════════════════════════════════════════
  ▼ ĐỢT W8h [1 chủ spec/abi.toml — ĐÃ CẤP PHÉP TRƯỚC]
  └── [Slot 1 — P0 ĐƯỜNG GĂNG]  KT-419  (IrqControl/IrqHandler → Notification 3 arch + MMIO CPU-side Frame.Map device + ca âm #1 + Q5 TAP)
        └──► [Lead merge + T2]
  │
  ▼ ĐỢT W8i [1 chủ spec/abi.toml — cặp nguyên tử đúng §4.12 — ĐÃ CẤP PHÉP TRƯỚC]
  └── [Slot 1 — P0 ĐƯỜNG GĂNG]  KT-419b (IOSpace + Frame.{MapIo,UnmapIo} + IommuOps + virtio-iommu-pci 3 arch + ca âm #2 DMA ngoài IOSpace)
        └──► [Lead merge + T2]
  │
  ▼ ĐỢT W8j [1 chủ spec/abi.toml — bệ phóng W9 — ĐÃ CẤP PHÉP TRƯỚC]
  └── [Slot 1 — P0 User Space]  KT-420c (Tcb.Exec(elf_frame) 3 arch + vifast-rt PageSource/Frame thật + MmioRegion/DmaBuf an toàn cho driver W9)
        └──► [Lead merge + T2]
  │
  ▼ ĐỢT W9 [3 Slot song song | chồng tệp có chủ đo bằng git diff --name-only | 3 tệp chung do Lead sở hữu lúc merge]
  ├── [Slot 1 — B1.2 Mạng]      KT-421  (netsrv + virtio-net U-mode forbid(unsafe) → dep_edges 3→0, driver_files 23→15, EP_NAMES 17→11)
  ├── [Slot 2 — B1.2 Đĩa/FS]    KT-422  (blksrv + fssrv U-mode forbid(unsafe) → driver_files 15→10, EP_NAMES 11→10)
  └── [Slot 3 — B1.2 GPU/RNG]   KT-423  (gpusrv + inputsrv + rngsrv U-mode forbid(unsafe) → driver_files 10→2→0 + kernel_service_files=2 PA B!)
        └──► [Cao điểm: Lead merge (hạ ratchet stale=0) + T2 + v2 mutants --all]
  │
  ▼ ĐỢT W9b [Bằng chứng mở rộng thuần User Space — 0 dòng kernel]
  └── [Slot 1 — Mở rộng 0 lõi]  KT-423b (PCIe MSI-X + NVMe nvmesrv 100 % v2/user/ forbid(unsafe), 0 dòng v2/kernel/, driver_files=0 giữ cứng!)
        └──► [Lead merge + T2]
  │
  ▼ ĐỢT W10 [Kiểm định kiến trúc cuối — KHÔNG soak phát hành]
  └── [Chốt Kiến trúc Sạch]     KT-424  (ViShell/ViScript + PoC Rust std PAL U1b + dọn EP_* user-side + T2 + L1-medium 40k 2 Store + Miri + mutants + bench)
```

---

## 4. Bảng đặc tả chi tiết 56 task (`KT-400..KT-424`, mọi task ≤ 3 h)

### Chặng 0 & Chặng 1 — ĐÃ HOÀN TẤT 100 % (21/21 task `DONE`)

- **Chặng 0 (`9/9 DONE`)**: `KT-400` (dọn kho/v1), `KT-401` (xả R1 + ELF 32 KiB + `NBSend` một luật + `.corespace` NOLOAD rv), `KT-401b` (W^X 4 KiB rv + `.corespace` NX 3 arch), `KT-402` (`BootInfo` v1 + DTB/ACPI), `KT-403` (ratchet `B1.1` + `v2 mutants` + telemetry + `vifast-trace` + `vifast-bench`), `KT-404` (`v2/user/` Cargo workspace + `vifast-kbuild` + `N-7` + 9 crate `forbid(unsafe_code)`), `KT-405` (`CoreObserver` + `PerHartState` + intrusive ready queue + `TcbCore`/`EndpointCore` + dọn clippy `vifast-core`), `KT-406` (UART RX IRQ 3 arch + `LD_PRELOAD`), `KT-407` (tooling + `run-common.sh` + vá `guard_selftest` case 9 + `B3` lockfile).
- **Chặng 1 (`12/12 DONE`)**: `KT-402b` (harness `a64 -dtb` + `x64 fw_cfg` + ca âm), `KT-404c` (3 lockfile + gom `build.rs` 698→534), `KT-404d` (`check-boot-abi.py` bước cổng 85), `KT-408` (`KernelStore` + `Machine<S,O>` + ring trace `.corespace`), `KT-408b` (`pmemsave` đầu-cuối + vá `#[used]` `RING` + 3 đột biến `mut-ring-*`), `KT-409`/`KT-409b` (đại tu HAL + `TableMemory`/Sv39 → `vifast-pte` + `vifast-plat-riscv64-logic` + nối `clippy` kernel vào `v2 check`), `KT-410` (`UntypedStore` + `BootArena` + `SimHeapStore` + gỡ `vifast-model` `B2`), `KT-411`/`KT-411b` (`vifast-ktest` generic + `IrqMcsLock<T,S>` chung + gom 14 `[[bin]]` → 2), `KT-414`/`KT-414b` (UEFI `x86_64` OVMF & `aarch64` AAVMF + `BootSource::Uefi`).

### Chặng 2 — SMP 4 Hart 3 Arch, Hợp nhất 1 Cây Capability Duy nhất & Cứng hoá (`19 DONE` + `6 task` còn lại)

- **Đã `DONE` trong Chặng 2 (`19 task`, T2 PASS `84/84` @ `d04f3c9f`)**: `KT-412`, `KT-413`/`413b`/`413c`, `KT-415`, `KT-416`/`416b`, `KT-417`/`417b`/`417d` p1/`417c`, `KT-408c`/`408d`/`408e`, `KT-418`/`418b`/`418c`, **`KT-417e`** (`vm/objects.rs` + `VmTables` + `VmObjMeta` 20 B A3 + `ArchVmOps` + vá M2), **`KT-408f`** (đóng `G1` bước 88 T2 + `G10` + trọn 7 mục `KT-417c` MINOR/NIT + vá race `step_l0_kernel`).

| Mã | Ưu tiên | Task | Phụ thuộc | Ngân sách | Tiêu chí xong (DoD) & Ranh giới tệp (`D2-265`) |
|---|---|---|---|---|---|
| **KT-417f** | P0 | **KT-417d phần 2b: Bảng VM vào `KernelStore` (256/1.024) + tái neo 3 pin byte + trần General + 10 vị trí runner (`parts` 26→30)** | `KT-417e` | 2 h | **`READY` NGAY (W8d — ĐÃ DUYỆT `spike/kt417f` @ `c6fd9f0b` trong `spike/integration`, 0 chạm `spec/`)**: `type Vm` + `VM_EMPTY` cho `StaticStore` (`7.400 ≤ 12.288 B`) & `UntypedStore` (`29.064 ≤ GENERAL_VM_BUDGET 32 KiB`, `621.696 ≤ GENERAL_MODEL_BUDGET 640 KiB` đóng M3); `FOOTPRINT_PARTS` 26→30 (8 B bộ đếm trong `vm_obj_meta`, `padding == 1 B`, `scalars == 311`, 0 sửa 3 pin `Meta == 48`); tái neo 3 pin `footprint.rs:335`, `kt408_tests.rs:105` (`179.824`), `tls_tests.rs` (giữ cứng trần `184.832` [dư `5.008`] & `196.608` [dư `16.784`]) + 10 vị trí runner; merge `spike/integration` + **T2 PASS trên `main`**. |
| **KT-408g** | P1 | **Console UART `aarch64` nguyên tử theo dòng (hết `999/1000`) + nâng cấp TAP 6 `highentry.rs` đo phần cứng `AT S1E1R`** | `KT-408e` | 1,5 h | **`READY` NGAY (W8d/e — ĐÃ DUYỆT `spike/kt424-console3` @ `9693e12c` trong `spike/integration`, 0 chạm `spec/`)**: `LineBuf` 256 B/hart + `UART_FLUSH` IRQ-safe (`4.776 B ≤ 8 KiB`) + khối U-mode 128 B + 10 ca host `pl011_line.rs` (kiểm nhánh panic an toàn khoá lúc merge); nâng cấp TAP 6 dùng phần cứng `AT S1E1R` (`entry_ok && pc_ok && pc_high`); checker soak giữ nguyên 100 % (`soak-aarch64 1000/1000 lỗi=0` × 3); merge `spike/integration` + **T2 PASS trên `main`**. |
| **KT-417g** | P0 | **KT-417d phần 2c: `SyscallEnv<S>::{invoke,release_object}(&mut S::Vm)` + vá 2 cặp gọi lồng (`aobj::machine()` `105→89`)** | `KT-417f` | 2,5 h | **(W8e — ĐÃ DUYỆT `spike/kt417g` @ `5e8b4f1c` trong `spike/integration`, 0 chạm `spec/`)**: `SyscallEnv<S: KernelStore = StaticStore>` + truyền `&mut S::Vm` cho cả `invoke` (5 chỗ) lẫn `release_object` (3 chỗ); vá 2 cặp gọi lồng `mem_bridge.rs` (`21→6`) & `user/mem.rs` (`3→2`) ⇒ `105→89` (89 điểm động cơ còn lại thuộc `KT-417i`); 3 ca host `kt417g_tests.rs` + đỏ-trước biên dịch; merge `spike/integration` + **T2 PASS trên `main`**. |
| **KT-417h** | P0 | **KT-417d phần 2d: Động cơ VM trực tiếp trên `Machine<S, O>` + `Retype` VM ở core + `CNode.Revoke` 4 loại + đóng `F4`** | `KT-417g` | 3 h | **(W8f Slot 1 — ĐÃ CẤP PHÉP TRƯỚC, song song `KT-418d` 0 % chồng tệp, 0 chạm `spec/`)**: cài phép VM lõi trên `Machine<S, O>` dùng `Meta` (48 B) + `Cap` (32 B) + `S::Vm` nhận `arch: &mut impl ArchVmOps` (giữ `Machine: Copy`, `179.824 B`, `forbid(unsafe_code)`, mọi tệp < 1.500 dòng); đóng F4 (0 double-free `teardown_vspace`); `CNode.Revoke` 1 `Untyped` thu hồi 4 loại (`TCB`+`VSpace`+`Frame`+`PageTable`) + ca âm + `mut-state-before-cap` KILLED; T2 PASS. |
| **KT-418d** | P1 | **Vá deadlock `CR4.SMAP = 1` trên `x86_64 -cpu max` (`IrqMcsLock` sau TAP 13) + bật cứng `HARDENING_REQUIRE_FULL=1` + `soak-x86_64-max`** | `KT-418c` | 2 h | **`READY` NGAY (W8f Slot 2 — song song `KT-417h` 0 % chồng tệp, 0 chạm `spec/`)**: đỏ-trước trên `x86_64 -cpu max -smp 1`; vá gốc deadlock `CR4.SMAP=1` × `IrqMcsLock`/`stac`/`clac` (giữ nguyên ca âm `smap_err=0x1` & `smep_err=0x11`); lật mặc định `hardening-max.sh` sang **`HARDENING_REQUIRE_FULL=1`** (T2 bước 87 đòi đủ 50/50 TAP + marker + halt dưới SMEP+SMAP) + `--selftest`; `V2_X64_CPU=max soak-x86_64.sh --smoke` PASS; T2 PASS. |
| **KT-417i** | P0 | **KT-417d phần 2e (CHỐT 1 CÂY): Xoá `vm::Machine<A>`/`VmObjHead`/`static mut MACHINE` + 89 caller `aobj::machine()` + `git rm core_foreign.rs` (3 arch)** | `KT-417h` | 3 h | **(W8g Slot 1 — ĐÃ CẤP PHÉP TRƯỚC, 0 chạm `spec/`, MỞ KHOÁ CHẶNG 3)**: chuyển 89 điểm `aobj::machine()` (22 tệp `rv`) sang `core_bridge::with_machine`; thay `add_foreign_object` 3 arch (`a64`/`x64`/`rv`) bằng `add_boot_frame`/`add_boot_vspace` có `VmObjMeta` thật; xoá `vm::Machine<A>`/`VmObjHead`/`static mut MACHINE` + `git rm core_foreign.rs`; đích máy: `aobj::machine() == 0`, `core_foreign|add_foreign_object|foreign_key == 0`, `static mut MACHINE == 0`; T2 PASS. |

### Chặng 3 — Microkernel Đúng nghĩa: Đẩy sạch Driver & Dịch vụ ra User Space (`B1.2`, `2 DONE` + `8 task` còn lại)

- **Đã `DONE` trong Chặng 3 (`2 task`)**: **`KT-420`** (6 `.vidl` chuẩn + stub `vifast-idl` typed + `namesrv` + trait `PageSource` `vifast-rt`), **`KT-420b`** (`BootCapLayout` v2 `boot_abi=2` 3 trường 6 B + PA (a) Ratchet Sunset `EP_NAMES ≤ 17` + đóng `G5` + `# build:` ktest `a64`/`x64`).

| Mã | Ưu tiên | Task | Phụ thuộc | Ngân sách | Tiêu chí xong (DoD) & Ranh giới tệp (`D2-265`) |
|---|---|---|---|---|---|
| **KT-419** | P0 | **Driver Infra P1: `IrqControl`/`IrqHandler` → `Notification` 3 arch + MMIO CPU-side (`Frame.Map` `device`) + TAP Notification chết (`Q5`)** | `KT-417i` | 3 h | **(W8h, chủ `spec/abi.toml`, ĐÃ CẤP PHÉP TRƯỚC; `Frame.{MapIo,UnmapIo}` chuyển sang `KT-419b` đúng §4.12)**: nâng `IrqControl` (12)/`IrqHandler` (13) → `core` & gỡ `unsupported` cho `Irq*` trong `spec/abi.toml`; cài 3 arch; xác minh MMIO CPU-side (`Frame.Map` `flags.device=true`) qua 1 cây Cap/MDB; **ca âm #1**: bỏ `IrqHandler.Ack` ⇒ ĐỎ; **đóng Q5**: TAP ảnh thật `CNode.Revoke` gỡ `bound_notification` & tái bind; T2 PASS. |
| **KT-419b** | P0 | **Driver Infra P2: Cặp nguyên tử `IOSpace` + `Frame.{MapIo,UnmapIo}` IOMMU 3 arch qua `virtio-iommu-pci`** | `KT-419` | 3 h | **(W8i, chủ `spec/abi.toml`, ĐÃ CẤP PHÉP TRƯỚC, đúng §4.12)**: nâng `IOSpace` (14) → `core` & gỡ `unsupported` cho cả `IOSpace.{Attach,Flush}` lẫn `Frame.{MapIo,UnmapIo}` (`params = ["frame", "iospace", "iova", "rights"]`, kèm `errors=[...]` theo Q4-F6); cài `IommuOps` + `virtio-iommu-pci` 3 arch; chốt `IOSpace` tạo lúc chạy (không phải cap boot); **ca âm #2**: DMA ghi ngoài bảng `IOSpace` ⇒ chặn có tên lỗi; T2 PASS. |
| **KT-420c** | P0 | **User Space phần 2b: `Tcb.Exec(elf_frame)` 3 arch + `vifast-rt` `Frame` thật + `MmioRegion`/`DmaBuf` an toàn cho driver W9** | `KT-417i, KT-420b` | 3 h | **(W8j, chủ `spec/abi.toml`, ĐÃ CẤP PHÉP TRƯỚC)**: cài `Tcb.Exec(tcb, elf_frame, vspace, entry_arg?)` (method 16, gỡ `unsupported`) 3 arch; nối `PageSource` vào `Frame`/`Untyped` thật + `exec(path)` đọc ELF ở User Space; thêm `MmioRegion`/`DmaBuf` có kiểm biên trong `v2/user/runtime/` (allowlist `D2-17`) tái xuất ở `vifast-rt` để toàn bộ driver W9 giữ `#![forbid(unsafe_code)]`; T2 PASS. |
| **KT-421** | P0 | **`B1.2` bước 1 — Tách `netsrv` + `virtio-net` 100 % ra User Space (`forbid(unsafe)`) & Gỡ `vifast-net` khỏi kernel** | `KT-419b, KT-420c, KT-406` | 3 h | **(W9 Slot 1 — DoD đo được `D2-264`)**: tiền đề cứng `KT-419`/`419b`/`420c` DONE; `netsrv` + `virtio-net` (`socket.vidl`, `forbid(unsafe_code)`, `grep -rc "unsafe"` = 0); xoá 8 mục `driver_files` (**23→15**, `stale=8` trên nhánh, **`stale=0` sau merge**) + `dep_edges` **3→0** + 6 `EP_NET*`/5 `SLOT_EP_*` (`EP_NAMES` **17→11**); ca âm `B1.1-DRIVER`; 0 dòng diff trên 3 tệp dùng chung (`v2/user/Cargo.{toml,lock}`, `b1.1-ratchet.toml`); T2 PASS. |
| **KT-422** | P0 | **`B1.2` bước 2 — Tách `blksrv` + `fssrv` (`virtio-blk` + `vifast-fs`/`vfs`) ra User Space (`forbid(unsafe)`) & Gỡ khỏi kernel** | `KT-419b, KT-420c` | 3 h | **(W9 Slot 2 — DoD đo được `D2-264`)**: tiền đề cứng như `KT-421`; `blksrv` + `fssrv` (`blk.vidl`/`fs.vidl`, `forbid(unsafe_code)`, giữ đủ lệnh FS + persist); xoá 5 mục `driver_files` (**15→10**, `stale=5` trên nhánh, **`stale=0` sau merge**) + `dep_edges=0` + `EP_FS` (`EP_NAMES` **11→10**); ca âm `B1.1-DRIVER`; 0 dòng diff trên 3 tệp dùng chung; T2 PASS. |
| **KT-423** | P1 | **`B1.2` bước 3 — Tách `gpusrv` + `inputsrv` + `rngsrv` ra User Space (`forbid(unsafe)`) — Đích cuối `driver_files=0` & `kernel_service_files=2`!** | `KT-419b, KT-420c` | 3 h | **(W9 Slot 3 — PA B `D2-264`)**: `gpusrv` (PPM 23/23) + `inputsrv` + `rngsrv` (`forbid(unsafe_code)`); kernel `EntropyPool` giữ seed HAL (timer jitter/RDRAND/DTB `rng-seed`); xoá 8 mục `driver_files` (**10→2**, `stale=8`) + 0 `vifast-virtio` trong `v2/kernel/*/Cargo.toml`; chuyển 2 dịch vụ kernel `{loop_svc.rs, mem_svc.rs}` sang khoá mới **`kernel_service_files=2`** (`check-api-boundary.py` 1 chiều, mục mới = 0, hợp ⊆ 23 ⇒ **`driver_files=0`, `kernel_service_files=2`, `stale=0` sau merge**); ca âm `B1.1-DRIVER`; 0 dòng diff trên 3 tệp dùng chung; T2 PASS. |
| **KT-423b** | P1 | **Driver Mở rộng Thuần User Space: PCIe MSI-X + NVMe (`nvmesrv`, `-device nvme`, 0 dòng mã thêm vào kernel)** | `KT-419b, KT-420c, KT-423` | 2,5 h | **(W9b — Bằng chứng sống `D2-262`/`D2-264`)**: `nvmesrv` 100 % `v2/user/` (`forbid(unsafe_code)`, `MmioRegion`/`DmaBuf`); **`git diff --name-only <base>..<task> -- v2/kernel/` = 0 dòng**; giữ cứng `driver_files=0`, `kernel_service_files=2`, `stale=0`; đọc/ghi/verify NVMe thật + ca âm DMA ngoài `IOSpace` bị chặn; T2 PASS. |
| **KT-424** | P1 | **Hệ sinh thái Thực tế (`ViShell`/`ViScript` + PoC Rust `std` PAL `U1b`) & Kiểm toán Kiến trúc Chốt chặng** | `KT-414, KT-414b, KT-417c, KT-408f, KT-408g, KT-418d, KT-421, KT-422, KT-423, KT-423b` | 3 h | **(W10 — không còn nợ `KT-417c` hay console `a64`)**: port `ViShell` (`viscript-vifast.sh`, 0 CI) + PoC Rust `std` `U1b` + dọn nốt `EP_*` legacy phía user về `namesrv`; Kiểm toán kiến trúc sạch (KHÔNG soak phát hành): T2 PASS (`HARDENING_REQUIRE_FULL=1` SMEP+SMAP 50/50) + `L1-medium` 40k (2 Store) + Miri + `mutants --all` (100 % KILLED) + `vifast-bench --bkl` + đủ bất biến máy (`driver_files=0`, `kernel_service_files=2`, `0` `[limits.plat]`, `0` `core_foreign`/`static mut MACHINE`/`aobj::machine()`, `v2/user/` Cargo workspace, `plat-*` tối giản). |

---

## 5. Đường mở rộng dài hạn sau `KT-424` (khi kiến trúc đã vững tuyệt đối)

Nhờ kiến trúc 5 tầng sạch 100 % sau `KT-424`, mọi mở rộng về sau đều là plug-in hoặc server User Space — **không bao giờ phải refactor lõi hay phá vỡ ABI lần nữa**:
1. **Ưu tiên #1 hậu `KT-424` — Hiệu năng, Đa cụm & Lập lịch General toàn diện (`S3` / `F1`, ĐÃ KÍCH HOẠT NGƯỠNG bởi `KT-415`)**: `bench-bkl` (`v2/agent/JOURNAL/kt415-smp-tier2.md`) đã đo tranh chấp Big Kernel Lock bão hoà **39,6 % ở 2 hart và 92,7–93,5 % ở 4 hart** — vượt xa ngưỡng 10 %. Ngay sau khi `KT-424` chốt nền 0 driver trong kernel: (i) tách khoá theo `PerHartState` (đã cách ly sẵn từ `KT-405`), (ii) tham số hoá `HartSched::next` theo `KernelStore` (đóng nợ `store.rs:373-380` để chế độ `General` lập lịch đầy đủ mọi TCB `ObjId > 256` tới `GENERAL_MAX_OBJECTS = 1024`), (iii) nối `HartTier2` (`KT-415`) vào đường IPI nóng 3 arch, mở rộng đa cụm L3/NUMA (`Machine<UntypedStore>` theo cụm — khả thi nhờ bảng VM nằm hoàn toàn trong `KernelStore`, 0 global `static` theo `D2-262`/`D2-265`), và (iv) thêm `ipc_fastpath` `F1`.
2. **Phần cứng vật lý thật (`HW1`)**: nối bước nhảy `e_entry` UEFI (`KT-414`/`414b`), cài backend IOMMU vật lý Intel VT-d (`x86_64`) & ARM SMMUv3 (`aarch64`) sau trait `IommuOps` (`KT-419b`), bật `CR4.PCIDE` + `INVPCID` theo PCID trên CPU hỗ trợ thật (`KT-413b`), thay hàm trộn `EntropyPool` bằng ChaCha20 mật mã (`KT-418b`), boot `ViFastOs-General` qua USB UEFI (NVMe + xHCI USB + GOP) và `ViFastOs-Mission` (`StaticStore` + TMR-ready) cho nhúng an toàn cao.
3. **Ảo hóa (`VCpu` `H1..H2`) & Desktop (`G1..G5`)**: mở `VCpu` + `VSpace` khách (Linux guest), Compositor U-mode, `ViTerm`, bộ gõ `ViFastKey`, và âm thanh thời gian thực — và chỉ khi mọi thứ thật sự ổn định mới bàn tới kế hoạch đóng gói/phát hành.

