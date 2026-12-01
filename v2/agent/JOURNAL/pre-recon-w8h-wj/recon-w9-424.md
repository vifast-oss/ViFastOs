# RECON W9 (13 task) + `KT-424` — 2026-12-02 05:14 JST (`main @b3fbc2c9`)

Chỉ đọc, 0 build/QEMU, 0 tệp sửa. Bản đầy đủ `/tmp/recon-w9-424.md`.

## Số đo hiện trạng (đo lại)
`dep_edges=3`, `driver_files=23`, `stale=0`, `EP_NAMES=17` (trần 17), T2 84 làn (51+33),
`[limits.plat]` = **0** (đích `KT-424` **đã đạt hôm nay**), `core_foreign`/`static MACHINE`/`aobj::machine()`
= **5 dòng `.corespace`** (đã đúng), 10 ảnh TAP × smp 1/2/4 = 30 boot.

## 13 task W9 — tóm tắt (LOC `[ƯL]`)
| Task | Nội dung | LOC | Song song |
|---|---|---:|---|
| `KT-421` / `422` / `423` | driver virtio-net / virtio-blk / virtio-gpu U-mode (crate riêng `v2/user/{netsrv,blksrv,gpusrv}/`) | 900–1.400 / 800–1.200 / 700–1.000 | ✅ **Đợt A: 3 slot 0 % chồng tệp** |
| `KT-421b` / `422b` / `423g` | stack net / fssrv+`exec(path)` / nvmesrv chạy thật | 700–1.100 / 900–1.300 / 600–900 | ✅ Đợt B: 3 slot |
| `KT-423c` / `423b` | input driver / nvmesrv lõi NVMe+MSI-X | 450–700 / 1.200–1.800 | ✅ Đợt C: 2 slot |
| `KT-423d` | rngsrv + HAL `EntropyPool` (**task crate duy nhất chạm `vifast-core`**) | 350–550 | ⚠️ |
| `KT-421c` / `422c` / `423f` | **3 cutover kernel** (xoá 8 / 5 / 8 tệp ratchet) | 200–300 churn mỗi bước | ❌ tuần tự tuyệt đối |
| `KT-423h` | NVMe + `blk.vidl` + fssrv | 400–600 | ❌ sau `423f` |

Phân hoạch 23 tệp: **8+5+8+2 = 23** (khớp 15/10/2) — số học `D2-271` đúng; `recon-w9.md` cũ (8/11/11) **sai**.
`stale` trên nhánh: `421c`=**11**, `422c`=**5**, `423f`=**8** (0 dep) — khớp `D2-271`.
0 tệp trong 21 tệp bị xoá có `#[cfg(mut_*)]` ⇒ 3 cutover không làm lệch `mutants` declarations.

## `KT-424` DoD (5 mục)
(1) ViShell/ViScript trên `vifast-rt` + `.vidl`; (2) PoC `std` U1b; (3) dọn `EP_*` legacy sang `namesrv`;
(4) **kiểm toán không soak**: T2 (`HARDENING_REQUIRE_FULL=1`, SMEP+SMAP 50/50) + `L1-medium` 40k **2 Store** +
Miri + `mutants --all` 100 % + `vifast-bench --bkl` + 5 bất biến máy; (5) hình `plat-*` gọn.
**Không** gồm: `EP_NAMES` cụ thể, `boot_abi`, soak 3 arch, `L1-full`.
Ước **2.600–4.000 LOC ⇒ 6–8 h: VƯỢT TRẦN 3 h** (ViShell greenfield, chưa có crate viscript/u1b).

## Rủi ro (P0)
- **R1**: `KT-423f` đích `grep "vifast-virtio" v2/kernel/*/Cargo.toml = 0` **không thể** đạt bằng 8 tệp:
  `v2/kernel` còn **54 tệp/233 dòng/19 module** dùng `vifast_virtio::` (~35 tệp **không khớp mẫu ratchet**);
  wire thật ~**2,2k LOC** không feature-gate ⇒ phải tách `*_wire.rs` (tiền lệ `iommu_wire.rs` `KT-419d`) ⇒ **6–8 h, không 2,5 h**.
- **R2**: "0 chạm `v2/kernel/`" xung đột DoD "QEMU thật" của 6 task: server U-mode vào ảnh phải sửa
  `kbin-*/build.rs` + `ktest.sh` + `expected.txt` + `budget*.sh` ⇒ chúng chồng nhau đúng 4 tệp đó, QEMU **1 làn**.
- **R3**: `vifast-core/Cargo.toml` + `entropy.rs` **chưa có chủ** trong `D2-271` Q4(ii); `KT-423d` phải bỏ
  `vifast-virtio::{rng,rngdev}` khỏi core thì `423f` mới xanh.
- **R4**: `EP_NAMES` hạ 3 lần trên cùng bộ tệp; bản sao U-mode (`programs/{procsrv,shell,netsrv_prod}.rs`) chưa có chủ.
- **R5**: `KT-424` phải tách trước khi mở.

## Lịch thực tế
Đường găng: **W8j ~11 h** (`419c`∥`419e` → `419b` → `419d` → `420e` → `420c`) + **W9 ~24–30 h** (QEMU xếp hàng)
+ **`KT-424` 6–8 h** ⇒ chốt **khoảng T6–T7 (2026-12-05/06)**, không phải "20–24 h" (`D2-271` §2 lạc quan).
