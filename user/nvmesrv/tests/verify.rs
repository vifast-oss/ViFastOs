// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423g`** (W9b-2) — host test của **kế hoạch + kiểm chứng I/O thật**
//! ([`vifast_nvmesrv::verify`]): ghi mẫu → `Flush` → đọc lại → so **từng byte**, và mọi đường
//! từ chối của kế hoạch (`KT-423g` mục 3: LBA ngoài dung lượng, transfer > `MDTS`, thiếu
//! namespace).
//!
//! Không cap, không VM, không QEMU: chạy trên rig giả `FakeMmio`/`FakeDma` (mô hình controller +
//! đĩa) đã dùng cho 49 ca của `KT-423b`. Bằng chứng QEMU `-device nvme` là `v2/test/boot/nvme.sh`.
//!
//! Nhóm ca:
//!
//! | Nhóm | Điều phải đúng |
//! |---|---|
//! | Dương | 1 block / 8 block / **32 block** (`DATA_BYTES`, PRP list) ghi rồi đọc lại khớp **từng byte**; bộ đếm `writes/reads/flushes` tăng đúng |
//! | Kế hoạch | `bytes = 0`, lệch block, `> MDTS`, `> DATA_BYTES`, `slba + blocks > NSZE`, `NSID = 0`, namespace rỗng — mỗi lỗi **có tên** riêng |
//! | Mẫu | tất định theo `(seed, index)`, phát hiện lệch **một byte** và báo **đúng chỉ số** |
//! | Digest | FNV-1a 64 bit — pin giá trị cho vector biết trước (không phải SHA-256) |
//! | Evidence | bốn dòng `# nvme:` đúng **nguyên văn** mà `v2/test/boot/nvme.sh` neo |

mod rig;

use vifast_nvmesrv::dev::{Nvme, NvmeError, Plan, DATA_BYTES};
use vifast_nvmesrv::proto::{ControllerInfo, NamespaceInfo};
use vifast_nvmesrv::verify::{
    byte_at, check, digest, fill, plan, roundtrip, VerifyError, VerifyReport, PATTERN_SEED,
};

use rig::{Model, Rig, DMA_BYTES};

/// Namespace giả của rig: 2048 block × 512 B (`rig::NSZE`).
const NSZE: u64 = rig::NSZE;
/// Cỡ logical block của rig.
const LBA: u32 = rig::LBA_BYTES;

/// Namespace "chuẩn" để gọi [`plan`] trực tiếp (không cần driver).
fn namespace() -> NamespaceInfo {
    NamespaceInfo::sample(NSZE)
}

/// Controller "chuẩn" của rig (`MDTS = 5` ⇒ trần `2^5 × 4 KiB = 128 KiB`, nhưng đệm dữ liệu của
/// driver chỉ `DATA_BYTES` = 16 KiB ⇒ trần thật là 16 KiB).
fn controller() -> ControllerInfo {
    ControllerInfo::sample(1)
}

// ---------------------------------------------------------------------------------------------
// Dương: ghi → flush → đọc lại → so từng byte
// ---------------------------------------------------------------------------------------------

/// Một block 512 B: đường ngắn nhất của `write`/`read` (PRP1 một trang).
#[test]
fn roundtrip_mot_block_khop_tung_byte() {
    let rig = Rig::healthy();
    let mut driver = Nvme::new(rig.mmio(), rig.dma(), Plan::default()).expect("init");
    let mut payload = [0u8; 512];
    let report = roundtrip(&mut driver, 0, &mut payload, PATTERN_SEED).expect("roundtrip 1 block");

    assert_eq!(report.slba, 0);
    assert_eq!(report.blocks, 1);
    assert_eq!(report.bytes, 512);
    assert!(report.flushed, "controller có VWC ⇒ Flush phải phát");
    assert_eq!(
        report.digest,
        digest(&payload),
        "digest của evidence = digest byte đọc lại"
    );
    // Ba bộ đếm của driver: **một** write, **một** read, **một** flush — không có lệnh thừa.
    let counters = driver.report();
    assert_eq!(
        (counters.writes, counters.reads, counters.flushes),
        (1, 1, 1)
    );
    // Đĩa giả **thật sự** đã đổi: byte đầu của ổ khớp mẫu (không phải "đọc lại từ đệm của driver").
    assert_eq!(rig.model.borrow().disk[0], byte_at(0, PATTERN_SEED));
    assert_eq!(rig.model.borrow().disk[511], byte_at(511, PATTERN_SEED));
}

/// 8 block = 4 KiB: PRP1 một trang, biên đúng một trang.
#[test]
fn roundtrip_tron_mot_trang() {
    let rig = Rig::healthy();
    let mut driver = Nvme::new(rig.mmio(), rig.dma(), Plan::default()).expect("init");
    let mut payload = [0u8; 4096];
    let report = roundtrip(&mut driver, 8, &mut payload, 7).expect("roundtrip 4 KiB");
    assert_eq!((report.blocks, report.bytes), (8, 4096));
    assert_eq!(report.slba, 8);
    assert!(check(&payload, 7).is_ok());
}

/// 32 block = **`DATA_BYTES`** (16 KiB = 4 trang) ⇒ buộc driver dùng **danh sách PRP** — hình dạng
/// mà `KT-423b` chỉ kiểm được trên host; đây là ca lớn nhất còn vừa đệm dữ liệu.
#[test]
fn roundtrip_toi_da_dem_du_lieu_qua_prp_list() {
    let rig = Rig::healthy();
    let mut driver = Nvme::new(rig.mmio(), rig.dma(), Plan::default()).expect("init");
    let mut payload = std::vec![0u8; DATA_BYTES];
    let report = roundtrip(&mut driver, 0, &mut payload, 0xDEAD_BEEF).expect("roundtrip 16 KiB");
    assert_eq!(report.blocks, (DATA_BYTES / LBA as usize) as u32);
    assert_eq!(report.bytes, DATA_BYTES);
    assert!(
        check(&payload, 0xDEAD_BEEF).is_ok(),
        "16 KiB khớp từng byte"
    );
    // Vùng đệm dữ liệu của driver và mô hình đều đã đi qua `transfers`.
    assert!(rig.model.borrow().transfers >= 2, "ít nhất write + read");
}

// ---------------------------------------------------------------------------------------------
// Kế hoạch — mọi lỗi **có tên**
// ---------------------------------------------------------------------------------------------

/// `bytes = 0` và độ dài **lẻ block** — hai lỗi hình dạng khác nhau, không được gộp.
#[test]
fn plan_tu_choi_rong_va_lech_block() {
    let ns = namespace();
    let ctrl = controller();
    assert_eq!(
        plan(1, &ns, &ctrl, 4096, 0, 0).err(),
        Some(VerifyError::Empty)
    );
    for bytes in [1usize, 511, 513, 1023] {
        assert_eq!(
            plan(1, &ns, &ctrl, 4096, 0, bytes).err(),
            Some(VerifyError::Unaligned(bytes)),
            "bytes={bytes} phải bị từ chối là lẻ block"
        );
    }
}

/// `lba` ngoài dung lượng (`NSZE`): biên dưới (block cuối) hợp lệ, biên trên bị chặn — và ca
/// **tràn `u64`** cũng phải ra `LbaOutOfRange`, không panic.
#[test]
fn plan_chan_lba_ngoai_dung_luong() {
    let ns = namespace();
    let ctrl = controller();
    // Block cuối cùng: `NSZE - 1` ⇒ hợp lệ.
    assert_eq!(
        plan(1, &ns, &ctrl, 4096, NSZE - 1, 512).map(|p| p.blocks),
        Ok(1)
    );
    // Bắt đầu đúng `NSZE` ⇒ ngoài (0 block còn lại).
    assert_eq!(
        plan(1, &ns, &ctrl, 4096, NSZE, 512).err(),
        Some(VerifyError::LbaOutOfRange {
            slba: NSZE,
            blocks: 1,
            nsze: NSZE
        })
    );
    // Nửa cuối: `NSZE - 1` + 2 block ⇒ vượt 1 block.
    assert_eq!(
        plan(1, &ns, &ctrl, 4096, NSZE - 1, 1024).err(),
        Some(VerifyError::LbaOutOfRange {
            slba: NSZE - 1,
            blocks: 2,
            nsze: NSZE
        })
    );
    // Tràn `slba + blocks` ⇒ cùng mã, không panic.
    assert_eq!(
        plan(1, &ns, &ctrl, 4096, u64::MAX, 512).err(),
        Some(VerifyError::LbaOutOfRange {
            slba: u64::MAX,
            blocks: 1,
            nsze: NSZE
        })
    );
}

/// `MDTS` là trần **của controller**; `DATA_BYTES` là trần **của driver**. Trần thật là số nhỏ
/// hơn — ca này chốt cả hai phía (đổi `mdts` xuống 2 ⇒ trần 16 KiB thay vì 128 KiB).
#[test]
fn plan_chan_transfer_qua_mdts_va_qua_dem_driver() {
    let ns = namespace();
    // (a) Trần của **driver**: `MDTS = 5` ⇒ 128 KiB > `DATA_BYTES` ⇒ trần thật là 16 KiB.
    let ctrl = controller();
    assert_eq!(
        plan(1, &ns, &ctrl, 4096, 0, DATA_BYTES + 512).err(),
        Some(VerifyError::TooLarge {
            bytes: DATA_BYTES + 512,
            limit: DATA_BYTES
        })
    );
    // (b) Trần của **controller**: `MDTS = 2` ⇒ `2^2 × 4 KiB = 16 KiB`… vẫn bằng DATA_BYTES;
    //     `MDTS = 1` ⇒ 8 KiB ⇒ transfer 16 KiB bị chặn bởi MDTS (limit = 8 KiB).
    let mut small = controller();
    small.mdts = 1;
    assert_eq!(
        plan(1, &ns, &small, 4096, 0, DATA_BYTES).err(),
        Some(VerifyError::TooLarge {
            bytes: DATA_BYTES,
            limit: 8192
        })
    );
    // `MDTS = 0` = **không giới hạn** theo spec ⇒ trần còn lại là đệm driver (biên dương).
    let mut unlimited = controller();
    unlimited.mdts = 0;
    assert_eq!(
        plan(1, &ns, &unlimited, 4096, 0, DATA_BYTES).map(|p| p.bytes),
        Ok(DATA_BYTES)
    );
}

/// Thiếu namespace là **lỗi có tên** (`NoNamespace`), không phải "0 block": cả `NSID = 0`,
/// `NSZE = 0` và `LBA = 0` đều bị chặn (mỗi cái là một đường hỏng khác nhau của Identify).
#[test]
fn plan_chan_thieu_namespace() {
    let ctrl = controller();
    assert_eq!(
        plan(0, &namespace(), &ctrl, 4096, 0, 512).err(),
        Some(VerifyError::NoNamespace),
        "NSID 0 = không có namespace"
    );
    let mut empty = namespace();
    empty.nsze = 0;
    assert_eq!(
        plan(1, &empty, &ctrl, 4096, 0, 512).err(),
        Some(VerifyError::NoNamespace)
    );
    let mut zero_lba = namespace();
    zero_lba.lba_bytes = 0;
    assert_eq!(
        plan(1, &zero_lba, &ctrl, 4096, 0, 512).err(),
        Some(VerifyError::NoNamespace)
    );
}

/// Controller **không** có namespace ⇒ `Nvme::new` dừng ở `NvmeError::Namespace` (fail-closed
/// **trước** khi tạo I/O queue) — đây là ca âm "thiếu namespace" của `KT-423g` mục 3: lỗi **có
/// tên**, không phải driver chạy tiếp với `NSID = 0`.
#[test]
fn thieu_namespace_khoi_tao_fail_closed() {
    let mut model = Model::healthy();
    model.has_namespace = false;
    let rig = Rig::with_model(model, DMA_BYTES);
    match Nvme::new(rig.mmio(), rig.dma(), Plan::default()) {
        Err(NvmeError::Namespace) => {}
        Err(other) => panic!("phải là Namespace, nhận {other:?}"),
        Ok(_) => panic!("controller không namespace mà init thành công"),
    }
    // Không lệnh I/O nào được phát (chưa có driver để phát) — mô hình giữ nguyên bộ đếm transfer.
    assert_eq!(rig.model.borrow().transfers, 0, "0 lần DMA dữ liệu");
}

/// Lỗi **của thiết bị** đi xuyên qua `roundtrip` nguyên mã (`NvmeError::Status`) — không bị nuốt
/// thành `Mismatch` (nếu nuốt, một ổ hỏng sẽ trông như "dữ liệu lệch" và mất mã gốc).
#[test]
fn roundtrip_loi_thiet_bi_giu_ma_goc() {
    let rig = Rig::healthy();
    let mut driver = Nvme::new(rig.mmio(), rig.dma(), Plan::default()).expect("init");
    // Tiêm **sau** init (trước init thì lỗi rơi vào lệnh admin của chuỗi khởi tạo, không phải I/O).
    // `Invalid Field in Command` + `DNR` — lỗi **có tên** của spec, không phải mã tự chế.
    rig.model.borrow_mut().fail_next =
        Some(vifast_nvmesrv::proto::StatusField::INVALID_FIELD.with_dnr());
    let mut payload = [0u8; 512];
    let error = roundtrip(&mut driver, 0, &mut payload, 3).expect_err("thiết bị báo lỗi");
    match error {
        VerifyError::Nvme(NvmeError::Status(status)) => {
            assert_eq!(status.sc, 0x02, "SC giữ nguyên");
            assert_eq!(status.sct, 0, "SCT giữ nguyên");
            assert!(status.dnr, "DNR được giữ nguyên");
        }
        other => panic!("phải là Status, nhận {other:?}"),
    }
    assert_eq!(error.name(), "Status");
}

// ---------------------------------------------------------------------------------------------
// Mẫu + digest
// ---------------------------------------------------------------------------------------------

/// Mẫu là **hàm thuần của `(seed, index)`**: hai lần `fill` cùng seed ra cùng byte; hai seed khác
/// nhau ra mẫu khác ở byte đầu; và `check` phát hiện lệch **một** byte, báo **đúng chỉ số**.
#[test]
fn mau_tat_dinh_va_phat_hien_lech_mot_byte() {
    let mut a = [0u8; 1024];
    let mut b = [0u8; 1024];
    fill(&mut a, PATTERN_SEED);
    fill(&mut b, PATTERN_SEED);
    assert_eq!(a, b, "cùng seed ⇒ cùng mẫu");
    assert!(check(&a, PATTERN_SEED).is_ok());
    // Byte 0 của hai seed khác nhau phải khác (nếu không, `seed` vô nghĩa).
    assert_ne!(byte_at(0, 1), byte_at(0, 2));
    // Lật **một** bit ở byte 777 ⇒ đúng chỉ số đó, không sớm hơn.
    a[777] ^= 0x01;
    assert_eq!(check(&a, PATTERN_SEED), Err(777));
    // Lật byte **cuối** ⇒ vẫn thấy (không dừng sớm/không bỏ sót đuôi).
    a[777] ^= 0x01;
    a[1023] = a[1023].wrapping_add(1);
    assert_eq!(check(&a, PATTERN_SEED), Err(1023));
    // Đệm toàn 0 **không** khớp mẫu (đây là bất biến 2: xoá đệm trước khi đọc lại).
    let zeros = [0u8; 512];
    assert!(
        check(&zeros, PATTERN_SEED).is_err(),
        "đệm 0 không được khớp mẫu (nếu khớp, ca 'đọc lại' sẽ xanh oan)"
    );
}

/// `digest` là **FNV-1a 64 bit** — pin vector biết trước (đổi thuật toán là đỏ, không âm thầm
/// đổi ý nghĩa trường `sha=` của evidence).
#[test]
fn digest_fnv1a_pin_vector() {
    assert_eq!(digest(b""), 0xCBF2_9CE4_8422_2325, "offset basis FNV-1a");
    assert_eq!(digest(b"a"), 0xAF63_DC4C_8601_EC8C);
    assert_eq!(digest(b"abc"), 0xE71F_A219_0541_574B);
    assert_eq!(digest(b"foobar"), 0x8594_4171_F739_67E8);
    // 0 byte ⇒ giữ offset (không panic, không chia cho 0).
    assert_eq!(digest(&[]), digest(b""));
}

// ---------------------------------------------------------------------------------------------
// Evidence — nguyên văn dòng mà runner QEMU neo
// ---------------------------------------------------------------------------------------------

/// Bốn dòng evidence phải **đúng nguyên văn** (`^# nvme: … $`) — runner `nvme.sh` neo chúng, nên
/// đổi một khoảng trắng là đỏ ở đây thay vì đỏ trên QEMU.
#[test]
fn evidence_roundtrip_dung_nguyen_van() {
    let report = VerifyReport {
        slba: 8,
        blocks: 8,
        bytes: 4096,
        digest: 0x0123_4567_89AB_CDEF,
        flushed: true,
    };
    let mut out = std::string::String::new();
    report
        .write_write_evidence(&mut out)
        .expect("ghi dòng write");
    VerifyReport::write_flush_evidence(&mut out).expect("ghi dòng flush");
    report.write_read_evidence(&mut out).expect("ghi dòng read");
    report
        .write_verify_evidence(&mut out)
        .expect("ghi dòng verify");
    assert_eq!(
        out,
        concat!(
            "# nvme: write lba=8 blocks=8 bytes=4096 digest=0x0123456789abcdef ok=1\n",
            "# nvme: flush ok=1\n",
            "# nvme: read lba=8 blocks=8 bytes=4096 sha=0x0123456789abcdef ok=1\n",
            "# nvme: verify lba=8 bytes=4096 match=1 at=none\n",
        )
    );
}
