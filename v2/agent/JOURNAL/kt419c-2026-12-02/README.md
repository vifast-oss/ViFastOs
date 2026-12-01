# `KT-419c` — GetMsi + IRQ `aarch64` (GIC SPI) + `x86_64` (IOAPIC) + MAIR-device `a64`

Nhánh `task/kt419c`, base `05ea8a3b` (= `main`). Task chạy song song `KT-419e` (0 % chồng tệp:
task này **0 chạm** `v2/kernel/vifast-kbin-riscv64/**`, `v2/test/boot/expected.txt`,
`v2/test/boot/ktest.sh`, `v2/user/**`).

## 1. `spec/abi.toml` — `IrqControl.GetMsi` ĐÃ CÀI (before/after)

| | before | after |
|---|---|---|
| `[object.IrqControl].method[1]` | `{ name = "GetMsi", unsupported = true, install_at = "KT-419c" }` | `{ name = "GetMsi" }` |
| note object | "GetMsi chưa (KT-419c)" | "GetMsi ĐÃ CÀI (KT-419c)" |
| `[method_signature."IrqControl.GetMsi"]` | note "**CHƯA CÀI** … `NotSupported` 18" | note "**ĐÃ CÀI ở `KT-419c`**" + mã hoá MR0/MR1 + fail-closed + routing ở plat |
| `errors` | `[InvalidCapability, WrongObjectType, InsufficientRights, InvalidArgument, Busy, NotSupported]` | **giữ nguyên 6 mã** (`D2-269`; KHÔNG thêm `WxViolation`/`NotEnoughMemory` — `GetMsi` không cấp bộ nhớ; KHÔNG `RangeError`) |
| `params`/`returns` | `[irq_control, msi_request, vector]` → `[irq_handler]` | **giữ nguyên** |

`docs/abi.md` + `v2/lib/vifast-abi/src/generated.rs` **regen** bằng `vifast-gen gen`; `vifast-gen
--check` PASS. `gen` chỉ ghi 2 tệp khi chữ ký đổi ⇒ lần này byte **không đổi** (chỉ note/unsupported
đổi — gen không phát hai trường ấy), nên diff `spec/` = 1 tệp.

`check_abi.py`: `GetMsi` rời danh sách "chưa cài phải `unsupported`", vào `irq_installed`; thêm
**pin chính xác** 6 mã `errors` + `params`/`returns`; thêm **3 ca âm** selftest (unsupported quay
lại, còn `install_at`, `errors` mất `Busy`) ⇒ `SELFTEST_CASES_EXPECTED 32 → 35`. Kết quả:
`abi-check: PASS`, `selftest 35/35`, `reserved-check: PASS (3 reserved)`, `gen-check: PASS`.

## 2. `get_msi` — ngữ nghĩa (core, `#![forbid(unsafe_code)]`)

* **MR0 `msi_request`** = BDF nén `u16` `(bus<<8)|(dev<<3)|fn` (cùng mã hoá `IOSpace.Attach`,
  `D2-274`); bit `63..16` ≠ 0 hoặc BDF `0xFFFF` (sentinel boot) ⇒ `InvalidArgument 5`.
* **MR1 `vector`** phải trong dải `SyscallEnv::irq_msi_vector()`; ngoài dải/`0` ⇒
  `InvalidArgument 5` — **KHÔNG** `RangeError 19` (không có trong `errors` của chữ ký).
* **Arity đúng 2**; cap cần `RIGHT_WRITE` (`InsufficientRights 3`).
* **Fail-closed `NotSupported 18`** khi `SyscallEnv::irq_msi_supported() == false` **trước** mọi
  kiểm khác (aarch64 GICv3 **không ITS**, riscv64 không MSI controller) — không `Ok` giả (D2-53 Q11).
* **`Busy 14`**: trùng vector ở core (một vector ↔ một handler sống, kể cả trùng số hiệu với
  handler `GetLine`) + trùng BDF do **bảng của nền tảng** (hook trả `Busy`).
* **Nguyên tử (khuôn `KT-419-fix`)**: kiểm dải/ariry/vector trùng ⇒ **hook routing phần cứng
  trước** (`SyscallEnv::irq_msi_route`) ⇒ **commit** handler (`Machine::irq_get_msi`); commit lỗi
  (bảng/cap đầy) ⇒ `SyscallEnv::irq_msi_unroute(bdf)` rollback rồi trả `Busy`. Hook lỗi (kể cả mã
  lạ) ⇒ chiếu về tập 6 mã (`getmsi_abi_code`, mã lạ ⇒ `NotSupported`) và **không** tạo handler.
* **0 byte thêm vào `Machine`**: routing `(bdf, vector)` ở bảng của **plat** (ngoài `Machine`,
  `D2-269`); `IrqTable` giữ `288 B`, dùng cờ sẵn có `IRQ_FLAG_MSI`. Pin giữ
  `Machine = 180112 B`, `PARTS = 31`, `scalars = 311` (test `msi_khong_doi_dau_chan_machine`).
* **Không** trả `msi_addr`/`data` trong ABI (`returns = [irq_handler]` đã chốt): doorbell do
  **nền tảng** ghi vào thiết bị khi routing.

## 3. `aarch64` — GICv3 SPI (`plat-aarch64/src/irq.rs`, mới 231 dòng)

* Namespace line = **INTID**: `irq_line_min() = 32` (SGI/PPI `0..31` **không** phải SPI ⇒ core từ
  chối `RangeError 19` — bịt biên dưới của lỗi `KT-419-fix`), `irq_line_count() = 1023`.
* `set_line(intid, enabled)` → `gic::enable_spi(GICD.base = 0x0800_0000, intid, aff0 = hart hiện
  tại)` / `gic::disable_spi` (**GICD_IGROUPR → IPRIORITYR → IROUTER → ISENABLER**, chờ `RWP = 0`,
  **đọc lại** thanh ghi) — không dùng `irq_line_set` stub, có đọc lại thật.
* Handler GIC (`kbin-aarch64/src/trap.rs`): sau EOI, `irq::note_claimed(intid)` — **chỉ** set
  pending bitmap per-hart + mask SPI; **0 `with_machine` trong ngắt** (D2-238).
* `irq::drain()` chạy ở **điểm an toàn**: đầu mỗi `svc` từ EL0
  (`kbin-aarch64/src/umode.rs::handle_svc`) — ngoài ngắt ⇒ `with_machine` không lồng khoá.
* MSI: **không ITS** trên QEMU `virt` ⇒ `msi_supported() = false` ⇒ `GetMsi` = `NotSupported 18`
  (fail-closed, có tên).
* MAIR-device: `MemAttr::Device` đã là **index 0** và `MAIR_EL1 = 0x00 | (0xFF<<8)`
  (`plat-aarch64/src/format.rs`) — tức byte 0 = `Device-nGnRnE`; leaf Device dùng đúng index 0
  (`format::mair_index`/`mair_byte`, test host `tests/format.rs` sẵn có). Ca `DEVICE+EXEC ⇒
  WxViolation 4` của core vẫn nguyên (`vm/single.rs:419-423`, test `kt417i_apply_tests` mục (2)
  "Device + EXEC ⇒ WxViolation" — chạy lại xanh trong `vifast-core 232/232`).

## 4. `x86_64` — IOAPIC/LAPIC + MSI (`plat-x86_64/src/irq.rs`, mới 566 dòng)

* Namespace line = **vector IDT**: `irq_line_min() = 32`, `irq_line_count() = 255`; ISA IRQ `n` ⇒
  vector `32+n` ⇒ IOAPIC `pin = n` (COM1 IRQ 4 ⇒ vector `0x24` = `exc::VEC_SERIAL`).
* Dời `lapic_read`/`lapic_write`/`ioapic_read`/`ioapic_write` **khỏi** `kbin-x86_64/src/comirq.rs`
  sang plat (bin không thể là dependency của plat — lý do `D2-269`); `apic.rs` **vẫn thuần dữ
  liệu** (hợp đồng test host `tests/apic.rs`), phần MMIO nằm ở `irq.rs`.
* `program_redirection(pin, vector)`: mask trước → destination (word cao, LAPIC ID **đọc từ thanh
  ghi**) → vector + bỏ mask → **đọc lại** cả hai word; `mask_pin`/`pin_unmasked`; `lapic_eoi`.
* Handler COM1 (`comirq::on_irq`, **trong ngắt**): chỉ `irq::note_claimed(vector)` rồi `lapic_eoi`
  — **0 `with_machine` trong ngắt**; `irq::drain()` ở `shellpath::dispatch` (`int 0x80`, CPL0,
  ngoài ngắt) — điểm an toàn.
* MSI: `irq_msi_supported() = true`, dải `32..=255`; routing ở **bảng của plat**
  (`MSI_ROUTES[16]`, ngoài `Machine`): capability walk `0x05`/`0x11` (status bit 4 + cap pointer
  `0x34`), MSI program address `0xFEE0_0000 | dest<<12` + data = vector + enable, **đọc lại**;
  MSI-X ghi entry `vector - 32` (quy ước tường minh — ABI `D2-269` không có trường index), mask
  function bit 14 = 0, enable bit 15 = 1, **đọc lại**; không có capability ⇒ `NotSupported 18`;
  function không tồn tại ⇒ `InvalidArgument 5`; trùng BDF/vector ⇒ `Busy 14`. `msi_unroute` mask
  capability + xoá ô bảng (idempotent).

## 5. Test

* **Host** (`vifast-core` 232/232 PASS, +11 ca mới `irq419c_tests`): fail-closed `18` (0 hook, 0
  handler), ca dương (slot/`line`/cờ MSI, hook nhận đúng BDF), arity `5`, BDF sai `5` (bit cao,
  `0xFFFF`), vector ngoài dải `5` (**không** 19), trùng vector `14` (cả với `GetLine` cùng số),
  hook `Busy` ⇒ 0 handler, commit lỗi ⇒ **rollback đúng BDF**, thiếu quyền `3`, biên dưới
  `GetLine` theo arch, pin dấu chân `180112/31/311`.
* **Mutant** `mut-msi-no-busy` (mới, `declarations 56→57`, lint `problems=0`): **KILLED** `11,1 s`
  — log `/tmp/kt403-mutants-vou5mbqs/mut-msi-no-busy.log` (**ngoài repo**, scratch của tool).
* **T0 đã chạy**: `cargo fmt --check` (sau `fmt --all`), clippy `-D warnings` (core all-targets +
  `plat-aarch64/x86_64 --lib`), `cargo test -p vifast-core/plat-common/ktest`, `cargo check` ảnh
  `kbin-aarch64 --features ktest` + `kbin-x86_64 --features ktest` (cross), `v2 rules`,
  `check_abi` + selftest 35/35, `check_reserved`, `gen --check`, `mutants --lint`.

## 6. Chưa xong / giới hạn (trung thực)

1. **BẰNG CHỨNG ẢNH THẬT ĐÃ CÓ (2026-12-02, bổ sung sau commit `7668c1ee`)** — `# irq:` **KHÔNG
   phải TAP** (số TAP giữ 50, `expected.txt`/`ktest.sh` **0 chạm** — thuộc `KT-419e`):
   * `plat-aarch64/src/irq.rs:hardware_evidence(spi)` + `kbin-aarch64/src/coretest.rs` (in ngay
     sau `core_bridge::init`, TRƯỚC mọi phép đo thiết bị): bật/mask/bật lại SPI 33 trên **GICD
     thật** + đọc lại `GICD_ISENABLER`, `note_claimed`→`drain`, `msi_supported=0`.
   * `plat-x86_64/src/irq.rs:hardware_evidence(0x24)` + `kbin-x86_64/src/coretest.rs`: lập trình
     IOAPIC pin 4 → vector `0x24` rồi **đọc lại** vector+destination+mask, bật/mask/bật lại, drain,
     và `msi_route(host bridge)=18` (fail-closed trên ảnh không có thiết bị MSI).
   * Runner `run-aarch64.sh`/`run-x86_64.sh` có `check_irq()` (gọi trong `check_log`, **regex
     chặt** + kiểm `GICD_CTLR` có `ARE_NS|EnableGrp1NS (0x12)` / `ioapic_entries>=5`) và **1 ca âm
     mỗi arch** (xoá dòng `# irq:` khỏi log tốt ⇒ `check_log` ĐỎ; a64 thêm `(ab)`, x64 `(hh)`).
   * **Boot thật 1 lần/arch** (QEMU, 1 QEMU/lúc, log `/tmp`):
     - a64: `/tmp/kt419c-aarch64.log` — `# irq: arch=aarch64 gicd_ctlr=0x52 gicr_waker=0x0
       spi=33 enabled=1 masked=1 unmasked=1 claimed=1 drains=1 msi_supported=0 ok=1` (dòng 93).
     - x64: `/tmp/kt419c-x86_64.log` — `# irq: arch=x86_64 lapic_id=0 svr=0x1ff ioapic_entries=24
       vector=0x24 redir_ok=1 line_ok=1 masked=1 unmasked=1 claimed=1 drains=1 msi_supported=1
       msi_probe=18 ok=1` (dòng 47).
     Cả hai boot **không có thiết bị** nên các TAP `blk/net/gpu/input` đỏ (đúng ca âm sẵn có) —
     dòng `# irq:` vẫn in vì nó nằm ngay sau `core_bridge::init`; regex `check_irq` đã chạy khớp
     trên **chính** hai log này (PASS).
   * **CÒN NỢ**: `Ack/Clear` đo ở **tầng thanh ghi** (`set_line` mask/unmask + đọc lại), **chưa**
     gọi `IrqHandler.Ack/Clear` của core trên ảnh (cần dựng cap `IrqControl` + `GetLine` trong
     ảnh — nợ TAP của task kế).
2. **CHƯA có TAP IRQ trên ảnh `aarch64`/`x86_64`** (DoD (4) của task). Lý do: số TAP của hai ảnh
   bị khoá chéo bởi `lib/tap-parity.sh` (`soak-<arch>.sh:TAP_TESTS == run-<arch>.sh:EXPECT_TESTS
   == kbin-<arch>/src/main.rs:TAP_TESTS` = 50) và TAP `42..50` đã được cấp số trong dòng U-mode;
   thêm một TAP cần renumber + 6 tệp re-anchor **cùng** một phép đo QEMU 2 arch — không kịp trong
   ngân sách 2,5 h sau phần core/spec/plat. Nay đã có **bằng chứng ảnh thật** (mục 1) nhưng vẫn **chưa có TAP** trong 6 tệp pin
   `tap-parity`; đề xuất `KT-419c-TAP` (~1 h) nếu muốn TAP chính thức.
2. **MSI chưa được đo trên thiết bị thật**: ảnh hiện tại **không** có thiết bị MSI (`-device
   nvme` chỉ xuất hiện ở `KT-423g`). Đường MSI (cap `0x05`) và MSI-X (entry `vector - 32`) đã cài
   + **đọc lại** thanh ghi, nhưng chưa chạy lần nào ⇒ rủi ro "đúng cú pháp, sai thực tế" còn mở;
   `KT-423g` phải chứng minh bằng `-device nvme` và ghi lại.
3. **Không có `ArchVmOps` cho `aarch64`/`x86_64`** — `Frame.Map` trên hai arch vẫn đi nhánh cũ
   (`NotSupported 18` vì `SyscallEnv::arch_vm()` = `None`); vì vậy "MAIR-device cho `Frame.Map
   device=true`" **chưa có đường map nào để chạy** ở tầng core. Phần đã kiểm: MAIR index 0 =
   `Device-nGnRnE` + leaf Device dùng index 0 (dữ liệu/format + test host sẵn có); ca
   `DEVICE+EXEC ⇒ WxViolation 4` của core vẫn xanh. Việc nối `Frame.Map` thật trên `a64` là task
   riêng (cần port `ArchVmOps`, ~1–1,5 h) — **không** giả vờ đã xong.
4. Cross-check `riscv64imac-unknown-none-elf` **không chạy được** trên máy này (`can't find crate
   for core` — target chưa cài cho toolchain hiện tại); `kbin-riscv64` **không bị chạm** (0 dòng
   theo `git diff`), nên phần rủi ro là ảnh hưởng gián tiếp từ `vifast-core` — đã phủ bằng
   `cargo test -p vifast-core` + `kbin-aarch64`/`kbin-x86_64` cross-build; cổng `v2 gate` của Lead
   sẽ chạy bản riscv64 thật.
5. Chưa chạy T1/T2 (thuộc Lead); task dừng ở `git add -A` + `READY-FOR-REVIEW` theo uỷ quyền.
