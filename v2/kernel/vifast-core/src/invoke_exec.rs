// SPDX-License-Identifier: Apache-2.0 OR MIT
//! **`KT-420c` (`D2-269` Q2/Q3/Q4)** — `Tcb.Exec` (method **16** của object `Tcb`): nạp một ảnh
//! ELF từ cap `Frame` vào **VSpace đích** rồi giao ảnh đó cho TCB đã gọi.
//!
//! # Hợp đồng ABI (`spec/abi.toml` `[method_signature."Tcb.Exec"]`)
//!
//! | MR | Nghĩa | Kiểm |
//! |---|---|---|
//! | `MR0` | CPTR `Frame` chứa **byte ảnh ELF** (CSpace **caller**) | sai loại ⇒ `WrongObjectType` **2**; thiếu `RIGHT_READ` ⇒ **3** |
//! | `MR1` | CPTR `VSpace` **đích** (CSpace **caller**) | sai loại ⇒ **2**; thiếu `RIGHT_WRITE` ⇒ **3** |
//! | `MR2` | `entry_arg?` — giá trị `a0` của ảnh mới | arity `length ∉ {2,3}` ⇒ `InvalidArgument` **5** |
//!
//! Trả **`a1 = entry`** — đúng `TcbData.entry` vừa ghi (một nguồn; TAP đối chiếu cùng một số),
//! `a0 = 0`. **KHÔNG** có tham số `path` (`exec(path)` chuyển `KT-422`, `D2-269` Q3) và **KHÔNG**
//! nhận `Untyped+offset` (`D2-99(f)`).
//!
//! # Vì sao loader nằm ở **core**, không nằm ở hook object layer
//!
//! `KT-417k`/`KT-417l` (`D2-268`/`D2-269`) đã **xoá** động cơ object layer thứ hai: byte/PA/PTE/
//! cap chỉ còn **một** chủ (`Machine<S,O>`), sáu phép VM chạy thẳng `invoke_vm` trên **cùng** cây
//! Cap/MDB. Hook [`SyscallEnv::invoke`] vì vậy **không còn** chạm được `Machine` (nó chạy **bên
//! trong** vùng găng `with_machine`; khoá `IrqMcsLock` **không** tái nhập — `D2-238`). Nên
//! `Tcb.Exec` — phép **cấp Frame + ghi byte + map** — chạy trên cây core đúng khuôn `invoke_vm`;
//! phần **phần cứng** (physmap/PTE/`sfence`) đi qua [`ArchVmOps`] như mọi phép VM khác
//! (`KernelRootArchVm` của riscv64 tự chuyển `satp` về kernel root quanh mỗi truy cập), còn bố cục
//! ảnh user (`e_machine`, cửa sổ user, stack, IPC buffer) do **arch** khai qua
//! [`ArchVmOps::user_image`] — core **không** biết arch nào (`AGENTS §4.8`).
//! `entry_arg` đi tiếp cho arch qua **hook sẵn có** [`SyscallEnv::invoke`] (`D2-269` Q2: arch giữ
//! giá trị, nạp vào `a0`/`x0`/`rdi` khi vào U-mode; **0 method trait mới**).
//!
//! # Nguồn Frame đích (`D2-269` Q2)
//!
//! `Untyped` **đứng sau VSpace đích** (`Meta.untyped` của chính object VSpace — cùng nguồn mà
//! động cơ dùng để cấp bảng trang cho nó), **không** đòi thêm tham số `Untyped` thứ tư. Hết chỗ ⇒
//! `NotEnoughMemory` **9**; VA đã map ⇒ `AlreadyMapped` **10**.
//!
//! # W^X / guard / stack
//!
//! `vifast_elf::parse_metadata` từ chối segment `W+X`, segment ngoài cửa sổ user, segment chồng
//! lấn và `e_entry` rỗng ⇒ `WxViolation` **4** / `InvalidArgument` **5**. Ảnh phải nằm **trọn**
//! trong **một** Frame (`ELF ≤ 1 << size_bits`; `Frame.Map` cấm Frame 1 GiB — `D2-66`) và **không**
//! được chạm vùng stack/guard — kiểm **trước** khi cấp Frame nào (nguyên tử). Stack user ở đỉnh
//! `layout.stack_top`, trang **guard** ngay dưới **không** map; trang IPC buffer (`R|W|U|NX`, zero)
//! map tại `layout.ipc_buffer_va` — cùng bố cục `user/load.rs` của riscv64.
//!
//! # Nguyên tử
//!
//! Mọi phép kiểm **hình dạng** (cap/quyền/arity/ELF/cửa sổ/stack) chạy **trước** khi cấp Frame;
//! lỗi giữa chừng (hết Untyped/slot/bảng) **rollback** đúng những gì đã cấp ([`LoadedPages`]: gỡ
//! mapping rồi `revoke`) nên hỏng **không** để lại Frame mồ côi — giữ bất biến `check_objmem`.

use crate::error::{CapId, CapInfo, KError, ObjId, ObjType, SlotRef};
use crate::invoke::{bump, ALLOWED, DENIED, TCB_EXEC};
use crate::machine::Machine;
use crate::spec::{RIGHT_READ, RIGHT_WRITE};
use crate::syscall::{SyscallEnv, VspaceOutcome};
use crate::vm::{ArchVmOps, MapFlags, UserImageLayout};

/// Số byte **đầu** ảnh đọc lên để lấy ELF header + bảng program header (64 + 16×56 = 960 B).
///
/// `vifast_elf::parse_metadata` **chỉ** cần chừng này (đúng đường `exec-from-FS` của nó): nội dung
/// segment được chép **thẳng** PA→PA theo từng trang, không cần buffer cả ảnh — core `no_std`,
/// 0 cấp phát động.
const ELF_PROBE_BYTES: usize = 1024;

/// Số trang tối đa **một** lượt `Tcb.Exec` được cấp (segment + stack + IPC buffer). Vượt ⇒
/// `NotEnoughMemory` **9**, chặn **trước** khi cấp (giữ nguyên tử + trần bộ nhớ kernel).
const MAX_EXEC_PAGES: usize = 64;

/// Cỡ một trang user (VA/PA).
const PAGE_BYTES: u64 = 4096;

/// Mã lỗi **nội bộ** của động cơ/`Tcb.Configure` **không** thuộc hợp đồng `errors` của `Tcb.Exec`
/// (`spec/abi.toml`): chiếu về `NotSupported` **18** — đúng tiền lệ `F1`
/// (`invoke_vm::vm_abi_code`), không rò `RangeError`/`IllegalOperation`/`Alignment` ra U-mode.
const fn abi(e: KError) -> u64 {
    match e {
        KError::RangeError | KError::IllegalOperation | KError::Alignment => 18,
        other => other.id() as u64,
    }
}

/// Lỗi `vifast_elf` ⇒ mã ABI: `W+X` là `WxViolation` **4**, còn lại (magic/cửa sổ/căn lề/chồng
/// lấn/`e_entry` rỗng…) là `InvalidArgument` **5** — đúng hai mã `D2-269` Q4.
const fn elf_code(e: vifast_elf::ElfError) -> u64 {
    match e {
        vifast_elf::ElfError::WriteAndExecute => 4,
        _ => 5,
    }
}

/// Một trang **đã cấp** trong lượt `Tcb.Exec` (để rollback khi hỏng giữa chừng).
#[derive(Clone, Copy)]
struct PageSlot {
    /// VA đã map (`0` = mới cấp Frame, chưa map).
    va: u64,
    /// Cap `Frame` vừa cấp.
    cap: CapId,
}

/// Sổ trang đã cấp của **một** lượt `Tcb.Exec` — bảng tĩnh, 0 cấp phát động.
struct LoadedPages {
    /// Các trang theo thứ tự cấp.
    slots: [PageSlot; MAX_EXEC_PAGES],
    /// Số mục đã dùng.
    len: usize,
}

impl LoadedPages {
    const fn new() -> Self {
        Self {
            slots: [PageSlot { va: 0, cap: 0 }; MAX_EXEC_PAGES],
            len: 0,
        }
    }

    /// Ghi một Frame vừa map tại `va`; bảng đầy ⇒ `false` (caller rollback + **9**).
    fn push(&mut self, va: u64, cap: CapId) -> bool {
        if self.len >= MAX_EXEC_PAGES {
            return false;
        }
        self.slots[self.len] = PageSlot { va, cap };
        self.len += 1;
        true
    }

    /// Trả **mọi** Frame đã cấp về Untyped — gỡ mapping trước (bất biến "không thu hồi Frame đang
    /// map" của `revoke_cap_with_vm`). Best-effort: đây là đường lỗi, không ghi đè mã ABI.
    fn rollback<S: crate::store::KernelStore, O: crate::observer::CoreObserver, A: ArchVmOps>(
        &self,
        m: &mut Machine<S, O>,
        arch: &mut A,
        vspace: CapId,
    ) {
        let mut i = self.len;
        while i > 0 {
            i -= 1;
            let slot = self.slots[i];
            if slot.va != 0 {
                let _ = m.vm_unmap(arch, vspace, slot.va);
            }
            let _ = m.revoke_cap_with_vm(arch, slot.cap);
        }
    }
}

/// Kế hoạch nạp — **chỉ** dữ liệu đã kiểm, chưa cấp gì.
struct Plan {
    /// Ảnh đã parse (`entry` + danh sách segment đã kiểm cửa sổ/W^X/chồng lấn).
    image: vifast_elf::ElfImage,
    /// PA của Frame chứa ảnh ELF.
    image_pa: u64,
    /// Số byte ảnh **thực có** trong Frame (đã kiểm `≤ 1 << size_bits`).
    image_bytes: u64,
    /// Số trang stack user.
    stack_pages: usize,
    /// Đáy stack user (VA).
    stack_bottom: u64,
}

/// `Tcb.Exec` — thân invocation (xem đầu tệp).
#[allow(clippy::too_many_arguments)]
pub(crate) fn exec<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &mut Machine<S, O>,
    tcb: ObjId,
    slot: SlotRef,
    c: CapInfo,
    args: [u64; 4],
    len: usize,
    env: &mut impl SyscallEnv<S>,
) -> Result<(u64, u64), u64> {
    // ---- 1. Quyền trên **cap TCB đã gọi**: thiếu `RIGHT_WRITE` ⇒ 3 (cùng luật `configure`) ----
    if c.rights & RIGHT_WRITE == 0 {
        bump(&DENIED);
        return Err(KError::InsufficientRights.id() as u64);
    }
    // ---- 2. Arity chính xác 2 hoặc 3 (`D2-104`): `elf_frame`, `vspace`, `entry_arg?` ----
    if !(2..=3).contains(&len) {
        bump(&DENIED);
        return Err(KError::InvalidArgument.id() as u64);
    }
    let cspace = m
        .tcb_info_obj(tcb)
        .map_err(|_| KError::InvalidCapability.id() as u64)?
        .cspace
        .ok_or(KError::InvalidCapability.id() as u64)?;
    // ---- 3. Hai cap phụ trong CSpace **caller** (`MR0`/`MR1`) ----
    let elf_cap = cptr_cap(m, cspace, args[0], ObjType::Frame, false)?;
    let vspace_cap = cptr_cap(m, cspace, args[1], ObjType::VSpace, true)?;
    let elf_obj = m.cap_obj(elf_cap).map_err(|e| e.id() as u64)?;
    let vspace_obj = m.cap_obj(vspace_cap).map_err(|e| e.id() as u64)?;
    // ---- 4..7. Nạp ảnh: arch phải có bố cục ảnh user + phần cứng (a64/x64: `None` ⇒ 18) ----
    // Mượn `env` **đóng** trước khi gọi `env.tcb_vspace`/`env.invoke` (một `&mut` tại một thời
    // điểm).
    let entry = {
        let Some(arch) = env.arch_vm() else {
            bump(&DENIED);
            return Err(KError::NotSupported.id() as u64);
        };
        let Some(layout) = arch.user_image() else {
            bump(&DENIED);
            return Err(KError::NotSupported.id() as u64);
        };
        // `&mut dyn ArchVmOps` **sized** tại chỗ: `impl ArchVmOps for &mut dyn ArchVmOps` của
        // `KT-417j` đã có, nên các hàm generic `A: ArchVmOps` nhận đúng cửa này (0 `unsafe`,
        // không cần biết arch cụ thể).
        let mut arch = arch;
        let plan = plan(m, &mut arch, elf_obj, layout)?;
        match load(m, &mut arch, vspace_obj, vspace_cap, &plan, layout) {
            Ok(()) => {
                // Xả TLB một lượt cho **mọi** PTE vừa ghi (khuôn `drain` của `invoke_vm`).
                let _ = m.flush_pending(&mut arch);
                plan.image.entry
            }
            Err(code) => return Err(code),
        }
    };

    // ---- 8. Áp trạng thái core: `entry` + `vspace` (một nguồn: `TcbData`), rollback nếu arch
    //         không giữ được VSpace (fail-closed, khuôn `configure`/D2-242 nhóm 3) ----
    if entry & 1 != 0 {
        // `TCB_ENTRY_ALIGN` = 2 B (biên lệnh RISC-V có `C`); entry lẻ là ELF hỏng ⇒ 5.
        bump(&DENIED);
        return Err(KError::InvalidArgument.id() as u64);
    }
    // ---- 7b. **Thay ảnh**: ảnh cũ của TCB phải được thu hồi **trước** khi cài ảnh mới (`F4`:
    //         unmap → trả bảng → trả PA) — nếu không, mỗi lần `exec` rò nguyên một bộ Frame
    //         (`KT-420c`, đo được ở `ktest-exec`). VSpace **khác** ảnh đích mới thu hồi; ảnh đích
    //         không bao giờ là VSpace cũ vì VA segment đã bị map ⇒ `AlreadyMapped` 10 ở trên.
    //         Lỗi teardown ⇒ 9 (`NotEnoughMemory`: hàng xả TLB đầy) — ảnh cũ giữ nguyên.
    if let Ok(old) = m.tcb_vspace(tcb) {
        if old != 0 && old != vspace_obj {
            m.teardown_vspace_obj(old).map_err(|e| e.id() as u64)?;
            m.tcb_restore_vspace(tcb, 0).map_err(|e| e.id() as u64)?;
        }
    }
    let prev_vspace = m.tcb_vspace(tcb).ok();
    let params = crate::core_tcb::TcbConfigure {
        entry: Some(entry),
        vspace: crate::core_tcb::VspaceUpdate::Set(SlotRef::new(cspace, vspace_slot(args[1]))),
        ..crate::core_tcb::TcbConfigure::EMPTY
    };
    if let Err(e) = m.tcb_configure_invocation(slot, params) {
        bump(&DENIED);
        return Err(abi(e));
    }
    match env.tcb_vspace(tcb, vspace_obj) {
        // Đường xanh: arch đã giữ danh tính VSpace.
        VspaceOutcome::Applied => {}
        // Nền tảng không có U-mode: danh tính trong core là hiệu ứng model.
        VspaceOutcome::Unsupported => {}
        VspaceOutcome::Failed(err) => {
            if let Some(prev) = prev_vspace {
                let _ = m.tcb_restore_vspace(tcb, prev);
            }
            bump(&DENIED);
            return Err(abi(err));
        }
    }
    // ---- 9. `entry_arg?` ⇒ arch giữ (nạp `a0` ở lần vào U-mode kế tiếp) qua **hook sẵn có**
    //         [`SyscallEnv::invoke`] (`D2-269` Q2: 0 method trait mới). Arch **không** theo dõi
    //         `entry_arg` (trả `NotSupported`) **không** làm hỏng `exec`: ảnh đã nạp xong và
    //         `TcbData` đã đúng — cùng tinh thần `tcb_resume` trả `false`.
    if len == 3 {
        let op = crate::invoke::InvokeOp {
            ty: ObjType::Tcb,
            method: TCB_EXEC,
            obj: tcb,
            aux_obj: vspace_obj,
            key: 0,
            aux_key: 0,
            aux2_obj: elf_obj,
            aux2_key: 0,
            args: [entry, args[2], 0, 0],
        };
        let _ = env.invoke(op, &mut m.vm);
    }
    bump(&ALLOWED);
    Ok((0, entry))
}

/// CPTR của `vspace` (đã kiểm ở `cptr_cap`) ⇒ chỉ số slot. `cptr_cap` đã từ chối CPTR ngoài bảng
/// nên `usize::try_from` không hỏng; giữ fail-closed bằng `usize::MAX` (không trỏ slot thật).
fn vspace_slot(raw: u64) -> usize {
    usize::try_from(raw).unwrap_or(usize::MAX)
}

/// Kiểm ELF **trước** khi cấp bất cứ Frame nào: đọc header + program header từ PA của `elf_frame`,
/// parse (**W^X**, cửa sổ user, chồng lấn), rồi kiểm `ELF ≤ 1 << size_bits` + không chạm
/// stack/guard + tổng số trang ≤ [`MAX_EXEC_PAGES`].
fn plan<S: crate::store::KernelStore, O: crate::observer::CoreObserver, A: ArchVmOps>(
    m: &Machine<S, O>,
    arch: &mut A,
    elf_obj: ObjId,
    layout: UserImageLayout,
) -> Result<Plan, u64> {
    let (image_pa, size_bits) = m.frame_by_obj(elf_obj).map_err(abi)?;
    let frame_bytes = 1u64 << size_bits;
    if frame_bytes < ELF_PROBE_BYTES as u64 {
        return Err(KError::InvalidArgument.id() as u64);
    }
    let mut probe = [0u8; ELF_PROBE_BYTES];
    read_pa(arch, image_pa, &mut probe)?;
    let image = vifast_elf::parse_metadata(
        &probe,
        layout.elf_machine,
        layout.user_base,
        layout.user_top,
    )
    .map_err(elf_code)?;
    // ---- Cả ảnh phải nằm trong **một** Frame (PA liên tục). ----
    let mut image_bytes = ELF_PROBE_BYTES as u64;
    for segment in image.segments() {
        let end = u64::try_from(segment.file_offset)
            .map_err(|_| KError::InvalidArgument.id() as u64)?
            .checked_add(segment.file_size as u64)
            .ok_or(KError::InvalidArgument.id() as u64)?;
        if end > image_bytes {
            image_bytes = end;
        }
    }
    if image_bytes > frame_bytes {
        return Err(KError::InvalidArgument.id() as u64);
    }
    // ---- Stack user + guard: `stack_bytes` bội số trang; guard nằm **ngay dưới** stack (không
    //      map); ảnh **không** được chạm guard/stack (`StackOverlap` của `user/load.rs`). ----
    if layout.stack_bytes == 0 || !layout.stack_bytes.is_multiple_of(PAGE_BYTES) {
        return Err(KError::NotSupported.id() as u64);
    }
    let stack_pages = (layout.stack_bytes / PAGE_BYTES) as usize;
    let stack_bottom = layout
        .stack_top
        .checked_sub(layout.stack_bytes)
        .ok_or(KError::NotSupported.id() as u64)?;
    let guard_bottom = stack_bottom
        .checked_sub(PAGE_BYTES)
        .ok_or(KError::NotSupported.id() as u64)?;
    if guard_bottom < layout.user_base {
        return Err(KError::NotSupported.id() as u64);
    }
    let mut total = stack_pages + 1; // + trang IPC buffer
    for segment in image.segments() {
        let end = segment
            .memory_end()
            .ok_or(KError::InvalidArgument.id() as u64)?;
        if end > guard_bottom {
            return Err(KError::InvalidArgument.id() as u64);
        }
        total += segment.page_count();
    }
    if total > MAX_EXEC_PAGES {
        return Err(KError::NotEnoughMemory.id() as u64);
    }
    Ok(Plan {
        image,
        image_pa,
        image_bytes,
        stack_pages,
        stack_bottom,
    })
}

/// Cấp Frame + ghi byte + map cho **mọi** trang của ảnh (IPC buffer, stack, segment). Lỗi giữa
/// chừng ⇒ [`LoadedPages::rollback`] (không để Frame mồ côi).
fn load<S: crate::store::KernelStore, O: crate::observer::CoreObserver, A: ArchVmOps>(
    m: &mut Machine<S, O>,
    arch: &mut A,
    vspace_obj: ObjId,
    vspace: CapId,
    plan: &Plan,
    layout: UserImageLayout,
) -> Result<(), u64> {
    let mut pages = LoadedPages::new();
    // ---- Trang IPC buffer trước (VA cố định, nội dung zero) ----
    if let Err(code) = map_page(
        m,
        arch,
        vspace_obj,
        vspace,
        layout.ipc_buffer_va,
        plan,
        None,
        MapFlags::RW_NX_USER,
        &mut pages,
    ) {
        pages.rollback(m, arch, vspace);
        return Err(code);
    }
    // ---- Stack user: `stack_pages` trang `R|W|U|NX` zero; guard ngay dưới **không** map ----
    for index in 0..plan.stack_pages {
        let va = plan.stack_bottom + (index as u64) * PAGE_BYTES;
        if let Err(code) = map_page(
            m,
            arch,
            vspace_obj,
            vspace,
            va,
            plan,
            None,
            MapFlags::RW_NX_USER,
            &mut pages,
        ) {
            pages.rollback(m, arch, vspace);
            return Err(code);
        }
    }
    // ---- Segment ELF: quyền theo segment (parse đã bảo đảm không `W+X`) ----
    for segment in plan.image.segments() {
        let flags = MapFlags {
            read: true,
            write: segment.writable(),
            exec: segment.executable(),
            user: true,
            device: false,
        };
        let first_page = segment.vaddr & !(PAGE_BYTES - 1);
        let file_end = segment.vaddr + segment.file_size as u64;
        for index in 0..segment.page_count() {
            let va = first_page + (index as u64) * PAGE_BYTES;
            let copy_start = va.max(segment.vaddr);
            let copy_end = (va + PAGE_BYTES).min(file_end);
            let src = if copy_end > copy_start {
                Some((
                    segment.file_offset as u64 + (copy_start - segment.vaddr),
                    usize::try_from(copy_end - copy_start)
                        .map_err(|_| KError::InvalidArgument.id() as u64)?,
                ))
            } else {
                None
            };
            if let Err(code) = map_page(
                m, arch, vspace_obj, vspace, va, plan, src, flags, &mut pages,
            ) {
                pages.rollback(m, arch, vspace);
                return Err(code);
            }
        }
    }
    Ok(())
}

/// Cấp **một** Frame từ Untyped của VSpace đích, zero trang, chép `src` byte (nếu có) từ ảnh, rồi
/// map tại `va` với `flags`. Ghi **sổ** vào `pages` để rollback được.
///
/// `plan: None` ⇔ trang zero thuần (IPC buffer/stack) — không cần kiểm biên nguồn.
#[allow(clippy::too_many_arguments)]
fn map_page<S: crate::store::KernelStore, O: crate::observer::CoreObserver, A: ArchVmOps>(
    m: &mut Machine<S, O>,
    arch: &mut A,
    vspace_obj: ObjId,
    vspace: CapId,
    va: u64,
    image: &Plan,
    src: Option<(u64, usize)>,
    flags: MapFlags,
    pages: &mut LoadedPages,
) -> Result<(), u64> {
    let frame = m
        .retype_vm_beside(arch, vspace_obj, ObjType::Frame, 12)
        .map_err(abi)?;
    let frame_pa = match m.frame_by_obj(m.cap_obj(frame).map_err(abi)?) {
        Ok((pa, _)) => pa,
        Err(e) => {
            let _ = m.revoke_cap_with_vm(arch, frame);
            return Err(abi(e));
        }
    };
    // Biên **nguồn**: mọi byte chép phải có thật trong Frame ảnh (đã kiểm `≤ 1 << size_bits`).
    if let Some((src_off, copy_len)) = src {
        match src_off.checked_add(copy_len as u64) {
            Some(end) if end <= image.image_bytes => {}
            _ => {
                let _ = m.revoke_cap_with_vm(arch, frame);
                return Err(KError::InvalidArgument.id() as u64);
            }
        }
    }
    if !write_page(arch, frame_pa, image.image_pa, src) {
        let _ = m.revoke_cap_with_vm(arch, frame);
        return Err(abi(KError::RangeError));
    }
    if !pages.push(va, frame) {
        let _ = m.revoke_cap_with_vm(arch, frame);
        return Err(KError::NotEnoughMemory.id() as u64);
    }
    if let Err(e) = m.vm_map(arch, vspace, va, frame, flags) {
        // Trang vừa ghi sổ nhưng **chưa** map: bỏ khỏi sổ để rollback không `vm_unmap` nhầm.
        pages.len -= 1;
        let _ = m.revoke_cap_with_vm(arch, frame);
        return Err(abi(e));
    }
    Ok(())
}

/// Ghi **một** trang 4 KiB tại PA `frame_pa`: zero toàn trang rồi (nếu có) chép `src.1` byte từ
/// PA của ảnh + `src.0`.
///
/// 8 B một lượt: [`PhysMem`](crate::vm::PhysMem) chỉ có `read_u64`/`write_u64` — core **không**
/// tạo slice từ PA (0 `unsafe`). Chép theo từng byte nên đúng cả khi segment lệch căn (không giả
/// định `file_offset % 8 == 0`).
fn write_page<A: ArchVmOps>(
    arch: &mut A,
    frame_pa: u64,
    image_pa: u64,
    src: Option<(u64, usize)>,
) -> bool {
    let mut off = 0u64;
    while off < PAGE_BYTES {
        if !arch.write_u64(frame_pa + off, 0) {
            return false;
        }
        off += 8;
    }
    let Some((src_off, copy_len)) = src else {
        return true;
    };
    let mut copied = 0usize;
    while copied < copy_len {
        let src_at = src_off + copied as u64;
        let Some(word) = arch.read_u64(image_pa + (src_at & !7u64)) else {
            return false;
        };
        let bytes = word.to_le_bytes();
        let byte_in_word = (src_at & 7) as usize;
        let take = core::cmp::min(8 - byte_in_word, copy_len - copied);
        let mut index = 0usize;
        while index < take {
            let dst_at = frame_pa + copied as u64 + index as u64;
            let dst_word = dst_at & !7u64;
            let dst_byte = (dst_at & 7) as usize;
            // Word đích đã zero ở trên; đọc lại để giữ các byte khác của cùng word.
            let Some(current) = arch.read_u64(dst_word) else {
                return false;
            };
            let mut out = current.to_le_bytes();
            out[dst_byte] = bytes[byte_in_word + index];
            if !arch.write_u64(dst_word, u64::from_le_bytes(out)) {
                return false;
            }
            index += 1;
        }
        copied += take;
    }
    true
}

/// Đọc `out.len()` byte từ PA `pa` (8 B một lượt).
fn read_pa<A: ArchVmOps>(arch: &mut A, pa: u64, out: &mut [u8]) -> Result<(), u64> {
    let mut off = 0usize;
    while off < out.len() {
        let word = arch
            .read_u64(pa + off as u64)
            .ok_or(KError::RangeError.id() as u64)?;
        let bytes = word.to_le_bytes();
        let take = core::cmp::min(8, out.len() - off);
        out[off..off + take].copy_from_slice(&bytes[..take]);
        off += take;
    }
    Ok(())
}

/// CPTR ⇒ `CapId` trong CSpace `cspace`, kiểm **loại** + quyền (cùng luật `cptr_cap` của
/// `invoke_vm`: CPTR ngoài bảng ⇒ `InvalidCapability` 1, không phải `RangeError`).
fn cptr_cap<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &Machine<S, O>,
    cspace: ObjId,
    raw: u64,
    want: ObjType,
    need_write: bool,
) -> Result<CapId, u64> {
    let slot = usize::try_from(raw).map_err(|_| KError::InvalidCapability.id() as u64)?;
    if slot >= m.cnode_slot_count(cspace).map_err(|e| e.id() as u64)? {
        bump(&DENIED);
        return Err(KError::InvalidCapability.id() as u64);
    }
    let cap = m.cap_at(cspace, slot).map_err(|e| e.id() as u64)?;
    let c = m.cap_info(cap).map_err(|e| e.id() as u64)?;
    if !c.alive {
        bump(&DENIED);
        return Err(KError::InvalidCapability.id() as u64);
    }
    if c.ty != want {
        bump(&DENIED);
        return Err(KError::WrongObjectType.id() as u64);
    }
    let need = if need_write { RIGHT_WRITE } else { RIGHT_READ };
    if c.rights & need == 0 {
        bump(&DENIED);
        return Err(KError::InsufficientRights.id() as u64);
    }
    Ok(cap)
}
