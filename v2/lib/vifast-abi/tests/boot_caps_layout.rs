// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-417 hardening (F3) + KT-420b** — ghim hợp đồng **bố cục byte** của `BootCapLayout` v2
//! (`#[repr(C)]`, `D2-264` mục 4), sinh từ `spec/abi.toml [boot_caps]` bởi
//! `v2/tools/vifast-gen/gen.py`.
//!
//! `boot_abi = 2` là lời hứa ABI với kimage/người nạp: `size_of`, `align_of` và **offset của
//! từng trường** phải đúng thứ tự `BOOT_CAPS_SELF_ORDER` = `self_tcb` → `self_cspace` → `ns_ep`
//! (đúng thứ tự `gen.py` phát ra). Bản v2 **chỉ còn 3 trường `u16`** (`self` cap): 17 `EP_*` đã
//! `rời` bố cục boot theo PA (a) Ratchet Sunset — chúng vẫn ở `proc_abi.rs` dưới nhãn
//! `// LEGACY (KT-420b)` và được `check-boot-abi.py` canh, **không** nằm trong struct này.
//!
//! **TRIPWIRE `boot_abi` 2 → 3**: đổi bố cục (thêm/bớt/đảo trường) — hoặc cần thêm một cap thứ 4
//! lúc boot (vd. cap trang cho `PageSource`) — **BẮT BUỘC** bump `[boot_caps].boot_abi` lên **3**
//! rồi mới sửa số kỳ vọng ở đây. Test cố ý đỏ khi bố cục đổi mà `boot_abi` không đổi; **cấm**
//! nhét trường "để dành" để giữ `boot_abi = 2`.
//!
//! Số kỳ vọng là **số thật** của `generated.rs` (rustc 1.100.0), không phải ước lượng.

use core::mem::{align_of, offset_of, size_of};

use vifast_abi::{BootCapLayout, BOOT_ABI, BOOT_CAPS, BOOT_CAPS_NONE_CSPACE};

#[test]
fn boot_abi_2_va_sentinel_duoc_ghim() {
    // `boot_abi` là khoá RIÊNG của hợp đồng boot, độc lập `abi_version` (D2-261 §B.0).
    // Đổi bố cục bên dưới mà không bump hằng này là **phá ABI**.
    assert_eq!(
        BOOT_ABI, 2,
        "đổi bố cục BootCapLayout ⇒ phải bump boot_abi (2 → 3)"
    );
    assert_eq!(BOOT_CAPS_NONE_CSPACE, 0xFFFF);
}

#[test]
fn boot_cap_layout_tripwire_3_truong_6_byte() {
    // Tripwire **2 → 3**: 3 trường `u16` liền nhau = 6 B, align 2 (không đệm cuối). Thêm trường
    // thứ tư (4 × u16 = 8 B) ⇒ test này đỏ **cùng lúc** với `BOOT_ABI`, buộc bump `boot_abi = 3`.
    assert_eq!(size_of::<BootCapLayout>(), 6);
    assert_eq!(align_of::<BootCapLayout>(), 2);
    assert_eq!(
        size_of::<BootCapLayout>() / size_of::<u16>(),
        3,
        "đúng 3 trường u16"
    );
}

#[test]
fn boot_cap_layout_offset_self() {
    // BOOT_CAPS_SELF_ORDER — self_tcb, self_cspace, ns_ep: liền nhau từ 0, bước 2.
    assert_eq!(offset_of!(BootCapLayout, self_tcb), 0);
    assert_eq!(offset_of!(BootCapLayout, self_cspace), 2);
    assert_eq!(offset_of!(BootCapLayout, ns_ep), 4);
}

#[test]
fn boot_caps_profile_doc_khoi_tao_cung_boc_cuc() {
    // **Một** profile là **giá trị** của cùng kiểu: đọc lại qua struct để bắt lệch kiểu/khởi tạo.
    let caps = BOOT_CAPS;
    assert_eq!(caps.self_tcb, 10); // proc_abi.rs TCB_SLOT_SELF
    assert_eq!(caps.self_cspace, 20); // proc_abi.rs SLOT_CSPACE
    assert_eq!(caps.ns_ep, 28); // proc_abi.rs NS_EP
}

#[test]
fn boot_caps_profile_ba_truong_trong_dai_hop_le_va_phan_biet() {
    // Cap boot là **slot hợp lệ** của cspace: `1..=0xFFFE` — `0` = `CS_SELF` (không cấp bằng cap
    // boot), `0xFFFF` = sentinel "vắng" (`BOOT_CAPS_NONE_CSPACE`). Ba trường phải **phân biệt**:
    // hai cap cùng một ô là bố cục hỏng (U-mode sẽ đọc/ghi nhầm cap) — đúng lớp lỗi mà
    // `check-boot-abi.py` canh ở phía kernel (`NS_EP` không trùng slot `EP_*`).
    let caps = [BOOT_CAPS.self_tcb, BOOT_CAPS.self_cspace, BOOT_CAPS.ns_ep];
    assert_eq!(caps.len(), 3, "BootCapLayout có đúng 3 cap boot");
    for (name, value) in ["self_tcb", "self_cspace", "ns_ep"].iter().zip(caps) {
        assert!(
            value >= 1 && value < BOOT_CAPS_NONE_CSPACE,
            "{name} = {value} ngoài 1..=0xFFFE (0 = CS_SELF, 0xFFFF = sentinel vắng)"
        );
    }
    assert_ne!(caps[0], caps[1], "self_tcb và self_cspace trùng slot");
    assert_ne!(caps[0], caps[2], "self_tcb và ns_ep trùng slot");
    assert_ne!(caps[1], caps[2], "self_cspace và ns_ep trùng slot");
}

#[test]
fn boot_cap_layout_lien_tung_khong_co_dem() {
    // Bố cục là **3 × u16 liền nhau**: offset cách đều 2 B, căn theo `align_of`, và trường cuối
    // kết thúc **đúng** cuối struct ⇒ **không** byte đệm nào giữa/cuối (nếu ai đổi kiểu, chèn
    // trường lạ hoặc thêm trường thứ 4 thì độ dài/offset lệch ⇒ đỏ, kèm tripwire 2 → 3).
    let offs = [
        offset_of!(BootCapLayout, self_tcb),
        offset_of!(BootCapLayout, self_cspace),
        offset_of!(BootCapLayout, ns_ep),
    ];
    for (index, off) in offs.iter().enumerate() {
        assert_eq!(
            *off,
            index * 2,
            "trường thứ {index} phải ở offset {}",
            index * 2
        );
        assert_eq!(
            *off % align_of::<BootCapLayout>(),
            0,
            "offset {off} lệch căn"
        );
    }
    assert_eq!(
        offs[2] + 2,
        size_of::<BootCapLayout>(),
        "trường cuối phải kết thúc đúng cuối struct (0 byte đệm)"
    );
}
