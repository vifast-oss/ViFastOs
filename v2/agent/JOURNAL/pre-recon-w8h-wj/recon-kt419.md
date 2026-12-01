# RECON KT-419 (W8h) — Driver Infra P1 · chỉ đọc, không sửa repo
Ngày: 2026-12-01 13:4x JST · repo `main` @ `057927d7` · người làm: `recon-kt419` (sub-agent của Lead)

## 1. Hiện trạng — `IrqControl`/`IrqHandler` bị chặn ở đâu

### 1.1 Spec (nguồn sự thật ABI)
- `spec/abi.toml:245` `IrqControl = { id=12, stability="reserved", install_at="K3", unsupported=true, method={0 GetLine unsupported, 1 GetMsi unsupported} }`
- `spec/abi.toml:246` `IrqHandler = { id=13, stability="reserved", install_at="K3", unsupported=true, method={0 SetNotification,1 Ack,2 Clear,3 SetAffinity — tất cả unsupported} }`
- Chữ ký đã có, `errors=[...]` đầy đủ (thoả Q4-F6): `:381-414` (6 khối `[method_signature."IrqControl.*"]`/`"IrqHandler.*"`), note từng khối ghi rõ "GIỮ `unsupported` tới `KT-419`" (`:384,390,396,402,408,414`).
- Khối comment cần sửa: `spec/abi.toml:346-347`.
- `Frame.MapIo`/`UnmapIo` (`:242`) và `IOSpace` (`:247`) **thuộc 419b** — không chạm.

### 1.2 Máy kiểm ABI sẽ ĐỎ nếu chỉ sửa spec
- `v2/test/abi/check_reserved.py:25-26` — `RESERVED` hard-code 5 object, gồm `IrqControl`, `IrqHandler`; `:31-32` `ID_FROM=12/ID_TO=16`; `:10,23` docstring "còn 5". **Phải**: bỏ 2 mục, `ID_FROM=14`, sửa docstring.
- `check_reserved.py:84-92` — 2 ca âm selftest đột biến chính `IrqControl` ("stability→core ⇒ thiếu object reserved", "id 12→17"); **phải viết lại** trên `IOSpace` (giữ ca `IOSpace.Attach` `:95-99`).
- `v2/lib/vifast-abi/src/lib.rs:120-141` — `assert_eq!(RESERVED_OBJECTS.len(), 5)` + `assert!(... "IrqControl" && 12)`; **phải** thành 3 và bỏ assert IrqControl. `generated.rs:102-103` (`RESERVED_OBJECTS`) chuyển sang `CORE_OBJECTS` khi chạy lại `v2/tools/vifast-gen/gen.py:42` (chia theo `stability`).
- `v2/test/abi/check_abi.py:68-86` `CORE_OBJECTS`/`CORE_IDS` (11 object) — thêm `IrqControl:12`, `IrqHandler:13`. Danh sách cấm `unsupported` hiện tại `:983-1002` **không** chứa Irq* ⇒ không phải gỡ, nhưng phải **thêm khối "đã cài ⇒ cấm `unsupported`/`install_at`"** theo đúng khuôn `PageTable` (`:1003-1018`).
- `check_abi.py:840-852` (F6, 13 chữ ký) có đủ 6 chữ ký Irq ⇒ giữ `errors`; `:570-573` ca âm selftest dùng `IrqHandler.Ack.errors` ⇒ giữ nguyên.

### 1.3 Core (`v2/kernel/vifast-core`)
- `src/error.rs:33-49` `ObjType` **đã có** `IrqControl`/`IrqHandler`; `:127-138` `is_core()` **loại trừ** 5 loại reserved (Irq*/IOSpace/VCpu/PowerControl) ⇒ phải nâng 2 loại Irq.
- `src/invoke.rs:427-461` danh sách trắng dispatch; nhánh `_ =>` (`:458-461`) trả `NotSupported` 18 + `bump(&DENIED)`. **Không có** arm `(ObjType::IrqControl, _)` / `(ObjType::IrqHandler, _)` ⇒ đây là chỗ trả `NotSupported` cho driver.
- `src/invoke.rs:186-196` `retype_target()` chỉ `Frame`/`PageTable`/`VSpace`; `:1069-1090` `retype()` ⇒ **IrqControl chưa tạo được** (không boot cap: xem 1.6).
- Không có body/table cho 2 loại này: `src/machine.rs:60-70` (`MAX_*`), `src/objmeta.rs:22-32` (`BODY_NONE..BODY_NOTIFICATION`), `src/footprint.rs:46` (`FOOTPRINT_PARTS=30`) + `:104-160` (bảng `bytes`/`names`).
- Pin dấu chân: `footprint.rs:230-236` `size_of::<Machine>() ≤ 184_832`; `:363` `≤196_608` (D2-84); `vifast-plat-riscv64/src/core_bridge.rs:83` `CORE_PIN_BYTES=196_608`. Hiện ~172,4 KB ⇒ dư ~12,4 KB tới pin chặt.
- Ngữ nghĩa Notification đã có sẵn để tái dùng: `src/core_sync.rs:161-217` (`tcb_bind_notification`/`unbind`/`tcb_bound_notification`), `:29-66` `notification_signal`; `src/tcbdata.rs:57` `TcbData.bound_notification`.
- Bất biến phải mở rộng: `src/check_ipc.rs:216-239` ("Notification bind hai TCB") — IrqHandler gắn Notification phải vào **cùng** phép đếm (1 Notification ↔ 1 TCB **hoặc** 1 IrqHandler).
- Đường finalise: `src/core_finalise.rs:113-155` `finalise_notification_body` (F1) gỡ `bound_notification` khỏi **mọi** TCB ⇒ **phải** gỡ thêm khỏi mọi IrqHandler, nếu không lặp lại đúng lỗi F1/Q5 với `ObjId` tái dùng.

### 1.4 Arch — hiện có gì cho IRQ
- **riscv64**: `vifast-plat-riscv64/src/plic.rs:240 enable_irq / :252 disable_irq / :272 claim / :277 complete / :361 on_external_interrupt()` — đường ngắt external **duy nhất**, hard-wire UART0 (`UART0_IRQ`, `:325-343` IER re-arm) và "line lạ ⇒ complete+đếm"; trap entry `src/lib.rs:537-540`. Không có khái niệm handler theo line do object sở hữu.
- **aarch64**: `vifast-plat-aarch64/src/gic.rs:437 enable_spi / :466 disable_spi / :475 spi_enabled / :519 ack_irq / :524 end_irq`, `:311 spi_router` (affinity qua GICD_IROUTER). Phân phối ngắt: `vifast-kbin-aarch64/src/trap.rs:86-100` — **chỉ SGI/IPI**, không có nhánh SPI→driver. `enable_spi` chỉ dùng ở `kbin-aarch64/src/pshell.rs:395` (UART). `Platform::enable_irq` là **stub trả `false`**: `kbin-aarch64/src/smpcore.rs:63-69`.
- **x86_64**: `vifast-plat-x86_64/src/apic.rs` **thuần dữ liệu** (hằng + `const fn`, 0 MMIO write). MMIO LAPIC/IOAPIC thật nằm ở **bin crate**: `kbin-x86_64/src/comirq.rs:161-176` (`lapic_write`/`ioapic_read`/`ioapic_write`), hard-wire COM1 = IRQ4/vector `0x24` (`comirq.rs:43-45`, `init` `:238+`). `Platform::enable_irq` stub trả **`true`** (`kbin-x86_64/src/coresmp.rs:81-87` — stub "nói dối", không được tái dùng).
- 3 điểm cài hook `SyscallEnv` (nơi đặt hook IRQ mới): `plat-riscv64/src/user/mem.rs:26`, `plat-aarch64/src/syscall_env.rs:128`, `plat-x86_64/src/syscall_env.rs:323`.
- Kỷ luật khoá: `plat-riscv64/src/core_bridge.rs:44-56` + `:197` `with_machine` — **"không đường nào lấy `core_bridge` trong handler ngắt"** (IrqMcsLock tự deadlock cùng hart, D2-238, tiền lệ KT-316/COM1).

### 1.5 Ai gọi / test nào đang phủ
- Không có caller sản phẩm nào gọi `IrqControl`/`IrqHandler` (test/`v2/user/**` = 0). Driver kernel vẫn polling: `plat-*/src/virtio_{blk,net,gpu,input}.rs`.
- Phủ hiện tại (host): `vifast-core/src/invoke417_tests.rs:399-622` — bind/unbind + `notification chết thì gỡ liên kết TCB` (đúng lớp Q5 nhưng **trên host**, không phải ảnh thật).
- TAP ảnh thật: `v2/test/boot/ktest.sh` (riscv64) — manifest `manifest_main` 74 TAP (`v2/test/boot/expected.txt` dòng `ktest 74 74`), TAP cuối `trap nested panic` (phải giữ cuối). a64/x64: `run-aarch64.sh:242 EXPECT_TESTS=50`, `run-x86_64.sh:176 EXPECT_TESTS=50`.
- Q5 đã được duyệt: `v2/agent/DECISIONS.md:661`; DoD: `QUEUE.md:495`; ranh giới 419/419b: `DECISIONS.md:703-706`, `QUEUE.md:539`.

### 1.6 Vì sao `IrqControl` **không thể** là boot cap
- `spec/abi.toml:497-510` (tripwire): `boot_abi = 2` đúng **3 trường** `u16`; thêm cap thứ 4 ⇒ `boot_abi 2→3` (đổi hợp đồng boot ⇒ phải qua Agent 0).
- Tiền lệ đã chốt cho `IOSpace`: "tạo lúc chạy qua `Untyped.Retype`, KHÔNG phải cap boot" (`spec/abi.toml:508-509`, `DECISIONS.md:698`). IrqControl phải đi cùng đường ⇒ **`retype_target()` phải mở** (`invoke.rs:186`).
- Hệ quả bảo mật: nếu ai cũng `Retype(IrqControl)` được thì user thường chiếm được line UART/timer. Đây là **câu hỏi cho Agent 0** (mục 6).

### 1.7 MMIO CPU-side (`Frame.Map` + `flags.device=true`)
- Đường mã **đã thông**: `invoke.rs:199-207` bit `MAP_DEVICE=1<<4`; `:372-387` `map_flags` chấp nhận bit 4 + `W⇒R`; `:1184-1219` `map()` → `env.invoke`; `plat-riscv64/src/mem_bridge.rs:291-306` `decode_map_flags` **đã** map bit 16 → `MapFlags.device`; object layer `vm/compat.rs:222-260` (`device && exec ⇒ WxViolation`), `:255,292-295` đếm `mapped_device`; `vm/check.rs:205-212` bất biến; `vm/vspace.rs:82`.
- **Nhưng thiếu "Device Untyped"**: Untyped duy nhất hiện nay đều là RAM — `plat-riscv64/src/obj.rs:112-123` gọi object layer `vm::Machine::add_untyped(label, size, pa_base)` (`vm/mod.rs:644`). Không có cửa sổ PA thiết bị ⇒ **không có Frame nào PA = MMIO** ⇒ hôm nay *không thể* chứng minh MMIO CPU-side end-to-end.
- Cách rẻ nhất **không cần 419b**: trong ktest riscv64 gọi `add_untyped(<nhãn>, 4096, UART0_BASE)` (D2-83: `base` chỉ là **nhãn**, core không deref), `Retype Frame`, `Frame.Map(vspace, va, RW|USER|DEVICE)`, rồi U-mode đọc `UART0_BASE+5` (LSR) ⇒ in evidence. ~15-25 LOC, 0 đụng IOMMU.
- **a64/x64 chưa có đường này**: (a) `plat-aarch64/src/{vspace,mmu}.rs` **0 hit** `device`/MAIR-device ⇒ `MapFlags.device` chưa được thi hành trên a64; (b) động cơ object layer (`impl ArchVmOps`) **chỉ có ở `plat-riscv64/src/arch_vm.rs`** (a64/x64 không có `arch_vm.rs`/`obj.rs`/`mem_bridge.rs`) ⇒ MMIO-device trên a64/x64 **bị chặn bởi KT-417j/k/l**, không phải bởi 419b. x64 có `plat-x86_64/src/vspace.rs:242 map_device` nhưng chưa nối vào đường `Frame.Map`.

## 2. Kế hoạch tối thiểu

### (a) Core + `Machine` — 2 capability + 6 method
1. `error.rs:127-138` `is_core()`: bỏ `IrqControl|IrqHandler` khỏi danh sách loại trừ.
2. Tệp mới `vifast-core/src/core_irq.rs` (~260-340 LOC): `IrqHandlerData { line: u16, mode: Line|Msi, notification: Option<ObjId>, hart: u8, acked: bool, enabled: bool }`, `MAX_IRQ_HANDLERS` (đề xuất 16), API:
   `irq_get_line(ctrl_slot, line) -> handler`, `irq_get_msi(...)`, `irq_handler_set_notification(slot, ntfn)`, `irq_ack(slot)`, `irq_clear(slot)`, `irq_set_affinity(slot, hart)`, `irq_deliver(line, badge)` (kernel-side: mask nguồn + `notification_signal` + `acked=false`), `irq_handler_bound(handler)`.
3. Nối bảng: `objmeta.rs:22-32` thêm `BODY_IRQ_HANDLER`; `machine.rs` thêm `irqs: [IrqHandlerData; MAX_IRQ_HANDLERS]` + free-list (khuôn `notifications`/`notification_free`); `machine/init.rs` cấp body trong `retype` path.
4. `invoke.rs`: thêm arm `(ObjType::IrqControl, IRQ_GET_LINE|IRQ_GET_MSI)` → `(ObjType::IrqHandler, 0..3)`; hằng số lấy từ `vifast_abi::{IRQCONTROL_*, IRQHANDLER_*}` (generated) — **không chép số tay** (D2-11), theo khuôn `TCB_BIND_NOTIFICATION` (`invoke.rs:152-156`).
5. `retype_target()` (`:186`) mở `IrqControl` (KHÔNG mở `IrqHandler`: handler chỉ sinh bởi `GetLine/GetMsi` như seL4).
6. Bất biến: `check_ipc.rs:216-239` mở rộng "1 Notification ↔ ≤1 TCB **hoặc** ≤1 IrqHandler"; `core_finalise.rs:113-155` gỡ khỏi IrqHandler; `check.rs:16 check_caps` + thêm `check_irq()` (handler sống ⇒ line ∈ dải nền tảng; notification còn sống).
7. `footprint.rs`: `FOOTPRINT_PARTS 30→31/32`, thêm dòng `irqs[N]`/`irq_free[N]` vào `bytes`+`names`; giữ `sum+scalars+padding == total`, `size_of::<Machine>() ≤ 184_832`.
8. Hook `SyscallEnv` (mặc định = `NotSupported`, khuôn `arch_vm` `syscall.rs:322-339`): `fn irq_op(&mut self, op: IrqOp) -> Result<IrqOutcome, u64>` — core không chạm MMIO (D2-83).

### (b) 3 arch — tệp/hàm cần chạm
- **riscv64 (PLIC)**: `plat-riscv64/src/plic.rs` thêm `pub fn set_line_enabled(ctx, line, on)`, `pub fn deliver_pending() -> Option<(u32)>` (claim → gọi callback/bitmap), `pub fn complete(line)`; thay nhánh "line lạ ⇒ complete+đếm" (`:361-400`) bằng "line có handler ⇒ đẩy vào pending bitmap"; `plat-riscv64/src/user/trap.rs`/`user.rs:568` thêm **điểm drain** trước `sret`.
- **aarch64 (GIC)**: `plat-aarch64/src/gic.rs` dùng `enable_spi/disable_spi` (`:437,:466`) theo `intid = 32+line`, `spi_router` (`:311`) cho `SetAffinity`, `ack_irq/end_irq` (`:519,:524`); `kbin-aarch64/src/trap.rs:86-100` thêm nhánh SPI (hiện chỉ SGI) + drain.
- **x86_64 (LAPIC/IOAPIC)**: **dời** `lapic_write`/`ioapic_read`/`ioapic_write` từ `kbin-x86_64/src/comirq.rs:161-176` sang `plat-x86_64/src/apic.rs` (bin không thể là dependency của plat); thêm `program_redirection(pin, vector, dest_apic_id)`, `mask_pin`, `lapic_eoi` (`apic::LAPIC_EOI`), affinity = destination field (hiện `comirq.rs:216-232` chỉ dựng pin 4). MSI: GHI nhận là **chưa có** (edge, không mask) — `GetMsi` trả `NotSupported` có tên trên x64 trong 419 nếu chưa kịp; phải khai rõ trong JOURNAL.
- **Stub `Platform`**: a64 trả `false` (`smpcore.rs:63`), x64 trả `true` (`coresmp.rs:81`) — không tái dùng; hook IRQ đi đường mới, không đi `Platform::enable_irq`.

### (c) `bound_notification` gắn vào đâu, revoke gỡ ra sao
- **Gắn**: `IrqHandlerData.notification: Option<ObjId>` (bên handler), **không** phải `TcbData.bound_notification` (`tcbdata.rs:57`) — đúng D2-261 nhóm 2: "cấm tái dùng `Tcb.BindNotification` cho driver" (`DECISIONS.md:621`). `SetNotification` kiểm: Notification còn sống, chưa gắn TCB khác (`core_sync.rs:194-200`), chưa gắn handler khác ⇒ lỗi `Busy 14`; đã gắn chính nó ⇒ idempotent.
- **Revoke**: `CNode.Revoke` trên cap `Untyped` (`invoke.rs:999-1012` → `m.revoke`) finalise các object con ⇒ `finalise_notification_body` (`core_finalise.rs:113-155`) sẽ gọi thêm vòng quét IrqHandler và `notification = None`; đồng thời finalise **IrqHandler** phải mask line phần cứng (qua hook arch) — nếu không, line vẫn enabled và ghi vào Notification đã chết.
- **Tái bind**: sau khi `ObjId` được cấp lại cho Notification mới, `SetNotification` phải thành công; bất biến `check_ipc` phải không còn "bind hai nơi".

### (d) MMIO `Frame.Map` device — xác minh CPU-side không cần 419b
Như §1.7: 1 cây Cap/MDB duy nhất trong ktest riscv64:
`Untyped(device PA window, nhãn UART0_BASE)` → `Retype Frame(4 KiB)` → `Retype VSpace`(+`PageTable`) → `Frame.Map(vs, va, R|W|U|DEVICE)` → U-mode load `LSR`; evidence `# irq mmio: va=… pa=… lsr=… dev=1 map=1`; ca âm `DEVICE|EXEC ⇒ WxViolation` (đã có tiền lệ TAP `wx violation device+exec`); đối chiếu `mapper_device` qua `frame_device` (`vm/compat.rs:491`). a64/x64: **chưa** (bị chặn bởi 417j/k/l, xem §1.7) — phải ghi rõ "MMIO-device verified trên riscv64; a64/x64 chờ 417l" thay vì tuyên bố 3 arch.

## 3. Ca âm #1 (bỏ `Ack` ⇒ ĐỎ) — đặt ở đâu
**Đề xuất: cả hai tầng, nhưng tầng quyết định là `ktest` (ảnh thật).**
1. **Tầng host (nhanh, T0)**: `vifast-core/src/irq419_tests.rs` — `ack_moi_tai_phat`: handler nhận ngắt ⇒ `irq_deliver` đặt `acked=false` + mask; `deliver` lần 2 **không** signal (cùng lý do `mapped_device`); gọi `irq_ack` ⇒ `acked=true`/unmask ⇒ `deliver` lần 2 signal được. Assert **trạng thái**, không assert bộ đếm (bài học `mut-notif-bind-unbind-noop` SURVIVED nếu chỉ đếm — `mutants.toml:601-624`).
2. **Tầng ảnh thật (quyết định)**: TAP mới trong ảnh `ktest` riscv64 (`kbin-riscv64/src/ktest_irq.rs`), chèn **trước** `trap nested panic` (`ktest.sh` `manifest_main`), tiêu chí: driver U-mode nhận Notification cho line thật (UART RX hoặc PLIC line), **không** gọi `IrqHandler.Ack` ⇒ trong N ms/vòng lặp kernel **không** có ngắt thứ 2 (`# irq: acked=0 delivered=1`), rồi ca dương gọi `Ack` ⇒ `delivered=2`. Tiêu chí ĐỎ: nếu (i) line vẫn được kernel unmask khi chưa `Ack`, hoặc (ii) `Ack` không có tác dụng ⇒ TAP `not ok`.
3. **Cơ chế chứng minh "bỏ Ack ⇒ đỏ"**: `v2/test/mutants.toml` thêm `[[mutant]] id="mut-irq-no-ack"`, `kind="feature"`, `crates=["vifast-core"]`, `suite="core-irq419-host"` (hoặc `"ktest-riscv64"`), `expect="red"`, `marker` khớp đúng panik/`test result: FAILED`/`^not ok`, và `declarations` `:27` 55→56. Khuôn cfg: `#[cfg(feature="mut-irq-no-ack")]` (bỏ Ack) / `#[cfg(not(feature=…))]` — cơ chế lật `feature→all()`, `not(feature)→any()=false` (`mutants.toml:1-20`).
- **Vì sao không phải `v2/test/boot/*.sh`**: các script boot kiểm TAP + `--negative` cho **đồ thị feature/hạ tầng** (vd `product-riscv64.sh --negative no-netsrv`); còn "thiếu một syscall trong driver" là **đột biến ngữ nghĩa** ⇒ đúng chỗ là `mutants.toml` + TAP. Thêm `--negative` mới sẽ phải sửa runner (≈40 dòng) mà không tăng độ phủ.

## 4. Q5 TAP — kịch bản cụ thể (ảnh thật)
**Nơi**: ảnh `ktest` riscv64 (TAP mới, `kbin-riscv64/src/ktest_irq.rs` + `ktest.sh` manifest + `expected.txt` `ktest 74 → 75`) — đúng "TAP thật trên QEMU" của `DECISIONS.md:661`. (a64/x64: chỉ nếu còn ngân sách; thêm TAP phải sửa `EXPECT_TESTS` trong `run-aarch64.sh:242` / `run-x86_64.sh:176`.)

Kịch bản (một cây Cap/MDB, ~90-120 LOC):
1. `Untyped u` (arena) → `Retype IrqControl c` → `GetLine(L)` → `IrqHandler h` (cap trong cùng CNode).
2. `Retype Notification n1` **từ chính `u`** (để `CNode.Revoke(u)` giết được `n1`).
3. `IrqHandler.SetNotification(h, n1)`; ghi `# irq: bind=1 ntfn=<id> handler=<id>`.
4. `CNode.Revoke(cap Untyped u)` ⇒ `n1` chết; **bắt buộc**: `IrqHandlerData.notification == None` (đọc qua API test `irq_handler_bound(h)`), `h` còn sống, `check_caps`/`check_*` xanh.
5. `Retype Notification n2` từ `Untyped` khác (hoặc cùng `u` sau revoke) ⇒ **`ObjId` được tái dùng** (assert `n2 == n1` id, hoặc vòng cấp phát chứng minh tái dùng); `SetNotification(h, n2)` phải **Ok** (không `Busy 14`).
6. Ca âm kèm: bind `n2` cho **TCB khác** khi đã gắn `h` ⇒ `Busy 14`; `SetNotification` với Notification đã chết ⇒ `InvalidCapability 1`.
- Tiêu chí PASS: TAP `ok` + evidence đúng 1 dòng `# irq q5: revoke_unbind=1 rebind=1 objid_reused=1 busy=1`; fail-closed nếu bất kỳ bước nào `Err`.
- Vì sao chạy được nhanh: logic đã được chứng minh trên host ở `invoke417_tests.rs:599-622` ("notification chết thì gỡ liên kết TCB") — Q5 chỉ là **bản ảnh thật** của cùng bất biến, cộng nhánh IrqHandler.

## 5. Rủi ro/bẫy + ước lượng + ranh giới tệp

### Rủi ro (xếp theo khả năng làm đỏ/treo)
1. **Deadlock khoá IRQ (cao nhất)**: handler ngắt **không được** gọi `core_bridge::with_machine` (`core_bridge.rs:44-56`, D2-238, tiền lệ KT-316 COM1). Thiết kế bắt buộc: handler chỉ set **pending bitmap per-hart** (atomic), drain ở điểm an toàn (trước `sret`, hoặc đầu syscall) — khuôn có sẵn: `ipi::drain_current` (`kbin-aarch64/src/trap.rs:96`), `ipi::wait_drain` (`plat-riscv64/src/ipi.rs`).
2. **Mask/Ack ngữ nghĩa**: thiết kế chốt "kernel mask khi nhận, driver `Ack` để unmask" (`docs/v2/ViFastOs-v2-thiet-ke.md:369-371`). Nếu cài "unmask lúc `complete`" thì **bỏ `Ack` không đỏ** ⇒ ca âm #1 SURVIVED (đột biến sống = lỗ hổng bộ kiểm).
3. **SMP affinity**: `SetAffinity(hart)` + PLIC `current_context()`/`context_enabled` (`plic.rs:94,413`) — line enable trên nhiều context ⇒ giao 2 lần. KT-419 nên **ghim BSP** (`hart = 0`) và ghi rõ; enable per-hart để `KT-41x` sau.
4. **Pin dấu chân**: `footprint.rs:230` (≤184.832) chặt hơn `:363` (≤196.608); thêm bảng phải thêm **part** vào `FOOTPRINT_PARTS`/`names`/`bytes`, giữ `padding ≤ 8`; nếu tái dùng Notification/Endpoint có sẵn thì rẻ hơn bảng mới.
5. **`#[ignore]`/`#[should_panic]`/nới ngưỡng**: cấm tuyệt đối (AGENTS §4.3/§4.4). Đừng "sửa test cho xanh".
6. **`expected.txt` + manifest + kernel phải cùng commit** (luật KT-54, `ktest.sh` header): thêm 1 TAP ⇒ sửa cả 3 (và `EXPECT_TESTS` nếu là a64/x64).
7. **`mutants.toml declarations`** (`:27` = 55) phải tăng đúng số mutant thêm; `--lint` đỏ nếu `covered != declarations`.
8. **`unsupported`/`install_at` phải **xoá hẳn** (không để lại) cho method đã cài — khuôn `PageTable` (`check_abi.py:1013-1018`). Quên ⇒ đỏ.
9. **a64/x64 không có object layer** (`impl ArchVmOps` chỉ ở riscv64) ⇒ đừng hứa "MMIO 3 arch"; đừng đụng `cfg(target_arch)` trong core (bị cấm).
10. **`GetMsi` trên x64**: chưa có MSI (chưa có MSI-X programming) ⇒ nếu cài nửa vời sẽ trả `Ok` giả (cấm, D2-53 Q11) — trả `NotSupported` **có tên** và ghi JOURNAL.
11. **Nguồn `IrqControl`**: nếu mở `Retype(IrqControl)` cho mọi Untyped ⇒ leo thang đặc quyền (chiếm line UART/timer). Cần chốt chính sách (câu hỏi 6.1).
12. **Khoá lồng `aobj::machine()`** (KT-417g): nếu hook IRQ gọi object layer **trong** `with_machine` ⇒ lồng `&mut` static (tiền lệ `mem_bridge.rs:133-160`, `obj.rs:95-106`). Drain phải làm **ngoài** vùng găng.

### Ước lượng LOC/tệp (≈1.100–1.500 LOC, 14-16 tệp — **vượt 3 h nếu làm đủ 3 arch + 2 TAP**)
| Tệp | LOC |
|---|---|
| `spec/abi.toml` (2 dòng object + 6 note + comment 346) | ~12 |
| `vifast-core/src/core_irq.rs` (mới) | 260-340 |
| `vifast-core/src/{invoke.rs}` (2 arm + 6 handler + hằng) | 120-160 |
| `vifast-core/src/{objmeta,machine,machine/init}.rs` | 40 |
| `vifast-core/src/{check_ipc,core_finalise}.rs` | 40-50 |
| `vifast-core/src/footprint.rs` | 8 |
| `vifast-plat-common/src/irq.rs` (mới, trait backend) | 90-140 |
| `vifast-plat-riscv64/src/plic.rs` (+ drain ở `user/`) | 80-110 |
| `vifast-plat-aarch64/src/gic.rs` (+ `trap.rs`) | 90-120 |
| `vifast-plat-x86_64/src/apic.rs` (+ dời helper) | 120-150 |
| `vifast-kbin-riscv64/src/ktest_irq.rs` (mới, 4-6 TAP + Q5) | 280-380 |
| `v2/test/boot/{expected.txt,ktest.sh}` | 6-10 |
| `v2/test/mutants.toml` (+1 mutant, declarations) | 15-20 |
| `v2/test/abi/{check_reserved.py,check_abi.py}`, `v2/lib/vifast-abi/src/lib.rs`, `generated.rs` (sinh) | 30-45 |

### Ranh giới tệp để **không** đụng `KT-419b`
- **Cấm chạm**: `spec/abi.toml:242` (`Frame.MapIo/UnmapIo`), `:247` (`IOSpace`), mọi `[method_signature."Frame.MapIo"|"Frame.UnmapIo"|"IOSpace.*"]`; `vifast-abi/src/generated.rs:147-149` (`FRAME_MAPIO/FRAME_UNMAPIO`); `check_reserved.py` mục `IOSpace` + ca âm `IOSpace.Attach` (`:95-99`); `check_abi.py` F6 6 tên Irq (chỉ **cần** giữ, không đổi).
- **Không tạo tệp khớp** `driver_patterns = ["virtio_*","*tcp*","*_svc"]` (`v2/test/baseline/b1.1-ratchet.toml:17-19`) ⇒ `plat-*/src/irq*.rs`, `core_irq.rs`, `ktest_irq.rs` **an toàn** (không đụng ratchet). Không sửa `b1.1-ratchet.toml`.
- Tệp `v2/test/boot/expected.txt`, `ktest.sh`, `mutants.toml` là **dùng chung** với mọi task → Lead phải merge tay (đo bằng `git diff --name-only <base>..<task>` và khai trong JOURNAL như `KT-421` mục (4)).
- 3 tệp Lead sở hữu duy nhất khi merge (không chạm): `v2/user/Cargo.toml`, `v2/user/Cargo.lock`, `v2/test/baseline/b1.1-ratchet.toml`.

## 6. Câu hỏi cho Agent 0 (tối đa 5, cụ thể)
1. **Nguồn `IrqControl`**: chốt `Untyped.Retype(IrqControl)` cho **mọi** Untyped (như `IOSpace`), hay chỉ Untyped "device/kernel-owned" (thêm cờ `FLAG_DEVICE` trong `Untyped.Retype`)? Nếu Retype tự do thì user thường chiếm được line UART/timer — có chấp nhận trong W8h (kèm DoD "chỉ ảnh test") không?
2. **`IrqHandler` có phải đích `Retype` không**, hay chỉ sinh bởi `IrqControl.GetLine/GetMsi` (seL4)? (Ảnh hưởng `check_reserved.py` + `retype_target()`.)
3. **Phạm vi "3 arch" của W8h**: chấp nhận "cài đặt PLIC/GIC/IOAPIC + TAP ảnh thật **chỉ riscv64**, a64/x64 chờ `KT-417l` (động cơ object layer chỉ có ở riscv64)" chứ? Nếu đòi TAP 3 arch trong 3 h thì phải cắt bớt (bỏ `GetMsi`/`SetAffinity` khỏi DoD).
4. **`GetMsi` trên x86_64**: chưa có MSI/MSI-X programming ⇒ W8h trả `NotSupported` **có tên** cho `GetMsi` trên x64 (và giữ `unsupported` trong spec cho riêng method đó) có vi phạm "gỡ `unsupported` cho `IrqControl.{GetLine,GetMsi}`" của DoD không? Hay phải cài MSI thật (thêm ≥ 1 h)?
5. **Ngân sách TAP**: thêm 2 TAP vào ảnh `ktest` (Q5 + ca âm #1) ⇒ `expected.txt 74→76`, và 1 mutant mới (`declarations 55→56`). Có được phép chạm 2 tệp dùng chung đó trong cùng commit `[KT-419]`, hay Lead merge tay?

## 7. Ghi chú thêm (bằng chứng phụ)
- `spec/abi.toml:180` `Busy = 14` ("tài nguyên đang bận (vd IRQ line)") — spec **đã** dự liệu `GetLine` trả `Busy`; dùng đúng mã này khi line/handler đã bị chiếm.
- `DECISIONS.md:621` (nhóm 2, CHỌN A) là ràng buộc cứng: ID 12/13 + SetNotification=0/Ack=1/Clear=2/SetAffinity=3, **cấm** tái dùng `Tcb.BindNotification` cho driver.
- `QUEUE.md:495` DoD 419: `Frame.Map` `device=true` trên "Device Untyped" — hiện **chưa có** Device Untyped (§1.7) ⇒ phần này là **việc mới**, không phải "đã có sẵn để kiểm".
- Test ma trận ktest hiện tại: `v2/test/boot/expected.txt` = `ktest 74`, `ktest-guard 4`, `ktest-user 38`, `ktest-vblk 6`, `ktest-proc 10`, `ktest-con 5`, `ktest-exec 6`, `ktest-ipc 11`, `ktest-netsrv 3`.
