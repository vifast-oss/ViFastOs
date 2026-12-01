# `KT-420c` — `Tcb.Exec` (exec-at) riscv64 thật — 2026-12-02

Nhánh `task/kt420c` (slot 2) từ `cf6c24ed`; commit `5c6c95d3` → amend `c61a6eb3`; **T1 PASS 762 s** (06:01:43–06:14:25 JST);
merge `main` `7c959b45`; **T2 PASS `84/84 failed=0`** (793 s, 06:16:17–06:29:28 JST).

## Nội dung
- `spec/abi.toml`: `Tcb.Exec` (16) gỡ `unsupported`/`install_at`; `errors` 5 → **8** (+`WxViolation 4`,
  `NotEnoughMemory 9`, `AlreadyMapped 10`); `generated.rs`/`docs/abi.md` giữ nguyên (gen `--check` PASS);
  `check_abi` selftest 31→32.
- Core: **`invoke_exec.rs` 576 dòng** `#![forbid(unsafe_code)]`, 8 bước fail-closed (quyền cap 3; arity `2..=3` 5;
  MR0 `Frame` `RIGHT_READ` + MR1 `VSpace` `RIGHT_WRITE` 2/3; `arch_vm`/`user_image` thiếu ⇒ 18; parse ELF 1 KiB
  qua `PhysMem`; W^X ⇒ 4; ELF > `1<<size_bits` ⇒ 5; trùng VA ⇒ 10; hết chỗ ⇒ 9 + rollback `LoadedPages`).
  **0 method `SyscallEnv` mới, 0 trường `TcbCore` mới, 0 `unsafe` mới**; entry qua hook `SyscallEnv::invoke`
  (`entry_arg` bảng 8, consume một lần); a64/x64 `NotSupported 18`.
- **Sở hữu `VSpace`** (vá review): `tcb_finalise_vspace` khi cap TCB cuối chết + teardown ảnh cũ khi exec lần 2 (F4);
  `vm_teardown_vspace_bare`/`teardown_vspace_obj` trả PA Frame do VSpace đó cấp (`A3.owner`), không đụng Frame caller.
- `vifast_rt::exec::exec_at` (90 dòng, forbid) + `rt/lib.rs` +5 (đăng ký module); `exec(path)` hoãn `KT-422b`.
- Bằng chứng QEMU (1 boot rv smp1): **plan 10/10, 14 evidence**; `# exec neg9: untyped_child=4096 code=9 … ok=1`;
  `# exec arg: used=1 val=0xa5a5 a0_first=0xa5a5 a0_second=0x0 consumed_once=1`;
  `# exec final: … releases_clean=1 fail=0 execs_total=5` (`own=Some(103)->Some(0)` = finalise thật).
  `expected.txt` `ktest-exec 8 8` → **10 10**; `ktest.sh:762` pin **không đổi**.
- T0: core **221 PASS**, `ktest`/`plat-common`/`sim`/`rt`/`urt` PASS, `cargo check` kbin 7/7, clippy 3 target,
  fmt 3 ws, `v2 rules` PASS, `check_abi` 32/32, `check_reserved` PASS, gen idempotent.
