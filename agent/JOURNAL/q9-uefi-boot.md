<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Q-9 — đưa đường boot **UEFI firmware** từ mức handoff/bootinfo lên **chạy thật tới `shell>`**
(aarch64 AAVMF + x86_64 OVMF)

Trạng thái: **đã `git add`, KHÔNG commit**. Nhánh `task/q9-uefi-boot`, worktree
`/private/tmp/vifast-wt/1`, base `e498d9fd` (`[KT-728] sổ Q-8 …`).

**Phạm vi sửa** (19 tệp theo dõi + 1 tệp mới): `boot/uefi-aarch64/**`, `boot/uefi-x86_64/**`,
`kernel/vifast-plat-aarch64/src/{bootinfo,lib,uefi_handoff}.rs`,
`kernel/vifast-plat-x86_64/src/bootinfo.rs`, `kernel/vifast-kbin-aarch64/src/main.rs` (một dòng
gọi), `test/boot/run-aarch64.sh`, `test/boot/run-x86_64.sh`, `agent/JOURNAL/q9/**`.
**Không** chạm `spec/`, `kernel/vifast-core`, `lib/`, `agent/{QUEUE,DECISIONS,STATE,BLOCKED}.md`;
không nới ngưỡng nào; không chạy T2 (Lead chạy trên ứng viên tích hợp).

Mọi log nằm ở [`agent/JOURNAL/q9/`](q9/): `aarch64-product-serial.log`,
`x86_64-product-serial.log`, `x86_64-product-debug.log`, hai log selftest `--all-cases`,
hai log `test/boot/run-*.sh --firmware uefi` (lượt cuối) và hai log hồi quy `-kernel`
(`product-*.sh`).

## 0. Kết luận trước

1. **Cả hai arch đạt mức "shell" qua UEFI firmware thật** (không phải chỉ handoff/bootinfo):
   stub nạp **ảnh sản phẩm** (`--features product-shell`) từ ESP, `ExitBootServices`, đưa CPU về
   **đúng trạng thái mà đường `-kernel` nhận được**, kernel chạy hết đường sản phẩm, in
   `# bootinfo: … source=uefi`, lên `# shell: up` + `shell>`, xử lý `help`/`echo`/`ps`/`exit`,
   rồi halt sạch (`rc 0`).
2. **aarch64**: trước Q-9 stub chỉ dừng ở handoff + `after-ebs` (mức 2/3). Nay: nạp ELF
   `EM_AARCH64` đúng `p_paddr`, bàn giao trên trang **cố định** `0x4007_F000`, tắt MMU/cache
   (`SCTLR_EL1 = 0x30D0_0800`), mask `DAIF`, tắt generic timer, `x0 = 0`, `br _start`.
   Kernel đọc bản ghi bằng **hằng PA** (không nhận con trỏ qua thanh ghi — đường `-kernel` để
   `x1` không xác định), dựng `BootInfo` nguồn `Uefi` (D2-260).
3. **x86_64**: KT-461 chỉ nhảy kernel UEFI 64-bit (`ok=1` rồi thoát). Nay stub nạp **ảnh sản
   phẩm 32-bit** (`_start` ở `0x0010_0000`), `ExitBootServices`, **hạ Long Mode → protected mode
   32-bit** (`lgdt` GDT tạm, `jmp m16:64` vào code segment `D=1`, xoá `CR0.PG` rồi `EFER.LME`),
   `jmp e_entry` với `eax = 0`, `ebx = handoff_pa`. Kernel `detect()` nhận bản ghi bằng magic
   `VIFASTH1` (vẫn giữ nguyên đường PVH + fw_cfg cho `-kernel`).
4. **Ca cũ giữ nguyên và xanh**: aarch64 `1 xanh + 8 âm + 3 đỏ-trước`; x86_64
   `1 xanh kernel + 1 âm checksum kernel + 8 âm bảng nhớ + 3 đỏ-trước`. Runner **thêm** một ca
   (`ok 3`) chứ không thay/không nới ca nào; mã thoát ca âm không đổi.
5. **Không hồi quy đường `-kernel`**: `product-aarch64.sh` → `checks=10 fails=0`;
   `product-x86_64.sh` → `checks=11 fails=0` (bootinfo trên đường cũ vẫn `absent`/`acpi`).
6. `cargo test` các crate chạm: plat-aarch64 (có 4 test mới của `uefi_handoff`), plat-x86_64,
   boot stub x86_64 (thêm 1 test ghim `e_machine`) — xanh; `cargo fmt` đã chạy.

## 1. Mức đạt được mỗi arch

| Arch | Trước Q-9 | Sau Q-9 | Bằng chứng (scope) |
|---|---|---|---|
| aarch64 | handoff + `after-ebs` (dừng trước kernel) | **shell** (ảnh sản phẩm thật) | `# bootinfo: v=1 arch=aarch64 source=uefi …`, `# shell: up cmds=…`, `shell>`, halt rc 0 |
| x86_64 | kernel UEFI 64-bit `ok=1` (in rồi thoát) | **shell** (ảnh sản phẩm thật) | `# bootinfo: v=1 arch=x86_64 source=uefi …`, `# shell: enter cpl=3 …`, `shell>`, halt rc 0 |

## 2. Tầng sửa (và vì sao đúng tầng)

- **`boot/uefi-aarch64`** (được phép sửa): thêm chế độ `--product` (cfg `uefi_product`):
  `loader::load(bs, image, elf::EM_AARCH64)` (dùng lại **nguyên văn** `elf`/`loader` của stub
  x86_64 qua `#[path]`), cấp trang bàn giao cố định, `install_handoff(pa)`, và
  `jump_to_kernel`: dọn D-cache vùng ảnh + trang bàn giao, `ic iallu`, đặt `SCTLR_EL1` về giá trị
  reset, `msr daifset`, tắt `cntp/cntv`, `br e_entry`.
- **`boot/uefi-x86_64`** (được phép sửa): `global_asm!` hạ chế độ (`uefi_enter32`), GDT tạm +
  far pointer + stack riêng; `elf::parse_for(bytes, machine)` để **ghim arch**; `loader::load`
  nhận `machine`; nhánh `PRODUCT` sau EBS.
- **`kernel/vifast-plat-aarch64`** (sửa **tối thiểu**, ghi rõ): thêm
  [`kernel/vifast-plat-aarch64/src/uefi_handoff.rs`](../../kernel/vifast-plat-aarch64/src/uefi_handoff.rs)
  — bên đọc `UefiHandoffV1` (cùng layout 352 B với stub và với bản x86_64; đọc qua
  `asm::read_u8`, **không** `unsafe`), `bootinfo.rs` thêm `UEFI_HANDOFF_PA` + `detect_boot`.
  Lý do phải chạm kernel: `BootSource::Uefi` (D2-260) là kiểu **của kernel**; boot stub không thể
  in `# bootinfo: … source=uefi` thay kernel, và kernel cần bảng nhớ thật để chạy tiếp.
- **`kernel/vifast-plat-x86_64`**: `bootinfo::detect` đọc 4 byte đầu của con trỏ boot; khớp magic
  `VIFASTH1` ⇒ dựng `BootInfo` nguồn `Uefi` từ `uefi_handoff` (đã có từ KT-461); ngược lại giữ
  nguyên đường PVH + fw_cfg.
- **`kernel/vifast-kbin-aarch64/src/main.rs`**: **một** dòng `detect` → `detect_boot` (kèm
  chú thích); không đổi asm/`_start`/hợp đồng thanh ghi.
- **`test/boot/run-{aarch64,x86_64}.sh`**: thêm ca `ok 3` gọi `bash boot/uefi-*/run.sh --product`
  và kiểm log của **khách** (không tin rc của script con): elf/arch, trang bàn giao, dòng
  `jump`, `# bootinfo: … source=uefi`, `# core:`, `# shell: up`, `shell>`, 4 lệnh shell, halt
  **đúng một** dòng, không `# shell fail:`; ca âm cũ giữ nguyên.

## 3. Chẩn đoán trên đường đi (các lần đỏ **đo được**, đã sửa trong `boot/uefi-*`)

1. **aarch64 `fail-closed err=handoff-page`**: `AllocatePages(AllocateAddress,
   EfiReservedMemoryType)` tại `0x4007_F000` bị AAVMF từ chối; cùng địa chỉ với
   `EfiLoaderData` cấp được ⇒ đổi kiểu và **ghi đúng** `type=loader-data` trong log (không giả
   làm reserved). Bất biến "bàn giao không bị ghi đè" giữ **vật lý**: trang nằm ngoài
   `[__kernel_start, __kernel_end)` và ngoài arena `[__kernel_end, +BOOT_RAM_BYTES)`; kernel đọc
   trước khi bật MMU; sau EBS firmware đã chết. Nợ: thử lại `EfiReservedMemoryType` nếu đổi
   AAVMF.
2. **aarch64 data abort `ec=0x25 far=0x080A_0008`**: `-machine virt` mặc định (GICv2) không có
   GICR; đường shell sản phẩm dùng GICv3 ⇒ ca `--product` chạy `-machine virt,gic-version=3
   -cpu cortex-a72` (khớp `test/boot/product-aarch64.sh`).
3. **aarch64 `# shell fail: stage=budget yields=20000`**: vòng chờ prompt 1 s làm shell ring rỗng
   hết ngân sách `yield` trước khi runner gõ; sửa: poll **50 ms** rồi gõ **ngay** cả kịch bản
   (ring 32 slot ≫ 23 byte), giống `product-*.sh`.
4. **x86_64 `e_entry = 0x100018`** (không phải `0x100000` — `.multiboot` 24 B đứng đầu): jump
   dùng `e_entry` lấy từ ELF, không hardcode; runner kiểm `entry=0x[0-9a-f]+`.
5. **x86_64 `jmp m16:64`**: `jmp qword ptr [mem]` (`FF /5`, 10-byte far pointer) là cách duy nhất
   đổi CS sang code segment `D=1` từ Long Mode; sau đó mới `jmp e_entry` (32-bit). Sau khi xoá
   `CR0.PG` không còn lời đọc `static` nào từ asm.

## 4. Bằng chứng (nguyên văn log)

aarch64 — `bash boot/uefi-aarch64/run.sh --product`:

```text scope=agent/JOURNAL/q9/aarch64-product-serial.log
# uefi: elf path=\EFI\VIFAST\KERNEL.ELF machine=aarch64 entry=0x40080000 segments=3 load_pa=0x40080000 span=0xeb000
# uefi: handoff page pa=0x4007f000 pages=1 type=loader-data fixed=1
# bootinfo: v=1 arch=aarch64 source=uefi n_harts=1 boot_hart=0
# uefi: jump aarch64 abi=aapcs64 el=1 mode=el1-mmu-off x0=dtb0
# bootinfo: v=1 arch=aarch64 source=uefi n_harts=1 boot_hart=0
# boot: mmu on=1 steps=6 ttbr0=0x100004016d000 ttbr1=0x40173000 text_pages=49 data_pages=186 uart_pages=1 gic_pages=272 ram_pages=128 physmap_pages=128 frames_used=11
# core: addr=0x400b4000 size=181424 pin=196608 in_image=1 harts=1 objects=1 caps=0 healthy=1
# shell: up cmds=help/echo/ps/wait/kill/exit
# shell: exit code=0 state=Inactive puts=42 help=1 echo=1 ps=1 replies=1 entries=3 yields=3736
# uart: irq=1 rx=24 chunks=1 drops=0 empty=0 no_ring=0 last=24 head=1 tail=1 used=0 ok=1
# viFastOs aarch64: boot ok
# viFastOs aarch64: halt
```

x86_64 — `bash boot/uefi-x86_64/run.sh --product` (serial + debugcon):

```text scope=agent/JOURNAL/q9/x86_64-product-serial.log
# uefi: elf path=\EFI\VIFAST\KERNEL.ELF machine=x86_64 entry=0x100018 segments=5 load_pa=0x100000 span=0x151000
# uefi: handoff page pa=0xf734000 pages=1 type=reserved
# bootinfo: v=1 arch=x86_64 source=uefi n_harts=1 boot_hart=0
# viFastOs x86_64: long mode cr0=0x0000000080010033 cr4=0x0000000000000668 cr3=0x000000000021a000 efer=0x0000000000000d00 lma=1
# viFastOs x86_64: boot eax=0x00000000 ebx=0x0f734000 pvh_magic=0x41464956 pvh_ok=0
# core: addr=0x222000 size=181424 pin=196608 in_image=1 harts=1 objects=1 caps=0 healthy=1
# shell: enter cpl=3 entry=0x700000d0 rsp=0x70010000 cr3=0x1c7000 tcb=14 untyped=1 fresh=1 tasks=2
# shell: up cmds=help/echo/ps/wait/kill/exit
# shell: exit code=0 state=0 puts=37 bytes=335 hash=0x0c02784fb73f09d5 prompt=1 help=1 echo=0 exit_line=1 ps=1 wait=0 kill=0 syscalls=2282 yields=1492 user_cs=1 switches=1492 ps_replies=1 victim_suspended=0 kill_ok=0 objects=17 caps=25
# viFastOs x86_64: boot ok
# viFastOs x86_64: halt
```

```text scope=agent/JOURNAL/q9/x86_64-product-debug.log
# uefi: exitbootservices=ok
# uefi: after-ebs=ok
# uefi: jump entry=0x100018 handoff_pa=0xf734000 abi=multiboot2-32 mode=protected32 cr0_pg=0
```

Ca cũ vẫn xanh + ca mới `ok 3` ở runner đầy đủ:

```text scope=agent/JOURNAL/q9/run-aarch64-uefi.log
SELFTEST: XANH (1 xanh + 8 âm + 3 đỏ-trước)
ok 1 - firmware uefi aarch64: 1 xanh + 8 âm + 3 đỏ-trước (…)
ok 2 - firmware uefi aarch64: '# bootinfo: … arch=aarch64 source=uefi' + rsdp_pa/dtb_pa + reserved/copy + after-ebs + ca âm fail-closed
ok 3 - firmware uefi aarch64: **boot tới shell** qua AAVMF (ảnh sản phẩm): elf aarch64 → handoff reserved → EBS → EL1/MMU-tắt → _start → '# bootinfo: … source=uefi' → '# shell: up' → help/echo/ps/exit → halt rc 0
```

```text scope=agent/JOURNAL/q9/run-x86_64-uefi.log
SELFTEST: XANH (1 xanh kernel + 1 âm checksum kernel + 8 âm bảng nhớ + 3 đỏ-trước)
ok 1 - firmware uefi: 1 xanh kernel + 1 âm checksum kernel + 8 âm bảng nhớ + 3 đỏ-trước (…)
ok 2 - firmware uefi: KT-461 nạp kernel + jump sysv64 + Long Mode ok=1 + ca âm bad-checksum; '# bootinfo: … source=uefi' + reserved/copy + ca âm bảng nhớ fail-closed
ok 3 - firmware uefi: **boot tới shell** qua OVMF (ảnh sản phẩm): elf x86_64 → handoff reserved → EBS → protected mode 32-bit → _start → '# bootinfo: … source=uefi' → '# shell: up' → help/echo/ps/exit → halt rc 0
```

Hồi quy đường `-kernel` (ảnh sản phẩm, không qua firmware):

```text scope=agent/JOURNAL/q9/product-aarch64-kernel.log
# product-aarch64: checks=10 fails=0 logdir=/var/folders/jp/05hgrzxj65bgh355l2zs2zz80000gn/T//kt406-product-aarch64.9986
```

```text scope=agent/JOURNAL/q9/product-x86_64-kernel.log
# product-x86_64: checks=11 fails=0 logdir=/var/folders/jp/05hgrzxj65bgh355l2zs2zz80000gn/T//kt406-product-x86_64.9992
```

## 5. Lệnh kiểm (tái lập)

```bash
export PATH="$HOME/.cargo/bin:$PATH"
bash boot/uefi-aarch64/run.sh --all-cases     # ca cũ: 1 xanh + 8 âm + 3 đỏ-trước
bash boot/uefi-x86_64/run.sh --all-cases     # ca cũ: 2 xanh kernel + 8 âm + 3 đỏ-trước
bash boot/uefi-aarch64/run.sh --product      # Q-9: shell> + help/echo/ps/exit + halt rc 0
bash boot/uefi-x86_64/run.sh --product       # Q-9: (hạ protected mode) shell> … halt rc 0
bash test/boot/run-aarch64.sh --firmware uefi   # ok 1..3
bash test/boot/run-x86_64.sh  --firmware uefi   # ok 1..3
bash test/boot/product-aarch64.sh               # hồi quy -kernel: checks=10 fails=0
bash test/boot/product-x86_64.sh                # hồi quy -kernel: checks=11 fails=0
```

T0 host (không QEMU): `cargo test` trong `boot/uefi-x86_64`, `boot/uefi-aarch64`;
`cargo test --manifest-path kernel/Cargo.toml -p vifast-plat-aarch64 -p vifast-plat-x86_64`.

`./bin/vifast check` → **PASS** (`v2 check: PASS`) — gồm luật máy K6 sau khi `git add` (log trong
`scope=` phải ở git index) và sau khi bỏ số đo khỏi prose của report (đưa vào `scope=`). Lượt
`check` **đầu** đỏ đúng luật này vì report + log scope còn untracked và prose có số đo — đã sửa,
không nới luật và không tắt bước nào.

## 6. Vì sao phép kiểm mới **có răng** (không chỉ "script con nói PASS")

Runner không tin rc của `run.sh --product`; nó đọc log serial của **khách** và đòi từng dòng do
kernel/shell in: `# bootinfo: … source=uefi` (chứng minh kernel đọc bảng nhớ UEFI chứ không phải
`absent`), `# core:` + `# shell: up` (đường sản phẩm thật), `shell>`, `# shell: help cmds=`,
`# shell: echo KT406`, `# shell: ps n=`, `# shell: exit code=0`, halt **đúng một** dòng, và
**không** có `# shell fail:`. Nếu stub chỉ nhảy vào rác hoặc kernel dừng trước shell, log thiếu
các dòng đó ⇒ `not ok 3`.

## 7. Nợ / giới hạn (ghi thẳng)

- **aarch64: trang bàn giao là `EfiLoaderData`, không phải `EfiReservedMemoryType`** (AAVMF từ
  chối `AllocateAddress` + reserved). Bất biến "không bị ghi đè" giữ bằng **bố cục** (trang nằm
  dưới ảnh, ngoài mọi vùng kernel ghi) và bằng việc kernel đọc **trước** khi bật MMU — không có
  bằng chứng "hệ điều hành khác cũng tôn trọng reserved". Khi đổi AAVMF, thử lại reserved.
- **x86_64: handoff trang reserved cấp `AllocateAnyPages`** (địa chỉ đo được trong log). Kernel
  không cấp phát vùng RAM sau ảnh nên không có tranh chấp; nếu sau này kernel thêm frame allocator
  trên toàn bộ bảng nhớ thì phải reserve/copy theo đúng bất biến D2-260.
- **Ca `--product` gõ lệnh sau khi thấy `shell>`** (poll 50 ms). Shell có ngân sách `yield` hữu
  hạn khi ring rỗng; trên máy rất chậm vẫn có thể đua. Đây là cùng rủi ro đã có ở
  `test/boot/product-*.sh`; nếu flake, hướng sửa là gửi khi thấy `# uart: … ok=1` (ring đã sẵn).
- **QEMU ca product dùng `-m 256`** (selftest/`-kernel` dùng 128M) để chứa ảnh + bảng trang; khác
  biệt được ghi trong `run.sh`, không đổi ngưỡng nào của cổng.
- **Chưa chạy T1/T2** trong task này (theo phân công); bằng chứng ở đây là T0 + boot thật
  QEMU + runner `--firmware uefi` đầy đủ (gồm ca âm).
- `# shell: exit code=0 …` của x86_64 ghi `echo=0` dù log có `# shell: echo KT406` — bộ đếm của
  chương trình U-mode (đã có trước Q-9); phép kiểm dùng **dòng in** `# shell: echo KT406`,
  không dùng bộ đếm này.
