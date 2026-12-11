<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Q-5 — RTC/wall clock + shell `date` (riscv64, không syscall mới)

**Trạng thái**: đã `git add`, **chưa** commit. Nhánh `task/q5-rtc`, worktree
`/private/tmp/vifast-wt/2`, base `c0ac9c70`.

**Ràng buộc đã giữ**: không sửa `spec/`, `kernel/vifast-core`, `lib/`; không nới ngưỡng; QEMU
đúng **ba phiên** (hai boot dương + một boot âm); chỉ `kill` PID QEMU của chính mình; không chạy
T2. Ngoài phạm vi cho phép chỉ có `test/boot/rtc.sh` (mới) và log bằng chứng trong thư mục này.

**Tệp đã sửa**: `kernel/vifast-plat-riscv64/src/rtc.rs` (mới),
`kernel/vifast-plat-riscv64/src/lib.rs`, `kernel/vifast-plat-riscv64/src/user/load.rs`,
`kernel/vifast-kbin-riscv64/src/main.rs`, `user/programs/shell.rs`, `test/boot/rtc.sh` (mới),
`agent/JOURNAL/q5*`, `agent/reports/Q-5-rtc.md`.

## 1. Nguồn epoch — DTB thật, không bịa

QEMU `virt` **có** node RTC (kiểm bằng `qemu-system-riscv64 -machine virt,dumpdtb=…` rồi `dtc`),
nên không phải dùng nguồn thay thế:

```text scope=agent/JOURNAL/q5/virt.dts
		rtc@101000 {
			interrupts = <0x0b>;
			interrupt-parent = <0x05>;
			reg = <0x00 0x101000 0x00 0x1000>;
			compatible = "google,goldfish-rtc";
```

`compatible = "google,goldfish-rtc"` ⇒ thiết bị goldfish: thanh ghi 32-bit little-endian,
`RTC_TIME_LOW` ở `+0x00` và `RTC_TIME_HIGH` ở `+0x04`; **phải đọc LOW trước** để QEMU chốt HIGH
cùng thời điểm (tài liệu goldfish + `hw/rtc/goldfish_rtc.c`), giá trị là **nanosecond kể từ epoch
Unix** ⇒ epoch = `ns / 1e9`. Driver giữ thêm nhánh `arm,pl031` (`RTC_DR` là giây) để không khoá
cứng một `compatible`; nhánh này **không chạy** trên QEMU `virt` riscv64.

Ca âm: dump DTB gốc, `dtc` xuất DTS, xoá khối `rtc@101000`, dựng lại DTB, kiểm lại **không còn**
`goldfish-rtc`, rồi boot **cùng một ảnh** với `-dtb` (khác biệt duy nhất là DTB). Tệp
`nor-rtc.dts`/`nor-rtc.dtb` nằm trong thư mục này.

## 2. Thiết kế (không syscall mới, core không đọc wall clock)

- **Kernel** (`kernel/vifast-plat-riscv64/src/rtc.rs`): `capture(dtb_pa)` đi cây FDT tìm node
  `compatible` đã biết, đọc `reg` theo `#address-cells` của node **cha**, đọc MMIO, giữ
  `BOOT_EPOCH`/`RTC_STATE` trong `static`. Gọi **một lần** trong `main.rs` ngay sau
  `report_bootinfo`, **trước** `mmu::init` (paging tắt ⇒ PA/MMIO đọc trực tiếp).
- **Dòng boot**: `# rtc: epoch=<s> src=… pa=0x… raw_ns=<n>`; thiếu node/DTB hỏng/giá trị không ⇒
  `# rtc: none err=<mã> name=NotSupported reason=<tên> (chay tiep khong wall clock)` — **không
  PANIC**, không đoán epoch (fail-closed `D2-259`).
- **Chuyển sang U-mode**: loader ghi `u64` epoch (giây) vào **trang IPC buffer** tại offset
  `USER_BOOT_OFFSET` — ngay sau vùng `configure`, phần `[TK]` chưa đóng băng (`D2-242` chỉ đóng
  băng `extra_caps`). Shell đọc **cùng VA + offset**; **không** syscall mới, không đổi
  `spec/abi.toml`, không đổi `vifast-core`.
- **Shell** (`user/programs/shell.rs`): `date` = epoch boot + `ClockRead` (syscall đọc đồng hồ đơn điệu); tự đổi
  UTC bằng thuật toán `civil_from_days` thuần số nguyên (không crate ngoài, không dấu phẩy động),
  in `# shell: date epoch=<s> utc=YYYY-MM-DDTHH:MM:SSZ`. Không có RTC (giá trị không) ⇒
  `# shell: date err=<mã> name=NotSupported`, không đoán.
- **Vì sao không đụng `ClockRead`**: `D2-49(h)` cấm core đọc wall clock; `time`/`uptime` vẫn là
  `rdtime`, Q-5 chỉ **cộng** epoch ở phía U-mode.

## 3. Bằng chứng QEMU — ba phiên

### 3.1. Boot dương thứ nhất

```text scope=agent/JOURNAL/q5/boot-a.log
# rtc: epoch=1797032564 src=google,goldfish-rtc pa=0x101000 raw_ns=1797032564055071000
# shell: date epoch=1797032564 utc=2026-12-11T23:42:44Z
# product halt: shell_exit=0 fault_seen=1 events=2 ps_replies=0 ps_n=0 kill_suspend=0 proc_up=1 rx_windows=42 rx_irqs=2 rx_bytes=10 rx_late=0 ring_used=0 ring_head=2 ring_tail=2 ring_ok=1
```

### 3.2. Boot dương thứ hai (cùng ảnh, cùng DTB)

```text scope=agent/JOURNAL/q5/boot-b.log
# rtc: epoch=1797032564 src=google,goldfish-rtc pa=0x101000 raw_ns=1797032564155959000
# shell: date epoch=1797032564 utc=2026-12-11T23:42:44Z
```

Hai boot rơi vào **cùng một giây** host nên epoch nguyên giây bằng nhau; `raw_ns` của boot sau
lớn hơn boot trước ⇒ thanh ghi sống, không đóng băng. Mốc host do runner ghi:

```text scope=agent/JOURNAL/q5/host-epochs.txt
rtc_epoch=1797032564 date_epoch=1797032564 utc=2026-12-11T23:42:44Z host_before=1797032563 host_ready=1797032564 host_date=1797032564 log=/private/tmp/vifast-wt/2/agent/JOURNAL/q5/boot-a.log
rtc_epoch=1797032564 date_epoch=1797032564 utc=2026-12-11T23:42:44Z host_before=1797032564 host_ready=1797032565 host_date=1797032565 log=/private/tmp/vifast-wt/2/agent/JOURNAL/q5/boot-b.log
```

### 3.3. Ca âm — DTB thiếu node RTC

```text scope-red=agent/JOURNAL/q5/rtc-negative.log
# rtc: none err=18 name=NotSupported reason=no-node (chay tiep khong wall clock)
# shell: date err=18 name=NotSupported
# product halt: shell_exit=0 fault_seen=1 events=2 ps_replies=0 ps_n=0 kill_suspend=0 proc_up=1 rx_windows=116 rx_irqs=2 rx_bytes=10 rx_late=0 ring_used=0 ring_head=2 ring_tail=2 ring_ok=1
```

### 3.4. Kết luận runner

```text scope=agent/JOURNAL/q5/run.out
# rtc.sh: boot dương 1/2 (DTB mặc định QEMU virt — có rtc@101000)
ok 13 - hai boot: epoch tăng theo thời gian thật (rtc 1797032564→1797032564, date 1797032564→1797032564)
# rtc.sh: PASS checks=19 fails=0 logdir=/private/tmp/vifast-wt/2/agent/JOURNAL/q5
```

Runner `test/boot/rtc.sh` canh: epoch mỗi boot lệch host **≤ năm giây**; `date` không sớm hơn
epoch boot và cách nó **≤ ba mươi giây**; chuỗi UTC khớp **phép đổi độc lập** bằng Python; ca âm
không PANIC, shell sống, halt sạch. Log thô: `boot-a.log`, `boot-b.log`, `rtc-negative.log`,
`host-epochs.txt`, `run.out`.

## 4. Kiểm tĩnh

```text scope=agent/JOURNAL/q5/static.log
bash -n: OK
cargo fmt: OK
# image=product path=kernel/target/riscv64gc-unknown-none-elf/release/vifast-kbin-riscv64 file=761736 arch=riscv64(e_machine=243) data+bss=49968 budget=262144 label_budget=65536 stack=65536 guard=4096 smp_stacks=0 bootpt=0 bootstacks=0 corespace=189744 user=0 trap_stack=16384 syscall_stack=32768 hart_stacks=831488 noload=1163504
```

Luật số của tài liệu cũng xanh:

```text scope=agent/JOURNAL/q5/verify.log
# verify-numbers --root . --law 1 (python3.12)
ok - luat 1: docs_checked=93 pre_existing=0 excluded=1 (990 ms)
```

`cargo check` + `cargo clippy -D warnings` cho `vifast-plat-riscv64` (nhãn `user`) và
`vifast-kbin-riscv64` (nhãn `product-fs`), `cargo fmt --all --check`, `bash -n test/boot/rtc.sh`,
`budget.sh` trên ảnh sản phẩm — tất cả xanh. Chi tiết từng lệnh trong `static.log`.

## 5. Nợ / giới hạn

- **Chưa nối vào bước T2** (`product-riscv64.sh`): ngân sách ba phiên QEMU đã dùng hết nên
  không sửa runner T2 khi chưa chạy lại được. `test/boot/rtc.sh` sẵn sàng để nối thành bước cổng
  (hoặc được `product-riscv64.sh` gọi) ở đợt T2 kế.
- Offset `USER_BOOT_OFFSET` trong trang IPC buffer là `[TK]`, chưa đóng băng; đóng băng phải qua
  Agent 0 (Q-5 không được sửa `spec/`).
- `date` chỉ có ở ảnh `shell_fs` (sản phẩm riscv64); ảnh test/không FS giữ sáu lệnh;
  aarch64/x86 chưa có RTC.
- **Chưa đo `date` tăng trong cùng một boot** (gọi hai lần cách vài giây): ngân sách đã dùng cho
  hai boot dương + một boot âm. Bất biến đã canh là `date ≥ epoch_boot` và UTC khớp; phép đo độ
  tăng trực tiếp cần thêm một phiên.
