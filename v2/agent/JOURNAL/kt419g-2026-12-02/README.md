# `KT-419g` (W8i-vá) — F1 `unmap(size_bits)` + F2 `attach/detach` 6 móc + F4 `compile_error!` — 2026-12-02

Nhánh `task/kt419g` (slot 1) từ `25e9d5b1`; commit `7b214aa8`; **T1 PASS 836 s** (19:30:08–19:44:04 JST);
merge `327b4d25`. Đóng **3/5 phát hiện review W8i** (`D2-275` §2).

## F1 — `IommuOps::unmap` mang `size_bits`
`unmap(domain, iova)` → **`unmap(domain, iova, size_bits)`** (`core_io.rs:262-303`); driver `plat-riscv64/src/iommu.rs`
forward nguyên `size_bits` (**bỏ hardcode `12`**), chữ ký syscall `UnmapIo` vẫn 2 arg; rollback của `MapIo` cũng gọi
`unmap(plan.size_bits)`. Test host `unmap_truyen_du_size_bits_12_21_30`: 3 `Untyped` riêng (cửa sổ PA 1 GiB), map/unmap
thật qua `invoke::dispatch`; hook ghi đúng `(domain, iova, size_bits=30/21/12)`, **một** lượt mỗi mapping.

## F2 — `attach`/`detach` + teardown phần cứng
`IommuOps::{attach(domain,bdf), detach(domain,bdf)}`; thứ tự cứng **`unmap(size_bits)` → `detach` → xoá `IoTable` → trả PA**;
`IoTeardownPlan` 0 cấp phát (`core_io.rs:265-400`); kênh phần cứng mới `ArchVmOps::iommu()`. 6 móc: `revoke_vm_tree`
(`IOSpace`/`Untyped`), `revoke_one_with_vm`, `revoke_cap_with_vm`, `vm_free_frame` (chỉ sau detach), `vm_reset_untyped`;
`attach` gọi **trước** commit + rollback `detach` khi commit lỗi. `single_revoke.rs` giữ **1.496 ≤ 1.500**.
Test âm: revoke `IOSpace` ⇒ 2 unmap + 1 detach, **0 PTE**, thứ tự unmap<detach; cấp lại `domain` ⇒ **0 PTE thừa**;
detach lỗi ⇒ `NotSupported 18`, `io_maps==1`, `HasChildren`, gỡ lỗi mới trả PA; commit lỗi ⇒ rollback detach.

## F4 — `compile_error!` + 3 doc
`#[cfg(all(feature="user", feature="iommu"))] compile_error!(…)` ở `plat-riscv64/src/lib.rs:91` (0 ảnh bật cả hai);
đính chính `invoke_io.rs`, `iommu.rs`, `ktest_iommu.rs`: đường syscall chạy **trong** `with_machine` (`user.rs:578`), rig
gọi ngoài khoá; chưa tách pha — đúng phạm vi `D2-275` PA (b).

## Mutant `mut-iommu-no-fault` — **KILLED 301,2 s**
`mutants.toml`: suite `ktest-iommu` (QEMU rv) + mutant; `declarations 59→60`; `--lint` `mutants=41 declarations=60
covered=60 leftover=0 suites=15 problems=0`; `mut-io-attach-no-busy` chạy lại **KILLED 11,8 s** (hồi quy).

## T0 + QEMU
core **263 PASS** (footprint `181424/32/311` không đổi), plat-common 104, check 3 kbin 8/8, clippy 3 arch + `--features iommu`
`-D warnings`, fmt, rules, `check_abi` 40/40, `check-boot-abi` 27/27, teeth 0, api-boundary OK.
QEMU rv smp1: `ktest-iommu` **4/4**, `# iommu core: attach=1 maps=3 unmaps=2 flushes=1 overlap=10 errors=0 fail_closed=18`.

## Nợ trung thực
- F1 2 MiB/1 GiB **chỉ chứng minh host** (rig arena 16 KiB); QEMU vẫn ca 4 KiB (driver forward nguyên `size_bits`).
- `Machine::revoke` (đường mô hình, `NoArch`) **không** detach phần cứng — không có kênh; đã ghi rõ.
- F4 **chưa** tách pha `prepare→mở khoá→hook→khoá→commit` (đúng phạm vi `D2-275` PA b).

## `mutants --all` — **41/41 KILLED, 0 survived** @`ff4d4f74` (21:58:00 JST)
`python3.12 v2/tools/mutants.py --root . --all --verbose`, wall 1 h 40 m. Gồm `mut-iommu-no-fault` (**KILLED 216,9 s**,
QEMU `ktest-iommu`), `mut-io-attach-no-busy` (11,2 s), `mut-io-frame-free-gate` (11,6 s), `mut-msi-no-busy` (5,5 s),
`mut-irq-no-ack` (7,9 s); `# mutants: chạy=41 killed=41 survived=0 wrong-reason=0 stale=0 chưa-nối=0`.
