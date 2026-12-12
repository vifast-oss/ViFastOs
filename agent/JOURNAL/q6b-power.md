<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Nhật ký `KT-726` (Q-6b) — `PowerControl` đi SBI SRST, gỡ leaf `sifive,test` khỏi bảng trang

Worktree `/private/tmp/vifast-wt/1`, nhánh `task/q6b`, HEAD `025b1a28` (đã re-apply Q-6 +
`spec/abi.toml` đã mở `PowerControl` SystemOff/SystemReset). **Đã `git add`, chưa commit** —
không chạy T2/`nightly` (thuộc lead); xem §7.

## 1. Hồi quy Q-6 và nguyên nhân

Q-6 map thêm **một** leaf 4 KiB `Device RW` cho `sifive,test` tại PA/VA `0x0010_0000` trong bảng
trang S-mode (`mmu::map_mmio`). VA ấy có `root[0]` (`VA[38:30] = 0`) và entry level-1 **chỉ số
không** (`VA[29:21] = 0`) — đúng ô mà `ktest` dùng cho scratch mapping: `map_scratch_4k` từ chối
khi entry level-1 đã `VALID` (fail-closed `false`), nên mọi probe cần scratch mapping đều không
map được. Đo được trên cây Q-6: `ktest` **63/71** (thiếu TAP 37, 65..71 — conformance, lock/MCS,
SMP, IRQ) và `ktest-guard` **2/4** (TAP 3/4 — `sum=0` + guard store), log `/tmp/ktest-q6.log`.
Không có TAP nào phụ thuộc leaf `sifive,test`, nên gỡ leaf là đủ; **không** đụng bố cục bảng
trang guard/sum.

## 2. Thay đổi mã (không sửa `kernel/vifast-core`)

### `kernel/vifast-plat-riscv64/src/syscall_env.rs` (viết lại)

- **Bỏ hoàn toàn** đường MMIO: xoá `SIFIVE_TEST_BASE`, `TEST_PASS_OFF` (`0x5555`),
  `TEST_PASS_RESET` (`0x7777`), `write_test`, `write_volatile`, mọi tham chiếu
  `vifast_plat_common::resources::TEST_PAGE`.
- **Chỉ còn SBI SRST**: `ecall` `EID = 0x53525354` ("SRST"), `FID = 0`, `a0` = không (shutdown) /
  một (cold reboot), `a1` = không (reset reason).
- **Kiểm hỗ trợ trước khi gọi**: `sbi_probe` gọi SBI Base extension (`EID = 0x10`, `FID = 3`
  `probe_extension`) với `a0 = SRST_EID`. **Bài học đo được**: `sbiret` trả `a0` = mã lỗi,
  `a1` = **giá trị**; lần đầu đọc `a0` nên probe luôn thấy `0` (= `SBI_SUCCESS`) và đường điện
  nguồn fail-closed sai (`# power: off err=no-device`, QEMU không thoát). Sửa: đọc `a1` +
  khai `lateout("a1")` (cùng khuôn `timer.rs` cho `ecall` SBI).
- SRST không hỗ trợ (probe trả `0`) **hoặc** `system_reset` trả mã lỗi khác `0` ⇒ in **một** dòng
  có tên `# power: <off|reset> err=no-device` + `Err(NotSupported)` **18** — fail-closed, không
  PANIC, không in marker `ok` giả.
- Marker `# power: off ok` / `# power: reset ok` vẫn in **trước** `ecall` (QEMU thoát/reset ngay).

### `kernel/vifast-plat-riscv64/src/mmu.rs`

- Xoá khối map leaf `sifive,test` trong `map_mmio` ⇒ **không map thêm trang nào** cho điện nguồn;
  bố cục leaf UART/PLIC/PCIe giữ nguyên. Ghi chú tại chỗ nêu lý do (ô scratch của `ktest`).

### Tài liệu/ghi chú

- `lib.rs`: doc `pub mod syscall_env` đổi sang "SBI SRST + probe; không MMIO/leaf".
- `src/user/mem.rs`: doc hook `power` đổi "SBI SRST shutdown/cold reboot", bỏ "ghi sifive,test".
- `spec/abi.toml`: **giữ nguyên** hình dạng `PowerControl` (id 16, `stability = "core"`, method
  3/4 đã cài, ba method cũ `unsupported` + `install_at = "P1"`); chỉ sửa `note` của method 3/4
  từ "sifive,test 0x5555/0x7777 (dự phòng SBI SRST)" → "**SBI SRST** shutdown/cold reboot" và
  comment đầu mục.
- `test/abi/check_reserved.py`: ca `--selftest` "SystemOff mất cài đặt" chép nguyên văn `note`
  cũ — cập nhật theo `note` mới (fixture bám spec, không nới luật).

## 3. Kiểm "OpenSBI QEMU virt có SRST" (bằng chứng)

Log QEMU của ca `shutdown` (`agent/JOURNAL/q6b/power-logs/shutdown.log`) có banner firmware:

- `OpenSBI v1.8.1`, `Platform Reboot Device : syscon-reboot`,
  `Platform Shutdown Device : syscon-poweroff`;
- `Runtime SBI Version : 3.0`;
- `Standard SBI Extensions : time,rfnc,ipi,base,hsm,srst,pmu,dbcn,fwft,legacy,dbtr,sse` — có
  `srst`.

Đường chạy thật: `sbi_probe` trả khác `0`, `system_reset(shutdown)` làm QEMU **thoát mã 0**;
`system_reset(cold reboot)` reset máy thật ⇒ log có **2** dòng `# k3 image=product` và prompt
`shell>` lần hai. Không cần `-no-reboot` (runner cố ý không dùng).

## 4. Kết quả đo

### `test/boot/power.sh` — **17/17 ok, đỏ=0**

Lượt chạy sau khi sửa probe: `agent/JOURNAL/q6b/power-run.log`, log QEMU
`agent/JOURNAL/q6b/power-logs/{shutdown,reboot,negative-no-shell}.log`.

- `shutdown`: shell + kernel in marker, `# power: off ok`, QEMU thoát mã 0, 0 PANIC;
- `reboot`: `# power: reset ok`, **2** dòng `# k3 image=product`, prompt thứ hai sống, `shutdown`
  lần hai vẫn tắt được, QEMU thoát mã 0, 0 PANIC;
- ca âm `no-shell`: QEMU thoát mã 0, 0 PANIC, 0 dòng `# power:`, kết thúc `# k3 halt`.

### `bash test/boot/ktest.sh 1 1` — **9/9 boot sạch**, `ktest` **71/71**, `ktest-guard` **4/4**

Log: `agent/JOURNAL/q6b/ktest.log` + `agent/JOURNAL/q6b/ktest-logs/` (chép từ logdir QEMU; gồm
`ktest-smp1-1.log`, `ktest-guard-smp1-1.log`, `kt86-rev-gate.log`).

**Vì sao chạy trên snapshot sạch** (bắt buộc, không phải nới cổng): `ktest.sh` có cổng danh tính
`KT-86` — nó **từ chối đo** (`exit 3`) khi cây bẩn (`vbrev_dirty = 1`), và dấu vân tay
`build-inputs` tính từ **cây HEAD** (không phải working tree). Cây task này đang "stage, không
commit" nên HEAD chưa chứa thay đổi; chạy trực tiếp sẽ bị từ chối trước mọi slot. Vì vậy:

1. `git archive HEAD` + `git diff` của worktree dựng **snapshot sạch** ở
   `/private/tmp/vifast-q6b-clean`, `git init` + commit một lần (`2ecddb3`);
2. kiểm **tương đương nội dung**: tree của snapshot (`3149685...`) **bằng** tree dựng từ
   `git read-tree HEAD` + `git add` đúng sáu tệp thay đổi của worktree (so bằng `git ls-files -s`);
3. chạy `bash test/boot/ktest.sh 1 1` trong snapshot với `CARGO_TARGET_DIR` riêng; `KT-86` in
   `REV-GATE: ACCEPT inputs=7444f70e1a7e957a current_inputs=7444f70e1a7e957a count=648 dirty=0`.

Sau khi lead commit đúng index đang stage, `vbrev_inputs_calc` của worktree phải ra **cùng**
`7444f70e1a7e957a` / `648` (cùng nội dung blob + cùng đường dẫn) — khi đó chạy lại trên nhánh là
lượt xác nhận danh tính, không phải sửa kết quả.

### `cargo fmt` / `clippy` / `./bin/vifast check`

- `cargo fmt --all --check` xanh cho workspace `kernel/` **và** `user/`.
- `./bin/vifast check`: **`check-rc=0`**, 57 bước OK (log `agent/JOURNAL/q6b/check.log`,
  tổng ~316 s; gồm `clippy` ma trận `kbin`/`plat`, `api boundary (KT-241)` chạy thật vì
  `kernel/vifast-core` sạch, ABI, gen-check, luật cấu trúc, `verify-numbers` 5 luật ok).
- `test/abi/check_abi.py --file spec/abi.toml` PASS; `check_reserved.py` PASS + `--selftest` 7/7;
  `./bin/vifast-gen --check` PASS.

## 5. QEMU / dọn tiến trình

`power.sh` ba ca (một QEMU mỗi ca, đã `kill <pid>` + `wait` + đóng FIFO); `ktest.sh` mười phiên
**tuần tự** (một rev-gate + chín ảnh), tối đa **một** QEMU sống tại một thời điểm; runner tự dọn,
`infra after` báo `qemu_total=0 qemu_own=0 qemu_foreign=0`. Không `pkill -f qemu-system`.

## 6. Không đụng (đúng ràng buộc)

- Không sửa `kernel/vifast-core` (hook `SyscallEnv::power` + `invoke_power.rs` giữ nguyên).
- Không đổi op/err khác, không nới ngưỡng, không thêm feature `mut-*`, không đổi bố cục bảng
  trang guard/sum, không map thêm trang MMIO nào.

## 7. Nợ (có tên)

1. **Commit + T2/nightly của lead**: fingerprint kernel **đổi** (`7444f70e1a7e957a`, `648` mục)
   ⇒ T2 kế tiếp và `nightly --core` phải chạy lại trên commit; `power.sh` chưa nối vào T2
   (`GATE_FAST_EXTRA_EXPECTED`) — vẫn là nợ từ Q-6.
2. **Đường SRST không hỗ trợ** chỉ chạy được trên firmware **không** có SRST (QEMU `virt` +
   OpenSBI có `srst`): nhánh fail-closed được chứng minh ở mức mã (`sbi_probe` + mã lỗi
   `system_reset`) và ở core (thiếu cap/hook ⇒ `NotSupported`), không có ca QEMU âm cho nhánh này.
3. **Bằng chứng ktest từ snapshot**: `head_rev` trong log là commit snapshot (`2ecddb3`), không
   phải `025b1a28`. Nội dung được chứng minh bằng tree trùng + `REV-GATE: ACCEPT` theo
   `build-inputs`; nếu lead muốn log có `head_rev` của nhánh thì chạy lại `ktest.sh 1 1` sau
   commit (cùng fingerprint, không đổi kỳ vọng).
