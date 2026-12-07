// SPDX-License-Identifier: Apache-2.0 OR MIT
//! **`KT-419g`** (`D2-275` §2) — test host cho **F1** (`IommuOps::unmap` mang `size_bits`
//! 12/21/30) và **F2** (`IommuOps::{attach,detach}` + teardown `detach` phần cứng, **0 PTE**
//! sau revoke, domain cấp lại không thừa hưởng mapping, fail-closed khi hook lỗi).
//!
//! Tệp con của [`super`] (`io419b_tests`) — dùng chung `Ram`/`FakeEnv`/`rig`/`HookKind` của
//! module cha qua `use super::*`; tách tệp để `io419b_tests.rs` giữ < 1.500 dòng.
#![cfg(test)]

use super::*;

// ---------------------------------------------------------------------------------------------
// 7b. `KT-419g` F1 — `unmap` mang `size_bits` của Frame (12/21/30)
// ---------------------------------------------------------------------------------------------

/// Rig tối thiểu cho Frame **2 MiB (21) / 1 GiB (30)**: một `Untyped` cỡ `1 GiB + 3 MiB` căn
/// 1 GiB (`ARENA = PA = 0x4000_0000`), cấp Frame **giảm dần** (30 → 21 → 12) để căn lề tự nhiên,
/// rồi `IOSpace`/`TCB`. Không chạm PTE nào — chỉ cần `(size_bits, pa)` đúng để core/hook truyền
/// **đúng cỡ** xuống `IommuOps::unmap`.
struct BigRig {
    m: Machine<StaticStore, TestObserver>,
    ram: Ram,
    env: FakeEnv,
    c: ObjId,
    tcb: ObjId,
    space: ObjId,
}

const BIG_SLOT_SPACE: usize = 2;
const BIG_SLOT_FRAMES: [usize; 3] = [3, 4, 5];
const BIG_SLOT_TCB: usize = 6;
/// Ba `Untyped` — **cửa sổ PA của mỗi `Untyped` là 1 GiB** (`UNTYPED_PA_WINDOW`), nên Frame
/// `size_bits = 30` ăn **trọn** một cửa sổ: phải tách ra một `Untyped` riêng.
const BIG_SLOT_UNTYPEDS: [usize; 3] = [10, 11, 12];
/// `(size_bits, IOVA, arena VA, arena bytes, PA base)` — mỗi dòng một `Untyped` riêng.
const BIG_FRAMES: [(u8, u64, u64, u32, u64); 3] = [
    (30, 0x8000_0000, 0x4000_0000, 1 << 30, 0x4000_0000),
    (21, 0x4020_0000, 0x8000_0000, 2 << 20, 0x8000_0000),
    (12, 0x4000_0000, 0x9000_0000, 1 << 20, 0x9000_0000),
];

fn big_rig() -> BigRig {
    let mut m = Machine::<StaticStore, TestObserver>::new();
    let mut ram = Ram::new();
    let c = m.add_cnode(64);
    let self_cap = m.root_cap(c);
    m.put_cap(c, SLOT_SELF, self_cap).expect("self cap");
    // Mỗi Frame một `Untyped` riêng (cửa sổ PA 1 GiB): cấp Frame 30/21/12.
    for (i, (bits, _, arena, bytes, pa_base)) in BIG_FRAMES.iter().enumerate() {
        // `add_vm_untyped` trả **cap gốc** của Untyped — đặt thẳng vào slot (không `root_cap`
        // lần hai: `root_cap` nhận **ObjId**, còn id cap/object chỉ tình cờ bằng nhau ở máy rỗng).
        let u_cap = m
            .add_vm_untyped(*arena, *bytes, *pa_base)
            .unwrap_or_else(|e| panic!("add_vm_untyped {bits}: {e:?}"));
        m.put_cap(c, BIG_SLOT_UNTYPEDS[i], u_cap)
            .expect("cap untyped");
        let cap = m
            .retype_vm(
                &mut ram,
                SlotRef::new(c, BIG_SLOT_UNTYPEDS[i]),
                ObjType::Frame,
                u32::from(*bits),
            )
            .unwrap_or_else(|e| panic!("Frame {bits}: {e:?}"));
        m.put_cap(c, BIG_SLOT_FRAMES[i], cap).expect("cap frame");
    }
    // `IOSpace` + TCB lấy từ `Untyped` 4 KiB (không tiêu PA window của Frame).
    let space_cap = m
        .retype_vm(
            &mut ram,
            SlotRef::new(c, BIG_SLOT_UNTYPEDS[2]),
            ObjType::IOSpace,
            0,
        )
        .expect("IOSpace");
    m.put_cap(c, BIG_SLOT_SPACE, space_cap).expect("cap space");
    let space = m.cap_obj(space_cap).expect("obj space");
    let tcb_cap = m
        .retype(SlotRef::new(c, BIG_SLOT_UNTYPEDS[2]), ObjType::Tcb, 0, 0)
        .expect("retype tcb");
    m.put_cap(c, BIG_SLOT_TCB, tcb_cap).expect("cap tcb");
    m.tcb_configure(
        SlotRef::new(c, BIG_SLOT_TCB),
        Some(SlotRef::new(c, SLOT_SELF)),
    )
    .expect("cspace = c");
    let tcb = m.cap_obj(tcb_cap).expect("obj tcb");
    let mut env = FakeEnv::new();
    let (e, domain) = call(
        &mut m,
        tcb,
        c,
        BIG_SLOT_SPACE,
        1,
        1,
        [0x0008, 0, 0, 0],
        &mut env,
    )
    .expect("attach");
    assert_eq!((e, domain), (0, 0));
    BigRig {
        m,
        ram,
        env,
        c,
        tcb,
        space,
    }
}

/// Gọi một invocation trên `Machine` rời (không qua `Rig`).
#[allow(clippy::too_many_arguments)] // cùng khuôn `invoke::dispatch` (7 tham số) của crate
fn call(
    m: &mut Machine<StaticStore, TestObserver>,
    tcb: ObjId,
    c: ObjId,
    slot: usize,
    label: u32,
    len: u8,
    mrs: [u64; 4],
    env: &mut FakeEnv,
) -> Result<(u64, u64), u64> {
    invoke::dispatch(
        m,
        tcb,
        SlotRef::new(c, slot),
        u64::from(len) << 28 | u64::from(label),
        &mrs,
        env,
    )
}

/// **F1 (P0 soundness)** — `Frame.MapIo`/`UnmapIo` trên Frame **12/21/30** phải truyền
/// **đúng `size_bits`** xuống `IommuOps::unmap` (và cả rollback `map`): trước bản vá driver nhận
/// `(domain, iova)` nên hardcode 4 KiB ⇒ Frame 2 MiB/1 GiB chỉ gỡ 1/512 hoặc 1/262.144 PTE, mà
/// `io_maps_of_frame == 0` lại mở cổng `vm_free_frame` (PA bị thu hồi khi DMA còn hiệu lực).
#[test]
fn unmap_truyen_du_size_bits_12_21_30() {
    let mut r = big_rig();
    for (i, (bits, iova, _, _, _)) in BIG_FRAMES.iter().enumerate() {
        let (e, v) = call(
            &mut r.m,
            r.tcb,
            r.c,
            BIG_SLOT_FRAMES[i],
            3,
            3,
            [BIG_SLOT_SPACE as u64, *iova, FLAGS_RW, 0],
            &mut r.env,
        )
        .expect("map");
        assert_eq!((e, v), (0, 0));
        let map =
            r.m.io_mapping_state(r.space, *iova)
                .expect("state")
                .expect("mapping");
        assert_eq!(map.size_bits, *bits, "bảng core giữ size_bits của Frame");
        assert_eq!(map.pa & ((1u64 << bits) - 1), 0, "PA căn đúng cỡ");
        let mapped = r.env.op(HookKind::Map, i);
        assert_eq!((mapped.iova, mapped.size_bits), (*iova, *bits));
        let (e, v) = call(
            &mut r.m,
            r.tcb,
            r.c,
            BIG_SLOT_FRAMES[i],
            4,
            2,
            [BIG_SLOT_SPACE as u64, *iova, 0, 0],
            &mut r.env,
        )
        .expect("unmap");
        assert_eq!((e, v), (0, 0));
        // **Điểm vá F1**: hook `unmap` nhận đúng `(iova, size_bits)` — một request đúng cỡ.
        let op = r.env.op(HookKind::Unmap, i);
        assert_eq!(op.kind, HookKind::Unmap);
        assert_eq!(op.domain, 0);
        assert_eq!(op.iova, *iova);
        assert_eq!(op.size_bits, *bits, "unmap mang size_bits {bits}");
        assert_eq!(r.m.io_mapping_state(r.space, *iova).expect("state"), None);
    }
    assert_eq!(r.env.count_of(HookKind::Map), 3);
    assert_eq!(r.env.count_of(HookKind::Unmap), 3);
    assert_eq!(r.m.io.live_mappings(), 0);
    r.m.check_ios().expect("check_ios");
    r.m.check_objmem().expect("check_objmem");
    assert!(!r.ram.dev.borrow().ptes.iter().any(|p| p.2 != 12));
}

// ---------------------------------------------------------------------------------------------
// 7c. `KT-419g` F2 — revoke phải `detach` phần cứng (6 móc teardown)
// ---------------------------------------------------------------------------------------------

/// **F2 (attach rollback)** — hook `attach` chạy **trước** commit; commit core lỗi ⇒ core gọi
/// `detach` **ngay** (không để endpoint phần cứng gắn vào domain mà bảng core không có ⇒ domain
/// cấp lại thừa hưởng mapping/cross-owner DMA). 0 slot bảng bị chiếm, object/space còn nguyên.
#[test]
fn attach_commit_loi_rollback_detach() {
    let mut r = rig();
    let mut env = r.env();
    crate::invoke::io_force_attach_fail(Some(0x0008));
    let e = r
        .attach(SLOT_SPACE0, 0x0008, &mut env)
        .expect_err("commit lỗi");
    crate::invoke::io_force_attach_fail(None);
    assert_eq!(e, err(KError::Busy), "mã commit lỗi (chiếu trong errors)");
    // Hook: đúng một `attach` rồi đúng một `detach` (rollback), cùng domain/BDF.
    assert_eq!(env.count_of(HookKind::Attach), 1);
    assert_eq!(env.count_of(HookKind::Detach), 1);
    let a = env.op(HookKind::Attach, 0);
    let d = env.op(HookKind::Detach, 0);
    assert_eq!((a.domain, a.bdf), (d.domain, d.bdf));
    assert!(!r.dev.borrow().attached[0], "detach rollback xoá attached");
    // Core **không** đổi: 0 slot sống, space chưa `Attach`, cặp BDF còn trống.
    assert_eq!(r.m.io.live_spaces(), 0);
    let st = r.m.io_space_state(r.space0).expect("state");
    assert!(!st.attached);
    assert_eq!(st.bdf, 0xFFFF);
    r.m.check_ios().expect("check_ios");
    // Cặp BDF vẫn dùng được sau rollback.
    let (e, domain) = r.attach(SLOT_SPACE0, 0x0008, &mut env).expect("attach lai");
    assert_eq!((e, domain), (0, 0));
    assert!(r.dev.borrow().attached[0]);
    r.m.check_ios().expect("check_ios");
}

/// **F2 (a)** — revoke `IOSpace` ⇒ hook `detach(domain, bdf)` chạy **sau** `unmap(size_bits)` và
/// **trước** khi xoá bảng; thiết bị giả còn **0 PTE** của domain, `attached=false`, bảng core rỗng.
#[test]
fn revoke_iospace_detach_va_0_pte_con() {
    let mut r = rig();
    let mut env = r.env();
    r.attached(&mut env);
    assert_eq!(env.count_of(HookKind::Attach), 1);
    r.map(SLOT_FRAME0, SLOT_SPACE0, 0x4000_0000, FLAGS_RW, &mut env)
        .expect("map0");
    r.map(SLOT_FRAME1, SLOT_SPACE0, 0x4000_1000, FLAGS_RW, &mut env)
        .expect("map1");
    assert_eq!(r.dev.borrow().ptes.len(), 2);
    r.m.revoke_with_vm(&mut r.ram, r.c, Some(SLOT_SPACE0))
        .expect("revoke IOSpace");
    {
        let d = r.dev.borrow();
        let unmaps = d.ops.iter().filter(|o| o.kind == HookKind::Unmap).count();
        let detaches = d.ops.iter().filter(|o| o.kind == HookKind::Detach).count();
        assert_eq!(unmaps, 2, "mỗi mapping một lượt unmap");
        assert_eq!(detaches, 1, "một detach cho domain");
        let det = d
            .ops
            .iter()
            .find(|o| o.kind == HookKind::Detach)
            .copied()
            .expect("detach");
        assert_eq!((det.domain, det.bdf), (0, 0x0008));
        assert!(d.ptes.is_empty(), "revoke phải để 0 PTE trên thiết bị");
        assert!(!d.attached[0], "detach phải xoá attached của domain");
        // Thứ tự F4: mọi `unmap` trước `detach`.
        let last_unmap = d
            .ops
            .iter()
            .rposition(|o| o.kind == HookKind::Unmap)
            .expect("unmap");
        let detach_at = d
            .ops
            .iter()
            .position(|o| o.kind == HookKind::Detach)
            .expect("detach");
        assert!(last_unmap < detach_at, "unmap(size_bits) → detach");
        // Mapping 4 KiB: hook mang đúng 12.
        for o in d.ops.iter().filter(|o| o.kind == HookKind::Unmap) {
            assert_eq!(o.size_bits, 12);
        }
    }
    assert_eq!(r.m.io.live_mappings(), 0);
    assert_eq!(r.m.io.live_spaces(), 0);
    assert!(!r.m.object_alive(r.space0));
    r.m.check_ios().expect("check_ios");
    r.m.check_objmem().expect("check_objmem");
    r.m.check_caps().expect("check_caps");
}

/// **F2 (b)** — sau revoke, cấp lại **cùng domain 0** cho `IOSpace` khác ⇒ **không** thừa hưởng
/// mapping của chủ trước (cross-owner DMA): thiết bị còn 0 PTE của domain 0, bảng core của space
/// mới rỗng, map mới vẫn chạy.
#[test]
fn domain_cap_lai_khong_thua_huong_mapping() {
    let mut r = rig();
    let mut env = r.env();
    r.attached(&mut env);
    let iova = 0x4000_0000u64;
    r.map(SLOT_FRAME0, SLOT_SPACE0, iova, FLAGS_RW, &mut env)
        .expect("map");
    r.m.revoke_with_vm(&mut r.ram, r.c, Some(SLOT_SPACE0))
        .expect("revoke space0");
    assert!(
        r.dev.borrow().ptes.is_empty(),
        "detach gỡ mọi PTE của domain"
    );
    // `IOSpace` kế tiếp (chưa Attach) nhận lại slot 0 ⇒ domain 0.
    let (e, domain) = r
        .attach(SLOT_SPACES[1], 0x0010, &mut env)
        .expect("attach lai domain 0");
    assert_eq!((e, domain), (0, 0), "domain 0 được cấp lại");
    let cap = r.m.cap_at(r.c, SLOT_SPACES[1]).expect("cap");
    let space1 = r.m.cap_obj(cap).expect("obj");
    assert_eq!(r.m.io_space_state(space1).expect("state").n_maps, 0);
    assert_eq!(r.m.io_mapping_state(space1, iova).expect("state"), None);
    assert!(
        r.dev.borrow().ptes.iter().all(|p| p.0 != 0),
        "domain 0 không thừa hưởng PTE của chủ trước"
    );
    // Map mới trên domain 0 vẫn chạy bình thường.
    r.map(SLOT_FRAME1, SLOT_SPACES[1], 0x5000_0000, FLAGS_RW, &mut env)
        .expect("map moi");
    assert_eq!(r.m.io_space_state(space1).expect("state").n_maps, 1);
    assert_eq!(r.dev.borrow().ptes.len(), 1);
    r.m.check_ios().expect("check_ios");
}

/// **F2 (c)** — `detach` lỗi ⇒ teardown **dừng trước khi xoá bảng**: `io_maps_of_frame` vẫn > 0,
/// `Frame` **chưa** thu hồi được (`HasChildren`), space còn sống (PA chưa bị trả khi DMA còn hiệu
/// lực). Gỡ lỗi ⇒ revoke lại sạch: `detach` chạy, `io_maps==0` **mới** mở cổng thu hồi PA.
#[test]
fn detach_loi_giu_bang_va_pa_chua_tra() {
    let mut r = rig();
    let mut env = r.env();
    r.attached(&mut env);
    let iova = 0x4000_0000u64;
    r.map(SLOT_FRAME0, SLOT_SPACE0, iova, FLAGS_RW, &mut env)
        .expect("map");
    // Bỏ cap `Frame` để cửa `drop_frame_obj` (ObjId) lộ đúng cổng `io_maps` của `vm_free_frame`.
    r.m.delete(SlotRef::new(r.c, SLOT_FRAME0))
        .expect("delete cap frame");
    // Đặt lỗi `detach` (mã bất kỳ — core fail-closed `NotSupported 18`).
    r.dev.borrow_mut().fail = Some((HookKind::Detach, u64::from(KError::Busy.id())));
    assert_eq!(
        r.m.revoke_with_vm(&mut r.ram, r.c, Some(SLOT_SPACE0)),
        Err(KError::NotSupported),
        "hook teardown lỗi ⇒ fail-closed 18"
    );
    // Bảng core giữ nguyên; PA chưa bị trả.
    assert_eq!(r.m.io.live_mappings(), 1);
    assert_eq!(r.m.io_maps_of_frame(r.frame0), 1);
    assert!(r.m.io_space_state(r.space0).expect("state").attached);
    assert!(r.m.object_alive(r.space0));
    assert!(r.m.object_alive(r.frame0));
    assert_eq!(
        r.m.drop_frame_obj(r.frame0),
        Err(KError::HasChildren),
        "mapping còn ⇒ PA chưa được trả"
    );
    r.m.check_ios().expect("check_ios");
    // Gỡ lỗi ⇒ revoke lại thành công: `detach` chạy, rồi mới mở cổng thu hồi PA.
    r.dev.borrow_mut().fail = None;
    r.m.revoke_with_vm(&mut r.ram, r.c, Some(SLOT_SPACE0))
        .expect("revoke lai");
    {
        let d = r.dev.borrow();
        assert!(d.ptes.is_empty());
        // 1 lượt `detach` **lỗi** (bị chặn, đã ghi log) + 1 lượt thành công sau khi gỡ lỗi.
        assert_eq!(
            d.ops.iter().filter(|o| o.kind == HookKind::Detach).count(),
            2
        );
        assert!(!d.attached[0], "detach thành công xoá attached");
    }
    assert_eq!(r.m.io.live_mappings(), 0);
    assert_eq!(r.m.io_maps_of_frame(r.frame0), 0, "io_maps==0 sau detach");
    r.m.drop_frame_obj(r.frame0)
        .expect("PA chi thu hoi sau khi detach xong");
    assert!(!r.m.object_alive(r.frame0));
    r.m.check_ios().expect("check_ios");
    r.m.check_objmem().expect("check_objmem");
}
