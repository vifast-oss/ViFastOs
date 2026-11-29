// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-417g (W8e)** — test host cho hợp đồng **mới** của hook `SyscallEnv`:
//! `invoke(&mut self, op, vm: &mut S::Vm)` và `release_object(&mut self, key, vm: &mut S::Vm)`.
//!
//! # Vì sao test này là **đỏ-trước** (D2-05)
//!
//! Trước `KT-417g`, `SyscallEnv::invoke` **không** có tham số bảng VM. Bảng VM của động cơ khi
//! đó là `static` riêng (`obj::machine()` của plat) — tức object layer phải **tự lấy** nó, và khi
//! bảng ấy về `KernelStore` (`KT-417f`: `Machine<S, O>.vm: S::Vm`) thì cách duy nhất để hook chạm
//! bảng là **gọi lại `core_bridge::with_machine`** — chính là lồng khoá mà `core_bridge.rs` ghi
//! "closure **không** được gọi `with_machine` lồng nhau" ⇒ **deadlock** ngay lượt U-mode đầu.
//! Vì vậy tệp này được viết **trước** khi đổi chữ ký: nó gọi hook bằng **hai** tham số nên trên
//! mã cũ `cargo test` **đỏ ngay ở bước biên dịch** (E0061 "this method takes 1 argument but 2
//! arguments were supplied"). Bằng chứng đỏ-trước lưu ở `v2/agent/JOURNAL/kt417g-red-before.log`.
//!
//! Trên mã mới, hai ca dưới đây xanh và chứng minh **ba** điều đo được, không phải lời khai:
//!
//! 1. `vm` mà hook nhận **đúng là** `&mut m.vm` của store (so **địa chỉ** — cùng một ô nhớ), nên
//!    hook thi hành invocation **trên bảng của `Machine`**, không phải bảng thứ hai;
//! 2. hook **ghi được** vào bảng ấy **trong lúc** `invoke::dispatch` đang giữ `&mut Machine`
//!    (borrow rời rạc `&mut m.vm` ⊥ `env`) — tức **không** cần lấy khoá lần nữa;
//! 3. `release_object` (rollback của `Untyped.Retype` khi core không dựng nổi object đại diện)
//!    nhận **cùng** bảng ấy — rollback không phải mở đường khoá thứ hai.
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

/// `next_id`/`next_asid` là bộ đếm nội bộ của bảng; test ghi vào đó để chứng minh hook chạm
/// **đúng** ô nhớ (không phải bản sao). Dùng hằng dễ đọc thay vì magic rải rác.
const SENTINEL_ID: u32 = 0x4170_0001;
const SENTINEL_ASID: u16 = 0x4172;

/// Hook ghi lại **địa chỉ** bảng VM nó nhận + ghi một dấu vào bảng ấy, rồi trả kết quả cài sẵn.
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
    fn invoke(&mut self, _op: InvokeOp, vm: &mut CoreVm) -> Result<InvokeOutcome, u64> {
        self.invokes += 1;
        self.seen = vm as *mut CoreVm as usize;
        vm.next_id = SENTINEL_ID;
        Ok(self.outcome)
    }

    /// Rollback nhận **cùng** bảng (không mở khoá thứ hai).
    fn release_object(&mut self, _key: u64, vm: &mut CoreVm) {
        self.releases += 1;
        if self.release_touches {
            self.seen = vm as *mut CoreVm as usize;
            vm.next_asid = SENTINEL_ASID;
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

/// Bảng VM mà hook nhận **là** `m.vm` của store; hook ghi được vào đó **trong** dispatch.
#[test]
fn invoke_nhan_dung_bang_vm_cua_store() {
    let (mut m, tcb, c) = rig();
    let frame = object_id("Frame").expect("spec có Frame");
    let dst = 5u64;
    let mut env = ProbeEnv::new(InvokeOutcome::Object {
        ty: ObjType::Frame,
        key: 0x4170,
    });
    // Địa chỉ bảng của **store** — đo trước khi dispatch mượn `m`.
    let store_vm = &mut m.vm as *mut CoreVm as usize;
    let out = crate::invoke::dispatch(
        &mut m,
        tcb,
        SlotRef::new(c, 10),
        info(crate::invoke::METHOD_RETYPE, 4),
        &[dst, frame, 12, 0],
        &mut env,
    )
    .expect("Untyped.Retype qua hook");
    // `a1` = slot đích (hợp đồng ABI) — chứng minh đường dispatch hoàn tất **bình thường**.
    assert_eq!(out, (0, dst));
    assert_eq!(env.invokes, 1, "hook invoke phải chạy đúng một lần");
    // (1) Cùng **một** ô nhớ: hook không nhận bảng thứ hai.
    assert_eq!(
        env.seen, store_vm,
        "hook phải nhận đúng `&mut m.vm` của store (cùng địa chỉ)"
    );
    // (2) Hook ghi được vào bảng **trong lúc** dispatch giữ `&mut Machine` ⇒ không cần khoá lại.
    assert_eq!(
        m.vm.next_id, SENTINEL_ID,
        "hook phải ghi được vào bảng store"
    );
}

/// Rollback (`release_object`) nhận **cùng** bảng VM — nhánh lỗi không mở khoá thứ hai.
#[test]
fn release_object_nhan_cung_bang_vm() {
    let (mut m, tcb, c) = rig();
    let frame = object_id("Frame").expect("spec có Frame");
    // Hook trả **sai loại** (VSpace trong khi caller xin Frame) ⇒ core đi nhánh
    // `release_object` (giữ nguyên tử của Retype) rồi trả `NotSupported`.
    let mut env = ProbeEnv::new(InvokeOutcome::Object {
        ty: ObjType::VSpace,
        key: 0x4171,
    });
    env.release_touches = true;
    let store_vm = &mut m.vm as *mut CoreVm as usize;
    let err = crate::invoke::dispatch(
        &mut m,
        tcb,
        SlotRef::new(c, 10),
        info(crate::invoke::METHOD_RETYPE, 4),
        &[7, frame, 12, 0],
        &mut env,
    )
    .expect_err("loại object lệch ⇒ NotSupported");
    assert_eq!(err, u64::from(crate::KError::NotSupported.id()));
    assert_eq!(env.invokes, 1);
    assert_eq!(env.releases, 1, "phải rollback đúng một lần");
    assert_eq!(env.seen, store_vm, "rollback phải nhận đúng bảng của store");
    assert_eq!(
        m.vm.next_asid, SENTINEL_ASID,
        "rollback ghi được vào bảng store"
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
