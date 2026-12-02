// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-417 hardening (F3) + KT-420b + `KT-420e`** — ghim hợp đồng **bố cục byte** của
//! `BootCapLayout` **v3** (`#[repr(C)]`, `D2-264` mục 4 / `D2-274` §2), sinh từ
//! `spec/abi.toml [boot_caps]` bởi `v2/tools/vifast-gen/gen.py`.
//!
//! `boot_abi = 3` là lời hứa ABI với kimage/người nạp: `size_of`, `align_of` và **offset của
//! từng trường** phải đúng thứ tự `BOOT_CAPS_SELF_ORDER` = `self_tcb` → `self_cspace` → `ns_ep`
//! → `self_vspace` → `ram_untyped` → `irq_ctrl` → `pci_ecam` → `pci_mmio` (đúng thứ tự `gen.py`
//! phát ra). Bản **v3** có **8 trường `u16` liền nhau = 16 B, align 2, 0 byte đệm**: 17 `EP_*`
//! vẫn `rời` bố cục boot theo PA (a) Ratchet Sunset (ở `proc_abi.rs` dưới nhãn `// LEGACY`).
//!
//! **TRIPWIRE `boot_abi` 3 → 4**: đổi bố cục (thêm/bớt/đảo trường) — hoặc cần thêm một cap thứ
//! 9 lúc boot — **BẮT BUỘC** bump `[boot_caps].boot_abi` lên **4** rồi mới sửa số kỳ vọng ở đây.
//! Test cố ý đỏ khi bố cục đổi mà `boot_abi` không đổi; **cấm** nhét trường "để dành" để giữ
//! `boot_abi = 3`.
//!
//! Số kỳ vọng là **số thật** của `generated.rs` (rustc 1.100.0), không phải ước lượng.

use core::mem::{align_of, offset_of, size_of};

use vifast_abi::{BootCapLayout, BOOT_ABI, BOOT_CAPS, BOOT_CAPS_NONE_CSPACE};

/// Thứ tự trường của bố cục v3 — **hợp đồng ABI**, không phải chi tiết cài đặt.
const ORDER: [&str; 8] = [
    "self_tcb",
    "self_cspace",
    "ns_ep",
    "self_vspace",
    "ram_untyped",
    "irq_ctrl",
    "pci_ecam",
    "pci_mmio",
];

/// Giá trị slot kỳ vọng (cùng nguồn `proc_abi.rs` — `check_abi.py`/`check-boot-abi.py` đối chiếu).
const SELF: [(u16, &str); 8] = [
    (10, "self_tcb"),    // proc_abi.rs TCB_SLOT_SELF
    (20, "self_cspace"), // proc_abi.rs SLOT_CSPACE
    (28, "ns_ep"),       // proc_abi.rs NS_EP
    (35, "self_vspace"), // proc_abi.rs SELF_VSPACE
    (36, "ram_untyped"), // proc_abi.rs RAM_UNTYPED_SLOT
    (37, "irq_ctrl"),    // proc_abi.rs IRQ_CTRL_SLOT
    (38, "pci_ecam"),    // proc_abi.rs PCI_ECAM_SLOT
    (39, "pci_mmio"),    // proc_abi.rs PCI_MMIO_SLOT
];

/// Đọc **đúng** offset của từng trường bằng `offset_of!` (không suy từ thứ tự viết tay).
fn offsets() -> [usize; 8] {
    [
        offset_of!(BootCapLayout, self_tcb),
        offset_of!(BootCapLayout, self_cspace),
        offset_of!(BootCapLayout, ns_ep),
        offset_of!(BootCapLayout, self_vspace),
        offset_of!(BootCapLayout, ram_untyped),
        offset_of!(BootCapLayout, irq_ctrl),
        offset_of!(BootCapLayout, pci_ecam),
        offset_of!(BootCapLayout, pci_mmio),
    ]
}

#[test]
fn boot_abi_3_va_sentinel_duoc_ghim() {
    // `boot_abi` là khoá RIÊNG của hợp đồng boot, độc lập `abi_version` (D2-261 §B.0).
    // Đổi bố cục bên dưới mà không bump hằng này là **phá ABI**.
    assert_eq!(
        BOOT_ABI, 3,
        "đổi bố cục BootCapLayout ⇒ phải bump boot_abi (3 → 4)"
    );
    assert_eq!(BOOT_CAPS_NONE_CSPACE, 0xFFFF);
}

#[test]
fn boot_cap_layout_tripwire_8_truong_16_byte() {
    // Tripwire **3 → 4**: 8 trường `u16` liền nhau = 16 B, align 2 (không đệm cuối). Thêm trường
    // thứ chín (9 × u16 = 18 B) ⇒ test này đỏ **cùng lúc** với `BOOT_ABI`, buộc bump 3 → 4.
    assert_eq!(size_of::<BootCapLayout>(), 16);
    assert_eq!(align_of::<BootCapLayout>(), 2);
    assert_eq!(
        size_of::<BootCapLayout>() / size_of::<u16>(),
        8,
        "đúng 8 trường u16"
    );
}

#[test]
fn boot_cap_layout_offset_self() {
    // BOOT_CAPS_SELF_ORDER — 8 trường `u16` liền nhau từ 0, bước 2 (bảng offset tuyệt đối).
    let want = [0usize, 2, 4, 6, 8, 10, 12, 14];
    assert_eq!(offsets(), want, "offset 8 trường boot caps lệch hợp đồng");
    assert_eq!(offsets().len(), ORDER.len());
}

#[test]
fn boot_caps_profile_doc_khoi_tao_cung_boc_cuc() {
    // **Một** profile là **giá trị** của cùng kiểu: đọc lại qua struct để bắt lệch kiểu/khởi tạo.
    let caps = BOOT_CAPS;
    assert_eq!(caps.self_tcb, 10);
    assert_eq!(caps.self_cspace, 20);
    assert_eq!(caps.ns_ep, 28);
    assert_eq!(caps.self_vspace, 35);
    assert_eq!(caps.ram_untyped, 36);
    assert_eq!(caps.irq_ctrl, 37);
    assert_eq!(caps.pci_ecam, 38);
    assert_eq!(caps.pci_mmio, 39);
}

#[test]
fn boot_caps_profile_tam_truong_trong_dai_hop_le_va_phan_biet() {
    // Cap boot là **slot hợp lệ** của cspace: `1..=0xFFFE` — `0` = `CS_SELF` (không cấp bằng cap
    // boot), `0xFFFF` = sentinel "vắng" (`BOOT_CAPS_NONE_CSPACE`). Tám trường phải **phân biệt**:
    // hai cap cùng một ô là bố cục hỏng (U-mode sẽ đọc/ghi nhầm cap) — đúng lớp lỗi mà
    // `check-boot-abi.py` canh ở phía kernel (`CSPACE_SLOTS` không trùng).
    let caps = [
        BOOT_CAPS.self_tcb,
        BOOT_CAPS.self_cspace,
        BOOT_CAPS.ns_ep,
        BOOT_CAPS.self_vspace,
        BOOT_CAPS.ram_untyped,
        BOOT_CAPS.irq_ctrl,
        BOOT_CAPS.pci_ecam,
        BOOT_CAPS.pci_mmio,
    ];
    assert_eq!(caps.len(), 8, "BootCapLayout có đúng 8 cap boot");
    for (name, value) in ORDER.iter().zip(caps) {
        assert!(
            (1..BOOT_CAPS_NONE_CSPACE).contains(&value),
            "{name} = {value} ngoài 1..=0xFFFE (0 = CS_SELF, 0xFFFF = sentinel vắng)"
        );
        assert_eq!(value, SELF[ORDER.iter().position(|n| n == name).unwrap()].0);
    }
    for i in 0..caps.len() {
        for j in (i + 1)..caps.len() {
            assert_ne!(
                caps[i], caps[j],
                "{} và {} trùng slot {}",
                ORDER[i], ORDER[j], caps[i]
            );
        }
    }
}

#[test]
fn boot_cap_layout_lien_tung_khong_co_dem() {
    // Bố cục là **8 × u16 liền nhau**: offset cách đều 2 B, căn theo `align_of`, và trường cuối
    // kết thúc **đúng** cuối struct ⇒ **không** byte đệm nào giữa/cuối (nếu ai đổi kiểu, chèn
    // trường lạ hoặc thêm trường thứ 9 thì độ dài/offset lệch ⇒ đỏ, kèm tripwire 3 → 4).
    let offs = offsets();
    for (index, off) in offs.iter().enumerate() {
        assert_eq!(
            *off,
            index * 2,
            "trường thứ {index} ({}) phải ở offset {}",
            ORDER[index],
            index * 2
        );
        assert_eq!(
            *off % align_of::<BootCapLayout>(),
            0,
            "offset {off} lệch căn"
        );
    }
    assert_eq!(
        offs[7] + 2,
        size_of::<BootCapLayout>(),
        "trường cuối phải kết thúc đúng cuối struct (0 byte đệm)"
    );
}

#[test]
fn boot_caps_theo_thu_tu_boot_caps_self_order() {
    // Thứ tự trường trong `generated.rs` (thứ tự khai báo, đọc bằng `offset_of!`) phải **đúng**
    // `BOOT_CAPS_SELF_ORDER` của `gen.py` — đảo hai trường là U-mode đọc cap sai ô dù `size_of`
    // không đổi (lỗi im lặng mà tripwire kích thước **không** bắt được).
    let offs = offsets();
    let mut sorted = offs;
    sorted.sort_unstable();
    assert_eq!(
        sorted, offs,
        "thứ tự khai báo trường phải tăng dần theo offset"
    );
}
