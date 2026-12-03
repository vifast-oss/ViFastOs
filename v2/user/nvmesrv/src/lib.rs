// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423b`** (`D2-271`/`D2-274`/`D2-275` R2, W9b-1) — **`vifast-nvmesrv`**: lõi giao thức
//! **NVMe** + **MSI-X** + driver poll trong **User Space** của ViFastOs.
//!
//! # Vì sao crate này tồn tại (0 dòng kernel)
//!
//! `KT-423g` sẽ chạy driver NVMe thật trên QEMU `-device nvme` **hoàn toàn từ U-mode** — không
//! một dòng `v2/kernel/`, kể cả `build.rs` (nạp ELF từ đĩa qua `exec(path)`). `KT-423b` (tệp này)
//! là **nửa đầu**: toàn bộ phần **quyết định** của giao thức, kiểm được trên host:
//!
//! | Tệp | Nội dung | Kiểm ở đâu |
//! |---|---|---|
//! | [`proto`] | SQ/CQ entry, `Identify` Controller/Namespace/List, `CreateIOCQ`/`CreateIOSQ`, `Read`/`Write` + PRP, `Flush`, `SetFeatures`/`GetFeatures`, `Delete*`, thanh ghi `CAP`/`CC`/`CSTS`/`AQA`/doorbell | `tests/proto.rs` (host, 0 cap) |
//! | [`msix`] | capability `0x11`: `table_size`, `vector_control` (mask), `program(vector, addr, data)`, PBA | `tests/msix.rs` với `FakeMmio` |
//! | [`dev`] | driver **poll**: reset → admin queue → `CC.EN` → Identify ×3 → `SetFeatures` → tạo cặp I/O queue → `Read`/`Write`/`Flush`; `Attach`/`MapIo` ⇒ **`NotSupported` 18** | `tests/dev.rs` với `FakeMmio`/`FakeDma` |
//! | [`bus`] | trait [`Regs`] (32/64 bit) — adapter thật là `MmioRegion` của shim (`KT-420d`) | biên dịch (feature `mmio`) |
//!
//! # Vì sao **0 `unsafe`** là bằng chứng biên dịch, không phải lời hứa
//!
//! Cả crate `#![forbid(unsafe_code)]`: không có `transmute`, không `from_bytes`, không con trỏ
//! thô. Mọi truy cập MMIO đi qua [`Regs`] (adapter thật = `MmioRegion` kiểm biên + căn lề **trước**
//! mỗi lần chạm), mọi truy cập DMA đi qua `DmaPool`/`DmaBuf` của `vifast-virtio` (token do runtime
//! phát hành, `KT-420d`). Luật máy R5 (`v2/tools/check-user-raw-bypass.py`) quét thêm đường vòng
//! (`peek_u64`/`poke_u64`/`atomic_*` tại VA thô) — crate này 0 vi phạm.
//!
//! # Hợp đồng U-mode (`D2-275` Q5 #2)
//!
//! * **Poll**, không IRQ: mỗi lệnh chờ completion qua phase tag, trần [`dev::SPIN_LIMIT`] vòng.
//! * **`IOVA = PA`**: [`dev::attach`]/[`dev::map_io`] **cố ý** trả `NotSupported` (**18**); caller
//!   dùng [`dev::pa_only`] (PA thật từ `Frame.GetAddress`) — không hardcode địa chỉ.
//! * **Fail-closed**: mọi lỗi có tên ([`NvmeError`] / [`MsixError`] / [`ProtoError`]), 0 PANIC,
//!   0 `unwrap`/`expect` ngoài test.
//!
//! # Bằng chứng (khuôn `D2-102`: in từ số đo, không chép số)
//!
//! Chương trình probe `[[bin]] nvmesrv` (feature `probe`) in **một dòng**:
//!
//! ```text
//! # nvme: found=0 ecam=0x30000000 map=ok
//! # nvme: found=1 bdf=0x0 vendor=0x1b36 device=0x10 class=0x10802 bar0=0xfe000000 cap=0x… vs=0x…
//! ```
//!
//! Ảnh sản phẩm `rv` **không** gắn NVMe (thuộc `KT-423g`) ⇒ `found=0` là kết quả **hợp lệ**;
//! điều phải chứng minh là ECAM map + quét chạy thật (`map=ok` + `ecam` = PA kernel cấp).
//!
//! # **`KT-423g`** — chỗ bế tắc **đo được** của đường `exec(path)` (đọc trước khi làm `423h`)
//!
//! `run /nvmesrv.elf` **chạy được**: kernel in `# product exec: path=/nvmesrv.elf src=fs
//! bytes=… check=1` (`v2/test/boot/nvme.sh`, 12 TAP), tức cơ chế "ELF từ **đĩa**, 0 dòng
//! `v2/kernel/`" là **đúng**. Nhưng ảnh `exec(path)` **thừa hưởng CSpace của shell**, mà shell là
//! "app thường": `BootCapLayout` ô `35..39` (`self_vspace`/`ram_untyped`/`irq_ctrl`/`pci_ecam`/
//! `pci_mmio`) = `0xFFFF`. Hai phép đo **độc lập**, cùng một lần boot:
//!
//! ```text
//! # product pci: … shell_slots_empty=4 shell_fail_closed=1
//! # nvme: caps self_vspace=1 ram_untyped=1 irq_ctrl=1 pci_ecam=1 pci_mmio=1 missing=5
//! # nvme: no cap pci_or_dma missing=5 exec_path=shell reason=BootCapLayout_35_39_none exit=94
//! ```
//!
//! (`1` = `InvalidCapability`.) Không có `self_vspace` + `Untyped` RAM + `Frame` ECAM/MMIO thì
//! **không** có đường ABI nào map BAR0 hay mint [`vifast_virtio::dma::DmaRegion`] ⇒ driver dừng
//! **trước** lần chạm thiết bị nào (fail-closed có tên). Tự `exec` chính mình qua **invocation**
//! `Tcb.Exec` **không** phải lối thoát: nó thay `VSpace` của TCB và thu hồi ảnh cũ **trong lúc
//! caller còn chạy trong ảnh đó**, còn `sepc` chỉ được đặt lại trên đường **kernel-mediated**
//! (`proc_exec`: `EXEC_BEGIN/DATA/END`). Vì vậy `423g` cần **một** quyết định của Lead, chọn một:
//!
//! * **(a)** rig kernel như `proc_netsrv`/`proc_fs_srv` (`proc_nvme.rs`, 5 cap + chính sách gán
//!   BAR) rồi nạp `nvmesrv.elf` **từ đĩa** vào TCB của rig đó — nhất quán kiến trúc, nhưng **không**
//!   còn "0 dòng `v2/kernel/`";
//! * **(b)** **0 dòng kernel**: đặt phần cứng vào chương trình **đã có cap** trong ảnh sản phẩm
//!   (`v2/user/programs/pci_probe.rs` — nó đã thấy `class=0x10802 bar0=0x0` trên ảnh này), đổi lại
//!   ELF nằm trong ảnh chứ không nạp bằng `run`.
//!
//! Dữ kiện phần cứng đo được cho cả hai đường: NVMe là `bdf=0x18 vendor=0x1b36 class=0x10802`,
//! **`BAR0 = 0x0`** (firmware-less ⇒ driver phải tự gán BAR0 qua ECAM), cửa sổ MMIO PCI
//! `0x4000_0000`.
//!
//! # Test
//!
//! `cargo test --manifest-path v2/user/nvmesrv/Cargo.toml` chạy **bốn** bộ host test (proto/msix/
//! dev/**verify**) với rig giả `FakeMmio`/`FakeDma` — 0 cap, 0 VM, 0 QEMU (`D2-05`: đỏ trước).
//! `verify` (`KT-423g`) là ghi → flush → đọc lại → so **từng byte** + mọi ca âm của kế hoạch I/O.
#![no_std]
#![forbid(unsafe_code)]

pub mod blk;
pub mod bus;
pub mod dev;
pub mod msix;
pub mod proto;
pub mod verify;

pub use blk::{BlkIoError, BlkService, BlkStats, SectorIo};
pub use bus::{RegError, Regs};
pub use dev::{
    abi_code, attach, map_io, pa_only, placement, write_not_found, Kind, Nvme, NvmeError,
    NvmeReport, Plan, Probe, ADMIN_ENTRIES, DATA_BYTES, IO_ENTRIES, IO_QUEUES, NOT_SUPPORTED,
    SPIN_LIMIT,
};
pub use msix::{BarOffset, MsixCap, MsixError};
pub use proto::{
    check_cq_entry, check_identify_cns, check_identify_nsid, check_identify_page, check_lba,
    check_page_bytes, check_queue_size, check_sq_entry, check_transfer_len, create_iocq,
    create_iosq, decode_number_of_queues, delete_iocq, delete_iosq, doorbell_offset, flush,
    get_features, identify, number_of_queues_value, read, set_features, write, Command, Completion,
    ControllerInfo, IoQueue, NamespaceInfo, ProtoError, Prp, StatusField, CQ_ENTRY_BYTES,
    IDENTIFY_BYTES, MAX_BLOCKS, MAX_PRP_LIST_ENTRIES, MAX_QUEUE_ENTRIES, MIN_QUEUE_ENTRIES,
    PAGE_BYTES, SQ_ENTRY_BYTES,
};
pub use verify::{
    byte_at, check, digest, fill, plan as io_plan, roundtrip, IoPlan, VerifyError, VerifyReport,
    PATTERN_SEED,
};

/// `_start` của một ELF U-mode — **phát từ crate này** để bin giữ `#![forbid(unsafe_code)]`.
///
/// `#[no_mangle]` là thuộc tính `unsafe` trong edition 2021, nhưng span của nó nằm ở **crate định
/// nghĩa macro**, nên lint `unsafe_code` của crate gọi **không** bắt (cùng khuôn
/// `vifast_blksrv::elf_entry!` của `KT-422`; `vifast_irq_entry!` của `KT-419e`).
#[macro_export]
macro_rules! elf_entry {
    ($main:path) => {
        #[no_mangle]
        pub extern "C" fn _start() -> ! {
            $main()
        }
    };
}
