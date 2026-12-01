// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-417g (W8e)** — hợp đồng hook `SyscallEnv::invoke(&mut self, op, vm: &mut S::Vm)` và
//! `release_object(&mut self, key, vm: &mut S::Vm)`; **`KT-417l`** (`D2-269` mục 3) đổi **dấu**
//! của phép kiểm vì đường object layer thứ hai đã bị xoá.
//!
//! # Lịch sử (giữ để đọc diff)
//!
//! `KT-417g` viết tệp này **đỏ-trước** khi thêm tham số `vm`: trên mã cũ `cargo test` đỏ ở bước
//! biên dịch (E0061), chứng minh hai cái bẫy **cùng địa chỉ bảng** + **không khoá lồng** là thật.
//! Từ `KT-417l`, **sáu phép VM** chạy thẳng trên **một** cây Cap/MDB qua
//! [`SyscallEnv::arch_vm`](crate::syscall::SyscallEnv::arch_vm) + `invoke_vm`, nên hook
//! `invoke`/`release_object` **không còn** trên đường VM. Hai hook vẫn là **bề mặt công khai**
//! của trait (nền tảng không có U-mode / nền tảng khác dùng), nên chúng vẫn phải biên dịch và
//! vẫn `NotSupported` mặc định — đó là phần `mac_dinh_store_giu_nguyen_impl_cu` giữ.
//!
//! # Bất biến `KT-417l` đo được ở đây (không phải lời khai)
//!
//! 1. `invoke::dispatch` trên đường VM **không** gọi `invoke` của hook (đếm = **0**) — chỉ còn
//!    **một** nguồn sự thật cho object VM (`Machine<S, O>` + `S::Vm`);
//! 2. cùng lý do, `release_object` **không** được gọi: rollback của `Retype` do chính động cơ
//!    làm (`retype_vm_cap` nguyên tử), không có object layer thứ hai để trả;
//! 3. trait giữ **thân mặc định** (`arch_vm → None`, `invoke → NotSupported`) nên mọi
//!    `impl SyscallEnv for X` cũ biên dịch nguyên văn — `B1` của `KT-417i` **không** đổi.
//!
//! Ranh giới: `Machine` ở đây là `Machine<StaticStore, TestObserver>` (mặc định của crate) —
//! đúng store mà 3 ảnh arch dựng (`core_bridge::MACHINE`), nên `S::Vm` là kiểu A3 thật.
#![cfg(test)]

extern crate std;

use crate::error::{ObjId, ObjType, SlotRef};
use crate::invoke::{InvokeOp, InvokeOutcome};
use crate::machine::Machine;
use crate::store::{KernelStore, StaticStore};
use crate::syscall::SyscallEnv;

/// Bảng VM của store mặc định — **đúng** kiểu mà hook phải nhận (`S::Vm`, `KT-417f`).
type CoreVm = <StaticStore as KernelStore>::Vm;

/// Hook ghi lại **địa chỉ** bảng VM nó nhận + ghi một dấu vào bảng ấy, rồi trả kết quả cài sẵn.
///
/// `KT-417l`: trên đường VM, hook **không** được gọi — các bộ đếm ở đây là **phép đo 0**.
struct ProbeEnv {
    /// Địa chỉ `&mut S::Vm` hook nhận (so với `&mut m.vm` của store).
    seen: usize,
    /// Số lần `invoke` được gọi.
    invokes: u32,
    /// Số lần `release_object` được gọi.
    releases: u32,
    /// Kết quả `invoke` trả về.
    outcome: InvokeOutcome,
    /// `true` ⇔ `release_object` cũng ghi dấu vào bảng.
    release_touches: bool,
}

impl ProbeEnv {
    fn new(outcome: InvokeOutcome) -> Self {
        Self {
            seen: 0,
            invokes: 0,
            releases: 0,
            outcome,
            release_touches: false,
        }
    }
}

impl SyscallEnv for ProbeEnv {
    fn put_str(&mut self, _ptr: u64, len: u64) -> Result<u64, u64> {
        Ok(len)
    }
    fn resolve_addr(&mut self, _va: u64) -> Result<(u32, u32), u64> {
        Err(11)
    }
    fn now_ns(&mut self) -> u64 {
        0
    }
    fn features(&mut self) -> u64 {
        0
    }
    fn num_harts(&mut self) -> u64 {
        1
    }

    /// **Hợp đồng `KT-417g`** — bảng VM của store đi vào **qua tham số**; hook ghi dấu vào đó.
    ///
    /// `KT-417l`: core **không** gọi hook này trên đường VM, nên `invokes` phải ở **0**.
    fn invoke(&mut self, _op: InvokeOp, vm: &mut CoreVm) -> Result<InvokeOutcome, u64> {
        self.invokes += 1;
        self.seen = vm as *mut CoreVm as usize;
        vm.next_id = 0x4170_0001;
        Ok(self.outcome)
    }

    /// Rollback nhận **cùng** bảng (không mở khoá thứ hai). `KT-417l`: `releases` phải ở **0**.
    fn release_object(&mut self, _key: u64, vm: &mut CoreVm) {
        self.releases += 1;
        if self.release_touches {
            self.seen = vm as *mut CoreVm as usize;
            vm.next_asid = 0x4172;
        }
    }
}

/// `MessageInfo`: `length` (bit 28..) = số MR dùng, `label` (bit 0..) = method, `caps = 0`.
fn info(label: u32, len: u8) -> u64 {
    u64::from(len) << 28 | u64::from(label)
}

/// Id **sinh từ spec** của loại object đích (không chép số tay — D2-11).
fn object_id(name: &str) -> Option<u64> {
    crate::spec::CORE_OBJECTS
        .iter()
        .chain(crate::spec::RESERVED_OBJECTS.iter())
        .find(|(n, _)| *n == name)
        .map(|(_, id)| u64::from(*id))
}

/// Cảnh tối thiểu để `Untyped.Retype` qua `invoke::dispatch` chạy được: CNode 16 ô + TCB gọi
/// (cspace = CNode) + cap `Untyped` nguồn ở ô 10 — đúng khuôn `invoke417_tests::rig`.
fn rig() -> (Machine, ObjId, ObjId) {
    let mut m = Machine::<StaticStore, crate::observer::TestObserver>::new();
    let u = m.add_untyped(0x8400_0000, 1 << 16);
    let c = m.add_cnode(16);
    let self_cap = m.root_cap(c);
    m.put_cap(c, 0, self_cap).expect("self cap");
    let u_cap = m.root_cap(u);
    m.put_cap(c, 10, u_cap).expect("cap untyped");
    let tcb_cap = m
        .retype(SlotRef::new(c, 10), ObjType::Tcb, 0, 0)
        .expect("retype tcb");
    m.put_cap(c, 1, tcb_cap).expect("cap tcb");
    m.tcb_configure(SlotRef::new(c, 1), Some(SlotRef::new(c, 0)))
        .expect("cspace = c");
    let tcb = m.cap_obj(tcb_cap).expect("obj tcb");
    (m, tcb, c)
}

/// **`KT-417l`** — đường VM **không** gọi hook object layer: `Untyped.Retype` khi nền tảng
/// **không** cấp `arch` (`arch_vm() → None`) trả `NotSupported` 18 và **0** lần chạm hook.
#[test]
fn khong_goi_hook_object_layer_tren_duong_vm() {
    let (mut m, tcb, c) = rig();
    let frame = object_id("Frame").expect("spec có Frame");
    let dst = 5u64;
    let mut env = ProbeEnv::new(InvokeOutcome::Object {
        ty: ObjType::Frame,
        key: 0x4170,
    });
    // Bản ghi bảng VM **trước** dispatch — engine không được đổi nó qua hook.
    let next_id_before = m.vm.next_id;
    let err = crate::invoke::dispatch(
        &mut m,
        tcb,
        SlotRef::new(c, 10),
        info(crate::invoke::METHOD_RETYPE, 4),
        &[dst, frame, 12, 0],
        &mut env,
    )
    .expect_err("không có arch ⇒ NotSupported (fail-closed)");
    assert_eq!(err, u64::from(crate::KError::NotSupported.id()));
    assert_eq!(
        env.invokes, 0,
        "hook object layer KHÔNG được gọi trên đường VM (một cây Cap/MDB duy nhất)"
    );
    assert_eq!(env.releases, 0, "không có rollback qua hook");
    assert_eq!(
        m.vm.next_id, next_id_before,
        "bảng VM của store không bị hook ghi (không có bảng thứ hai)"
    );
    // Slot đích **không** bị chiếm: không có object/cap nào được cấp.
    assert_eq!(
        m.cap_at(c, dst as usize).expect_err("slot phải rỗng"),
        crate::KError::SlotEmpty
    );
}

/// **`KT-417l`** — nhánh lỗi cũng **không** gọi `release_object`: rollback của `Retype` do
/// động cơ làm (`retype_vm_cap` nguyên tử), không còn object layer thứ hai để trả.
#[test]
fn release_object_khong_duoc_goi_tren_duong_vm() {
    let (mut m, tcb, c) = rig();
    let frame = object_id("Frame").expect("spec có Frame");
    // Hook khai **sẽ** ghi nếu được gọi ⇒ nếu core gọi nhầm, phép đo dưới đây đỏ ngay.
    let mut env = ProbeEnv::new(InvokeOutcome::Object {
        ty: ObjType::VSpace,
        key: 0x4171,
    });
    env.release_touches = true;
    let next_asid_before = m.vm.next_asid;
    let err = crate::invoke::dispatch(
        &mut m,
        tcb,
        SlotRef::new(c, 10),
        info(crate::invoke::METHOD_RETYPE, 4),
        &[7, frame, 12, 0],
        &mut env,
    )
    .expect_err("không có arch ⇒ NotSupported");
    assert_eq!(err, u64::from(crate::KError::NotSupported.id()));
    assert_eq!(env.invokes, 0, "không có hook invoke");
    assert_eq!(env.releases, 0, "không có hook release_object");
    assert_eq!(
        m.vm.next_asid, next_asid_before,
        "rollback không chạm bảng VM qua hook"
    );
}

/// Store **khác** vẫn dùng được hook mà không cần khai lại: tham số kiểu `S` có mặc định
/// [`StaticStore`] nên `impl SyscallEnv for X` giữ nguyên văn (bề mặt 30 impl cũ không đổi).
#[test]
fn mac_dinh_store_giu_nguyen_impl_cu() {
    // `NoEnv` kiểu cũ (không khai tham số kiểu) vẫn dùng được như `SyscallEnv<StaticStore>`.
    struct OldStyleEnv;
    impl SyscallEnv for OldStyleEnv {
        fn put_str(&mut self, _ptr: u64, len: u64) -> Result<u64, u64> {
            Ok(len)
        }
        fn resolve_addr(&mut self, _va: u64) -> Result<(u32, u32), u64> {
            Err(11)
        }
        fn now_ns(&mut self) -> u64 {
            0
        }
        fn features(&mut self) -> u64 {
            0
        }
        fn num_harts(&mut self) -> u64 {
            1
        }
    }
    fn assert_static_env<E: SyscallEnv>(_e: &mut E) {}
    let mut e = OldStyleEnv;
    assert_static_env(&mut e);
    // Hook mặc định vẫn `NotSupported` — hành vi cũ không đổi (D2-53 Q11).
    let (m, _tcb, _c) = rig();
    let mut vm = m.vm;
    assert_eq!(
        e.invoke(
            InvokeOp {
                ty: ObjType::Frame,
                method: crate::invoke::METHOD_MAP,
                obj: 0,
                aux_obj: 0,
                key: 0,
                aux_key: 0,
                aux2_obj: 0,
                aux2_key: 0,
                args: [0; 4],
            },
            &mut vm
        )
        .unwrap_err(),
        u64::from(crate::KError::NotSupported.id())
    );
}
