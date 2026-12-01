# `KT-417l` (W8g-4) — phá dỡ động cơ thứ hai · **KHÉP 100 % CHẶNG 2** — 2026-12-01

Nhánh `task/kt417l` (slot 1) → merge `--no-ff` `main` `0f5acc9f`; T1 PASS **734,5 s**
(21:31:33–21:43:48 JST), T2 `gate --fast` trên `main` **PASS `84/84 failed=0`** (780 s, 21:45:58–21:58:58 JST).

## 7/7 đích B7 = 0 (đo bằng máy)
| # | Lệnh | Trước | Sau |
|---|---|---|---|
| 1 | `grep -rn "aobj::machine()" v2/kernel --include=*.rs` | 0 | **0** |
| 2 | `grep -rn "core_foreign" v2/kernel` + tệp | 2 + 85 dòng | **0** + **ABSENT** |
| 3 | `grep -rn "add_foreign_object" v2/kernel` | 21 | **0** |
| 4 | `grep -rn "foreign_key" v2/kernel` | 21 | **0** |
| 5 | `grep -rn "VmObjHead" v2/kernel` | 16 | **0** |
| 6 | `grep -rn "static mut MACHINE" v2/kernel` | 8 | **5** (đúng 5 dòng `.corespace`/doc trong `core_bridge.rs`) |
| 7 | `pub struct Machine<A: PhysMem>` trong `vm/` | 0 | **0** |

## Xoá engine chết
`core_foreign.rs` (85), `vm/check.rs` (438), `vm/vspace.rs` (744), `invoke.rs` −301 (6 hàm legacy + 5 arm +
`FOREIGN_CAP_RIGHTS`), `vm/mod.rs` −759 (`Machine<A>`, `vm::CapId`, `frame_level`), `plat-riscv64/src/obj.rs`
(`machine()`, `static mut MACHINE`). Tổng **27 tệp, +1233 / −3226** (gộp cả di trú test).

## 28 ca `plat-common` di trú (0 DUP, 0 IMPOSSIBLE)
`tests/obj.rs` 21 ca + `tests/vm_engine.rs` 7 ca giữ **nguyên tên + hợp đồng**, đổi nguồn sang core API/`ObjectLayer`;
`plat-common` **98 test** (= 70 + 21 + 7, đúng bằng trước khi xoá). Bảng map lỗi: `NoSlots → NotEnoughMemory` (ABI 9),
`Corrupt → RangeError`, `Busy → AlreadyMapped`; `walked`/`orphans` thay bằng `vm_walk` tường minh + `check_objmem`.

## 2 lỗi engine + 1 lỗ hổng ABI phát hiện khi di trú / T1
1. **`vm_map_install` rò mã**: gộp *mọi* hỏng (kể cả xung đột VA) vào `RangeError` (19) — `PageTable.Map` trong
   `spec/abi.toml` **không** có `RangeError` ⇒ vá: ô lá đã chiếm ⇒ `AlreadyMapped` (10).
2. **`vm_rollback_leaf_table` xoá `owner` vô điều kiện** ⇒ bảng lá của mapping **sống** bị biến thành "bảng rời":
   `revoke(pt)` trả thành công trong lúc PTE còn trỏ ⇒ vá: chỉ xoá khi không còn mapping sống
   (`vm_pt_has_live_mapping`).
3. **Mất lớp chiếu F1** (T1 `abi spec` G5): động cơ mới trả `KError` thẳng, không còn
   `ObjError::to_abi_code_for_invoke()` ⇒ `RangeError`/`IllegalOperation` (mã nội bộ) rò ra ABI. Vá:
   `invoke_vm::vm_abi_code()` (2 mã nội bộ → `NotSupported 18`), 7 điểm gọi đi qua; `check_abi.py` trỏ
   `vm/single.rs` (`vm_pt_map`/`vm_pt_unmap`/`vm_map`/…), selftest **30/30** (thêm ca "thiếu tệp ⇒ ĐỎ").

## Pin & luật
`Machine` **179.824 B**, `parts=30`, `Meta=48`, `VmObjMeta=20`, `Cap=32`, `vm=7400`, `MAX_UNTYPEDS=4` — **không đổi**;
`single_revoke.rs` 1.497 < 1.500; `machine/lifecycle.rs` **không bị chạm** ⇒ 2 luật `D2-269` (Bẫy A + `revoke`) nguyên vẹn;
`mut-state-before-cap` vẫn KILLED; 0 chạm `spec/`, `v2/agent/`, `v2/bin/`.

## Kết quả
**Chặng 2: 28/28 DONE** — mọi thành phần kiến trúc của Chặng 2 đã hoàn tất (một cây Cap/MDB duy nhất, 0 động cơ thứ hai).

## Heavy hợp nhất (sau T2, 1 luồng, §9) — 21:59–01:36 JST
| Bước | Kết quả | Log |
|---|---|---|
| `l1-tier --tier medium` (40k) | **PASS** 165 s (4 cấu hình smp × 6 lô = 24 task, phủ đủ seed) | `heavy-l1-medium.log` |
| `mutants.py --all` | **36 chạy / 36 KILLED / 0 survived / 0 wrong-reason / 0 stale / 0 chưa-nối** | `heavy-mutants.log` |
| `nightly --only-miri` | **PASS 7530 s** (`HEAD=3a6dbb88 dirty=0`) | `miri-driver.log`, `nightly-miri-3a6dbb88/` |

Meta: `heavy-meta.txt` (`L1MED_EXIT=0 MUT_EXIT=0 MIRI_EXIT=0`).
