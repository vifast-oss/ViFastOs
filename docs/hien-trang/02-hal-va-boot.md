# 02. HAL, khởi động & nạp tiến trình

## 1. Phân tầng nền tảng (`kernel/`)

| Crate | Trách nhiệm |
|---|---|
| `vifast-plat-common` | các mô-đun: `bootinfo`, `conchan`, `fault`, `fpu`, `iommu_wire`, `ipi`, `irq_lock`, `pci_wire`, `pci_ranges`, `resources`, `ns_layout`, `smp`, `untyped_store` (liệt kê theo `src/lib.rs`; symbol như `CoreBridge`/`IommuOps` nằm ở `vifast-ktest`/`vifast-core`, không ở đây) |
| `vifast-plat-riscv64` (+ `-logic`) | Boot OpenSBI, Sv39, PLIC, SBI HSM (SMP), SBI SRST (`PowerControl`), UART/RTC, IOMMU |
| `vifast-plat-aarch64` | Boot QEMU `virt` & AAVMF UEFI, GIC, MAIR, MMU 4 cấp, console nguyên tử |
| `vifast-plat-x86_64` | Boot & OVMF UEFI, `syscall`/`sysret`, SMEP/SMAP (`-cpu max`), IOAPIC/MSI, ACPI MCFG |
| `vifast-kbin-{riscv64,aarch64,x86_64}` | Điểm vào ảnh **2 chế độ** (`product` / `ktest`), nối `vifast-ktest` chung |
| `vifast-kbuild` | Build-dep phía host gom biên dịch userland ELF và nhúng ảnh |
| `boot/uefi-{aarch64,x86_64}` | Stub UEFI nạp ảnh sản phẩm + `BootInfo` v1 |

## 2. Boot ABI & nạp tiến trình (`product`)

- **`BootCapLayout` v3** (`spec/abi.toml` + checker `tools/check-boot-abi.py`): cấp capability khởi tạo (`ns_ep`, untyped RAM căn 2 MiB, PCI/MMIO/IRQ/IOMMU cho dịch vụ hệ thống; app thường nhận `0xFFFF`).
- **`Tcb.Exec`** (ABI): thay ảnh ELF trong cùng TCB bằng cap `Frame` + `VSpace` + `entry_arg` (dùng để truyền khối `argv` ở `0x280` trong IPC buffer).
- **`spawn(path, argv)` (0-ABI, `KT-731`)**: `kernel/vifast-kbin-riscv64/src/proc_spawn.rs` tái dùng `ep::EXEC` (`SPAWN_BEGIN`/`SPAWN_REPLY` + `EXEC_DATA`/`EXEC_ARGS`/`EXEC_END`), cấp VSpace + TCB/SC mới ở ô dải probe, đặt `argv[0] = path` và trả `pid` (TCB `ObjId`) để `procsrv` `wait`/`kill`.
- **Trần ảnh U-mode**: ảnh **boot** bị chặn bởi `MAX_INIT_PAGES` = 32 trang (`init_pages.rs`; trừ stack + IPC ⇒ thân ảnh ≤ ~22 trang);
  đường **`run`** có trần riêng `MAX_ELF_BYTES` = 63 KiB (`proc_exec.rs`; `proc_spawn.rs` dùng lại hằng đó). Hai trần **khác nhau** — đừng lẫn. Hệ quả đã gặp:
  bảng glyph 16×16 đầy đủ làm `gpu_qemu.elf` lên 26 trang ⇒ nạp hỏng `kind=Image`; sửa bằng **tách bảng Latin/CJK**
  + tắt `feature = "cjk"` trong ảnh guest (`KT-762/763`), **không nới trần**.
- **Giới hạn tiến trình**: `MAX_PROCS = 6` trên ảnh Mission (`product-all`); `DM-02` (`KT-825`) đã nâng **chỉ trên `profile-general`** lên `MAX_PROCS = 12` `[TK]` (giữ Mission `StaticStore` 0 đổi byte). Pool `spawn` 4 ô (`DM-13`, `KT-826`) và watchdog theo tiến bộ hoạt động (`DM-14`, `KT-827`) cũng chỉ mở trên `profile-general`; xem [`../../agent/DEMAND.md`](../../agent/DEMAND.md).

## 3. Lưu ý tránh hồi quy

- Mọi thay đổi mapping MMIO/ktest phải kiểm `ktest.sh 1 1` (tránh chiếm `root[0]` scratch — bài học `D2-364` SBI SRST).
- Không dùng `static` mới cho trạng thái lõi; giữ `.data + .bss` trong ngưỡng ngân sách `budget.sh`.
- Cấm đưa driver hay `vifast-virtio` trở lại `kernel/*/Cargo.toml` (ratchet B1.1 chặn).
