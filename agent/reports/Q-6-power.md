<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Q-6 — `PowerControl`: U-mode tự tắt / khởi động lại máy QEMU riscv64

**Trạng thái**: đã `git add`, **chưa** commit. Nhánh `task/q6-power`, worktree
`/private/tmp/vifast-wt/1`, base `96fcff38`. `spec/` chỉ đổi **một** mục (`PowerControl`) theo
`D2-362`; không đổi `[syscall]`, `[errors]`, layout hay `[boot_caps]`.

**Ngân sách QEMU**: ba ca boot cho lượt bằng chứng cuối (một `shutdown`, một `reboot` có **hai**
lần boot, một ca âm ảnh không shell); mọi phiên đều do runner của task này sinh và đã được dọn
bằng `kill <pid>` + `wait` (không `pkill`). Log đầy đủ: `agent/JOURNAL/q6/`
(nhật ký chi tiết: `agent/JOURNAL/q6-power.md`).

## 1. Kết luận

- **U-mode tắt được máy thật**: shell `shutdown` in `# shell: power off ok`, kernel in
  `# power: off ok` rồi ghi `sifive,test` (`0x5555`); QEMU **thoát với mã thành công**. Không
  PANIC, không watchdog, không phải `DebugHalt` của harness.
- **U-mode khởi động lại được thật**: `reboot` in `# shell: power reboot ok` + kernel
  `# power: reset ok` rồi ghi `0x7777`; QEMU reset và **boot lại** — log có **hai** dòng
  `# k3 image=product`, lần boot thứ hai vẫn lên prompt và `shutdown` tiếp được (thoát với mã thành công).
- **Ca âm fail-closed, không PANIC**: ảnh **không** shell/cap điện nguồn boot sạch, kết thúc
  `# k3 halt`, **không** có dòng `# power:` nào; ở mức core, mười ca host chứng minh cap
  thiếu/sai loại/thiếu `RIGHT_WRITE`, method chưa cài và **nền tảng không có hook** đều trả
  `NotSupported` và **không** gọi hook.
- **Spec chỉ mở đúng hai op**: `PowerControl.SystemOff` và `SystemReset`; `HartOffline`/
  `HartOnline`/`Suspend` giữ nguyên tên/số + `unsupported` (`P1`) ⇒ `NotSupported` fail-closed.
  Không mã lỗi mới, không syscall mới, cap **chỉ** kernel cấp (không `Untyped.Retype`).

## 2. `spec/abi.toml` — đúng một mục

`stability` `reserved` → `core` (cùng khuôn `IOSpace` của `KT-419b`: object đã cài thì lên `core`,
method chưa cài giữ `unsupported`). Ba method đầu (`HartOffline`, `HartOnline`, `Suspend`) giữ
**nguyên tên và số cũ**, vẫn `unsupported` + `install_at = "P1"`; hai method mới `SystemOff` và
`SystemReset` **đã cài** (không còn `unsupported`/`install_at`). Không đụng khoá nào khác của tệp.

`./bin/vifast-gen` sinh lại `lib/vifast-abi/src/generated.rs` (`CORE_OBJECTS` thêm `PowerControl`,
`RESERVED_OBJECTS` còn `VCpu`, thêm hằng `POWERCONTROL_SYSTEMOFF`/`POWERCONTROL_SYSTEMRESET`) và
`docs/abi.md` — không sửa tay tệp sinh (D2-11).

Hai máy kiểm **đọc chính spec** phải cập nhật theo (không phải nới lưới): `test/abi/check_abi.py`
(danh sách object lõi + pin số lượng sinh ra + khối `power_installed` canh hai method **đã cài**,
ba method cũ vào danh sách "chưa cài" với `install_at = "P1"`), `test/abi/check_reserved.py`
(`RESERVED` còn `VCpu`, thêm khối canh `PowerControl` + ca âm mới trong `--selftest`), và test host
`lib/vifast-abi/src/lib.rs` (pin `RESERVED_OBJECTS` + `PowerControl` là object lõi).

```text scope=agent/JOURNAL/q6/abi-check.log
gen-check: PASS (code + docs khớp spec/abi.toml)
abi-check: PASS (spec/abi.toml)
reserved-check: PASS (1 object reserved, spec/abi.toml)
# selftest: 7/7 ca đúng như kỳ vọng (1 dương + 6 âm)
```

## 3. Kernel (`vifast-core` + `vifast-plat-riscv64`)

| Tệp | Nội dung |
|---|---|
| `kernel/vifast-core/src/invoke_power.rs` (mới) | `dispatch`: `MessageInfo` → method; trace (`D2-09`); method không có tham số; **cap-check fail-closed** (sống, đúng `ObjType::PowerControl`, có `RIGHT_WRITE`) ⇒ thiếu là `NotSupported` **có đếm**; `SystemOff`/`SystemReset` ⇒ `SyscallEnv::power(Off|Reset)` |
| `kernel/vifast-core/src/syscall.rs` | `PowerAction`; hook `SyscallEnv::power` (**thân mặc định = `NotSupported`**); nhánh syscall `Call`: cap `PowerControl` rẽ vào `invoke_power`, object khác giữ nguyên `invoke::dispatch` |
| `kernel/vifast-core/src/error.rs` | `ObjType::is_core()` bỏ `PowerControl` khỏi nhánh loại trừ (spec đã `core`); `retype` vẫn từ chối (không có `fixed_size`) ⇒ **chỉ** `add_kernel_object` dựng được |
| `kernel/vifast-plat-riscv64/src/syscall_env.rs` (mới) | `power_off`/`power_reset`: marker trước, ghi `sifive,test` tại `0x0010_0000` (`0x5555`/`0x7777`), dự phòng **SBI SRST** (shutdown / cold reboot); SBI lỗi ⇒ dòng **có tên** `# power: … err=no-device` + `NotSupported` |
| `kernel/vifast-plat-riscv64/src/mmu.rs` | map **một** leaf bốn KiB `Device RW NX` cho `sifive,test` — trước task này S-mode **không** có mapping ở `0x0010_0000`, ghi vào là page-fault |
| `kernel/vifast-plat-riscv64/src/user/mem.rs` | `impl SyscallEnv for UserMemAccess` thêm `power` uỷ nhiệm `crate::syscall_env` |
| `kernel/vifast-kbin-riscv64/src/proc_power.rs` (mới) + `proc_abi.rs` | dựng `PowerControl` bằng `add_kernel_object` rồi đặt cap vào ô `POWER_CTRL_SLOT` của cnode gốc — tách tệp để `proc_rt.rs` giữ dưới trần R1 |
| `user/programs/shell.rs` | `shutdown`/`reboot` (chỉ nhánh `shell_fs`): in marker rồi `Call` trên ô `POWER_CTRL_SLOT`; lỗi ⇒ `# power: … err=<mã>`; `CMDS` tăng thêm hai, `help`/`up cmds=` thêm hai tên |

**Vì sao route ở `syscall.rs`**: `D2-362` không cho sửa `invoke.rs` (bảng danh sách trắng nhiều
nhánh), nên `PowerControl` có nhánh riêng ngay tại điểm `Call` phân loại theo `cap_type_at`.

**Hai chỗ lệch danh sách tệp của `D2-362` (ghi rõ, có lý do kỹ thuật)**:

- riscv64 **không có** `src/syscall_env.rs` trước task này — `impl SyscallEnv for UserMemAccess`
   nằm ở `src/user/mem.rs` (tách `KT-342b` cho trần R1). Tệp `syscall_env.rs` được tạo **đúng
   tên** như quyết định (toàn bộ logic thiết bị/SBI), `user/mem.rs` chỉ thêm một method uỷ nhiệm.
- Danh sách A0 duyệt không có `proc_rt.rs`/`proc_abi.rs`, nhưng **không tệp nào trong danh sách**
   cấp được cap cho tiến trình shell (`UserMemAccess` không dựng được cap; `Retype` từ chối
   `PowerControl`). Không có cap ⇒ không có đường invocation ⇒ ca âm "thiếu cap" vô nghĩa. Thay
   đổi ở hai tệp đó chỉ là một hằng số + một lời gọi (mã nằm trong `proc_power.rs`).

## 4. Bằng chứng chạy thật (QEMU `virt`, ảnh `product-all`, **không** `-no-reboot`)

```text scope=agent/JOURNAL/q6/power-run.log
# ok    shutdown: shell in '# shell: power off ok'
# ok    shutdown: kernel in '# power: off ok' (SystemOff đã chạy)
# ok    shutdown: QEMU thoát mã 0
# ok    reboot: shell in '# shell: power reboot ok'
# ok    reboot: kernel in '# power: reset ok' (SystemReset đã chạy)
# ok    reboot: boot lại thật — log có 2 dòng '# k3 image=product'
# ok    reboot: lần boot thứ hai có prompt 'shell>' (hệ thống sống lại)
# ok    reboot: 'shutdown' sau khi boot lại chạy được ('# power: off ok')
# ok    ca âm no-shell: 0 dòng PANIC
# ok    ca âm no-shell: 0 dòng '# power:' (không có shell/cap điện nguồn ⇒ không ai gọi)
# ok    ca âm no-shell: kết thúc bằng '# k3 halt' (đường sản phẩm không shell giữ nguyên)
# power.sh: đỏ=0 (log: /var/folders/jp/05hgrzxj65bgh355l2zs2zz80000gn/T//q6-power.83750)
```

Hai dòng cuối của log khách (trích từ log boot `shutdown`):

```text scope=agent/JOURNAL/q6/shutdown.log
# shell: power off ok
# power: off ok
```

Core, trên host:

```text scope=agent/JOURNAL/q6/core-test.log
test result: ok. 320 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.96s
```

`test/boot/power.sh` (mới) là runner của phép đo: dựng `product-all` + ảnh ca âm (không feature sản
phẩm), FIFO làm stdin `-nographic`, chờ **evidence của khách** giữa các lệnh, deadline **có tên**
(`BOOT_TIMEOUT_S`/`POWER_TIMEOUT_S`/`REBOOT_TIMEOUT_S`), và **luôn** dọn QEMU của chính nó
(`kill <pid>`, `wait`, đóng FIFO, xoá tệp tạm).

## 5. Kiểm tĩnh

- `cargo test -p vifast-core` — toàn bộ ca của `vifast-core` xanh, kèm mười ca `invoke_power` mới,
  không cảnh báo.
- `./bin/vifast-gen --check` PASS; `check_abi.py`/`check_reserved.py` PASS (kèm `--selftest`).
- `bash -n test/boot/power.sh` sạch; `cargo fmt --check` xanh cho workspace `kernel/` **và** `user/`.
- `./bin/vifast rules --root .` PASS (R1..R5: `proc_rt.rs` dưới trần R1 — xem log).
- `cargo check` cho `product-shell`, `product-fs`, `product-general`, `product-all` — xanh.
- `./bin/vifast check` (cổng nhanh, gồm gen/ABI/rule/clippy): **năm mươi tám bước OK, một bước
  FAIL** — bước `api boundary (KT-241)` **từ chối chạy** (exit mã từ chối, fail-closed) vì tệp nó tạm ghi
  (`kernel/vifast-core/src/lib.rs`) đang là thay đổi **staged chưa commit**; đây là hệ quả của
  chỉ đạo "stage, không commit", không phải lỗi mã. Luật ratchet `B1.1` của chính bước đó đã in
  XANH. Trên cây đã commit của lead, bước này phải chạy lại (nợ có tên ở §6).

```text scope=agent/JOURNAL/q6/check.log
v2 check: 1 bước FAIL
check-api-boundary: TỪ CHỐI — tệp sẽ chạm đã bẩn — từ chối chạy (fail-closed), không ghi đè:
```

Mọi bước còn lại xanh, gồm `fmt`, `clippy` (ma trận `kbin`/`plat`), luật cấu trúc R1..R5,
`gen-check`, `abi`/`abi reserved` (kèm `--selftest`), golden trace, `.scn`, `idl-gen-check`,
đồng bộ lockfile, `build` và `push-scope`.

## 6. Nợ (có tên)

- **Nối `power.sh` vào T2** (bước id mới + `GATE_FAST_EXTRA_EXPECTED`/extras) — task này chỉ tạo
   runner; nối cổng làm đổi số bước T2 nên để lead quyết trong đợt T2 kế tiếp (`D2-362` mục thứ ba).
- **`nightly --core` (lượt kế) + T2 kế tiếp** phải chạy lại: fingerprint kernel **đổi** (module mới + một
   leaf MMU + hằng `proc_abi`), ngoài ngân sách/khung của sub-agent này.
- **Đường "không có thiết bị" ở mức ảnh** chỉ chạy được khi SBI SRST cũng lỗi — QEMU `virt`
   không xảy ra; **không** thêm feature `mut-*` (KT-403 r2: đột biến do `mutants.py` lật trên bản
   sao). Bằng chứng `NotSupported` cho "thiếu cap/hook" hiện có ở mức core (mười ca host) + ca âm
   ảnh không shell.
- **Chạy lại `api boundary (KT-241)`** trên cây đã commit: bước này fail-closed khi tệp nó tạm
  ghi còn bẩn, nên lượt `check` trong task (stage, không commit) chỉ đạt năm mươi tám bước OK.
- Nếu A0 muốn hình dạng spec khác (ví dụ đặt `SystemOff`/`SystemReset` ở số method khác) thì phải
   sửa đồng thời ba tệp pin + `invoke_power.rs` + `shell.rs` — hiện chốt theo `D2-362`.
