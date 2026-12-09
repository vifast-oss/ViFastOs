// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-469b`** (`D2-335` mục 3, nợ P2 của `KT-469`) — **`CapId` ABA theo Ô CAP**.
//!
//! # Vì sao test này là test **đỏ-trước**
//!
//! `KT-469` đã chặn ABA theo **đối tượng**: [`crate::Cap::obj_gen`] ghi lại thế hệ của ô object
//! lúc cap được tạo, nên một cap "sống sót" trỏ ô object **đã tái chế** bị
//! [`crate::Machine::cap`] từ chối `InvalidCapability`.
//!
//! Nhưng `KT-469` cũng đưa **tái chế ô cap** vào (`caps[]` đầy ⇒ ô chết thấp nhất được cấp lại,
//! [`crate::Cap::gen`] +1). Khi đó một **`CapId` cũ** — giá trị `u32` đã trao cho người gọi
//! (nền tảng/ktest/hàng đợi IPC) — mang **đúng chỉ số ô** vừa được cấp cho một cap **mới**:
//! nếu `CapId` chỉ là chỉ số ô thì `Machine::cap`/`cap_obj`/`drop_root_cap` **không** phân biệt
//! được cap mới với cap cũ ⇒ thao tác bằng `CapId` cũ **âm thầm** chạm cap mới (đúng ABA kinh
//! điển, hậu quả là leo thang quyền hoặc xoá nhầm quyền của người khác).
//!
//! # Ca kiểm
//!
//! | # | Tên | Kiểm |
//! |---|---|---|
//! | 1 | [`kt469b_capid_o_cap_khong_tai_che`] | chưa tái chế ⇒ `CapId` **giữ nguyên** giá trị chỉ số (không đổi ABI/parity) và thao tác đúng |
//! | 2 | [`kt469b_capid_cu_bi_tu_choi_sau_tai_che`] | **ABA**: cap A chết, ô cap được cấp cho cap B **khác object/khác kiểu** ⇒ dùng `CapId` cũ phải `InvalidCapability` **fail-closed** (đỏ-trước: trả object/kiểu của B) |
//! | 3 | [`kt469b_capid_cu_khong_xoa_duoc_cap_moi`] | **quyền hạn**: `drop_root_cap(CapId cũ)` **không** được giết cap mới (đỏ-trước: giết nhầm) |
#![cfg(test)]

extern crate std;

use crate::error::{KError, ObjType, SlotRef};
use crate::machine::{Machine, MAX_CAPS};
use crate::observer::NoopObserver;
use crate::spec::RIGHTS_ALL;
use crate::store::StaticStore;

/// Ảnh sản phẩm: `NoopObserver` (0 B) — ca này kiểm **sổ cái cap**, không kiểm oracle.
type M = Machine<StaticStore, NoopObserver>;

/// Dựng một sổ cái có **hai** CNode harness (2 object) + 1 `Endpoint` (object 3) để cap mới
/// trỏ **object khác** và **kiểu khác** cap cũ — nếu chỉ khác thế hệ object thì `Cap.obj_gen`
/// (đã có từ `KT-469`) sẽ che mất lỗi ABA **theo ô cap**.
fn rig() -> (M, u32, u32, u32) {
    let mut m = M::with_observer(1);
    let c1 = m.add_cnode(8);
    let c2 = m.add_cnode(8);
    let ep = m.add_kernel_object(ObjType::Endpoint);
    (m, c1, c2, ep)
}

/// **Ca 1** — khi bảng cap **chưa** tái chế, `CapId` = đúng chỉ số ô 1-based như `D2-267` B2/B3
/// (giá trị quan sát được **không đổi** ⇒ parity `vifast-sim` và mọi TAP đang in id giữ nguyên),
/// và cap hoạt động bình thường.
#[test]
fn kt469b_capid_o_cap_khong_tai_che() {
    let (mut m, c1, _c2, _ep) = rig();
    let cap_a = m.root_cap(c1);
    assert_eq!(
        cap_a, 1,
        "cap đầu tiên (ô 0) phải có CapId = 1 khi chưa tái chế (giữ nguyên D2-267 B2/B3)"
    );
    m.put_cap(c1, 0, cap_a).expect("cap A vào slot 0");
    assert_eq!(m.cap_at(c1, 0).expect("slot 0 có cap"), cap_a);
    assert_eq!(m.cap_obj(cap_a), Ok(c1));
    assert_eq!(m.cap_kind(cap_a), Ok(ObjType::CNode));
    m.check_caps().expect("bất biến cap ở trạng thái thường");
}

/// **Ca 2 (đỏ-trước)** — ABA **theo ô cap**:
///
/// 1. cap `A` (CNode `c1`) nằm ở ô cap thấp nhất (CapId `1`), đặt trong slot 0 của `c1`;
/// 2. `delete` ⇒ cap A chết, ô cap về free-list (nhưng **chưa** cấp lại: `n_caps` vẫn 1);
/// 3. làm **đầy** `caps[512]` rồi cấp thêm một cap ⇒ ô chết thấp nhất (ô **của A**) được cấp cho
///    cap `B` trỏ `Endpoint` — **object khác, kiểu khác**;
/// 4. dùng lại `CapId` **cũ** của A.
///
/// Trước bản vá (`CapId` chỉ là chỉ số ô): bước 4 trả về object/kiểu của **B** — đúng ABA.
/// Sau bản vá (`CapId` mang thế hệ ô cap): `InvalidCapability` **fail-closed**.
#[test]
fn kt469b_capid_cu_bi_tu_choi_sau_tai_che() {
    let (mut m, c1, c2, ep) = rig();
    // 1) cap A: CNode c1, đặt slot 0 ⇒ CapId = 1 (ô 0).
    let cap_a = m.root_cap(c1);
    m.put_cap(c1, 0, cap_a).expect("cap A vào slot 0");
    assert_eq!(m.cap_obj(cap_a), Ok(c1));
    // 2) delete ⇒ ô cap A chết (free-list ngầm), n_caps vẫn 1.
    m.delete(SlotRef::new(c1, 0)).expect("delete cap A");
    assert_eq!(
        m.cap_obj(cap_a),
        Err(KError::InvalidCapability),
        "cap A đã chết ⇒ thao tác bằng CapId của nó phải bị từ chối"
    );
    assert_eq!(m.cap_count(), 1, "ô cap chết chưa được cấp lại");
    // 3) làm đầy bảng cap rồi cấp thêm ⇒ ô chết **thấp nhất** (ô của A = ô 0) được tái chế.
    while m.cap_count() < MAX_CAPS {
        let _ = m.push_cap(c2, ObjType::CNode, None, RIGHTS_ALL, None);
    }
    let cap_b = m.push_cap(ep, ObjType::Endpoint, None, RIGHTS_ALL, None);
    assert_eq!(m.cap_count(), MAX_CAPS, "bảng cap phải đầy (đã tái chế)");
    assert_eq!(
        m.cap_obj(cap_b),
        Ok(ep),
        "cap B (cap mới ở ô vừa tái chế) phải sống và trỏ Endpoint"
    );
    // 4) **ĐỎ-TRƯỚC**: `CapId` cũ của A **không** được trúng cap B.
    assert_eq!(
        m.cap_obj(cap_a),
        Err(KError::InvalidCapability),
        "KT-469b: CapId cũ (ô cap đã tái chế) phải bị từ chối fail-closed — nếu trả Ok({ep}) \
         thì đó là ABA theo ô cap"
    );
    assert_eq!(
        m.cap_kind(cap_a),
        Err(KError::InvalidCapability),
        "KT-469b: không được trả kiểu của cap mới (Endpoint) cho CapId cũ"
    );
    assert_ne!(
        cap_a, cap_b,
        "KT-469b: CapId của cap mới phải KHÁC CapId cũ (nếu bằng nhau thì hai cap khác nhau \
         dùng chung một danh tính)"
    );
    // Cap mới vẫn dùng được bình thường ⇒ bản vá không phá cap thật.
    assert_eq!(m.cap_kind(cap_b), Ok(ObjType::Endpoint));
    m.check_caps().expect("bất biến cap sau tái chế ô cap");
}

/// **Ca 3 (đỏ-trước)** — **hậu quả quyền hạn**: `drop_root_cap` bằng `CapId` **cũ** không được
/// giết cap **mới** ở ô tái chế (đỏ-trước: giết nhầm rồi cap B chết ⇒ mọi người dùng B mất
/// quyền). Sau bản vá: `InvalidCapability`, cap B **nguyên vẹn**.
#[test]
fn kt469b_capid_cu_khong_xoa_duoc_cap_moi() {
    let (mut m, c1, c2, ep) = rig();
    let cap_a = m.root_cap(c1);
    m.put_cap(c1, 0, cap_a).expect("cap A vào slot 0");
    m.delete(SlotRef::new(c1, 0)).expect("delete cap A");
    while m.cap_count() < MAX_CAPS {
        let _ = m.push_cap(c2, ObjType::CNode, None, RIGHTS_ALL, None);
    }
    let cap_b = m.push_cap(ep, ObjType::Endpoint, None, RIGHTS_ALL, None);
    assert_eq!(m.cap_obj(cap_b), Ok(ep));
    // Cap B là cap **handle** (không nằm trong slot) ⇒ `drop_root_cap` hợp lệ cho B, nhưng
    // tuyệt đối **không** được nhận `CapId` cũ của A.
    assert_eq!(
        m.drop_root_cap(cap_a),
        Err(KError::InvalidCapability),
        "KT-469b: CapId cũ không được có quyền xoá cap mới (leo thang/xoá nhầm quyền)"
    );
    assert_eq!(
        m.cap_obj(cap_b),
        Ok(ep),
        "cap mới phải còn sống sau khi thao tác bằng CapId cũ"
    );
    // Bản thân cap B vẫn xoá được bằng **đúng** CapId của nó.
    m.drop_root_cap(cap_b)
        .expect("drop_root_cap bằng CapId đúng");
    assert_eq!(m.cap_obj(cap_b), Err(KError::InvalidCapability));
    m.check_caps().expect("bất biến cap sau ca quyền hạn");
}

/// **Ca 4 — test bảo vệ bất biến `check_caps`** (răng cho "slot chứa cap thế hệ cũ"): một
/// **word slot** còn giữ `CapId` của ô cap **đã tái chế** là trạng thái ABA **trong sổ cái**
/// (slot trỏ cap cũ trong khi ô đã cấp cho cap mới). `check_caps` phải **đỏ** với thông điệp
/// thế hệ — trước `KT-469b` bất biến này **không tồn tại** (vì `CapId` không có thế hệ).
#[test]
fn kt469b_check_caps_bat_slot_the_he_cu() {
    let (mut m, c1, c2, ep) = rig();
    let cap_a = m.root_cap(c1);
    m.put_cap(c1, 0, cap_a).expect("cap A vào slot 0");
    m.delete(SlotRef::new(c1, 0)).expect("delete cap A");
    while m.cap_count() < MAX_CAPS {
        let _ = m.push_cap(c2, ObjType::CNode, None, RIGHTS_ALL, None);
    }
    let cap_b = m.push_cap(ep, ObjType::Endpoint, None, RIGHTS_ALL, None);
    assert_eq!(m.cap_obj(cap_b), Ok(ep));
    // Giả lập **word slot cũ** (chưa được dọn) trỏ cap A ở ô vừa tái chế: ghi thẳng word như
    // một `CNode.SetSlot` sót lại. Đây đúng trạng thái mà bản vá phải phát hiện.
    m.cnode_set_slot(c1, 0, Some(cap_a))
        .expect("ghi word slot cũ (giả lập)");
    let loi = m.check_caps().expect_err("check_caps phải đỏ");
    let msg = std::format!("{loi}");
    assert!(
        msg.contains("the he cu"),
        "check_caps phải báo 'slot chua cap the he cu', đo được: {msg}"
    );
    // Dọn về trạng thái hợp lệ: xoá word cũ ⇒ bất biến xanh lại.
    m.cnode_set_slot(c1, 0, None).expect("dọn word slot");
    m.check_caps().expect("bất biến xanh sau khi dọn word cũ");
}

/// **Ca 5 — biên `GENERAL_MAX_CAPS = 1.024`** (răng cho `CAP_IDX_BITS = 11`): mô hình **General**
/// có bảng cap **1.024 ô** ⇒ `CapId` 1-based tới **1.024**. Nếu trường chỉ số trong `CapId` hẹp
/// hơn (vd. 10 bit như mô hình Mission) thì ô **cuối** bị **cắt bit** ⇒ `CapId` của nó trỏ nhầm
/// ô 0 ⇒ hoặc `InvalidCapability` oan, hoặc ABA. Ca này ép ô **1.024** chết rồi tái chế **đúng ô
/// đó** (ô chết duy nhất) và đòi `cap_obj` trả đúng object.
#[test]
fn kt469b_bien_o_cap_cuoi_cua_general() {
    extern crate std;
    use crate::store::{UntypedStore, GENERAL_MAX_CAPS};

    // `Machine<UntypedStore>` lớn hơn 1 MiB ⇒ chạy trên luồng có stack lớn (khuôn `kt410`).
    std::thread::Builder::new()
        .stack_size(32 << 20)
        .spawn(|| {
            type G = Machine<UntypedStore, NoopObserver>;
            let mut m = G::with_observer(1);
            let c = m.add_cnode(8);
            let ep = m.add_kernel_object(ObjType::Endpoint);
            // Làm đầy tới **đúng** `GENERAL_MAX_CAPS` ô cap (ô cuối = chỉ số 1.024).
            while m.cap_count() < GENERAL_MAX_CAPS {
                let _ = m.push_cap(c, ObjType::CNode, None, RIGHTS_ALL, None);
            }
            assert_eq!(m.cap_count(), GENERAL_MAX_CAPS);
            // Cap ở ô **cuối** (1-based = 1.024): giết rồi tái chế đúng ô đó.
            let cuoi = crate::error::cap_new(GENERAL_MAX_CAPS, 0);
            assert_eq!(
                crate::error::cap_idx(cuoi),
                GENERAL_MAX_CAPS,
                "11 bit phải biểu diễn được chỉ số ô 1.024 (mô hình General)"
            );
            m.drop_root_cap(cuoi).expect("cap handle ô cuối xoá được");
            let moi = m.push_cap(ep, ObjType::Endpoint, None, RIGHTS_ALL, None);
            assert_eq!(
                crate::error::cap_idx(moi),
                GENERAL_MAX_CAPS,
                "ô chết duy nhất là ô cuối ⇒ cap mới phải vào đúng ô 1.024"
            );
            assert_eq!(
                m.cap_obj(moi),
                Ok(ep),
                "CapId ô 1.024 (thế hệ 1) phải trỏ đúng Endpoint — cắt bit là alias ô 0"
            );
            assert_eq!(
                m.cap_obj(cuoi),
                Err(KError::InvalidCapability),
                "CapId cũ của ô 1.024 phải bị từ chối sau tái chế"
            );
            m.check_caps().expect("bất biến cap ở biên General");
        })
        .expect("spawn luồng stack lớn")
        .join()
        .expect("ca General không panic");
}
