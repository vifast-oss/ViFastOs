<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Nhật ký `KT-726` (Q-6) — `PowerControl` cho phép U-mode tự tắt/khởi động lại máy QEMU riscv64

Worktree `/private/tmp/vifast-wt/1`, nhánh `task/q6-power`, base `96fcff38`. **Đã `git add`,
chưa commit.** Không chạy `gate --fast` (T2) / `nightly` — chúng thuộc lead sau khi hợp nhất
(xem §8 nợ).

## 1. Phạm vi được duyệt (`D2-362`)

A0 duyệt: mở **đúng** mục `PowerControl` (id `16`) trong `spec/abi.toml` cho `SystemOff`/
`SystemReset`; **không** đổi op/err/layout nào khác; ca âm thiếu cap ⇒ `NotSupported`, không
PANIC; DoD `shutdown` ⇒ QEMU exit `0` sau `# power: off ok`; `reboot` ⇒ **2** dòng
`# k3 image=product`; runner tự dọn QEMU.

## 2. Thay đổi `spec/abi.toml` (đúng một mục)

`PowerControl` (16), trước: `stability = "reserved"`, `unsupported = true`, ba method
(`HartOffline`/`HartOnline`/`Suspend`) đều `unsupported`. Sau:

| method | tên | trạng thái |
|---:|---|---|
| 0 | `HartOffline` | giữ nguyên tên/số, `unsupported = true`, `install_at = "P1"` |
| 1 | `HartOnline` | giữ nguyên tên/số, `unsupported = true`, `install_at = "P1"` |
| 2 | `Suspend` | giữ nguyên tên/số, `unsupported = true`, `install_at = "P1"` |
| 3 | `SystemOff` | **ĐÃ CÀI** (không còn `unsupported`/`install_at`) |
| 4 | `SystemReset` | **ĐÃ CÀI** (không còn `unsupported`/`install_at`) |

`stability` `"reserved"` → `"core"` (cùng khuôn `IOSpace` của `KT-419b`: object đã cài thì lên
`core`, method chưa cài giữ `unsupported`). **Không** đụng `[syscall]`, `[errors]`,
`[object_size]`, `[method_signature]`, `[boot_caps]`, `[calling.*]`, `[ipc_buffer]`.

Sinh lại bằng `./bin/vifast-gen` (không sửa tay): `lib/vifast-abi/src/generated.rs`
(`CORE_OBJECTS` 14 → 15, `RESERVED_OBJECTS` 2 → 1, `POWERCONTROL_METHODS` 3 → 5,
`POWERCONTROL_SYSTEMOFF = 3`, `POWERCONTROL_SYSTEMRESET = 4`) + `docs/abi.md` (dòng 16 `core`).

### Hai máy kiểm ABI phải cập nhật theo spec (không phải "nới lưới")

`D2-362` chỉ nêu `spec/` + `kernel/` + `shell.rs` + `test/boot/**` + `docs/guides/**`, nhưng hai
máy kiểm **đọc chính spec** và pin danh sách cũ, nên **không thể** xanh nếu không cập nhật (đây
là bản sửa hợp đồng theo spec đã duyệt, không phải sửa kỳ vọng harness để lấy xanh):

| tệp | sửa |
|---|---|
| `test/abi/check_abi.py` | `CORE_OBJECTS`/`CORE_IDS` thêm `PowerControl` (16); pin `CORE_OBJECTS … 15`/`RESERVED_OBJECTS … 1`; thêm khối `power_installed` (SystemOff/SystemReset **đã cài**) và đưa ba method cũ vào danh sách "chưa cài" (`install_at = "P1"`) |
| `test/abi/check_reserved.py` | `RESERVED` chỉ còn `VCpu`; thêm `POWER_PENDING` + khối 3b canh `PowerControl` (`stability = "core"`, ba method cũ vẫn `unsupported` + `install_at = "P1"`, 3/4 **không** được `unsupported`); hai ca âm mới trong `--selftest` |
| `lib/vifast-abi/src/lib.rs` (test host) | pin `RESERVED_OBJECTS.len()` 2 → 1, thêm `PowerControl` vào danh sách object lõi, khẳng định nó **không** còn trong reserved |

`check_abi.py --file spec/abi.toml` PASS, `check_reserved.py` PASS, `--selftest` **7/7**,
`./bin/vifast-gen --check` PASS (log: `agent/JOURNAL/q6/abi-check.log`).

### `./bin/vifast check` (bắt buộc sau khi sửa `spec/`) — kết quả thật

Lượt chạy: 58 bước **OK**, **1 bước FAIL** = `api boundary (KT-241)`. Bước đó **từ chối chạy**
(exit 2, fail-closed) vì tệp nó tạm chèn probe (`kernel/vifast-core/src/lib.rs`) đang là thay đổi
**staged chưa commit** — đúng cơ chế "tệp đã bẩn ⇒ không ghi đè" của `tools/check-api-boundary.py`
(`KT-241`); luật ratchet `B1.1` của chính bước đó in **XANH** (0 vi phạm). Đây là hệ quả của chỉ
đạo **stage, không commit**, không phải lỗi mã: trên cây đã commit của lead, bước này phải chạy
lại (ghi ở §8). Toàn bộ log: `agent/JOURNAL/q6/check.log` (thời gian tổng ~309 s).

## 3. Core (`kernel/vifast-core`)

- `src/invoke_power.rs` (**mới**, ~190 dòng): `dispatch(m, tcb, slot, raw_info, mrs, env)` —
  `MessageInfo::unpack` → `label`; `trace_push` (`D2-09`), từ chối chuyển cap trong message;
  arity `length != 0` ⇒ `InvalidArgument` 5; **cap-check fail-closed**: cap sống, `c.ty ==
  ObjType::PowerControl`, có `RIGHT_WRITE`, nếu thiếu ⇒ `NotSupported` **18** + tăng
  `denied_count()`; method 0/1/2 hoặc label lạ ⇒ 18; 3/4 ⇒ `env.power(PowerAction::{Off,Reset})`.
  Core **không** chạm MMIO/SBI (`D2-83`).
- `src/syscall.rs`: (a) `pub enum PowerAction { Off, Reset }` + hook
  `SyscallEnv::power(&mut self, PowerAction) -> Result<(), u64>` **thân mặc định = `NotSupported`
  18** (mọi `impl` cũ biên dịch nguyên văn); (b) nhánh syscall `0 Call`: cap `PowerControl` đi
  **thẳng** vào `invoke_power::dispatch`, mọi object khác giữ nguyên đường `invoke::dispatch`.
  Vì sao route ở `syscall.rs`: `D2-362` **không** cho sửa `invoke.rs` (bảng danh sách trắng
  ~15 nhánh), nên `PowerControl` có nhánh riêng ngay tại điểm `Call` phân loại theo `cap_type_at`.
- `src/lib.rs`: `pub mod invoke_power;`.
- `src/error.rs`: `ObjType::is_core()` bỏ `PowerControl` khỏi nhánh loại trừ (spec đã `core`) ⇒
  `Machine::add_kernel_object(ObjType::PowerControl)` hợp lệ; `retype` vẫn từ chối (PowerControl
  không có `fixed_size`) nên cap **chỉ** kernel dựng được — đúng khuôn `IrqControl` (`D2-269` Q2).
- `src/invoke_power_tests.rs` (**mới**, 10 ca host): hai method giao đúng
  `PowerAction`; thiếu `RIGHT_WRITE` ⇒ 18 (hook **không** chạy); sai loại cap ⇒ 18; ba method cũ
  ⇒ 18; label lạ ⇒ 18; thừa tham số ⇒ 5; **không có hook** (mặc định trait) ⇒ 18 (ca âm "ảnh
  không shell/cap" ở mức core); mã lỗi hook đi nguyên về user; `denied_count()` tăng.

## 4. Platform (`kernel/vifast-plat-riscv64`)

- `src/syscall_env.rs` (**mới**): `power_off()` / `power_reset()` — in marker
  `# power: off ok` / `# power: reset ok` **trước** khi ghi (ghi xong QEMU thoát ngay, byte in
  sau đó có thể mất), rồi ghi `sifive,test` tại `0x0010_0000`: `0x5555` = tắt, `0x7777` = reset.
  Dự phòng **SBI SRST** (`EID 0x53525354`, `FID 0`, `a0 = 0` shutdown / `a0 = 1` cold reboot);
  SBI trả lỗi ⇒ in dòng **có tên** `# power: <off|reset> err=no-device` + `Err(NotSupported)` —
  fail-closed, không PANIC (D2-53 Q11). Địa chỉ thiết bị lấy **một nguồn** từ
  `vifast_plat_common::resources::TEST_PAGE`.
- `src/lib.rs`: `pub mod syscall_env;`.
- `src/mmu.rs` (`map_mmio`): map thêm leaf **4 KiB Device RW NX** cho `sifive,test` — trước đây
  S-mode không có mapping nào ở `0x0010_0000`, ghi vào là page-fault ⇒ **bắt buộc** phải map mới
  ghi được từ kernel. Một leaf, không đụng leaf UART/PLIC/PCIe.
- `src/user/mem.rs`: `impl SyscallEnv for UserMemAccess` thêm `fn power(...)` gọi
  `crate::syscall_env::{power_off,power_reset}`.

**Lệch phạm vi `D2-362` (ghi rõ)**: `D2-362` liệt kê `kernel/vifast-plat-riscv64/src/{lib,syscall_env}.rs`,
nhưng riscv64 **không có** `syscall_env.rs` trước task này — `impl SyscallEnv for UserMemAccess`
nằm ở `src/user/mem.rs` (tách `KT-342b` cho trần R1). Vì vậy: `syscall_env.rs` được tạo **đúng
tên** như quyết định (chứa toàn bộ logic thiết bị/SBI), và `user/mem.rs` chỉ thêm **một** method
uỷ nhiệm (hook của trait). Không có cách nào khác để trait hook có thân trên kiến trúc này.

## 5. Kernel image (`kernel/vifast-kbin-riscv64`)

- `src/proc_abi.rs`: `pub const POWER_CTRL_SLOT: usize = 52;` (ô trống đầu tiên sau bố cục cũ:
  `0..14`, `18/21/22/28/30..34`, `35..39` boot caps v3, `44` Notification UART, `45..48` net/blk,
  `51` Frame buffer; cnode gốc 64 ô).
- `src/proc_rt.rs` (`build_rig`): `add_kernel_object(ObjType::PowerControl)` + `root_cap` +
  `put_cap(root, POWER_CTRL_SLOT, …)` cho **mọi** ảnh sản phẩm có shell.

**Lệch phạm vi `D2-362` (ghi rõ)**: danh sách A0 duyệt không có `proc_rt.rs`/`proc_abi.rs`, nhưng
**không tệp nào trong danh sách** cấp được cap cho tiến trình shell (`UserMemAccess` không dựng
được cap; `Untyped.Retype` từ chối `PowerControl`). Không có cap ⇒ không có đường invocation ⇒
DoD "ca âm thiếu cap" vô nghĩa. Hai tệp trên chỉ nhận **một** khối 4 dòng + **một** hằng, không
đổi hành vi ảnh nào khác (0 feature mới).

## 6. Shell (`user/programs/shell.rs`)

- `shutdown` → in `# shell: power off ok` rồi `Call(ô 52, label 3)`; `reboot` → in
  `# shell: power reboot ok` rồi `Call(ô 52, label 4)`; syscall trả lỗi ⇒ in
  `# power: <off|reboot> err=<mã>` (không PANIC).
- Cả hai lệnh **chỉ** trong nhánh `#[cfg(shell_fs)]` (ảnh sản phẩm) ⇒ ảnh test/không FS vẫn
  `# shell: help cmds=6`, kỳ vọng `ktest.sh`/`run-x86_64.sh`/`run-aarch64.sh` **không** đổi.
  `CMDS` nhánh `shell_fs` nền `29 → 31`; `help`/banner `up cmds=` thêm `shutdown`/`reboot`.

## 7. Test

- `test/boot/power.sh` (**mới**): dựng `product-all` (+ ảnh ca âm **không** feature sản phẩm),
  boot QEMU **không** `-no-reboot`, FIFO làm stdin (chờ evidence của khách, không `sleep` mù).
  Ba ca: `shutdown`, `reboot`, `--negative no-shell`. Deadline **có tên**
  (`BOOT_TIMEOUT_S`/`POWER_TIMEOUT_S`/`REBOOT_TIMEOUT_S`) + **luôn** `kill <pid>` + `wait` +
  đóng FIFO + xoá tệp tạm (không `pkill -f qemu-system`).
- Kết quả lượt chạy thật: **17/17 ok, đỏ=0** — log `agent/JOURNAL/q6/power-run.log`; log QEMU:
  `agent/JOURNAL/q6/{shutdown,reboot,negative-no-shell}.log`.
- `cargo test -p vifast-core`: **320 passed** (310 cũ + 10 ca `invoke_power`) — log
  `agent/JOURNAL/q6/core-test.log`.

## 8. Nợ / việc còn lại (có tên)

1. **Nối `power.sh` vào T2** (bước id mới, `GATE_FAST_EXTRA_EXPECTED` + extras) — task này chỉ
   tạo runner; nối cổng đổi số bước T2 nên để lead quyết cùng đợt T2 #29 (`D2-362` mục 3).
2. **`nightly --core` #3 + T2 #29** phải chạy lại vì fingerprint kernel **đổi** (thêm module +
   leaf MMU + hằng proc_abi) — ngoài ngân sách/khung của sub-agent này.
2b. **`api boundary (KT-241)`** của `./bin/vifast check` phải chạy lại trên cây **đã commit**
   (nó fail-closed khi tệp nó chèn probe còn bẩn) — cùng lượt với T2 #29.
3. **Đường "không có thiết bị"** ở mức **ảnh**: `power_off/power_reset` chỉ tới nhánh
   `err=no-device` khi SBI SRST cũng lỗi — trên QEMU `virt` không xảy ra và **không** thêm feature
   `mut-*` (KT-403 r2: đột biến do `mutants.py` lật trên bản sao, không khai feature). Bằng chứng
   "thiếu cap/hook ⇒ `NotSupported` 18" hiện có ở **mức core** (10 ca host) + ca âm ảnh
   không-shell (0 PANIC, 0 dòng `# power:`).
4. `spec/abi.toml` vẫn `status = "APPROVED"`: thay đổi này chỉ hợp lệ **khi có** `D2-362` — nếu
   lead đổi ý về hình dạng spec (ví dụ đặt `SystemOff`/`SystemReset` ở method khác) thì phải sửa
   lại cả ba tệp pin + `invoke_power.rs` + `shell.rs` cùng lúc.
