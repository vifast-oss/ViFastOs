# RECON `KT-420c` (W8j) — ViFastOs v2 — chỉ đọc, @ `057927d7`

Ghi chú môi trường: HEAD hiện tại là `057927d7` — **`KT-417j` đang chạy** (mở 12:58 JST) ⇒ cây mã
đang ở giữa chuỗi cắt đổi `KT-417j → KT-417k → KT-417l`; mọi `path:line` dưới đây là **trước**
417l và sẽ dịch sau 417l (đặc biệt `mem_bridge`/`foreign_key`/`aobj::machine()`).

---

## 1. HIỆN TRẠNG

### 1.1 `Tcb.Exec` đang `unsupported`

| Việc | Bằng chứng |
|---|---|
| Object `Tcb` (id 3), method 16 khai `unsupported` + mốc (đã **stale**: còn ghi `KT-420`, trong khi `KT-420` đã DONE và việc này chuyển sang `KT-420c`) | `spec/abi.toml:230` — `16 = { name = "Exec", unsupported = true, install_at = "KT-420", note = "nhận cap Frame chứa ảnh ELF (D2-261 nhóm 4); KHÔNG nhận path/Untyped+offset; VSpace.Map vẫn CẤM (D2-32/D2-98)" }` |
| Chữ ký + 5 mã lỗi | `spec/abi.toml:363-365` `[method_signature."Tcb.Exec"]`: `params = ["tcb","elf_frame","vspace","entry_arg?"]`, `returns = []`, `errors = ["InvalidCapability","WrongObjectType","InsufficientRights","InvalidArgument","NotSupported"]`, note "CHƯA CÀI (unsupported tới KT-420)" |
| Hằng sinh + golden | `v2/lib/vifast-abi/src/generated.rs:377` `("Tcb.Exec", &["tcb","elf_frame","vspace","entry_arg?"], &[])`; `docs/abi.md:98` bảng chữ ký — **cả hai sinh tự động** bởi `v2/tools/vifast-gen/gen.py` (`step_gen` = `vifast-gen --check`) ⇒ sửa spec phải regen 2 golden |
| Core: hằng có, **không** có nhánh dispatch | `v2/kernel/vifast-core/src/invoke.rs:157-160` (`TCB_EXEC`); `invoke.rs:400-460` match `(c.ty, method)` **không** có `(Tcb, 16)` ⇒ rơi `_ => bump(&DENIED); NotSupported 18`; `invoke.rs:1331-1353` `is_whitelisted` không có `Tcb, TCB_EXEC` |
| Máy kiểm bắt buộc giữ `unsupported` | `v2/test/abi/check_abi.py:978-1002` danh sách canh `("Tcb", ["Exec"], "KT-420")` ⇒ đòi `unsupported is True` **và** `install_at == "KT-420"` |
| 2 ca âm F5 đột biến đúng hai trường đó | `v2/test/abi/check_abi.py:534-546` (`âm F5: Tcb.Exec mất unsupported = true`, `âm F5: install_at KT-420→KT-421`) |
| Đếm ca selftest chốt cứng | `v2/test/abi/check_abi.py:23` `SELFTEST_CASES_EXPECTED = 29` |
| Danh sách F6 (13 chữ ký phải có `errors`) có `Tcb.Exec` | `v2/test/abi/check_abi.py:844` |
| Test khẳng định "chưa cài" | `v2/kernel/vifast-core/src/invoke417_tests.rs:575-596` (`exec_chua_cai_tra_not_supported`: method 16, length 3, MR1=0 ⇒ `NotSupported 18`); `v2/kernel/vifast-core/src/invoke_tests.rs:84` (`!is_whitelisted(Tcb, TCB_EXEC)`) |

### 1.2 `exec` hiện chạy ở đâu, nạp ELF thế nào

- **Kernel-mediated, CHỈ riscv64**: `v2/kernel/vifast-plat-riscv64/src/exec.rs` (287 dòng).
  `exec(...)` (`:236`) tra `path` trong `ImageTable` nhúng (`MAX_IMAGES = 8`) → `exec_bytes(...)`
  (`:262`) 6 bước **nguyên tử**: (1) tra path; (2) `user::load_init_slot` vào VSpace **mới**;
  (3) `m.tcb_set_tls(tcb, 0)`; (4) `init_pages::release_with` giải phóng ảnh cũ; (5) hoán `*cur`;
  (6) đo `objects/frames/caps` + `check_objmem` ⇒ `ExecReport` (`:150-180` có `no_leak()/recycled()`).
  Lý do kernel-mediated ghi ngay đầu tệp (`exec.rs:1-30`): ABI chưa có method nào cho U-mode yêu
  cầu exec; nợ ở `v2/docs/k6-exec.md` §6.
- **Nạp ELF thật** (đường chuẩn để `Tcb.Exec` tái dùng): `v2/kernel/vifast-plat-riscv64/src/user/load.rs`
  `load_init_slot_with_stack` (`:73`): `vifast_elf::parse(bytes, EM_RISCV, USER_BASE, USER_TOP)`
  (`:78`) → kiểm W^X + không chạm guard/stack (`:80-100`) → với **từng trang**: `m.retype(untyped,
  Frame, 12)` + `write_page(pa, data)` (physmap `write_bytes`, `:300-313`) + `m.map(vspace, va,
  frame, flags)` (`:132-190`) → stack user + guard (`:181`) → trang IPC buffer (`:194-215`) → walk
  lại PTE chứng minh `wx=0`/`flags_ok`/`high_half_unmapped`/`guard_unmapped` (`:245-300`).
- **Đường kích hoạt hiện tại**: shell U-mode `run <path>` (`v2/user/programs/shell.rs:551+`,
  `#[cfg(shell_exec)]`) → `EP_EXEC` (`v2/kernel/vifast-kbin-riscv64/src/proc_abi.rs:188-189`,
  `EXEC_REQ = 0x620`) → `proc_exec.rs:188` `read_file` (`proc_fs.rs:473`) → `exec::exec_bytes`.
  `exec` **không** phải syscall/invocation ⇒ sau `KT-420c` phải có đường invocation.
- **aarch64/x86_64 KHÔNG có `exec.rs`**: chỉ loader tĩnh `userload.rs` dùng `bootmem::alloc_boot_frame()`
  + `VSpace<M>`/`TableMemory` của arch — `vifast-plat-aarch64/src/userload.rs:187-259` (`load_elf`),
  `vifast-plat-x86_64/src/userload.rs:160-227`. Không có động cơ VM object-layer, không có `Untyped`.
  `SyscallEnv` của hai arch **không cài `invoke`**: `plat-aarch64/src/syscall_env.rs:128`,
  `plat-x86_64/src/syscall_env.rs:323` ⇒ mọi invocation hiện trả `NotSupported`.
- **`entry_arg` chưa tồn tại ở đâu**: trapframe exec hiện đặt `sepc = entry`, `sp = USER_STACK_TOP`,
  **mọi GPR = 0** — `v2/kernel/vifast-plat-riscv64/src/user/user_tls.rs:77-85` (`exec_frame`).

### 1.3 `PageSource` (từ `KT-420`) đã có gì / còn thiếu gì

- `v2/user/runtime/page.rs` (555 dòng): trait `PageSource` (`:44-56`; `alloc_page() -> Option<usize>`,
  `pages_total()`; VA `0` = "chưa có trang"); `StaticPages` (`:60-140`, `restore()` fail-closed);
  `ArenaState`/`PageArena` (`:150-280`; `alloc(size, align, &mut impl PageSource) -> Option<usize>`).
- Cấp phát thật: `v2/user/runtime/lib.rs:966-1127` `mod heap` — `HEAP_PAGES = 2` (`:987`),
  `HEAP_BYTES = 8192` (`:991`), `static ARENA: [u8; 8192]` trong `.bss` (`:1001`), `GlobalAlloc`
  `BumpAlloc` (`:1090+`), hết chỗ ⇒ `# u1a: alloc fail …` + `Exit(95)` (`fail_named`).
- Tái xuất: `v2/user/runtime/lib.rs:75` `#[cfg(any(test, rt_alloc))] pub mod page;`;
  `v2/user/rt/lib.rs:63` `pub use vifast_user_abi::page::{ArenaState, PageArena, PageSource,
  StaticPages, PAGE_SIZE}` — `vifast-rt` là `#![forbid(unsafe_code)]` (`rt/lib.rs:4`).
- **Thiếu**: (a) **không** có impl `PageSource` nào khác `StaticPages` (grep toàn `v2/`: chỉ `page.rs`;
  `vifast-vfs::PageSource` là trait **khác**); (b) **không** có `alloc_pages(n)` — nợ ghi ở
  `v2/agent/JOURNAL/kt420-user-idl.md:296` mục 6.2; (c) **không** có luật "trang nào của ai";
  (d) `KT-420b` **không** làm phần này (đã DONE chỉ BootCapLayout + EP_*), `D2-264:702` chuyển trọn
  sang `KT-420c`.
- **Ràng buộc ảnh**: `v2/test/boot/product-riscv64.sh:250-257` pin evidence
  `^# u1a: rt up heap_bytes=8192$` và `^# u1a: heap used=[1-9][0-9]*/8192$` (in từ
  `v2/user/programs/u1a.rs:48,64`) ⇒ **không được đổi cỡ 8192** nếu không sửa expectation.
- Đường gỡ nghẽn đã được Agent 0 phân tích: `v2/agent/reports/GOI-DUYET-AGENT0-2026-11-28/03-tra-loi-ky-thuat-VmObjMeta-BootCap-EP.md:128-140`
  — "**Đường đã có sẵn trong ABI không cần cap trang lúc boot**: `Tcb.Exec(tcb, elf_frame, vspace,
  entry_arg?)` cho **cha** sở hữu không gian địa chỉ của con"; `boot_abi` **giữ 2** (thêm trường
  trang ⇒ bump 3; tripwire ở `v2/lib/vifast-abi/tests/boot_caps_layout.rs:12-15`).

---

## 2. KẾ HOẠCH TỐI THIỂU

### (a) Chữ ký chính xác + `entry_arg`

`Tcb.Exec(tcb, elf_frame, vspace, entry_arg?)` — `tcb` là **chính cap đã gọi** (`c`, giống
`Tcb.Configure/SetTls/Resume/Suspend`), nên **MR**:

| MR | Ý nghĩa | Kiểm |
|---|---|---|
| MR0 | CPTR `Frame` chứa ảnh ELF (trong CSpace **caller**) | loại ⇒ 2; `RIGHT_READ` (và nếu cần ghi byte ⇒ `RIGHT_WRITE`) ⇒ 3 |
| MR1 | CPTR `VSpace` đích (CSpace caller) | loại ⇒ 2; `RIGHT_WRITE` ⇒ 3 |
| MR2 | `entry_arg?` (tham số truyền cho ảnh mới) | arity `length ∈ {2,3}`; khác ⇒ 5 |

Trả `a1 = entry` (đọc từ ELF — chính là giá trị đã ghi vào `TcbData.entry`) để TAP đối chiếu cùng
một số; `a0 = 0`.

Thi công (giữ `invoke.rs` dưới trần R1 1.500 — hiện **1373** dòng):

1. `v2/kernel/vifast-core/src/invoke_exec.rs` (mới, ~130-170 dòng) — thân `fn exec(m, tcb, slot, c,
   args, len, env)`; nhánh `(ObjType::Tcb, TCB_EXEC) => exec(...)` ở `invoke.rs:452-454`
   (+ `(Tcb, TCB_EXEC)` vào `is_whitelisted` `:1331-1353`). Tiền lệ đặt tên: `KT-417j` dựng
   `invoke_vm.rs` đúng lý do R1 (`D2-268`).
2. **Không thêm method trait mới**: dùng lại `SyscallEnv::invoke(op, &mut S::Vm)`
   (`v2/kernel/vifast-core/src/syscall.rs:242-248`) với `InvokeOp { ty: ObjType::Tcb, method: 16,
   obj: tcb, aux_obj: vspace_obj, aux2_obj: frame_obj, key/aux_key/aux2_key: 0, args }`. Hook arch
   trả `InvokeOutcome::Value(entry)` (`invoke.rs:87-99`). Nhờ vậy **0 ảnh hưởng 23 `impl
   SyscallEnv`** và không phải sửa test host nào.
3. Áp trạng thái core **tái dùng nguyên khuôn `configure`**: `m.tcb_configure_invocation(slot,
   TcbConfigure { entry: Some(entry), vspace: VspaceUpdate::Set(SlotRef::new(cspace, MR1)), ..EMPTY })`
   (`v2/kernel/vifast-core/src/core_tcb/configure.rs:104`) rồi `env.tcb_vspace(tcb, vspace_obj)`
   (khuôn `invoke.rs:645-672`; arch tiêu thụ ở lần vào U-mode kế tiếp). `entry_arg` **không** thêm
   trường vào `TcbCore` (giữ `size_of::<TcbData>()`/pin `Machine` = 179.824 B): arch giữ riêng
   (khuôn `RESUME_PC/RESUME_TCB` của `plat-aarch64/src/syscall_env.rs:71-73`) và nạp vào **thanh ghi
   tham số thứ nhất** (`a0`/`x0`/`rdi`) khi vào U-mode; các GPR khác = 0 như `exec_frame`.

### (b) 3 arch cài ở đâu

- **riscv64 — cài thật**: nhánh mới trong `v2/kernel/vifast-plat-riscv64/src/mem_bridge.rs`
  (`invoke()`, chạy **sẵn dưới `with_kernel_root`** — `user/mem.rs:197` bọc
  `with_kernel_root(|| crate::mem_bridge::invoke(op))`, nên **physmap đọc được** để lấy bytes ELF
  từ PA của `elf_frame`; đây là lý do phải đi qua hook chứ không phải core). Tái dùng
  `user::load_init_slot`-style: `vifast_elf::parse` → W^X → cấp Frame + `write_page` + `m.map` cho
  từng segment. **Nguồn Frame đích**: `Untyped` **của VSpace đích** (cùng nguồn mà
  `vm/vspace.rs:100-110` dùng cho bảng trang qua `vspace_untyped`) — không cần tham số Untyped
  thứ 4, đúng chữ "KHÔNG nhận `Untyped+offset`". Stack + IPC buffer cũng cấp từ Untyped đó (xem
  Q5). Không dùng `add_boot_vspace`/`add_boot_frame` (chỉ a64/x64 mới có) — rv có `Untyped` thật.
- **aarch64/x86_64**: `SyscallEnv` **không cài `invoke`** ⇒ nhánh `Tcb.Exec` rơi vào mặc định
  `Err(NotSupported 18)` (`syscall.rs:246-248`). **Mã 18 có trong `errors`** của spec ⇒ hợp lệ về
  ABI, cùng tiền lệ `tcb_vspace` trả `VspaceOutcome::Unsupported` (`syscall.rs:290-292`). Muốn cài
  thật phải: đọc bytes từ Frame boot (`add_boot_frame` — chỉ có **sau `KT-417j`**, nhánh
  `vm_map` Frame boot `Meta.untyped == None, pa = Meta.offset`), cấp frame từ `bootmem`, dựng
  `VSpace<M>` từ `add_boot_vspace`, và cài `SyscallEnv::invoke` cho cả hai arch — **~150-200 LOC/arch**
  (xem Q2 để chốt phạm vi).
- **Dependency drift cần biết**: `D2-264:702` ghi phụ thuộc `KT-417h, KT-420b`; `QUEUE.md:499`
  ghi `KT-417l, KT-420b`; `D2-268:509` đã chuyển `KT-420c` sang **`KT-417l`**. Code phải viết trên
  cây **sau 417l** (không còn `core_foreign.rs`, `foreign_key`, `static mut MACHINE`,
  `aobj::machine() == 0`, `vm::CapId(u16)`).

### (c) `MmioRegion`/`DmaBuf` — API an toàn, kiểm biên (0 `unsafe` ở driver)

Chỗ đặt: `v2/user/runtime/mmio.rs`, `v2/user/runtime/dma.rs` (đã thuộc allowlist R5
`v2/bin/lib/util.sh:197-214`, dòng 206: `"$root"/user/runtime/*`), gate
`#[cfg(any(test, rt_alloc))]` (hoặc cfg mới `mmio`) để **không đổi byte ELF** ảnh không dùng —
đúng khuôn `page` (`runtime/lib.rs:75`). Re-export ở `runtime/lib.rs` + `v2/user/rt/lib.rs:63`.

```rust
// mmio.rs — mọi truy cập volatile trên VA **user** (Frame Device đã map bởi cha qua Frame.Map)
pub struct MmioRegion { base: usize, len: usize }
impl MmioRegion {
    pub const fn new(base: usize, len: usize) -> Option<Self>; // None: base==0, len==0,
                                                               // base+len tràn, base/len lệch 4
    pub const fn len(&self) -> usize;
    pub fn read_u8(&self, off: usize) -> Option<u8>;    // None khi off+1 > len
    pub fn read_u16(&self, off: usize) -> Option<u16>;  // None khi off+2 > len hoặc off lẻ
    pub fn read_u32(&self, off: usize) -> Option<u32>;  // None khi off+4 > len hoặc off%4 != 0
    pub fn read_u64(&self, off: usize) -> Option<u64>;
    pub fn write_u8(&mut self, off: usize, v: u8) -> Result<(), MmioError>;
    pub fn write_u16(&mut self, off: usize, v: u16) -> Result<(), MmioError>;
    pub fn write_u32(&mut self, off: usize, v: u32) -> Result<(), MmioError>;
    pub fn write_u64(&mut self, off: usize, v: u64) -> Result<(), MmioError>;
    pub fn read_block(&self, off: usize, out: &mut [u8]) -> Result<(), MmioError>;
    pub fn write_block(&mut self, off: usize, src: &[u8]) -> Result<(), MmioError>;
}
pub enum MmioError { OutOfBounds, Unaligned, Null }

// dma.rs — buffer do cha cấp (Frame) + IOVA do IOSpace.Attach (KT-419b) cấp; module này KHÔNG map DMA
pub struct DmaBuf { va: usize, len: usize, iova: u64 }
impl DmaBuf {
    pub const fn new(va: usize, len: usize, iova: u64) -> Option<Self>;
    pub const fn len(&self) -> usize; pub const fn iova(&self) -> u64; pub const fn va(&self) -> usize;
    pub fn sync_for_device(&self);  // core::sync::atomic::fence(SeqCst) + compiler_fence
    pub fn sync_for_cpu(&self);
    pub fn as_slice(&self) -> Option<&[u8]>;        // None nếu va==0/len==0
    pub fn as_mut_slice(&mut self) -> Option<&mut [u8]>;
}
```

Quy tắc: **(1)** kiểm biên + căn lề **trước** khi tạo con trỏ/đọc; sai ⇒ `None`/`Err` có tên, không
panic, không cắt ngầm. **(2)** `unsafe` chỉ nằm trong 2 tệp này (allowlist), **không** ở crate
driver (`netsrv`/`blksrv`/… **bắt buộc** `#![forbid(unsafe_code)]`, `D2-264:711`). **(3)**
`sync_for_*` **chỉ** fence — **không** asm cache: `D2-101` (DECISIONS:173) chỉ cho `ecall` +
`read_volatile/write_volatile` trên VA user, **cấm** lệnh đặc quyền/CSR/physmap. Cache maintenance
aarch64 cho DMA là **nợ** (Q1). **(4)** `MmioRegion`/`DmaBuf` chỉ hợp lệ trên VA đã map `U` bởi cha
(`Frame.Map` `flags.device=true` cho MMIO; `Frame.Map` RW cho DMA) — driver nhận `va`/`iova` qua
protocol, **không** tự tạo.

### (d) `exec(path)` ở User Space

Hiện `exec(path)` **chỉ** có ở kernel (`exec.rs`, §1.2) và FS còn ở kernel tới **`KT-422`**
(`spec/protocols/fs.vidl` mới có hợp đồng + stub `vifast-idl`; **chưa có `fssrv`**). Vì vậy tối thiểu:

1. `v2/user/rt/exec.rs` (mới, `#![forbid(unsafe_code)]` của crate `rt`): wrapper an toàn
   `pub fn exec_at(elf_frame_cptr: u64, vspace_cptr: u64, entry_arg: Option<u64>) -> Result<u64, u64>`
   = `call(tcb_cptr, MessageInfo::new(TCB_EXEC_LABEL = 16, length = 2|3), [elf_frame, vspace,
   entry_arg.unwrap_or(0)])` (`call` có sẵn ở `v2/user/runtime/lib.rs:843`; hằng method lấy từ
   `vifast_abi::TCB_EXEC`, **không** viết số tay).
2. `pub fn exec(path: &[u8])` = (a) đọc bytes qua endpoint `fs` vào **Frame** mà caller đã giữ
   (cần `fs::Client` — chỉ khả dụng **sau `KT-422`**); (b) nếu chưa có ⇒ trả lỗi có tên
   (`# exec: no-fs`/`NotSupported`) + ghi nợ. **Không** tự thêm endpoint/ABI.
3. Ảnh test dương: cấp `Frame` + `VSpace` từ `loop` arena sẵn có (`proc_abi.rs:LOOP_ARENA = 23`)
   hoặc từ `ktest` rig, ghi bytes ELF vào Frame qua VA đã map, gọi `Tcb.Exec` ⇒ chạy ảnh mới.

---

## 3. TEST / CA ÂM (mã lỗi + TAP)

| Ca | Mã lỗi kỳ vọng | Ghi chú |
|---|---|---|
| `elf_frame` CPTR trỏ ô 0 (cap `CNode`) hoặc cap không phải `Frame` | **2** `WrongObjectType` | `aux_cap` sẵn: `invoke.rs:1151-1182` |
| `elf_frame` thiếu `RIGHT_READ` (nếu đòi `RIGHT_WRITE` để zero-fill cũng là **3**) | **3** `InsufficientRights` | |
| cap TCB gọi thiếu `RIGHT_WRITE` | **3** | cùng luật `configure/set_tls/resume` |
| `length` = 0/1/4 (arity ≠ 2,3) | **5** `InvalidArgument` | D2-104 |
| ELF hỏng: magic/e_machine sai, segment ngoài file, `e_entry` = 0 | **5** (`ElfError` → 5) | hiện `exec` trả `ExecError::Load/NotFound` — phải ánh xạ sang mã ABI |
| Segment `W+X` (hoặc `Device+X`) | **4** `WxViolation` | `vifast-elf::parse` từ chối `WriteAndExecute`; **mã 4 chưa nằm trong `errors`** ⇒ Q4 |
| `vspace` sai loại | **2** | |
| `vspace` thiếu `RIGHT_WRITE` | **3** | |
| VA segment đã map trong VSpace đích (chồng) | **10** `AlreadyMapped` | từ `vm/vspace.rs:41+` |
| `Untyped` của VSpace hết chỗ (segment + stack + bảng trang) | **9** `NotEnoughMemory` | `errors` chưa khai ⇒ Q4 |
| Nền tảng không có động cơ (a64/x64 hôm nay) | **18** `NotSupported` | đã có trong `errors` |

TAP/host cần chạm:
- `v2/kernel/vifast-kbin-riscv64/src/ktest_exec.rs` — thêm TAP dương `# exec: via=tcb.exec …` +
  ca âm; regex ở `v2/test/boot/ktest.sh:742` (vùng `# exec:`), số TAP nối tiếp 1..N trong
  `v2/test/boot/expected.txt` (mỗi ảnh TAP liên tục 1..N).
- `v2/kernel/vifast-core/src/invoke417_tests.rs:575-596` — **đảo** ca (g) thành "đã cài" + ca âm
  cptr/arity/quyền qua `FakeEnv` cài `invoke` (mẫu `ProbeEnv` ở `kt417g_tests.rs:71`);
  `invoke_tests.rs:84` đảo `is_whitelisted`.
- `v2/test/abi/check_abi.py` — chuyển `Tcb.Exec` sang nhánh "ĐÃ CÀI" (khuôn `PageTable.{Map,Unmap}`
  `:1003-1021`), 1-đổi-1 hai ca F5 (`:534-546`), có thể thêm ca âm "Exec quay lại unsupported ⇒ đỏ";
  nếu thêm/bớt ca ⇒ sửa `SELFTEST_CASES_EXPECTED` **có chủ ý** (`:23`), không nới để qua cổng.
- Host test `mmio`/`dma`/`page` (dương + vượt biên + lệch căn): chạy bằng `rustc --test` như
  `page.rs` — **nhưng** dòng nối nằm ở `v2/bin/lib/steps_check.sh:60-80` ⇒ **chỉ Lead được sửa**
  (D2-253/D2-245). Không có dòng đó thì test chỉ chạy ở T0 (không phải cổng).

---

## 4. RỦI RO / BẪY + LOC + RANH GIỚI `KT-419b`

1. **Trần R1**: `invoke.rs` = **1373/1500** dòng ⇒ bắt buộc tách tệp (`invoke_exec.rs`), không nhồi.
2. **Byte ảnh**: module mới trong shim phải gate `#[cfg(any(test, rt_alloc))]`; nếu biên dịch vô
   điều kiện ⇒ đổi byte ELF `hello`/`shell` (D2-109/D2-111) + lệch bằng chứng.
3. **Pin `# u1a: heap_bytes=8192` / `…/8192`** ở `product-riscv64.sh:250-257` ⇒ đổi cỡ heap/nguồn
   trang là **đổi harness** (cần Lead/A0). Cách rẻ: giữ 8192, chỉ đổi *nguồn* (trang thật do loader
   cấp) và **in thêm** `src=frame frames=N` để chứng minh.
4. **Dòng `# build:`**: `kbin-riscv64/src/main.rs:51-93` + `vifast-kbuild/src/identity.rs`; chạm
   `spec/`, `v2/user/**/Cargo.toml`, `build.rs`, danh sách `--cfg` ⇒ fingerprint đổi ⇒ **mọi phép
   đo cũ không tái dùng được** (§6.3) ⇒ tốn 1 đợt T2.
5. **`KT-417j` đang chạy** (và `417k`, `417l` sau đó) sẽ **xoá chân** mọi code bám
   `aobj::machine()`/`foreign_key`/`mem_bridge`/`vm::CapId(u16)`. Viết `Tcb.Exec` trên API cũ =
   chắc chắn conflict. **Rủi ro tiến độ số 1.**
6. **`Frame`/`VSpace` boot chưa map được**: nhánh `vm_map` Frame boot (`Meta.untyped == None`,
   `pa = Meta.offset`) + `add_boot_{frame,vspace}` là sản phẩm của `KT-417j`; a64/x64 **không** có
   trước đó ⇒ viết trước 417j sẽ ĐỎ.
7. **Allowlist `D2-17`**: `v2/bin/lib/util.sh:197-214` chỉ cho `boot/*`, `kernel/vifast-plat-*`,
   **`user/runtime/*`**, `vifast-sync`, `vifast-objmem`. `v2/user/rt/*`, `v2/user/namesrv/*`,
   `v2/user/programs/*` **0 unsafe** (`forbid`). `from_raw_parts`/asm nằm ngoài câu chữ `D2-101`
   ⇒ Q1. Cấm thêm `cfg(target_arch)` vào kernel/runtime (AGENTS §4.8).
8. **W^X + stack**: `Tcb.Exec` phải map stack (spec **im lặng** — Q5) và giữ `wx=0`,
   `high_half_unmapped`, `guard_unmapped` như `user/load.rs:245-300`; thiếu ⇒ vi phạm D2-67 dù ảnh
   vẫn chạy (`check_objmem` chỉ bắt một phần).
9. **`Frame` đích ≥ 2 MiB**: ELF phải nằm trong **1** Frame (PA liên tục) — `frame_size_bits` chỉ
   12/21/30 (`vm/check.rs:325`), `Frame.Map` cấm 1 GiB (`vm/vspace.rs:74-77`) ⇒ phải chốt ELF ≤
   `1 << size_bits` và trả 5/9 khi vượt; đây là ca âm dễ quên.
10. **Phụ thuộc 417l xong mới có** `Machine == 179.824 B` pin / `foreign_key == 0`; nếu thêm trường
    `TcbCore` cho `entry_arg` (+8 B × 64 = +512 B) ⇒ **có thể vượt** trần 184.832 B/D2-84 196.608 B
    ⇒ thiết kế hiện tại **không** thêm trường (arch giữ `entry_arg`).

**Ước lượng LOC `[ƯL]`**:

| Vùng | Tệp | LOC |
|---|---|---|
| core | `invoke_exec.rs` (mới) + 1 nhánh dispatch + whitelist + bộ đếm | 130-170 |
| core test | `invoke417_tests.rs` (đảo (g) + ca mới), `invoke_tests.rs` | 120-160 |
| spec + máy kiểm | `abi.toml` (2 chỗ) + `check_abi.py` (watch + F5 + hằng) + regen 2 golden | 40-60 |
| riscv64 | `mem_bridge.rs` nhánh `Tcb.Exec` (tái dùng `user/load.rs`) | 110-150 |
| riscv64 (nếu tách nguồn bytes) | `user/load.rs` tham số hoá "bytes từ Frame PA" | 40-80 |
| a64/x64 | `NotSupported` = **0**; cài thật = 150-200/arch | 0 hoặc 300-400 |
| user safe | `runtime/mmio.rs` + `runtime/dma.rs` + host test | 300-380 |
| user PageSource | `page.rs` (nguồn thật + `alloc_pages` + test) | 90-140 |
| user rt | `rt/exec.rs` + re-export | 70-110 |
| TAP/harness | `ktest.sh` + `expected.txt` + `ktest_exec.rs` | 40-70 |

⇒ phương án "rv thật + a64/x64 = 18 + Mmio/Dma + PageSource tối thiểu" ≈ **900-1.100 LOC** ⇒
**vượt 3 h** nếu làm đủ 4 mảng. Khuyến nghị cắt còn 2 mảng (Tcb.Exec rv + `MmioRegion`/`DmaBuf`),
chuyển `PageSource` thật + `exec(path)` sang task sau — cần A0 chốt (Q2/Q3).

**Ranh giới với `KT-419b`** (`QUEUE.md:500`, `D2-264:711`):

- `KT-419b` giữ **`IOSpace` (14)** + **`Frame.{MapIo,UnmapIo}`** + trait `IommuOps` + `virtio-iommu-pci`
  3 arch + ca âm "DMA ngoài `IOSpace`" (W8i, **trước** `KT-420c`).
- `KT-420c` giữ **`Tcb.Exec` (16)** + `v2/user/runtime/{mmio,dma}.rs` + re-export `vifast-rt` +
  `page.rs`. **Không** cài `MapIo`/`IOSpace`; `DmaBuf` chỉ là **buffer an toàn** (va/len/iova) —
  `iova` do caller lấy từ `IOSpace.Attach`, `KT-420c` **không** map DMA, **không** đụng IOMMU.
- Chồng tệp: `spec/abi.toml` (mục khác nhau nhưng cùng `check_abi.py` + golden ⇒ **tuần tự**, đúng
  lịch `W8i → W8j`), `v2/test/boot/{expected.txt,ktest.sh}` (TAP nối tiếp), `v2/user/Cargo.toml`
  (chỉ **Lead** sửa lúc merge nếu thêm crate).

---

## 5. CÂU HỎI CHO AGENT 0 (5)

1. **`D2-101` vs `unsafe` mới**: `MmioRegion` dùng `read_volatile/write_volatile` (đã được D2-101
   cho phép), nhưng `DmaBuf::as_slice/as_mut_slice` cần `core::slice::from_raw_parts` — dạng **chưa**
   có trong D2-101. Cho phép trong `v2/user/runtime/dma.rs` (kèm kiểm biên + `# Safety` + review
   disassembly), hay cấm ⇒ chỉ expose `read_u8/write_u8` từng byte?
2. **Phạm vi "3 arch"**: chấp nhận whitelist method ở core 3 arch + cài thật **riscv64**, còn
   a64/x64 trả `NotSupported 18` (mã có trong `errors`, cùng tiền lệ `tcb_vspace → Unsupported`) và
   ghi nợ **sau `KT-417l`**? Hay bắt buộc cài thật cả a64/x64 trong 3 h (⇒ phải cắt `PageSource` +
   `exec(path)`, và rủi ro không kịp vì a64/x64 chưa có động cơ VM/`add_boot_*`)?
3. **`exec(path)` ở User Space**: FS còn ở kernel tới `KT-422` (`fs.vidl` chưa có server). Cho phép
   DoD chỉ gồm `vifast_rt::exec::exec_at(elf_frame, vspace, entry_arg)` + ghi nợ `exec(path)` cho
   `KT-422`, hay đòi thêm đường đọc tệp kernel-mediated (mở endpoint/ABI mới)?
4. **`errors` của `Tcb.Exec`**: được phép **thêm** `WxViolation` (4) và `NotEnoughMemory` (9) —
   hai mã mà loader chắc chắn trả — vào `[method_signature."Tcb.Exec"].errors`? Nếu không, phải
   ánh xạ W^X/hết chỗ về `InvalidArgument 5` (mất thông tin, TAP khó phân biệt).
5. **Heap `PageSource` & pin 8192**: `product-riscv64.sh:250-257` pin `heap_bytes=8192` và
   `heap used=…/8192`. Cho phép (a) giữ **8192 B** nhưng đổi **nguồn** sang trang thật do loader cấp
   (`Frame`), in thêm `src=frame frames=N` (TAP cũ vẫn xanh) — hay (b) đổi cỡ heap và sửa
   expectation (thay đổi harness — ai duyệt)?
