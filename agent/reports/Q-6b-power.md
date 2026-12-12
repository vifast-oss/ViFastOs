<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Q-6b — `PowerControl` đi **SBI SRST**, gỡ leaf `sifive,test` khỏi bảng trang S-mode

**Trạng thái**: đã `git add`, **chưa** commit. Nhánh `task/q6b`, worktree
`/private/tmp/vifast-wt/1`, base `025b1a28` (Q-6 đã re-apply + `spec/abi.toml` đã mở
`PowerControl`). Nhật ký chi tiết: `agent/JOURNAL/q6b-power.md`.

**Kết luận**: Q-6 map thêm leaf bốn KiB `sifive,test` tại `0x0010_0000` — leaf ấy chiếm đúng ô
`root[0]`/level-1 chỉ số đầu mà `ktest` dùng cho scratch mapping, nên `map_scratch_4k` fail-closed
và chín TAP đỏ. Q-6b **gỡ hẳn** đường MMIO đó, điện nguồn đi **SBI SRST** (có probe Base
extension trước khi gọi, fail-closed `NotSupported` khi firmware không hỗ trợ). Không map thêm
trang nào ⇒ bố cục bảng trang guard/sum giữ nguyên; `ktest` trở lại **bảy mươi mốt trên bảy mươi
mốt** TAP, `ktest-guard` **bốn trên bốn**, và `power.sh` **mười bảy trên mười bảy** phép kiểm.

## 1. Nguyên nhân hồi quy (không phải lỗi của nội dung TAP)

`mmu::map_mmio` của Q-6 gọi `builder.map(0x0010_0000, …, level thấp nhất)` ⇒ tạo bảng cấp thấp nhất dưới
`root[0]` và đặt leaf vào entry level-1 chỉ số đầu. `ktest::map_scratch_4k` (probe KT-56/KT-418)
**chỉ** nhận khi entry level-1 ấy **chưa** `VALID`; gặp leaf của Q-6 thì nó trả `false`, nên các
probe dùng scratch mapping (conformance, lock/MCS, SMP, IRQ và guard và `sum` bằng không) không chạy được —
đúng chín TAP thiếu trong log Q-6. Không TAP nào cần leaf `sifive,test`, nên gỡ leaf là đủ.

## 2. Thay đổi

- `kernel/vifast-plat-riscv64/src/syscall_env.rs`: bỏ **hoàn toàn** MMIO (`SIFIVE_TEST_BASE`,
  `0x5555`/`0x7777`, `write_volatile`); chỉ còn **SBI SRST** (`EID` = `0x53525354`, `FID` = không,
  `a0` = không cho shutdown / một cho cold reboot). Thêm `sbi_probe` (SBI Base `EID` = `0x10`,
  `FID` = ba) đọc **giá trị `a1`** của `sbiret` (không phải `a0` = mã lỗi). Firmware không có
  SRST, hoặc `system_reset` trả lỗi ⇒ in `# power: <off|reset> err=no-device` + `NotSupported`
  **mười tám**, không PANIC.
- `kernel/vifast-plat-riscv64/src/mmu.rs`: **xoá** khối map leaf `sifive,test` — không map thêm
  trang MMIO nào cho điện nguồn; leaf UART/PLIC/PCIe không đổi.
- `lib.rs`, `src/user/mem.rs`: chỉ sửa doc (SBI SRST; không MMIO).
- `spec/abi.toml`: **giữ nguyên** hình dạng `PowerControl` (id mười sáu, `core`, method ba và bốn đã cài, ba
  method cũ `unsupported`/`install_at = "P1"`); chỉ đổi `note` method ba và bốn sang "SBI SRST
  shutdown/cold reboot" và comment đầu mục. `test/abi/check_reserved.py`: fixture `--selftest`
  chép `note` cũ ⇒ cập nhật theo spec (không nới luật).
- **Không** sửa `kernel/vifast-core`, không đổi op/err khác, không nới ngưỡng.

## 3. SRST có được hỗ trợ? (bằng chứng firmware + chạy thật)

Banner OpenSBI trong log QEMU ca `shutdown` của `power.sh`:

```text scope=agent/JOURNAL/q6b/power-logs/shutdown.log
OpenSBI v1.8.1
Runtime SBI Version         : 3.0
Standard SBI Extensions     : time,rfnc,ipi,base,hsm,srst,pmu,dbcn,fwft,legacy,dbtr,sse
# power: off ok
```

Chạy thật: `shutdown` ⇒ `# power: off ok` rồi QEMU **thoát mã không**; `reboot` ⇒
`# power: reset ok` rồi máy reset thật, log có **hai** dòng `# k3 image=product` và prompt
`shell>` lần hai (không dùng `-no-reboot`).

## 4. Kết quả đo

### `test/boot/power.sh` — mười bảy trên mười bảy, đỏ bằng không

```text scope=agent/JOURNAL/q6b/power-run.log
# ok    shutdown: kernel in '# power: off ok' (SystemOff đã chạy)
# ok    shutdown: QEMU thoát mã 0
# ok    reboot: boot lại thật — log có 2 dòng '# k3 image=product'
# ok    ca âm no-shell: 0 dòng PANIC
# power.sh: đỏ=0 (log: /private/tmp/vifast-wt/1/agent/JOURNAL/q6b/power-logs)
```

### `bash test/boot/ktest.sh` (một cấu hình SMP, một lần boot) — chín trên chín boot sạch

```text scope=agent/JOURNAL/q6b/ktest.log
ok - ktest smp=1 boot 1 (71 TAP, 3s) log /var/folders/jp/05hgrzxj65bgh355l2zs2zz80000gn/T//k3-ktest/ktest-smp1-1.log
ok - ktest-guard smp=1 boot 1 (4 TAP, 0s) log /var/folders/jp/05hgrzxj65bgh355l2zs2zz80000gn/T//k3-ktest/ktest-guard-smp1-1.log
# KTEST: 9/9 boot sạch (smp=1, NBOOT=1, ảnh/boot=ktest ktest-guard ktest-user ktest-pager ktest-proc ktest-exec ktest-ipc ktest-irq ktest-iommu)
# ktest.sh: PASS
```

**Ghi chú danh tính**: cây task đang "stage, không commit", mà cổng `KT-86` của `ktest.sh` **từ
chối đo** khi cây bẩn và tính `build-inputs` từ cây **HEAD** — nên lượt đo chạy trên **snapshot
sạch** dựng từ `git archive HEAD` + đúng diff của worktree (`/private/tmp/vifast-q6b-clean`).
Tương đương nội dung được kiểm bằng tree: tree của snapshot **bằng** tree dựng từ `git read-tree
HEAD` + `git add` sáu tệp thay đổi (`31496853460b7d34aa65087fbaea92b69259fd23`). Sau khi lead
commit đúng index đang stage, `build-inputs` phải ra cùng dấu vân tay:

```text scope=agent/JOURNAL/q6b/ktest.log
REV-GATE: ACCEPT inputs=7444f70e1a7e957a current_inputs=7444f70e1a7e957a head_rev=2ecddb33121b count=648 log=/var/folders/jp/05hgrzxj65bgh355l2zs2zz80000gn/T//k3-ktest/kt86-rev-gate.log
```

### Cổng nhanh

`cargo fmt --all --check` xanh cho `kernel/` và `user/`; `./bin/vifast check` chạy lại sau thay
đổi cuối (gồm `clippy` ma trận `kbin`/`plat`, ABI, `gen-check`, luật cấu trúc, `verify-numbers`)
— log `agent/JOURNAL/q6b/check.log`. `check_abi.py` / `check_reserved.py` / `--selftest` /
`./bin/vifast-gen --check` đều PASS.

## 5. Nợ

- Lead commit rồi chạy T2 và `nightly --core` trên fingerprint mới; `power.sh` vẫn **chưa** nối
  vào T2 (nợ từ Q-6).
- Nhánh "SRST không hỗ trợ" chỉ chứng minh được ở mức mã (probe + mã lỗi `system_reset`) và ở
  core (thiếu cap/hook ⇒ `NotSupported`); QEMU `virt` + OpenSBI có `srst` nên không có ca ảnh âm.
- Bằng chứng `ktest` đến từ snapshot sạch (lý do trên); nếu cần `head_rev` của nhánh trong log
  thì chạy lại `ktest.sh` sau commit — cùng `build-inputs`, không đổi kỳ vọng.
