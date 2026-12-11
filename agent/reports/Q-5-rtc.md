<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Q-5 — RTC/wall clock + shell `date` trên QEMU riscv64, không syscall mới

**Trạng thái**: đã `git add`, **chưa** commit. Nhánh `task/q5-rtc`, worktree
`/private/tmp/vifast-wt/2`, base `c0ac9c70`. Không sửa `spec/`, `kernel/vifast-core`, `lib/`.

**Ngân sách QEMU**: ba phiên boot — hai boot dương và một boot âm; `dumpdtb` chỉ sinh DTB cấu
hình nên không tính là boot. Log đầy đủ: `agent/JOURNAL/q5/` (nhật ký: `agent/JOURNAL/q5-rtc.md`).

## 1. Kết luận

- **Nguồn epoch là thiết bị thật, không phải hằng**: kernel đọc node RTC của **DTB** QEMU
  `virt` (`compatible = "google,goldfish-rtc"`, `reg` tại `0x101000`) đúng một lần lúc boot,
  trước `mmu::init`; DTB hỏng/thiếu node ⇒ fail-closed, không đoán.
- **Shell `date` không mở ABI**: epoch boot được loader ghi vào vùng chưa dùng của trang IPC
  buffer; lệnh `date` cộng thêm `ClockRead` (syscall đọc đồng hồ đơn điệu) rồi tự đổi UTC. Core, `spec/`, `lib/`
  không đổi một byte; `ClockRead` vẫn là `rdtime` (`D2-49(h)` giữ nguyên).
- **Hai boot dương**: mỗi epoch khớp giờ host trong khoảng năm giây; chuỗi UTC khớp phép đổi
  độc lập; `raw_ns` của boot sau lớn hơn boot trước nên thanh ghi **không đóng băng**.
- **Ca âm**: DTB bị xoá node RTC ⇒ kernel in dòng `# rtc: none` kèm mã `NotSupported`;
  shell in dòng lỗi có tên, **không PANIC**; shell còn sống và halt sạch.

## 2. Nguồn epoch (DTB thật của QEMU `virt`)

`qemu-system-riscv64 -machine virt,dumpdtb=…` cho node RTC dưới `/soc`:

```text scope=agent/JOURNAL/q5/virt.dts
		rtc@101000 {
			interrupts = <0x0b>;
			interrupt-parent = <0x05>;
			reg = <0x00 0x101000 0x00 0x1000>;
			compatible = "google,goldfish-rtc";
```

Goldfish đếm **nanosecond**; tài liệu thiết bị và `hw/rtc/goldfish_rtc.c` yêu cầu đọc
`RTC_TIME_LOW` **trước** (QEMU chốt HIGH cùng thời điểm) rồi `RTC_TIME_HIGH`. Driver cũng nhận
`arm,pl031` (thanh ghi `RTC_DR` là giây) để không khoá cứng một `compatible`; QEMU `virt` riscv64
không có node này nên nhánh đó không chạy trong phép đo.

Ca âm sinh DTB bằng `dtc`: dump DTB gốc, xoá khối `rtc@101000`, dựng lại DTB, kiểm lại **không
còn** chuỗi `goldfish-rtc` rồi mới boot cùng **một ảnh** (khác biệt duy nhất là DTB). Tệp
`nor-rtc.dts`/`nor-rtc.dtb` nằm trong `agent/JOURNAL/q5/`.

## 3. Mã đã sửa (đường dẫn + dòng)

| Tệp | Nội dung |
|---|---|
| `kernel/vifast-plat-riscv64/src/rtc.rs` (mới) | `capture` (`kernel/vifast-plat-riscv64/src/rtc.rs:122`) dò FDT, đọc MMIO, giữ static; `write_log` (`kernel/vifast-plat-riscv64/src/rtc.rs:145`) in dòng `# rtc:`; `write_user_boot` (`kernel/vifast-plat-riscv64/src/rtc.rs:171`) ghi epoch vào IPC buffer; `find_rtc_node` (`kernel/vifast-plat-riscv64/src/rtc.rs:259`) đi cây FDT có `#address-cells` của node cha |
| `kernel/vifast-plat-riscv64/src/lib.rs:152` | mở `pub mod rtc` |
| `kernel/vifast-kbin-riscv64/src/main.rs:106` | gọi `capture` + `write_log` ngay sau `report_bootinfo`, **trước** `mmu::init` |
| `kernel/vifast-plat-riscv64/src/user/load.rs:220` | loader ghi epoch vào offset `USER_BOOT_OFFSET` của trang IPC buffer vừa zero |
| `user/programs/shell.rs:321` | `cmd_date`: epoch boot + `ClockRead`, tự đổi UTC (`utc_parts` `user/programs/shell.rs:276`), in `# shell: date epoch=… utc=…Z` |
| `user/programs/shell.rs:181` | `CMDS` của ảnh `shell_fs` tăng thêm một (`date`), `help`/`up` liệt kê `date` |
| `test/boot/rtc.sh` (mới) | runner ba phiên: hai boot dương + một boot âm; canh host, UTC độc lập, không PANIC |

Chuyển epoch sang U-mode dùng vùng đuôi chưa dùng của trang IPC buffer — ngay sau vùng
`configure`, vùng `[TK]` chưa đóng băng (`spec/abi.toml` `[ipc_buffer]`,
`D2-242` chỉ đóng băng `extra_caps`). Không syscall mới, không đổi bố cục ABI đã đóng băng.

## 4. Bằng chứng QEMU

### 4.1. Boot dương thứ nhất — epoch đọc từ DTB, `date` khớp host và UTC

```text scope=agent/JOURNAL/q5/boot-a.log
# rtc: epoch=1797032564 src=google,goldfish-rtc pa=0x101000 raw_ns=1797032564055071000
# shell: up cmds=help/echo/ps/wait/kill/ls/cd/pwd/cat/write/time/uptime/date/sync/stat/truncate/jobs/mkdir/rm/mv/ln/fsck/uname/free/df/loop/exit
# shell: date epoch=1797032564 utc=2026-12-11T23:42:44Z
# product halt: shell_exit=0 fault_seen=1 events=2 ps_replies=0 ps_n=0 kill_suspend=0 proc_up=1 rx_windows=42 rx_irqs=2 rx_bytes=10 rx_late=0 ring_used=0 ring_head=2 ring_tail=2 ring_ok=1
```

### 4.2. Boot dương thứ hai — cùng ảnh, cùng DTB; `raw_ns` tiến, epoch vẫn khớp host

```text scope=agent/JOURNAL/q5/boot-b.log
# rtc: epoch=1797032564 src=google,goldfish-rtc pa=0x101000 raw_ns=1797032564155959000
# shell: date epoch=1797032564 utc=2026-12-11T23:42:44Z
# product halt: shell_exit=0 fault_seen=1 events=2 ps_replies=0 ps_n=0 kill_suspend=0 proc_up=1 rx_windows=39 rx_irqs=2 rx_bytes=10 rx_late=0 ring_used=0 ring_head=2 ring_tail=2 ring_ok=1
```

Hai boot rơi vào **cùng một giây** đồng hồ host nên epoch nguyên giây bằng nhau; `raw_ns` của
boot sau lớn hơn boot trước nên phép đọc là sống, không phải hằng đóng băng. Bản ghi mốc host
của runner:

```text scope=agent/JOURNAL/q5/host-epochs.txt
rtc_epoch=1797032564 date_epoch=1797032564 utc=2026-12-11T23:42:44Z host_before=1797032563 host_ready=1797032564 host_date=1797032564 log=/private/tmp/vifast-wt/2/agent/JOURNAL/q5/boot-a.log
rtc_epoch=1797032564 date_epoch=1797032564 utc=2026-12-11T23:42:44Z host_before=1797032564 host_ready=1797032565 host_date=1797032565 log=/private/tmp/vifast-wt/2/agent/JOURNAL/q5/boot-b.log
```

### 4.3. Ca âm — DTB thiếu node RTC: fail-closed, không PANIC

```text scope-red=agent/JOURNAL/q5/rtc-negative.log
# rtc: none err=18 name=NotSupported reason=no-node (chay tiep khong wall clock)
# shell: date err=18 name=NotSupported
# product halt: shell_exit=0 fault_seen=1 events=2 ps_replies=0 ps_n=0 kill_suspend=0 proc_up=1 rx_windows=116 rx_irqs=2 rx_bytes=10 rx_late=0 ring_used=0 ring_head=2 ring_tail=2 ring_ok=1
```

Kết luận của runner (mười chín phép kiểm, không đỏ):

```text scope=agent/JOURNAL/q5/run.out
# rtc.sh: PASS checks=19 fails=0 logdir=/private/tmp/vifast-wt/2/agent/JOURNAL/q5
```

## 5. Kiểm tĩnh

```text scope=agent/JOURNAL/q5/static.log
bash -n: OK
cargo fmt: OK
# image=product path=kernel/target/riscv64gc-unknown-none-elf/release/vifast-kbin-riscv64 file=761736 arch=riscv64(e_machine=243) data+bss=49968 budget=262144 label_budget=65536 stack=65536 guard=4096 smp_stacks=0 bootpt=0 bootstacks=0 corespace=189744 user=0 trap_stack=16384 syscall_stack=32768 hart_stacks=831488 noload=1163504
```

Ngoài ra luật số của tài liệu xanh trên toàn bộ tài liệu đích:

```text scope=agent/JOURNAL/q5/verify.log
# verify-numbers --root . --law 1 (python3.12)
ok - luat 1: docs_checked=93 pre_existing=0 excluded=1 (990 ms)
```

`cargo check`/`cargo clippy -D warnings` cho `vifast-plat-riscv64` (nhãn `user`) và
`vifast-kbin-riscv64` (nhãn `product-fs`), `cargo fmt --all --check`, `bash -n test/boot/rtc.sh`,
và `budget.sh` trên ảnh sản phẩm đều xanh. Dòng danh tính bản dựng của lần boot (`dirty` bật vì cây chưa commit — đúng trạng thái bàn giao):

```text scope=agent/JOURNAL/q5/boot-a.log
# build: algo=kt134-v6 inputs=c0750201a7eaf562 dirty=1
```

## 6. Nợ và giới hạn

- **Chưa nối vào bước T2** `product-riscv64.sh`: Q-5 đã dùng hết ngân sách ba phiên QEMU nên
  không sửa runner T2 khi chưa chạy lại được. `test/boot/rtc.sh` đã sẵn sàng để nối thành một
  bước cổng (hoặc gọi từ `product-riscv64.sh`) khi có đợt T2.
- **Vùng IPC buffer offset `USER_BOOT_OFFSET` là `[TK]`**, chưa đóng băng; đóng băng cần Agent 0
  quyết định (không tự sửa `spec/`).
- **`date` chỉ có ở ảnh có `shell_fs`** (sản phẩm riscv64). Ảnh test/không FS giữ sáu lệnh (kỳ vọng `help cmds=` của harness không đổi);
  aarch64/x86 chưa có RTC nên không mở lệnh này.
- **Chưa đo `date` tăng trong cùng một boot** (hai lần gọi cách nhau vài giây): ngân sách ba phiên
  đã dùng cho hai boot dương + một boot âm. Phần cộng `ClockRead` đã nằm trong `cmd_date` và được
  canh bằng bất biến `date ≥ epoch_boot`; một boot thứ tư sẽ đo trực tiếp độ tăng.
- QEMU `virt` **có** node RTC nên không phải dùng nguồn thay thế; nhánh `arm,pl031` chỉ là dự
  phòng chưa có phép đo phần cứng tương ứng.
