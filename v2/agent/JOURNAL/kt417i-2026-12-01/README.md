# `KT-417i` (W8g-1) — gộp 2 spike, 0 đụng call-site (2026-12-01)

Nhánh **`task/kt417i`** @ **`8c7d1a2a`** (base `b4dcd8b2` = `D2-267`), merge `--no-ff` vào `main` =
**`fb9ba7a0`**. Phạm vi đúng `D2-267` mục 2: gộp `spike/kt417i-a` + lõi `B1`/`B4` của
`spike/kt417i-b-proto` + helper, **không** nối `dispatch`, **không** migrate call-site.

## Nội dung (10 tệp, tất cả dưới `vifast-core/src/`)

| Nguồn | Nội dung |
|---|---|
| `spike/kt417i-a` @`35f296d9` | `vm/compat.rs` (594 dòng): `retype_vm_cap`, `revoke_cap_with_vm`, `protect`, `counts`/`obj_stats`/`check_objmem_stats`, 10 truy vấn, `read/write_phys_u64`, 3 cửa flush, `ObjMemStats`; +3 phương thức `VmTableOps`; tách `retype_vm_from_cap`; 8 ca `kt417i_apply_tests` |
| `spike/kt417i-b-proto` @`2a136fd4` | `vm/boot.rs` (216): `add_boot_frame`/`add_boot_vspace` (`Meta{untyped=None, offset=PA}`, **MAX_UNTYPEDS=4** giữ nguyên); `single_revoke` nhánh boot (chống double-free F4) |
| viết mới theo `D2-267` | `SyscallEnv::arch_vm() -> Option<&mut dyn ArchVmOps> { None }` (19 impl cũ không sửa); helper `vspace_root_and_asid_by_obj(obj) -> Result<(u64,u16), KError>` fail-closed |
| test | 6 ca `kt417i_merge_tests`: 3 B4 + 1 B1 (`arch_vm()==None`, `invoke` default 18) + 2 helper |

**Không lấy** (đã gỡ sạch): `with_arch_vm`, override riscv64, stub a64/x64, `cap_for_object`, mọi thay đổi
`invoke.rs` (byte-identical), cặp `impl PhysMem/ArchVmOps for &mut dyn ArchVmOps` (để `KT-417j`).

## Bằng chứng

| Phép đo | Kết quả |
|---|---|
| **T1 `gate --dev`** @`8c7d1a2a` (Lead) | **PASS `85/69/16/0`** — 768,3 s (08:54:49–09:07:38 JST ngày 01/12) |
| T0 | core **170** (156+8+6), ktest 6+10, sim 55 binary/494 ca; clippy 2 bộ host + 3 target; check 6; fmt; rules; t0 |
| Pin | `Machine` **179.824 B**, `Meta` 48, `VmObjMeta` 20, `Cap` 32, `vm` 7400, `parts=30`, `MAX_UNTYPEDS=4` — **0 đổi**; 0 `unsafe`/`unwrap` mới |
| Phạm vi | 10 tệp **chỉ** `vifast-core/src/**`; `plat-*`/`kbin-*`/`sim`/`test`/`spec`/`docs`/`v2/agent`/`v2/bin` = **0** |

## T2 trên `main` — PASS

`./v2/bin/v2 gate --fast` @`37c1e40e` (cây mã `fb9ba7a0`): **PASS `84/84 failed=0`**, `# gate-wall` 764,3 s
(09:54:45–10:07:43 JST) ⇒ theo `D2-267` mục 4, **`KT-417i` = `DONE`** (Đại tu **48/58 = 82,8 %**).
Log: `t2-main-37c1e40e.log`.

## Kế tiếp

`T2` trên `main` ở **Cao điểm 1 (10:00–13:00 JST)** ⇒ `KT-417i = DONE` (48/58 = 82,8 %); sau đó
**`KT-417j`** (nối `arch_vm` vào `invoke_vm`, Frame boot, 3 arch boot, bỏ `foreign_key`, 23 điểm) và
**`KT-417k`** (66 điểm ktest + xoá engine thứ hai + 4 grep = 0 — khép 100 % Chặng 2).

## Heavy trên cây `KT-417i` (Cao điểm 1, 10:49–12:57 JST 01/12)

| Phép đo | Kết quả |
|---|---|
| **`l1-tier --tier medium`** (10k × 4 cấu hình smp = 24 task) | **PASS**, 165 s (2 m 45 s) — `l1-medium-37c1e40e.log` |
| **Miri** (`nightly --only-miri`) | **PASS 7514 s**, `HEAD=ba77ce32 dirty=0` (10:52:00–12:57:14 JST) |

Bằng chứng: `JOURNAL/nightly/nightly-20261201-015200-ba77ce32/` (`driver.log`, `meta.txt`, `summary.log`).
Đây là lượt heavy **đầu tiên** cho 2 mô-đun mới `vm/compat.rs` + `vm/boot.rs` (và nhánh boot trong `single_revoke.rs`).
