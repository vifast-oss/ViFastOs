// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-448`** (`D2-314`) — test host cho **hai** thay đổi của lượt này:
//!
//! | # | Ca | Kiểm |
//! |---|---|---|
//! | 1 | [`kt448_hartsched_1025_lap_lich_objid_lon`] | `HartSched<1.025>` (mô hình General) `enqueue`/`pick`/`contains`/`remove`/`check_local` với `ObjId > 256`; `HartSched<257>` (Mission) **fail-closed** (`contains` = `false`) |
//! | 2 | [`kt448_lap_lich_tcb_objid_lon_hon_256_general`] | `Machine<UntypedStore>`: 2 TCB có `ObjId > 256` (261, 262) — `Ready`/`enqueue`/`pick`/`dispatch`/`check_sched` xanh, `dispatch` chọn đúng mức ưu tiên |
//! | 3 | [`kt448_fail_closed_untyped_vuot_u8_tra_not_enough_memory`] | `Meta.untyped: Option<u8>`: Untyped có chỉ số object ≥ 256 ⇒ `Retype` trả [`KError::NotEnoughMemory`], **không panic**, **nguyên tử** (0 object/0 byte) |
//! | 4 | [`kt448_do_hai_mo_hinh_va_bang_chung_kich_thuoc`] | `size_of::<Machine<StaticStore>>()` = **181.424 B**, `size_of::<Machine<UntypedStore>>()` ≤ **`GENERAL_MODEL_BUDGET`** (M3' `D2-329`), `FOOTPRINT_PARTS = 32`, `scalars = 311`, `padding = 1`, `HartSched<1025> − HartSched<257> = 1.536 B` |
//! | 5 | [`kt687_phong_bi_general_va_headroom`] | **`KT-687`** — `GENERAL_ENVELOPE_BYTES` = **913.408 B** (`0xDF000`) = 2 MiB − `0xE8000` − 64 KiB − 96 KiB − 4 KiB − 64 KiB; `GENERAL_MODEL_BUDGET` + **126.976 B** (= **124 KiB**) = phong bì; đơn điệu + không tràn |
//!
//! # Vì sao cần (nợ `KT-410` đã ghi rõ)
//!
//! `store.rs` ghi *"`HartSched::next` vẫn là `[u16; MAX_OBJECTS + 1]` nằm trong `Machine` ⇒ mô
//! hình General **chỉ lập lịch được** TCB có `ObjId ≤ MAX_OBJECTS = 256`"* — tức mô hình 1.024
//! object mà ready queue chỉ biểu diễn 256. `KT-448` đóng nợ đó bằng `HartSched<NEXT_LEN>` +
//! `PerHartState<NEXT_LEN>` **đi qua** `KernelStore::Harts` (Mission `257`, General `1.025`), và
//! biến mọi chỗ thu hẹp `u8` (`Meta.untyped`, `VmObjMeta.owner`, `Mapping.vspace`) thành
//! **fail-closed** có tên thay vì `as u8`.
#![cfg(test)]

extern crate std;

use core::mem::size_of;
use std::println;

use crate::error::{KError, ObjType, SlotRef};
use crate::footprint::FOOTPRINT_PARTS;
use crate::machine::{Machine, MAX_OBJECTS};
use crate::observer::{NoopObserver, TestObserver};
use crate::perhart::{HartStateOps, PerHartState};
use crate::sched::HartSched;
use crate::store::{
    KernelStore, StaticStore, UntypedStore, GENERAL_ENVELOPE_BYTES, GENERAL_MAX_OBJECTS,
    GENERAL_MODEL_BUDGET,
};

/// `Machine` của mô hình General — cùng mã lõi, khác bảng (`D2-259` mục 5).
type General = Machine<UntypedStore, TestObserver>;

/// **Ca 1** — `HartSched<NEXT_LEN>`: mô hình General lập lịch **thật** với `ObjId > 256`; mô
/// hình Mission **fail-closed** (không cắt bit, không ghi tràn `next`).
#[test]
fn kt448_hartsched_1025_lap_lich_objid_lon() {
    // Mission: `next` = 257 ô ⇒ `ObjId` lớn nhất là 256.
    let mut m: HartSched<{ MAX_OBJECTS + 1 }> = HartSched::new();
    m.enqueue(256, 5);
    assert_eq!(m.pick(), Some(256), "Mission vẫn lập lịch được ObjId = 256");
    assert!(m.contains(256));
    assert!(
        !m.contains(257),
        "Mission: ObjId 257 ngoài bảng next ⇒ contains phải false (fail-closed)"
    );
    assert!(
        !m.contains(u32::MAX),
        "Mission: ObjId cực đại không được cắt bit thành chỉ số hợp lệ"
    );
    m.check_local().expect("bất biến nội tại Mission");

    // General: `next` = 1.025 ô ⇒ `ObjId` 1.024 hợp lệ.
    let mut g: HartSched<{ GENERAL_MAX_OBJECTS + 1 }> = HartSched::new();
    for (i, tcb) in [257u32, 300, 1_000, 1_024].iter().enumerate() {
        g.enqueue(*tcb, (10 + i) as u8);
    }
    assert_eq!(g.len(), 4);
    assert_eq!(g.pick(), Some(1_024), "pick phải chọn mức ưu tiên cao nhất");
    assert!(g.contains(257) && g.contains(300) && g.contains(1_000) && g.contains(1_024));
    assert_eq!(g.last_at(10), Some(257), "cuối hàng mức 10");
    g.check_local().expect("bất biến nội tại General");
    for tcb in [257u32, 300, 1_000, 1_024] {
        assert!(g.remove_all(tcb) > 0, "gỡ được TCB {tcb} khỏi hàng");
    }
    assert_eq!(g.pick(), None);
    g.check_local().expect("bất biến nội tại sau khi rút hết");

    // Kích thước: đúng 2 B/ô tăng (+1.536 B cho 768 ô thêm) — không đổi kiểu `u16`.
    assert_eq!(
        size_of::<HartSched<{ GENERAL_MAX_OBJECTS + 1 }>>()
            - size_of::<HartSched<{ MAX_OBJECTS + 1 }>>(),
        (GENERAL_MAX_OBJECTS - MAX_OBJECTS) * size_of::<u16>(),
        "HartSched<1025> − HartSched<257> = 768 × 2 B"
    );
}

/// **Ca 2** — `Machine<UntypedStore>`: hai TCB có `ObjId = 261`, `262` (vượt biên Mission 256)
/// đi **trọn** đường `Ready → enqueue → pick → dispatch → Running` và `check_sched` xanh.
#[test]
fn kt448_lap_lich_tcb_objid_lon_hon_256_general() {
    // Bảng General lớn (thân TCB 824 B × 512) ⇒ luồng riêng, stack lớn như `kt410`.
    std::thread::Builder::new()
        .stack_size(32 << 20)
        .spawn(|| {
            // 260 TCB: object id 3..=262 (object 1 = Untyped, 2 = CNode). Hai TCB cuối
            // (261, 262) **vượt** biên Mission `MAX_OBJECTS = 256` — đây là ca mà bản trước
            // `HartSched<257>` không biểu diễn được.
            const N_TCB: usize = 260;
            let mut m = General::with_observer(1);
            let u = m.add_untyped(0x8200_0000, 16 << 20);
            let c = m.add_cnode(1022);
            let self_cap = m.root_cap(c);
            m.put_cap(c, 0, self_cap).expect("self cap");
            let u_cap = m.root_cap(u);
            m.put_cap(c, 1, u_cap).expect("cap untyped");
            let mut tcb_ids = [0u32; N_TCB];
            for (i, id) in tcb_ids.iter_mut().enumerate() {
                let cap = m
                    .retype(SlotRef::new(c, 1), ObjType::Tcb, 0, 0)
                    .unwrap_or_else(|e| panic!("TCB thứ {i}: {e:?}"));
                m.put_cap(c, 2 + i, cap).expect("đặt cap TCB");
                *id = m.cap_obj(cap).expect("obj TCB");
            }
            let (a, b) = (tcb_ids[N_TCB - 2], tcb_ids[N_TCB - 1]);
            assert!(a > MAX_OBJECTS as u32, "TCB {a} phải vượt MAX_OBJECTS");
            assert!(b > MAX_OBJECTS as u32, "TCB {b} phải vượt MAX_OBJECTS");
            // SchedControl + SchedContext (bất biến KT-20: `Running ⇒ còn budget`).
            let ctl = m
                .retype(SlotRef::new(c, 1), ObjType::SchedControl, 0, 0)
                .expect("retype sched control");
            m.put_cap(c, 600, ctl).expect("put ctl");
            let sc = m
                .retype(SlotRef::new(c, 1), ObjType::SchedContext, 0, 0)
                .expect("retype sched context");
            m.put_cap(c, 601, sc).expect("put sc");
            m.sched_control_configure(SlotRef::new(c, 600), SlotRef::new(c, 601), 1_000, 10_000)
                .expect("SC budget");
            for (id, slot) in [(a, N_TCB - 1), (b, N_TCB)] {
                let s = SlotRef::new(c, 1 + slot);
                assert_eq!(
                    m.cap_obj(m.cap_at(c, 1 + slot).expect("cap TCB")).ok(),
                    Some(id)
                );
                m.tcb_configure(s, Some(SlotRef::new(c, 0)))
                    .expect("cspace");
                m.set_sched_params(s, Some(SlotRef::new(c, 601)))
                    .expect("gắn SC");
            }
            // Ưu tiên khác nhau để `pick` **phải** dùng bitmap mức, không theo thứ tự chèn.
            m.tcb_set_priority(SlotRef::new(c, N_TCB), 10, 10)
                .expect("prio 10 cho TCB a");
            m.tcb_set_priority(SlotRef::new(c, N_TCB + 1), 200, 200)
                .expect("prio 200 cho TCB b");
            // `Ready` ⇒ `sched_sync` `enqueue` vào bucket mức ưu tiên (trước KT-448: panic vì
            // `next` chỉ 257 ô).
            m.start_tcb(a).expect("start a");
            m.start_tcb(b).expect("start b");
            m.check_sched().expect("bất biến scheduler sau Ready");
            assert_eq!(m.ready_len(0), 2, "hai TCB trong ready queue");
            assert!(m.ready_contains(0, a), "contains({a}) phải true");
            assert!(m.ready_contains(0, b), "contains({b}) phải true");
            assert_eq!(m.ready_len_at(0, 10), 1);
            assert_eq!(m.ready_len_at(0, 200), 1);

            // `dispatch` chọn mức ưu tiên cao nhất (200) ⇒ `b`; rồi `check_sched` xanh.
            assert_eq!(
                m.dispatch(0).expect("dispatch"),
                Some(b),
                "phải chọn TCB ưu tiên 200"
            );
            assert_eq!(m.current(0), Some(b));
            m.check_sched().expect("bất biến sau dispatch");
            // `yield` đưa `b` về cuối hàng mức 200 rồi `dispatch` lại — chọn lại `b`.
            assert_eq!(
                m.yield_current(0).expect("yield"),
                Some(b),
                "mức 200 vẫn cao nhất sau yield"
            );
            m.check_sched().expect("bất biến sau yield");
            assert_eq!(
                m.tcb_state(a).expect("state a"),
                crate::tcb::TcbState::Ready
            );
            assert!(m.ready_contains(0, a), "a vẫn Ready trong hàng");

            // `exit` gỡ `b` khỏi hàng; `dispatch` còn `a` (ObjId > 256) — đường finalise cũng
            // phải đi qua `ObjId` lớn.
            m.exit(b, 0).expect("exit b");
            m.check_sched().expect("bất biến sau exit");
            assert_eq!(m.dispatch(0).expect("dispatch"), Some(a));
            m.check_sched().expect("bất biến sau dispatch a");
            assert_eq!(m.current(0), Some(a));
        })
        .expect("spawn luồng stack 32 MiB")
        .join()
        .expect("ca 2 không được panic");
}

/// **Ca 3** — `Meta.untyped` là `Option<u8>` (giữ `Meta == 48 B`, KT-312): `Retype` từ một
/// **Untyped** có chỉ số object ≥ 256 phải trả [`KError::NotEnoughMemory`] — **không panic**,
/// **không** cắt bit (cắt ⇒ trỏ Untyped khác ⇒ hỏng byte của object khác), **nguyên tử**
/// (0 object/0 cap/0 byte bị đốt).
#[test]
fn kt448_fail_closed_untyped_vuot_u8_tra_not_enough_memory() {
    std::thread::Builder::new()
        .stack_size(32 << 20)
        .spawn(|| {
            const N_TCB: usize = 260;
            let mut m = General::with_observer(1);
            let u = m.add_untyped(0x8200_0000, 16 << 20);
            let c = m.add_cnode(1022);
            let self_cap = m.root_cap(c);
            m.put_cap(c, 0, self_cap).expect("self cap");
            let u_cap = m.root_cap(u);
            m.put_cap(c, 1, u_cap).expect("cap untyped");
            for i in 0..N_TCB {
                let cap = m
                    .retype(SlotRef::new(c, 1), ObjType::Tcb, 0, 0)
                    .unwrap_or_else(|e| panic!("TCB thứ {i}: {e:?}"));
                m.put_cap(c, 2 + i, cap).expect("đặt cap TCB");
            }
            // Tạo **Untyped con** khi bảng object đã vượt 256 ⇒ chỉ số object của nó > 255.
            let child = m
                .retype(SlotRef::new(c, 1), ObjType::Untyped, 12, 0)
                .expect("retype Untyped con");
            let child_obj = m.cap_obj(child).expect("obj Untyped con");
            let child_idx = (child_obj - 1) as usize;
            assert!(
                child_idx > u8::MAX as usize,
                "Untyped con phải có chỉ số object {child_idx} > 255 (điều kiện của ca âm)"
            );
            m.put_cap(c, 700, child).expect("put cap Untyped con");
            m.check_caps().expect("cap trước ca âm");
            m.check_bytes(u).expect("byte trước ca âm");

            let before = (m.object_count(), m.live_cap_count(), m.total_used());
            let err = m
                .retype(SlotRef::new(c, 700), ObjType::Tcb, 0, 0)
                .expect_err("Meta.untyped: u8 không biểu diễn được chỉ số 256+ ⇒ phải lỗi");
            assert_eq!(
                err,
                KError::NotEnoughMemory,
                "lỗi phải CÓ TÊN (NotEnoughMemory), không panic và không cắt bit"
            );
            let after = (m.object_count(), m.live_cap_count(), m.total_used());
            assert_eq!(
                before, after,
                "lỗi phải NGUYÊN TỬ: 0 object/0 cap/0 byte bị đốt"
            );
            m.check_caps().expect("cap sau ca âm");
            m.check_bytes(u).expect("byte sau ca âm");
        })
        .expect("spawn luồng stack 32 MiB")
        .join()
        .expect("ca 3 không được panic");
}

/// **Ca 4** — **bằng chứng số đo** cho nghiệm thu (`D2-314`; General tái neo theo M3' `D2-329`): kích thước hai mô hình, kích thước
/// `PerHartState`, và phân bố dấu chân của Mission **không đổi** (`181.424 B`, `PARTS = 32`,
/// `scalars = 311`, `padding = 1`).
#[test]
fn kt448_do_hai_mo_hinh_va_bang_chung_kich_thuoc() {
    let mission = size_of::<Machine<StaticStore, TestObserver>>();
    let mission_noop = size_of::<Machine<StaticStore, NoopObserver>>();
    let general = size_of::<Machine<UntypedStore, NoopObserver>>();
    let perhart_mission = size_of::<PerHartState<{ MAX_OBJECTS + 1 }>>();
    let perhart_general = size_of::<PerHartState<{ GENERAL_MAX_OBJECTS + 1 }>>();
    let sched_mission = size_of::<HartSched<{ MAX_OBJECTS + 1 }>>();
    let sched_general = size_of::<HartSched<{ GENERAL_MAX_OBJECTS + 1 }>>();
    let f = Machine::<StaticStore, TestObserver>::footprint();
    println!(
        "# kt448 do: MachineMission={mission} MachineMissionNoop={mission_noop} \
         MachineGeneral={general} perhart={perhart_mission}/{perhart_general} \
         sched={sched_mission}/{sched_general} parts={FOOTPRINT_PARTS} \
         scalars={} padding={} total={} sched_next={}/{}",
        f.scalars,
        f.padding,
        f.total,
        <StaticStore as KernelStore>::SCHED_NEXT,
        <UntypedStore as KernelStore>::SCHED_NEXT,
    );
    // 1. Mission **0 B tăng** (`D2-314`): đúng pin `181.424 B`, cấu trúc dấu chân không đổi.
    assert_eq!(
        mission, 181_424,
        "Machine<StaticStore> phải giữ đúng 181.424 B"
    );
    assert_eq!(f.total, mission);
    assert_eq!(f.total, 181_424);
    assert_eq!(FOOTPRINT_PARTS, 32, "PARTS = 32 (KT-419b)");
    assert_eq!(f.scalars, 311, "scalars = 311 (KT-417f)");
    assert_eq!(f.padding, 1, "padding = 1 (KT-419b)");
    // 2. General trong phong bì M3' (`D2-329`) — `GENERAL_MODEL_BUDGET` đã đo lại, không nới để xanh.
    assert!(
        general <= GENERAL_MODEL_BUDGET,
        "Machine<UntypedStore> = {general} > {GENERAL_MODEL_BUDGET} (D2-314)"
    );
    // 3. Cỡ **đi qua** `KernelStore::Harts` — cùng một nguồn cho cả `HartState` và hằng.
    assert_eq!(<StaticStore as KernelStore>::SCHED_NEXT, MAX_OBJECTS + 1);
    assert_eq!(
        <UntypedStore as KernelStore>::SCHED_NEXT,
        GENERAL_MAX_OBJECTS + 1
    );
    assert_eq!(
        <<StaticStore as KernelStore>::HartState as HartStateOps>::SCHED_NEXT,
        <StaticStore as KernelStore>::SCHED_NEXT,
        "HartState của Mission phải cùng NEXT_LEN với KernelStore::SCHED_NEXT"
    );
    assert_eq!(
        <<UntypedStore as KernelStore>::HartState as HartStateOps>::SCHED_NEXT,
        <UntypedStore as KernelStore>::SCHED_NEXT,
        "HartState của General phải cùng NEXT_LEN với KernelStore::SCHED_NEXT"
    );
    assert_eq!(sched_mission, 2_096, "HartSched<257> giữ 2.096 B (KT-405)");
    assert_eq!(sched_general - sched_mission, 1_536);
    assert_eq!(
        perhart_general - perhart_mission,
        1_536,
        "PerHartState lớn thêm đúng 1.536 B (không đệm thêm)"
    );
}

/// **Ca 5** (`KT-687`) — **phong bì RAM** của mô hình General: hằng `GENERAL_ENVELOPE_BYTES`
/// phải bằng đúng phép trừ bố cục linker (`0xDF000`) và `GENERAL_MODEL_BUDGET` phải nằm dưới
/// trần đúng `126.976 B` = **124 KiB** headroom (không nới ngân sách để cho xanh).
///
/// **Giới hạn**: ca này chỉ pin **số học** trong `vifast-core`; giá trị **runtime** vẫn do
/// `general_machine_range()` (đọc symbol linker: `__stack_guard_start`, `__kernel_end`, …) quyết
/// khi boot ảnh `profile-general` — host test **không** thay thế phép đo đó. Xem
/// `agent/reports/KT-687-headroom-envelope.md`.
#[test]
fn kt687_phong_bi_general_va_headroom() {
    // 1. Giá trị pin — hai cách viết phải cùng một số.
    assert_eq!(GENERAL_ENVELOPE_BYTES, 913_408);
    assert_eq!(GENERAL_ENVELOPE_BYTES, 0xDF000);

    // 2. Công thức bố cục linker, dựng lại từ hạng tử **có tên**:
    //    2 MiB − 0xE8000 (HART_AREA_BYTES) − 64 KiB (ARENA_BYTES)
    //          − 96 KiB (OBJ_ARENA_BYTES) − 4 KiB (OBJ_ARENA_GAP) − 64 KiB (CORE_ARENA_BYTES).
    let mut left: Option<usize> = Some(2 << 20);
    for (name, bytes) in [
        ("HART_AREA_BYTES", 0xE8000usize),
        ("ARENA_BYTES", 64 * 1024),
        ("OBJ_ARENA_BYTES", 96 * 1024),
        ("OBJ_ARENA_GAP", 4 * 1024),
        ("CORE_ARENA_BYTES", 64 * 1024),
    ] {
        left = left.and_then(|v| v.checked_sub(bytes));
        assert!(left.is_some(), "trừ {name} bị âm ⇒ công thức phong bì sai");
    }
    assert_eq!(
        left,
        Some(GENERAL_ENVELOPE_BYTES),
        "2 MiB − 0xE8000 − 64 KiB − 96 KiB − 4 KiB − 64 KiB phải bằng GENERAL_ENVELOPE_BYTES"
    );

    // 3. Headroom — ngân sách + headroom = phong bì, và 126.976 B là **số nguyên KiB**.
    assert_eq!(
        GENERAL_MODEL_BUDGET + 126_976,
        GENERAL_ENVELOPE_BYTES,
        "GENERAL_MODEL_BUDGET + 126.976 B phải bằng phong bì"
    );
    assert_eq!(126_976, 124 * 1024);
    assert_eq!(126_976 / 1024, 124);
    assert_eq!(126_976 % 1024, 0, "headroom phải tròn KiB");
    assert_eq!(
        GENERAL_ENVELOPE_BYTES - GENERAL_MODEL_BUDGET,
        126_976,
        "headroom = phong bì − ngân sách phải đúng 126.976 B"
    );

    // 4. Đơn điệu + không tràn `usize` (cả host 32-bit: 913.408 + 786.432 < 2^31).
    //    Gán ra biến để clippy không coi đây là `assert!` trên hằng (assertions_on_constants).
    let (budget, envelope) = (GENERAL_MODEL_BUDGET, GENERAL_ENVELOPE_BYTES);
    assert!(budget < envelope, "ngân sách phải nhỏ hơn phong bì vật lý");
    let headroom = envelope - budget;
    assert!(headroom > 0, "headroom phải dương");
    assert_eq!(
        GENERAL_MODEL_BUDGET.checked_add(headroom),
        Some(GENERAL_ENVELOPE_BYTES),
        "cộng headroom không được tràn usize"
    );
    assert_eq!(
        GENERAL_MODEL_BUDGET,
        768 * 1024,
        "không đổi ngân sách 768 KiB"
    );

    // 5. Mô hình **đo trên host** vẫn nằm trong ngân sách ⇒ trong phong bì (ảnh đo lại `# general`).
    let general = size_of::<Machine<UntypedStore, NoopObserver>>();
    assert!(
        general <= GENERAL_MODEL_BUDGET,
        "Machine<UntypedStore> = {general} vượt GENERAL_MODEL_BUDGET"
    );
    assert!(
        general <= GENERAL_ENVELOPE_BYTES,
        "Machine<UntypedStore> = {general} vượt phong bì vật lý"
    );
    println!(
        "# kt687 headroom: envelope={GENERAL_ENVELOPE_BYTES} budget={GENERAL_MODEL_BUDGET} \
         headroom={headroom} model={general}"
    );
}
