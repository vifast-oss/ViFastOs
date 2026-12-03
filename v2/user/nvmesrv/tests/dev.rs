// SPDX-License-Identifier: MIT OR Apache-2.0
//! Host test của **driver poll** (`vifast_nvmesrv::dev`) trên rig giả `FakeMmio`/`FakeDma`.
//!
//! Không cap, không VM, không QEMU: toàn bộ chuỗi `reset → AQA/ASQ/ACQ → CC.EN → CSTS.RDY →
//! Identify ×3 → SetFeatures → CreateIOCQ/CreateIOSQ` + `Read`/`Write`/`Flush` + mọi đường lỗi
//! chạy trên hai impl giả. Bằng chứng QEMU `-device nvme` là `KT-423g`.
//!
//! Nhóm ca:
//!
//! | Nhóm | Điều phải đúng |
//! |---|---|
//! | Khởi tạo | Identify Controller/Namespace **đọc thật** từ DMA, `SetFeatures` lấy số queue, tạo cặp I/O |
//! | Dữ liệu | `Write` → `Read` trả **đúng byte**; 1 trang, 2 trang, và **danh sách PRP** (> 2 trang) |
//! | Fail-closed | không `RDY` ⇒ `NotReady`; thiếu namespace; thiếu DMA; lỗi thiết bị ⇒ `Status` |
//! | Định vị | `Attach`/`MapIo` ⇒ `NotSupported` 18, **0** invocation; `IOVA = PA` kiểm căn trang |

mod rig;

use vifast_nvmesrv::dev::{
    abi_code, attach, map_io, pa_only, placement, write_not_found, Kind, Nvme, NvmeError, Plan,
    Probe, DATA_BYTES, NOT_SUPPORTED, SPIN_LIMIT,
};
use vifast_nvmesrv::proto::{self, ProtoError, StatusField};
use vifast_pcidrv::cap::BootCaps;
use vifast_pcidrv::error::DriverError;
use vifast_pcidrv::invoke::Invoke;
use vifast_pcidrv::scan::Bdf;

use rig::{Model, Rig, DMA_BYTES, NSZE};

/// Mẫu byte xác định cho mỗi vị trí (bắt lỗi copy lệch/thiếu).
fn pattern(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|index| (index as u8).wrapping_mul(31).wrapping_add(seed))
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Khởi tạo
// ---------------------------------------------------------------------------------------------

/// Khởi tạo **đầy đủ** trên rig lành: Identify Controller (NN, MDTS, VWC) + Namespace (`NSZE`,
/// `FLBA` 512 B) + `SetFeatures(Number of Queues)` + một cặp I/O queue; evidence in ra 4 dòng.
#[test]
fn init_day_du_identify_va_tao_queue() {
    let rig = Rig::healthy();
    let nvme = Nvme::new(rig.mmio(), rig.dma(), Plan::default()).expect("init");

    assert_eq!(nvme.controller().nn, 1);
    assert_eq!(nvme.controller().mdts, 5);
    assert_eq!(nvme.controller().vwc, 1);
    assert_eq!(nvme.controller().max_sq_entry_bytes(), 64);
    assert_eq!(nvme.nsid(), 1);
    assert_eq!(nvme.blocks(), NSZE);
    assert_eq!(nvme.lba_bytes(), 512);
    assert_eq!(nvme.namespace().capacity_bytes(), 1024 * 1024);
    assert_eq!(nvme.page_bytes(), proto::PAGE_BYTES);
    assert_eq!(nvme.cap(), rig.model.borrow().cap);

    let report = nvme.report();
    assert_eq!(report.version, 0x0001_0400, "VS đọc từ thanh ghi");
    assert_eq!(report.mqes_entries, 1024);
    assert_eq!(report.dstrd, 0);
    assert_eq!(report.timeout_ms, 7500);
    assert_eq!(report.admin_entries, 64);
    assert_eq!(report.io_entries, 64);
    assert_eq!(report.io_queues, 1);
    assert_eq!(report.nsid, 1);
    assert_eq!(report.nsze, NSZE);
    assert_eq!(report.lba_bytes, 512);
    assert_eq!(report.requests, 6, "3 Identify + SetFeatures + 2 Create");
    assert_eq!(report.dma_base_pa, rig::DMA_BASE_PA);
    assert_eq!(
        report.io_sq_pa % proto::PAGE_BYTES as u64,
        0,
        "vùng queue căn trang"
    );
    assert_eq!(rig.faults.get(), 0, "không MMIO/DMA ngoài biên");

    let mut evidence = String::new();
    report.write_evidence(&mut evidence).expect("evidence");
    assert_eq!(evidence.lines().count(), 4);
    assert!(evidence.contains("# nvme: ver=1.4 cap=0x"), "{evidence}");
    assert!(
        evidence.contains("# nvme: nn=1 nsid=1 nsze=2048 lba=512"),
        "{evidence}"
    );
    assert!(evidence.contains("# nvme: req=6 rd=0 wr=0 flush=0 err=0 timeout=0"));
}

/// `SetFeatures(Number of Queues)`: controller **cấp ít hơn** ⇒ driver dùng số nó cấp (không đoán).
#[test]
fn set_features_so_queue_controller_cap() {
    let mut model = Model::healthy();
    model.granted_queues = Some(1);
    let rig = Rig::with_model(model, DMA_BYTES);
    let nvme = Nvme::new(rig.mmio(), rig.dma(), Plan::default()).expect("init");
    assert_eq!(nvme.report().io_queues, 1);

    // Controller cấp **nhiều hơn** xin ⇒ driver không mở thêm queue (chỉ dùng cái đã tạo).
    let mut model = Model::healthy();
    model.granted_queues = Some(4);
    let rig = Rig::with_model(model, DMA_BYTES);
    let nvme = Nvme::new(rig.mmio(), rig.dma(), Plan::default()).expect("init");
    assert_eq!(nvme.report().io_queues, 1, "không vượt số queue đã tạo");
}

/// Chế độ **admin-only** (`io_queues = 0`): khởi tạo xong nhưng đọc/ghi bị chặn **trước** khi phát
/// lệnh (`Plan`), không đợi timeout.
#[test]
fn admin_only_va_read_bi_chan() {
    let rig = Rig::healthy();
    let mut nvme = Nvme::new(rig.mmio(), rig.dma(), Plan::admin_only()).expect("admin only");
    assert_eq!(nvme.report().io_queues, 0);
    assert_eq!(nvme.report().requests, 3, "chỉ 3 Identify");
    let mut buffer = [0u8; 512];
    assert_eq!(
        nvme.read(0, 1, &mut buffer).err(),
        Some(NvmeError::Plan),
        "không có queue I/O ⇒ không phát lệnh"
    );
}

// ---------------------------------------------------------------------------------------------
// Dữ liệu
// ---------------------------------------------------------------------------------------------

/// Ghi 8 block (4 KiB = **một trang**) rồi đọc lại: byte **y nguyên**, bộ đếm đúng, 0 fault.
#[test]
fn ghi_roi_doc_lai_mot_trang() {
    let rig = Rig::healthy();
    let mut nvme = Nvme::new(rig.mmio(), rig.dma(), Plan::default()).expect("init");
    let payload = pattern(8 * 512, 7);
    assert_eq!(nvme.write(4, &payload).expect("write"), 8);
    let mut read_back = vec![0xAAu8; payload.len()];
    nvme.read(4, 8, &mut read_back).expect("read");
    assert_eq!(read_back, payload, "byte phải y nguyên");
    let report = nvme.report();
    assert_eq!((report.writes, report.reads, report.flushes), (1, 1, 0));
    assert_eq!(report.errors, 0);
    assert_eq!(
        rig.model.borrow().transfers,
        2,
        "một chiều ghi, một chiều đọc"
    );
    assert_eq!(rig.faults.get(), 0);
}

/// 16 block (8 KiB) trải **hai trang**: PRP2 là địa chỉ trang thứ hai, không cần danh sách.
#[test]
fn doc_ghi_hai_trang_lien_ke() {
    let rig = Rig::healthy();
    let mut nvme = Nvme::new(rig.mmio(), rig.dma(), Plan::default()).expect("init");
    let payload = pattern(16 * 512, 3);
    nvme.write(0, &payload).expect("write");
    let mut read_back = vec![0u8; payload.len()];
    nvme.read(0, 16, &mut read_back).expect("read");
    assert_eq!(read_back, payload);
}

/// 32 block (16 KiB) trải **bốn trang** ⇒ bắt buộc dùng **danh sách PRP**; đọc lại đúng byte.
///
/// Đây là ca duy nhất chạm [`proto::Prp::listed`]/`fill_list` từ driver: sai một mục trong danh
/// sách thì rig giả trả `PRP Offset Invalid` và driver đỏ.
#[test]
fn doc_ghi_qua_danh_sach_prp() {
    let rig = Rig::healthy();
    let mut nvme = Nvme::new(rig.mmio(), rig.dma(), Plan::default()).expect("init");
    let payload = pattern(DATA_BYTES, 11);
    assert_eq!(payload.len(), 16 * 1024);
    nvme.write(64, &payload).expect("write list");
    let mut read_back = vec![0u8; payload.len()];
    nvme.read(64, 32, &mut read_back).expect("read list");
    assert_eq!(read_back, payload);
    assert_eq!(rig.model.borrow().transfers, 2);
    assert_eq!(rig.faults.get(), 0);
}

/// `Flush` — controller có `VWC` ⇒ gửi lệnh thật; bộ đếm tăng.
#[test]
fn flush_khi_co_vwc() {
    let rig = Rig::healthy();
    let mut nvme = Nvme::new(rig.mmio(), rig.dma(), Plan::default()).expect("init");
    nvme.flush().expect("flush");
    assert_eq!(nvme.counters().3, 1);
}

// ---------------------------------------------------------------------------------------------
// Fail-closed
// ---------------------------------------------------------------------------------------------

/// Controller **không** bật `CSTS.RDY` sau `CC.EN` ⇒ [`NvmeError::NotReady`] sau trần vòng poll.
#[test]
fn khong_ready_tra_not_ready() {
    let mut model = Model::healthy();
    model.ready_on_cc = false;
    let rig = Rig::with_model(model, DMA_BYTES);
    let plan = Plan {
        spin_limit: 16,
        ..Plan::default()
    };
    assert_eq!(
        Nvme::new(rig.mmio(), rig.dma(), plan).err(),
        Some(NvmeError::NotReady)
    );
    assert_eq!(NvmeError::NotReady.name(), "NotReady");
}

/// `NN = 0` / danh sách namespace rỗng ⇒ [`NvmeError::Namespace`] (không đoán `NSID = 1`).
#[test]
fn thieu_namespace_tra_namespace() {
    let mut model = Model::healthy();
    model.has_namespace = false;
    let rig = Rig::with_model(model, DMA_BYTES);
    assert_eq!(
        Nvme::new(rig.mmio(), rig.dma(), Plan::default()).err(),
        Some(NvmeError::Namespace)
    );
    assert_eq!(NvmeError::Namespace.name(), "Namespace");
}

/// Arena DMA quá nhỏ cho Admin SQ ⇒ [`NvmeError::Dma`] **trước** khi chạm thiết bị.
#[test]
fn arena_qua_nho_tra_dma() {
    let rig = Rig::with_model(Model::healthy(), 2048);
    assert_eq!(
        Nvme::new(rig.mmio(), rig.dma(), Plan::default()).err(),
        Some(NvmeError::Dma)
    );
}

/// `CreateIOSQ` bị controller từ chối (command-specific) ⇒ [`NvmeError::Status`] giữ **mã gốc**.
#[test]
fn create_iosq_bi_tu_choi_tra_status() {
    let mut model = Model::healthy();
    model.reject_iosq = true;
    let rig = Rig::with_model(model, DMA_BYTES);
    let error = Nvme::new(rig.mmio(), rig.dma(), Plan::default()).err();
    match error {
        Some(NvmeError::Status(status)) => {
            assert_eq!(status, StatusField::INVALID_QUEUE_ID.with_dnr());
            assert!(status.dnr, "lỗi vĩnh viễn phải có DNR");
            assert_eq!(status.name(), "InvalidQueueId");
        }
        other => panic!("phải là Status, nhận {other:?}"),
    }
}

/// Lệnh I/O bị thiết bị trả lỗi ⇒ [`NvmeError::Status`] + bộ đếm `errors`; driver **không** đọc
/// dữ liệu rác từ đệm.
#[test]
fn lenh_io_loi_tra_status() {
    let rig = Rig::healthy();
    let mut nvme = Nvme::new(rig.mmio(), rig.dma(), Plan::default()).expect("init");
    rig.model.borrow_mut().fail_next = Some(StatusField::DATA_TRANSFER_ERROR.with_dnr());
    let mut buffer = [0u8; 512];
    assert_eq!(
        nvme.read(0, 1, &mut buffer).err(),
        Some(NvmeError::Status(
            StatusField::DATA_TRANSFER_ERROR.with_dnr()
        ))
    );
    assert_eq!(nvme.report().errors, 1);
    assert_eq!(
        nvme.report().reads,
        0,
        "lệnh lỗi không được đếm là đọc xong"
    );
}

/// Controller **không** có volatile write cache ⇒ `Flush` trả [`NvmeError::Capability`] và **không**
/// phát lệnh (không gửi lệnh vô nghĩa).
#[test]
fn khong_vwc_flush_bi_chan() {
    let mut model = Model::healthy();
    model.vwc = 0;
    let rig = Rig::with_model(model, DMA_BYTES);
    let mut nvme = Nvme::new(rig.mmio(), rig.dma(), Plan::default()).expect("init");
    assert_eq!(nvme.flush().err(), Some(NvmeError::Capability));
    assert_eq!(nvme.report().flushes, 0);
}

/// Transfer vượt đệm driver / vượt `MDTS`, và LBA ngoài namespace ⇒ lỗi **trước** khi phát lệnh.
#[test]
fn transfer_qua_lon_va_lba_ngoai() {
    let rig = Rig::healthy();
    let mut nvme = Nvme::new(rig.mmio(), rig.dma(), Plan::default()).expect("init");
    let mut buffer = vec![0u8; 33 * 512];
    assert_eq!(
        nvme.read(0, 33, &mut buffer).err(),
        Some(NvmeError::TransferTooLarge),
        "33 block = 16.896 B > đệm 16 KiB"
    );
    assert_eq!(
        nvme.read(NSZE, 1, &mut buffer).err(),
        Some(NvmeError::Proto(ProtoError::LbaOutOfRange)),
        "LBA = NSZE là quá biên"
    );
    assert_eq!(nvme.report().requests, 6, "không có lệnh nào được phát");
}

/// `MDTS` nhỏ (2 trang = 8 KiB) ⇒ transfer 16 KiB bị chặn dù đệm còn chỗ.
#[test]
fn mdts_chan_transfer_lon() {
    let mut model = Model::healthy();
    model.mdts = 1; // 2^1 × 4 KiB = 8 KiB
    let rig = Rig::with_model(model, DMA_BYTES);
    let mut nvme = Nvme::new(rig.mmio(), rig.dma(), Plan::default()).expect("init");
    let mut buffer = vec![0u8; 32 * 512];
    assert_eq!(
        nvme.read(0, 32, &mut buffer).err(),
        Some(NvmeError::TransferTooLarge)
    );
    let mut small = vec![0u8; 16 * 512];
    nvme.read(0, 16, &mut small).expect("8 KiB vẫn được");
}

// ---------------------------------------------------------------------------------------------
// Định vị: IOVA = PA (`D2-275` Q5 #2)
// ---------------------------------------------------------------------------------------------

/// `Invoke` **đếm** — chứng minh `Attach`/`MapIo` không gọi kernel một lần nào.
#[derive(Default)]
struct CountingInvoke {
    calls: usize,
}

impl Invoke for CountingInvoke {
    fn invoke(&mut self, _cap: u64, _method: u32, _args: [u64; 4]) -> Result<(u64, u64), u64> {
        self.calls += 1;
        Ok((0, 0))
    }
}

/// `IOSpace.Attach` và `Frame.MapIo` **luôn** `NotSupported` (**18**) — đường bình thường của ảnh
/// không IOMMU; **0** invocation (không đoán, không `Ok` giả).
#[test]
fn attach_map_io_not_supported_18() {
    let mut invoke = CountingInvoke::default();
    let caps = BootCaps::new(35, 36, 37, 38, 39);
    let bdf = Bdf::new(0, 4, 0).expect("bdf");
    let attach_error = attach(&mut invoke, &caps, bdf).expect_err("attach phải hỏng");
    assert_eq!(attach_error, DriverError::NotSupported);
    assert_eq!(attach_error.code(), 18, "NotSupported = 18 (spec/abi.toml)");
    let map_error = map_io(&mut invoke).expect_err("map_io phải hỏng");
    assert_eq!(map_error.code(), 18);
    assert_eq!(invoke.calls, 0, "không chạm kernel lần nào");
    // Mã 18 lấy **từ bảng sinh từ `spec/abi.toml`** (`vifast_abi::ERRORS`), không chép tay.
    assert_eq!(NOT_SUPPORTED, 18, "NotSupported = 18");
    assert_eq!(abi_code("NotSupported"), 18);
    assert_eq!(NOT_SUPPORTED, DriverError::NotSupported.code());
    assert_eq!(
        abi_code("KhongCoMaNay"),
        u64::MAX,
        "tên lạ ⇒ không phải mã ABI hợp lệ (fail-closed)"
    );
}

/// `IOVA = PA`: PA thật từ `Frame.GetAddress` phải căn trang và khác 0; `0`/lệch trang bị từ chối.
#[test]
fn pa_only_kiem_can_trang() {
    assert_eq!(pa_only(0).err(), Some(DriverError::InvalidArgument));
    assert_eq!(pa_only(0x1234).err(), Some(DriverError::Alignment));
    assert_eq!(pa_only(0x0080_0000), Ok(0x0080_0000));
    assert_eq!(placement(0x3000_0000), Ok(0x3000_0000));
    assert_eq!(placement(0x3000_0100).err(), Some(DriverError::Alignment));
}

/// Ca âm `Kind`/`Plan`: kế hoạch vô lý bị chặn **trước** khi cấp DMA.
#[test]
fn plan_vo_ly_bi_chan() {
    let rig = Rig::healthy();
    let plan = Plan {
        admin_entries: 1,
        ..Plan::default()
    };
    assert_eq!(
        Nvme::new(rig.mmio(), rig.dma(), plan).err(),
        Some(NvmeError::Plan)
    );
    let rig = Rig::healthy();
    let plan = Plan {
        io_queues: 2,
        ..Plan::default()
    };
    assert_eq!(
        Nvme::new(rig.mmio(), rig.dma(), plan).err(),
        Some(NvmeError::Plan)
    );
    assert_eq!(Kind::Admin as usize, 0);
    assert_eq!(Kind::Io as usize, 1);
    assert_eq!(SPIN_LIMIT, 1 << 20);
    // Ánh xạ lỗi → mã ABI / trạng thái NVMe **gốc** (evidence không tự chế số).
    assert_eq!(NvmeError::Proto(ProtoError::PageSize).abi_code(), Some(18));
    assert_eq!(NvmeError::Timeout.abi_code(), None);
    assert_eq!(NvmeError::Timeout.status(), None);
    assert_eq!(
        NvmeError::Status(StatusField::INVALID_OPCODE).status(),
        Some(StatusField::INVALID_OPCODE)
    );
    assert_eq!(
        NvmeError::Proto(ProtoError::LbaOutOfRange).status(),
        Some(StatusField::LBA_OUT_OF_RANGE)
    );
}

// ---------------------------------------------------------------------------------------------
// Evidence của chương trình probe
// ---------------------------------------------------------------------------------------------

/// Hai dạng dòng `# nvme:` của `[[bin]] nvmesrv` — chương trình và test dùng **cùng** hàm, nên
/// `pv_need` của `KT-423g` không thể lệch với thứ host test kiểm.
#[test]
fn evidence_probe_found_va_not_found() {
    let mut not_found = String::new();
    write_not_found(&mut not_found, 0x3000_0000).expect("not found");
    assert_eq!(not_found, "# nvme: found=0 ecam=0x30000000 map=ok");

    let probe = Probe {
        bdf: 0,
        vendor: 0x1B36,
        device: 0x0010,
        class: 0x0001_0802,
        bar0: 0xFE00_0000,
        cap: 0x0F00_3FFF,
        version: 0x0001_0400,
    };
    let mut found = String::new();
    probe
        .write_evidence(&mut found, 0x3000_0000)
        .expect("found");
    assert!(found.starts_with("# nvme: found=1 bdf=0x0 vendor=0x1b36 device=0x0010"));
    assert!(found.contains("class=0x10802"));
    assert!(found.contains("bar0=0xfe000000"));
    assert!(found.contains("cap=0xf003fff"));
    assert!(found.contains("vs=0x10400"));
    assert!(found.ends_with("ecam=0x30000000 map=ok"));
}
