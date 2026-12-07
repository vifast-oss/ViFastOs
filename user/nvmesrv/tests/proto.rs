// SPDX-License-Identifier: MIT OR Apache-2.0
//! Host test của **lõi giao thức NVMe** (`vifast_nvmesrv::proto`) — `D2-05`: đỏ trước, không QEMU.
//!
//! Mỗi ca khẳng định một **bất biến byte** của đặc tả (offset DWORD, PRP, phase tag, thanh ghi).
//! Ca âm không chỉ trả lỗi: nó khẳng định **đúng biến thể lỗi có tên** để một thay đổi "nới lỏng"
//! làm đỏ ngay.
//!
//! Hai ca đầu trong nhóm PRP/`table_size` (xem `proto::Prp::total_pages` và `msix`) là **đỏ-trước**
//! của hai bug cố ý — dấu vết nằm ở comment `ĐỎ-TRƯỚC #n` trong mã.

use vifast_nvmesrv::proto::{
    self, admin, check_cq_entry, check_identify_cns, check_identify_nsid, check_identify_page,
    check_lba, check_page_bytes, check_queue_size, check_sq_entry, check_transfer_len, cns, fid,
    io, reg, Command, Completion, ControllerInfo, IoQueue, NamespaceInfo, ProtoError, Prp,
    StatusField,
};

/// `CAP` mẫu: `MQES = 0x3FF` (1024 entry), `TO = 15` (7.500 ms), `DSTRD = 2` (stride 16),
/// `CSS[0] = 1` (NVM), `MPSMIN = 0` (4 KiB), `MPSMAX = 2`.
fn sample_cap() -> u64 {
    0x3FFu64 | (15u64 << 24) | (2u64 << 32) | (1u64 << 37) | (2u64 << 52)
}

// ---------------------------------------------------------------------------------------------
// Command (64 B)
// ---------------------------------------------------------------------------------------------

/// `Command` là **bảng DWORD** 64 B: `DW0 = opcode | cid << 16`, `DW1 = nsid`; mọi trường khác 0.
#[test]
fn command_64_b_dung_offset_dw0_dw1() {
    let command = Command::new(admin::IDENTIFY, 0x1234, 7);
    assert_eq!(command.dw.len(), 16, "16 DWORD = 64 B");
    assert_eq!(command.opcode(), admin::IDENTIFY);
    assert_eq!(command.cid(), 0x1234);
    assert_eq!(command.nsid(), 7);
    assert_eq!(command.dw[0], 0x1234_0006, "opcode 0x06 | cid << 16");
    assert_eq!(command.dw[1], 7);
    let bytes = command.to_bytes();
    assert_eq!(bytes.len(), proto::SQ_ENTRY_BYTES);
    assert_eq!(&bytes[0..2], &[0x06, 0x00], "little-endian");
    assert_eq!(&bytes[2..4], &[0x34, 0x12]);
    assert_eq!(Command::parse(&bytes).expect("parse"), command);
    assert_eq!(
        Command::parse(&bytes[..63]),
        Err(ProtoError::BufferTooSmall),
        "slice ngắn phải trả lỗi có tên, không panic"
    );
}

/// PRP1/PRP2 nằm ở `DW6..DW7` và `DW8..DW9` — nếu lệch, thiết bị đọc/ghi sai trang.
#[test]
fn command_prp_dw6_dw9_va_dw10_dw12() {
    let command = Command::new(io::READ, 1, 1)
        .with_prp(0x1122_3344_5566_7788, 0x99AA_BBCC_DDEE_FF00)
        .with_dw10(0xDEAD_BEEF)
        .with_dw11(0x0BAD_F00D)
        .with_dw12(0x0000_0007);
    assert_eq!(command.prp1(), 0x1122_3344_5566_7788);
    assert_eq!(command.prp2(), 0x99AA_BBCC_DDEE_FF00);
    assert_eq!(command.dw10(), 0xDEAD_BEEF);
    assert_eq!(command.dw11(), 0x0BAD_F00D);
    assert_eq!(command.dw12(), 7);
    assert_eq!(command.dw[6], 0x5566_7788);
    assert_eq!(command.dw[7], 0x1122_3344);
    assert_eq!(command.dw[8], 0xDDEE_FF00);
    assert_eq!(command.dw[9], 0x99AA_BBCC);
}

// ---------------------------------------------------------------------------------------------
// Identify + queue create/delete
// ---------------------------------------------------------------------------------------------

/// `Identify`: `CNS` ở `DW10`, `PRP1` trỏ trang 4 KiB; `NSID` bị bỏ qua cho Controller, bắt buộc
/// `>= 1` cho Namespace, còn **danh sách** nhận `0` (mốc bắt đầu — xem [`check_identify_nsid`]);
/// CNS lạ bị từ chối **trước** khi phát lệnh.
#[test]
fn identify_cns_controller_namespace_va_ca_am() {
    let controller = proto::identify(cns::CONTROLLER, 0, 0x8000, 3).expect("controller");
    assert_eq!(controller.opcode(), admin::IDENTIFY);
    assert_eq!(controller.dw10(), u32::from(cns::CONTROLLER));
    assert_eq!(controller.prp1(), 0x8000);
    assert_eq!(controller.prp2(), 0);

    let namespace = proto::identify(cns::NAMESPACE, 1, 0x9000, 4).expect("namespace");
    assert_eq!(namespace.dw10(), u32::from(cns::NAMESPACE));
    assert_eq!(namespace.nsid(), 1);

    let list = proto::identify(cns::NAMESPACE_LIST, 1, 0x9000, 5).expect("list");
    assert_eq!(list.dw10(), 2);
    // **`KT-423g-b`** — quét danh sách lần đầu **phải** gửi `NSID = 0`: QEMU
    // (`nvme_identify_nslist`) chỉ trả namespace có `nsid > min_nsid`; gửi `1` bỏ sót
    // namespace `1` (đo `run2`: danh sách rỗng ⇒ `NvmeError::Namespace`).
    let first = proto::identify(cns::NAMESPACE_LIST, 0, 0x9000, 5).expect("list từ đầu");
    assert_eq!(first.nsid(), 0, "NSID = 0 ⇒ mọi namespace có ID > 0");

    assert_eq!(
        proto::identify(cns::NAMESPACE, 0, 0x8000, 1).err(),
        Some(ProtoError::IdentifyNsid),
        "namespace cần NSID >= 1"
    );
    assert_eq!(
        proto::identify(cns::NAMESPACE, u32::MAX, 0x8000, 1).err(),
        Some(ProtoError::IdentifyNsid),
        "0xFFFFFFFF là broadcast — không có namespace đơn"
    );
    assert_eq!(
        proto::identify(0x7F, 1, 0x8000, 1).err(),
        Some(ProtoError::IdentifyCns)
    );
    assert_eq!(
        proto::identify(cns::CONTROLLER, 0, 0x8002, 1).err(),
        Some(ProtoError::PrpAlignment),
        "PRP1 phải căn DWORD"
    );
    assert_eq!(check_identify_cns(cns::NAMESPACE_LIST), Ok(()));
    assert_eq!(
        check_identify_nsid(cns::CONTROLLER, 9),
        Ok(()),
        "controller bỏ qua NSID"
    );
    assert_eq!(
        check_identify_nsid(cns::NAMESPACE_LIST, 0),
        Ok(()),
        "NSID = 0 = quét danh sách từ đầu (giá trị driver phải gửi)"
    );
    assert_eq!(
        check_identify_nsid(cns::NAMESPACE_LIST, u32::MAX - 1),
        Err(ProtoError::IdentifyNsid),
        "0xFFFF_FFFE không phải NSID hợp lệ cho danh sách"
    );
    assert_eq!(
        check_identify_nsid(cns::NAMESPACE_LIST, u32::MAX),
        Err(ProtoError::IdentifyNsid)
    );
}

/// `CreateIOCQ`: `DW10 = QID | (QSIZE-1) << 16`, `DW11 = PC | (IEN << 1) | (IV << 16)`.
#[test]
fn create_iocq_dw10_dw11_va_iv() {
    let queue = IoQueue {
        qid: 1,
        size: 64,
        cqid: 0,
        iv: 3,
        interrupts: true,
        prp1: 0x80_4000,
    };
    let command = proto::create_iocq(&queue, 9).expect("create iocq");
    assert_eq!(command.opcode(), admin::CREATE_IOCQ);
    assert_eq!(command.nsid(), 0, "admin command: NSID = 0");
    assert_eq!(command.dw10(), 1 | (63 << 16));
    assert_eq!(
        command.dw11(),
        1 | (1 << 1) | (3 << 16),
        "PC=1, IEN=1, IV=3"
    );
    assert_eq!(command.prp1(), 0x80_4000);

    // Poll (D2-275 Q5 #2): IEN = 0, IV = 0.
    let poll = IoQueue {
        interrupts: false,
        iv: 0,
        ..queue
    };
    let command = proto::create_iocq(&poll, 10).expect("poll cq");
    assert_eq!(command.dw11(), 1, "chỉ PC");

    let zero = IoQueue { qid: 0, ..queue };
    assert_eq!(
        proto::create_iocq(&zero, 1).err(),
        Some(ProtoError::QueueId)
    );
    let too_big = IoQueue {
        size: 4097,
        ..queue
    };
    assert_eq!(
        proto::create_iocq(&too_big, 1).err(),
        Some(ProtoError::QueueSize)
    );
    let misaligned = IoQueue {
        prp1: 0x80_4004,
        ..queue
    };
    assert_eq!(
        proto::create_iocq(&misaligned, 1).err(),
        Some(ProtoError::PrpAlignment)
    );
}

/// `CreateIOSQ`: `DW11 = PC | QPRIO << 1 | CQID << 16`; `CQID = 0` vô nghĩa.
#[test]
fn create_iosq_dw11_cqid_va_ca_am() {
    let queue = IoQueue {
        qid: 1,
        size: 128,
        cqid: 1,
        iv: 0,
        interrupts: false,
        prp1: 0x80_8000,
    };
    let command = proto::create_iosq(&queue, 11).expect("create iosq");
    assert_eq!(command.opcode(), admin::CREATE_IOSQ);
    assert_eq!(command.dw10(), 1 | (127 << 16));
    assert_eq!(command.dw11(), 1 | (1 << 16), "PC=1, CQID=1");
    let no_cq = IoQueue { cqid: 0, ..queue };
    assert_eq!(proto::create_iosq(&no_cq, 1).err(), Some(ProtoError::CqId));
}

/// `Delete IOSQ/IOCQ` — `DW10 = QID`; queue 0 (admin) **không** xoá được.
#[test]
fn delete_io_queue_va_queue_id_0() {
    assert_eq!(proto::delete_iosq(2, 4).expect("del sq").dw10(), 2);
    assert_eq!(
        proto::delete_iosq(2, 4).expect("del sq").opcode(),
        admin::DELETE_IOSQ
    );
    assert_eq!(
        proto::delete_iocq(2, 4).expect("del cq").opcode(),
        admin::DELETE_IOCQ
    );
    assert_eq!(proto::delete_iosq(0, 4).err(), Some(ProtoError::QueueId));
    assert_eq!(proto::delete_iocq(0, 4).err(), Some(ProtoError::QueueId));
}

/// Số entry queue: chỉ `2..=4096` (biên 0/1/4097 đỏ); `check_queue_size` là **một** nguồn.
#[test]
fn queue_size_bien_2_va_4096() {
    assert_eq!(check_queue_size(1), Err(ProtoError::QueueSize));
    assert_eq!(check_queue_size(0), Err(ProtoError::QueueSize));
    assert_eq!(check_queue_size(2), Ok(()));
    assert_eq!(check_queue_size(4096), Ok(()));
    assert_eq!(check_queue_size(4097), Err(ProtoError::QueueSize));
}

/// `SetFeatures`/`GetFeatures` cho FID driver dùng; FID lạ và `SEL > 7` bị từ chối.
#[test]
fn features_number_of_queues_va_fid_la() {
    let set = proto::set_features(fid::NUMBER_OF_QUEUES, 0x0003_0003, 2).expect("set");
    assert_eq!(set.opcode(), admin::SET_FEATURES);
    assert_eq!(set.dw10(), u32::from(fid::NUMBER_OF_QUEUES));
    assert_eq!(set.dw11(), 0x0003_0003);
    let get = proto::get_features(fid::NUMBER_OF_QUEUES, 0, 3).expect("get");
    assert_eq!(get.opcode(), admin::GET_FEATURES);
    assert_eq!(get.dw11(), 0);
    assert_eq!(
        proto::get_features(fid::NUMBER_OF_QUEUES, 8, 1).err(),
        Some(ProtoError::FeatureId)
    );
    assert_eq!(
        proto::set_features(0x55, 0, 1).err(),
        Some(ProtoError::FeatureId)
    );

    assert_eq!(proto::number_of_queues_value(1).expect("1 queue"), 0);
    assert_eq!(
        proto::number_of_queues_value(4).expect("4 queue"),
        0x0003_0003
    );
    assert_eq!(proto::decode_number_of_queues(0x0003_0003), (4, 4));
    assert_eq!(
        proto::number_of_queues_value(0).err(),
        Some(ProtoError::QueueSize)
    );
}

// ---------------------------------------------------------------------------------------------
// PRP
// ---------------------------------------------------------------------------------------------

/// Transfer **một trang**: `PRP2 = 0`, `list_len = 0`; offset trong trang giữ nguyên ở 12 bit thấp.
#[test]
fn prp_mot_trang_va_offset() {
    let prp = Prp::for_transfer(0x1234, 512, proto::PAGE_BYTES).expect("1 page");
    assert_eq!(prp.prp1, 0x1234);
    assert_eq!(prp.prp2, 0);
    assert_eq!(prp.list_len, 0);
    assert_eq!(prp.check(0x1234, 512, proto::PAGE_BYTES), Ok(()));
    assert_eq!(Prp::total_pages(0x1234, 512, proto::PAGE_BYTES), Ok(1));
}

/// Transfer **hai trang liền**: `PRP2` = địa chỉ **trang của byte cuối**, căn trang.
#[test]
fn prp_hai_trang_lien_ke() {
    // offset 0xA00 + 0x1000 = 0x1A00 ⇒ 2 trang; byte cuối 0x29FF ⇒ trang 0x2000.
    let prp = Prp::for_transfer(0x1A00, 4096, proto::PAGE_BYTES).expect("2 pages");
    assert_eq!(prp.prp1, 0x1A00);
    assert_eq!(prp.prp2, 0x2000);
    assert_eq!(prp.list_len, 0);
    assert_eq!(prp.check(0x1A00, 4096, proto::PAGE_BYTES), Ok(()));
}

/// **ĐỎ-TRƯỚC #2** — transfer kết thúc **đúng mốc trang** vẫn chỉ 2 trang (không cần danh sách).
///
/// Bản đầu của `Prp::total_pages` dùng `pa + len` thay vì `pa + len - 1`, nên ca này rơi vào
/// 3 trang ⇒ `PrpNeedsList` **oan**; test đỏ trước khi sửa (xem `ĐỎ-TRƯỚC #2` trong `proto.rs`).
#[test]
fn prp_khop_moc_trang_khong_can_danh_sach() {
    assert_eq!(
        Prp::total_pages(0x1000, 8192, proto::PAGE_BYTES),
        Ok(2),
        "8192 B từ mốc trang = đúng 2 trang"
    );
    let prp = Prp::for_transfer(0x1000, 8192, proto::PAGE_BYTES).expect("2 pages");
    assert_eq!(prp.prp2, 0x2000);
    assert_eq!(prp.list_len, 0);
    // Và `len + 1` mới cần trang thứ ba.
    assert_eq!(
        Prp::for_transfer(0x1000, 8193, proto::PAGE_BYTES).err(),
        Some(ProtoError::PrpNeedsList)
    );
}

/// Transfer **> 2 trang**: `PRP2` = trang danh sách (căn trang), `fill_list` ghi địa chỉ các trang
/// 2..n little-endian — nội dung này là thứ thiết bị đọc, nên khẳng định từng byte.
#[test]
fn prp_danh_sach_nhieu_trang() {
    let len = 9000; // 3 trang
    assert_eq!(Prp::total_pages(0x1000, len, proto::PAGE_BYTES), Ok(3));
    assert_eq!(
        Prp::for_transfer(0x1000, len, proto::PAGE_BYTES).err(),
        Some(ProtoError::PrpNeedsList)
    );
    let prp = Prp::listed(0x1000, len, proto::PAGE_BYTES, 0x8000).expect("listed");
    assert_eq!(prp.prp1, 0x1000);
    assert_eq!(prp.prp2, 0x8000);
    assert_eq!(prp.list_len, 2);
    let mut list = [0u8; proto::PAGE_BYTES];
    let written = prp
        .fill_list(0x1000, len, proto::PAGE_BYTES, &mut list)
        .expect("fill list");
    assert_eq!(written, 16, "2 mục × 8 B");
    assert_eq!(
        u64::from_le_bytes([
            list[0], list[1], list[2], list[3], list[4], list[5], list[6], list[7]
        ]),
        0x2000
    );
    assert_eq!(
        u64::from_le_bytes([
            list[8], list[9], list[10], list[11], list[12], list[13], list[14], list[15]
        ]),
        0x3000
    );
    assert_eq!(prp.check(0x1000, len, proto::PAGE_BYTES), Ok(()));
    // Danh sách **không** được dùng cho transfer ≤ 2 trang.
    assert_eq!(
        Prp::listed(0x1000, 512, proto::PAGE_BYTES, 0x8000).err(),
        Some(ProtoError::PrpListMismatch)
    );
}

/// Ca âm PRP: độ dài 0, danh sách lệch trang, danh sách quá dài, buffer quá ngắn, PRP không khớp.
#[test]
fn prp_ca_am_bien_do_dai_va_can_le() {
    assert_eq!(
        Prp::for_transfer(0x1000, 0, proto::PAGE_BYTES).err(),
        Some(ProtoError::PrpLength)
    );
    assert_eq!(
        Prp::listed(0x1000, 9000, proto::PAGE_BYTES, 0x8100).err(),
        Some(ProtoError::PrpAlignment)
    );
    // 514 trang ⇒ danh sách 513 mục > 512.
    let huge = 514 * proto::PAGE_BYTES;
    assert_eq!(
        Prp::listed(0x1000, huge, proto::PAGE_BYTES, 0x8000).err(),
        Some(ProtoError::PrpListTooLong)
    );
    let prp = Prp::listed(0x1000, 9000, proto::PAGE_BYTES, 0x8000).expect("listed");
    let mut small = [0u8; 8];
    assert_eq!(
        prp.fill_list(0x1000, 9000, proto::PAGE_BYTES, &mut small)
            .err(),
        Some(ProtoError::BufferTooSmall)
    );
    // `check` bắt PRP1 sai và PRP2 của ca 2 trang sai.
    let two = Prp::for_transfer(0x1000, 8192, proto::PAGE_BYTES).expect("2 pages");
    assert_eq!(
        two.check(0x2000, 8192, proto::PAGE_BYTES),
        Err(ProtoError::PrpListMismatch)
    );
    assert_eq!(
        Prp::for_transfer(0x1000, 8192, 8192).err(),
        Some(ProtoError::PageSize),
        "MPS khác 4 KiB chưa hỗ trợ"
    );
    assert_eq!(check_page_bytes(proto::PAGE_BYTES), Ok(()));
    assert_eq!(check_page_bytes(2048), Err(ProtoError::PageSize));
}

// ---------------------------------------------------------------------------------------------
// Completion + Status
// ---------------------------------------------------------------------------------------------

/// `Completion` 16 B: `CID[15:0] | P[16] | SF[31:17]`; phase tag quyết định entry có hợp lệ không.
#[test]
fn completion_phase_va_cid() {
    let success = Completion::success(0x1234, 1, 7);
    assert_eq!(success.cid(), 0x1234);
    assert!(success.phase());
    assert!(success.status_field().is_success());
    assert_eq!(success.sqid(), 1);
    assert_eq!(success.sqhd(), 7);
    assert!(success.ok(0x1234));
    assert!(!success.ok(0x1235), "CID khác không phải completion của ta");
    let bytes = success.to_bytes();
    assert_eq!(bytes.len(), proto::CQ_ENTRY_BYTES);
    assert_eq!(Completion::parse(&bytes).expect("parse"), success);
    assert_eq!(
        Completion::parse(&bytes[..15]),
        Err(ProtoError::BufferTooSmall)
    );
}

/// Trạng thái lỗi: `SCT/SC/DNR` giải mã đúng, tên in được, `ok(cid)` **sai** khi có lỗi.
#[test]
fn completion_trang_thai_loi_va_dnr() {
    let lba = StatusField::LBA_OUT_OF_RANGE.with_dnr();
    assert_eq!((lba.sct, lba.sc), (0, 0x80));
    assert!(lba.dnr);
    assert_eq!(lba.name(), "LbaOutOfRange");
    let failure = Completion::failure(9, 0, 3, lba);
    let parsed = Completion::parse(&failure.to_bytes()).expect("parse");
    assert_eq!(parsed.status_field(), lba);
    assert!(!parsed.ok(9), "completion lỗi không bao giờ ok()");

    let opcode = StatusField::INVALID_OPCODE;
    assert_eq!(opcode.raw(), 1);
    assert_eq!(StatusField::from_raw(1), opcode);
    assert_eq!(opcode.name(), "InvalidOpcode");
    let queue_size = StatusField::INVALID_QUEUE_SIZE;
    assert_eq!(queue_size.raw(), 0x102, "SCT 1 << 8 | SC 2");
    assert_eq!(queue_size.name(), "InvalidQueueSize");
    assert_eq!(StatusField::from_raw(0).name(), "Success");
    assert_eq!(
        StatusField::generic(0x77).name(),
        "status",
        "mã lạ không đoán"
    );
    // Trạng thái của lỗi giao thức: lỗi queue là command-specific, lỗi PRP là PRP offset.
    assert_eq!(
        ProtoError::QueueSize.status(),
        StatusField::INVALID_QUEUE_SIZE
    );
    assert_eq!(
        ProtoError::PrpListTooLong.status(),
        StatusField::PRP_OFFSET_INVALID
    );
    assert_eq!(
        ProtoError::LbaOutOfRange.status(),
        StatusField::LBA_OUT_OF_RANGE
    );
    assert_eq!(ProtoError::QueueId.name(), "QueueId");
}

// ---------------------------------------------------------------------------------------------
// Identify Controller / Namespace
// ---------------------------------------------------------------------------------------------

/// Trang Identify Controller 4 KiB: encode → parse **không mất** trường, phần reserved = 0.
#[test]
fn identify_controller_roundtrip_va_mdts() {
    let info = ControllerInfo::sample(2);
    let mut page = [0u8; proto::IDENTIFY_BYTES];
    info.encode(&mut page).expect("encode");
    assert_eq!(&page[4..10], b"VIFAST", "serial ở offset 4");
    assert_eq!(&page[24..28], b"ViFa", "model ở offset 24");
    assert_eq!(&page[64..72], b"0.1.0   ", "firmware ở offset 64");
    assert_eq!(page[77], info.mdts, "MDTS ở offset 77");
    assert_eq!(
        u32::from_le_bytes([page[516], page[517], page[518], page[519]]),
        2
    );
    let parsed = ControllerInfo::parse(&page).expect("parse");
    assert_eq!(parsed, info);
    assert_eq!(parsed.max_sq_entry_bytes(), 64, "SQES[7:4] = 6");
    assert_eq!(parsed.max_cq_entry_bytes(), 16, "CQES[7:4] = 4");
    assert_eq!(
        parsed.max_transfer_bytes(proto::PAGE_BYTES),
        Some(128 * 1024)
    );
    assert_eq!(
        ControllerInfo { mdts: 0, ..info }.max_transfer_bytes(proto::PAGE_BYTES),
        None,
        "MDTS = 0 ⇒ không giới hạn"
    );
    assert_eq!(
        ControllerInfo::parse(&page[..1000]),
        Err(ProtoError::BufferTooSmall)
    );
}

/// Trang Identify Namespace: `NSZE`/`NCAP`/`FLBAS`/`LBAF[FLBAS].DS` — cỡ block suy từ `DS`.
#[test]
fn identify_namespace_roundtrip_va_lba_format() {
    let info = NamespaceInfo::sample(2048);
    let mut page = [0u8; proto::IDENTIFY_BYTES];
    info.encode(&mut page).expect("encode");
    let parsed = NamespaceInfo::parse(&page).expect("parse");
    assert_eq!(parsed, info);
    assert_eq!(parsed.capacity_bytes(), 1024 * 1024);
    assert_eq!(page[130], 9, "DS = 9 (512 B) ở LBAF[0] (offset 128 + 2)");

    // LBA format thứ hai 4 KiB (DS = 12) — `FLBAS = 1`.
    let big = NamespaceInfo {
        nlbaf: 1,
        flbas: 1,
        lba_bytes: 4096,
        ..info
    };
    let mut page = [0u8; proto::IDENTIFY_BYTES];
    big.encode(&mut page).expect("encode 4k");
    let parsed = NamespaceInfo::parse(&page).expect("parse 4k");
    assert_eq!(parsed.lba_bytes, 4096);
    assert_eq!(parsed.flbas, 1);

    // Ca âm: `FLBAS` trỏ format không tồn tại; `NSZE = 0`.
    let bad_flbas = NamespaceInfo { flbas: 2, ..big };
    assert_eq!(
        bad_flbas.encode(&mut [0u8; proto::IDENTIFY_BYTES]),
        Err(ProtoError::LbaFormat)
    );
    let empty = NamespaceInfo { nsze: 0, ..info };
    assert_eq!(
        empty.encode(&mut [0u8; proto::IDENTIFY_BYTES]),
        Err(ProtoError::LbaFormat)
    );
    assert_eq!(
        check_identify_page(&[0u8; 4095]),
        Err(ProtoError::BufferTooSmall)
    );
    assert_eq!(check_identify_page(&[0u8; 4096]), Ok(()));
}

// ---------------------------------------------------------------------------------------------
// Read / Write / Flush + biên LBA
// ---------------------------------------------------------------------------------------------

/// `Read`/`Write`: `SLBA` tách `DW10/DW11`, `NLB` **0's based** ở `DW12`, `NSID` bắt buộc.
#[test]
fn read_write_dw10_dw12_va_nlb() {
    let prp = Prp::for_transfer(0x80_0000, 4096, proto::PAGE_BYTES).expect("prp");
    let read = proto::read(1, 0x1_0000_0002, 8, prp, 21).expect("read");
    assert_eq!(read.opcode(), io::READ);
    assert_eq!(read.nsid(), 1);
    assert_eq!(read.dw10(), 0x0000_0002, "SLBA[31:0]");
    assert_eq!(read.dw11(), 1, "SLBA[63:32]");
    assert_eq!(read.dw12(), 7, "NLB = blocks - 1 (0's based)");
    assert_eq!(read.prp1(), 0x80_0000);

    let write = proto::write(1, 0, 8, prp, 22).expect("write");
    assert_eq!(write.opcode(), io::WRITE);
    assert_eq!(write.dw12(), 7);

    assert_eq!(
        proto::read(0, 0, 1, prp, 1).err(),
        Some(ProtoError::IdentifyNsid)
    );
    assert_eq!(
        proto::read(1, 0, 0, prp, 1).err(),
        Some(ProtoError::BlocksOutOfRange)
    );
    assert_eq!(
        proto::read(1, 0, proto::MAX_BLOCKS + 1, prp, 1).err(),
        Some(ProtoError::BlocksOutOfRange)
    );
}

/// `Flush` — không dữ liệu, `NSID` bắt buộc.
#[test]
fn flush_va_bien_nsid() {
    let flush = proto::flush(1, 5).expect("flush");
    assert_eq!(flush.opcode(), io::FLUSH);
    assert_eq!(flush.dw10(), 0);
    assert_eq!(flush.prp1(), 0);
    assert_eq!(proto::flush(0, 1).err(), Some(ProtoError::IdentifyNsid));
    assert_eq!(
        proto::flush(u32::MAX, 1).err(),
        Some(ProtoError::IdentifyNsid)
    );
}

/// `check_lba`: `SLBA + NLB` không được vượt `NSZE` và không được tràn `u64`.
#[test]
fn check_lba_bien_va_tran_so() {
    assert_eq!(check_lba(0, 2048, 2048), Ok(()));
    assert_eq!(check_lba(2040, 8, 2048), Ok(()));
    assert_eq!(check_lba(2041, 8, 2048), Err(ProtoError::LbaOutOfRange));
    assert_eq!(check_lba(u64::MAX, 2, 2048), Err(ProtoError::LbaOutOfRange));
    assert_eq!(check_lba(0, 0, 2048), Err(ProtoError::BlocksOutOfRange));
    assert_eq!(
        check_lba(0, proto::MAX_BLOCKS + 1, 2048),
        Err(ProtoError::BlocksOutOfRange)
    );
    assert_eq!(check_transfer_len(4096, 8, 512), Ok(4096));
    assert_eq!(
        check_transfer_len(100, 8, 512),
        Err(ProtoError::BufferTooSmall)
    );
}

// ---------------------------------------------------------------------------------------------
// Thanh ghi: CAP / CC / CSTS / AQA / doorbell
// ---------------------------------------------------------------------------------------------

/// `CAP`: `MQES` (0's based) + `TO` (500 ms) + `DSTRD` (4 << n) + `CSS` (bit 0 = NVM) + `MPSMIN`.
#[test]
fn cap_thanh_ghi_va_doorbell_stride() {
    let cap = sample_cap();
    assert_eq!(proto::cap_mqes(cap), 0x3FF);
    assert_eq!(proto::cap_queue_entries(cap), 1024);
    assert!(!proto::cap_cqr(cap));
    assert_eq!(proto::cap_timeout_ms(cap), 7500, "15 × 500 ms");
    assert_eq!(proto::cap_dstrd(cap), 2);
    assert!(!proto::cap_nssrs(cap));
    assert_eq!(proto::cap_css(cap), 1, "chỉ NVM command set");
    assert_eq!(proto::cap_mpsmin(cap), 0);
    assert_eq!(proto::cap_mpsmax(cap), 2);
    assert_eq!(proto::cap_page_bytes(cap), Some(4096));
    assert_eq!(proto::doorbell_stride(cap), 16, "4 << DSTRD");

    // DSTRD = 0 ⇒ doorbell 4 B: SQ0 = 0x1000, CQ0 = 0x1004, SQ1 = 0x1008, CQ1 = 0x100C.
    let base = sample_cap() & !(0xFu64 << 32);
    assert_eq!(proto::doorbell_offset(base, 0, false), Some(0x1000));
    assert_eq!(proto::doorbell_offset(base, 0, true), Some(0x1004));
    assert_eq!(proto::doorbell_offset(base, 1, false), Some(0x1008));
    assert_eq!(proto::doorbell_offset(base, 1, true), Some(0x100C));
    // Với DSTRD = 2 (stride 16): SQ1 = 0x1000 + 2 × 16.
    assert_eq!(proto::doorbell_offset(cap, 1, false), Some(0x1020));
    // qid lớn ⇒ offset lớn dần (không quấn vòng).
    assert!(proto::doorbell_offset(base, 8, false).unwrap_or(0) > 0x1000);
}

/// `CC`: `EN[0] | CSS[6:4] | MPS[10:7] | IOSQES[19:16] | IOCQES[23:20]`; `CSTS` chỉ đọc bit.
#[test]
fn cc_csts_aqa_ma_hoa() {
    let cc =
        proto::cc_enable(proto::PAGE_BYTES, reg::CC_IOSQES_64B, reg::CC_IOCQES_16B).expect("cc");
    assert_eq!(cc, 0x0046_0001, "EN | 6 << 16 | 4 << 20");
    assert!(proto::cc_enabled(cc));
    assert_eq!(proto::cc_shn(cc), 0);
    assert_eq!(
        proto::cc_enable(8192, 6, 4).err(),
        Some(ProtoError::PageSize)
    );
    assert_eq!(
        proto::cc_enable(proto::PAGE_BYTES, 5, 4).err(),
        Some(ProtoError::QueueSize),
        "IOSQES < 6 không chứa nổi entry 64 B"
    );
    assert!(proto::csts_ready(reg::CSTS_RDY));
    assert!(!proto::csts_ready(reg::CSTS_CFS));
    assert!(proto::csts_fatal(reg::CSTS_CFS));
    assert_eq!(proto::csts_shutdown(3 << 2), 3);

    let aqa = proto::aqa_value(64, 64).expect("aqa");
    assert_eq!(aqa, 0x003F_003F);
    assert_eq!(proto::aqa_asqs_entries(aqa), 64);
    assert_eq!(proto::aqa_acqs_entries(aqa), 64);
    assert_eq!(proto::aqa_value(1, 64), Err(ProtoError::QueueSize));
    assert_eq!(proto::vs_major(0x0001_0400), 1);
    assert_eq!(proto::vs_minor(0x0001_0400), 4);
    assert_eq!(proto::vs_tertiary(0x0001_0400), 0);
}

/// `check_sq_entry`/`check_cq_entry` — biên 64/16 B (lỗi có tên, không panic).
#[test]
fn check_entry_bien_64_va_16() {
    assert_eq!(check_sq_entry(&[0u8; 63]), Err(ProtoError::BufferTooSmall));
    assert_eq!(check_sq_entry(&[0u8; 64]), Ok(()));
    assert_eq!(check_cq_entry(&[0u8; 15]), Err(ProtoError::BufferTooSmall));
    assert_eq!(check_cq_entry(&[0u8; 16]), Ok(()));
    assert_eq!(proto::sq_bytes(64), 4096);
    assert_eq!(proto::cq_bytes(64), 1024);
}

// ---------------------------------------------------------------------------------------------
// **`KT-423g-b`** — `DW3` của completion: **dây = nội bộ** (sửa kết luận sai của `KT-423f`)
// ---------------------------------------------------------------------------------------------
//
// NVMe Base Spec 2.0 Figure 93: `DW3[15:0] = CID`, `DW3[16] = P`, `DW3[31:17] = SF`. QEMU ghi
// **đúng** đặc tả (`hw/nvme/ctrl.c`, `nvme_post_cqes`:
// `req->cqe.status = (SF << 1) | P` ở `DW3[31:16]`, `req->cqe.command_id` ở `DW3[15:0]`) ⇒
// **không** có phép đảo bit nào: dạng nội bộ của driver = dạng dây.
//
// Số đo `run2` của `KT-423g-b`: QEMU hoàn thành `Identify Controller` cho lệnh `cid = 0` và ghi
// `DW3 = 0x0001_0000` (`P = 1`, `SF = 0`, `CID = 0`); driver phải đọc **đúng** vậy mới nhận được
// completion đầu. Bước "chuyển đổi" của `KT-423f` đọc thành `cid = 1, phase = false` ⇒
// `# nvme: init fail name=Timeout` **giả** dù thiết bị đã ghi `page0 = 0x1af41b36`, `nn = 256`.
// Hai ca đầu dưới đây **ĐỎ-TRƯỚC #1/#2**: trên mã `KT-423f` (có chuyển đổi) chúng đỏ.

/// **ĐỎ-TRƯỚC #1** — `DW3` **đo được** từ QEMU cho `Identify Controller` `cid = 0` thành công
/// (`0x0001_0000`) phải giải ra `cid = 0`, `P = 1`, `SF = 0` (đúng như thiết bị đã ghi).
#[test]
fn do_truoc_1_dw3_qemu_identify_controller_cid0_thanh_cong() {
    let mut bytes = [0u8; 16];
    bytes[12..16].copy_from_slice(&0x0001_0000u32.to_le_bytes());
    let completion = Completion::parse(&bytes).expect("16 B hợp lệ");
    assert_eq!(completion.cid(), 0, "CID ở DW3[15:0]");
    assert!(completion.phase(), "P ở DW3[16] = 1");
    assert!(
        completion.status_field().is_success(),
        "SF ở DW3[31:17] = 0"
    );
}

/// **ĐỎ-TRƯỚC #2** — completion **lỗi** trên dây: `CID = 7`, `P = 1`, `SF = 0x2`
/// (`Invalid Field`) ⇒ `DW3 = (0x2 << 17) | (1 << 16) | 7 = 0x0005_0007`; driver phải đọc
/// **đúng** `CID`/`P`/`SF` và **không** báo thành công.
#[test]
fn do_truoc_2_dw3_day_loi_khong_thanh_cong_gia() {
    let mut bytes = [0u8; 16];
    bytes[12..16].copy_from_slice(&0x0005_0007u32.to_le_bytes());
    let completion = Completion::parse(&bytes).expect("16 B hợp lệ");
    assert_eq!(completion.cid(), 7);
    assert!(completion.phase());
    assert_eq!(
        completion.status_field(),
        StatusField::INVALID_FIELD,
        "SF đọc đúng từ DW3[31:17] (SC=0x2, DNR=0)"
    );
    assert!(!completion.status_field().is_success());
}

/// `to_bytes` phát **đúng dạng dây** (= nội bộ): `build(cid=7, P=1, SF=0)` ⇒ `DW3 = 0x0001_0007`.
#[test]
fn to_bytes_phat_dw3_theo_dinh_dang_day() {
    let completion = Completion::build(7, 0, 0, 0, StatusField::SUCCESS, true);
    let bytes = completion.to_bytes();
    assert_eq!(
        u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]),
        0x0001_0007
    );
    // `status` nội bộ **chính là** DW3 trên dây (CID thấp, P bit 16, SF từ bit 17).
    assert_eq!(completion.status, 7 | (1 << 16));
}

/// Round-trip `build` → `to_bytes` → `parse` cho nhiều tổ hợp (CID biên, phase, lỗi).
#[test]
fn round_trip_build_to_bytes_parse() {
    let cases = [
        (0u16, true, StatusField::SUCCESS),
        (1, false, StatusField::SUCCESS),
        (0xFFFF, true, StatusField::SUCCESS),
        (42, true, StatusField::INVALID_FIELD.with_dnr()),
        (9, false, StatusField::DATA_TRANSFER_ERROR.with_dnr()),
    ];
    for (cid, phase, status) in cases {
        let built = Completion::build(cid, 3, 5, 0xDEAD_BEEF, status, phase);
        let parsed = Completion::parse(&built.to_bytes()).expect("round-trip");
        assert_eq!(parsed.cid(), cid);
        assert_eq!(parsed.phase(), phase);
        assert_eq!(parsed.status_field(), status);
        assert_eq!(parsed.result, 0xDEAD_BEEF);
        assert_eq!(parsed.sqid(), 3);
        assert_eq!(parsed.sqhd(), 5);
    }
}

/// `wire_dw3`/`from_wire_dw3` **đồng nhất** (dây = nội bộ) trên toàn miền `u32` (lấy mẫu rộng).
#[test]
fn wire_va_noi_bo_la_nghich_dao() {
    for wire in [
        0u32,
        1,
        0x0001_0000,
        0xFFFF_FFFF,
        0x8001_FFFF,
        0x0007_0005,
        0x1234_ABCD,
    ] {
        let internal = Completion::from_wire_dw3(wire);
        let back = Completion {
            result: 0,
            sq: 0,
            status: internal,
        };
        assert_eq!(back.wire_dw3(), wire, "dw3=0x{wire:08x}");
    }
}

/// `success(...)`/`failure(...)` sau khi qua dây vẫn mang đúng `P`/`SF` (dùng bởi model host).
#[test]
fn success_failure_qua_day_giu_phase_va_status() {
    let ok = Completion::success(3, 0, 1).to_bytes();
    let parsed = Completion::parse(&ok).expect("16 B");
    assert_eq!(parsed.cid(), 3);
    assert!(parsed.phase());
    assert!(parsed.status_field().is_success());

    let bad = Completion::failure(4, 0, 1, StatusField::INVALID_OPCODE.with_dnr()).to_bytes();
    let parsed = Completion::parse(&bad).expect("16 B");
    assert_eq!(parsed.cid(), 4);
    assert!(!parsed.status_field().is_success());
}
