# KẾ HOẠCH ĐẠI TU & PHÁT TRIỂN KIẾN TRÚC VIFASTOS (`KT-400..KT-424`, 72 task ≤ 3 h — cập nhật `D2-271`)

**Người ban hành**: **Agent 0** (theo chỉ đạo trực tiếp của người điều phối, **D2-259** `2026-11-24`, hiệu đính **D2-260** `2026-11-25`, **D2-261**, **D2-262** & **D2-263** `2026-11-26`, **D2-264** `2026-11-28`, **D2-265**, **D2-266**, **D2-267** `2026-11-30`, **D2-268**, **D2-269**, **D2-270** & **D2-271** `2026-12-01`).
**Trạng thái**: **HIỆU LỰC NGAY — KẾ HOẠCH DUY NHẤT ĐANG CHẠY** (**49/72 `DONE`** = **68,1 %** — Chặng 0 xong 100 %, Chặng 1 xong 100 %, **Chặng 2 đạt 26/28 `DONE`** sau T2 PASS `84/84` của **`KT-417i`** [`37c1e40e`] & **`KT-417j`** [`64fa4286`], Nút thắt #11 **DONE 100 %** với **`soak-x86_64 -cpu max 600/600`**; **1 `READY`** [`KT-417k` mở khoá `D2-270` Lối 4 tách `ktest-pager` 9 TAP khỏi `ktest-user` 29 TAP]; **22 `BLOCKED`** thuần DAG sau `D2-271` mở `KT-420e` & tách 4 task W9 → 13 task ≤ 2,5 h; **0 chờ duyệt**!). Toàn bộ các kế hoạch phát hành trước đây (`v2.0`, `v2.1`, `KT-348`, Chu kỳ 2/3 cũ) đã được **huỷ bỏ hoàn toàn** và lưu trữ tại `v2/agent/archive/reports/`.
**Nguồn sự thật**: [`AGENTS.md`](AGENTS.md), [`v2/AGENTS.md`](v2/AGENTS.md), [`docs/QUYET-DINH-sau-review.md`](docs/QUYET-DINH-sau-review.md), [`v2/agent/DECISIONS.md`](v2/agent/DECISIONS.md) (**D2-259**..**D2-271**), [`v2/agent/QUEUE.md`](v2/agent/QUEUE.md).
**Nhãn số liệu (QD §2.2 & §9 Q12)**: mọi hằng số thiết kế/ngân sách trong kế hoạch này mang nhãn `[TK]` (mặc định), giả thuyết `[GT]`, ước lượng `[ƯL]`; tuyệt đối không chứa số đo hiệu năng viết tay (mọi số đo chỉ dẫn từ nhật ký máy đo trong `v2/agent/JOURNAL/`).

> **Tuyên ngôn chỉ đạo (`D2-259`, cập nhật `D2-271`)**: **Bỏ toàn bộ áp lực phát hành (`v2.0` / `v2.1` / tag / báo cáo phát hành / `nightly --soak` 1.000×3 trên nền cũ).** Tập trung **100 % vào tái cấu trúc và hoàn thiện kiến trúc Microkernel sạch, minh bạch, dễ bảo trì và dễ mở rộng** — giữ vững kỷ luật kiểm chứng kỹ thuật (`T0`/`T1`/`T2` 84/84 gồm bước 86–87 `hardening-max` `HARDENING_REQUIRE_FULL=1` 50/50 SMEP+SMAP, bước 88 `product-riscv64`, `validator-fixtures` 21/9/10/8, khoá đo `# measure-key:` F12, `step_l0_kernel` đủ lõi, `lib/tap-parity.sh`, `mutants --all` 36/36 KILLED, test đỏ-trước, `forbid(unsafe_code)` cả ở lõi lẫn mọi crate driver U-mode qua `MmioRegion`/`DmaBuf`/`pcidrv`, tối ưu cấu trúc thay vì global `static` hay nới trần `184.832 B`/`196.608 B`, giữ cứng `MAX_OBJECTS=256` & pin `179.824 B` [`D2-270`], giữ cứng trần General `32 KiB`/`640 KiB` và ratchet `B1.1`, không retry `D2-07`, không GitHub Actions `D2-241`, lịch giờ DeepSeek `D2-256`).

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
    core["Machine<S: KernelStore, O: CoreObserver>\n• ĐÚNG 1 Cây Capability/MDB duy nhất (TCB, CNode, IPC, SC, Frame, PageTable, VSpace, IrqHandler, IOSpace) qua ArchVmOps/IommuOps\n• Cap 32 B (−12 KiB) + VmTables (A3: VmObjMeta 20 B) + IrqTable (~288 B) + IoTable (~816 B) ≤ 184.832 B (0 global static, 100 % Copy)\n• Lõi Kép: StaticStore (Mission, 179.824 ≤ 184.832 B) & UntypedStore (General, ≤ 640 KiB, RAM động thật ≥512 TCB)\n• PerHartState tách rời Global Store + CoreObserver (NoopObserver 0 B sản phẩm / TestObserver sim & ktest)"]
  end

  subgraph L2["Tầng 2 — HAL Tối giản & Khởi động (v2/kernel/vifast-plat-* & vifast-kbin-*)"]
    pcommon["vifast-plat-common: ArchIrq, IrqMcsLock, CoreBridge, BootInfo v1, BootArena, FpuTracker, IommuOps, ElfLoader"]
    parch["vifast-plat-{riscv64,aarch64,x86_64}: CHỈ CÒN boot, trap/syscall, MMU/VSpace, IRQ, timer, SMP/IPI, FPU, console nguyên tử — 0 driver (driver_files=0)!"]
    kbin["vifast-kbin-{riscv64,aarch64,x86_64}: 2 mode gọn (product / ktest) + kernel_service_files=2 ({loop_svc,mem_svc}) + vifast-ktest chung 3 arch"]
    uefi["v2/boot/uefi-{x86_64,aarch64} (nạp BootInfo v1)"]
  end

  subgraph L1["Tầng 1 — Kiểm chứng & Công cụ (1 Oracle + Build + Harness tất định)"]
    sim["vifast-sim (1 Oracle độc lập duy nhất — đã gỡ vifast-model) + SimHeapStore"]
    tools["vifast-kbuild + v2 mutants (36/36 KILLED) + vifast-bench + telemetry + check-boot-abi (Ratchet Sunset) + hardening-max (50/50 SMEP+SMAP) + product-riscv64 T2 bước 88"]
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

### Bảng 11 nút thắt gốc & tiến độ giải quyết (cập nhật `D2-269`)

| # | Nút thắt gốc (đo trực tiếp từ mã nguồn) | Giải pháp đích trong kế hoạch | Trạng thái & Task |
|---|---|---|---|
| **1** | **2 Object/Capability Layer tách đôi trong kernel**: `vifast-core` vs bảng thứ hai `vm::Machine<A>` + `core_foreign.rs` | `KT-417..417j` **DONE** (`a64`/`x64` 0 `add_foreign_object`, `invoke_vm` 6 phép, `KernelRootArchVm`, CSR `satp` walk) → **`KT-417k`** (đang chạy cắt đổi nguyên tử `aobj::machine()` `87→0` + B6) → **`KT-417l`** (xoá động cơ cũ + `git rm core_foreign.rs` + B7 = 0 — khép 100 % Chặng 2!) | **`KT-417..417j` DONE → `KT-417k` (đang chạy) → `417l`** |
| **2** | **Driver & dịch vụ phình trong kernel (`B1`)**: `3` cạnh `vifast-net` + `23` tệp driver đóng băng | Ratchet `B1.1` giữ cứng; hạ tầng `Irq*` (`KT-419`/`419c`) + `IOSpace`/`virtio-iommu-pci` (`KT-419b`/`419d`) + `MmioRegion`/`DmaBuf` (`KT-420d`) → tách sạch **`netsrv` (`23→15`) → `blksrv`/`fssrv` (`15→10`) → `gpusrv`/`inputsrv`/`rngsrv` (`10→2→0` + `kernel_service_files=2` PA B)** với `forbid(unsafe_code)` + **`nvmesrv`** (0 dòng kernel) | **`KT-403` DONE → `KT-419..420d` → `KT-421..423b`** |
| **3** | **`v2/user/` chưa là workspace Cargo thật (`B4`) + nợ `N-7` P20 + `build.rs` lặp** | Cargo workspace thật (`clippy` + 22 host test trong `v2 check`), `vifast-kbuild`, 3 lockfile đồng bộ, `check-boot-abi.py`, đóng `N-7` P20 | **DONE (`KT-404`, `KT-404c`, `KT-404d`)** |
| **4** | **Trộn dữ liệu Oracle/Test vào `Machine`/`TcbData`** (`TcbData = 824 B > 512 B` ABI) | Tách `CoreObserver` (`NoopObserver` 0 B) + thân ABI in-place (`TcbCore ≤ 496 B`, `EndpointCore ≤ 48 B`) | **DONE (`KT-405`, `KT-408`)** |
| **5** | **Bảng tĩnh cố định khóa cứng `64 TCB / 256 Obj / 192 CNode slot`** | **Lõi Kép `Machine<S: KernelStore>`**: `StaticStore` (`Mission`, `Copy`, `179.824 ≤ 184.832 B`) + `UntypedStore` (`General`, `621.696 ≤ 655.360 B`, `BootArena`, `≥ 512 TCB / ≥ 1.024 Cap` + `VmTables` đa hình) | **DONE 100 % (`KT-405`, `KT-408`, `KT-410`, `KT-417f`)** |
| **6** | **Big Kernel Lock (`IrqMcsLock<Machine>`) toàn cục cản SMP & IRQ** | Tách `PerHartState` + đo tranh khoá BKL 4 hart (`KT-415`: ngưỡng S3 kích hoạt ở 93,5 % tải bão hoà) + `Tier2Mailbox` | **Tiền đề DONE (`KT-405`, `KT-412..415`); khoá Per-Hart + `HartSched` General = #1 hậu `KT-424`** |
| **7** | **17 hằng số `EP_*` (+ 8 `SLOT_*`/`LOOP_*`) hardcode giữa kernel & userland** | `BootCapLayout` v2 (`boot_abi=2`, 3 trường 6 B, 1 profile) + Ratchet Sunset `EP_NAMES ≤ 17` + 6 `.vidl` + `namesrv` + `PageSource` **DONE** → `Tcb.Exec` (`KT-420c`) & `MmioRegion`/`DmaBuf`/`PageSource` Frame thật (`KT-420d`), hạ dần theo `KT-421..424` | **`KT-404d`/`KT-417`/`KT-420`/`KT-420b` DONE → `KT-420c`/`420d`** |
| **8** | **3 mô hình kernel song song (`B2`)**: `vifast-core`, `vifast-sim`, `vifast-model` | Đúng **2 thực thể**: `vifast-sim` (oracle độc lập) + `vifast-core` (sản phẩm) + `SimHeapStore`; **đã gỡ `vifast-model`** | **DONE (`KT-410`)** |
| **9** | **Test trong kernel phân mảnh (`B5`) & `kbin-riscv64` 14 `[[bin]]` (`32,7k` LOC)** | Crate `vifast-ktest` generic đa arch + gom `kbin-riscv64` 14 `[[bin]]` → 2 + hợp nhất `smp_suite` 3 arch + gỡ trọn 2.162 LOC `sched.rs` x64 | **DONE (`KT-411`, `KT-411b`, `KT-413b`, `KT-413c`)** |
| **10** | **HAL lặp + dev-dep ngược + Sv39/PLIC lẫn trong `plat-common` + toàn bộ điểm mù cổng** | `TableMemory`/Sv39 → `vifast-pte`, `plat-riscv64-logic`, nối `clippy` kernel, `step_l0_kernel` đủ lõi, `hardening-max` bước 86–87, `product-riscv64` bước 88, `G1/G2/G5/G7/G8/G9/G10 + F7/F8/F12` đóng 100 % | **DONE 100 % (`KT-409/409b/411/408f/420b`)** |
| **11** | **Rác v1, mutants, flake `persist`, lệch SSOT `soak`, UART chen byte `a64`, deadlock `SMAP` `-cpu max`** | Gỡ v1, 3 lockfile, `mutants --all` **36/36 KILLED**, `persist --crash` tất định, `lib/tap-parity.sh`, `x86_64` `syscall`/`sysret` 7/7 MINOR/NIT, console nguyên tử `a64` (`KT-408g`), và **vá 4 điểm SMAP `-cpu max` (`KT-418d`, `HARDENING_REQUIRE_FULL=1`, `soak-x86_64 -cpu max 600/600`!)** | **DONE 100 % (`KT-400/407/408c..g/417c/418..418d`)** |

---

## 2. Nguyên tắc vận hành cho chương trình Đại tu (không có gánh nặng phát hành)

1. **Tập trung kiến trúc sạch, KHÔNG chạy soak phát hành lãng phí**: bỏ hoàn toàn `KT-348`, báo cáo `R2-v2`, tag `v2.0`/`v2.1` và `nightly --soak` 1.000×3 trên nền kiến trúc cũ đang bị thay thế (`D2-259`/`D2-265`).
2. **Giữ vững kỷ luật an toàn & tối ưu cấu trúc khi refactor mạnh**:
   - Mọi task `≤ 3 h` (riêng `KT-417k` được ngoại lệ 3,5–4 h 1 lần ở `D2-269` vì cắt đổi nguyên tử `87→0` không thể chia đôi), mã task hợp lệ `^KT-[0-9]+[a-z]?$` (`KT-400..KT-424`), **0 % chồng chéo tệp** ở các đợt song song (riêng W9 dùng quy ước **"chồng tệp có chủ đo bằng `git diff --name-only`"** với 3 tệp dùng chung `v2/user/Cargo.{toml,lock}` + `b1.1-ratchet.toml` do Lead sở hữu lúc merge) và **tối đa 1 cửa sổ sửa `spec/abi.toml` mỗi đợt**.
   - **Không dùng global `static` cho trạng thái chính thức của lõi** (`D2-262`/`D2-264`/`D2-265`/`D2-269`): mọi bảng chính thức (`Cap`, `Meta`, `VmTables<MAP,FLUSH,UNT,NT>` với A3 `VmObjMeta` 20 B × `MAX_OBJECTS`, `IrqTable` ~288 B, `IoTable` ~816 B) thuộc `Machine<S, O>`, giữ `scalars == 311`; giữ cứng trần KT-312 **`184.832 B`**, pin D2-84 **`196.608 B`**, và trần General `[TK]` **`GENERAL_VM_BUDGET = 32 KiB`** / **`GENERAL_MODEL_BUDGET = 640 KiB`**.
   - **Định nghĩa trần LOC `vifast-core` (`Q3`, `D2-262`)**: giữ nguyên mục tiêu **≤ 25.000 dòng mã sản phẩm `[ƯL]`** (loại trừ `*_tests.rs`/`test_lock.rs`/`tests/`/`#[cfg(test)]`), giữ cứng R1 `≤ 1.500` dòng/tệp.
   - **Ràng buộc `unsafe` driver U-mode (`D2-17`/`D2-101`/`D2-264`/`D2-269`)**: mọi crate driver User Space trong `v2/user/` **giữ `#![forbid(unsafe_code)]`** (`grep -rc "unsafe"` = 0); mọi truy cập MMIO/DMA đi qua `MmioRegion`/`DmaBuf` an toàn do `v2/user/runtime/{mmio,dma}.rs` (đã nằm trong allowlist `D2-17`; `from_raw_parts` trong `dma.rs` có 4 rào chắn + kiểm `llvm-objdump` 0 lệnh đặc quyền) cung cấp và `vifast-rt` tái xuất (`KT-420d`).
   - **Nguồn seed `EntropyPool` hậu `KT-423` (`D2-264`)**: kernel giữ nguồn HAL tối giản (timer/cycle jitter + `RDRAND`/`RNDR` CPUID-gated + DTB `rng-seed`), không để `virtio-rng` trong kernel; `rngsrv` U-mode phục vụ User Space.
   - Sub-agent chỉ chạy **T0 (`v2 t0`) + T1 (`v2 gate --dev`)** ở Giờ Thấp điểm DeepSeek (`0,5×`); Lead gom lô chạy **T2 (`v2 gate --fast`) + `L1-medium` + Miri + `v2 mutants --all` + `vifast-bench`** ở Giờ Cao điểm (`2×`, 0 token LLM, `D2-256`).
   - Không nới ngưỡng, không nới `b1.1-ratchet.toml` (PA B chỉ phân loại 2 dịch vụ kernel `loop_svc.rs`/`mem_svc.rs` sang `kernel_service_files=2`, mục mới = 0, `stale=0` bắt buộc sau merge), không retry `D2-07`, không GitHub Actions `D2-241`.
   - **Cửa sổ sửa `spec/` được Agent 0 cấp phép tường minh (`D2-261`..`D2-269`, giữ `abi_version = 1`, `min_compat = 1`, `boot_abi = 2`)**:
     - *Đã DONE & ĐÓNG*: `KT-417`, `KT-417b`, `KT-417d`, `KT-417c`, `KT-420`, `KT-420b`.
     - *0 chạm `spec/`*: `KT-417e..l`, `KT-408f/g`, `KT-418d`, **`KT-419d`**, **`KT-420d`**, `KT-421..KT-424`.
     - *Còn mở (1 chủ `spec/abi.toml` / đợt, ĐÃ CẤP PHÉP TRƯỚC)*: **`KT-419`** (`IrqControl`/`IrqHandler` → `core` + `GetLine` + 4 `IrqHandler.*`; giữ `GetMsi` `unsupported=true, install_at="KT-419c"`), **`KT-419c`** (gỡ `unsupported` `IrqControl.GetMsi`), **`KT-419b`** (`IOSpace` → `core` & gỡ `unsupported` cặp `IOSpace.{Attach,Flush}` + `Frame.{MapIo,UnmapIo}` + 4 khối `[method_signature]`), **`KT-420c`** (gỡ `unsupported` `Tcb.Exec` + bổ sung `errors` `WxViolation`/`NotEnoughMemory`/`AlreadyMapped`). Mọi task khác cấm sửa `spec/`.

---

## 3. Đồ thị Sóng thi công (`KT-400..KT-424` — 62 task, 4 Chặng, cập nhật `D2-269`)

```text
[CHƯƠNG TRÌNH ĐẠI TU KIẾN TRÚC VIFASTOS (D2-259 .. D2-269)]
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
  CHẶNG 2 — SMP 4 HART, 1 CÂY CAP DUY NHẤT & ABI SẠCH      [26 DONE / 1 READY / 1 BLOCKED]
  ═══════════════════════════════════════════════════════════════════════════════
  ✓ W5–W8g-2: KT-412, KT-413/413b/413c, KT-415, KT-416/416b, KT-417..417j [T2 84/84 @64fa4286!],
              KT-408c..g, KT-418..418d [Nút thắt #11 DONE 100 %!], KT-420/420b [Chặng 3]
  │
  ▼ ĐỢT W8g-3 [READY — MỞ KHOÁ NGAY `D2-270` Lối 4 (tách `ktest-pager` 9 TAP) | 0 chạm spec/]
  └── [Slot 1 — P0 ĐƯỜNG GĂNG]  KT-417k [READY] (obj::init + sync sổ byte + arch_vm + U-mode rv & 12 ktest + tách ktest-pager + B6 → aobj::machine() 87→0!)
        └──► [Lead 19:00 JST: áp Lối 4 → review-kt417k (2 luật + F4) → T1 → merge → T2 main CHỈ T2 (tiết kiệm ~2,5 h §6.3)]
  │
  ▼ ĐỢT W8g-4 [PRE-APPROVED — Mở 19:00 JST (10:00 UTC) | KHÉP 100 % CHẶNG 2 & MỞ KHOÁ CHẶNG 3!]
  └── [Slot 1 — P0 ĐƯỜNG GĂNG]  KT-417l (Xoá vm::Machine<A>/VmObjHead/vm::CapId/obj.rs:94/legacy invoke + git rm core_foreign.rs → B7 = 0!)
        └──► [1 đợt heavy HỢP NHẤT: T2 + L1-medium 40k + mutants --all + Miri (L1-full Peak 1 mai)]
  │
  ═══════════════════════════════════════════════════════════════════════════════
  CHẶNG 3 — MICROKERNEL ĐÚNG NGHĨA: ĐẨY SẠCH DRIVER & DỊCH VỤ RA USER SPACE (B1.2)
  ═══════════════════════════════════════════════════════════════════════════════
  ▼ ĐỢT W8h-1 [2 Slot song song 0 % chồng tệp | 1 chủ spec/abi.toml — ĐÃ CHỐT 22/22 CÂU HỎI `D2-269`..`D2-271`]
  ├── [Slot 1 — P0 ĐƯỜNG GĂNG]  KT-419  (spec Irq* [trừ GetMsi] + core IrqTable + add_kernel_object + rv PLIC + MMIO UART0 + mut-irq-no-ack + Q5 TAP)
  └── [Slot 2 — P0 User Safe]   KT-420d (0 spec/kernel: runtime/{mmio,dma}.rs + PageSource Frame thật [heap_bytes=8192 src=frame] + vifast-rt)
        └──► [Lead merge + T2]
  │
  ▼ ĐỢT W8h-2 [1 chủ spec/abi.toml (chỉ gỡ unsupported GetMsi)]
  └── [Slot 1 — P0 ĐƯỜNG GĂNG]  KT-419c (a64 GIC SPI + x64 IOAPIC comirq→apic + a64 MAIR-device + IrqControl.GetMsi PCI MSI/MSI-X + TAP a64/x64)
        └──► [Lead merge + T2]
  │
  ▼ ĐỢT W8i-1 [1 chủ spec/abi.toml — cặp nguyên tử đúng §4.12]
  └── [Slot 1 — P0 ĐƯỜNG GĂNG]  KT-419b (spec IOSpace + Frame.{MapIo,UnmapIo} + 4 chữ ký F6 + core IoTable ~816 B/IommuOps/revoke/host+Miri)
        └──► [Lead merge + T2]
  │
  ▼ ĐỢT W8i-2 [0 chạm spec/ — codec IOMMU thuần không dep vifast-virtio (`D2-271`)]
  └── [Slot 1 — P0 ĐƯỜNG GĂNG]  KT-419d (plat-common/src/iommu_wire.rs + plat-*/iommu.rs + ca âm #2 ktest-iommu rv & negative boot a64/x64)
        └──► [Lead merge + T2]
  │
  ▼ ĐỢT W8j-1 → W8j-3 [1 chủ spec/abi.toml mỗi bước — MỞ KHOÁ W9 (`D2-271`)]
  ├── [W8j-1 — Tcb.Exec]        KT-420c (spec Tcb.Exec + errors 4/9/10 + invoke_exec.rs + rv thật + a64/x64=18 + ktest_exec + rt/exec.rs exec_at)
  └── [W8j-3 — Device Handoff]  KT-420e (spec boot_abi 2→3 [8×u16=16 B] + Frame.GetAddress + v2/user/pcidrv/ forbid(unsafe) → mở khoá 0 dòng kernel NVMe!)
        └──► [Lead merge + T2]
  │
  ▼ ĐỢT W9 — SONG SONG CRATE `v2/user/<srv>/` (2–3 slot, 0 % chồng tệp) & TUẦN TỰ 3 CUTOVER KERNEL (`D2-271`)
  ├── [Song song U-mode Sóng 1] KT-421 (netsrv driver) ∥ KT-422 (blksrv) ∥ KT-423 (gpusrv) ∥ KT-423c (inputsrv) ∥ KT-423d (rngsrv) ∥ KT-423b (nvmesrv proto, 0 kernel)
  ├── [Song song U-mode Sóng 2] KT-421b (netsrv stack+socket.vidl) ∥ KT-422b (fssrv+rt::exec(path)) ∥ KT-423g (nvmesrv QEMU -device nvme, 0 kernel)
  └── [Tuần tự 3 Cutover]       KT-421c (stale=11→0, dep=0, drv=15, EP 17→11)
                             →  KT-422c (stale=5→0, drv=10, EP 11→10) → [Lead prep: kernel_service_files=[] + check-api-boundary.py]
                             →  KT-423f (stale=8→0, drv=0, kernel_service_files=2, 0 vifast-virtio trong kernel!)
                             →  KT-423h (nvmesrv blk.vidl+fssrv, tổng 0 dòng v2/kernel!, drv=0 giữ cứng!)
        └──► [Cao điểm: Lead merge hạ ratchet stale=0 + T2 + v2 mutants --all]
  │
  ▼ ĐỢT W10 [Kiểm định kiến trúc cuối — KHÔNG soak phát hành]
  └── [Chốt Kiến trúc Sạch]     KT-424  (ViShell/ViScript + PoC Rust std PAL U1b + dọn EP_* user-side + T2 + L1-medium 40k 2 Store + Miri + mutants + bench)
```

---

## 4. Bảng đặc tả chi tiết 72 task (`KT-400..KT-424`, mọi task ≤ 3 h)

### Chặng 0 & Chặng 1 — ĐÃ HOÀN TẤT 100 % (21/21 task `DONE`)

- **Chặng 0 (`9/9 DONE`)**: `KT-400` (dọn kho/v1), `KT-401` (xả R1 + ELF 32 KiB + `NBSend` một luật + `.corespace` NOLOAD rv), `KT-401b` (W^X 4 KiB rv + `.corespace` NX 3 arch), `KT-402` (`BootInfo` v1 + DTB/ACPI), `KT-403` (ratchet `B1.1` + `v2 mutants` + telemetry + `vifast-trace` + `vifast-bench`), `KT-404` (`v2/user/` Cargo workspace + `vifast-kbuild` + `N-7` + 9 crate `forbid(unsafe_code)`), `KT-405` (`CoreObserver` + `PerHartState` + intrusive ready queue + `TcbCore`/`EndpointCore` + dọn clippy `vifast-core`), `KT-406` (UART RX IRQ 3 arch + `LD_PRELOAD`), `KT-407` (tooling + `run-common.sh` + vá `guard_selftest` case 9 + `B3` lockfile).
- **Chặng 1 (`12/12 DONE`)**: `KT-402b` (harness `a64 -dtb` + `x64 fw_cfg` + ca âm), `KT-404c` (3 lockfile + gom `build.rs` 698→534), `KT-404d` (`check-boot-abi.py` bước cổng 85), `KT-408` (`KernelStore` + `Machine<S,O>` + ring trace `.corespace`), `KT-408b` (`pmemsave` đầu-cuối + vá `#[used]` `RING` + 3 đột biến `mut-ring-*`), `KT-409`/`KT-409b` (đại tu HAL + `TableMemory`/Sv39 → `vifast-pte` + `vifast-plat-riscv64-logic` + nối `clippy` kernel vào `v2 check`), `KT-410` (`UntypedStore` + `BootArena` + `SimHeapStore` + gỡ `vifast-model` `B2`), `KT-411`/`KT-411b` (`vifast-ktest` generic + `IrqMcsLock<T,S>` chung + gom 14 `[[bin]]` → 2), `KT-414`/`KT-414b` (UEFI `x86_64` OVMF & `aarch64` AAVMF + `BootSource::Uefi`).

### Chặng 2 — SMP 4 Hart 3 Arch, Hợp nhất 1 Cây Capability Duy nhất & Cứng hoá (`26 DONE` + `1 READY [mở khoá D2-270]` + `1 bước` chốt 100 %!)

- **Đã `DONE` trong Chặng 2 (`26 task`)**: `KT-412`, `KT-413`/`413b`/`413c`, `KT-415`, `KT-416`/`416b`, `KT-417`/`417b`/`417d` p1/`417c`/`417e`/`417f`/`417g`/`417h`/**`417i`** (`T2 84/84 764,3 s` + `L1-medium` 10k + Miri `7514 s`)/**`417j`** (`T2 84/84 782 s` @ `64fa4286`, `vifast-core` 182/182, `a64`/`x64` 0 `add_foreign_object`), `KT-408c`/`408d`/`408e`/`408f`/`408g`, `KT-418`/`418b`/`418c`/`418d` (**Nút thắt #11 DONE 100 %**, `soak-x86_64 -cpu max 600/600`!).

| Mã | Ưu tiên | Task | Phụ thuộc | Ngân sách | Tiêu chí xong (DoD) & Phán quyết `D2-269`..`D2-270` |
|---|---|---|---|---|---|
| **KT-417k** | P0 | **KT-417d phần 2e-3 (W8g-3 — CẮT ĐỔI NGUYÊN TỬ `rv`): `obj::init()` + thống nhất sổ byte + `arch_vm()` + lớp U-mode & 12 ktest `rv` + tách `ktest-pager` (`D2-270` Lối 4) + B6 (`aobj::machine()` `87→0`)** | `KT-417j` | 3,5–4 h *(ngoại lệ 1 lần `D2-269`)* | **`READY` (`D2-270` mở khoá ngay bằng Lối 4, 0 chạm `spec/`)**: (1) đổi `obj::init()` sang `add_vm_untyped`, thống nhất sổ byte `Machine::retype` (`regions[r]` ↔ `vm.untypeds[u]`, **BẮT BUỘC giữ `lifecycle.rs:54` `NotSupported` cho VM & giữ nguyên `Machine::revoke`**), bật `UserMemAccess::arch_vm() = Some(&mut KernelRootArchVm)` + vá `revoke_with_vm` theo loại; (2) migrate **nguyên tử** 87 điểm `aobj::machine()` ⇒ `0`; (3) **Lối (4) `D2-270`**: thêm feature `suite-pager` (giữ 2 `[[bin]]`), tách `ktest-pager` (9 TAP `1..9`: pager 8 + FPU 1) khỏi `ktest-user` (29 TAP `1..29`, tổng `38` TAP = 100 % phủ, giữ cứng `MAX_OBJECTS=256`/pin `179.824 B`/`id_reuse`) + cập nhật `expected.txt`/`ktest.sh` (`selftest.sh` xanh); (4) áp B6 (`ktest.sh:616/626/681`, giữ cứng `608`); (5) `review-kt417k` → T1 → merge → **T2 `main` (chỉ T2, dồn heavy sang `KT-417l` §6.3)**. |
| **KT-417l** | P0 | **KT-417d phần 2e-4 (W8g-4 — PHÁ DỠ ĐỘNG CƠ CŨ & B7 = 0): Xoá `vm::Machine<A>`/`VmObjHead`/`vm::CapId`/`obj.rs:94`/legacy `invoke` + `git rm core_foreign.rs`** | `KT-417k` | 2 h | **(PRE-APPROVED `D2-268`/`D2-269`, mở lúc `19:00 JST`, 0 chạm `spec/`, KHÉP 100 % CHẶNG 2 & MỞ KHOÁ CHẶNG 3)**: (1) xoá động cơ thứ hai (`vm::Machine<A>`, `VmObjHead`, `vm::CapId(u16)`, bảng `caps` trùng trong `vm/`, `plat-riscv64/src/obj.rs:94` `static mut MACHINE`, fallback legacy `invoke.rs`); (2) chuyển `configure_tests.rs`/`ptmap_tests.rs` khỏi `add_foreign_object` → `add_boot_*`; (3) **`git rm v2/kernel/vifast-core/src/core_foreign.rs`**; (4) **B7 tiêu chí máy 7/7 trên `v2/kernel/` = 0**; `mut-state-before-cap` KILLED; **1 đợt heavy hợp nhất**: T2 + `L1-medium` 40k + `mutants --all` + Miri PASS (`L1-full` 400k vào Cao điểm 1 kế tiếp). |

### Chặng 3 — Microkernel Đúng nghĩa: Đẩy sạch Driver & Dịch vụ ra User Space (`B1.2`, `2 DONE` + `21 task` còn lại — ĐỀU ≤ 3 h!)

- **Đã `DONE` trong Chặng 3 (`2 task`)**: **`KT-420`** (6 `.vidl` chuẩn + stub `vifast-idl` typed + `namesrv` + trait `PageSource` `vifast-rt`), **`KT-420b`** (`BootCapLayout` v2 `boot_abi=2` 3 trường 6 B + PA (a) Ratchet Sunset `EP_NAMES ≤ 17` + đóng `G5` + `# build:` ktest `a64`/`x64`).

| Mã | Ưu tiên | Task | Phụ thuộc | Ngân sách | Tiêu chí xong (DoD) & Phán quyết `D2-269`..`D2-271` |
|---|---|---|---|---|---|
| **KT-419** | P0 | **Driver Infra P1a (W8h-1): `spec/abi.toml` `IrqControl`/`IrqHandler` (`GetLine` + 4 method) + Core `IrqTable` + `rv` PLIC + MMIO `UART0` + `mut-irq-no-ack` + Q5 TAP** | `KT-417l` | 2,5 h | **(PRE-APPROVED `D2-269`, chủ `spec/abi.toml` W8h-1; chạy song song `KT-420d` 0 % chồng tệp!)**: (1) `spec/abi.toml`: nâng `IrqControl` (12)/`IrqHandler` (13) → `core`, gỡ `unsupported` cho `GetLine` & 4 `IrqHandler.*` (**giữ `GetMsi` `unsupported=true, install_at="KT-419c"`**), cập nhật `check_reserved.py`/`check_abi.py`/`vifast-abi`/golden; (2) `core_irq.rs` + `invoke_irq.rs`: `IrqTable` 1 struct trong `Machine` (`MAX_IRQ_HANDLERS=16`, ~288 B, `FOOTPRINT_PARTS 30→31`, giữ `scalars==311`), **`IrqControl` chỉ tạo qua `Machine::add_kernel_object`** (cấm `Untyped.Retype`), `IrqHandler` chỉ tạo từ `GetLine` (trùng ⇒ `Busy 14`), mở rộng `check_ipc` & `finalise_notification_body`; (3) `rv` PLIC (pending bitmap drain ngoài `with_machine`, 0 deadlock) + Device Untyped MMIO `UART0_BASE` (`Frame.Map` `device=true`, đọc LSR U-mode); (4) **ca âm #1**: bỏ `Ack` ⇒ ĐỎ (`mut-irq-no-ack` KILLED, `declarations 55→56`) + **Q5 TAP** ảnh thật (`ktest_irq.rs`, `expected.txt`/`ktest.sh` cùng commit, giữ `trap nested panic` cuối); T2 PASS. |
| **KT-419c** | P0 | **Driver Infra P1b (W8h-2): `aarch64` GIC SPI + `x86_64` IOAPIC (`comirq→apic`) + `a64` MAIR-device + `IrqControl.GetMsi` (PCI MSI/MSI-X) + TAP IRQ `a64`/`x64`** | `KT-419` | 2,5 h | **(PRE-APPROVED `D2-269`, chủ `spec/abi.toml` chỉ gỡ `unsupported` cho `IrqControl.GetMsi`)**: (1) `plat-aarch64/src/gic.rs` + `kbin-aarch64/src/trap.rs` (SPI→Notification drain) + thi hành MAIR-device cho `MapFlags.device` trên `a64`; (2) dời `lapic_write`/`ioapic_*` từ `kbin-x86_64/src/comirq.rs` → `plat-x86_64/src/apic.rs`, cài `program_redirection`/`mask_pin`/`lapic_eoi`; (3) gỡ `unsupported` `IrqControl.GetMsi` trong `spec/abi.toml` + cài routing PCI MSI/MSI-X (`(bus,dev,fn)`, vector) để **`KT-423b/g/h` giữ 0 dòng `v2/kernel/`**; (4) TAP IRQ ảnh thật `a64` & `x64` đồng bộ `tap-parity.sh` 100 %; T2 PASS. |
| **KT-419b** | P0 | **Driver Infra P2a (W8i-1): `spec/abi.toml` cặp nguyên tử `IOSpace` + `Frame.{MapIo,UnmapIo}` + Core `IoTable` (~816 B) + `IommuOps` + `revoke_with_vm` + Host/Miri** | `KT-419c` | 3 h | **(PRE-APPROVED `D2-269`/`D2-271`, chủ `spec/abi.toml` W8i-1, đúng §4.12)**: (1) nâng `IOSpace` (14) → `core`, gỡ `unsupported` cho `IOSpace.{Attach,Flush}` & `Frame.{MapIo,UnmapIo}` (giữ `Frame.GetAddress` `unsupported, install_at="KT-420e"`), thêm 4 `[method_signature]` với đúng danh sách `errors` chốt ở `D2-269` (`Attach`: BDF `u16` nén; `Flush`: `iova?/len?`), cập nhật `check_reserved.py` (selftest → `VCpu`)/`check_abi.py` (F6 `13→17`)/`vifast-abi`/golden; (2) `core_io.rs` + `invoke_io.rs`: `IommuOps`, `IoTable` trong `Machine` (`MAX_IOSPACES=4`, `MAX_IO_MAPPINGS=32`, ~816 B, `FOOTPRINT_PARTS +1`, giữ `scalars==311` & `VmObjMeta==20 B` & `Machine ≤ 184.832 B`), `Untyped.Retype(IOSpace)` (runtime, không cap boot), `revoke_with_vm` teardown + chặn free `Frame` khi `io_maps > 0`; host tests + Miri PASS; T2 PASS. |
| **KT-419d** | P0 | **Driver Infra P2b (W8i-2): Codec `plat-common/src/iommu_wire.rs` + Glue 3 arch + Ca âm #2 DMA ngoài `IOSpace` trên QEMU 3 arch (`D2-271`)** | `KT-419b` | 3 h | **(PRE-APPROVED `D2-269`/`D2-271`, 0 chạm `spec/`, 0 đụng ratchet B1.1, 0 dep `vifast-virtio`!)**: (1) codec `virtio-iommu` thuần (~180 LOC, `#![forbid(unsafe_code)]`, `0x1af4:0x1057`, `VIRTIO_F_ACCESS_PLATFORM`, request/fault queue + host tests) đặt tại **`v2/kernel/vifast-plat-common/src/iommu_wire.rs`** (tên không khớp `virtio_*`, tránh xung đột `KT-423f` gỡ `vifast-virtio` khỏi kernel); (2) glue `plat-{rv,a64,x64}/src/iommu.rs` (khoá NGOÀI khoá `Machine`, 0 self-deadlock) + `pci.rs`; (3) **ca âm #2 QEMU thật 3 arch**: `ktest-iommu` (`qextra` riêng ở `ktest.sh` `rv`, KHÔNG sửa `run.sh`) + negative boot ở `run-{aarch64,x86_64}.sh` (**0 đổi `TAP_TESTS=50`**!), chứng minh DMA ngoài `IOSpace` báo `# iommu: fault reason=UNMAPPED abi=NotMapped(11) ... canary_intact=1` & thiếu thiết bị fail-closed; T2 PASS (`HARDENING_REQUIRE_FULL=1`). |
| **KT-420c** | P0 | **User Space P2b-1 (W8j-1): `spec/abi.toml` `Tcb.Exec(elf_frame)` + `invoke_exec.rs` + `rv` thật (`a64`/`x64` = 18) + `ktest_exec` + `vifast_rt::exec::exec_at`** | `KT-417l, KT-420b` | 2,5 h | **(PRE-APPROVED `D2-269`, chủ `spec/abi.toml` W8j-1)**: (1) gỡ `unsupported` `Tcb.Exec` (method 16) + thêm `WxViolation`/`NotEnoughMemory`/`AlreadyMapped` vào `errors` + cập nhật `check_abi.py`/golden; (2) `vifast-core/src/invoke_exec.rs` (giữ `invoke.rs` < 1.500 LOC, tái dùng `SyscallEnv::invoke`, 0 trường mới trong `TcbCore` — arch nạp `entry_arg` vào `a0`/`x0`/`rdi`); (3) cài thật `riscv64` (`mem_bridge` + `user/load` nạp ELF từ PA `elf_frame` dưới `with_kernel_root`, W^X + stack + `ELF ≤ 1<<size_bits`, trả `a1=entry`), `a64`/`x64` trả `NotSupported 18`; (4) `ktest_exec.rs` dương/âm (`2/3/4/5/9/10/18`) + `v2/user/rt/exec.rs` `exec_at()` (`#![forbid(unsafe_code)]`; `exec(path)` chuyển `KT-422b`); T2 PASS. |
| **KT-420d** | P0 | **User Space P2b-2 (W8j-2 — SONG SONG W8h 0 % CHỒNG TỆP): `MmioRegion`/`DmaBuf` an toàn (`forbid(unsafe)` W9) + `PageSource` `Frame` thật (`heap_bytes=8192`)** | `KT-417l, KT-420b` | 2,5 h | **(PRE-APPROVED `D2-269`, 0 chạm `spec/`, 0 chạm `v2/kernel/`, chạy song song `KT-419`!)**: (1) `v2/user/runtime/{mmio,dma}.rs` (allowlist `D2-17`, gate `#[cfg(any(test, rt_alloc))]`, 0 đổi byte ELF không dùng): `MmioRegion` kiểm biên/căn lề + `DmaBuf` **không `Copy`/`Clone`** dùng `from_raw_parts`/`from_raw_parts_mut` với 4 rào chắn & kiểm `llvm-objdump` 0 lệnh đặc quyền (`D2-101`), tái xuất qua `vifast-rt` (`#![forbid(unsafe_code)]`) + host tests dương/âm (Lead nối `steps_check.sh`); (2) `v2/user/runtime/page.rs`: `PageSource` cấp từ `Frame` thật + `alloc_pages(n)`, **giữ `heap_bytes=8192`** (PA a `D2-269`, không vỡ `product-riscv64.sh`) + in `src=frame frames=2`; T2 PASS. |
| **KT-420e** | P0 | **Mở khoá W9 (W8j-3 — `D2-271` PA (a)): `boot_abi 2→3` (8×`u16`=16 B) + `Frame.GetAddress` + `v2/user/pcidrv/` (`forbid(unsafe)`)** | `KT-419d, KT-420c, KT-420d` | 2,5 h | **(PRE-APPROVED `D2-271`, chủ `spec/abi.toml` W8j-3)**: nâng `boot_abi 2→3` (`[boot_caps.self]` 8×`u16`=16 B: giữ `self_tcb`/`self_cspace`/`ns_ep` + thêm `self_vspace`, `ram_untyped`, `irq_ctrl`, `pci_ecam` [`add_boot_frame` 2 MiB], `pci_mmio` [Device `Untyped` vì BAR x64 `0xFE00_0000..0xFEBD_1000` trải ~12 MiB]; app thường `0xFFFF`) + gỡ `unsupported` `Frame.GetAddress` (method `2`, đòi `RIGHT_READ`) + thư viện `v2/user/pcidrv/` (`#![forbid(unsafe_code)]`, dùng `vifast-virtio::pcibus` + `MmioRegion` + `Frame.GetAddress`) ⇒ bảo toàn **0 dòng kernel cho NVMe**; T2 PASS. |
| **KT-421** | P0 | **W9-1a (song song) — `netsrv` p1: Driver `virtio-net` U-mode trong `v2/user/netsrv/` (`forbid(unsafe)`)** | `KT-420e, KT-406` | 2,5 h | **(PRE-APPROVED `D2-271`, 0 `spec/`/`v2/kernel/`/3 tệp Lead)**: driver `virtio-net` trên `pcidrv` + `MmioRegion`/`DmaBuf`/`IOSpace`/`IrqHandler`, `grep -rc "unsafe"` = 0 + host tests RX/TX; T1 PASS. |
| **KT-421b** | P0 | **W9-1b (song song) — `netsrv` p2: Ngăn xếp `vifast-net` + `socket.vidl` (`ping`/`ifconfig`) + `namesrv` + QEMU** | `KT-421` | 2,5 h | **(PRE-APPROVED `D2-271`, 0 `spec/`/`v2/kernel/`/3 tệp Lead)**: nối DHCP/ARP/ICMP/UDP/DNS/TCP + `socket.vidl` + `namesrv` (`0 unsafe`) + kiểm thử QEMU đầu-cuối; T1 PASS. |
| **KT-421c** | P0 | **W9-1c (TUẦN TỰ cutover #1) — Cắt đổi `netsrv` & xoá `virtio-net`/`tcp`/`net_svc` khỏi kernel (`stale=11→0`, `EP_NAMES 17→11`)** | `KT-421b` | 2,5 h | **(PRE-APPROVED `D2-271`)**: xoá 8 tệp + 3 `dep_edges` `vifast-net` + 6 `EP_NET*`/5 `SLOT_EP_*` (`EP_NAMES 17→11`); nhánh **`stale=11`** (`dep_edges=0, driver_files=15`); sau Lead hạ baseline: **`stale=0`**; ca âm `B1.1-DRIVER`; 0 dòng trên 3 tệp Lead; T2 PASS. |
| **KT-422** | P0 | **W9-2a (song song) — `blksrv`: Driver `virtio-blk` U-mode (`blk.vidl`) trong `v2/user/blksrv/` (`forbid(unsafe)`)** | `KT-420e` | 2,5 h | **(PRE-APPROVED `D2-271`, 0 `spec/`/`v2/kernel/`/3 tệp Lead)**: `virtio-blk` trên `pcidrv`/`MmioRegion`/`DmaBuf`/`IOSpace`/`IrqHandler` (`0 unsafe`), `blk.vidl` bền đĩa + host/QEMU tests; T1 PASS. |
| **KT-422b** | P0 | **W9-2b (song song) — `fssrv` (`vifast-fs`/`vfs` qua `blk.vidl` → `fs.vidl`) + `vifast_rt::exec::exec(path)`** | `KT-422` | 2,5 h | **(PRE-APPROVED `D2-271`, 0 `spec/`/`v2/kernel/`/3 tệp Lead)**: `v2/user/fssrv/` (`0 unsafe`, đủ lệnh FS + persist) + `namesrv` + hoàn thiện `rt::exec::exec(path)` đọc ELF từ `fssrv` → `Frame` → `exec_at()`; T1 PASS. |
| **KT-422c** | P0 | **W9-2c (TUẦN TỰ cutover #2) — Cắt đổi `blksrv`+`fssrv` & xoá `virtio-blk`/`proc_fs` khỏi kernel (`stale=5→0`, `EP_NAMES 11→10`)** | `KT-421c, KT-422b` | 2,5 h | **(PRE-APPROVED `D2-271`)**: xoá 5 tệp + `proc_fs.rs` + gỡ `vifast-fs`/`vfs` khỏi kernel + xoá `EP_FS` (`11→10`); nhánh **`stale=5`** (`driver_files=10`); sau merge **`stale=0`**; ca âm `B1.1-DRIVER`; T2 PASS. Sau merge, Lead prep `kernel_service_files = []` + mở rộng `check-api-boundary.py`. |
| **KT-423** | P1 | **W9-3a (song song) — `gpusrv`: Driver `virtio-gpu` U-mode trong `v2/user/gpusrv/` (`forbid(unsafe)`, PPM 23/23)** | `KT-420e` | 2,5 h | **(PRE-APPROVED `D2-271`, 0 `spec/`/`v2/kernel/`/3 tệp Lead)**: `virtio-gpu` trên `pcidrv`/`MmioRegion`/`DmaBuf`/`IOSpace` (`0 unsafe`), giữ đủ 23/23 PPM; T1 PASS. |
| **KT-423c** | P1 | **W9-3b (song song) — `inputsrv`: Driver `virtio-input` U-mode trong `v2/user/inputsrv/` (`forbid(unsafe)`)** | `KT-420e` | 2 h | **(PRE-APPROVED `D2-271`, 0 `spec/`/`v2/kernel/`/3 tệp Lead)**: `virtio-input` trên `pcidrv`/`MmioRegion`/`DmaBuf`/`IrqHandler` (`0 unsafe`) + host/QEMU input events; T1 PASS. |
| **KT-423d** | P1 | **W9-3c (song song) — `rngsrv` (`virtio-rng` U-mode `forbid(unsafe)`) + tối giản `EntropyPool` HAL kernel** | `KT-420e` | 2 h | **(PRE-APPROVED `D2-271`, 0 `spec/`/3 tệp Lead)**: `v2/user/rngsrv/` (`0 unsafe`, `# rng: device=0x1005 entropy_ok=1`) + `EntropyPool` kernel chỉ giữ seed HAL tối giản (jitter/RDRAND/DTB); T1 PASS. |
| **KT-423f** | P1 | **W9-3d (TUẦN TỰ cutover #3) — Xoá `virtio_{gpu,input,console}` & `vifast-virtio` khỏi kernel (`driver_files=0`, `kernel_service_files=2`!)** | `KT-422c, KT-423, KT-423c, KT-423d` | 2,5 h | **(PRE-APPROVED `D2-271`, sau Lead prep `kernel_service_files=[]`)**: xoá 8 tệp cuối (`stale=8` trên nhánh), gỡ sạch `vifast-virtio` khỏi mọi `v2/kernel/*/Cargo.toml` (**0 dòng** nhờ `iommu_wire.rs` ở `KT-419d`!), chuyển `{loop_svc.rs, mem_svc.rs}` sang `kernel_service_files=2` ⇒ sau merge **`dep_edges=0, driver_files=0, kernel_service_files=2, stale=0`**; ca âm `B1.1-DRIVER`; T2 PASS. |
| **KT-423b** | P1 | **W9b-1 (song song, 0 DÒNG KERNEL) — `nvmesrv` p1: Lõi giao thức NVMe + MSI-X thuần (`v2/user/nvmesrv/`, `forbid(unsafe)`)** | `KT-420e` | 2,5 h | **(PRE-APPROVED `D2-271`)**: Admin/IO SQ+CQ, `Identify`, `CreateIOCQ/SQ`, `Read/Write` PRP + MSI-X + host tests (`0 unsafe`); **`git diff -- v2/kernel/` = 0 dòng**; T1 PASS. |
| **KT-423g** | P1 | **W9b-2 (0 DÒNG KERNEL) — `nvmesrv` p2: Driver chạy thật trên QEMU `-device nvme` (`pcidrv`/`MmioRegion`/`DmaBuf`/`IOSpace`/`GetMsi`) + ca âm DMA** | `KT-423b` | 2,5 h | **(PRE-APPROVED `D2-271`)**: PCI class `01:08:02` qua `pcidrv`, đọc/ghi/verify NVMe thật (`# nvme:` TAP) + ca âm DMA ngoài `IOSpace` bị chặn; **`git diff -- v2/kernel/` = 0 dòng**, `0 unsafe`; T1 PASS. |
| **KT-423h** | P1 | **W9b-3 (0 DÒNG KERNEL) — `nvmesrv` p3: Nối `blk.vidl` + `namesrv` + `fssrv` trên NVMe & Chứng nhận cuối Kiến trúc 5 tầng** | `KT-423f, KT-423g` | 2 h | **(PRE-APPROVED `D2-271`)**: `fssrv` đọc/ghi bền trên NVMe QEMU; **tổng cả 3 task `KT-423b/g/h`: 0 dòng `v2/kernel/`**, `0 unsafe`, giữ cứng `dep_edges=0, driver_files=0, kernel_service_files=2, stale=0`; T2 PASS. |
| **KT-424** | P1 | **Hệ sinh thái Thực tế (`ViShell`/`ViScript` + PoC Rust `std` PAL `U1b`) & Kiểm toán Kiến trúc Chốt chặng** | `KT-414, KT-414b, KT-417c, KT-408f, KT-408g, KT-418d, KT-421c, KT-422c, KT-423f, KT-423h` | 3 h | **(W10 — không còn nợ `KT-417c` hay console `a64`)**: port `ViShell` (`viscript-vifast.sh`, 0 CI) + PoC Rust `std` `U1b` + dọn nốt `EP_*` legacy phía user về `namesrv`; Kiểm toán kiến trúc sạch (KHÔNG soak phát hành): T2 PASS (`HARDENING_REQUIRE_FULL=1` SMEP+SMAP 50/50) + `L1-medium` 40k (2 Store) + Miri + `mutants --all` (100 % KILLED) + `vifast-bench --bkl` + đủ bất biến máy (`driver_files=0`, `kernel_service_files=2`, `0` `[limits.plat]`, `0` `core_foreign`/`static mut MACHINE`/`aobj::machine()`, `v2/user/` Cargo workspace, `plat-*` tối giản). |

---

## 5. Đường mở rộng dài hạn sau `KT-424` (khi kiến trúc đã vững tuyệt đối)

Nhờ kiến trúc 5 tầng sạch 100 % sau `KT-424`, mọi mở rộng về sau đều là plug-in hoặc server User Space — **không bao giờ phải refactor lõi hay phá vỡ ABI lần nữa**:
1. **Ưu tiên #1 hậu `KT-424` — Hiệu năng, Đa cụm & Lập lịch General toàn diện (`S3` / `F1`, ĐÃ KÍCH HOẠT NGƯỠNG bởi `KT-415`)**: `bench-bkl` (`v2/agent/JOURNAL/kt415-smp-tier2.md`) đã đo tranh chấp Big Kernel Lock bão hoà **39,6 % ở 2 hart và 92,7–93,5 % ở 4 hart** — vượt xa ngưỡng 10 %. Ngay sau khi `KT-424` chốt nền 0 driver trong kernel: (i) tách khoá theo `PerHartState` (đã cách ly sẵn từ `KT-405`), (ii) tham số hoá `HartSched::next` theo `KernelStore` (đóng nợ `store.rs:373-380` để chế độ `General` lập lịch đầy đủ mọi TCB `ObjId > 256` tới `GENERAL_MAX_OBJECTS = 1024`), (iii) nối `HartTier2` (`KT-415`) vào đường IPI nóng 3 arch, mở rộng đa cụm L3/NUMA (`Machine<UntypedStore>` theo cụm — khả thi nhờ bảng VM nằm hoàn toàn trong `KernelStore`, 0 global `static` theo `D2-262`/`D2-265`), và (iv) thêm `ipc_fastpath` `F1`.
2. **Phần cứng vật lý thật (`HW1`)**: nối bước nhảy `e_entry` UEFI (`KT-414`/`414b`), cài backend IOMMU vật lý Intel VT-d (`x86_64`) & ARM SMMUv3 (`aarch64`) sau trait `IommuOps` (`KT-419b`), bật `CR4.PCIDE` + `INVPCID` theo PCID trên CPU hỗ trợ thật (`KT-413b`), thay hàm trộn `EntropyPool` bằng ChaCha20 mật mã (`KT-418b`), boot `ViFastOs-General` qua USB UEFI (NVMe + xHCI USB + GOP) và `ViFastOs-Mission` (`StaticStore` + TMR-ready) cho nhúng an toàn cao.
3. **Ảo hóa (`VCpu` `H1..H2`) & Desktop (`G1..G5`)**: mở `VCpu` + `VSpace` khách (Linux guest), Compositor U-mode, `ViTerm`, bộ gõ `ViFastKey`, và âm thanh thời gian thực — và chỉ khi mọi thứ thật sự ổn định mới bàn tới kế hoạch đóng gói/phát hành.

