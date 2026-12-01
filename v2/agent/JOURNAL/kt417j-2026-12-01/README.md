# `KT-417j` (W8g-2) — nối động cơ VM vào đường sản phẩm (2026-12-01)

Nhánh **`task/kt417j`** @ **`aa1c4abc`** (base `1ac60381`), merge `--no-ff` vào `main` = **`64fa4286`**.
T1 PASS 662,5 s (14:06:55–14:17:58 JST); **T2 `gate --fast` PASS `84/84 failed=0`** trên `main` (782 s,
14:23:50–14:36:58 JST) ⇒ **`KT-417j` = DONE**.

## Nội dung (18 tệp)

| Phần | Nội dung |
|---|---|
| `vifast-core/src/invoke_vm.rs` (320) | 6 phép khi `env.arch_vm()==Some`: `Untyped.Retype`, `Frame.{Map,Unmap}`, `PageTable.{Map,Unmap}`, **`CNode.Revoke → revoke_with_vm`**; `None` ⇒ đường cũ nguyên vẹn; 0 gọi lại `env.invoke` |
| `vm/mod.rs` | `impl PhysMem/ArchVmOps for &mut dyn ArchVmOps` (uỷ nhiệm) để truyền `&mut dyn` vào động cơ generic |
| `vm/single.rs`, `single_revoke.rs`, `compat.rs` | Frame/VSpace **boot** (`Meta.untyped == None`) map/unmap/pt_map/pt_unmap + PA một nguồn `vm_frame_pa` |
| `plat-riscv64/src/arch_vm.rs` | **`KernelRootArchVm`**: lưu `satp` user, tạm chuyển kernel root quanh `pte_load/store`, khôi phục + `sfence.vma`; hỏng khôi phục ⇒ PANIC+halt |
| `plat-riscv64/src/user/{mem,trap}.rs` | `resolve_addr` + `classify_u_fault` walk PTE **từ CSR `satp`** (0 `with_machine` ⇒ 0 self-deadlock) |
| `kbin-aarch64` 3 chỗ + `kbin-x86_64` 4 chỗ | `add_foreign_object` → `add_boot_{frame,vspace}`, truyền thẳng `CapId`, 0 `root_cap()` |
| `kt417j_tests.rs` | 12 ca (6 phép, dyn delegation, boot frame/vspace, idempotent neo lặp, đường cũ) |

## Sự cố T1 và cách sửa (ghi để reviewer soi)

1. **T1 lần 1 (13:38 JST) FAIL — QEMU aarch64 "boot 1: cần 50 ok, có 41"**: PANIC `k5: không dựng được rig`.
   Nguyên nhân đo được: `coretest::prepare` đã neo trang IPC buffer bằng `add_boot_frame`, K5 rig
   (`k5user::build_rig`) neo **đúng trang đó** lần nữa ⇒ `vm_frame_overlap` trả `AlreadyMapped`.
   **Sửa**: `add_boot_frame`/`add_boot_vspace` **idempotent** theo `(PA, cỡ)`/`(root, asid)` — trả cap
   **mới** cho **cùng** object; cùng `asid` khác root vẫn `Busy`. +2 ca host.
2. **T1 lần 2 FAIL — `fmt`**: thiếu `cargo fmt` sau khi thêm test ⇒ đã chạy `cargo fmt --all` 2 workspace.
3. **T1 lần 3 PASS**: `85/69/16/0`, 662,5 s.

## Nợ chuyển sang `KT-417k` (đo được, cần Agent 0 chốt)

5 tệp ktest `rv` (`ktest_obj`, `ktest_fault`, `ktest_conf`, `ktest_core64`, `ktest_bridge`) **chưa**
migrate: chúng chạy trên **động cơ cũ** `vm::Machine<PhysmapMem>` (~1.500 dòng assertion) và bị 2 nút
chặn thuộc `KT-417k`: (a) `core_bridge::init` tạo Untyped bằng `add_untyped` ⇒ `retype_vm_cap` trả
`IllegalOperation`; (b) `Machine::retype` cấp byte `Region` mà **không** tiến `bump` bảng VM ⇒ object
core cấp từ Untyped VM làm `check_objmem` → `RangeError`. Vì vậy `aobj::machine()` dừng ở **87**
(không phải 78). Đề nghị: gộp 5 tệp này vào `KT-417k` (cùng cắt đổi nguyên tử, 0 split-brain);
`KT-417k` cần thêm ~0,5–1 h ngân sách.
