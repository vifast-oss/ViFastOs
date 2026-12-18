// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-421`** (`D2-274`/`D2-275`) — driver **`virtio-net` chạy ở U-mode** (2 queue RX/TX) cho
//! ViFastOs W9: crate `no_std` + `#![forbid(unsafe_code)]`, **0 dòng** trong `v2/kernel/`.
//!
//! # Vì sao có crate này (và vì sao nó **không** ở kernel)
//!
//! `KT-421c` sẽ xoá `virtio-net` khỏi cả ba `vifast-plat-*` (ratchet
//! `driver_files: stale=11 → 0`, `SVC_NAMES 17 → 11`). Việc đó chỉ trung thực nếu driver **đã**
//! chạy được ở U-mode với **cùng** logic giao thức mà kernel dùng — nên crate này **không** viết
//! lại virtqueue/feature/ring:
//!
//! | Lớp | Crate | Vai |
//! |---|---|---|
//! | logic virtio **thuần** (`queue`, `netdev`, `pci`, `pcibus`, `dma::DmaArena`) | `vifast-virtio` (`v2/lib/`, đã là dep U-mode từ `KT-404`) | **tái dùng 100 %** — một nguồn với kernel (`D2-110A`) |
//! | adapter 2 trait + mô hình thiết bị giả | `vifast-virtio-u` (`KT-420g`) | `BarWindow` (MMIO), `DmaArena` (DMA), `open`, `fake` |
//! | PCI U-mode (ECAM/BAR/claim/`IOSpace`) | `vifast-pcidrv` (`KT-420e`) | tìm BDF, `claim`, `attach` |
//! | **chính sách driver net** | **crate này** | tìm thiết bị, cấp DMA, giữ trần poll, ánh xạ lỗi, evidence |
//!
//! # Ranh giới an toàn
//!
//! * `#![forbid(unsafe_code)]` — compiler **từ chối** mọi `unsafe` (kể cả trong macro).
//! * Crate **không** có API nhận `va`/`pa` thô: cửa sổ MMIO chỉ dựng từ `pcidrv::claim`
//!   ([`dev::bar_region`]), token DMA chỉ mint qua [`vifast_user_abi::dma::DmaRegion::map_from_cap`]
//!   ([`dev::own_token`]) — **cả** VA lẫn PA do kernel trả (`D2-275` §3 Q4).
//! * Sai địa chỉ **không** panic và **không** im lặng: `BarWindow::faults`/`DmaArena::faults` được
//!   cộng dồn vào [`dev::Netsrv::mmio_faults`]/[`dev::Netsrv::dma_faults`] (evidence `=0`).
//! * `check-user-raw-bypass.py` (R5) quét `v2/user/netsrv/**/*.rs` — cấm `peek_u64`/`poke_u64`/
//!   `atomic_load_*`/`atomic_store_*`/`*_volatile`/`unsafe` (đường vòng **an toàn** của shim).
//!
//! # Hợp đồng phần cứng (chốt ở `D2-275` Q5)
//!
//! * **`IOVA = PA`** — ảnh sản phẩm `rv` **không** có IOMMU: `IOSpace.Attach` trả
//!   `NotSupported (18)`, driver coi đó là **đường bình thường** ([`dev::accept_attach`]).
//! * **Poll `used->idx`**, **không** `IrqHandler`/`GetMsi` — mọi vòng poll có trần
//!   ([`dev::TX_TIMEOUT_NS`]/[`dev::RX_TIMEOUT_NS`], đồng hồ [`dev::SysClock`] = syscall
//!   `ClockRead` 11, không mở ABI).
//! * **BAR 2 MiB**: `pci_mmio` là `Untyped` **Device** cấp theo watermark 2 MiB
//!   (`pcidrv::claim(..., SIZE_BITS_2M)`); cửa sổ BAR được **cắt ra** từ Frame đó
//!   ([`dev::bar_region`]) — không đọc ngoài vùng đã map.
//! * **BDF không hardcode**: quét ECAM theo `(0x1af4, 0x1000 | 0x1041)` + class `02:00:00`.
//!
//! # Dùng
//!
//! ```text
//! let caps = BootCaps::new(SELF_VSPACE, RAM_UNTYPED, IRQ_CTRL, PCI_ECAM, PCI_MMIO);
//! let ecam = MmioRegion::new(ECAM_VA, ECAM_BYTES)?;      // caller map 2 MiB ECAM (khuôn pci_probe)
//! let place = Placement::new(SLOT_BAR, SLOT_DMA, SLOT_IOS, BAR_VA, DMA_VA);
//! let mut inv = SysInvoke;
//! let mut nic = Netsrv::new(&mut inv, caps, &ecam, place)?;
//! nic.send_frame(&frame, TX_TIMEOUT_NS)?;                // TX
//! let mut buf = [0u8; 1514];
//! if let Some(n) = nic.poll(&mut buf) { /* RX n byte */ }
//! let evidence = nic.evidence();                          // # netsrv: mac=… mmio_faults=0
//! ```
//!
//! Dòng evidence và cách đóng gói thành dịch vụ (`socket.vidl` + `namesrv`) thuộc `KT-421b`;
//! nối ảnh QEMU thật thuộc `KT-421c` (Lead) — **không** thuộc task này.
//!
//! # `KT-421b` — ba tầng phía trên driver
//!
//! | Module | Vai | Kiểm trên host? |
//! |---|---|---|
//! | [`dev`] | driver `virtio-net` p1 (`KT-421`): PCI/BAR/DMA/ring/feature | 17 ca `tests/net.rs` + 3 ca unit |
//! | [`stack`] | ngăn xếp `vifast-net` (DHCP/ARP/ICMP/UDP/DNS/TCP) trên **một** đường frame | `tests/e2e.rs` qua rig `fake` |
//! | [`socket`] | server **`spec/protocols/socket.vidl`** (`vifast_idl::socket`, 6 method) | `tests/e2e.rs` |
//! | [`ns`] | client **`spec/protocols/ns.vidl`** trên cap `ns_ep = 28` (`vifast_idl::ns`) | `tests/e2e.rs` với `vifast-namesrv` thật |
//!
//! `KT-421c` chỉ cần đổi đường frame: cài [`stack::Pump`] cho [`dev::Netsrv`] (đã cài sẵn) và
//! gọi [`stack::Stack::bring_up`] — **không** sửa logic mạng của `vifast-net`.
#![no_std]
#![forbid(unsafe_code)]

// **`KT-844b`**/**`KT-851`** — kho TCP của `SocketServer` ([`socket::TcpStore`]: 2 ô listener/
// kết nối dùng chung + 2 ô `ServerConn` dự phòng, ≈ 7 KiB) cấp **một lần** bằng `Box` (heap 8 KiB
// của `netsrv_qemu`), không để `TcpServer`/`ServerConn` trên stack U-mode 32 KiB.
extern crate alloc;

pub mod dev;
pub mod ns;
pub mod socket;
pub mod stack;

pub use dev::{
    accept_attach, bar_region, find_net, init, intx_line, own_token, read_window, recv, recv_wait,
    send, IrqWait, NetIrq, NetWindow, Netsrv, NetsrvError, NetsrvEvidence, Placement, SysClock,
    ARENA_BYTES, CFG_INTERRUPT_PIN, MAX_BAR_BYTES, NET_CLASS, NET_QUEUE_SIZE, RX_TIMEOUT_NS,
    TX_TIMEOUT_NS,
};
pub use ns::{NsClient, NsError, NsReply, NsTransport, NS_BOOT_SLOT, NS_EP, SERVICE_NAME};
pub use socket::{
    pack_reply, reply_status, reply_value, Session, SessionState, SocketServer, SocketStats,
    TcpResource, TcpStore, MAX_LISTENERS, MAX_SERVER_CONNS, MAX_SESSIONS, POLL_CLOSED,
    POLL_READABLE, POLL_WRITABLE, PROTO_ICMP, PROTO_TCP,
};
pub use stack::{
    link_error, ClockCell, DevLink, DnsParams, IfConfig, PingReport, Pump, SockAddrPair, Stack,
    StackError, StackStats, TcpParams, UdpParams, ARP_CACHE, DEFAULT_TX_TIMEOUT_NS,
    ICMP_MAX_PAYLOAD, POLL_FRAMES, TCP_FRAME_BYTES,
};
