// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-726`** (`D2-362`) — test host cho **`PowerControl`** (object 16, method 3/4):
//! cap-check **fail-closed**, method chưa cài, hook nền tảng vắng, và mã lỗi **đi nguyên** từ
//! nền tảng về U-mode — không PANIC ở mọi nhánh (đó là ca âm `D2-362` đòi).
//!
//! Vì sao test host: phần này là **ngữ nghĩa core** (cap/loại/quyền/arity/method) và **không**
//! phụ thuộc thiết bị — bằng chứng phần cứng (`sifive,test`) nằm ở `test/boot/power.sh`
//! (`shutdown` ⇒ QEMU exit 0 + `# power: off ok`; `reboot` ⇒ 2 dòng `# k3 image=product`).
//!
//! Ranh giới đã kiểm: (a) số method **lấy từ spec** (`vifast_abi::POWERCONTROL_*`, không chép
//! tay); (b) `SystemOff`/`SystemReset` giao **đúng** `PowerAction` cho hook; (c) cap thiếu
//! `RIGHT_WRITE`, sai loại, hoặc **không có hook** ⇒ `NotSupported` **18** (fail-closed, `D2-53`
//! Q11) và hook **không** được gọi; (d) `HartOffline`/`HartOnline`/`Suspend` (0/1/2) + label lạ
//! ⇒ 18; (e) thừa tham số ⇒ `InvalidArgument` 5; (f) bộ đếm `denied_count()` tăng đúng.
#![cfg(test)]

extern crate std;

use crate::error::{KError, ObjId, ObjType, SlotRef};
use crate::invoke_power;
use crate::machine::Machine;
use crate::spec::RIGHT_READ;
use crate::syscall::{PowerAction, SyscallEnv};

/// `MessageInfo`: `length` (bit 28..) = số MR dùng, `label` (bit 0..) = method, `caps = 0`.
fn info(label: u32, len: u8) -> u64 {
    u64::from(len) << 28 | u64::from(label)
}

/// Hook arch **tối thiểu** — dùng **mặc định** `SyscallEnv::power` (= `NotSupported` 18), đúng
/// ảnh/nền tảng **không** có đường điện nguồn (ca âm của `D2-362`).
struct NoEnv;

impl SyscallEnv for NoEnv {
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

/// Hook arch **ghi nhận**: chứng minh core giao đúng `PowerAction` sau khi đã kiểm cap.
struct RecEnv {
    last: Option<PowerAction>,
    calls: u32,
    fail_with: Option<u64>,
}

impl RecEnv {
    fn new() -> Self {
        Self {
            last: None,
            calls: 0,
            fail_with: None,
        }
    }
}

impl SyscallEnv for RecEnv {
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
    fn power(&mut self, action: PowerAction) -> Result<(), u64> {
        self.last = Some(action);
        self.calls += 1;
        match self.fail_with {
            Some(code) => Err(code),
            None => Ok(()),
        }
    }
}

/// Cảnh một tiến trình: CNode 16 slot.
///
/// | Slot | Cap |
/// |---|---|
/// | 0 | CNode tự (`RIGHTS_ALL`) |
/// | 1 | TCB (đối tượng gọi của syscall) |
/// | 2 | `PowerControl` **đủ quyền** (`RIGHTS_ALL`) |
/// | 3 | bản sao `PowerControl` **chỉ đọc** (ca quyền) |
/// | 4 | `Endpoint` (ca **sai loại** — không phải `PowerControl`) |
struct Rig {
    m: Machine,
    tcb: ObjId,
    power: SlotRef,
    power_ro: SlotRef,
    wrong_type: SlotRef,
}

fn rig() -> Rig {
    let mut m = Machine::<crate::store::StaticStore, crate::observer::TestObserver>::new();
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
    // **`KT-726`** — `PowerControl` **chỉ** dựng bằng `add_kernel_object` (KHÔNG `Retype`), cap
    // gốc đủ quyền rồi đặt vào ô 2; bản chỉ-đọc ở ô 3 (ca quyền).
    let power_obj = m.add_kernel_object(ObjType::PowerControl);
    let power_cap = m.root_cap(power_obj);
    m.put_cap(c, 2, power_cap).expect("cap power");
    m.mint(SlotRef::new(c, 2), SlotRef::new(c, 3), RIGHT_READ, None)
        .expect("mint power ro");
    let ep_cap = m
        .retype(SlotRef::new(c, 10), ObjType::Endpoint, 0, 0)
        .expect("retype endpoint");
    m.put_cap(c, 4, ep_cap).expect("cap endpoint");
    let tcb = m.cap_obj(tcb_cap).expect("obj tcb");
    Rig {
        m,
        tcb,
        power: SlotRef::new(c, 2),
        power_ro: SlotRef::new(c, 3),
        wrong_type: SlotRef::new(c, 4),
    }
}

/// Ô cap cần gọi — chọn **theo tên** để không mượn `Rig` hai lần (`&mut r` + `r.power`).
#[derive(Clone, Copy)]
enum Slot {
    /// `PowerControl` đủ quyền (ô 2).
    Power,
    /// `PowerControl` chỉ-đọc (ô 3) — ca thiếu `RIGHT_WRITE`.
    PowerRo,
    /// `Endpoint` (ô 4) — ca sai loại.
    WrongType,
}

fn call(
    r: &mut Rig,
    which: Slot,
    label: u32,
    len: u8,
    mrs: [u64; 4],
    env: &mut impl SyscallEnv,
) -> Result<(u64, u64), u64> {
    let slot = match which {
        Slot::Power => r.power,
        Slot::PowerRo => r.power_ro,
        Slot::WrongType => r.wrong_type,
    };
    let tcb = r.tcb;
    invoke_power::dispatch(&mut r.m, tcb, slot, info(label, len), &mrs, env)
}

/// **`SystemOff`** (3) — core giao `PowerAction::Off`, trả `(0, 0)` khi hook trả về.
#[test]
fn system_off_giao_action_off() {
    let mut r = rig();
    let mut env = RecEnv::new();
    let got = call(
        &mut r,
        Slot::Power,
        vifast_abi::POWERCONTROL_SYSTEMOFF,
        0,
        [0; 4],
        &mut env,
    );
    assert_eq!(got, Ok((0, 0)));
    assert_eq!(env.last, Some(PowerAction::Off));
    assert_eq!(env.calls, 1);
}

/// **`SystemReset`** (4) — core giao `PowerAction::Reset`.
#[test]
fn system_reset_giao_action_reset() {
    let mut r = rig();
    let mut env = RecEnv::new();
    let got = call(
        &mut r,
        Slot::Power,
        vifast_abi::POWERCONTROL_SYSTEMRESET,
        0,
        [0; 4],
        &mut env,
    );
    assert_eq!(got, Ok((0, 0)));
    assert_eq!(env.last, Some(PowerAction::Reset));
    assert_eq!(env.calls, 1);
}

/// **`D2-362` ca âm #1** — nền tảng **không có hook** (mặc định của trait) ⇒ `NotSupported` 18,
/// máy **không** PANIC (đây chính là "ảnh không shell/cap điện nguồn" ở mức core).
#[test]
fn khong_co_hook_nen_tang_thi_not_supported() {
    let mut r = rig();
    let got = call(
        &mut r,
        Slot::Power,
        vifast_abi::POWERCONTROL_SYSTEMOFF,
        0,
        [0; 4],
        &mut NoEnv,
    );
    assert_eq!(got, Err(KError::NotSupported.id() as u64));
}

/// **`D2-362` ca âm #2** — cap **thiếu `RIGHT_WRITE`** ⇒ 18 fail-closed và hook **không** chạy.
#[test]
fn thieu_quyen_write_thi_not_supported() {
    let mut r = rig();
    let mut env = RecEnv::new();
    let got = call(
        &mut r,
        Slot::PowerRo,
        vifast_abi::POWERCONTROL_SYSTEMOFF,
        0,
        [0; 4],
        &mut env,
    );
    assert_eq!(got, Err(KError::NotSupported.id() as u64));
    assert_eq!(env.calls, 0, "hook không được gọi khi cap thiếu quyền");
}

/// **`D2-362` ca âm #3** — cap **sai loại** (Endpoint) ⇒ 18 fail-closed, hook không chạy.
#[test]
fn cap_sai_loai_thi_not_supported() {
    let mut r = rig();
    let mut env = RecEnv::new();
    let got = call(
        &mut r,
        Slot::WrongType,
        vifast_abi::POWERCONTROL_SYSTEMOFF,
        0,
        [0; 4],
        &mut env,
    );
    assert_eq!(got, Err(KError::NotSupported.id() as u64));
    assert_eq!(env.calls, 0);
}

/// Ba method **chưa cài** (0/1/2) giữ nguyên số ⇒ `NotSupported` 18 (D2-362: "chỉ mở
/// `SystemOff`/`SystemReset`").
#[test]
fn hart_offline_hart_online_suspend_van_not_supported() {
    let mut r = rig();
    let mut env = RecEnv::new();
    for label in [
        vifast_abi::POWERCONTROL_HARTOFFLINE,
        vifast_abi::POWERCONTROL_HARTONLINE,
        vifast_abi::POWERCONTROL_SUSPEND,
    ] {
        assert_eq!(
            call(&mut r, Slot::Power, label, 0, [0; 4], &mut env),
            Err(KError::NotSupported.id() as u64),
            "method {label} chưa cài phải trả 18"
        );
    }
    assert_eq!(env.calls, 0);
}

/// Label **ngoài bảng** ⇒ 18 (không đoán ngữ nghĩa).
#[test]
fn method_ngoai_bang_thi_not_supported() {
    let mut r = rig();
    let mut env = RecEnv::new();
    assert_eq!(
        call(&mut r, Slot::Power, 99, 0, [0; 4], &mut env),
        Err(KError::NotSupported.id() as u64)
    );
    assert_eq!(env.calls, 0);
}

/// **Arity**: hai method không có tham số ⇒ thừa MR là `InvalidArgument` 5 (mã có trong
/// `errors`, không bịa mã mới — D2-362).
#[test]
fn thua_tham_so_thi_invalid_argument() {
    let mut r = rig();
    let mut env = RecEnv::new();
    assert_eq!(
        call(
            &mut r,
            Slot::Power,
            vifast_abi::POWERCONTROL_SYSTEMOFF,
            1,
            [7, 0, 0, 0],
            &mut env
        ),
        Err(KError::InvalidArgument.id() as u64)
    );
    assert_eq!(env.calls, 0);
}

/// Mã lỗi của **hook nền tảng** đi **nguyên** về U-mode (core không đổi mã) — đường "không có
/// thiết bị" của `vifast-plat-riscv64::syscall_env` dùng đúng cửa này với 18.
#[test]
fn ma_loi_hook_di_nguyen_ve_user() {
    let mut r = rig();
    let mut env = RecEnv::new();
    env.fail_with = Some(KError::NotSupported.id() as u64);
    assert_eq!(
        call(
            &mut r,
            Slot::Power,
            vifast_abi::POWERCONTROL_SYSTEMOFF,
            0,
            [0; 4],
            &mut env
        ),
        Err(KError::NotSupported.id() as u64)
    );
    assert_eq!(env.calls, 1);
}

/// Bộ đếm **từ chối có tên** tăng theo số lượt bị chặn — bằng chứng cho ca âm ở log/TAP.
#[test]
fn dem_so_lan_tu_choi() {
    let before = invoke_power::denied_count();
    let mut r = rig();
    let mut env = RecEnv::new();
    let _ = call(
        &mut r,
        Slot::PowerRo,
        vifast_abi::POWERCONTROL_SYSTEMOFF,
        0,
        [0; 4],
        &mut env,
    );
    let _ = call(
        &mut r,
        Slot::Power,
        vifast_abi::POWERCONTROL_SUSPEND,
        0,
        [0; 4],
        &mut env,
    );
    assert!(
        invoke_power::denied_count() >= before + 2,
        "denied_count phải tăng theo số lượt bị từ chối"
    );
}
