# 00. Kiến trúc 5 tầng & bản đồ workspace

ViFastOs v2 theo bố cục phẳng ở gốc repo (từ `KT-467`, không còn tiền tố `v2/`). Mã chia thành **5 tầng** và **3 workspace Cargo** đồng bộ lockfile (`check-lockfile-sync.py`).

## 1. Năm tầng kiến trúc

1. **Tầng 1 — Kiểm chứng & Công cụ (`sim/`, `tools/`, `test/`, `bin/`)**: `vifast-sim` (oracle độc lập duy nhất), `bin/vifast` (cổng T0/T1/T2/nightly), `tools/vifast-agentctl`, `tools/vifast-uigw` (gateway hosted + web/agent CLI), các checker fail-closed.
2. **Tầng 2 — HAL Tối giản & Khởi động (`kernel/vifast-plat-*`, `kernel/vifast-kbin-*`, `boot/uefi-*`)**: boot, trap/syscall, MMU/VSpace, IRQ, timer, SMP/IPI, FPU, console nguyên tử — **0 driver thiết bị**.
3. **Tầng 3 — Lõi Microkernel Thuần (`kernel/vifast-core`)**: `#![no_std]`, `#![forbid(unsafe_code)]`, 0 `cfg(target_arch)`, 0 global `static` cho trạng thái chính thức.
4. **Tầng 4 — Hợp đồng Giao tiếp (`spec/`, `lib/vifast-abi`, `lib/vifast-idl`, `lib/vifast-ui-proto`)**:
   - Kernel ABI: `spec/abi.toml` + `spec/kernel.toml` → `vifast-gen` sinh `lib/vifast-abi` và `docs/abi.md`.
   - Service IPC: `spec/protocols/*.vidl` → `vifast-idl` sinh stub `lib/vifast-idl`.
   - Semantic UI protocol (user-space, không nằm trong `spec/`): `lib/vifast-ui-proto`.
5. **Tầng 5 — Hệ sinh thái User Space (`user/`, `lib/vifast-gateway-core`)**: runtime, dịch vụ và toàn bộ driver chạy ở U-mode với `#![forbid(unsafe_code)]` (trừ shim syscall đóng `user/runtime/`).

## 2. Ba workspace Cargo

| Workspace | Thành viên chính | Ghi chú |
|---|---|---|
| [`Cargo.toml`](../../Cargo.toml) *(host/sim/lib)* | `lib/*` (`vifast-abi`, `vifast-alloc`, `vifast-objmem`, `vifast-pte`, `vifast-scenario`, `vifast-sync`, `vifast-traceformat`, `vifast-elf`, `vifast-fs`, `vifast-fsutil`, `vifast-idl`, `vifast-ring`, `vifast-vfs`, `vifast-virtio`, `vifast-net`, `vifast-ui-proto`, `vifast-gateway-core`, `vifast-gateway-hosted`, `vifast-ui-elm`), `sim/vifast-sim`, `tools/vifast-agentctl`, `tools/vifast-uigw` | Loại trừ `kernel/` |
| [`kernel/Cargo.toml`](../../kernel/Cargo.toml) *(bare-metal)* | `vifast-core`, `vifast-plat-common`, `vifast-plat-{riscv64,aarch64,x86_64}`, `vifast-plat-riscv64-logic`, `vifast-ktest`, `vifast-kbin-{riscv64,aarch64,x86_64}` | Loại trừ `vifast-kbuild` (host build-dep riêng) |
| [`user/Cargo.toml`](../../user/Cargo.toml) *(userland)* | `runtime` (`vifast-urt`), `rt` (`vifast-rt`), `programs`, `namesrv`, `pcidrv`, `virtio-u`, `netsrv`, `blksrv`, `gpusrv`, `fssrv`, `inputsrv`, `rngsrv`, `nvmesrv`, `vishell`, `u1b-std` | Lint 3 target bare-metal + host tests |

## 3. Ranh giới `unsafe` (luật R5, `D2-17`)

Chỉ 5 vùng đóng được chứa `unsafe`: `boot/`, `kernel/vifast-plat-*`, `user/runtime/`, `lib/vifast-sync/`, `lib/vifast-objmem/`. Mọi crate còn lại — kể cả `vifast-core`, mọi driver `user/*`, `lib/vifast-ui-*`, `tools/*` — cấm `unsafe`.
