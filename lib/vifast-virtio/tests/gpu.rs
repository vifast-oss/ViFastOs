// SPDX-License-Identifier: MIT OR Apache-2.0
//! KT-263 — test host cho **logic thuần** của virtio-gpu 2D (không phần cứng, không `unsafe`).
//!
//! Bốn nhóm: (A) device id/feature/`virtio_gpu_config`; (B) **mã hoá byte-exact** sáu lệnh 2D và
//! giải mã `resp_display_info`; (C) **font 8×8** ASCII 32..126; (D) **vẽ** `fill_rect`/`draw_text`
//! kèm **ca âm** (rect vượt biên, `stride` sai, đệm ngắn, glyph ngoài ASCII).
//!
//! Mọi kỳ vọng byte ở đây là **offset theo spec 1.2 §5.7**, không phải "chép lại output của code":
//! một trường lệch chỗ ⇒ test đỏ trước khi lệnh sai tới QEMU.

use vifast_virtio::gpu::{
    bgra, decode_config, draw_text, draw_text16, fb_bytes, fill_rect, get_pixel, glyph, glyph16,
    glyph16_or_fallback, glyph16_pixel, glyph16_supported, glyph_pixel, glyph_supported,
    is_error_response, is_ok_response, is_virtio_gpu, negotiated_features, pages_for, put_pixel,
    resource_ok, resp_error_name, text16_height, text16_width, text_height, text_width, CtrlHdr,
    DisplayOne, DrawError, GpuConfig, MemEntry, Rect, ResourceAttachBacking, ResourceCreate2d,
    ResourceFlush, RespDisplayInfo, SetScanout, TransferToHost2d, BYTES_PER_PIXEL, COLOR_BLACK,
    COLOR_BLUE, COLOR_GREEN, COLOR_RED, COLOR_WHITE, CTRL_HDR_BYTES, FONT_COUNT, FONT_FIRST,
    FONT_LAST, GLYPH16_H, GLYPH16_W, GLYPH_BYTES, GLYPH_H, GLYPH_W, GPU_CONFIG_BYTES, MAX_SCANOUTS,
    MEM_ENTRY_BYTES, Q_CONTROL, Q_CURSOR, RECT_BYTES, RESOURCE_ATTACH_BACKING_BYTES,
    RESOURCE_CREATE_2D_BYTES, RESOURCE_FLUSH_BYTES, RESP_DISPLAY_INFO_BYTES, SET_SCANOUT_BYTES,
    TRANSFER_TO_HOST_2D_BYTES, VIRTIO_GPU_CMD_GET_DISPLAY_INFO,
    VIRTIO_GPU_CMD_RESOURCE_ATTACH_BACKING, VIRTIO_GPU_CMD_RESOURCE_CREATE_2D,
    VIRTIO_GPU_CMD_RESOURCE_FLUSH, VIRTIO_GPU_CMD_SET_SCANOUT, VIRTIO_GPU_CMD_TRANSFER_TO_HOST_2D,
    VIRTIO_GPU_FORMAT_B8G8R8A8_UNORM, VIRTIO_GPU_F_CONTEXT_INIT, VIRTIO_GPU_F_EDID,
    VIRTIO_GPU_F_RESOURCE_BLOB, VIRTIO_GPU_F_RESOURCE_UUID, VIRTIO_GPU_F_VIRGL, VIRTIO_GPU_MODERN,
    VIRTIO_GPU_RESP_ERR_INVALID_PARAMETER, VIRTIO_GPU_RESP_ERR_INVALID_RESOURCE_ID,
    VIRTIO_GPU_RESP_ERR_INVALID_SCANOUT_ID, VIRTIO_GPU_RESP_ERR_OUT_OF_MEMORY,
    VIRTIO_GPU_RESP_ERR_UNSPEC, VIRTIO_GPU_RESP_OK_DISPLAY_INFO, VIRTIO_GPU_RESP_OK_NODATA,
    VIRTIO_GPU_TRANSITIONAL,
};
use vifast_virtio::pci::{VirtioKind, VENDOR_VIRTIO};

// ---------------------------------------------------------------- A) device id / feature / config

#[test]
fn device_id_va_kind_gpu() {
    assert_eq!(VIRTIO_GPU_MODERN, 0x1050);
    assert_eq!(VIRTIO_GPU_TRANSITIONAL, 0x1010);
    assert!(is_virtio_gpu(VENDOR_VIRTIO, 0x1050));
    assert!(is_virtio_gpu(VENDOR_VIRTIO, 0x1010));
    // Ca âm: vendor lạ, device của thiết bị khác, device rác.
    assert!(!is_virtio_gpu(0x1234, 0x1050));
    assert!(!is_virtio_gpu(VENDOR_VIRTIO, 0x1000));
    assert!(!is_virtio_gpu(VENDOR_VIRTIO, 0x1012));
    assert!(!is_virtio_gpu(VENDOR_VIRTIO, 0x0000));
    assert_eq!(VirtioKind::Gpu.name(), "gpu");
    assert!(VirtioKind::Gpu.matches(VENDOR_VIRTIO, 0x1050));
    assert!(VirtioKind::Gpu.matches(VENDOR_VIRTIO, 0x1010));
    assert!(!VirtioKind::Gpu.matches(VENDOR_VIRTIO, 0x1041));
    // Không loại nào khác nhận id của gpu (một id không thuộc hai driver).
    for kind in [
        VirtioKind::Blk,
        VirtioKind::Console,
        VirtioKind::Net,
        VirtioKind::Input,
    ] {
        assert!(!kind.matches(VENDOR_VIRTIO, 0x1050), "{kind:?}");
        assert!(!kind.matches(VENDOR_VIRTIO, 0x1010), "{kind:?}");
    }
}

#[test]
fn feature_chi_version_1() {
    // Thiết bị báo **mọi** feature GPU ⇒ driver vẫn chỉ chọn VERSION_1 (bit 32).
    let all = (1u64 << VIRTIO_GPU_F_VIRGL)
        | (1u64 << VIRTIO_GPU_F_EDID)
        | (1u64 << VIRTIO_GPU_F_RESOURCE_UUID)
        | (1u64 << VIRTIO_GPU_F_RESOURCE_BLOB)
        | (1u64 << VIRTIO_GPU_F_CONTEXT_INIT)
        | (1u64 << 32);
    assert_eq!(negotiated_features(all), 1u64 << 32);
    assert_eq!(negotiated_features(0), 1u64 << 32);
    // Bit 0 (VIRGL) **không** được bật dù thiết bị có.
    assert_eq!(negotiated_features(all) & 1, 0);
}

#[test]
fn gpu_config_giai_ma() {
    let mut raw = [0u8; GPU_CONFIG_BYTES];
    raw[0..4].copy_from_slice(&0x0000_0003u32.to_le_bytes());
    raw[4..8].copy_from_slice(&0x0000_0001u32.to_le_bytes());
    raw[8..12].copy_from_slice(&1u32.to_le_bytes());
    raw[12..16].copy_from_slice(&0u32.to_le_bytes());
    let config = decode_config(&raw).expect("16 byte phải giải mã được");
    assert_eq!(
        config,
        GpuConfig {
            events_read: 3,
            events_clear: 1,
            num_scanouts: 1,
            num_capsets: 0,
        }
    );
    // Ca âm: thiếu một byte ⇒ `None`, không đoán.
    assert_eq!(decode_config(&raw[..GPU_CONFIG_BYTES - 1]), None);
    assert_eq!(decode_config(&[]), None);
}

// ---------------------------------------------------------------- B) mã hoá lệnh byte-exact

#[test]
fn ctrl_hdr_encode_byte_exact() {
    let hdr = CtrlHdr {
        type_: 0x0105,
        flags: 1,
        fence_id: 0x1122_3344_5566_7788,
        ctx_id: 2,
    };
    let bytes = hdr.encode();
    assert_eq!(bytes.len(), CTRL_HDR_BYTES);
    assert_eq!(bytes.len(), 24);
    assert_eq!(&bytes[0..4], &[0x05, 0x01, 0x00, 0x00], "type @0");
    assert_eq!(&bytes[4..8], &[0x01, 0x00, 0x00, 0x00], "flags @4");
    assert_eq!(
        &bytes[8..16],
        &[0x88, 0x77, 0x66, 0x55, 0x44, 0x33, 0x22, 0x11],
        "fence_id @8"
    );
    assert_eq!(&bytes[16..20], &[0x02, 0x00, 0x00, 0x00], "ctx_id @16");
    assert_eq!(&bytes[20..24], &[0, 0, 0, 0], "padding @20");
}

#[test]
fn ctrl_hdr_parse_roundtrip_va_ngan() {
    let hdr = CtrlHdr {
        type_: VIRTIO_GPU_RESP_OK_DISPLAY_INFO,
        flags: 0,
        fence_id: 0xdead_beef,
        ctx_id: 7,
    };
    assert_eq!(CtrlHdr::parse(&hdr.encode()), Some(hdr));
    assert_eq!(CtrlHdr::parse(&[0u8; CTRL_HDR_BYTES - 1]), None);
    assert_eq!(CtrlHdr::parse(&[]), None);
    assert_eq!(CtrlHdr::new(0x0100).type_, 0x0100);
    assert_eq!(CtrlHdr::new(0x0100).flags, 0);
    assert_eq!(CtrlHdr::new(0x0100).fence_id, 0);
    assert_eq!(CtrlHdr::new(0x0100).ctx_id, 0);
}

#[test]
fn rect_encode_byte_exact() {
    let rect = Rect::new(3, 5, 640, 480);
    let bytes = rect.encode();
    assert_eq!(bytes.len(), RECT_BYTES);
    assert_eq!(&bytes[0..4], &[0x03, 0x00, 0x00, 0x00], "x @0");
    assert_eq!(&bytes[4..8], &[0x05, 0x00, 0x00, 0x00], "y @4");
    assert_eq!(&bytes[8..12], &[0x80, 0x02, 0x00, 0x00], "width @8");
    assert_eq!(&bytes[12..16], &[0xe0, 0x01, 0x00, 0x00], "height @12");
    assert_eq!(Rect::parse(&bytes), Some(rect));
    assert_eq!(Rect::parse(&bytes[..RECT_BYTES - 1]), None);
}

#[test]
fn rect_tien_ich_bien() {
    let full = Rect::full(640, 480);
    assert_eq!(full, Rect::new(0, 0, 640, 480));
    assert_eq!(full.right(), 640);
    assert_eq!(full.bottom(), 480);
    assert!(!full.is_empty());
    assert!(Rect::new(0, 0, 0, 10).is_empty());
    assert!(Rect::new(0, 0, 10, 0).is_empty());
    // Bão hoà: không tràn `u32` khi cộng.
    assert_eq!(Rect::new(u32::MAX, 0, 10, 10).right(), u32::MAX);
    assert_eq!(Rect::new(0, u32::MAX, 10, 10).bottom(), u32::MAX);
}

#[test]
fn rect_byte_offset_trong_backing() {
    // `TRANSFER_TO_HOST_2D.offset` là offset byte của **pixel đầu** `rect` trong backing, không
    // phải 0: QEMU đọc từng hàng tại `offset + stride * h` (hw/display/virtio-gpu.c). Gửi 0 cho
    // một rect lệch gốc ⇒ thiết bị chép **hàng 0** của backing vào `rect.y` ⇒ chữ hiện lệch đúng
    // `(rect.x, rect.y)` pixel — lỗi KT-271 đã đo được trên PPM trước khi vá.
    let stride = 640 * BYTES_PER_PIXEL;
    let stride64 = stride as u64;
    assert_eq!(Rect::full(640, 480).byte_offset(stride), 0);
    assert_eq!(
        Rect::new(8, 8, 88, 24).byte_offset(stride),
        8 * stride64 + 8 * 4
    );
    assert_eq!(Rect::new(0, 7, 640, 3).byte_offset(stride), 7 * stride64);
    assert_eq!(
        Rect::new(639, 479, 1, 1).byte_offset(stride),
        479 * stride64 + 639 * 4
    );
    // `stride` khác `width * 4` (đệm hàng) vẫn tính đúng theo `stride`.
    assert_eq!(Rect::new(2, 3, 1, 1).byte_offset(4096), 3 * 4096 + 8);
}

#[test]
fn resource_create_2d_encode_byte_exact() {
    let cmd = ResourceCreate2d::new(1, VIRTIO_GPU_FORMAT_B8G8R8A8_UNORM, 640, 480);
    let bytes = cmd.encode();
    assert_eq!(bytes.len(), RESOURCE_CREATE_2D_BYTES);
    assert_eq!(bytes.len(), 40);
    assert_eq!(
        &bytes[0..4],
        &VIRTIO_GPU_CMD_RESOURCE_CREATE_2D.to_le_bytes(),
        "type @0"
    );
    assert_eq!(&bytes[4..24], &[0u8; 20], "flags/fence/ctx/padding = 0");
    assert_eq!(&bytes[24..28], &[0x01, 0x00, 0x00, 0x00], "resource_id @24");
    assert_eq!(&bytes[28..32], &[0x01, 0x00, 0x00, 0x00], "format @28");
    assert_eq!(&bytes[32..36], &[0x80, 0x02, 0x00, 0x00], "width @32");
    assert_eq!(&bytes[36..40], &[0xe0, 0x01, 0x00, 0x00], "height @36");
    assert_eq!(ResourceCreate2d::parse(&bytes), Some(cmd));
    assert_eq!(ResourceCreate2d::parse(&bytes[..39]), None);
}

#[test]
fn set_scanout_encode_byte_exact() {
    let cmd = SetScanout::new(0, 1, Rect::full(640, 480));
    let bytes = cmd.encode();
    assert_eq!(bytes.len(), SET_SCANOUT_BYTES);
    assert_eq!(bytes.len(), 48);
    assert_eq!(&bytes[0..4], &VIRTIO_GPU_CMD_SET_SCANOUT.to_le_bytes());
    assert_eq!(&bytes[24..40], &Rect::full(640, 480).encode(), "rect @24");
    assert_eq!(&bytes[40..44], &[0x00, 0x00, 0x00, 0x00], "scanout_id @40");
    assert_eq!(&bytes[44..48], &[0x01, 0x00, 0x00, 0x00], "resource_id @44");
    assert_eq!(SetScanout::parse(&bytes), Some(cmd));
    assert_eq!(SetScanout::parse(&bytes[..47]), None);
    // `resource_id = 0` là **tắt** scanout — vẫn mã hoá được, không bị coi là lỗi.
    let off = SetScanout::new(0, 0, Rect::full(640, 480));
    assert_eq!(SetScanout::parse(&off.encode()), Some(off));
}

#[test]
fn transfer_to_host_2d_encode_byte_exact() {
    let cmd = TransferToHost2d::new(1, Rect::full(640, 480), 0);
    let bytes = cmd.encode();
    assert_eq!(bytes.len(), TRANSFER_TO_HOST_2D_BYTES);
    assert_eq!(bytes.len(), 56);
    assert_eq!(
        &bytes[0..4],
        &VIRTIO_GPU_CMD_TRANSFER_TO_HOST_2D.to_le_bytes()
    );
    assert_eq!(&bytes[24..40], &Rect::full(640, 480).encode(), "rect @24");
    assert_eq!(&bytes[40..48], &[0u8; 8], "offset @40");
    assert_eq!(&bytes[48..52], &[0x01, 0x00, 0x00, 0x00], "resource_id @48");
    assert_eq!(&bytes[52..56], &[0u8; 4], "padding @52");
    assert_eq!(TransferToHost2d::parse(&bytes), Some(cmd));
    assert_eq!(TransferToHost2d::parse(&bytes[..55]), None);
    // Offset khác 0 phải nằm đúng 8 byte @40.
    let shifted = TransferToHost2d::new(2, Rect::new(1, 2, 3, 4), 0x0102_0304_0506_0708);
    let raw = shifted.encode();
    assert_eq!(
        &raw[40..48],
        &[0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01]
    );
    assert_eq!(TransferToHost2d::parse(&raw), Some(shifted));
}

#[test]
fn resource_flush_encode_byte_exact() {
    let cmd = ResourceFlush::new(1, Rect::full(640, 480));
    let bytes = cmd.encode();
    assert_eq!(bytes.len(), RESOURCE_FLUSH_BYTES);
    assert_eq!(bytes.len(), 48);
    assert_eq!(&bytes[0..4], &VIRTIO_GPU_CMD_RESOURCE_FLUSH.to_le_bytes());
    assert_eq!(&bytes[24..40], &Rect::full(640, 480).encode(), "rect @24");
    assert_eq!(&bytes[40..44], &[0x01, 0x00, 0x00, 0x00], "resource_id @40");
    assert_eq!(&bytes[44..48], &[0u8; 4], "padding @44");
    assert_eq!(ResourceFlush::parse(&bytes), Some(cmd));
    assert_eq!(ResourceFlush::parse(&bytes[..47]), None);
}

#[test]
fn attach_backing_va_mem_entry_byte_exact() {
    let cmd = ResourceAttachBacking::new(1, 19);
    let bytes = cmd.encode();
    assert_eq!(bytes.len(), RESOURCE_ATTACH_BACKING_BYTES);
    assert_eq!(bytes.len(), 32);
    assert_eq!(
        &bytes[0..4],
        &VIRTIO_GPU_CMD_RESOURCE_ATTACH_BACKING.to_le_bytes()
    );
    assert_eq!(&bytes[24..28], &[0x01, 0x00, 0x00, 0x00], "resource_id @24");
    assert_eq!(&bytes[28..32], &[0x13, 0x00, 0x00, 0x00], "nr_entries @28");
    assert_eq!(ResourceAttachBacking::parse(&bytes), Some(cmd));
    assert_eq!(ResourceAttachBacking::parse(&bytes[..31]), None);

    let entry = MemEntry::new(0x8100_0000, 0x0001_0000);
    let raw = entry.encode();
    assert_eq!(raw.len(), MEM_ENTRY_BYTES);
    assert_eq!(raw.len(), 16);
    assert_eq!(&raw[0..8], &[0x00, 0x00, 0x00, 0x81, 0, 0, 0, 0], "addr @0");
    assert_eq!(&raw[8..12], &[0x00, 0x00, 0x01, 0x00], "length @8");
    assert_eq!(&raw[12..16], &[0u8; 4], "padding @12");
    assert_eq!(MemEntry::parse(&raw), Some(entry));
    assert_eq!(MemEntry::parse(&raw[..15]), None);
}

#[test]
fn resp_display_info_giai_ma_408_byte() {
    let mut info = RespDisplayInfo {
        hdr: CtrlHdr::new(VIRTIO_GPU_RESP_OK_DISPLAY_INFO),
        ..Default::default()
    };
    info.pmodes[0] = DisplayOne {
        r: Rect::full(640, 480),
        enabled: 1,
        flags: 0,
    };
    info.pmodes[1] = DisplayOne {
        r: Rect::full(800, 600),
        enabled: 0,
        flags: 0,
    };
    let raw = info.encode();
    assert_eq!(raw.len(), RESP_DISPLAY_INFO_BYTES);
    assert_eq!(raw.len(), 408);
    // `pmodes[0].r.width` ở 24 + 8 = 32; `enabled` ở 24 + 16 = 40.
    assert_eq!(&raw[32..36], &[0x80, 0x02, 0x00, 0x00], "pmodes[0].r.width");
    assert_eq!(&raw[40..44], &[0x01, 0x00, 0x00, 0x00], "pmodes[0].enabled");
    // `pmodes[1]` bắt đầu ở 24 + 24 = 48.
    assert_eq!(&raw[56..60], &[0x20, 0x03, 0x00, 0x00], "pmodes[1].r.width");
    assert_eq!(&raw[64..68], &[0u8; 4], "pmodes[1].enabled");
    let parsed = RespDisplayInfo::parse(&raw).expect("408 byte hợp lệ");
    assert_eq!(parsed, info);
    assert_eq!(parsed.enabled_count(), 1);
    assert_eq!(parsed.first_enabled(), Some((0, Rect::full(640, 480))));
}

#[test]
fn resp_display_info_tu_choi_type_sai_va_ngan() {
    let info = RespDisplayInfo {
        hdr: CtrlHdr::new(VIRTIO_GPU_RESP_OK_DISPLAY_INFO),
        ..Default::default()
    };
    let good = info.encode();
    // Ca âm 1: response **lỗi** không được đọc như bảng mode.
    let mut bad = good;
    bad[0..4].copy_from_slice(&VIRTIO_GPU_RESP_ERR_INVALID_PARAMETER.to_le_bytes());
    assert_eq!(RespDisplayInfo::parse(&bad), None);
    // Ca âm 2: thiếu một byte.
    assert_eq!(
        RespDisplayInfo::parse(&good[..RESP_DISPLAY_INFO_BYTES - 1]),
        None
    );
    // Ca âm 3: rỗng.
    assert_eq!(RespDisplayInfo::parse(&[]), None);
    // Ca âm 4: `OK_NODATA` (24 byte) không phải bảng mode.
    let mut nodata = [0u8; RESP_DISPLAY_INFO_BYTES];
    nodata[0..4].copy_from_slice(&VIRTIO_GPU_RESP_OK_NODATA.to_le_bytes());
    assert_eq!(RespDisplayInfo::parse(&nodata), None);
}

#[test]
fn display_info_chua_bat_scanout() {
    let mut info = RespDisplayInfo {
        hdr: CtrlHdr::new(VIRTIO_GPU_RESP_OK_DISPLAY_INFO),
        ..Default::default()
    };
    assert_eq!(info.enabled_count(), 0);
    assert_eq!(info.first_enabled(), None);
    // Bật scanout **cuối** (15) — `first_enabled` phải trả đúng chỉ số, không chỉ 0.
    info.pmodes[MAX_SCANOUTS - 1] = DisplayOne {
        r: Rect::full(320, 200),
        enabled: 1,
        flags: 0,
    };
    assert_eq!(info.enabled_count(), 1);
    assert_eq!(
        info.first_enabled(),
        Some((MAX_SCANOUTS - 1, Rect::full(320, 200)))
    );
}

#[test]
fn ma_loi_response_co_ten() {
    assert!(is_ok_response(VIRTIO_GPU_RESP_OK_NODATA));
    assert!(is_ok_response(VIRTIO_GPU_RESP_OK_DISPLAY_INFO));
    assert!(!is_ok_response(VIRTIO_GPU_RESP_ERR_UNSPEC));
    assert!(is_error_response(VIRTIO_GPU_RESP_ERR_UNSPEC));
    assert!(is_error_response(VIRTIO_GPU_RESP_ERR_INVALID_PARAMETER));
    assert!(!is_error_response(VIRTIO_GPU_RESP_OK_NODATA));
    assert_eq!(resp_error_name(VIRTIO_GPU_RESP_ERR_UNSPEC), "Unspec");
    assert_eq!(
        resp_error_name(VIRTIO_GPU_RESP_ERR_OUT_OF_MEMORY),
        "OutOfMemory"
    );
    assert_eq!(
        resp_error_name(VIRTIO_GPU_RESP_ERR_INVALID_SCANOUT_ID),
        "InvalidScanoutId"
    );
    assert_eq!(
        resp_error_name(VIRTIO_GPU_RESP_ERR_INVALID_RESOURCE_ID),
        "InvalidResourceId"
    );
    assert_eq!(resp_error_name(0x9999), "Unknown");
}

#[test]
fn hang_so_queue_va_loai_lenh() {
    assert_eq!(Q_CONTROL, 0);
    assert_eq!(Q_CURSOR, 1);
    assert_eq!(VIRTIO_GPU_CMD_GET_DISPLAY_INFO, 0x0100);
    assert_eq!(VIRTIO_GPU_CMD_RESOURCE_CREATE_2D, 0x0101);
    assert_eq!(VIRTIO_GPU_CMD_SET_SCANOUT, 0x0103);
    assert_eq!(VIRTIO_GPU_CMD_RESOURCE_FLUSH, 0x0104);
    assert_eq!(VIRTIO_GPU_CMD_TRANSFER_TO_HOST_2D, 0x0105);
    assert_eq!(VIRTIO_GPU_CMD_RESOURCE_ATTACH_BACKING, 0x0106);
    assert_eq!(VIRTIO_GPU_FORMAT_B8G8R8A8_UNORM, 1);
    assert_eq!(VIRTIO_GPU_RESP_OK_NODATA, 0x1100);
    assert_eq!(VIRTIO_GPU_RESP_OK_DISPLAY_INFO, 0x1101);
}

// ---------------------------------------------------------------- C) font 8×8

#[test]
fn font_phu_dung_ascii_in_duoc() {
    assert_eq!(FONT_FIRST, 32);
    assert_eq!(FONT_LAST, 126);
    assert_eq!(FONT_COUNT, 95);
    assert_eq!(GLYPH_BYTES, 8);
    assert_eq!(GLYPH_W, 8);
    assert_eq!(GLYPH_H, 8);
    for code in FONT_FIRST..=FONT_LAST {
        assert!(glyph_supported(code), "0x{code:02x} phải có glyph");
    }
    // Ca âm: ngoài khoảng in được.
    assert!(!glyph_supported(0));
    assert!(!glyph_supported(31));
    assert!(!glyph_supported(127));
    assert!(!glyph_supported(255));
}

#[test]
fn font_glyph_byte_exact() {
    // Dấu cách: **toàn 0** (không phải "không có glyph").
    assert_eq!(glyph(b' '), [0u8; 8]);
    // 'A' — đọc từ bảng public domain, kiểm từng byte (bit 0 = pixel trái).
    assert_eq!(
        glyph(b'A'),
        [0x0c, 0x1e, 0x33, 0x33, 0x3f, 0x33, 0x33, 0x00]
    );
    // 'V' và 'i' — hai glyph của chữ "ViFast" trên màn hình.
    assert_eq!(
        glyph(b'V'),
        [0x33, 0x33, 0x33, 0x33, 0x33, 0x1e, 0x0c, 0x00]
    );
    assert_eq!(
        glyph(b'i'),
        [0x0c, 0x00, 0x0e, 0x0c, 0x0c, 0x0c, 0x1e, 0x00]
    );
    // Glyph ngoài ASCII ⇒ rỗng, **không** panic, **không** đọc ngoài bảng.
    assert_eq!(glyph(0), [0u8; 8]);
    assert_eq!(glyph(127), [0u8; 8]);
    assert_eq!(glyph(255), [0u8; 8]);
}

#[test]
fn font_moi_glyph_8_byte_va_khac_nhau() {
    // Mọi glyph đúng 8 byte (kiểu mảng bảo đảm) và **chỉ** dấu cách rỗng — một glyph rỗng lẫn
    // trong bảng nghĩa là chữ trên màn hình mất ký tự mà lệnh vẫn "thành công".
    for code in FONT_FIRST..=FONT_LAST {
        let bits = glyph(code);
        let empty = bits.iter().all(|byte| *byte == 0);
        assert_eq!(
            empty,
            code == b' ',
            "glyph 0x{code:02x} ({:?}) rỗng ngoài dự kiến",
            code as char
        );
    }
    // Chữ "ViFast" phải có **sáu** glyph khác nhau (không phải cùng một ô).
    let text = b"ViFast";
    for i in 0..text.len() {
        for j in (i + 1)..text.len() {
            if text[i] != text[j] {
                assert_ne!(glyph(text[i]), glyph(text[j]), "{} vs {}", text[i], text[j]);
            }
        }
    }
}

#[test]
fn font_pixel_doc_dung_chieu_bit() {
    // 'A' hàng 0 = 0x0c = 0b0000_1100 ⇒ bit 2 và bit 3 bật (cột 2, 3 tính từ trái).
    let a = glyph(b'A');
    assert!(!glyph_pixel(&a, 0, 0));
    assert!(!glyph_pixel(&a, 1, 0));
    assert!(glyph_pixel(&a, 2, 0));
    assert!(glyph_pixel(&a, 3, 0));
    assert!(!glyph_pixel(&a, 4, 0));
    // Hàng 4 = 0x3f ⇒ sáu pixel trái bật.
    for col in 0..6 {
        assert!(glyph_pixel(&a, col, 4), "cột {col}");
    }
    assert!(!glyph_pixel(&a, 6, 4));
    assert!(!glyph_pixel(&a, 7, 4));
    // Ngoài biên ⇒ false, không panic.
    assert!(!glyph_pixel(&a, 8, 0));
    assert!(!glyph_pixel(&a, 0, 8));
}

// ---------------------------------------------------------------- D) vẽ

#[test]
fn bgra_thu_tu_byte_trong_bo_nho() {
    // B8G8R8A8_UNORM: byte 0 = B, 1 = G, 2 = R, 3 = A ⇒ `u32` LE = 0xAARRGGBB.
    assert_eq!(bgra(255, 0, 0), 0xffff_0000);
    assert_eq!(bgra(255, 0, 0).to_le_bytes(), [0x00, 0x00, 0xff, 0xff]);
    assert_eq!(bgra(0, 255, 0).to_le_bytes(), [0x00, 0xff, 0x00, 0xff]);
    assert_eq!(bgra(0, 0, 255).to_le_bytes(), [0xff, 0x00, 0x00, 0xff]);
    assert_eq!(COLOR_RED, bgra(255, 0, 0));
    assert_eq!(COLOR_WHITE, 0xffff_ffff);
    assert_eq!(COLOR_BLACK, 0xff00_0000);
    assert_eq!(COLOR_GREEN, bgra(0, 255, 0));
    assert_eq!(COLOR_BLUE, bgra(0, 0, 255));
    assert_eq!(BYTES_PER_PIXEL, 4);
}

#[test]
fn fill_rect_to_dung_vung() {
    let (w, h) = (16usize, 8usize);
    let stride = w * BYTES_PER_PIXEL;
    let mut fb = vec![0u8; stride * h];
    fill_rect(&mut fb, w, h, stride, Rect::new(4, 2, 6, 3), COLOR_RED).expect("hợp lệ");
    for y in 0..h {
        for x in 0..w {
            let inside = (4..10).contains(&x) && (2..5).contains(&y);
            let want = if inside { COLOR_RED } else { 0 };
            assert_eq!(get_pixel(&fb, w, h, stride, x, y), Some(want), "({x},{y})");
        }
    }
    // Tô đè bằng màu khác — lần hai ghi đúng, không cộng dồn.
    fill_rect(&mut fb, w, h, stride, Rect::new(4, 2, 6, 3), COLOR_BLUE).expect("hợp lệ");
    assert_eq!(get_pixel(&fb, w, h, stride, 4, 2), Some(COLOR_BLUE));
}

#[test]
fn fill_rect_vuot_bien_bi_tu_choi() {
    let (w, h) = (16usize, 8usize);
    let stride = w * BYTES_PER_PIXEL;
    let mut fb = vec![0u8; stride * h];
    // Tràn phải.
    assert_eq!(
        fill_rect(&mut fb, w, h, stride, Rect::new(10, 0, 7, 1), COLOR_RED),
        Err(DrawError::OutOfBounds)
    );
    // Tràn dưới.
    assert_eq!(
        fill_rect(&mut fb, w, h, stride, Rect::new(0, 6, 1, 3), COLOR_RED),
        Err(DrawError::OutOfBounds)
    );
    // Gốc ngoài khung.
    assert_eq!(
        fill_rect(&mut fb, w, h, stride, Rect::new(16, 0, 1, 1), COLOR_RED),
        Err(DrawError::OutOfBounds)
    );
    // Tràn `u32` khi cộng `x + width` ⇒ vẫn là OutOfBounds, không phải panic.
    assert_eq!(
        fill_rect(
            &mut fb,
            w,
            h,
            stride,
            Rect::new(u32::MAX, 0, 2, 1),
            COLOR_RED
        ),
        Err(DrawError::OutOfBounds)
    );
    // Không pixel nào bị ghi sau các ca bị từ chối.
    assert!(fb.iter().all(|byte| *byte == 0));
    assert_eq!(DrawError::OutOfBounds.name(), "OutOfBounds");
}

#[test]
fn fill_rect_stride_sai_va_dem_ngan() {
    let (w, h) = (16usize, 8usize);
    let stride = w * BYTES_PER_PIXEL;
    let mut fb = vec![0u8; stride * h];
    // `stride` nhỏ hơn `width * 4` ⇒ mỗi hàng không đủ pixel.
    assert_eq!(
        fill_rect(&mut fb, w, h, stride - 1, Rect::new(0, 0, 1, 1), COLOR_RED),
        Err(DrawError::BadStride)
    );
    assert_eq!(DrawError::BadStride.name(), "BadStride");
    // Đệm ngắn hơn `stride * height`.
    let mut short = vec![0u8; stride * h - 1];
    assert_eq!(
        fill_rect(&mut short, w, h, stride, Rect::new(0, 0, 1, 1), COLOR_RED),
        Err(DrawError::BadBuffer)
    );
    assert_eq!(DrawError::BadBuffer.name(), "BadBuffer");
    // `width`/`height` bằng 0 ⇒ không có khung để vẽ.
    assert_eq!(
        fill_rect(&mut fb, 0, h, stride, Rect::new(0, 0, 1, 1), COLOR_RED),
        Err(DrawError::OutOfBounds)
    );
    // `stride * height` tràn `usize` ⇒ Overflow, không panic.
    assert_eq!(
        fill_rect(&mut fb, w, h, usize::MAX, Rect::new(0, 0, 1, 1), COLOR_RED),
        Err(DrawError::Overflow)
    );
    assert_eq!(DrawError::Overflow.name(), "Overflow");
}

#[test]
fn fill_rect_rong_la_khong_lam_gi() {
    let (w, h) = (8usize, 8usize);
    let stride = w * BYTES_PER_PIXEL;
    let mut fb = vec![0u8; stride * h];
    // Rect rộng 0 / cao 0: hợp lệ về biên, không ghi pixel nào.
    assert_eq!(
        fill_rect(&mut fb, w, h, stride, Rect::new(2, 2, 0, 4), COLOR_RED),
        Ok(())
    );
    assert_eq!(
        fill_rect(&mut fb, w, h, stride, Rect::new(2, 2, 4, 0), COLOR_RED),
        Ok(())
    );
    assert!(fb.iter().all(|byte| *byte == 0));
}

#[test]
fn draw_text_ve_dung_glyph() {
    let (w, h) = (8usize, 8usize);
    let stride = w * BYTES_PER_PIXEL;
    let mut fb = vec![0u8; stride * h];
    draw_text(&mut fb, w, h, stride, 0, 0, "A", COLOR_WHITE, COLOR_BLACK).expect("vừa khung");
    let bits = glyph(b'A');
    for row in 0..GLYPH_H {
        for col in 0..GLYPH_W {
            let want = if glyph_pixel(&bits, col, row) {
                COLOR_WHITE
            } else {
                COLOR_BLACK
            };
            assert_eq!(
                get_pixel(&fb, w, h, stride, col, row),
                Some(want),
                "({col},{row})"
            );
        }
    }
    assert_eq!(text_width("A"), 8);
    assert_eq!(text_height(), 8);
}

#[test]
fn draw_text_nhieu_ky_tu_va_le_phai() {
    let (w, h) = (48usize, 8usize);
    let stride = w * BYTES_PER_PIXEL;
    let mut fb = vec![0u8; stride * h];
    // "ViFast" = 6 ký tự = 48 pixel ⇒ vừa khít khung 48.
    assert_eq!(text_width("ViFast"), 48);
    draw_text(
        &mut fb,
        w,
        h,
        stride,
        0,
        0,
        "ViFast",
        COLOR_WHITE,
        COLOR_BLACK,
    )
    .expect("vừa khít");
    // Cột 0..8 là 'V', cột 8..16 là 'i' — kiểm chéo hai glyph liền nhau.
    let v = glyph(b'V');
    let i = glyph(b'i');
    for row in 0..GLYPH_H {
        for col in 0..GLYPH_W {
            let want_v = if glyph_pixel(&v, col, row) {
                COLOR_WHITE
            } else {
                COLOR_BLACK
            };
            assert_eq!(get_pixel(&fb, w, h, stride, col, row), Some(want_v));
            let want_i = if glyph_pixel(&i, col, row) {
                COLOR_WHITE
            } else {
                COLOR_BLACK
            };
            assert_eq!(get_pixel(&fb, w, h, stride, 8 + col, row), Some(want_i));
        }
    }
}

#[test]
fn draw_text_vuot_bien_bi_tu_choi() {
    let (w, h) = (16usize, 8usize);
    let stride = w * BYTES_PER_PIXEL;
    let mut fb = vec![0u8; stride * h];
    // Ba ký tự = 24 pixel > 16.
    assert_eq!(
        draw_text(&mut fb, w, h, stride, 0, 0, "abc", COLOR_WHITE, COLOR_BLACK),
        Err(DrawError::OutOfBounds)
    );
    // Lệch phải.
    assert_eq!(
        draw_text(&mut fb, w, h, stride, 9, 0, "a", COLOR_WHITE, COLOR_BLACK),
        Err(DrawError::OutOfBounds)
    );
    // Lệch dưới (cao 8, y = 1).
    assert_eq!(
        draw_text(&mut fb, w, h, stride, 0, 1, "a", COLOR_WHITE, COLOR_BLACK),
        Err(DrawError::OutOfBounds)
    );
    // `stride` sai.
    assert_eq!(
        draw_text(
            &mut fb,
            w,
            h,
            stride - 1,
            0,
            0,
            "a",
            COLOR_WHITE,
            COLOR_BLACK
        ),
        Err(DrawError::BadStride)
    );
    assert!(fb.iter().all(|byte| *byte == 0));
}

#[test]
fn draw_text_byte_khong_glyph_thanh_o_nen() {
    let (w, h) = (8usize, 8usize);
    let stride = w * BYTES_PER_PIXEL;
    let mut fb = vec![0u8; stride * h];
    // 0x7f không có glyph ⇒ cả ô là `bg`, **không** panic, **không** lệch cột.
    draw_text(
        &mut fb,
        w,
        h,
        stride,
        0,
        0,
        "\u{7f}",
        COLOR_WHITE,
        COLOR_BLACK,
    )
    .expect("vừa khung");
    for row in 0..GLYPH_H {
        for col in 0..GLYPH_W {
            assert_eq!(
                get_pixel(&fb, w, h, stride, col, row),
                Some(COLOR_BLACK),
                "({col},{row})"
            );
        }
    }
    // Chuỗi rỗng: không ghi gì, vẫn Ok.
    assert_eq!(
        draw_text(&mut fb, w, h, stride, 0, 0, "", COLOR_WHITE, COLOR_BLACK),
        Ok(())
    );
}

#[test]
fn put_pixel_va_get_pixel_bien() {
    let (w, h) = (4usize, 3usize);
    let stride = w * BYTES_PER_PIXEL;
    let mut fb = vec![0u8; stride * h];
    put_pixel(&mut fb, w, h, stride, 3, 2, COLOR_GREEN).expect("trong biên");
    assert_eq!(get_pixel(&fb, w, h, stride, 3, 2), Some(COLOR_GREEN));
    assert_eq!(get_pixel(&fb, w, h, stride, 0, 0), Some(0));
    // Ngoài biên ⇒ lỗi / None, không ghi tràn.
    assert_eq!(
        put_pixel(&mut fb, w, h, stride, 4, 0, COLOR_RED),
        Err(DrawError::OutOfBounds)
    );
    assert_eq!(
        put_pixel(&mut fb, w, h, stride, 0, 3, COLOR_RED),
        Err(DrawError::OutOfBounds)
    );
    assert_eq!(get_pixel(&fb, w, h, stride, 4, 0), None);
    assert_eq!(get_pixel(&fb, w, h, stride, 0, 3), None);
    // `stride` nhỏ hơn `width * 4` ⇒ `get_pixel` trả None thay vì đọc sai hàng.
    assert_eq!(get_pixel(&fb, w, h, stride - 1, 0, 0), None);
}

#[test]
fn kich_thuoc_framebuffer_va_so_trang() {
    // 640×480×4 = 1.228.800 byte = 300 trang 4 KiB (đúng số frame driver cấp).
    assert_eq!(fb_bytes(640, 480), Some(1_228_800));
    assert_eq!(pages_for(1_228_800), 300);
    // 320×200×4 = 256.000 byte = 63 trang (làm tròn lên).
    assert_eq!(fb_bytes(320, 200), Some(256_000));
    assert_eq!(pages_for(256_000), 63);
    // Trang lẻ: 1 byte vẫn cần 1 trang; 4096 byte đúng 1 trang.
    assert_eq!(pages_for(1), 1);
    assert_eq!(pages_for(4096), 1);
    assert_eq!(pages_for(4097), 2);
    // Tràn `usize` ⇒ None, không panic.
    assert_eq!(fb_bytes(u32::MAX, u32::MAX), None);
}

#[test]
fn resource_ok_chan_cau_hinh_vo_ly() {
    assert!(resource_ok(640, 480));
    assert!(resource_ok(1, 1));
    assert!(resource_ok(4096, 4096));
    assert!(!resource_ok(0, 480));
    assert!(!resource_ok(640, 0));
    assert!(!resource_ok(4097, 480));
    assert!(!resource_ok(640, 4097));
}

// ---------------------------------------------------------------- E) font 16×16 Unicode (KT-757)
//
// Kỳ vọng **không chép bitmap** từ bảng sinh: chỉ khẳng định tính chất đo được —
// đủ dấu (sáu thanh điệu của cùng nguyên âm ⇒ sáu glyph khác nhau, bắt đúng lỗi
// "mất dấu lặng" của đường 8×8 cũ), CJK có mực, ký tự lạ ⇒ `?` không-tô-đặc,
// ASCII phóng 2× giữ nguyên bit 8×8 cũ (không phá mốc PPM/terminal).

fn ink16(bits: &vifast_virtio::glyph16_table::Glyph16) -> u32 {
    bits.iter().map(|row| row.count_ones()).sum()
}

#[test]
fn font16_tieng_viet_du_sau_thanh_dieu() {
    // Sáu thanh điệu của cùng một nguyên âm phải là sáu glyph **khác nhau** và đều có mực.
    // (Đường 8×8 cũ gộp mọi biến thể về một glyph không-dấu ⇒ lỗi mất dấu lặng.)
    let tones_a = [
        '\u{61}', '\u{E1}', '\u{E0}', '\u{1EA3}', '\u{E3}', '\u{1EA1}',
    ]; // a á à ả ã ạ
    let tones_e = [
        '\u{65}', '\u{E9}', '\u{E8}', '\u{1EBB}', '\u{1EBD}', '\u{1EB9}',
    ]; // e é è ẻ ẽ ẹ
    let tones_o = [
        '\u{6F}', '\u{F3}', '\u{F2}', '\u{1ECF}', '\u{F5}', '\u{1ECD}',
    ]; // o ó ò ỏ õ ọ
    for tones in [tones_a, tones_e, tones_o] {
        let mut glyphs: Vec<vifast_virtio::glyph16_table::Glyph16> = Vec::new();
        for ch in tones {
            assert!(glyph16_supported(ch), "thiếu glyph U+{:04X}", ch as u32);
            let g = glyph16(ch).expect("đã kiểm supported");
            assert!(ink16(&g) > 0, "glyph U+{:04X} rỗng", ch as u32);
            glyphs.push(g);
        }
        glyphs.sort();
        glyphs.dedup();
        assert_eq!(
            glyphs.len(),
            tones.len(),
            "sáu thanh điệu phải khác nhau hoàn toàn"
        );
    }
    // Nguyên âm có mũ + dấu (ấ ề ổ ộ ớ ợ ứ ự) cũng phải có glyph thật.
    for ch in [
        '\u{1EA5}', '\u{1EC1}', '\u{1ED5}', '\u{1ED9}', '\u{1EDB}', '\u{1EE3}', '\u{1EE9}',
        '\u{1EF1}',
    ] {
        assert!(glyph16_supported(ch), "thiếu glyph U+{:04X}", ch as u32);
        assert!(ink16(&glyph16(ch).expect("supported")) > 0);
    }
    assert_ne!(glyph16('\u{1EA5}'), glyph16('\u{1EA7}')); // ấ ≠ ầ
    assert_ne!(glyph16('\u{1EBF}'), glyph16('\u{1EC1}')); // ế ≠ ề
                                                          // Đ/đ và Ơ/ơ, Ư/ư có glyph riêng (không phải D/d/o/u + dấu thừa).
    assert!(glyph16_supported('\u{110}')); // Đ
    assert!(glyph16_supported('\u{111}')); // đ
    assert!(glyph16_supported('\u{1A0}')); // Ơ
    assert!(glyph16_supported('\u{1A1}')); // ơ
    assert!(glyph16_supported('\u{1AF}')); // Ư
    assert!(glyph16_supported('\u{1B0}')); // ư
    assert_ne!(glyph16('\u{110}'), glyph16('D'));
    assert_ne!(glyph16('\u{1A1}'), glyph16('o'));
}

#[test]
fn font16_cjk_co_glyph_va_co_muc() {
    // Mẫu CJK phổ thông (Hán giản thể + Nhật + Hàn mẫu): có glyph thật và có mực vẽ.
    for ch in [
        '\u{4E2D}', '\u{6587}', '\u{65E5}', '\u{672C}', '\u{8A9E}', '\u{6C49}', '\u{8BED}',
        '\u{D55C}',
    ] {
        assert!(glyph16_supported(ch), "thiếu glyph CJK U+{:04X}", ch as u32);
        assert!(
            ink16(&glyph16(ch).expect("supported")) > 0,
            "CJK U+{:04X} rỗng",
            ch as u32
        );
    }
    // Hai chữ Hán khác nhau ⇒ hai glyph khác nhau (không phải ô vuông chung chung).
    assert_ne!(glyph16('\u{4E2D}'), glyph16('\u{6587}')); // 中 ≠ 文
    assert_ne!(glyph16('\u{65E5}'), glyph16('\u{672C}')); // 日 ≠ 本
}

#[test]
fn font16_ky_tu_la_hien_dau_hoi_khong_to_dac() {
    // Ký tự ngoài bảng (ví dụ CJK hiếm ngoài tập đã chọn): không có glyph thật…
    let unknown = '\u{9FFD}';
    assert!(!glyph16_supported(unknown));
    assert_eq!(glyph16(unknown), None);
    // …nhưng đường fallback cho dấu `?`: có mực, và **không** tô đặc cả ô
    // (đúng lỗi ảnh mẫu cũ: ô CJK chưa có glyph bị tô kín 16×16).
    let fb = glyph16_or_fallback(unknown);
    let ink = ink16(&fb);
    assert!(ink > 0, "glyph thay thế rỗng");
    assert!(ink < 256, "glyph thay thế tô đặc cả ô: ink={ink}");
    // Ký tự đã có thì fallback = glyph thật (không bị thay thế oan).
    assert_eq!(
        glyph16_or_fallback('\u{1EA1}'),
        glyph16('\u{1EA1}').expect("có glyph")
    );
}

#[test]
fn font16_ascii_la_phong_2x_cua_8x8_cu() {
    // Mọi ASCII in được: glyph16 = phóng 2× nearest-neighbour của glyph 8×8 cũ,
    // từng pixel — không phá mốc PPM/terminal đã ghim (KT-754/KT-263).
    for cp in FONT_FIRST..=FONT_LAST {
        let ch = char::from(cp);
        let g16 = glyph16(ch).expect("ASCII phải có glyph16");
        let g8 = glyph(cp);
        for row in 0..GLYPH_H {
            for col in 0..GLYPH_W {
                let want = glyph_pixel(&g8, col, row);
                assert_eq!(
                    glyph16_pixel(&g16, col * 2, row * 2),
                    want,
                    "U+{cp:04X} ({col},{row})"
                );
                assert_eq!(glyph16_pixel(&g16, col * 2 + 1, row * 2), want);
                assert_eq!(glyph16_pixel(&g16, col * 2, row * 2 + 1), want);
                assert_eq!(glyph16_pixel(&g16, col * 2 + 1, row * 2 + 1), want);
            }
        }
    }
}

#[test]
fn font16_bang_sap_xep_va_khong_trung() {
    // **`KT-762`**: bảng chia hai khối; **mỗi** khối phải sắp tăng nghiêm ngặt (binary_search)
    // và không trùng codepoint — trùng một mục là tra ra glyph sai im lặng.
    let latin = vifast_virtio::glyph16_table::FONT16_LATIN;
    assert!(!latin.is_empty());
    for pair in latin.windows(2) {
        assert!(
            pair[0].0 < pair[1].0,
            "khối Latin phải tăng nghiêm ngặt (binary_search)"
        );
    }
    // Phủ tối thiểu của khối luôn-có-mặt: tiếng Việt đủ dấu (cận dưới đo được, không phải số bịa).
    let viet = latin
        .iter()
        .filter(|(cp, _)| (0x1EA0..0x1F00).contains(cp))
        .count();
    assert!(viet >= 90, "khối Vietnamese phải gần đủ, được {viet}");
    // Khối CJK (sau feature, mặc định bật ở test): sắp xếp + phủ Hán phổ thông + không chồng khối.
    #[cfg(feature = "cjk")]
    {
        let cjk = vifast_virtio::glyph16_table::FONT16_CJK;
        assert!(!cjk.is_empty());
        for pair in cjk.windows(2) {
            assert!(
                pair[0].0 < pair[1].0,
                "khối CJK phải tăng nghiêm ngặt (binary_search)"
            );
        }
        let han = cjk
            .iter()
            .filter(|(cp, _)| (0x4E00..=0x9FFF).contains(cp))
            .count();
        assert!(
            han >= 150,
            "CJK Hán phổ thông phải có tập đáng kể, được {han}"
        );
        let mut overlap = 0;
        for (cp, _) in latin {
            if cjk.binary_search_by_key(cp, |(c, _)| *c).is_ok() {
                overlap += 1;
            }
        }
        assert_eq!(overlap, 0, "hai khối không được trùng codepoint");
    }
}

#[test]
fn draw_text16_ve_tieng_viet_va_tu_choi_vuot_bien() {
    // "Tiến" = 4 ký tự hiển thị dù UTF-8 dài hơn ⇒ bề ngang 64, đủ khung 64×16.
    assert_eq!(text16_width("Tiến"), 64);
    assert_eq!(text16_height(), 16);
    let (w, h) = (64usize, 16usize);
    let stride = w * BYTES_PER_PIXEL;
    let mut fb = vec![0u8; stride * h];
    draw_text16(
        &mut fb,
        w,
        h,
        stride,
        0,
        0,
        "Tiến",
        COLOR_WHITE,
        COLOR_BLACK,
    )
    .expect("vừa khung");
    // Ô thứ ba (ế) phải có pixel mực đúng glyph16 của ế; ô đầu (T) đúng glyph16 của T.
    let e_acute = glyph16('\u{1EBF}').expect("ế");
    let tee = glyph16('T').expect("T");
    for row in 0..GLYPH16_H {
        for col in 0..GLYPH16_W {
            let want_e = if glyph16_pixel(&e_acute, col, row) {
                COLOR_WHITE
            } else {
                COLOR_BLACK
            };
            assert_eq!(
                get_pixel(&fb, w, h, stride, 32 + col, row),
                Some(want_e),
                "ế ({col},{row})"
            );
            let want_t = if glyph16_pixel(&tee, col, row) {
                COLOR_WHITE
            } else {
                COLOR_BLACK
            };
            assert_eq!(
                get_pixel(&fb, w, h, stride, col, row),
                Some(want_t),
                "T ({col},{row})"
            );
        }
    }
    // Vượt biên phải / dưới / stride sai ⇒ từ chối, không ghi.
    let mut fb2 = vec![0u8; stride * h];
    assert_eq!(
        draw_text16(
            &mut fb2,
            w,
            h,
            stride,
            1,
            0,
            "Tiến",
            COLOR_WHITE,
            COLOR_BLACK
        ),
        Err(DrawError::OutOfBounds)
    );
    assert_eq!(
        draw_text16(
            &mut fb2,
            w,
            h,
            stride,
            0,
            1,
            "Tiến",
            COLOR_WHITE,
            COLOR_BLACK
        ),
        Err(DrawError::OutOfBounds)
    );
    assert_eq!(
        draw_text16(
            &mut fb2,
            w,
            h,
            stride - 4,
            0,
            0,
            "Tiến",
            COLOR_WHITE,
            COLOR_BLACK
        ),
        Err(DrawError::BadStride)
    );
    assert!(fb2.iter().all(|byte| *byte == 0));
    // Chuỗi rỗng: Ok, không ghi.
    assert_eq!(
        draw_text16(&mut fb2, w, h, stride, 0, 0, "", COLOR_WHITE, COLOR_BLACK),
        Ok(())
    );
}

/// **`KT-773`** — bảng 16×16 phải phủ **đủ toàn bộ** ký tự tiếng Việt: 12 nguyên âm × 6 thanh
/// (không dấu + huyền + sắc + hỏi + ngã + nặng) + `đ`/`Đ`. Sáu nguyên âm dạng **không dấu**
/// (`a e i o u y`) là ASCII nên đi qua đường `FONT_8X8` phóng 2× — vẫn phải vẽ được, không được
/// trả `None`. Đây là bất biến của "OS tiếng Việt là chính": thiếu một chữ có dấu là lỗi.
#[test]
fn font16_phu_du_toan_bo_chu_tieng_viet() {
    use vifast_virtio::gpu::{glyph16, glyph16_or_fallback};
    // 12 nguyên âm; thanh điệu tổ hợp (NFC sau khi ghép) — dựng bằng codepoint tường minh để
    // test không phụ thuộc crate chuẩn hoá nào.
    let nguyen_am: [char; 12] = ['a', 'ă', 'â', 'e', 'ê', 'i', 'o', 'ô', 'ơ', 'u', 'ư', 'y'];
    let dau: [(char, u32); 6] = [
        (' ', 0x0000),        // không dấu
        ('\u{0300}', 0x0300), // huyền
        ('\u{0301}', 0x0301), // sắc
        ('\u{0309}', 0x0309), // hỏi
        ('\u{0303}', 0x0303), // ngã
        ('\u{0323}', 0x0323), // nặng
    ];
    let _ = dau; // tài liệu hoá bảng thanh điệu; dưới đây dùng danh sách NFC tường minh
                 // Toàn bộ 74 ký tự (NFC) — viết tường minh để test là **nguồn sự thật** độc lập với font.
    let tat_ca = "aàáảãạăằắẳẵặâầấẩẫậeèéẻẽẹêềếểễệiìíỉĩịoòóỏõọôồốổỗộơờớởỡợuùúủũụưừứửữựyỳýỷỹỵđĐ";
    let mut thieu = Vec::new();
    for ch in tat_ca.chars() {
        // Đường công khai mà renderer dùng: phải trả glyph thật, không rơi vào dấu `?`.
        let g = glyph16_or_fallback(ch);
        if g == glyph16_or_fallback('\u{FFFD}') && glyph16(ch).is_none() {
            thieu.push(ch);
        }
    }
    assert!(
        thieu.is_empty(),
        "bảng 16×16 thiếu glyph tiếng Việt: {thieu:?} (tổng ký tự kiểm: {})",
        tat_ca.chars().count()
    );
    // Chốt thêm: đếm đủ 74 — danh sách trên không được rút ngắn âm thầm.

    assert_eq!(
        tat_ca.chars().count(),
        74,
        "danh sách ký tự tiếng Việt phải đủ 74"
    );
    let _ = nguyen_am;
}
