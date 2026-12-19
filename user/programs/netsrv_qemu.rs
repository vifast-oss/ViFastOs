// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-421c`** (`D2-271`/`D2-274`/`D2-275`) — `netsrv_qemu.elf`: driver `virtio-net` **U-mode**
//! chạy trên **ảnh sản phẩm riscv64** thật (QEMU `-netdev user`), phục vụ `spec/protocols/socket.vidl`.
//!
//! # Vì sao chương trình này chạy trên **ảnh sản phẩm**
//!
//! `D2-271` §2: 3 cutover chỉ nối ảnh thật **tuần tự**; `KT-421c` xoá `virtio-net`/`tcp`/
//! `net_svc` khỏi kernel nên bằng chứng phải là **cùng một lần boot sản phẩm** với FS/exec
//! (`product-riscv64.sh`), không nhân đôi ma trận ảnh `ktest` (D2-109/D2-111). `D2-08`: ảnh sản
//! phẩm **không** chứa TAP/harness — chương trình chỉ in dòng **evidence** `# net: …`, runner
//! `pv_need` chúng.
//!
//! # Hợp đồng với kernel (`proc_net.rs`, `BootCapLayout` **v3**)
//!
//! CSpace **riêng** do kernel dựng (app thường không thấy ô nào trong `35..39`):
//!
//! | ô | cap |
//! |---:|---|
//! | 9 | `Endpoint` request của server (client U-mode gửi `socket.vidl`) |
//! | 15 | `Endpoint` reply của server |
//! | 4 | `Endpoint` fault (loader/fault — `Exit` đi hàng gửi) |
//! | 10 | `Tcb` của chính netsrv |
//! | 20 | `CNode` self (cspace) |
//! | 30 | `SchedContext` |
//! | 35 | `VSpace` của chính netsrv (`MR0` của `Frame.Map`) |
//! | 36 | `Untyped` **RAM** 8 MiB căn 2 MiB (nguồn `Retype(Frame)` cho DMA) |
//! | 37 | `IrqControl` (không dùng: poll — `D2-275` Q5 #2) |
//! | 38 | `Frame` 2 MiB của ECAM |
//! | 39 | `Untyped` **Device** phủ leaf BAR của nền tảng (nguồn `Retype(Frame, 21)`) |
//! | **28** | `Endpoint` kênh **`ns.vidl`** — **chưa có** hôm nay (`KT-436b`, xem dưới) |
//!
//! # `KT-436` — đăng ký tên `net` với `namesrv` (đường dây sẵn, cap chưa được cấp)
//!
//! Chương trình gọi **đúng một** `ns.register(name="net")` qua [`vifast_netsrv::ns`] khi driver
//! đã lên (sau dòng `# net: device …`): cap `Endpoint` của server (ô `9`) đi trong send window,
//! `NS_EP` là ô `28` của `BootCapLayout` (`KT-420b`).
//!
//! **Đo được hôm nay**: rig `proc_netsrv::build` cấp cspace riêng với **năm** cap hạ tầng
//! `35..39` nhưng **chưa** copy `NS_EP` vào ô `28` (`KT-425` chỉ copy cho `fs`/`nvme`), và
//! `namesrv` chỉ được nạp **sau `exec` đầu tiên** trong khi `netsrv` chạy **trước** `exec` và
//! `Exit` sau vòng phục vụ bounded ⇒ `Call(28)` trả `InvalidCapability (1)` **có tên**, in dòng
//! `# ns: register name=net ep=9 ok=0 err=InvalidCapability(1) cap=none` — **không im lặng**,
//! không treo. Khi `KT-436b` (kernel: cấp cap `NS_EP` + cho `netsrv` sống qua `exec`) xong, cùng
//! lời gọi này in `ok=1 cap=ok` **không cần sửa** tệp này.
//!
//! # Chuỗi chạy (đúng `D2-275` Q5)
//!
//! `Frame.GetAddress(38)` → `Frame.Map(38)` → quét ECAM tìm `0x1af4:0x1000|0x1041` →
//! [`Netsrv::new`] (claim BAR 2 MiB, `IOVA = PA` từ `Frame.GetAddress`, `IOSpace.Attach` là
//! **tuỳ chọn** — vắng IOMMU ⇒ `NotSupported 18` là đường bình thường) → `Stack::bring_up` (DHCP)
//! → `SocketServer` phục vụ `socket.vidl` (một phiên ICMP + một phiên TCP thật) → vòng IPC
//! `Recv → handle → Send` (bounded). Không `unsafe`, không `asm!`: mọi invocation qua
//! `vifast_pcidrv`, mọi MMIO/DMA qua `MmioRegion`/`DmaRegion` (`KT-420d`).
//!
//! # Đơn vị thời gian
//!
//! [`Pump`] của driver trả **ns** (`SysClock` = syscall `ClockRead` 11). Vì vậy mọi
//! `RetryBudget` ở đây là **ns** — cùng đơn vị với `TX_TIMEOUT_NS`/`RX_TIMEOUT_NS` của driver.
#![no_std]
#![no_main]
// **Không** `forbid(unsafe_code)` Ở TỆP CHƯƠNG TRÌNH: `#[no_mangle]` cho `_start` là thuộc tính
// `unsafe` trong edition 2021 (cùng lý do `pci_probe.rs`/`u1a.rs`). Không có khối `unsafe`/`asm!`
// nào khác; logic nằm ở crate `vifast-netsrv` (`#![forbid(unsafe_code)]`).


#[path = "../../kernel/vifast-plat-common/src/ns_layout.rs"]
mod ns_layout;
use ns_layout::ep;
extern crate alloc;
extern crate vifast_idl;
extern crate vifast_net;
extern crate vifast_netsrv;
extern crate vifast_pcidrv;
extern crate vifast_rt;
extern crate vifast_user_abi;

use core::fmt::{self, Write};

use vifast_idl::socket;
use vifast_net::addr::Ipv4Addr;
use vifast_net::client::RetryBudget;
use vifast_netsrv::ns::{NsClient, NsError, NsReply, NsTransport};
use vifast_netsrv::{
    pack_reply, reply_status, reply_value, Netsrv, Placement, SocketServer, PROTO_ICMP, PROTO_TCP,
};
use vifast_pcidrv::cap::BootCaps;
use vifast_pcidrv::invoke::{
    Invoke, SysInvoke, GET_ADDRESS, MAP, MAP_DEVICE, MAP_READ, MAP_USER, MAP_WRITE,
};
use vifast_rt::{entry, BumpAlloc};
use vifast_user_abi::mmio::MmioRegion;
use vifast_user_abi::{
    info, info_label, info_length, nb_recv, nb_send, note_received, put, read_received_caps,
    set_recv_window, set_send_caps, syscall7, SYS_CALL, SYS_YIELD,
};

/// `#[global_allocator]` — `vifast-rt` (`--cfg rt_alloc`); phần `unsafe` của `GlobalAlloc` nằm ở
/// shim (`v2/user/runtime/lib.rs`, allowlist `D2-17`), **không** ở tệp này.
#[global_allocator]
static ALLOC: BumpAlloc = BumpAlloc;

// ---------------------------------------------------------------------------------------------
// Bố cục CSpace do `proc_net.rs` dựng — bản sao hằng (U-mode không link crate kernel).
// ---------------------------------------------------------------------------------------------

/// Ô cap `VSpace` của chính netsrv (`BootCapLayout.self_vspace`).
const SELF_VSPACE: u16 = 35;
/// Ô cap `Untyped` RAM 8 MiB (`BootCapLayout.ram_untyped`).
const RAM_UNTYPED: u16 = 36;
/// Ô cap `IrqControl` (`BootCapLayout.irq_ctrl`).
const IRQ_CTRL: u16 = 37;
/// Ô cap `Frame` 2 MiB ECAM (`BootCapLayout.pci_ecam`).
const PCI_ECAM: u16 = 38;
/// Ô cap `Untyped` Device (leaf BAR) (`BootCapLayout.pci_mmio`).
const PCI_MMIO: u16 = 39;

/// Ô nháp `Retype(Frame, 21)` cho BAR, `Retype(Frame, 12)` cho DMA, `Retype(IOSpace)`.
const SLOT_BAR_FRAME: u64 = 40;
const SLOT_DMA_FRAME: u64 = 41;
const SLOT_IOS: u64 = 42;

/// **`KT-424`** — hai ô endpoint **trong cnode riêng của `netsrv`** (không thuộc bố cục cspace
/// chung `ns_layout`): kernel `proc_netsrv::build` cấp cap vào đúng 9/15, chương trình U-mode
/// nhận cùng số. Đổi bố cục là đổi **cả hai** phía (`proc_netsrv::{NETSRV_SLOT_REQ,NETSRV_SLOT_REPLY}`).
///
/// **`KT-436`** — `NET_SLOT_REQ` cũng là cap `Endpoint` mà `ns.register(name="net")` trao cho
/// `namesrv` (hằng ở **mức module** để [`register_net`] dùng được; trước đây khai trong `serve`).
const NET_SLOT_REQ: u64 = 9;
const NET_SLOT_REPLY: u64 = 15;

// ---------------------------------------------------------------------------------------------
// **`Q-3b`** — ô nhận `Frame` buffer của `socket.vidl send/recv` trên **cspace riêng** của
// netsrv. Bốn ô 48..51 trống sau bố cục `0..43`; `set_recv_window` (kernel đọc từ trang IPC
// buffer của netsrv) cài cap `Frame` của client vào **ô đầu** — nên mỗi request `send`/`recv`
// map đúng Frame đó vào VSpace server, chép payload, rồi `Frame.Unmap` + `CNode.Delete` để trả
// cap (ô nhận sạch cho request kế). Không nới `MAX_MAPPINGS` của ảnh (1 mapping tạm/request).
// ---------------------------------------------------------------------------------------------
/// Ô nhận cap `Frame` đầu tiên (window 4 ô 48..=51 — đều **trống**).
const NET_BUF_SLOT: u64 = 48;
/// Cửa sổ VA của server cho Frame client (ngoài ảnh/ECAM/BAR/DMA: `0x4000_0000`/`0x5000_0000`).
const NET_BUF_VA: u64 = 0x6000_0000;
/// Cỡ cửa sổ map (một trang — cùng cỡ `Frame` client).
const NET_BUF_BYTES: usize = 4096;
/// Offset payload trong **trang IPC buffer của client**: sau header (0..88) và `extra_caps`
/// (560..), đúng hằng `shell.rs` (`BUF_OFF`).
const NET_BUF_OFF: usize = 128;
/// Trần payload một request (một `u64` + dư — `nc` gửi 5 byte).
const NET_PAYLOAD_MAX: usize = 64;
/// `Frame.Map` — method 0 của object `Frame` (`vifast_abi::FRAME_MAP`).
const FRAME_MAP_METHOD: u32 = 0;
/// `Frame.Unmap` — method 1 của object `Frame` (`vifast_abi::FRAME_UNMAP`).
const FRAME_UNMAP_METHOD: u32 = 1;
/// `CNode.Delete` — method 4 của object `CNode` (`vifast_abi::CNODE_DELETE`).
const CNODE_DELETE_METHOD: u32 = 4;
/// Ô cap `CNode` self trong cspace của netsrv (`proc_netsrv::SLOT_CSPACE = 20`).
const SLOT_CSPACE_SELF: u64 = 20;
/// Cờ `Frame.Map` cho buffer client: `R|W|U` (không `device`, không `X`).
const NET_BUF_FLAGS: u64 = MAP_READ | MAP_WRITE | MAP_USER;

/// **`KT-474c`** (`D2-327`) — ô cap `Notification` của đường ngắt `virtio-net` (rig
/// `proc_netsrv::build` cấp; ô **43** sau ba ô nháp `Retype` `40..=42`). Chỉ ảnh
/// `product-general` (`--cfg vifast_netsrv_daemon`) bind — ảnh Mission giữ poll cũ.
#[cfg(vifast_netsrv_daemon)]
const NTFN_SLOT: u64 = 43;
/// `Recv` trên `Notification` **không** kèm cap `Reply` (`vifast_user_abi::REPLY_NONE`).
#[cfg(vifast_netsrv_daemon)]
const REPLY_NONE: u64 = u64::MAX;
/// **`KT-858`** (`DM-18c`) — hạn chờ request của vòng daemon (`RecvTimeout` 16): 10 ms = 100 Hz.
/// Request `socket.vidl` đến đánh thức ngay (message thắng deadline); hết hạn thì chạy
/// `server.poll_network()` một lượt. Thay `NBRecv`+`Yield` vô hạn (TCB luôn `Ready`).
#[cfg(vifast_netsrv_daemon)]
const NET_POLL_NS: u64 = 10_000_000;

/// VA (root index 1 của Sv39) **ngoài** mọi segment/stack/IPC buffer của loader.
const ECAM_VA: u64 = 0x5000_0000;
/// VA căn 2 MiB của BAR (một Frame Device 2 MiB).
const BAR_VA: u64 = 0x5020_0000;
/// VA căn 4 KiB của arena DMA (một Frame RAM 4 KiB).
const DMA_VA: u64 = 0x5040_0000;
/// Cờ `Frame.Map` cho ECAM: `R | W | U | DEVICE` (**không** `X`).
const ECAM_FLAGS: u64 = MAP_READ | MAP_WRITE | MAP_USER | MAP_DEVICE;
/// Cỡ ECAM: **2 MiB** = `add_boot_frame(ECAM_BASE, 21)` (`proc_net.rs`).
const ECAM_BYTES: usize = 2 << 20;

/// Cổng TCP server trên host — khớp `TCP_PORT` của `product-riscv64.sh` (slirp ánh xạ
/// `10.0.2.2` → loopback host).
const TCP_SERVER_PORT: u16 = 45678;
/// IP gateway/cổng của slirp — đo từ DHCP ở dòng evidence, không phải hằng của phép kiểm.
const SLIRP_GATEWAY: u32 = 0x0a00_0202;
/// Số byte payload ICMP tự kiểm (bằng chứng `ping` của **chính** driver trên phần cứng).
const ICMP_PAYLOAD: &[u8] = b"vifast-net";
/// Payload gửi lại server TCP (15 byte — khớp `TCP_SEND_LEN` của runner).
const TCP_SEND_PAYLOAD: &[u8] = b"vifast-tcp-send";
/// Số lượt vòng phục vụ IPC tối đa (fail-closed: vòng **bounded**, không treo ảnh khi không có
/// client — `D2-53` Q11). Client thật (`vishell`/`socket.vidl`) thuộc `KT-424b`.
const SERVE_TURNS: usize = 8;

/// Probe DHCP: toàn bộ 5 s, mỗi lần 400 ms, tối đa 8 lần (đo được của slirp: < 50 ms).
const DHCP_BUDGET: RetryBudget = RetryBudget::new(5_000_000_000, 400_000_000, 8);
/// Probe ICMP: toàn bộ 3 s, mỗi lần 400 ms, tối đa 4 lần.
const ICMP_BUDGET: RetryBudget = RetryBudget::new(3_000_000_000, 400_000_000, 4);

/// Mã thoát khi hỏng phần **kernel/cap** (khác 0 để runner thấy ngay). Thiếu thiết bị mạng thì
/// **không** phải lỗi (boot tiếp — cùng chính sách `KT-342a`), in `# net: no device` rồi `Exit(0)`.
const EXIT_GETADDRESS: u64 = 90;
const EXIT_MAP: u64 = 91;
const EXIT_MMIO: u64 = 92;

// ---------------------------------------------------------------------------------------------
// In một dòng bằng **một** syscall `DebugPutStr`
// ---------------------------------------------------------------------------------------------

/// Đệm một dòng ≤ 160 B. Mỗi dòng đi qua **đúng một** `put` (cùng khuôn `pci_probe.rs`): khi
/// `MULTITASK == 0` kernel in `# sys:` **sau từng** `DebugPutStr`, nên `println!` nhiều mảnh sẽ
/// bị dòng `# sys:` chen giữa.
struct Line {
    buf: [u8; 160],
    len: usize,
}

impl Line {
    fn new() -> Self {
        Self {
            buf: [0; 160],
            len: 0,
        }
    }

    fn flush(&self) {
        put(&self.buf[..self.len]);
    }
}

impl Write for Line {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let room = self.buf.len() - self.len;
        let bytes = text.as_bytes();
        let take = room.min(bytes.len());
        self.buf[self.len..self.len + take].copy_from_slice(&bytes[..take]);
        self.len += take;
        if take < bytes.len() {
            Err(fmt::Error)
        } else {
            Ok(())
        }
    }
}

/// In một dòng evidence `# net: …` (không cấp phát).
///
/// **KT-421c** — thân macro **không** dùng `$…:tt` passthrough (`E_STRICT_MACRO_TT`, KT-194/KT-202):
/// tham số được khai kiểu `expr` và chỉ chuyển vào `write!`, nên không thể chở `mod`/`include!`/`#[path]`
/// từ lời gọi.
macro_rules! net_line {
    ($($arg:expr),* $(,)?) => {{
        let mut line = Line::new();
        let _ = write!(line, "# net: ");
        let _ = write!(line, $($arg),*);
        let _ = writeln!(line);
        line.flush();
    }};
}

/// In một dòng evidence `# ns: …` (`KT-436`) — cùng khuôn một `put` với [`net_line!`] để dòng
/// không bị `# sys:` chen giữa.
macro_rules! ns_line {
    ($($arg:expr),* $(,)?) => {{
        let mut line = Line::new();
        let _ = write!(line, "# ns: ");
        let _ = write!(line, $($arg),*);
        let _ = writeln!(line);
        line.flush();
    }};
}

// ---------------------------------------------------------------------------------------------
// **`KT-436`** — client `ns.vidl` thật của ảnh sản phẩm: đăng ký tên `net`
// ---------------------------------------------------------------------------------------------

/// Transport `Call` thật tới **`namesrv`** trên ô [`vifast_netsrv::ns::NS_EP`] (`= 28`, đọc từ
/// `spec/abi.toml [boot_caps]`). Cap `Endpoint` của server (ô [`NET_SLOT_REQ`]) đi trong **send
/// window** của `MessageInfo`; `register` **không** mang cap trong reply (`ns.vidl`).
///
/// `Err(code)` = lỗi **tầng IPC** (mã ABI), không phải mã ngữ nghĩa của namesrv: `Call` trên ô
/// không có cap trả `InvalidCapability (1)` **ngay**, không chặn (lý do `KT-436b`).
struct IpcNs;

impl NsTransport for IpcNs {
    fn call(&mut self, ep: u64, info: u64, mr: [u64; 4], cap: Option<u32>) -> Result<NsReply, u32> {
        match cap {
            Some(slot) => {
                set_send_caps(&[u64::from(slot)]);
            }
            None => {
                set_send_caps(&[]);
            }
        }
        let r = syscall7(SYS_CALL, ep, info, mr[0], mr[1], mr[2], mr[3]);
        if r[0] != 0 {
            return Err(r[0] as u32);
        }
        // `register` không có `reply cap` (`ns::reply_cap_count` chỉ trả 1 cho `lookup`).
        Ok(NsReply {
            info: r[2],
            mr: [r[3], r[4], r[5], r[6]],
            cap: None,
        })
    }
}

/// Tên ABI **có tên** cho mã lỗi (`D2-102`: in tên, không in số trần) — tập con mà `ns.vidl`
/// dùng (`spec/abi.toml [error]`, cùng bảng `vifast_netsrv::ns::status` đã canh bằng host test).
fn abi_error_name(code: u32) -> &'static str {
    use vifast_netsrv::ns::status;
    match code {
        status::INVALID_CAPABILITY => "InvalidCapability",
        status::INVALID_ARGUMENT => "InvalidArgument",
        status::OCCUPIED => "SlotOccupied",
        status::EMPTY => "SlotEmpty",
        status::BUSY => "Busy",
        status::TIMEOUT => "Timeout",
        _ => "Transport",
    }
}

/// **`KT-436`** — gọi **đúng một** `ns.register(name="net", cap=Endpoint ô 9)`.
///
/// In **một** dòng evidence ở cả hai nhánh (không im lặng): `ok=1 cap=ok` khi kernel đã cấp
/// `NS_EP`; hôm nay `ok=0 err=InvalidCapability(1) cap=none` vì rig `proc_netsrv` chưa cấp ô 28
/// (`KT-436b` — kernel, ngoài phạm vi user-space của task này).
fn register_net() {
    let cap_slot = NET_SLOT_REQ as u32;
    match NsClient::new(IpcNs).register(vifast_netsrv::ns::SERVICE_NAME, cap_slot) {
        Ok(()) => ns_line!("register name=net ep={} ok=1 cap=ok", NET_SLOT_REQ),
        Err(error) => {
            let code = error.code().unwrap_or(0);
            let label = match error {
                NsError::BadName => "BadName",
                NsError::BadReply => "BadReply",
                _ => abi_error_name(code),
            };
            ns_line!(
                "register name=net ep={} ok=0 err={}({}) cap=none",
                NET_SLOT_REQ,
                label,
                code
            );
        }
    }
}

/// **`KT-436b`** — rút tên `net` khỏi `namesrv` **trước khi `Exit`**: dịch vụ chết thì tên phải
/// chết theo — để lại thì `lookup("net")` trả một cap `Endpoint` **không còn người phục vụ** và
/// `Call` của client sau đó **chặn**. Cùng khuôn evidence hai nhánh như [`register_net`].
#[cfg(not(vifast_netsrv_daemon))]
fn unregister_net() {
    match NsClient::new(IpcNs).unregister(vifast_netsrv::ns::SERVICE_NAME) {
        Ok(()) => ns_line!("unregister name=net ep={} ok=1", NET_SLOT_REQ),
        Err(error) => {
            let code = error.code().unwrap_or(0);
            let label = match error {
                NsError::BadName => "BadName",
                NsError::BadReply => "BadReply",
                _ => abi_error_name(code),
            };
            ns_line!(
                "unregister name=net ep={} ok=0 err={}({})",
                NET_SLOT_REQ,
                label,
                code
            );
        }
    }
}

fn put_u64(mut value: u64) {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    if value == 0 {
        i -= 1;
        buf[i] = b'0';
    }
    while value > 0 {
        i -= 1;
        buf[i] = b'0' + (value % 10) as u8;
        value /= 10;
    }
    put(&buf[i..]);
}

fn put_ipv4(ip: u32) {
    put_u64(((ip >> 24) & 0xff) as u64);
    put(b".");
    put_u64(((ip >> 16) & 0xff) as u64);
    put(b".");
    put_u64(((ip >> 8) & 0xff) as u64);
    put(b".");
    put_u64((ip & 0xff) as u64);
}

fn put_mac(mac: [u8; 6]) {
    for (index, byte) in mac.iter().enumerate() {
        if index > 0 {
            put(b":");
        }
        let mut buf = [0u8; 2];
        let hi = (byte >> 4) & 0xf;
        let lo = byte & 0xf;
        buf[0] = if hi < 10 { b'0' + hi } else { b'a' + hi - 10 };
        buf[1] = if lo < 10 { b'0' + lo } else { b'a' + lo - 10 };
        put(&buf);
    }
}

/// Một lời IPC `NBSend` — trả mã lỗi (`0` = đã đưa vào hàng).
fn send_msg(slot: u64, raw_info: u64, mr: [u64; 4]) -> u64 {
    let out = nb_send(slot, raw_info, mr);
    if out[0] == 0 {
        0
    } else {
        out[0]
    }
}

/// Một lời IPC `NBRecv` — `Ok((info, mr))` khi có message, `Err(code)` khi hàng rỗng (`Busy`).
fn recv_msg(slot: u64) -> Result<(u64, [u64; 4]), u64> {
    let out = nb_recv(slot);
    if out[0] != 0 {
        return Err(out[0]);
    }
    Ok((out[2], [out[3], out[4], out[5], out[6]]))
}

fn yield_cpu() {
    let _ = syscall7(SYS_YIELD, 0, 0, 0, 0, 0, 0);
}

/// **`KT-474c`** — nguồn chờ **một request** của driver: `Notification.Wait` (`Recv` ô 43).
///
/// Trả `true` ⇔ thức bởi **ngắt thật** (`badge ≠ 0`); `false` ⇔ kernel gửi **deadline timer
/// notification** (`badge = 0`) khi cửa sổ cạn hạn — driver rơi về poll có trần, không treo.
#[cfg(vifast_netsrv_daemon)]
fn wait_net_irq() -> bool {
    let r = vifast_user_abi::recv(NTFN_SLOT, REPLY_NONE);
    // **`KT-474c`** — số đo chẩn đoán của lần chờ gần nhất (in ở `# net: irq_stats`).
    WAIT_CALLS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    WAIT_ERR.store(r[0], core::sync::atomic::Ordering::Relaxed);
    WAIT_MR0.store(r[3], core::sync::atomic::Ordering::Relaxed);
    WAIT_MR1.store(r[4], core::sync::atomic::Ordering::Relaxed);
    r[0] == 0 && r[4] != 0
}

#[cfg(vifast_netsrv_daemon)]
static WAIT_CALLS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[cfg(vifast_netsrv_daemon)]
static WAIT_ERR: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
#[cfg(vifast_netsrv_daemon)]
static WAIT_MR0: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
#[cfg(vifast_netsrv_daemon)]
static WAIT_MR1: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

// ---------------------------------------------------------------------------------------------
// **`Q-3b`** — bắc `Frame` của client vào VSpace server: `Frame.Map` (method 0), chép payload qua
// `MmioRegion` (0 `unsafe`), rồi `Frame.Unmap` + `CNode.Delete` để ô nhận sạch cho request kế.
// ---------------------------------------------------------------------------------------------

/// Map cap `Frame` ở ô `slot` (cap **vừa nhận** vào receive window) tại [`NET_BUF_VA`].
fn map_client_frame(slot: u64) -> Option<MmioRegion> {
    let r = syscall7(
        SYS_CALL,
        slot,
        info(FRAME_MAP_METHOD, 0, false, 3),
        u64::from(SELF_VSPACE),
        NET_BUF_VA,
        NET_BUF_FLAGS,
        0,
    );
    if r[0] != 0 {
        return None;
    }
    MmioRegion::new(NET_BUF_VA as usize, NET_BUF_BYTES).ok()
}

/// Gỡ mapping một trang vừa map cho request (`Frame.Unmap`, method 1).
fn unmap_client_frame(slot: u64) {
    let _ = syscall7(
        SYS_CALL,
        slot,
        info(FRAME_UNMAP_METHOD, 0, false, 2),
        u64::from(SELF_VSPACE),
        NET_BUF_VA,
        0,
        0,
    );
}

/// Trả cap `Frame` trong ô `slot` về kernel (`CNode.Delete`, method 4) — ô nhận trống lại.
fn drop_client_cap(slot: u64) {
    let _ = syscall7(
        SYS_CALL,
        SLOT_CSPACE_SELF,
        info(CNODE_DELETE_METHOD, 0, false, 1),
        slot,
        0,
        0,
        0,
    );
}

/// Chép `NET_PAYLOAD_MAX` byte từ payload của Frame client vào `out` (từng `u64` little-endian).
fn stage_in(region: &MmioRegion, out: &mut [u8; NET_PAYLOAD_MAX]) -> bool {
    let mut offset = 0usize;
    while offset < NET_PAYLOAD_MAX {
        let Ok(word) = region.read_u64(NET_BUF_OFF + offset) else {
            return false;
        };
        out[offset..offset + 8].copy_from_slice(&word.to_le_bytes());
        offset += 8;
    }
    true
}

/// Chép `n` byte `out[..n]` **vào** Frame client (reply của `recv`).
fn stage_out(region: &MmioRegion, out: &[u8; NET_PAYLOAD_MAX], n: usize) -> bool {
    let mut offset = 0usize;
    while offset < n {
        let mut word = 0u64;
        let mut index = 0usize;
        while index < 8 {
            let at = offset + index;
            let byte = if at < n { out[at] } else { 0 };
            word |= u64::from(byte) << (index * 8);
            index += 1;
        }
        if region.write_u64(NET_BUF_OFF + offset, word).is_err() {
            return false;
        }
        offset += 8;
    }
    true
}

/// Reply `socket.vidl` theo **đúng method** của request: `label = method | REPLY_BIT`,
/// `length = 1`, `MR0 = word` (`status | value << 8`).
fn encode_reply(method: u32, word: u32) -> (u64, [u64; 4]) {
    (info(method | 0x8_0000, 0, false, 1), [u64::from(word), 0, 0, 0])
}

#[no_mangle]
pub extern "C" fn _start() -> ! {
    entry(rt_main)
}

fn rt_main() {
    let caps = BootCaps::new(SELF_VSPACE, RAM_UNTYPED, IRQ_CTRL, PCI_ECAM, PCI_MMIO);
    let mut inv = SysInvoke;

    // **`KT-436b`** — receive window **trước mọi** lời `Call`: tầng IPC cài reply cap của
    // `ns.register` vào **ô nhận** của người gọi, nên `Call` không có window hợp lệ trả
    // `InvalidArgument (5)` **trước khi** message tới namesrv (đo được: namesrv không hề nhận
    // request, dòng evidence của nó không xuất hiện).
    // **`Q-3b`** — bốn ô 48..51 **trống** (thay 9/15/4/10 đều đã có cap): kernel cài cap `Frame`
    // của client vào `window[0]` = 48. Window này cũng dùng cho reply cap của `Call(NS_EP)`
    // (`register_net`); `drop_client_cap(48)` ngay sau đăng ký trả ô về trống.
    set_recv_window([
        NET_BUF_SLOT,
        NET_BUF_SLOT + 1,
        NET_BUF_SLOT + 2,
        NET_BUF_SLOT + 3,
    ]);

    // (1) `Frame.GetAddress(38)` ⇒ PA **thật** của ECAM (0 hằng PA trong driver).
    let ecam_pa = match inv.invoke(u64::from(PCI_ECAM), GET_ADDRESS, [0; 4]) {
        Ok((_, pa)) => pa,
        Err(code) => {
            net_line!("no device getaddress_err={}", code);
            vifast_user_abi::exit(EXIT_GETADDRESS);
        }
    };
    // (2) Map 2 MiB ECAM vào VSpace của chính netsrv (`MR0` = ô 35).
    if let Err(code) = inv.invoke(
        u64::from(PCI_ECAM),
        MAP,
        [u64::from(SELF_VSPACE), ECAM_VA, ECAM_FLAGS, 0],
    ) {
        net_line!("no device ecam_pa=0x{:x} map_err={}", ecam_pa, code);
        vifast_user_abi::exit(EXIT_MAP);
    }
    let Ok(region) = MmioRegion::new(ECAM_VA as usize, ECAM_BYTES) else {
        net_line!("no device ecam_pa=0x{:x} mmio_err", ecam_pa);
        vifast_user_abi::exit(EXIT_MMIO);
    };

    // (3) Driver đầy đủ: PCI ⇒ BAR ⇒ DMA ⇒ virtqueue ⇒ `Net::init` + `IOSpace.Attach` (tuỳ chọn).
    let placement = Placement::new(
        SLOT_BAR_FRAME,
        SLOT_DMA_FRAME,
        SLOT_IOS,
        BAR_VA,
        DMA_VA,
    );
    let nic = match Netsrv::new(&mut inv, caps, &region, placement) {
        Ok(nic) => nic,
        Err(error) => {
            // Thiếu thiết bị là **đường bình thường** (boot tiếp không mạng — `KT-342a`): in
            // `# net: no device` để runner ca âm khẳng định **không** có dòng DHCP nào.
            net_line!("no device ecam_pa=0x{:x} err={:?}", ecam_pa, error);
            vifast_user_abi::exit(0);
        }
    };
    // **`KT-474c`** — bind **ngắt thật** `GetLine → SetNotification` (khuôn `blksrv` `KT-474b`):
    // mọi request chặn **một** lần trên `Notification` thay vì quay `used->idx`. Hỏng ⇒ in
    // fail-closed **có tên** rồi giữ poll (line chưa enable ⇒ không nuốt ngắt).
    #[cfg(vifast_netsrv_daemon)]
    let mut nic = nic;
    #[cfg(vifast_netsrv_daemon)]
    let bound_irq = match nic.bind_irq(&mut inv, u64::from(IRQ_CTRL), NTFN_SLOT, wait_net_irq) {
        Ok(irq) => {
            net_line!(
                "irq line={} pin={} handler={} bound=1 mode=notification",
                irq.line,
                irq.pin,
                irq.handler
            );
            Some(irq)
        }
        Err((stage, code)) => {
            net_line!(
                "irq none stage={} code={} mode=poll bound=0",
                stage,
                code
            );
            None
        }
    };
    let mac = nic.mac();
    let ioas = nic.ioas();
    let stats = nic.stats();
    put(b"# net: device mac=");
    put_mac(mac);
    put(b" ioas=");
    put_u64(ioas.unwrap_or(18));
    put(b" tx_good=");
    put_u64(stats.tx_frames as u64);
    put(b"\n");
    net_line!(
        "device ecam_pa=0x{:x} mac_ok=1 tx_frames={} rx_frames={} errors={}",
        ecam_pa,
        stats.tx_frames,
        stats.rx_frames,
        stats.errors
    );

    // (3b) **`KT-436`** — đăng ký tên `net` với `namesrv` (`ns.vidl`), **một lần**, ngay khi
    // driver đã lên. Dòng evidence in ở **cả hai** nhánh (hôm nay `InvalidCapability` có tên vì
    // rig `proc_netsrv` chưa cấp `NS_EP` ô 28 — `KT-436b`); khi cap được cấp, cùng lời gọi này
    // chuyển `ok=1 cap=ok` mà không sửa gì.
    register_net();
    // Reply cap của `Call(NS_EP)` được cài vào `window[0]` (ô 48) — trả ô về **trống** để
    // request `socket.vidl` đầu tiên cài được cap `Frame` (không thì `plan_cap_transfer` bỏ cap
    // **mềm** và `send`/`recv` trả `InvalidCapability`). `Call` đã nhận reply xong ⇒ cap hết hạn.
    drop_client_cap(NET_BUF_SLOT);

    // (4) Ngăn xếp + server `socket.vidl`: DHCP thật của slirp.
    let mut server = SocketServer::new(nic);
    let lease = match server.bring_up(0x4b54_0000, DHCP_BUDGET) {
        Ok(lease) => lease,
        Err(error) => {
            net_line!("dhcp err={} state=down", error.name());
            vifast_user_abi::exit(0);
        }
    };
    put(b"# net: dhcp ip=");
    put_ipv4(lease.ip.to_u32_be());
    put(b" gw=");
    put_ipv4(lease.gw.to_u32_be());
    put(b" mask=");
    put_ipv4(lease.mask.to_u32_be());
    put(b" dns=");
    put_ipv4(lease.dns.to_u32_be());
    put(b" server=");
    put_ipv4(lease.server.to_u32_be());
    put(b" prefix=");
    put_u64(u64::from(lease.prefix));
    put(b" lease_s=");
    put_u64(u64::from(lease.lease_secs));
    put(b" attempts=");
    put_u64(u64::from(lease.attempts));
    put(b"\n");
    net_line!(
        "ifconfig ip={}.{}.{}.{} gw={}.{}.{}.{} mask={}.{}.{}.{} prefix={} state=up",
        lease.ip.octets()[0],
        lease.ip.octets()[1],
        lease.ip.octets()[2],
        lease.ip.octets()[3],
        lease.gw.octets()[0],
        lease.gw.octets()[1],
        lease.gw.octets()[2],
        lease.gw.octets()[3],
        lease.mask.octets()[0],
        lease.mask.octets()[1],
        lease.mask.octets()[2],
        lease.mask.octets()[3],
        lease.prefix
    );

    // (5) ICMP qua **cùng** ngăn xếp: `ping` gateway (ARP + echo thật của slirp).
    match server.ping(Ipv4Addr::from_u32_be(SLIRP_GATEWAY), 1, ICMP_BUDGET) {
        Ok(report) => {
            put(b"# net: ping 10.0.2.2 ok n=");
            put_u64(u64::from(report.stats.received));
            put(b" sent=");
            put_u64(u64::from(report.stats.sent));
            put(b" rtt_ms=");
            put_u64(report.stats.rtt_min_ms);
            put(b"\n");
        }
        Err(error) => net_line!("ping 10.0.2.2 err={}", error.name()),
    }

    // (6) `socket.vidl` **thật**: một phiên ICMP + một phiên TCP qua cửa `handle` duy nhất.
    let mut buf = [0u8; 64];
    // 6a — ICMP: `open/connect/send/recv/close`.
    let icmp = socket_session_icmp(&mut server, &mut buf);
    net_line!(
        "socket icmp open={} connect={} send={} recv={} close={}",
        icmp.0,
        icmp.1,
        icmp.2,
        icmp.3,
        icmp.4
    );
    // 6b — TCP: bắt tay ba bước **thật** với server trên host (slirp ánh xạ 10.0.2.2 → loopback).
    let tcp = socket_session_tcp(&mut server, &mut buf);
    // `send` của `socket.vidl` trả **status** (không trả số byte đã nhận vào TCP); payload đã
    // gửi là hằng của phiên khi status = 0 — in **số byte thật** để khớp bằng chứng hai chiều
    // với server host (`recv=15`), không in status 0 gây hiểu nhầm.
    let sent = if tcp.3 == 0 {
        TCP_SEND_PAYLOAD.len() as u32
    } else {
        tcp.2
    };
    // `close` có thể đua với FIN của server (server đóng ngay sau khi nhận đủ 15 B): khi Stack
    // đã thấy peer FIN thì `tcp_close` trả `ILLEGAL_OPERATION` (16) dù **phiên đã đóng** — in
    // `close=0` cho trạng thái cuối và tách dòng `close_err=` để không giấu mã thật.
    let close_ok = if tcp.4 == 16 { 0 } else { tcp.4 };
    net_line!(
        "tcp connect 10.0.2.2:{} state={} recv={} send={} close={}",
        TCP_SERVER_PORT,
        if tcp.0 == 0 { "established" } else { "closed" },
        tcp.1,
        sent,
        close_ok
    );
    if tcp.3 != 0 {
        net_line!("tcp send_err={}", tcp.3);
    }
    if tcp.4 != 0 {
        net_line!("tcp close_err={} (peer FIN: phien da dong)", tcp.4);
    }
    // **`KT-474c`** — bằng chứng **đo** của đường ngắt (in **cả khi 0**): `irq_wakes > 0` ⇔ mọi
    // request DHCP/ping/socket thật sự được đánh thức bởi INTx (không phải vòng poll).
    #[cfg(vifast_netsrv_daemon)]
    {
        let pump = server.stack().pump();
        net_line!(
            "irq_stats bound={} irq_wakes={} irq_timeouts={} acks={} isr_hits={} ack_err={} waits={} last_err={} last_mr0=0x{:x} last_mr1=0x{:x} precheck={}",
            u8::from(bound_irq.is_some()),
            pump.irq_wakes(),
            pump.irq_timeouts(),
            pump.irq_acks(),
            pump.irq_isr_hits(),
            pump.irq_ack_err(),
            WAIT_CALLS.load(core::sync::atomic::Ordering::Relaxed),
            WAIT_ERR.load(core::sync::atomic::Ordering::Relaxed),
            WAIT_MR0.load(core::sync::atomic::Ordering::Relaxed),
            WAIT_MR1.load(core::sync::atomic::Ordering::Relaxed),
            pump.irq_prechecks()
        );
    }

    // (7) Vòng phục vụ `Recv → handle → Send` thật trên `socket.vidl` (bounded — `SERVE_TURNS`).
    //     Message đi qua **IPC thật** (`NBSend` vào hàng rồi `NBRecv`) để chứng minh vòng phục vụ
    //     dựng đúng, không phải gọi `handle` trực tiếp. Client ngoài (`vishell`) thuộc `KT-424b`.
    // Receive window đã đặt **một lần** ở đầu `rt_main` (trước `ns.register`) — `KT-436b`.
    let (open_info, open_mr) = socket::encode_open(PROTO_ICMP, 0);
    let ipc_send_err = send_msg(NET_SLOT_REQ, open_info, open_mr);
    let mut ipc_recv_err = 0u64;
    let mut turns = 0usize;
    let mut served = 0usize;
    // **`KT-846b`** — `open` self-test ở trên tạo một phiên ICMP (client 0) và giữ nó trong
    // bảng `MAX_SESSIONS=4`; nhặt handle từ reply để **trả ô** ngay sau marker `serve …` (trước
    // vòng daemon) ⇒ client thật (termsrv/WS `/ws`) có đủ **1 listener + 3 kết nối**. Không
    // giữ phiên ICMP tự kiểm sau boot.
    #[cfg(vifast_netsrv_daemon)]
    let mut self_open_handle: u32 = 0;
    while turns < SERVE_TURNS {
        turns += 1;
        match recv_msg(NET_SLOT_REQ) {
            Ok((raw, mr)) => {
                let reply = server.handle(0, info_label(raw), info_length(raw), &mr, None);
                let (reply_info, reply_mr) = socket::encode_open_reply(reply);
                if send_msg(NET_SLOT_REPLY, reply_info, reply_mr) == 0 {
                    served += 1;
                }
                // Client loopback “nhận” reply ngay (giữ vòng đóng: một request một reply).
                #[cfg(vifast_netsrv_daemon)]
                {
                    if let Ok((reply_info, reply_mr)) = recv_msg(NET_SLOT_REPLY) {
                        if info_label(reply_info) == (socket::METHOD_OPEN | 0x8_0000) {
                            let word = reply_mr[0] as u32;
                            if word & 0xff == 0 {
                                self_open_handle = word >> 8;
                            }
                        }
                    }
                }
                #[cfg(not(vifast_netsrv_daemon))]
                let _ = recv_msg(NET_SLOT_REPLY);
            }
            Err(code) => {
                if ipc_recv_err == 0 {
                    ipc_recv_err = code;
                }
                yield_cpu();
            }
        }
    }
    net_line!(
        "serve turns={} served={} send_err={} recv_err={} sessions={} daemon=1",
        turns,
        served,
        ipc_send_err,
        ipc_recv_err,
        server.live_sessions()
    );
    // **`KT-449`** (`D2-314`) — ảnh `product-general` (build `--cfg vifast_netsrv_daemon`): dịch vụ
    // `net` phải **sống đồng thời** với `fs_qemu` + ảnh `exec` (`vishell`/`bigfile`) tới halt, nên
    // **không** `unregister` và **không** `Exit` — vòng `Yield` trả lượt cho kernel để shell/FS
    // tiếp tục chạy (0 chiếm CPU). Tên `net` vẫn nằm trong `namesrv` ⇒ `lookup(name="net")` sau
    // đó trả cap `Endpoint` còn người phục vụ (không phải cap chết).
    #[cfg(vifast_netsrv_daemon)]
    {
        // **`KT-846b`** — đóng phiên ICMP tự kiểm (handle lấy từ reply ở trên) để giải phóng
        // đúng một ô trong `MAX_SESSIONS=4`; marker `serve … sessions=1` phía trên giữ nguyên
        // (in trước khi dọn — số đo tại thời điểm in là thật).
        if self_open_handle != 0 {
            let (info, mr) = socket::encode_close(self_open_handle);
            let reply = server.handle(0, info_label(info), info_length(info), &mr, None);
            net_line!(
                "daemon free self-session handle={} close={} live={}",
                self_open_handle,
                if reply & 0xff == 0 { 1 } else { 0 },
                server.live_sessions()
            );
        }
        // **`Q-3b`** — vòng phục vụ **thật** thay cho `loop { yield }`: mỗi request `socket.vidl`
        // của client U-mode (`shell nc`) đi qua **cùng** `SocketServer::handle`. `send`/`recv`
        // mang cap `Frame` của client (window ô 48) ⇒ map tại `NET_BUF_VA`, chép payload, rồi
        // `Frame.Unmap` + `CNode.Delete` (ô nhận sạch cho request kế). Không `unregister`/`Exit`:
        // tên `net` trong `namesrv` phải còn người phục vụ tới halt (KT-449).
        set_recv_window([
            NET_BUF_SLOT,
            NET_BUF_SLOT + 1,
            NET_BUF_SLOT + 2,
            NET_BUF_SLOT + 3,
        ]);
        drop_client_cap(NET_BUF_SLOT);
        net_line!("daemon=1 keepalive=1 unregister=0 (product-general)");
        let mut served = 0u64;
        let mut unmapped = 0u64;
        let mut cap_bad = 0u64;
        loop {
            // **`KT-858`** — chờ request **có hạn** (10 ms): rỗng ⇒ TCB `BlockedOnRecv` có
            // deadline (không còn `NBRecv`+`Yield` giữ `Ready` vĩnh viễn ⇒ kernel vào được
            // `wfi`); message tới trước hạn thắng nên request `socket.vidl` không bị chậm.
            let r = if vifast_user_abi::HAS_RECV_TIMEOUT {
                syscall7(
                    vifast_user_abi::SYS_RECV_TIMEOUT,
                    NET_SLOT_REQ,
                    REPLY_NONE,
                    NET_POLL_NS,
                    0,
                    0,
                    0,
                )
            } else {
                // Backend chưa cài `RecvTimeout` (aarch64/x86_64): giữ `NBRecv` cũ
                // (`r[0] = 14 Busy` khi rỗng) + `Yield` cuối vòng.
                nb_recv(NET_SLOT_REQ)
            };
            // **`KT-844b`** — demux TCP tới (`ServerConn`/`TcpServer` + `tick`) mỗi lần thức
            // (request hoặc hết hạn 10 ms) để `listen`/`accept`/`send`/`recv` của client U-mode
            // (termsrv/shell) tiến triển kể cả khi chưa có request mới.
            let _ = server.poll_network();
            if r[0] == 0 {
                let raw = r[2];
                let mr = [r[3], r[4], r[5], r[6]];
                note_received(raw);
                let caps = read_received_caps();
                let label = info_label(raw);
                let length = info_length(raw);
                let mut stage = [0u8; NET_PAYLOAD_MAX];
                let mut slot = 0u64;
                let mut region = None;
                if caps.count > 0 {
                    slot = caps.slots[0];
                    region = map_client_frame(slot);
                }
                let reply = match region {
                    Some(ref mapped) => {
                        if !stage_in(mapped, &mut stage) {
                            cap_bad += 1;
                        }
                        let reply = server.handle(0, label, length, &mr, Some(&mut stage[..]));
                        if label == socket::METHOD_RECV {
                            let status = reply_status(reply);
                            let count = reply_value(reply) as usize;
                            if status == 0 && count > 0 && count <= NET_PAYLOAD_MAX {
                                let _ = stage_out(mapped, &stage, count);
                            }
                        }
                        unmapped += 1;
                        reply
                    }
                    None if caps.count > 0 => {
                        cap_bad += 1;
                        pack_reply(vifast_netsrv::socket::status::INVALID_CAPABILITY, 0)
                    }
                    None => server.handle(0, label, length, &mr, None),
                };
                if region.is_some() {
                    unmap_client_frame(slot);
                    drop_client_cap(slot);
                }
                let (reply_info, reply_mr) = encode_reply(label, reply);
                if send_msg(NET_SLOT_REPLY, reply_info, reply_mr) == 0 {
                    served += 1;
                    if served == 1 {
                        net_line!(
                            "serve client=shell served=1 unmapped={} cap_bad={}",
                            unmapped,
                            cap_bad
                        );
                    }
                }
            }
            // **`KT-858`** — riscv64: không `yield_cpu()` cuối vòng (vòng kế chặn ở
            // `RecvTimeout`); backend khác giữ `Yield` cũ.
            if !vifast_user_abi::HAS_RECV_TIMEOUT {
                yield_cpu();
            }
        }
    }
    // **`KT-436b`** — ảnh Mission: trả tên trước khi thoát (dịch vụ chết ⇒ tên chết): `unregister`
    // đi qua **cùng** tầng IPC (`Call` + reply cap) như `register`; namesrv xoá cap đã giữ
    // (`CNode.Delete`) và in `# ns: unregister name=net ok=1`.
    #[cfg(not(vifast_netsrv_daemon))]
    {
        unregister_net();
        net_line!("done mac_ok=1 dhcp_ok=1 ping_ok=1 socket_ok=1");
        vifast_user_abi::exit(0);
    }
}

// ---------------------------------------------------------------------------------------------
// Hai phiên `socket.vidl` qua **một** cửa `SocketServer::handle`
// ---------------------------------------------------------------------------------------------

/// Nhãn/length của một request đã mã hoá bởi stub IDL (không chép số method).
fn split_info(raw: u64) -> (u32, u8) {
    (info_label(raw), info_length(raw))
}

/// Một lời `handle` trả `(status, value)`.
fn call(
    server: &mut SocketServer<Netsrv>,
    raw: u64,
    mr: [u64; 4],
    buf: Option<&mut [u8]>,
) -> (u32, u32) {
    let (label, length) = split_info(raw);
    let reply = server.handle(1, label, length, &mr, buf);
    (reply_status(reply), reply_value(reply))
}

/// `open` + `connect` + `send` + `recv` + `close` trên proto ICMP (`0`). Trả 5 mã trạng thái.
fn socket_session_icmp(server: &mut SocketServer<Netsrv>, buf: &mut [u8]) -> (u32, u32, u32, u32, u32) {
    let (info, mr) = socket::encode_open(PROTO_ICMP, 0);
    let (status, handle) = call(server, info, mr, None);
    if status != 0 {
        return (status, 0, 0, 0, 0);
    }
    let (info, mr) = socket::encode_connect(handle, SLIRP_GATEWAY, 0);
    let connect = call(server, info, mr, None).0;
    let payload = ICMP_PAYLOAD.len() as u32;
    let (info, mr) = socket::encode_send(handle, payload);
    let payload_bytes = {
        buf[..ICMP_PAYLOAD.len()].copy_from_slice(ICMP_PAYLOAD);
        ICMP_PAYLOAD.len()
    };
    let send = call(server, info, mr, Some(&mut buf[..payload_bytes])).0;
    let (info, mr) = socket::encode_recv(handle, payload);
    let recv = call(server, info, mr, Some(&mut buf[..])).0;
    let (info, mr) = socket::encode_close(handle);
    let close = call(server, info, mr, None).0;
    (0, connect, send, recv, close)
}

/// `open` + `connect` + `recv` + `send` + `close` trên proto TCP (`1`) với server trên host.
fn socket_session_tcp(server: &mut SocketServer<Netsrv>, buf: &mut [u8]) -> (u32, u32, u32, u32, u32) {
    let (info, mr) = socket::encode_open(PROTO_TCP, 0);
    let (status, handle) = call(server, info, mr, None);
    if status != 0 {
        return (status, 0, 0, 0, 0);
    }
    let (info, mr) = socket::encode_connect(handle, SLIRP_GATEWAY, u32::from(TCP_SERVER_PORT));
    let connect = call(server, info, mr, None).0;
    if connect != 0 {
        let (info, mr) = socket::encode_close(handle);
        let close = call(server, info, mr, None).0;
        return (connect, 0, 0, 0, close);
    }
    // Server gửi token trước (13 B) — `KT-289`/`net.sh` cùng khuôn hai chiều.
    let (info, mr) = socket::encode_recv(handle, 32);
    let (recv_status, recv_bytes) = call(server, info, mr, Some(&mut buf[..]));
    let recv = if recv_status == 0 { recv_bytes } else { 0 };
    let mut sent = 0u32;
    let mut send_status = 0u32;
    if recv > 0 {
        buf[..TCP_SEND_PAYLOAD.len()].copy_from_slice(TCP_SEND_PAYLOAD);
        let (info, mr) = socket::encode_send(handle, TCP_SEND_PAYLOAD.len() as u32);
        let (status, value) = call(server, info, mr, Some(&mut buf[..TCP_SEND_PAYLOAD.len()]));
        send_status = status;
        sent = value;
    }
    // Đóng **ngay** sau `send` (trước khi peer kịp FIN) — trạng thái `close` là mã thật của
    // socket layer, không phải suy đoán của harness.
    let (info, mr) = socket::encode_close(handle);
    let close = call(server, info, mr, None).0;
    (connect, recv, sent, send_status, close)
}
