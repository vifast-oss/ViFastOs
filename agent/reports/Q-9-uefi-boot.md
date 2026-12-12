<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Q-9 — đường boot **UEFI firmware** chạy thật tới `shell>` (aarch64 + x86_64)

**Trạng thái**: xong ở mức **shell** cả hai arch; đã `git add`, **KHÔNG commit** (nhánh
`task/q9-uefi-boot`, base `e498d9fd`). T0: `./bin/vifast check` PASS (gồm luật máy K6 sau khi
stage log `scope=`). T2 do Lead chạy trên ứng viên tích hợp.
Số đo, log và chẩn đoán đầy đủ: [`agent/JOURNAL/q9-uefi-boot.md`](../JOURNAL/q9-uefi-boot.md),
log thô: [`agent/JOURNAL/q9/`](../JOURNAL/q9/).

## Kết luận

- **aarch64 (AAVMF)**: từ **handoff** lên **shell**. Stub nạp ảnh sản phẩm `EM_AARCH64` đúng
  `p_paddr`, bàn giao trên trang cố định, `ExitBootServices`, tắt MMU/cache + `DAIF` + timer rồi
  `br _start` (EL1, `x0` trỏ DTB rỗng — cùng trạng thái reset của đường `-kernel`). Kernel đọc
  `UefiHandoffV1` tại hằng PA, in `# bootinfo: … source=uefi`, chạy hết đường sản phẩm tới
  `# shell: up`/`shell>`, xử lý `help/echo/ps/exit`, halt sạch.
- **x86_64 (OVMF)**: từ **kernel UEFI 64-bit in rồi thoát** lên **shell**. Stub nạp ảnh sản phẩm
  32-bit, `ExitBootServices`, **hạ Long Mode → protected mode 32-bit** (`lgdt` GDT tạm,
  `jmp m16:64`, xoá `CR0.PG` rồi `EFER.LME`), `jmp e_entry` với `eax` rỗng, `ebx = handoff_pa`;
  `kmain` nhận bản ghi bằng magic `VIFASTH1` (`BootInfo` nguồn `Uefi`), tới shell và halt.
- **Không nới ngưỡng, không đổi ca âm**: selftest cũ vẫn xanh (xem `scope=` dưới); runner đầy đủ
  thêm **một** ca "boot tới shell" cho mỗi arch.
- **Không hồi quy `-kernel`**: các runner sản phẩm cũ vẫn xanh (xem `scope=` dưới).

```text scope=agent/JOURNAL/q9/aarch64-product-serial.log
# uefi: elf path=\EFI\VIFAST\KERNEL.ELF machine=aarch64 entry=0x40080000 segments=3 load_pa=0x40080000 span=0xeb000
# uefi: handoff page pa=0x4007f000 pages=1 type=loader-data fixed=1
# bootinfo: v=1 arch=aarch64 source=uefi n_harts=1 boot_hart=0
# uefi: jump aarch64 abi=aapcs64 el=1 mode=el1-mmu-off x0=dtb0
# boot: mmu on=1 steps=6 ttbr0=0x100004016d000 ttbr1=0x40173000 text_pages=49 data_pages=186 uart_pages=1 gic_pages=272 ram_pages=128 physmap_pages=128 frames_used=11
# core: addr=0x400b4000 size=181424 pin=196608 in_image=1 harts=1 objects=1 caps=0 healthy=1
# shell: up cmds=help/echo/ps/wait/kill/exit
# shell: exit code=0 state=Inactive puts=42 help=1 echo=1 ps=1 replies=1 entries=3 yields=3736
# viFastOs aarch64: halt
```

```text scope=agent/JOURNAL/q9/x86_64-product-serial.log
# uefi: elf path=\EFI\VIFAST\KERNEL.ELF machine=x86_64 entry=0x100018 segments=5 load_pa=0x100000 span=0x151000
# uefi: handoff page pa=0xf734000 pages=1 type=reserved
# bootinfo: v=1 arch=x86_64 source=uefi n_harts=1 boot_hart=0
# viFastOs x86_64: long mode cr0=0x0000000080010033 cr4=0x0000000000000668 cr3=0x000000000021a000 efer=0x0000000000000d00 lma=1
# viFastOs x86_64: boot eax=0x00000000 ebx=0x0f734000 pvh_magic=0x41464956 pvh_ok=0
# core: addr=0x222000 size=181424 pin=196608 in_image=1 harts=1 objects=1 caps=0 healthy=1
# shell: up cmds=help/echo/ps/wait/kill/exit
# shell: exit code=0 state=0 puts=37 bytes=335 hash=0x0c02784fb73f09d5 prompt=1 help=1 echo=0 exit_line=1 ps=1 wait=0 kill=0 syscalls=2282 yields=1492 user_cs=1 switches=1492 ps_replies=1 victim_suspended=0 kill_ok=0 objects=17 caps=25
# viFastOs x86_64: halt
```

```text scope=agent/JOURNAL/q9/x86_64-product-debug.log
# uefi: jump entry=0x100018 handoff_pa=0xf734000 abi=multiboot2-32 mode=protected32 cr0_pg=0
```

```text scope=agent/JOURNAL/q9/selftest-aarch64-all.log
SELFTEST: XANH (1 xanh + 8 âm + 3 đỏ-trước)
```

```text scope=agent/JOURNAL/q9/selftest-x86_64-all.log
SELFTEST: XANH (1 xanh kernel + 1 âm checksum kernel + 8 âm bảng nhớ + 3 đỏ-trước)
```

```text scope=agent/JOURNAL/q9/product-aarch64-kernel.log
# product-aarch64: checks=10 fails=0 logdir=/var/folders/jp/05hgrzxj65bgh355l2zs2zz80000gn/T//kt406-product-aarch64.9986
```

```text scope=agent/JOURNAL/q9/product-x86_64-kernel.log
# product-x86_64: checks=11 fails=0 logdir=/var/folders/jp/05hgrzxj65bgh355l2zs2zz80000gn/T//kt406-product-x86_64.9992
```

## Tầng sửa

| Tầng | Tệp | Việc |
|---|---|---|
| boot stub (được phép) | `boot/uefi-aarch64/**` | chế độ `--product`: nạp ELF `EM_AARCH64` (dùng lại `elf`/`loader` của stub x86), trang bàn giao cố định, tắt MMU/cache/DAIF/timer, `br _start` |
| boot stub (được phép) | `boot/uefi-x86_64/**` | chế độ `--product`: `global_asm!` hạ Long Mode → protected mode 32-bit, `elf::parse_for` ghim `e_machine`, `loader::load(.., machine)` |
| kernel plat (tối thiểu, ghi rõ) | `kernel/vifast-plat-aarch64/src/uefi_handoff.rs` (mới), `bootinfo.rs`, `lib.rs` | bên đọc `UefiHandoffV1` (kích thước cố định theo bản ghi, checksum fail-closed, không `unsafe`) + `UEFI_HANDOFF_PA` + `detect_boot` (magic → nguồn `Uefi`, ngược lại DTB) |
| kernel plat (tối thiểu) | `kernel/vifast-plat-x86_64/src/bootinfo.rs` | `detect()` nhận bản ghi UEFI qua magic `VIFASTH1`, giữ nguyên đường PVH + fw_cfg |
| kernel kbin | `kernel/vifast-kbin-aarch64/src/main.rs` | **một dòng** `detect` → `detect_boot` |
| runner | `test/boot/run-aarch64.sh`, `run-x86_64.sh` | thêm ca thứ ba "boot tới shell" (đọc log khách: elf/arch, handoff, jump, `# bootinfo: … source=uefi`, `# core:`, `# shell: up`, `shell>`, các lệnh `help/echo/ps/exit`, halt đúng một dòng, không `# shell fail:`) |

Không sửa `spec/`, `kernel/vifast-core`, `lib/`; không đổi bất kỳ ngưỡng/ca âm nào.

## Lệnh kiểm

```bash
export PATH="$HOME/.cargo/bin:$PATH"
bash boot/uefi-aarch64/run.sh --all-cases && bash boot/uefi-aarch64/run.sh --product
bash boot/uefi-x86_64/run.sh  --all-cases && bash boot/uefi-x86_64/run.sh  --product
bash test/boot/run-aarch64.sh --firmware uefi    # ba ca ok (xem log trong journal)
bash test/boot/run-x86_64.sh  --firmware uefi    # ba ca ok (xem log trong journal)
bash test/boot/product-aarch64.sh                # hồi quy -kernel
bash test/boot/product-x86_64.sh                 # hồi quy -kernel
```

## Nợ

- aarch64 dùng `EfiLoaderData` cho trang bàn giao (AAVMF từ chối `AllocateAddress` + reserved);
  bất biến giữ bằng **bố cục** (trang dưới ảnh, ngoài vùng kernel ghi) + đọc trước khi bật MMU.
- x86_64 cấp trang handoff kiểu `EfiReservedMemoryType` bằng `AllocateAnyPages`; kernel hiện
  không cấp RAM sau ảnh nên không tranh chấp (nếu thêm frame allocator phải reserve/copy).
- Ca `--product` gõ lệnh sau khi thấy `shell>` (vòng poll ngắn) — cùng rủi ro đua ngân sách
  `yield` đã có ở `product-*.sh`; hướng sửa nếu flake: gửi khi thấy dòng bật UART có `ok`.
- Chưa chạy T1/T2 trong task; bằng chứng là T0 + boot QEMU thật + runner `--firmware uefi` đầy đủ.
