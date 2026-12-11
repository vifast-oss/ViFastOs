# KT-694 — `init_for_at`/`bar_assign_base` nhận `BarKind` (nợ audit P2-9 mục 11)

Nhánh `task/kt694-barkind`, worktree `/private/tmp/vifast-wt/2`, base `86f51395` (HEAD giữ nguyên,
**chưa commit** — staged `git add -A`).

## 0. Vấn đề (audit P2-9 mục 11, ghi nợ từ KT-691)

`pci::init_for_at(kind, base)` ghi PA vào một `AtomicU64` rồi `assign_at_base` trả **nguyên** PA
đó cho **mọi** `BarKind`. Hệ quả:

- BAR `Memory64` (virtio hiện đại) mà caller đưa PA cửa sổ 32-bit ⇒ `discover` chọn cửa sổ MMIO64
  rồi từ chối `assign-outside` (PA 32-bit không nằm trong cửa sổ 64) — API **không** có cách nào
  biểu đạt "PA cho BAR64".
- BAR `Memory32` mà caller đưa PA cửa sổ 64-bit ⇒ `discover` chọn cửa sổ 32-bit rồi cũng
  `assign-outside`.
- `bar_assign_base(kind)` (chữ ký cũ) **mù** loại BAR: luôn tính leaf trên cửa sổ MMIO32.

Caller hiện tại (`proc_input::open_at`, `proc_gpu::open`, `proc_rng::open`) đều truyền
`runtime_bar_base(kind)` = PA **cửa sổ 64-bit**, nên trên QEMU `virt` (BAR64, cửa sổ 16 GiB) chúng
tình cờ đúng; không caller nào chứng minh được đường BAR32.

## 1. API (nhỏ nhất, giữ chữ ký cũ)

`kernel/vifast-plat-common/src/pci_wire.rs` (thuần, host-testable):

- `AssignAt { mmio32, mmio64 }` + `AssignAt::both(pa)` — **hai** PA ứng viên cho một lần gán tại
  chỗ; `0` ⇔ không có PA cho cửa sổ ấy.
- `select_assign_at(bar_kind, at, window64_ok) -> Option<u64>`: `Memory32` → `mmio32`;
  `Memory64` → `mmio64` **chỉ khi** `window64_ok`; `Io`/cửa sổ vắng → `None`.
- `relocate_to_window64(pa, window32, window64_base) -> u64`: PA nằm trong cửa sổ 32-bit được dời
  **cùng offset** sang cửa sổ 64-bit (dùng cho chữ ký cũ `init_for_at(kind, base)`); PA ngoài cửa
  sổ 32 giữ nguyên.

`kernel/vifast-plat-riscv64/src/pci.rs`:

- `pub fn bar_assign_base_kind(kind, bar_kind) -> u64` — **một nguồn** cho PA theo loại BAR:
  `Memory32` → leaf cửa sổ MMIO32 runtime; `Memory64` → leaf cửa sổ MMIO64 runtime **chỉ khi**
  `platcfg::pci_mmio64_window_ok()`, vắng ⇒ `0` (fail-closed có tên ở `discover`); `Io` ⇒ `0`.
- `bar_assign_base(kind)` **giữ chữ ký cũ**, nay là wrapper `bar_assign_base_kind(kind,
  BarKind::Memory32)` — đúng hành vi cũ (cửa sổ 32-bit).
- `assign_base_default` (dùng bởi `policy().assign.base` và `runtime_bar_base`) nay gọi
  `bar_assign_base_kind` — hết bản sao logic; kết quả không đổi (BAR64 → `pci_mmio64_base()`).
- `init_for_at(kind, base)` **giữ chữ ký cũ**: `mmio32 = base`, `mmio64 = relocate_to_window64(base,
  (pci_mmio_base, pci_mmio_bytes), pci_mmio64_window_base())` ⇒ BAR64 nhận PA **cửa sổ 64** cùng
  leaf, không nhận PA 32-bit.
- `init_for_at_bars(kind, at: AssignAt)` — API mới cho caller có sẵn **cả hai** PA.
- `assign_at_base` đọc **hai** static (`ASSIGN_AT_32`, `ASSIGN_AT_64`) rồi `select_assign_at(…,
  platcfg::pci_mmio64_window_ok())`; `None` ⇒ `0` ⇒ `discover` fail-closed.

Caller `proc_input.rs`/`proc_gpu.rs`/`proc_rng.rs` **không sửa** (vẫn `runtime_bar_base`), nên hành
vi QEMU `virt` không đổi; PA nhãn của arena `pci_mmio` vẫn khớp BAR đã gán.

## 2. Hành vi BAR64/BAR32 + fail-closed

| Trường hợp | PA dùng | Kết quả nếu sai |
|---|---|---|
| BAR64, cửa sổ 64 khả dụng, `AssignAt.mmio64` trong cửa sổ | `mmio64` (leaf 64-bit) | `assign-outside` |
| BAR64, cửa sổ 64 **vắng** (`pci_mmio64_window_ok() == false`) | `0` | `assign64-nowindow` (có tên, **không** ghi BAR) |
| BAR64, `init_for_at` chữ ký cũ với PA cửa sổ 32 | PA dời sang cửa sổ 64 cùng offset | — |
| BAR32 | `mmio32` (hành vi cũ) | `assign-outside` |
| BAR I/O | `0` | `assign-io` (kiểm trước khi dùng PA) |

Không nhánh nào gán PA ngoài cửa sổ: `discover` kiểm `assigned..assigned+size` nằm trọn cửa sổ đã
chọn và tràn bằng `checked_add`.

## 3. Test host thêm (`kernel/vifast-plat-common/tests/pci_mmio64_window.rs`)

Thêm 5 ca (22 → 27 trong binary này):

- `kt694_bar64_nhan_pa_cua_so_64_khong_nhan_pa_32` — `discover` thật (FakeBus) với BAR64: PA gán
  == `mmio64` (leaf 3 cửa sổ 64), **không** PA 32-bit.
- `kt694_bar32_giu_pa_cu_khi_cua_so_64_kha_dung` — BAR32 + cửa sổ 64 khả dụng vẫn gán `mmio32`
  (hồi quy hành vi cũ, không từ chối oan).
- `kt694_bar64_cua_so_vang_fail_closed_co_ten` — cửa sổ 64 vắng ⇒ `discover` trả stage
  `assign64-nowindow`; BAR4 không bị ghi.
- `kt694_select_assign_at_theo_loai_bar` — tầng chọn PA: BAR32 với/không cửa sổ 64,
  BAR64 với/không cửa sổ 64, `Io`, `AssignAt::both`.
- `kt694_relocate_pa_32_sang_cua_so_64` — dời PA 32-bit sang cùng offset cửa sổ 64; PA đã ở cửa sổ
  64 giữ nguyên; PA ngoài hai cửa sổ giữ nguyên; cửa sổ 32 rỗng ⇒ không dời.

`cargo test -p vifast-plat-riscv64` **không** chạy được trên host (crate bare-metal): 33 lỗi biên
dịch asm RISC-V/Mach-O (`invalid Mach-O section specifier`, `invalid register a7`) ⇒ logic thuần
được đặt ở `vifast-plat-common` và test ở đó (đúng brief mục 3).

## 4. Lệnh + kết quả

| Lệnh (cwd `kernel/` trừ khi ghi khác) | Kết quả |
|---|---|
| `cargo test -p vifast-plat-common` | **rc 0** — 11 binary, **151 passed / 0 failed** (+1 doc-test ignored) |
| `cargo test -p vifast-plat-common --test pci_mmio64_window` | **rc 0** — 27 passed / 0 failed |
| `cargo test -p vifast-plat-riscv64` | **rc 101** — 33 lỗi biên dịch asm bare-metal trên host (không host-testable) |
| `cargo check -p vifast-kbin-riscv64 --target riscv64gc-unknown-none-elf --features product-general` | **rc 0** (31 s) |
| `… --features product-input` | **rc 0** |
| `… --features product-gpu` | **rc 0** |
| `… --features product-gpu-input` | **rc 0** |
| `… --features product-rng` | **rc 0** |
| `cargo check -p vifast-plat-riscv64 --target riscv64gc-unknown-none-elf --features net` | **rc 0** |
| `cargo clippy -p vifast-plat-riscv64 --target riscv64gc-unknown-none-elf --lib --features fs,net -- -D warnings` | **rc 0** |
| `cargo clippy -p vifast-plat-common --lib --tests -- -D warnings` | **rc 0** |
| `cargo fmt --all --check` (kernel) | **rc 0** |

## 5. QEMU (log trong `agent/JOURNAL/kt694-*.log`)

| Runner | Kết quả |
|---|---|
| `bash test/boot/product-riscv64.sh` | **76 check, 0 fail**; `REV-GATE: REFUSE reason=dirty image_dirty=1` ⇒ **rc 3** (TỪ CHỐI ĐO, cây staged chưa commit — đúng tiền lệ KT-454/KT-473b; Lead chạy lại sau commit để ACCEPT) |
| `bash test/boot/input.sh` | **rc 0** — `ok 1`; BAR input `bar_pa=0x400600000` (leaf 3 cửa sổ 64), phím thật `# input: key a …` |
| `bash test/boot/gpu.sh` | **rc 0** — `ok 1..3` (4 vùng màu, terminal glyph, ảnh gộp); `bar_pa=0x400800000` (leaf 4), input gộp `bar_pa=0x400600000` (leaf 3) |
| `bash test/boot/rng.sh` | **rc 0** — `ok 1`; `bar_pa=0x400a00000` (leaf 5), entropy thật |

Bằng chứng "không đổi hành vi QEMU virt": log product có
`# pci: mmio64=0x400000000 source=dtb size=0x400000000 bar=0x400400000 kind=mem64 status=assigned`
và `bar=0x400000000` — đúng PA cửa sổ 64 như trước KT-694; `# bootinfo: pci_mmio64=0x400000000
source=dtb` không đổi.

## 6. Nợ chuyển tiếp

- `init_for_at(kind, base)` vẫn là API "một PA" cho caller cũ: nếu caller truyền PA cửa sổ 32-bit
  cho thiết bị BAR64 thì BAR được gán ở PA **dời** sang cửa sổ 64, trong khi PA nhãn arena caller
  tự cấp có thể vẫn là PA 32-bit ⇒ lệch nhãn. API `init_for_at_bars` là đường đúng cho rig mới;
  rig hiện tại đã truyền PA cửa sổ 64 nên không lệch.
- Rig `product-input`/`product-gpu`/`product-rng` vẫn giả định BAR64 (PA nhãn = leaf cửa sổ 64);
  hỗ trợ thiết bị BAR32 thật cần sửa cả nhãn arena ở `proc_*.rs` — ngoài phạm vi KT-694.
- Clippy plat có feature `iommu` vẫn đỏ 4 lỗi **có từ trước** (audit P2-2) — không thuộc task này.
