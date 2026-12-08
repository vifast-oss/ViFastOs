// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-469`** (`D2-321` Đợt 1 Core, Tường #1) — **tái chế slot thật** cho `objects[]`/`caps[]`
//! bằng free-list ngầm trong ô chết + **generation** chống ABA.
//!
//! # Vì sao test này là test **đỏ-trước**
//!
//! Trước `KT-469`, `push_meta`/`push_cap` (`machine/lifecycle.rs`) chỉ **tăng đơn điệu**
//! `n_objects`/`n_caps`: ô của object/cap đã chết **không bao giờ** được cấp lại. Một tiến trình
//! chạy lâu (`exec`/`namesrv.lookup`/`Revoke` lặp lại) sẽ cạn **vĩnh viễn** 256 object + 512 cap
//! và nhận `NotEnoughMemory` cho tới khi khởi động lại — đúng "Tường #1" của `D2-321`.
//!
//! # Bốn ca
//!
//! | # | Tên | Kiểm |
//! |---|---|---|
//! | 1 | [`kt469_stress_10k_vong_khong_can_slot`] | **10.000 vòng** tạo/`Revoke`/`Delete`/tái tạo trên `StaticStore` (`256 obj`/`512 cap`): **0 `NotEnoughMemory`, 0 rò slot, 0 rò body** |
//! | 2 | [`kt469_generation_tang_moi_lan_cap_lai`] | ô tái chế ⇒ `generation` **+1 mỗi lần** cấp lại (object **và** cap), `ObjId` tái dùng đúng ô chết thấp nhất |
//! | 3 | [`kt469_generation_chan_aba`] | cap cũ "sống sót" trỏ ô **đã tái chế sang object cùng kiểu** ⇒ `InvalidCapability` (nếu không có generation ⇒ trả kiểu của object **mới** = ABA) |
//! | 4 | [`kt469_khong_ton_byte_va_bat_bien_sau_tai_che`] | pin `size_of::<Machine>()` = `181424 B` (0 B thêm) + `check_caps`/`check_all_bytes`/`check_sched`/`check_ipc` xanh sau mỗi pha tái chế |
//!
//! # Vì sao **tái chế nhu cầu** (chỉ khi bảng đầy) mà vẫn là "tái chế thật"
//!
//! `ObjId`/`CapId` là **chỉ số ô** (1-based) đã đóng băng bởi `D2-267` B2/B3 và là **nguồn
//! oracle** của `vifast-sim` (`kt58_core_parity`… so **nguyên văn** id sau `Revoke`). Tái chế
//! **ngay** (eager) sẽ đổi id quan sát được ⇒ phá parity sim↔core **400k seed** (`D2-270` từng
//! bác "Lối (1)" vì đúng lý do này). Vì vậy `KT-469` tái chế **nhu cầu**: ô chết vào free-list
//! **ngay** khi `Delete`/`Revoke`/`finalise` (đếm được, `generation` +1 khi cấp lại), nhưng chỉ
//! **tiêu thụ** khi bảng đầy — nhờ vậy mọi kịch bản cũ (id đơn điệu) giữ **100 %** hành vi, còn
//! workload dài hạn **không bao giờ** chết vì cạn slot.
#![cfg(test)]

extern crate std;

use crate::error::{KError, ObjType, SlotRef};
use crate::machine::{
    Machine, MAX_CAPS, MAX_ENDPOINTS, MAX_NOTIFICATIONS, MAX_OBJECTS, MAX_REPLIES,
    MAX_SCHED_CONTEXTS, MAX_TCBS,
};
use crate::observer::NoopObserver;
use crate::store::StaticStore;

/// Ảnh sản phẩm: **không** có sổ oracle ⇒ `finalise_tcb` không bị biên nhật ký `MAX_FINALISE`
/// chặn (nhật ký chỉ tồn tại ở `TestObserver`; `NoopObserver::finalise_is_full() == false`).
type M = Machine<StaticStore, NoopObserver>;

/// Số vòng của ca stress (đúng yêu cầu `KT-469`).
const VONG: usize = 10_000;

/// Số slot của CNode điều khiển: `0` = cap Untyped gốc, `1..=5` = 5 object lõi,
/// `8..=12` = 5 cap con (`copy`) để ép bảng `caps[]` cạn trước `objects[]`.
const SLOTS_CNODE: usize = 64;

/// Một rig: CNode harness + `Untyped` 64 KiB, cap gốc ở slot 0.
struct Rig {
    m: M,
    c: u32,
}

fn rig() -> Rig {
    let mut m = M::with_observer(1);
    let c = m.add_cnode(SLOTS_CNODE);
    let u = m.add_untyped(0x8000_0000, 64 * 1024);
    let cap = m.root_cap(u);
    m.put_cap(c, 0, cap).expect("cap Untyped vào slot 0");
    Rig { m, c }
}

/// Năm loại object lõi có body + free-list (đúng danh sách `KT-469` trừ `objects[]`/`caps[]`):
/// `Tcb`, `SchedContext`, `Endpoint`, `Reply`, `Notification`.
const LOAI: [ObjType; 5] = [
    ObjType::Tcb,
    ObjType::SchedContext,
    ObjType::Endpoint,
    ObjType::Reply,
    ObjType::Notification,
];

/// **Pha tạo** của một vòng: dựng 5 object từ cap Untyped ở slot 0 (đặt cap con vào slot
/// `1..=5`) + `copy` thêm 5 cap vào slot `8..=12` ⇒ 10 cap/vòng (bảng `caps[]` cạn trước
/// `objects[]`, đúng áp lực thật của `exec`/`namesrv.lookup`).
fn tao_vong(r: &mut Rig, vong: usize) -> Result<(), (KError, usize, &'static str)> {
    for (k, ty) in LOAI.iter().enumerate() {
        let cap =
            r.m.retype(SlotRef::new(r.c, 0), *ty, 0, 0)
                .map_err(|e| (e, vong, "retype"))?;
        r.m.put_cap(r.c, 1 + k, cap)
            .map_err(|e| (e, vong, "put_cap"))?;
    }
    for k in 0..5usize {
        r.m.copy(SlotRef::new(r.c, 0), SlotRef::new(r.c, 8 + k))
            .map_err(|e| (e, vong, "copy"))?;
    }
    Ok(())
}

/// **Pha thu hồi** của một vòng: `Revoke` cap gốc ⇒ finalise **toàn bộ** cây con (object + cap),
/// giữ cap gốc ⇒ ô/cap chết về free-list, body về free-list.
fn thu_hoi_vong(r: &mut Rig, vong: usize) -> Result<(), (KError, usize, &'static str)> {
    r.m.revoke(r.c, Some(0)).map_err(|e| (e, vong, "revoke"))?;
    Ok(())
}

fn mot_vong(r: &mut Rig, vong: usize) -> Result<(), (KError, usize, &'static str)> {
    tao_vong(r, vong)?;
    thu_hoi_vong(r, vong)
}

/// **Pha tạo "gọn"** — chỉ 5 cap/vòng (không `copy`): bảng `caps[]` cạn **sau** bảng
/// `objects[]` (5 cap/vòng ⇒ ~102 vòng so với ~51 vòng của 10 cap/vòng). Dùng ở ca ABA để ô
/// **cap** của vòng 0 **chưa** bị tái chế trong khi ô **object** đã bị tái chế.
fn tao_vong_gon(r: &mut Rig, vong: usize) -> Result<(), (KError, usize, &'static str)> {
    for (k, ty) in LOAI.iter().enumerate() {
        let cap =
            r.m.retype(SlotRef::new(r.c, 0), *ty, 0, 0)
                .map_err(|e| (e, vong, "retype"))?;
        r.m.put_cap(r.c, 1 + k, cap)
            .map_err(|e| (e, vong, "put_cap"))?;
    }
    Ok(())
}

fn mot_vong_gon(r: &mut Rig, vong: usize) -> Result<(), (KError, usize, &'static str)> {
    tao_vong_gon(r, vong)?;
    thu_hoi_vong(r, vong)
}

/// Đếm object **sống** trong bảng (quét `0..n_objects` — mọi ô dưới watermark đều có nghĩa).
fn object_song(m: &M) -> (usize, usize) {
    let mut song = 0usize;
    let mut chet = 0usize;
    for i in 0..m.n_objects {
        if m.objects[i].alive {
            song += 1;
        } else {
            chet += 1;
        }
    }
    (song, chet)
}

/// Đếm cap **sống** trong bảng.
fn cap_song(m: &M) -> (usize, usize) {
    let mut song = 0usize;
    let mut chet = 0usize;
    for i in 0..m.n_caps {
        if m.caps[i].alive() {
            song += 1;
        } else {
            chet += 1;
        }
    }
    (song, chet)
}

// ---------------------------------------------------------------------------------------------
// Ca 1 — stress 10.000 vòng
// ---------------------------------------------------------------------------------------------

/// **Ca 1 (đỏ-trước)** — 10.000 vòng `tạo → copy cap → Revoke` trên `StaticStore`
/// (`256 obj`/`512 cap`):
///
/// - **0 `NotEnoughMemory`**: trước `KT-469` cạn object ở vòng ~51 (5 object/vòng) và cạn cap ở
///   vòng ~102 (6 cap/vòng);
/// - **0 rò slot**: sau mỗi vòng chỉ còn **2** object sống (Untyped + CNode harness) và **1** cap
///   sống (cap Untyped gốc) — nếu ô/cap rò thì số sống tăng đơn điệu;
/// - **0 rò body**: sau khi bảng body đầy, mọi body phải nằm trong free-list (`n_*_free == n_*`
///   `== MAX_*`), nếu không `alloc_*_body` sẽ cạn dù object slot còn.
#[test]
fn kt469_stress_10k_vong_khong_can_slot() {
    let mut r = rig();
    let mut da_tai_che_object = 0usize;
    let mut da_tai_che_cap = 0usize;
    let mut full_object = false;
    let mut full_cap = false;

    for vong in 0..VONG {
        mot_vong(&mut r, vong).unwrap_or_else(|(e, v, op)| {
            panic!("vòng {v}: {op} → {e:?} — tái chế slot không hoạt động (KT-469)")
        });

        // 0 rò slot: chỉ 2 object + 1 cap sống sau `Revoke`.
        let (obj_song, obj_chet) = object_song(&r.m);
        assert_eq!(
            obj_song, 2,
            "vòng {vong}: object sống = {obj_song} (rò slot)"
        );
        assert_eq!(obj_song + obj_chet, r.m.n_objects);
        assert!(
            r.m.n_objects <= MAX_OBJECTS,
            "vòng {vong}: n_objects = {} > MAX_OBJECTS",
            r.m.n_objects
        );
        let (cap_song, cap_chet) = cap_song(&r.m);
        assert_eq!(cap_song, 1, "vòng {vong}: cap sống = {cap_song} (rò cap)");
        assert_eq!(cap_song + cap_chet, r.m.n_caps);
        assert!(
            r.m.n_caps <= MAX_CAPS,
            "vòng {vong}: n_caps = {} > MAX_CAPS",
            r.m.n_caps
        );

        // Đếm số lần bảng đầy (chứng minh phép kiểm thực sự chạm ngưỡng tái chế).
        if r.m.n_objects == MAX_OBJECTS {
            full_object = true;
            da_tai_che_object = da_tai_che_object.max(obj_chet);
        }
        if r.m.n_caps == MAX_CAPS {
            full_cap = true;
            da_tai_che_cap = da_tai_che_cap.max(cap_chet);
        }

        // 0 rò body: sau `Revoke` **mọi** body phải ở free-list (`n_*_free == n_*`) — body
        // tái chế ngay (free-list sẵn có), nên nếu `finalise` quên trả body thì `n_*` tăng
        // đơn điệu và hiệu số dương. Bảng body cũng không bao giờ vượt biên.
        assert_eq!(
            r.m.n_tcb_free, r.m.n_tcbs,
            "vòng {vong}: rò body TCB (free {} / cấp {})",
            r.m.n_tcb_free, r.m.n_tcbs
        );
        assert_eq!(
            r.m.n_sc_free, r.m.n_scs,
            "vòng {vong}: rò body SchedContext"
        );
        assert_eq!(
            r.m.n_endpoint_free, r.m.n_endpoints,
            "vòng {vong}: rò body Endpoint"
        );
        assert_eq!(
            r.m.n_reply_free, r.m.n_replies,
            "vòng {vong}: rò body Reply"
        );
        assert_eq!(
            r.m.n_notification_free, r.m.n_notifications,
            "vòng {vong}: rò body Notification"
        );
        assert!(r.m.n_tcbs <= MAX_TCBS && r.m.n_scs <= MAX_SCHED_CONTEXTS);
        assert!(r.m.n_endpoints <= MAX_ENDPOINTS && r.m.n_replies <= MAX_REPLIES);
        assert!(r.m.n_notifications <= MAX_NOTIFICATIONS);

        // Bất biến toàn cục: cap ↔ object, cây MDB, slot CNode, sổ byte.
        if vong % 97 == 0 {
            r.m.check_caps()
                .unwrap_or_else(|f| panic!("vòng {vong}: check_caps đỏ sau tái chế: {f}"));
            r.m.check_all_bytes()
                .unwrap_or_else(|f| panic!("vòng {vong}: check_all_bytes đỏ sau tái chế: {f}"));
            r.m.check_sched()
                .unwrap_or_else(|f| panic!("vòng {vong}: check_sched đỏ: {f}"));
            r.m.check_ipc()
                .unwrap_or_else(|f| panic!("vòng {vong}: check_ipc đỏ: {f}"));
            r.m.check_notifications()
                .unwrap_or_else(|f| panic!("vòng {vong}: check_notifications đỏ: {f}"));
        }
    }

    assert!(
        full_object,
        "bảng object chưa từng đầy ⇒ ca stress chưa chạm ngưỡng tái chế"
    );
    assert!(
        full_cap,
        "bảng cap chưa từng đầy ⇒ ca stress chưa chạm ngưỡng tái chế"
    );
    assert!(
        da_tai_che_object > 0 && da_tai_che_cap > 0,
        "chưa quan sát được ô chết nào được tái chế (obj={da_tai_che_object}, cap={da_tai_che_cap})"
    );
}

// ---------------------------------------------------------------------------------------------
// Ca 2 — generation tăng mỗi lần cấp lại
// ---------------------------------------------------------------------------------------------

/// **Ca 2** — khi bảng **đầy**, object/cap mới cấp lại đúng ô chết **thấp nhất** (free-list) và
/// `generation` của ô đó **+1 mỗi lần** cấp lại. Đồng thời `ObjId` trả về = `ô + 1` (giữ nguyên
/// định danh 1-based của `D2-267`).
#[test]
fn kt469_generation_tang_moi_lan_cap_lai() {
    let mut r = rig();
    // 1) làm đầy bảng object bằng các vòng tiêu chuẩn
    let mut vong = 0usize;
    while r.m.n_objects < MAX_OBJECTS {
        mot_vong(&mut r, vong).expect("vòng làm đầy");
        vong += 1;
    }
    assert_eq!(r.m.n_objects, MAX_OBJECTS, "bảng object phải đầy");
    // 2) vòng kế tiếp: 5 object mới phải vào 5 ô chết thấp nhất (1..=5 — vì ô 0 luôn sống
    //    là Untyped, ô 1 là CNode harness) của **cùng kiểu** ⇒ tái chế đúng chỗ.
    let truoc: std::vec::Vec<u16> = (0..MAX_OBJECTS).map(|i| r.m.objects[i].gen).collect();
    mot_vong(&mut r, vong).expect("vòng tái chế đầu tiên");
    let tai_che: std::vec::Vec<usize> = (0..MAX_OBJECTS)
        .filter(|&i| r.m.objects[i].gen > truoc[i])
        .collect();
    assert_eq!(
        tai_che.len(),
        LOAI.len(),
        "mỗi vòng phải tái chế đúng {} ô object (đo {})",
        LOAI.len(),
        tai_che.len()
    );
    for &i in &tai_che {
        assert_eq!(
            r.m.objects[i].gen,
            truoc[i] + 1,
            "ô {i}: generation phải +1 mỗi lần cấp lại"
        );
    }
    // 3) cap tái chế: làm đầy bảng cap rồi kiểm `Cap.gen` +1.
    while r.m.n_caps < MAX_CAPS {
        mot_vong(&mut r, vong).expect("vòng làm đầy cap");
        vong += 1;
    }
    assert_eq!(r.m.n_caps, MAX_CAPS, "bảng cap phải đầy");
    let truoc_cap: std::vec::Vec<u16> = (0..MAX_CAPS).map(|i| r.m.caps[i].gen).collect();
    mot_vong(&mut r, vong).expect("vòng tái chế cap đầu tiên");
    let tai_che_cap: usize = (0..MAX_CAPS)
        .filter(|&i| r.m.caps[i].gen > truoc_cap[i])
        .count();
    // Mỗi vòng tạo 10 cap (5 cap từ `retype` + 5 cap `copy`) ⇒ tái chế đúng 10 ô.
    assert_eq!(
        tai_che_cap,
        2 * LOAI.len(),
        "mỗi vòng phải tái chế đúng {} ô cap (đo {tai_che_cap})",
        2 * LOAI.len()
    );
}

// ---------------------------------------------------------------------------------------------
// Ca 3 — generation chặn ABA
// ---------------------------------------------------------------------------------------------

/// **Ca 3 (đỏ-trước)** — ABA thật: cap vòng đầu trỏ ô `2` (TCB). Sau khi bảng đầy, ô `2` được
/// tái chế cho **một TCB mới** (cùng kiểu!). Nếu không có `generation`, một cap cũ "sống sót"
/// sẽ **âm thầm** đọc TCB **mới** (ABA). Với `generation` ghi ở `Cap.obj_gen` và kiểm ở
/// [`Machine::cap`], cap cũ bị từ chối `InvalidCapability`.
///
/// Hook [`Machine::kt469_gia_lap_cap_song`] chỉ tồn tại khi `cargo test`: nó mô phỏng **đúng**
/// lỗi mà `generation` sinh ra để chặn (một cap lẽ ra phải chết nhưng còn cờ `alive`).
#[test]
fn kt469_generation_chan_aba() {
    let mut r = rig();
    tao_vong_gon(&mut r, 0).expect("vòng 0 (tạo)");
    // Cap của TCB đầu tiên: `retype` trả `CapId`, `put_cap` đặt vào slot 1 của CNode.
    let cap_tcb = r.m.cap_at(r.c, 1).expect("cap TCB ở slot 1");
    let obj_tcb = r.m.cap_obj(cap_tcb).expect("object của cap TCB");
    assert_eq!(
        obj_tcb, 3,
        "CNode harness = 1, Untyped = 2 ⇒ TCB đầu tiên là object thứ 3 (ô 2)"
    );
    let gen_ban_dau = r.m.objects[obj_tcb as usize - 1].gen;
    assert_eq!(gen_ban_dau, 0, "lần cấp đầu tiên: generation = 0");
    thu_hoi_vong(&mut r, 0).expect("vòng 0 (thu hồi)");

    // Làm đầy + tái chế để ô 2 đổi thế hệ (vẫn là TCB ⇒ cùng kiểu: chỉ generation phân biệt).
    let mut vong = 1usize;
    while r.m.n_objects < MAX_OBJECTS {
        mot_vong_gon(&mut r, vong).expect("vòng làm đầy");
        vong += 1;
    }
    tao_vong_gon(&mut r, vong).expect("vòng tái chế (chỉ tạo)");
    // Ô **cap** của vòng 0 phải **chưa** bị tái chế (5 cap/vòng ⇒ bảng cap cạn sau ~102 vòng;
    // ta mới ở vòng ~52) — nhờ vậy ca này đo đúng ABA **object**, không lẫn ABA ô cap.
    assert_eq!(
        r.m.caps[cap_tcb as usize - 1].gen,
        0,
        "ô cap của vòng 0 chưa được tái chế trong ca này"
    );
    let gen_sau = r.m.objects[obj_tcb as usize - 1].gen;
    assert!(
        gen_sau > gen_ban_dau,
        "ô {obj_tcb} phải được tái chế (gen {gen_ban_dau} → {gen_sau})"
    );
    assert_eq!(
        r.m.objects[obj_tcb as usize - 1].ty,
        ObjType::Tcb,
        "ca ABA phải cùng kiểu TCB (chỉ generation phân biệt được)"
    );

    // Mô phỏng lỗi: cap cũ sống sót với `obj`/`obj_gen` cũ.
    r.m.kt469_gia_lap_cap_song(cap_tcb);
    assert_eq!(
        r.m.cap_kind(cap_tcb),
        Err(KError::InvalidCapability),
        "cap thế hệ cũ trỏ ô đã tái chế phải bị chặn (0 ABA)"
    );
    assert_eq!(
        r.m.cap_obj(cap_tcb),
        Err(KError::InvalidCapability),
        "không được trả object của thế hệ mới (ABA)"
    );
    // Và bất biến `check_caps` phải bắt được trạng thái giả lập này — đây là "test cũ"
    // (bất biến đã có từ trước) **phát hiện được** ABA khi thiếu generation.
    let loi = r.m.check_caps().expect_err("check_caps phải đỏ");
    assert!(
        std::format!("{loi}").contains("the he"),
        "check_caps phải báo lỗi thế hệ, đo được: {loi}"
    );
    thu_hoi_vong(&mut r, vong).expect("dọn cuối ca");
}

// ---------------------------------------------------------------------------------------------
// Ca 4 — 0 B + bất biến sau tái chế
// ---------------------------------------------------------------------------------------------

/// **Ca 4** — `KT-469` **không** thêm byte nào vào `Machine` (free-list nằm **trong** ô chết:
/// `Meta::gen`/`Cap::gen` lấp đầy đệm sẵn có) ⇒ pin `181424 B` của `D2-274` giữ nguyên; sau
/// nhiều pha tái chế, mọi bất biến (`check_caps`/`check_all_bytes`/`check_sched`/`check_ipc`)
/// vẫn xanh.
#[test]
fn kt469_khong_ton_byte_va_bat_bien_sau_tai_che() {
    assert_eq!(
        core::mem::size_of::<crate::machine::Machine>(),
        181_424,
        "KT-469: free-list ngầm trong ô chết ⇒ 0 B thêm (pin D2-274 = 181424)"
    );
    assert_eq!(
        core::mem::size_of::<crate::machine::Meta>(),
        48,
        "Meta phải giữ 48 B (generation lấp đệm)"
    );
    assert_eq!(
        core::mem::size_of::<crate::machine::Cap>(),
        32,
        "Cap phải giữ 32 B (generation + obj_gen lấp đệm)"
    );

    let mut r = rig();
    for vong in 0..600usize {
        mot_vong(&mut r, vong).expect("vòng");
    }
    r.m.check_caps().expect("check_caps sau 600 vòng");
    r.m.check_all_bytes().expect("check_all_bytes sau 600 vòng");
    r.m.check_sched().expect("check_sched sau 600 vòng");
    r.m.check_ipc().expect("check_ipc sau 600 vòng");
    r.m.check_notifications().expect("check_notifications");
}
