# `KT-419` (W8h-1) — Irq infra: `IrqControl`/`IrqHandler` + `IrqTable` + riscv64 PLIC — 2026-12-02

Nhánh `task/kt419` (slot 1) từ `c54a7fb9`; commit `23615ed6` → amend `e55328de` (merge `main` + vá `ktest_inv`).
**T1 `gate --dev` PASS 685 s** (02:46:40–02:58:02 JST). Chưa merge: chờ Agent 0 quyết gạch DoD còn thiếu.

## Đã xong
1. **`spec/abi.toml`**: `IrqControl`(12)/`IrqHandler`(13) → `stability="core"`; `GetLine` + 4 method `IrqHandler`
   cài đặt (giữ nguyên `errors` F6); **`GetMsi` vẫn `unsupported`, `install_at="KT-419c"`**. `boot_abi=2`,
   `BootCapLayout` 3 trường. Generated qua `vifast-gen` (`--check` PASS, 2 lần 0 diff): `CORE_OBJECTS[13]`,
   `RESERVED_OBJECTS[3]` (14..16); `docs/abi.md` do tool sinh.
2. **Core**: `core_irq.rs` + `invoke_irq.rs` + `irq419_tests.rs` (8 ca); `IrqTable` **288 B**
   (`[IrqHandlerData;16]`=256 + free-list `[u16;16]`=32) ⇒ `FOOTPRINT_PARTS 30→31`,
   **`Machine 179.824 → 180.112`** (+288), `scalars=311`, `padding=1`, trần `184.832`/`196.608` **không nới**.
   `IrqControl` **chỉ** `add_kernel_object` (cấm `Retype`, assert chặn `IrqHandler`); `IrqHandler` chỉ sinh từ
   `GetLine`, trùng line ⇒ `Busy 14`; `SetNotification` 1:1 TCB **hoặc** IrqHandler; `check_irqs` trong `sched_after_op`.
3. **riscv64 PLIC thật**: handler chỉ set pending bitmap per-hart + mask (0 `with_machine` trong ngắt), `irq::drain()`
   ngoài vùng khoá, ghim BSP `hart=0`; UART0 loopback tạo ngắt RX thật; `SyscallEnv` thêm `irq_line_count/irq_line_set`.
4. **Bằng chứng**: `ktest` plan 74→**76** (`ok 74 ack tái phát`, `ok 75 q5 revoke rebind`, `76 trap nested panic` cuối);
   `ktest.sh --check-log` PASS plan=76 ok=76 109 evidence; mutant `mut-irq-no-ack` **KILLED** (10,1 s, sites=2),
   `declarations 55→56`, `layouts=37`. Ripple harness 3 arch (`run-*.sh`, `budget-common MACHINE=180112`, `ktest.sh`).
5. **T0**: core **205/205**, ktest/sim/plat-common PASS, `cargo check` 3 kbin + `suite-base`/`suite-pager`/`suite-user`/
   `product-all` PASS (vá `ktest_inv` 5 trường IRQ), clippy/fmt/rules PASS, `check_abi` selftest 31/31,
   `check_reserved` 5/5, `run_fixtures` PASS.

## Chưa xong (đã báo `BLOCKED` 02:35 JST)
Gạch (4) DoD: **Device Untyped MMIO `UART0_BASE` + `Frame.Map device=true` + U-mode đọc `LSR` + ca âm
`DEVICE+EXEC ⇒ WxViolation`**. Ảnh `ktest` (`suite-base`) không có feature `user`; cần ảnh `ktest-irq` mới hoặc
chạm `v2/user/**` — ngoài ranh giới/ngân sách. `Frame.Map`/`WxViolation` **đã có** từ `KT-417`; thiếu *bằng chứng ảnh thật*.
Đề xuất tách **`KT-419e`** (~1–1,5 h).
