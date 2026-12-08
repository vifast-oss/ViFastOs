# KẾ HOẠCH ĐẠI TU & PHÁT TRIỂN KIẾN TRÚC VIFASTOS (`KT-400..KT-424` 80/80 `DONE` · GĐ 4 8/8 `DONE` · GĐ 4.5 6/7 `DONE` [`v2/` = 0] · GĐ 5 CORE THẬT `KT-469..476`/`454`/`456` · GĐ 6 ĐA KIẾN TRÚC `KT-458`/`461`/`460`)

**Người ban hành**: **Agent 0** (`D2-259`..`D2-322`, phê chuẩn GĐ 4 `8/8 DONE` & GĐ 4.5 bố cục gốc phẳng `v2/` = 0, đồng bộ `KT-455`/`457`/`459` `DONE`, tách `Mức D-Core` + mở `KT-476` tối ưu `mutants` song song, thực thi GĐ 5 "Core Kernel Môi Trường Thật Trước", `2026-12-08`, không GitHub Actions).
**Trạng thái**: **🎉 ĐẠI TU CHẶNG 0–3 (`80/80 DONE`), HẬU-ĐẠI-TU (`KT-425..KT-445`: `21/21 DONE`), GIAI ĐOẠN 4 (`KT-446..KT-453`: `8/8 DONE`), GIAI ĐOẠN 4.5 (`KT-462..KT-467` `6/7 DONE`, còn `KT-468` `READY` chờ Mức D nền `VBREV_ALGO kt134-v6`), CÙNG `KT-455`/`KT-457`/`KT-459` `DONE`** — lộ trình còn lại (**14 task = 1 `READY` + 13 `BLOCKED` thuần DAG**): khép `KT-468` → **GĐ 5 Core Kernel Môi Trường Thật (`KT-469..KT-476` + `KT-454`/`456`: tái chế slot 10k vòng, `O(1)`, `mutants --jobs` + `nightly --core`, Timer Preemption, Fault Isolation + Demand Paging, SMP U-mode 2–4 hart + TLB shootdown, driver IRQ thật, DMA IOMMU thật, `BootInfo`/RAM động)** → **GĐ 6 Đa kiến trúc & Phần cứng (`KT-458`/`KT-461`/`KT-460`)** tại [`agent/DECISIONS.md`](agent/DECISIONS.md) (`D2-318`..`D2-322`) và [`agent/QUEUE.md`](agent/QUEUE.md) (Khối F). Toàn bộ kế hoạch phát hành cũ đã lưu trữ tại `agent/archive/reports/`.
**Nguồn sự thật**: [`AGENTS.md`](AGENTS.md), [`docs/QUYET-DINH-sau-review.md`](docs/QUYET-DINH-sau-review.md), [`agent/DECISIONS.md`](agent/DECISIONS.md) (**D2-200**..**D2-322**), [`agent/QUEUE.md`](agent/QUEUE.md).
**Nhãn số liệu (QD §2.2 & §9 Q12)**: mọi hằng số thiết kế/ngân sách trong kế hoạch này mang nhãn `[TK]` (mặc định), giả thuyết `[GT]`, ước lượng `[ƯL]`; tuyệt đối không chứa số đo hiệu năng viết tay (mọi số đo chỉ dẫn từ nhật ký máy đo trong `agent/JOURNAL/`).

> **Tuyên ngôn chỉ đạo (`D2-259`, cập nhật `D2-275`)**: **Bỏ toàn bộ áp lực phát hành (`v2.0` / `v2.1` / tag / báo cáo phát hành / `nightly --soak` 1.000×3 trên nền cũ).** Tập trung **100 % vào tái cấu trúc và hoàn thiện kiến trúc Microkernel sạch, minh bạch, dễ bảo trì và dễ mở rộng** — giữ vững kỷ luật kiểm chứng kỹ thuật (`T0`/`T1`/`T2` 84/84 gồm bước 86–87 `hardening-max` `HARDENING_REQUIRE_FULL=1` 50/50 SMEP+SMAP, bước 88 `product-riscv64` 71/71 + quét ELF `u1a.elf`/`irq_mmio.elf` 0 lệnh đặc quyền, `validator-fixtures` 21/9/10/8, khoá đo `# measure-key:` F12, `step_l0_kernel` đủ lõi, `lib/tap-parity.sh`, `mutants --all` 100 % KILLED, test đỏ-trước, `forbid(unsafe_code)` + checker R5 `check-user-raw-bypass.py` cả ở lõi lẫn mọi crate driver U-mode qua `MmioRegion`/`DmaBuf`+`DmaRegion::map_from_cap`/`pcidrv`/`vifast-virtio-u`, tối ưu cấu trúc thay vì global `static` hay nới trần `184.832 B`/`196.608 B`, giữ cứng `MAX_OBJECTS=256` & **`Machine = 181.424 B`** [`PARTS=32`, `vm_untypeds[6]=1488`, `io=816`, `scalars=311`, `padding=1`, dư `3.408 B` dưới `184.832 B`], giữ cứng trần General `32 KiB`/`640 KiB` và ratchet `B1.1`, không retry `D2-07`, không GitHub Actions `D2-241`, lịch giờ DeepSeek `D2-256`).

---

## 1. Kiến trúc Đích 5 tầng (Rõ ràng — 1 Nguồn sự thật — 0 Nhân bản)

Mọi task trong kế hoạch này đều phục vụ trực tiếp việc đưa cây mã về đúng **Kiến trúc Đích 5 tầng** dưới đây — chấm dứt dứt điểm **11 nút thắt** đã đo được trên mã nguồn:

```mermaid
flowchart TD
  subgraph L5["Tầng 5 — Hệ sinh thái User Space (Workspace Cargo thật: v2/user/)"]
    apps["Shell / ViShell (KT-424b) / PoC Rust std PAL U1b (KT-424c)"]
    rt["vifast-rt + vifast-urt (stub .vidl, PageSource/Frame DONE, BootCapLayout v2→v3, MmioRegion/DmaBuf DONE, DmaRegion::map_from_cap, exec_at DONE, pcidrv, vifast-virtio-u)"]
    srvs["Dịch vụ & Driver U-mode (forbid unsafe + R5): procsrv/namesrv, netsrv (vifast-net + socket.vidl), blksrv + fssrv (vifast-fs/vfs), gpusrv, inputsrv, rngsrv, nvmesrv (exec từ đĩa = 0 dòng kernel!)"]
  end

  subgraph L4["Tầng 4 — Hợp đồng Giao tiếp (1 Nguồn sự thật)"]
    abi["spec/abi.toml (abi_version=1, boot_abi=2 → 3 ở KT-420e ô 35..39; Irq*/IOSpace/Tcb.Exec DONE!) + spec/kernel.toml (0 [limits.plat]) → vifast-abi"]
    vidl["spec/protocols/*.vidl → vifast-idl (ns, proc, fs, blk, socket, term, meminfo, fsstat)"]
  end

  subgraph L3["Tầng 3 — Lõi Microkernel Thuần (v2/kernel/vifast-core — #![no_std], #![forbid(unsafe_code)])"]
    core["Machine<S: KernelStore, O: CoreObserver>\n• ĐÚNG 1 Cây Capability/MDB duy nhất (TCB, CNode, IPC, SC, Frame, PageTable, VSpace, IrqHandler DONE, IOSpace DONE) qua ArchVmOps/IommuOps\n• Cap 32 B (−12 KiB) + VmTables (A3 20 B, vm_untypeds[6] DONE) + IrqTable (288 B DONE) + IoTable (816 B DONE) = 181.424 ≤ 184.832 B (0 global static, 100 % Copy)\n• Lõi Kép: StaticStore (Mission 181.424 ≤ 184.832 B) & UntypedStore (General ≤ 640 KiB, RAM động thật ≥512 TCB)\n• PerHartState tách rời Global Store + CoreObserver (NoopObserver 0 B sản phẩm / TestObserver sim & ktest)"]
  end

  subgraph L2["Tầng 2 — HAL Tối giản & Khởi động (v2/kernel/vifast-plat-* & vifast-kbin-*)"]
    pcommon["vifast-plat-common: ArchIrq, IrqMcsLock, CoreBridge, BootInfo v1, BootArena, FpuTracker, IommuOps, iommu_wire (DONE T1), conchan, pci_wire, ElfLoader"]
    parch["vifast-plat-{riscv64,aarch64,x86_64}: CHỈ CÒN boot, trap/syscall, MMU/VSpace, IRQ, timer, SMP/IPI, FPU, console nguyên tử — 0 driver (driver_files=0, 0 vifast-virtio)!"]
    kbin["vifast-kbin-{riscv64,aarch64,x86_64}: 2 mode gọn (product / ktest) + kernel_service_files=2 ({loop_svc,mem_svc}) + vifast-ktest chung 3 arch"]
    uefi["v2/boot/uefi-{x86_64,aarch64} (nạp BootInfo v1)"]
  end

  subgraph L1["Tầng 1 — Kiểm chứng & Công cụ (1 Oracle + Build + Harness tất định)"]
    sim["vifast-sim (1 Oracle độc lập duy nhất — đã gỡ vifast-model) + SimHeapStore"]
    tools["vifast-kbuild + v2 mutants (38→40→41 mục, 100 % KILLED) + vifast-bench + telemetry + check-boot-abi + check-user-raw-bypass (R5) + hardening-max (50/50 SMEP+SMAP) + product-riscv64 T2 bước 88"]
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

### Bảng 11 nút thắt gốc & tiến độ giải quyết (cập nhật `D2-275`)

| # | Nút thắt gốc (đo trực tiếp từ mã nguồn) | Giải pháp đích trong kế hoạch | Trạng thái & Task |
|---|---|---|---|
| **1** | **2 Object/Capability Layer tách đôi trong kernel**: `vifast-core` vs bảng thứ hai `vm::Machine<A>` + `core_foreign.rs` | Đã hoàn tất 100 %: `KT-417..417l` **DONE** (`KT-417k` @ `0ff739ad` `aobj::machine() 87→0` + tách `ktest-pager`, `KT-417l` @ `0f5acc9f` **7/7 đích B7 = 0**, heavy PASS) | **DONE 100 % (`KT-417..417l`)** |
| **2** | **Driver & dịch vụ phình trong kernel (`B1`)**: `3` cạnh `vifast-net` + `23` tệp driver đóng băng | `KT-419`/`419e`/`419c`/`419b` + `KT-420d`/`420c` **DONE** (`Machine 181.424 B`, `L1-full 400k`, `mutants 38/38`) → `KT-419d`/`419f` (T1 chờ T2 `15:00` + F3) + `KT-420e` (đang chạy) → `KT-419g` (soundness F1/F2/F4) ∥ `KT-420g` (`DmaRegion::map_from_cap` + `vifast-virtio-u` + R5) → `KT-420f` ∥ W9 Đợt A (`421`/`422`/`423`) → 3 cutover tuần tự (`421c → 422c → 423i → 423f`: **`driver_files=0, kernel_service_files=2, 0 vifast-virtio`**) + **`nvmesrv`** (nạp qua `exec(path)` = **0 dòng `v2/kernel/` thật**!) | **`KT-403`/`419..419b`/`420..420d` DONE → `KT-419d/f/g`/`420e/g/f` → `KT-421..423h`** |
| **3** | **`v2/user/` chưa là workspace Cargo thật (`B4`) + nợ `N-7` P20 + `build.rs` lặp** | Cargo workspace thật (`clippy` + host test trong `v2 check`), `vifast-kbuild`, 3 lockfile đồng bộ, `check-boot-abi.py`, đóng `N-7` P20 | **DONE (`KT-404`, `KT-404c`, `KT-404d`)** |
| **4** | **Trộn dữ liệu Oracle/Test vào `Machine`/`TcbData`** (`TcbData = 824 B > 512 B` ABI) | Tách `CoreObserver` (`NoopObserver` 0 B) + thân ABI in-place (`TcbCore ≤ 496 B`, `EndpointCore ≤ 48 B`) | **DONE (`KT-405`, `KT-408`)** |
| **5** | **Bảng tĩnh cố định khóa cứng `64 TCB / 256 Obj / 192 CNode slot`** | **Lõi Kép `Machine<S: KernelStore>`**: `StaticStore` (`Mission`, `Copy`, **`181.424 ≤ 184.832 B`**) + `UntypedStore` (`General`, `621.696 ≤ 655.360 B`, `BootArena`, `≥ 512 TCB / ≥ 1.024 Cap` + `VmTables` đa hình) | **DONE 100 % (`KT-405`, `KT-408`, `KT-410`, `KT-417f`, `KT-419b`)** |
| **6** | **Big Kernel Lock (`IrqMcsLock<Machine>`) toàn cục cản SMP & IRQ** | Tách `PerHartState` + đo tranh khoá BKL 4 hart (`KT-415`: ngưỡng S3 kích hoạt ở 93,5 % tải bão hoà) + `Tier2Mailbox` | **Tiền đề DONE (`KT-405`, `KT-412..415`); khoá Per-Hart + `HartSched` General = #1 hậu `KT-424`** |
| **7** | **17 hằng số `EP_*` (+ 8 `SLOT_*`/`LOOP_*`) hardcode giữa kernel & userland** | `BootCapLayout` v2 + Ratchet Sunset `EP_NAMES ≤ 17` + 6 `.vidl` + `namesrv` + `PageSource` Frame + `MmioRegion`/`DmaBuf` + `Tcb.Exec` **DONE** → `boot_abi=3` ô `35..39`/`pcidrv` (`KT-420e` đang chạy) → `DmaRegion::map_from_cap`/`vifast-virtio-u` (`KT-420g`) → `a64`/`x64` (`KT-420f`), hạ dần theo `KT-421c..424` | **`KT-404d`/`417`/`420..420d` DONE → `KT-420e`/`420g`/`420f`** |
| **8** | **3 mô hình kernel song song (`B2`)**: `vifast-core`, `vifast-sim`, `vifast-model` | Đúng **2 thực thể**: `vifast-sim` (oracle độc lập) + `vifast-core` (sản phẩm) + `SimHeapStore`; **đã gỡ `vifast-model`** | **DONE (`KT-410`)** |
| **9** | **Test trong kernel phân mảnh (`B5`) & `kbin-riscv64` 14 `[[bin]]` (`32,7k` LOC)** | Crate `vifast-ktest` generic đa arch + gom `kbin-riscv64` 14 `[[bin]]` → 2 + hợp nhất `smp_suite` 3 arch + gỡ trọn 2.162 LOC `sched.rs` x64 | **DONE (`KT-411`, `KT-411b`, `KT-413b`, `KT-413c`)** |
| **10** | **HAL lặp + dev-dep ngược + Sv39/PLIC lẫn trong `plat-common` + toàn bộ điểm mù cổng** | `TableMemory`/Sv39 → `vifast-pte`, `plat-riscv64-logic`, nối `clippy` kernel, `step_l0_kernel` đủ lõi, `hardening-max` bước 86–87, `product-riscv64` bước 88, `G1/G2/G5/G7/G8/G9/G10 + F7/F8/F12` đóng 100 % | **DONE 100 % (`KT-409/409b/411/408f/420b`)** |
| **11** | **Rác v1, mutants, flake `persist`, lệch SSOT `soak`, UART chen byte `a64`, deadlock `SMAP` `-cpu max`** | Gỡ v1, 3 lockfile, `mutants --all` **38/38 KILLED**, `persist --crash` tất định, `lib/tap-parity.sh`, `x86_64` `syscall`/`sysret`, console nguyên tử `a64` (`KT-408g`), và **vá 4 điểm SMAP `-cpu max` (`KT-418d`, `HARDENING_REQUIRE_FULL=1`, `soak-x86_64 -cpu max 600/600`!)** | **DONE 100 % (`KT-400/407/408c..g/417c/418..418d`)** |

---

## 2. Nguyên tắc vận hành cho chương trình Đại tu (không có gánh nặng phát hành)

1. **Tập trung kiến trúc sạch, KHÔNG chạy soak phát hành lãng phí**: bỏ hoàn toàn `KT-348`, báo cáo `R2-v2`, tag `v2.0`/`v2.1` và `nightly --soak` 1.000×3 trên nền kiến trúc cũ đang bị thay thế (`D2-259`/`D2-265`).
2. **Giữ vững kỷ luật an toàn & tối ưu cấu trúc khi refactor mạnh**:
   - Mọi task `≤ 3 h`, mã task hợp lệ `^KT-[0-9]+[a-z]?$` (`KT-400..KT-424`), **0 % chồng chéo tệp** ở các đợt song song (W9 tách sạch theo **R2 `D2-274` + Q1 `D2-275`**: Lead chạy prep commit `[KT-00]` đăng ký trước 4 member `virtio-u,netsrv,blksrv,gpusrv` + `Cargo.lock`; các crate U-mode song song giữ **0 chạm `v2/kernel/` & 0 chạm `v2/test/boot/`** + target **`riscv64gc-unknown-none-elf`**; nối ảnh QEMU chỉ chạy ở 3 cutover tuần tự; `nvmesrv` chạy qua `exec(path)` = 0 dòng `v2/kernel/` thật!) và **tối đa 1 cửa sổ sửa `spec/abi.toml` mỗi đợt**. **Cấm tạo/xoá worktree trong lúc T2 chạy** (`git-guard` — `t-infra-t2-wiring.txt`).
   - **Không dùng global `static` cho trạng thái chính thức của lõi** (`D2-262`..`D2-275`): mọi bảng chính thức (`Cap`, `Meta`, `VmTables<MAP,FLUSH,UNT,NT>` với A3 `VmObjMeta` 20 B × `MAX_OBJECTS` và `vm_untypeds[6]`, `IrqTable` 288 B, `IoTable` 816 B) thuộc `Machine<S, O>`, giữ `scalars == 311`; giữ cứng trần KT-312 **`184.832 B`** (**`181.424 B` đã chốt ở `KT-419b`**, dư `3.408 B`!), pin D2-84 **`196.608 B`**, và trần General `[TK]` **`GENERAL_VM_BUDGET = 32 KiB`** / **`GENERAL_MODEL_BUDGET = 640 KiB`**.
   - **Định nghĩa trần LOC `vifast-core` (`Q3`, `D2-262`)**: giữ nguyên mục tiêu **≤ 25.000 dòng mã sản phẩm `[ƯL]`** (loại trừ `*_tests.rs`/`test_lock.rs`/`tests/`/`#[cfg(test)]`), giữ cứng R1 `≤ 1.500` dòng/tệp.
   - **Ràng buộc `unsafe` & chống bypass driver U-mode (`D2-17`/`D2-101`/`D2-264`/`D2-269`/`D2-273`/`D2-275`)**: mọi crate driver User Space trong `v2/user/` (`pcidrv`, `virtio-u`, `netsrv`, `blksrv`, `gpusrv`, `inputsrv`, `rngsrv`, `nvmesrv`) **giữ `#![forbid(unsafe_code)]`** (`grep -rc "unsafe"` = 0) + **checker R5 `v2/tools/check-user-raw-bypass.py`** cấm gọi `peek_u64`/`poke_u64`/`atomic_*`/`read_volatile`/`write_volatile`; mọi truy cập MMIO/DMA đi qua `MmioRegion`/`DmaBuf` với token **`DmaRegion::map_from_cap`** (chỉ mint sau khi đồng thời `Frame.Map` + `Frame.GetAddress` trả `Ok`, cấm nhận `page::Frame` thô!).
   - **Nguồn seed `EntropyPool` hậu `KT-423d` (`D2-264`/`D2-271`/`D2-274` R3)**: `vifast-core/Cargo.toml` đã sạch 0 dep `vifast-virtio`; `KT-423d` độc quyền dọn 2 doc-comment trong `entropy.rs` & giữ nguồn HAL tối giản (jitter/`RDRAND`/`RNDR`/DTB), cấm `KT-423f` sửa `vifast-core/**`.
   - Sub-agent chỉ chạy **T0 (`v2 t0`) + T1 (`v2 gate --dev`)** ở Giờ Thấp điểm DeepSeek (`0,5×`); Lead gom lô chạy **T2 (`v2 gate --fast`) + `L1-medium`/`L1-full` + Miri (gồm `vifast-core --lib io419b` duyệt ở `D2-275`) + `v2 mutants --all` + `vifast-bench`** ở Giờ Cao điểm (`2×`, 0 token LLM, `D2-256`).
   - Không nới ngưỡng, không nới `b1.1-ratchet.toml`, không retry `D2-07`, không GitHub Actions `D2-241`.
   - **Cửa sổ sửa `spec/` được Agent 0 cấp phép tường minh (`D2-261`..`D2-275`, giữ `abi_version = 1`, `min_compat = 1`, `boot_abi 2 → 3` ở `KT-420e`)**:
     - *Đã DONE & ĐÓNG*: `KT-417`, `KT-417b`, `KT-417d`, `KT-417c`, `KT-420`, `KT-420b`, `KT-419`, **`KT-420c`**, **`KT-419c`**, **`KT-419b`**.
     - *0 chạm `spec/`*: `KT-419e` (DONE), `KT-419d`, `KT-419f`, **`KT-419g`**, `KT-420d` (DONE), **`KT-420g`**, `KT-420f`, **`KT-421..KT-424c`**.
     - *Cửa sổ CUỐI CÙNG còn mở*: **`KT-420e`** (đang chạy: `boot_abi 2→3` ô `35..39` + `Frame.GetAddress`). Sau khi `KT-420e` merge, **`spec/` đóng băng 100 % tới hết `KT-424`!**

---

## 3. Đồ thị Sóng thi công (`KT-400..KT-424` — 80 task, 4 Chặng, cập nhật `D2-275`)

```text
[CHƯƠNG TRÌNH ĐẠI TU KIẾN TRÚC VIFASTOS (D2-259 .. D2-275 — 0 chờ duyệt tới hết KT-424!)]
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
  ✓ W5–W8g-4: KT-412, KT-413/413b/413c, KT-415, KT-416/416b, KT-417..417l,
              KT-408c..g, KT-418..418d [Nút thắt #11 DONE 100 %!]
  │
  ═══════════════════════════════════════════════════════════════════════════════
  CHẶNG 3 — MICROKERNEL ĐÚNG NGHĨA: ĐẨY SẠCH DRIVER & DỊCH VỤ RA USER SPACE (B1.2)
  ═══════════════════════════════════════════════════════════════════════════════
  ✓ W8a..W8i-1 [DONE — 8/31]: KT-420, KT-420b, KT-420d, KT-419,
                              KT-420c [T2 84/84 @7c959b45],
                              KT-419e + KT-419c [T2 gộp 84/84 @12096dbb],
                              KT-419b [T2 84/84 + L1-full 400k + mutants 38/38 KILLED @ea55e8e8, Machine 181.424 B!]
  │
  ▼ ĐỢT W8i-2 + W8j-3 [HIỆN TẠI 14:30 JST — review-w8i & recon-w9-drivers ĐÃ CHỐT 100 % TẠI D2-275!]
  ├── [READY chờ T2 15:00]      KT-419f (T1 897 s @3ad8e9a: G5 check_abi 37/37 + 2 mutant KILLED; bổ sung log F5)
  ├── [READY chờ T2 15:00]      KT-419d (T1 782 s @d4038de: iommu_wire + plat-rv/iommu + ktest-iommu 4/4; Lead vá F3 + JOURNAL)
  └── [ĐANG CHẠY dev 2,5 h]     KT-420e (CỬA SỔ spec/ CUỐI CÙNG — giữ gọn 2,5 h!: boot_abi 2→3 ô 35..39 + Frame.GetAddress + rv khe 5/6 [2 MiB aligned] + pci_probe + pcidrv/)
        └──► [Cao điểm 2 15:00–19:00 JST: T2 gộp 419f+419d+F3+420e + Miri (io419b + --only-miri) + mutants 40/40 → ĐÓNG BĂNG spec/!]
  │
  ▼ ĐỢT W9-0 [19:00 JST — 2 Slot 0 % CHỒNG TỆP, 100 % PRE-APPROVED + Lead prep commit 4 member W9!]
  ├── [Slot 1 — 2,5 h, kernel]  KT-419g (F1 unmap(size_bits) + F2 attach/detach & 6 móc revoke HW + F4 compile_error! + mut-iommu-no-fault 59→60)
  └── [Slot 2 — 2,5 h, user]    KT-420g (DmaRegion::map_from_cap an toàn + 4 volatile DmaBuf + v2/user/virtio-u/ + checker R5 check-user-raw-bypass.py)
        └──► [Lead merge 419g+420g, nối virtio-u + check-user-raw-bypass.py vào steps_check.sh!]
  │
  ▼ ĐỢT W9 [~22:00+ JST — 4 SLOT 0 % CHỒNG TỆP (R2: 0 kernel/boot, riscv64gc) & TUẦN TỰ 3 CUTOVER + 0 DÒNG KERNEL NVMe]
  ├── [Đợt A — 4 Slot 0 % chồng] KT-420f (a64/x64 caps+MCFG/MAIR + glue IOMMU a64/x64) ∥ KT-421 (netsrv drv) ∥ KT-422 (blksrv) ∥ KT-423 (gpusrv)
  ├── [Đợt B — 3 Slot 0 % chồng] KT-421b (netsrv stack + socket.vidl + ns_ep) ∥ KT-422b (fssrv + rt::exec(path)) ∥ KT-423c (inputsrv)
  ├── [Đợt C — 2 Slot 0 % chồng] KT-423b (nvmesrv proto, 0 kernel/boot) ∥ KT-423d (rngsrv + độc quyền entropy.rs, 0 boot)
  └── [Tuần tự Cutover & Wire]   KT-421c (nối netsrv QEMU + xoá net/tcp/net_svc, stale=11→0, EP 17→11)
                              →  KT-422c (nối blksrv+fssrv QEMU + xoá blk/proc_fs, stale=5→0, EP 11→10)
                              →  [Lead prep kernel_service_files=[]] + [Song song: KT-423i (conchan+pci_wire → plat-common) ∥ KT-424b (ViShell) ∥ KT-424c (PoC std U1b)]
                              →  KT-423f (nối gpu/input/rng QEMU + term.vidl/PPM gpu.sh + xoá 8 tệp cuối & 0 vifast-virtio trong 6 Cargo.toml kernel, drv=0, kernel_service_files=2!)
                              →  KT-423g (nvmesrv.elf nạp qua exec(path) từ đĩa trên QEMU -device nvme = 0 DÒNG v2/kernel/ THẬT!)
                              →  KT-423h (nvmesrv blk.vidl+namesrv+fssrv trên NVMe = tổng 0 DÒNG v2/kernel/!)
        └──► [Cao điểm: Lead merge hạ ratchet stale=0 + T2 + v2 mutants --all]
  │
  ▼ ĐỢT W10c [Chốt Kiến trúc Sạch — KHÔNG soak phát hành, chốt ~T6–T7 2026-12-05/06]
  └── [Chốt Kiến trúc Sạch]      KT-424 (2,5 h: sunset EP_* cuối → namesrv + tích hợp vishell/u1b + T2 + L1-medium 40k 2 Store + Miri + mutants + bench + 5 bất biến máy!)
```

---

## 4. Bảng đặc tả chi tiết 80 task (`KT-400..KT-424`, mọi task ≤ 3 h)

### Chặng 0, Chặng 1 & Chặng 2 — 🎉 ĐÃ HOÀN TẤT 100 % (49/49 task `DONE`!)

- **Chặng 0 (`9/9 DONE`)**: `KT-400` (dọn kho/v1), `KT-401` (xả R1 + ELF 32 KiB + `NBSend` một luật + `.corespace` NOLOAD rv), `KT-401b` (W^X 4 KiB rv + `.corespace` NX 3 arch), `KT-402` (`BootInfo` v1 + DTB/ACPI), `KT-403` (ratchet `B1.1` + `v2 mutants` + telemetry + `vifast-trace` + `vifast-bench`), `KT-404` (`v2/user/` Cargo workspace + `vifast-kbuild` + `N-7` + 9 crate `forbid(unsafe_code)`), `KT-405` (`CoreObserver` + `PerHartState` + intrusive ready queue + `TcbCore`/`EndpointCore` + dọn clippy `vifast-core`), `KT-406` (UART RX IRQ 3 arch + `LD_PRELOAD`), `KT-407` (tooling + `run-common.sh` + vá `guard_selftest` case 9 + `B3` lockfile).
- **Chặng 1 (`12/12 DONE`)**: `KT-402b` (harness `a64 -dtb` + `x64 fw_cfg` + ca âm), `KT-404c` (3 lockfile + gom `build.rs` 698→534), `KT-404d` (`check-boot-abi.py` bước cổng 85), `KT-408` (`KernelStore` + `Machine<S,O>` + ring trace `.corespace`), `KT-408b` (`pmemsave` đầu-cuối + vá `#[used]` `RING` + 3 đột biến `mut-ring-*`), `KT-409`/`KT-409b` (đại tu HAL + `TableMemory`/Sv39 → `vifast-pte` + `vifast-plat-riscv64-logic` + nối `clippy` kernel vào `v2 check`), `KT-410` (`UntypedStore` + `BootArena` + `SimHeapStore` + gỡ `vifast-model` `B2`), `KT-411`/`KT-411b` (`vifast-ktest` generic + `IrqMcsLock<T,S>` chung + gom 14 `[[bin]]` → 2), `KT-414`/`KT-414b` (UEFI `x86_64` OVMF & `aarch64` AAVMF + `BootSource::Uefi`).
- **Chặng 2 (`28/28 DONE — 100 %`)**: `KT-412`, `KT-413`/`413b`/`413c`, `KT-415`, `KT-416`/`416b`, `KT-417`/`417b`/`417d` p1/`417c`/`417e`/`417f`/`417g`/`417h`/`417i`/`417j`/**`417k`** (`0ff739ad`, T2 `84/84` `769 s`, `aobj::machine()` `87→0`, Lối 4 `ktest-pager`)/**`417l`** (`0f5acc9f`/`3a6dbb8`, T2 `84/84` `780 s`, **7/7 đích B7 = 0**, heavy PASS `c54a7fb`), `KT-408c`/`408d`/`408e`/`408f`/`408g`, `KT-418`/`418b`/`418c`/`418d` (**Nút thắt #11 DONE 100 %**, `soak-x86_64 -cpu max 600/600`!).

### Chặng 3 — Microkernel Đúng nghĩa: Đẩy sạch Driver & Dịch vụ ra User Space (`B1.2`, `8 DONE` + `2 READY` [`419d`, `419f` chờ T2 gộp `15:00`] + `21 BLOCKED` — ĐỀU ≤ 3 h & 100 % PRE-APPROVED!)

- **Đã `DONE` trong Chặng 3 (`8 task` — 100 % T2 PASS `84/84`)**:
  - **`KT-420`** (6 `.vidl` + `vifast-idl` + `namesrv` + `PageSource`), **`KT-420b`** (`boot_abi=2` + Ratchet Sunset `EP_NAMES ≤ 17` + G5), **`KT-420d`** (`MmioRegion`/`DmaBuf`+`DmaRegion` + `FramePages<2>` + quét ELF `u1a.elf`), **`KT-419`** (`IrqControl`/`IrqHandler` `rv` PLIC + `IrqTable` 288 B + `mut-irq-no-ack` KILLED).
  - **`KT-420c`** (`7c959b4`, T2 `84/84` `793 s`, chốt `D2-275`): `Tcb.Exec` (8 `errors`), `invoke_exec.rs` `587` LOC, `ktest-exec 10/10`, `vifast_rt::exec::exec_at`.
  - **`KT-419e`** (`fe7e69d`, T2 gộp `84/84` `788 s` `@12096dbb`, chốt `D2-275`): `suite-irq`/`ktest-irq 2/2`, `irq_mmio.rs` `forbid(unsafe)` (`objdump` 2116 insns `0` đặc quyền, `LSR 0x60` + `DEVICE+EXEC ⇒ WxViolation 4`).
  - **`KT-419c`** (`12096db`, T2 gộp `84/84` `788 s`, chốt `D2-275`): `IrqControl.GetMsi` + `a64` GIC SPI/MAIR + `x64` IOAPIC/MSI + `# irq:` 2 arch + `mut-msi-no-busy` KILLED `10,8 s`.
  - **`KT-419b`** (`ea55e8e`, T2 `84/84` `739 s` + **`L1-full 400k` `1234 s`** + **`mutants 38/38 KILLED`**, chốt `D2-275`): `IOSpace` + `Frame.{MapIo,UnmapIo}` + 4 chữ ký F6 + `IoTable 816 B` + **`VM_MAX_UNTYPEDS 4→6` (+496 B ⇒ `Machine = 181.424 B` `PARTS=32` `scalars=311` `padding=1`, dư `3.408 B` dưới `184.832 B`!)** + 6 móc revoke (`core_io.rs` 957, `single_revoke.rs` 1496) + `vifast-core 252/252 PASS`.

| Mã | Ưu tiên | Task | Phụ thuộc | Ngân sách | Tiêu chí xong (DoD) & Phán quyết `D2-269`..`D2-275` |
|---|---|---|---|---|---|
| **KT-419d** | P0 | **Driver Infra P2b (`READY` — T1 PASS `782 s` `@d4038de`, chờ vá F3 + `JOURNAL` + T2 gộp `15:00 JST` §6.1): `iommu_wire.rs` + Glue `plat-riscv64/src/iommu.rs` + Ca âm #2 `ktest-iommu 4/4`** | `KT-419b` | 3 h | **`READY` (T1 PASS `@d4038de`, chờ Lead vá F3 đo thật `iommu()==None → 18` + `JOURNAL/kt419d-*` + T2 gộp `15:00 JST`; F1/F2/F4 + `mut-iommu-no-fault` tách `KT-419g`, glue `a64`/`x64` gộp `KT-420f` `D2-275`)**: `iommu_wire.rs` (`946`, +15 ca `plat-common`) + `plat-rv/iommu.rs` (`1.328`) + `ktest-iommu 4/4`; chờ T2 PASS. |
| **KT-419f** | P0 | **Driver Infra P2c (`READY` — T1 PASS `897 s` `@3ad8e9a`, chờ bổ sung log F5 + T2 gộp `15:00 JST` §6.1): G5 4 chữ ký `check_abi.py` (`35→37`) + 2 mutant `mutants.toml` (`57→59`) + Miri** | `KT-419b` | 0,75 h | **`READY` (T1 PASS `@3ad8e9a`, chờ bổ sung log F5 + T2 gộp `15:00 JST`)**: G5 4 chữ ký IO (`check_abi --selftest 37/37` PASS) + `mut-io-attach-no-busy`/`mut-io-frame-free-gate` KILLED (`declarations 59`, `--lint 0 problems`) + Miri `io419b` (duyệt Lead nối `steps_nightly.sh`); chờ T2 PASS. |
| **KT-419g** | P0 | **Driver Infra P2d (W9-0a — MỞ `19:00 JST` ∥ `KT-420g` `0 %` CHỒNG TỆP `D2-275`): Vá 2 lỗi soundness `review-w8i` (F1 `unmap(size_bits)` + F2 `attach`/`detach` & 6 móc revoke HW) + F4 `compile_error!` + `mut-iommu-no-fault` (`59→60`)** | `KT-419d, KT-419f` | 2,5 h | **(PRE-APPROVED `D2-275`, 0 `spec/`, 0 `vifast-virtio`, 0 % chồng `KT-420g`!)**: (1) **F1**: `IommuOps::unmap(domain,iova,size_bits)` đủ `{12,21,30}` + rollback + `iommu.rs:1039` + `FakeIommu`; (2) **F2**: `IommuOps::{attach,detach}` + 6 móc teardown HW (`unmap→detach→bảng→PA`) + `iommu.rs::detach` xoá `state().attached` + test cross-owner/PA-reclaim + `ktest_iommu` TAP 2/4; (3) **F4 PA (b)**: `compile_error!` cấm `user`+`iommu` + sửa 3 doc; (4) `mut-iommu-no-fault` KILLED (`mutants.toml 59→60`); T2 PASS. |
| **KT-420e** | P0 | **Mở khoá W9 (W8j-3 — ĐANG CHẠY slot dev, cửa sổ `spec/` CUỐI CÙNG, giữ gọn `2,5 h` không nhồi `420g`!): `boot_abi 2→3` (ô `35..39`) + `Frame.GetAddress` + `rv` khe 5/6 (`ram_untyped` ≥ 2 MiB căn 2 MiB) + `v2/user/pcidrv/`** | `KT-419d, KT-419e, KT-419f, KT-420c, KT-420d` | 2,5 h | **(PRE-APPROVED `D2-271`..`D2-275`, ĐANG THI CÔNG slot dev)**: `boot_abi 2→3` ô `35..39` (app thường `0xFFFF` có ca âm); `Frame.GetAddress` (`4 errors`, mọi `Frame` có `RIGHT_READ`); `ram_untyped` khe 6 căn 2 MiB (`≥2 MiB` + `arena≥16 KiB`); `pci_probe.rs` (0 ảnh mới, 1 `pv_need`); `v2/user/pcidrv/` (`forbid(unsafe)`, 6 host test, Lead đăng ký lúc merge); T2 gộp `15:00 JST` PASS. |
| **KT-420g** | P0 | **W9-0b (MỞ `19:00 JST` ∥ `KT-419g` `0 %` CHỒNG TỆP `D2-275`, giải P0 `recon-w9-drivers`): Mint `DmaRegion::map_from_cap` an toàn + 4 volatile `DmaBuf` + `v2/user/virtio-u/` (`bus`/`pool`/`open`/`fake`) + Checker R5 `check-user-raw-bypass.py`** | `KT-420e` | 2,5 h | **(PRE-APPROVED `D2-275`, 0 `spec/`/`v2/kernel/`/`v2/test/boot/`, sau Lead prep commit 4 member + `Cargo.lock`)**: (1) `runtime/dma.rs`: **CẤM `from_frame(&page::Frame,va)`** (`Frame::new` nhận VA thô!) ⇒ **BẮT BUỘC `DmaRegion::map_from_cap(vspace,frame,va,bytes)`** gọi đồng thời `Frame.Map`+`Frame.GetAddress` rồi mới mint + 4 cặp volatile `DmaBuf` + tái xuất `vifast-rt`; (2) crate `v2/user/virtio-u/` (`#![no_std] #![forbid(unsafe_code)]`, 0 port `vifast-virtio`, `DeviceModel` host chung + ≥ 6 test + `riscv64gc`); (3) checker R5 `v2/tools/check-user-raw-bypass.py` (`--selftest`, Lead nối `steps_check.sh` lúc merge); T1 PASS. |
| **KT-420f** | P0 | **W9-0c (~`22:00 JST` ∥ W9 Đợt A `421`/`422`/`423` `0 %` CHỒNG TỆP `D2-274`/`D2-275`): Parity `aarch64`/`x86_64` — Cap ô `35..39` (MCFG/MAIR/BAR) + Glue IOMMU `plat-{a64,x64}/src/iommu.rs` & negative boot** | `KT-420e, KT-419g` | 2,5 h | **(PRE-APPROVED `D2-274`/`D2-275`, 0 `spec/`/`vifast-core`/`plat-riscv64`)**: `a64` ô `35..39` + MAIR e2e QEMU; `x64` ACPI MCFG runtime + ca âm `-M pc ⇒ 0xFFFF` fail-closed + `pci_mmio` BAR 12 MiB + PCD; `plat-{a64,x64}/src/iommu.rs` (dùng `iommu_wire.rs`, 0 dep `vifast-virtio`) + negative boot `run-{a64,x64}.sh` (`0` đổi `TAP_TESTS=50`); test `pcidrv` BAR đa kích thước; T2 PASS. |
| **KT-421** | P0 | **W9-1a (song song `420f`/`422`/`423`, 0 kernel/boot) — `netsrv` p1: Driver `virtio-net` U-mode trong `v2/user/netsrv/` (`forbid(unsafe)`, `D2-275`)** | `KT-420e, KT-420g, KT-406` | 2,5 h | **(PRE-APPROVED `D2-271`..`D2-275` R2, 0 `spec/`/`v2/kernel/`/`v2/test/boot/`/`Cargo.{toml,lock}`)**: `virtio-net` qua `vifast-virtio-u` + `pcidrv` (`0 unsafe`, poll + `IOVA=PA`, `IOSpace`/`IrqHandler` tuỳ chọn + ca âm `18`), `riscv64gc-unknown-none-elf` + `objdump` + R5 + host tests RX/TX trên `FakeBus`; T1 PASS. |
| **KT-421b** | P0 | **W9-1b (song song `422b`/`423c`, 0 kernel/boot) — `netsrv` p2: Ngăn xếp `vifast-net` + `socket.vidl` (`ping`/`ifconfig`) + `namesrv` (`ns_ep=28`) + host e2e** | `KT-421` | 2,5 h | **(PRE-APPROVED `D2-271`..`D2-275` R2/Q3, 0 `spec/`/`v2/kernel/`/`v2/test/boot/`/`.vidl` mới)**: DHCP/ARP/ICMP/UDP/DNS/TCP + `socket.vidl` + `vifast_idl::ns` (`ns_ep=28`, `0 unsafe`), `riscv64gc` + `objdump` + R5 + host e2e (QEMU ở `421c`); T1 PASS. |
| **KT-421c** | P0 | **W9-1c (TUẦN TỰ cutover #1) — Nối `netsrv` QEMU thật & xoá `virtio-net`/`tcp`/`net_svc` khỏi kernel (`stale=11→0`, `EP_NAMES 17→11`)** | `KT-421b, KT-419g` | 2,5 h | **(PRE-APPROVED `D2-271`..`D2-275` R2/R4)**: nối `netsrv` vào `build.rs` (`ram_untyped` `8 MiB` căn 2 MiB cho đội driver) + QEMU `ping`/`ifconfig`; xoá 8 tệp + 3 `dep_edges` + 6 `EP_NET*` (kèm bản sao U-mode, `17→11`); nhánh `stale=11`, sau merge **`dep_edges=0, driver_files=15, stale=0`**; ca âm `B1.1-DRIVER`; T2 PASS. |
| **KT-422** | P0 | **W9-2a (song song `420f`/`421`/`423`, 0 kernel/boot) — `blksrv`: Driver `virtio-blk` U-mode (`blk.vidl`) trong `v2/user/blksrv/` (`forbid(unsafe)`, `D2-275`)** | `KT-420e, KT-420g` | 2,5 h | **(PRE-APPROVED `D2-271`..`D2-275` R2, 0 `spec/`/`v2/kernel/`/`v2/test/boot/`/`Cargo.{toml,lock}`)**: `virtio-blk` qua `vifast-virtio-u` + `pcidrv` (`0 unsafe`, poll + `IOVA=PA`, `IOSpace`/`IrqHandler` tuỳ chọn + ca âm `18`), `blk.vidl` + `riscv64gc` + `objdump` + R5 + host tests trên `FakeBus`; T1 PASS. |
| **KT-422b** | P0 | **W9-2b (song song `421b`/`423c`, 0 kernel/boot) — `fssrv` (`vifast-fs`/`vfs` qua `blk.vidl` → `fs.vidl`) + `vifast_rt::exec::exec(path)`** | `KT-422, KT-420c` | 2,5 h | **(PRE-APPROVED `D2-271`..`D2-275` R2, 0 `spec/`/`v2/kernel/`/`v2/test/boot/`/3 tệp Lead)**: `v2/user/fssrv/` (`0 unsafe`, đủ lệnh FS + persist) + `namesrv` (`ns_ep=28`) + `rt::exec::exec(path)` + `riscv64gc` + `objdump` + host e2e; T1 PASS. |
| **KT-422c** | P0 | **W9-2c (TUẦN TỰ cutover #2) — Nối `blksrv`+`fssrv` QEMU thật & xoá `virtio-blk`/`proc_fs` khỏi kernel (`stale=5→0`, `EP_NAMES 11→10`)** | `KT-421c, KT-422b` | 2,5 h | **(PRE-APPROVED `D2-271`/`D2-274` R2/R4)**: nối `blksrv`+`fssrv` vào `build.rs` + QEMU `ls`/`cat`/`write`/`exec(path)` + persist; xoá 5 tệp + `proc_fs.rs` + gỡ `vifast-fs`/`vfs` + xoá `EP_FS` (kèm bản sao U-mode, `11→10`); nhánh `stale=5`, sau merge **`driver_files=10, stale=0`**; T2 PASS. Sau merge, Lead prep `kernel_service_files=[]`. |
| **KT-423** | P1 | **W9-3a (song song `420f`/`421`/`422`, 0 kernel/boot) — `gpusrv`: Driver `virtio-gpu` U-mode trong `v2/user/gpusrv/` (`forbid(unsafe)`, `flush_rect` + 6 lệnh 2D, `D2-275`)** | `KT-420e, KT-420g` | 2,5 h | **(PRE-APPROVED `D2-271`..`D2-275` R2/Q3/Q5, 0 `spec/`/`v2/kernel/`/`v2/test/boot/`/`Cargo.{toml,lock}`)**: `virtio-gpu` qua `vifast-virtio-u` + `Retype(Frame,21)` 2 MiB (`0 unsafe`, poll + `IOVA=PA` + ca âm `18`), host tests hình học `flush_rect` + 6 lệnh 2D trên `FakeBus` (PPM `gpu.sh` + `term.vidl`/`namesrv` thuộc `KT-423f`!) + `riscv64gc` + `objdump` + R5; T1 PASS. |
| **KT-423c** | P1 | **W9-3b (song song `421b`/`422b`, 0 kernel/boot) — `inputsrv`: Driver `virtio-input` U-mode trong `v2/user/inputsrv/` (`forbid(unsafe)`)** | `KT-420e, KT-420g` | 2 h | **(PRE-APPROVED `D2-271`..`D2-275` R2, 0 `spec/`/`v2/kernel/`/`v2/test/boot/`/3 tệp Lead)**: `virtio-input` qua `vifast-virtio-u` (`0 unsafe`, poll + ca âm `18`) + `riscv64gc` + `objdump` + R5 + host tests sự kiện (QEMU ở `423f`); T1 PASS. |
| **KT-423d** | P1 | **W9-3c (độc quyền `entropy.rs`, 0 boot) — `rngsrv` (`virtio-rng` U-mode `forbid(unsafe)`) + tối giản `EntropyPool` HAL kernel (`D2-274` R3)** | `KT-420e, KT-420g` | 2 h | **(PRE-APPROVED `D2-271`..`D2-275` R3, 0 `spec/`/`kbin-*/build.rs`/`v2/test/boot/`/3 tệp Lead)**: `v2/user/rngsrv/` (`0 unsafe`) + dọn 2 doc-comment `vifast_virtio` trong `vifast-core/src/entropy.rs` (`vifast-core/Cargo.toml` đã sạch) & giữ HAL jitter/RDRAND/DTB; cấm `423f` sửa `vifast-core`; T1 PASS. |
| **KT-423i** | P1 | **W9-3d-prep (`D2-274` R1 PA (a), trước `KT-423f`) — Dời `conchan.rs` (125 LOC) + trích `pci_wire.rs` (~180 LOC) sang `vifast-plat-common`** | `KT-422c` | 2,5 h | **(PRE-APPROVED `D2-274` R1, 0 `spec/`/`vifast-core`)**: dời `conchan.rs` + 7 điểm gọi UART console và trích `pci_wire.rs` + đường boot/IOMMU `plat-*/src/pci.rs` khỏi `vifast-virtio` ⇒ mở đường `KT-423f` đạt `grep "vifast-virtio" v2/kernel/*/Cargo.toml = 0` trong ≤ 2,5 h; T2 PASS. |
| **KT-423f** | P1 | **W9-3d (TUẦN TỰ cutover #3) — Nối `gpu`/`input`/`rng` QEMU thật (`term.vidl`/PPM `gpu.sh`) & xoá `virtio_{gpu,input,console}` + 0 `vifast-virtio` khỏi kernel (`driver_files=0`, `kernel_service_files=2`!)** | `KT-422c, KT-423, KT-423c, KT-423d, KT-423i` | 2,5 h | **(PRE-APPROVED `D2-271`..`D2-275` R1/R2/R3, cấm sửa `vifast-core/**`)**: nối `gpusrv` (`term.vidl`+`namesrv`)/`inputsrv`/`rngsrv` QEMU thật (`gpu.sh`+`gpu_ppm.py`); xoá 8 tệp cuối (`stale=8`), gỡ sạch `vifast-virtio` khỏi cả 6 `v2/kernel/*/Cargo.toml` (**0 dòng**!); sau merge **`dep_edges=0, driver_files=0, kernel_service_files=2, stale=0`**; ca âm `B1.1-DRIVER`; T2 PASS. |
| **KT-423b** | P1 | **W9b-1 (song song, 0 kernel/boot) — `nvmesrv` p1: Lõi giao thức NVMe + MSI-X thuần (`v2/user/nvmesrv/`, `forbid(unsafe)`)** | `KT-420e, KT-420g` | 2,5 h | **(PRE-APPROVED `D2-271`..`D2-275` R2)**: Admin/IO SQ+CQ, `Identify`, `CreateIOCQ/SQ`, `Read/Write` PRP + MSI-X + `riscv64gc` + `objdump` + R5 + host tests (`0 unsafe`); **`git diff -- v2/kernel/ v2/test/boot/` = 0 dòng**; T1 PASS. |
| **KT-423g** | P1 | **W9b-2 (0 DÒNG `v2/kernel/` THẬT QUA `exec(path)`!) — `nvmesrv` p2: Driver chạy thật trên QEMU `-device nvme` (`pcidrv`/`MmioRegion`/`DmaBuf`, poll + `IOVA=PA` + ca âm `18`)** | `KT-423b, KT-422c, KT-419d, KT-419g` | 2,5 h | **(PRE-APPROVED `D2-271`..`D2-275` R2/Q5)**: đóng gói `nvmesrv.elf` lên ảnh đĩa (`v2/test/boot/`) & nạp từ User Space qua `exec(path)`/`Tcb.Exec` trên QEMU `-device nvme` (poll + `IOVA=PA` + ca âm `Attach`/`MapIo` trả `18`, `# nvme:` TAP); **`git diff -- v2/kernel/` = 0 dòng (kể cả `build.rs`!)**, `0 unsafe`, R5 PASS; T1 PASS. |
| **KT-423h** | P1 | **W9b-3 (0 DÒNG `v2/kernel/` THẬT!) — `nvmesrv` p3: Nối `blk.vidl` + `namesrv` + `fssrv` trên NVMe & Chứng nhận cuối Kiến trúc 5 tầng** | `KT-423f, KT-423g` | 2 h | **(PRE-APPROVED `D2-271`/`D2-274`)**: `fssrv` đọc/ghi bền trên NVMe QEMU (nạp qua `exec(path)`); **tổng cả 3 task `KT-423b/g/h`: 0 dòng `v2/kernel/`**, `0 unsafe`, giữ cứng `dep_edges=0, driver_files=0, kernel_service_files=2, stale=0`; T2 PASS. |
| **KT-424b** | P1 | **W10a (SONG SONG `KT-424c` `0 %` chồng tệp `D2-274` R5) — `ViShell` (`v2/user/vishell/`, `forbid(unsafe)`) trên `vifast-rt` + `.vidl` + `exec(path)` + ViScript** | `KT-422c` | 3 h | **(PRE-APPROVED `D2-274` R5, 0 `spec/`/`vifast-core`)**: shell tương tác + chạy kịch bản ViScript gọn trên `vifast-rt` + `.vidl` + `viscript-vifast.sh` (0 CI) + host tests + `objdump` 0 đặc quyền; T1 PASS. |
| **KT-424c** | P1 | **W10b (SONG SONG `KT-424b` `0 %` chồng tệp `D2-274` R5) — PoC Rust `std` PAL `U1b` (`v2/user/u1b-std/`: `write`/`clock`/`alloc`/`fs`/`thread`)** | `KT-422c` | 2,5 h | **(PRE-APPROVED `D2-274` R5, 0 `spec/`/`vifast-core`)**: lớp PAL `sys::pal::vifast` trên `WaitAddr`/`ClockRead`/`PageSource`/`fs.vidl` + nhị phân PoC + `objdump` 0 đặc quyền + host tests; T1 PASS. |
| **KT-424** | P1 | **W10c (CHỐT ĐẠI TU `D2-274`/`D2-275` R4/R5) — Dọn sạch `EP_*` legacy sang `namesrv` + Tinh gọn `plat-*` & Kiểm toán Kiến trúc Chốt chặng (không soak)** | `KT-414, KT-414b, KT-417c, KT-408f, KT-408g, KT-418d, KT-419g, KT-420f, KT-421c, KT-422c, KT-423f, KT-423h, KT-424b, KT-424c` | 2,5 h | **(PRE-APPROVED `D2-259`..`D2-275`)**: sunset nốt `EP_*` (`proc_abi.rs` + `check-boot-abi.py` + bản sao U-mode) → `namesrv`; tích hợp `vishell`+`u1b-std`; Kiểm toán kiến trúc sạch (KHÔNG soak): T2 PASS (`HARDENING_REQUIRE_FULL=1` SMEP+SMAP 50/50) + `L1-medium` 40k (2 Store) + Miri + `mutants --all` (100 % KILLED) + `vifast-bench --bkl` + đủ **5 bất biến máy** (`driver_files=0`, `kernel_service_files=2`, `0` `vifast-virtio` trong `v2/kernel/*/Cargo.toml`, `0` `[limits.plat]`, `0` `core_foreign`/`static mut MACHINE`/`aobj::machine()`). |

---

## 5. Đường mở rộng dài hạn sau `KT-424` (khi kiến trúc đã vững tuyệt đối)

Nhờ kiến trúc 5 tầng sạch 100 % sau `KT-424`, mọi mở rộng về sau đều là plug-in hoặc server User Space — **không bao giờ phải refactor lõi hay phá vỡ ABI lần nữa**:
1. **Ưu tiên #1 hậu `KT-424` — Hiệu năng, Đa cụm & Lập lịch General toàn diện (`S3` / `F1`, ĐÃ KÍCH HOẠT NGƯỠNG bởi `KT-415`)**: `bench-bkl` (`v2/agent/JOURNAL/kt415-smp-tier2.md`) đã đo tranh chấp Big Kernel Lock bão hoà **39,6 % ở 2 hart và 92,7–93,5 % ở 4 hart** — vượt xa ngưỡng 10 %. Ngay sau khi `KT-424` chốt nền 0 driver trong kernel: (i) tách khoá theo `PerHartState` (đã cách ly sẵn từ `KT-405`), (ii) tham số hoá `HartSched::next` theo `KernelStore` (đóng nợ `store.rs:373-380` để chế độ `General` lập lịch đầy đủ mọi TCB `ObjId > 256` tới `GENERAL_MAX_OBJECTS = 1024`), (iii) nối `HartTier2` (`KT-415`) vào đường IPI nóng 3 arch, mở rộng đa cụm L3/NUMA (`Machine<UntypedStore>` theo cụm — khả thi nhờ bảng VM nằm hoàn toàn trong `KernelStore`, 0 global `static` theo `D2-262`/`D2-265`), và (iv) thêm `ipc_fastpath` `F1`.
2. **Phần cứng vật lý thật (`HW1`)**: nối bước nhảy `e_entry` UEFI (`KT-414`/`414b`), cài backend IOMMU vật lý Intel VT-d (`x86_64`) & ARM SMMUv3 (`aarch64`) sau trait `IommuOps` (`KT-419b`), bật `CR4.PCIDE` + `INVPCID` theo PCID trên CPU hỗ trợ thật (`KT-413b`), thay hàm trộn `EntropyPool` bằng ChaCha20 mật mã (`KT-418b`), boot `ViFastOs-General` qua USB UEFI (NVMe + xHCI USB + GOP) và `ViFastOs-Mission` (`StaticStore` + TMR-ready) cho nhúng an toàn cao.
3. **Ảo hóa (`VCpu` `H1..H2`) & Desktop (`G1..G5`)**: mở `VCpu` + `VSpace` khách (Linux guest), Compositor U-mode, `ViTerm`, bộ gõ `ViFastKey`, và âm thanh thời gian thực — và chỉ khi mọi thứ thật sự ổn định mới bàn tới kế hoạch đóng gói/phát hành.

