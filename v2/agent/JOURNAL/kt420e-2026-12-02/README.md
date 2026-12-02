# `KT-420e` (W8j-3) — `boot_abi 3` + `Frame.GetAddress` + cap ô 35..39 + `pcidrv` — 2026-12-02

Nhánh `task/kt420e` (slot 2) từ `d4038ded`; **T1 PASS 784 s** (15:43:05–15:56:11 JST) sau **4 lượt đỏ**;
merge `1f695d97`, Lead đăng ký `vifast-pcidrv` (`ecb10ffb`).

## Nội dung
- **`spec/abi.toml`**: `boot_abi 2→3`; `[boot_caps.self]` **8×u16 = 16 B** align 2 — `self_tcb=10`, `self_cspace=20`,
  `ns_ep=28`, `self_vspace=35`, `ram_untyped=36`, `irq_ctrl=37`, `pci_ecam=38`, `pci_mmio=39` (offset 0,2,4,…,14);
  `gen.py` tripwire `boot_abi != 3 ⇒ die`; `Frame.GetAddress` gỡ `unsupported`/`install_at`, `errors` 4
  (`InvalidCapability/WrongObjectType/InsufficientRights/NotSupported`); regen `generated.rs` + `docs/abi.md`;
  `check_abi` selftest **40/40**, `check-boot-abi` selftest **27/27**.
- **Core**: `invoke_vm::get_address` — kiểm `RIGHT_READ` (**3**), `frame_pa` → `vm_abi_code` (`RangeError`/`IllegalOperation`
  ⇒ **18**), trả `(0, pa)`; 6 host test `kt420e_tests` (untyped→PA, boot frame→PA, thiếu quyền, cap chết, sai loại,
  lỗi nội bộ ⇒ 18); `Machine`/`VmObjMeta` **không phình**.
- **`proc_pci.rs`** (182 dòng): cspace riêng 64 ô cho probe — `self_vspace` (`put_cap`), `ram_untyped` **khe 6**
  (`add_vm_untyped(0x8110_0000, 64 KiB, 0xC200_0000)`), `irq_ctrl` (`add_kernel_object`), `pci_ecam`
  (`add_boot_frame(0x3000_0000, 21)`, 2 MiB), `pci_mmio` **khe 5** (`add_vm_untyped(0x8111_0000, 4 KiB, 0x4000_0000)`);
  app thường ô `36..39` = `SlotEmpty` (`shell_slots_empty=4 shell_fail_closed=1`); `a64`/`x64` giữ `0xFFFF` → **`KT-420f`**.
- **`v2/user/pcidrv/`** (`#![forbid(unsafe_code)]`): `Ecam`/`EcamCfg` trên `MmioRegion`, `Bdf`/`Match::NVME`/`SCAN`,
  `find`/`bar_of`/`claim` (Retype 2 MiB → `GetAddress` → `Map device RW U`), `attach` (`IOSpace`), `line` (`GetMsi`),
  `BootCaps::require_*`, `DriverError`; **7 host test** (8 với `--features mmio` + `--cfg rt_alloc`).
- **`pci_probe.rs`** trên ảnh sản phẩm `rv`, **1 `pv_need`**: `# product pci: ecam=0x30000000 mmio=0x40000000
  ram_untyped=1 pci_mmio=1 irq_ctrl=1 self_vspace=1 shell_slots_empty=4 shell_fail_closed=1`;
  `# pci: found=0 ecam=0x30000000 map=ok`; `# product pci: probe_turns=2 probe_stop=blocked exit_code=0`;
  `pci_probe.elf` **3762 lệnh, 0 lệnh đặc quyền**; `data+bss=109840 ≤ 262144`.
- **Bổ sung cho W9** (`D2-275` yêu cầu `KT-420g` làm `map_from_cap`, nhưng mint `from_frame` đã vào `420e` theo scope
  Lead gửi giữa task): `DmaRegion::from_frame(&Frame, va)` (đòi `va == frame.base()`, căn 4 KiB, bytes ∈ {4K,2M,1G},
  không tràn; `!Copy`/`!Clone`) + `DmaBuf::{read_u8_at,read_u16_at,write_u16_at,write_u32_at}` (biên + căn + tràn rồi mới
  gọi volatile trong `dma.rs`); `vifast-urt` **54 test**; **`KT-420g` vẫn phải làm `map_from_cap`** (chống giả mạo `Frame::new`).

## 4 lượt T1 đỏ — lỗi thật, không flake
| # | Lỗi | Vá |
|---|---|---|
| 1 | `validator-fixtures`: fixture `riscv64_good_log()` thiếu dòng `# pci:` mà `pv_need` mới đòi | thêm dòng vào fixture (log tốt viết tay) |
| 2 | `clippy::question_mark` ở `runtime/dma.rs:132` | viết lại |
| 3 | `?` trong `const fn` ⇒ `E0658` | quay lại `if` + `#[allow(clippy::question_mark)]` kèm lý do |
| 4 | `E0432: unresolved import crate::page` khi `rustc --test dma.rs` độc lập | gate `from_frame` + 2 test bằng `cfg(rt_alloc)` |

## Ghi chú bằng chứng (trung thực)
- Log QEMU ảnh sản phẩm của lượt agent (73 check) **không còn trong `/tmp`** khi Lead ghi journal; số liệu lấy từ
  báo cáo agent + `pv_need` fixture. T2 (`t2-main-420e.log`) chạy lại toàn bộ bước tĩnh; **product boot thật** sẽ
  được chạy lại trong đợt `nightly`/`repro-check` Cao điểm 2 (ghi bổ sung khi có).
- `DmaRegion::from_frame` là **mint tạm** cho W9; `D2-275` chốt `KT-420g` thay bằng `map_from_cap` (tự gọi `Frame.Map`
  + `Frame.GetAddress`) để driver `forbid(unsafe)` không thể giả mạo `Frame::new(VA thô)`.

## T2 @`215a5909` — **PASS `84/84 failed=0`** (16:12:58 JST, 813 s)
`./v2/bin/v2 gate --fast` trên cây gộp `419f + 419d + F3 + 420e` + Lead đăng ký `pcidrv`; log
`t2-main-215a5909.log`. Đây là T2 đầu tiên phủ `boot_abi 3`/`pcidrv`/`DmaRegion` và toàn bộ W8i.
