# KT-691 — siết cửa sổ MMIO64 (nợ audit P2-9 sau KT-682)

Nhánh `task/kt691-mmio64-hardening` @ `671d47fe`, worktree slot 3 (`/private/tmp/vifast-wt/3`);
`CARGO_TARGET_DIR=/Users/mps/dvchd/ViFastOs/target-task/slot-3`. Host-only: **không QEMU**,
không commit (staged `git add -A`, Lead commit). Báo cáo ngắn:
[`../reports/KT-691-mmio64-hardening.md`](../reports/KT-691-mmio64-hardening.md).

## 0. Vấn đề (audit `/tmp/audit-kt680-683.md`, P2-9)

- `validate_mmio64_window` (plat-common) chỉ kiểm hình học (tràn / cỡ 0 / căn 2 MiB / chồng RAM /
  chồng MMIO32) và **không biết leaf** ⇒ cửa sổ DTB 4 KiB hoặc 4 MiB vẫn "hợp lệ" dù ảnh cần 6
  leaf.
- `mmu::map_mmio` tự tính `leaves64` (bản sao công thức thứ hai) rồi `panic!` nếu leaf vượt cửa
  sổ ⇒ DTB lạ (cửa sổ nhỏ/lệch) làm **panic toàn boot**, dù không có BAR64 nào cần dùng; trái
  tinh thần "fail-closed có tên, không map một phần" của chính KT-682.

## 1. `plat-common`: API mới **không** biết hằng riscv

`kernel/vifast-plat-common/src/pci_ranges.rs`:

- **`validate_mmio64_window_sized(base, size, ram, mmio32, leaf_bytes, min_leaves)`** (dòng 201).
  Thứ tự kiểm: `Zero` → `Overflow` (`checked_add`) → căn theo `leaf_bytes` (`leaf_bytes == 0` ⇒
  căn 2 MiB như KT-682) → `size < min_leaves × leaf_bytes` = `TooSmall` → `size % leaf_bytes != 0`
  = `SizeUnaligned` → `OverlapsRam` → `OverlapsMmio32`.
- `Mmio64WindowError` thêm `TooSmall` (dòng 152) / `SizeUnaligned` (155); `name()` (169–170) =
  `mmio64-too-small` / `mmio64-size-unaligned` — mã chữ ổn định, in ở dòng evidence.
- `validate_mmio64_window` cũ **giữ nguyên chữ ký**, delegate `_sized(…, 0, 0)` (dòng 182) ⇒ hành
  vi KT-682 y nguyên; test cũ không phải sửa.
- Re-export ở `bootinfo.rs:36`; doc `lib.rs:75-79` thêm dòng KT-691.

Thiết kế chốt: hằng leaf là **của arch**, caller truyền vào — `plat-common` chỉ so số, không có
`2 << 20` ngầm định nào mới (hằng 2 MiB cũ chỉ còn ở nhánh tương thích `leaf_bytes == 0`).

## 2. riscv64: **một nguồn** số leaf + validator siết

- `kernel/vifast-plat-riscv64/src/pci.rs:122` **`mmio64_min_leaves()`** — chuyển nguyên công
  thức cũ trong `mmu.rs`: `iommu ⇒ max(PCI_DRIVER_LEAVES, 2)`; `net ⇒ max(…, bar_leaf_index(Rng)+1
  = 6)`; còn lại = `PCI_DRIVER_LEAVES`. Không đổi ngữ nghĩa, chỉ hết bản sao thứ hai.
- `kernel/vifast-plat-riscv64/src/platcfg.rs`:
  - `MMIO64_LEAF_BYTES` (304) = `pci::PCI_MAP_LEAF_BYTES` khi ảnh có module PCI, 2 MiB khi ảnh
    không PCI (306) — không kéo module PCI vào ảnh không dùng.
  - `mmio64_min_leaves()` (312/316) gọi `pci::mmio64_min_leaves()`; ảnh không PCI ⇒ 1.
  - **`pci_mmio64_window_ok()` = `pci_mmio64_block_reason().is_empty()`** (325): bỏ bản sao logic
    (trước đây `window_ok` và `block_reason` gọi validator hai lần, dễ lệch nhau).
  - `pci_mmio64_block_reason()` (332) gọi `validate_mmio64_window_sized` với leaf + số leaf của
    arch; `source=const` vẫn trả `mmio64-source-const` như cũ.

Hệ quả ngưỡng (tính từ mã, không đoán): ảnh `fs` ≥ 1 leaf (2 MiB); ảnh `iommu` ≥ 2 leaf (4 MiB);
ảnh `net` ≥ 6 leaf (12 MiB); mọi cửa sổ phải là **bội** 2 MiB. DTB QEMU virt
`pci_mmio64=0x4_0000_0000 size=0x4_0000_0000` (16 GiB) vượt mọi ngưỡng ⇒ **không đổi quyết định**
trên đường chạy thật (có ca host chứng minh ở §4).

## 3. `mmu::map_mmio`: panic → fail-closed **có tên**

`kernel/vifast-plat-riscv64/src/mmu.rs:552-590`. Bỏ **6** chỗ dừng cũ (5 `panic!` + 1 `expect`):

| Cũ | Nay |
|---|---|
| `panic!("mmu: mmio64 runtime khong map duoc: {reason}")` | `# mmu: mmio64 skip reason=<reason>` |
| `panic!("mmu: mmio64 overflow")` | `reason=mmio64-overflow` (validator) |
| `expect("mmu: mmio64 leaf off overflow")` | không còn phép nhân lúc map |
| 2× `panic!("mmu: mmio64 leaf overflow")` | `leaves_fit` kiểm trước |
| `panic!("mmu: mmio64 leaf ngoai cua so")` | `reason=mmio64-too-small` (validator) |

Cấu trúc mới:

1. `leaves64 = pci::mmio64_min_leaves()` (552).
2. `reason = platcfg::pci_mmio64_block_reason()` (560); `leaves_fit = leaves64 × 2 MiB ≤ size ∧
   base + need không tràn` (565) — kiểm **trước khi map leaf nào** ⇒ không bao giờ map một phần.
3. `reason.is_empty() && leaves_fit` ⇒ map đủ `leaves64` leaf 2 MiB `PteFlags::device_rw()`.
4. Ngược lại: **một** dòng `# mmu: mmio64 skip reason=<tên>` qua
   `PlatformWriter(Riscv64Virt)` — cùng writer các dòng `# pci:`/`# bootinfo:` (585), **không
   map**, **không panic**, boot tiếp tục.

Vì `pci_mmio64_window_ok()` dùng **cùng** validator + **cùng** `leaves64`, khi có dòng `skip` thì
policy PCI có `window64_base = 0`, `window64_bytes = 0`.

Kiểm đường tiêu thụ (đọc mã, **không** QEMU):

- `kernel/vifast-plat-common/src/pci_wire.rs:918`: `discover` trả
  `PciFail::at(PciError::BarUnassigned, "assign64-nowindow")` khi `bar_kind == Memory64 &&
  win_bytes == 0` — **trước** khi ghi BAR (không ghi BAR64 vào đâu).
- `kernel/vifast-plat-riscv64/src/pci.rs:366` (`log_mmio64_consumption`) in
  `# pci: mmio64=0x… source=… size=0x… status=fail-closed err=BarUnassigned
  stage=assign64-nowindow`; gọi ở cả `init_for` (385) và `init_for_at` (401) ⇒ lý do lên log
  ngay tại điểm tiêu thụ. Đúng D2-343.

## 4. Test host mới (`pci_mmio64_window.rs`, +8 ca ⇒ 22)

- `validate_mmio64_sized_nho_hon_mot_leaf_bi_tu_choi` (580): 1 MiB ⇒ `TooSmall`.
- `validate_mmio64_sized_size_lech_can_leaf_bi_tu_choi` (590): 3 MiB ⇒ `SizeUnaligned`; 4 MiB ⇒ Ok.
- `validate_mmio64_sized_thieu_leaf_bi_tu_choi` (605): 4 MiB cần 6 leaf ⇒ `TooSmall`; 12 MiB ⇒ Ok.
- `validate_mmio64_sized_tran_va_lech_can_leaf` (620): `base+size` tràn ⇒ `Overflow`; base lệch
  căn leaf ⇒ `Unaligned`.
- `validate_mmio64_sized_du_leaf_van_pass` (634): 16 GiB + 6 leaf ⇒ Ok.
- `validate_mmio64_khong_leaf_giu_hanh_vi_cu` (643): `leaf_bytes == 0` giữ đúng hành vi KT-682
  (3 MiB vẫn Ok) trong khi `_sized` từ chối `SizeUnaligned` ⇒ chứng minh tương thích ngược.
- `mmio64_error_name_on_dinh_cho_dong_evidence` (657): chốt mã chữ in ở evidence.
- `cua_so_64_nho_hon_leaf_fail_closed_assign64_nowindow` (668): nối tầng thuần — validator từ
  chối ⇒ `window64_bytes = 0` ⇒ `discover` đúng stage `assign64-nowindow`.
- Bổ sung vào `dtb_ranges_day_du_mmio64_vao_validate_ok`: cửa sổ **thật** DTB QEMU virt (16 GiB)
  qua `_sized(LEAF, 6)` ⇒ `Ok` — ca chứng minh **không** đỏ boot do siết.

Hằng test: `LEAF = 2 << 20`, `LEAVES_NET = 6` — mô phỏng hằng của arch (test host không biên dịch
được crate bare-metal nên không gọi trực tiếp `pci::mmio64_min_leaves`).

## 5. Lệnh + kết quả (host, không QEMU)

| Lệnh (cwd `kernel/`) | Kết quả |
|---|---|
| `cargo test -p vifast-plat-common` | **rc 0** — 10 binary test, **146 passed / 0 failed** (+1 doc-test ignored) |
| `cargo test -p vifast-plat-common --test pci_mmio64_window` | **rc 0** — 22 passed / 0 failed |
| `cargo check -p vifast-kbin-riscv64 --target riscv64gc-unknown-none-elf --features product-general` | **rc 0** (build lần đầu 36,90 s; lượt cuối 23,90 s; 1 warning `unused import: PteFacts` **có từ trước**, audit P2-2) |
| `cargo fmt --check` (kernel) | **rc 0** |
| `cargo clippy -p vifast-plat-riscv64 --target riscv64gc-unknown-none-elf --lib -- -D warnings` | **rc 0** (đúng lượt cổng featureless) |
| `cargo clippy … --target riscv64gc-unknown-none-elf --lib --features fs,net -- -D warnings` | **rc 0** |
| `cargo clippy … --features fs,net,iommu -- -D warnings` | **rc 101** — 4 lỗi **có từ trước**: `iommu.rs:131,133` const chết, `iommu.rs:480` hàm chết, `iommu_bar.rs:32` `needless_match` (audit P2-2). **0** lỗi ở tệp KT-691 sửa |
| `cargo clippy -p vifast-plat-common --lib -- -D warnings` | **rc 0** |

Không chạy QEMU (đúng brief): kết luận "boot không đỏ" dựa trên (a) ca host chứng minh cửa sổ
thật 16 GiB vẫn qua validator siết, (b) số học `leaves_fit` với base/size thật, (c) đọc mã đường
`discover`/`log_mmio64_consumption`.

## 6. Nợ chuyển tiếp

- **KT-694** (ghi nợ, **không sửa** trong KT-691): `pci::init_for_at` vẫn nhận `base: u64`
  (không `BarKind`) và `bar_assign_base` mù loại BAR (audit P2-9 mục 11) ⇒ BAR32 đi qua
  `init_for_at` có thể nhận base của cửa sổ 32 **không** kiểm theo loại BAR; cần API nhận
  `BarKind`/chọn base sau khi đo. Phạm vi KT-691 = validate + map + fail-closed, không đụng.
- Lượt clippy plat **có feature** (ít nhất `iommu`) vẫn ngoài cổng (audit P2-2, 4 lỗi iommu ở
  trên) — task riêng, không mở trong KT-691.
- Thay đổi log: dòng `# mmu: mmio64 skip …` chỉ xuất hiện khi cửa sổ 64-bit hỏng hoặc
  `source=const`. Trên QEMU virt **mọi** ảnh (kể cả `ktest` — đã gọi `detect` từ KT-682,
  `ktest.rs:180`) có `source=dtb` + 16 GiB nên log **không đổi**. Runner riscv64 không neo số
  dòng `# mmu:` (product quét 4 marker `'ktest' '# harness' 'not ok' 'TAP_TESTS'`; `ktest.sh` chỉ
  regex từng dòng); `# mmu:` là marker harness của aarch64/x86_64, không áp riscv64.
- Staged `git add -A`, **chưa commit** (Lead commit). T2 bắt buộc vì chạm boot/map/page-table.
