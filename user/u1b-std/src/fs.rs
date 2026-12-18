// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`fs`** — PAL hệ thống tệp của U-mode: client **`fs.vidl`** (10 method) nói chuyện với
//! `fssrv` qua IPC (0 syscall mới). **Mặc định `Call` chặn** ([`IpcMode::Blocking`], `KT-447`
//! `D2-314`) vì rig `proc_fs_srv` đã cấp `Reply` cap; chế độ bounded (`NBSend` + vòng `NBRecv`
//! có hạn) vẫn còn nguyên cho **host test** và cho ca âm `TimedOut` — xem [`KernelIpc`]
//! §"Vì sao mặc định là `Blocking`".
//!
//! # Một nguồn bố cục dây: `vifast_idl::fs`
//!
//! Module này **không** chép `MessageInfo`/MR/`bytes24`/`status` — mọi encode request đi
//! `vifast_idl::fs::encode_*`, mọi decode reply đi `vifast_idl::fs::decode_reply`, đúng stub sinh
//! tự động từ `spec/protocols/fs.vidl` (`KT-420`, `D2-102c`). Client chỉ thêm **chính sách**:
//! kiểm đường dẫn ≤ 24 B, yêu cầu **buffer cap** cho method cần buffer, fail-closed khi reply
//! sai label/`length`, và giải mã `status | (value << 8)` theo đúng 4 mã của `fs.vidl`.
//!
//! # Buffer cap
//!
//! `read`/`write`/`stat`/`readdir`/`rename` đi qua **cap buffer của người gọi** (`fs.vidl` §quy
//! ước dây): server ghi/đọc trực tiếp vùng đã map. PAL nhận **CPTR** trong [`Fs::new`] và đặt nó
//! vào send window trước mỗi request qua [`Ipc`] — host test thay `Ipc` bằng mock nên kiểm được
//! **cả** số cap trong `MessageInfo` lẫn byte trong buffer.
//!
//! # Buffer lớn: chia lô theo `off` (`KT-442`)
//!
//! Khung dây **một** message vẫn là [`MAX_IO`] = 512 B (`fs_qemu` staging 512 B/lượt), nhưng
//! **buffer của client** không còn bị chặn ở 512 B: [`Fs::read`]/[`Fs::write`] chia buffer lớn
//! thành các lô `MAX_IO` theo `off` tăng dần — server đã hỗ trợ `off`, **không** đổi `fs.vidl`
//! hay ABI. Quy ước lỗi giữa đường: `read` giữ byte đã đọc (`Ok(n)` nếu `n > 0`), `write` trả
//! `Err` ngay (không giả vờ thành công). `File::read`/`write` và `Fs::write_file` hưởng cùng
//! đường này.
//!
//! # Trạng thái nối server thật (`KT-429`, đo lại `KT-438`, bật `KT-447`)
//!
//! `KT-429` đã nối client này với **server thật** `fs_qemu` trên đĩa (nhánh `fs.vidl` của
//! `wire::handle`); host test vẫn dùng [`mock::MockFs`] vì cùng stub dây. `KT-438` đo `Call` chặn
//! trên ảnh thật khi rig **thiếu** `Reply` cap (`BadReply`); `KT-447` cấp `Reply` cap ở rig
//! (`proc_fs_srv::FS_REPLY_SLOT` = 33) và `fs_qemu` `Recv` kèm reply slot ⇒ `Call` chặn **chạy**,
//! nên mặc định đổi sang `Blocking` (bounded giữ cho host test + ca âm `TimedOut`).

use vifast_idl::fs as wire;
use vifast_user_abi::{
    call as ipc_call, info_caps, info_label, info_length, nb_recv, nb_send, set_send_caps,
    yield_now,
};

/// `status` = thành công (`fs.vidl`, bảng KT-77c).
pub const OK: u32 = 0;
/// `status` = hết entry/hết tệp.
pub const END: u32 = 1;
/// `status` = lỗi; `value` = mã ABI `[error]` ở **byte 1**.
pub const ERR: u32 = 2;
/// `status` = dịch vụ chưa sẵn sàng (chưa mount).
pub const NOFS: u32 = 3;

/// Mặt nạ `status`/`value` của `status | (value << 8)` (24 bit `value`).
const STATUS_MASK: u32 = 0xFF;
const VALUE_MASK: u32 = 0x00FF_FFFF;

/// Độ dài tối đa đường dẫn `bytes24` của `fs.vidl` (nội tuyến, `open`/`mkdir`/`unlink`).
pub const PATH_MAX: usize = 24;

/// Lỗi của client FS — fail-closed, **không** đoán trạng thái đích.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FsError {
    /// Syscall `Call` trả mã ABI, hoặc server trả `ERR` với mã ABI ở `value`.
    Abi(u64),
    /// Đường dẫn rỗng/dài hơn [`PATH_MAX`] — từ chối **trước** khi gửi (không đốt IPC).
    BadPath,
    /// `size`/`len` vượt `u32` hoặc buffer thiếu cho method cần cap.
    Invalid,
    /// Server chưa sẵn sàng (`status = NOFS`) — **chỉ** khi server trả đúng `status = 3`; client
    /// không tự bịa trạng thái này khi chưa gọi IPC.
    NoService,
    /// Reply sai label/`length`/phương thức, hoặc `value` vượt `u32` — **không** nhận dữ liệu.
    BadReply,
    /// **`KT-438`** — `Call` trả `Cancelled` (15): server nhận request nhưng **không** có reply
    /// cap để trả (`Recv` của server **không** kèm reply slot) — xem [`IpcMode::Blocking`]. Từ
    /// `KT-447` rig `proc_fs_srv` đã cấp `Reply` cap nên đường này **không** còn là mặc định trên
    /// ảnh; nhánh `BadState` giữ nguyên để ánh xạ đúng nếu kernel nạp `a0 = 15`.
    BadState,
    /// **`KT-438`** — hết [`REPLY_BUDGET`] vòng `NBRecv` mà không có reply: server **vắng** hoặc
    /// **im**. Tên riêng của "timeout" (không đoán dữ liệu, không treo).
    TimedOut,
    /// Đã [`File::close`]/[`Dir::close`] rồi — dùng lại handle là lỗi, không đoán fd.
    Closed,
}

impl FsError {
    /// Tên **ổn định** cho log/bằng chứng (không dùng `{:?}` — Rust đổi định dạng Debug được).
    /// Mã ABI giữ nguyên ở [`FsError::Abi`].
    pub const fn name(self) -> &'static str {
        match self {
            Self::Abi(_) => "Abi",
            Self::BadPath => "BadPath",
            Self::Invalid => "Invalid",
            Self::NoService => "NoService",
            Self::BadReply => "BadReply",
            Self::BadState => "BadState",
            Self::TimedOut => "TimedOut",
            Self::Closed => "Closed",
        }
    }

    /// Mã ABI kèm theo (chỉ có nghĩa với [`FsError::Abi`]).
    pub const fn abi(self) -> u64 {
        match self {
            Self::Abi(code) => code,
            _ => 0,
        }
    }
}

/// Reply thô của một `Call`: `MessageInfo` + 4 MR (đúng `[u64; 7]` của shim, đã bỏ `error/value`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IpcReply {
    /// `MessageInfo` của reply.
    pub info: u64,
    /// `MR0..MR3`.
    pub mr: [u64; 4],
}

/// Vùng buffer đi kèm request: CPTR của cap **và** lát byte tương ứng ở phía client.
///
/// Ảnh thật dùng `cptr` (kernel trao vùng đã map cho server); host test dùng `bytes` để mock
/// đóng vai server. Một kiểu cho cả hai phía ⇒ test kiểm **đúng** byte mà server sẽ thấy.
pub struct BufferCap<'a> {
    /// CPTR của cap `Frame` (buffer) trong CSpace của client.
    pub cptr: u64,
    /// Lát byte tương ứng (mock server dùng; ảnh thật bỏ qua).
    pub bytes: &'a mut [u8],
}

/// Chế độ IPC của client.
///
/// **`KT-447`** (`D2-314`) — **mặc định là [`IpcMode::Blocking`]** (`Call` chặn): rig
/// `proc_fs_srv` nay cấp **một** object `Reply` (`FS_REPLY_SLOT` = 33) và `fs_qemu` `Recv` **kèm
/// reply slot**, nên kernel cài reply cap cho người gọi và client **ngủ** tới khi có reply. Số đo
/// trước đó (`KT-438`: rig thiếu cap ⇒ `Cancelled` 15 ⇒ client đọc vùng nhận cũ `BadReply`) là lý
/// do `Blocking` từng **không** bật được — nay đã gỡ ở đúng chỗ (rig), không phải ở client.
///
/// [`IpcMode::Bounded`] **giữ nguyên** (không xoá): host test đo `wait_bounded_reply`/`TimedOut`
/// dùng nó, và nó là đường dự phòng khi chạy trên ảnh **chưa** có `Reply` cap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IpcMode {
    /// `NBSend` + vòng `NBRecv`/`Yield` có hạn — đường **dự phòng** cho ảnh chưa cấp reply cap và
    /// ca âm `TimedOut` (hợp đồng dây cũ, 0 đổi).
    Bounded,
    /// `Call` chặn — **mặc định** từ `KT-447`: client ngủ trong kernel tới khi server trả lời. Bên
    /// nhận **phải** `Recv` kèm reply slot (`ObjType::Reply` trong CSpace): rig `proc_fs_srv` cấp
    /// `Reply` ở ô `FS_REPLY_SLOT` = 33 và `fs_qemu` `Send` trên ô đó.
    #[default]
    Blocking,
}

impl IpcMode {
    /// Tên **ổn định** cho log bằng chứng (`# fs bench: plan … mode=…`, `# fs: ipc stats …`).
    pub const fn name(self) -> &'static str {
        match self {
            Self::Bounded => "bounded",
            Self::Blocking => "blocking",
        }
    }
}

/// Số đo IPC của một client (đếm **trong** client, không syscall mới) — `KT-438`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IpcStats {
    /// Số request đã đốt (mỗi request đúng một `NBSend`/`Call`).
    pub calls: u32,
    /// Số vòng `NBRecv` + `Yield` của chế độ bounded (`Call` = 0). Đây là "turn" đo được.
    pub turns: u32,
}

impl IpcStats {
    /// Số đo rỗng (dùng trong `const fn`).
    pub const ZERO: Self = Self { calls: 0, turns: 0 };

    /// Số lượt chờ trung bình của **một** request, nhân 100 (`0` khi chưa có request).
    pub const fn avg_turns_x100(self) -> u32 {
        match self.turns.saturating_mul(100).checked_div(self.calls) {
            Some(value) => value,
            None => 0,
        }
    }
}

/// Kênh IPC của client — ảnh thật dùng [`KernelIpc`], host test/demo dùng [`mock::MockFs`].
pub trait Ipc {
    /// `Call(target, info, mr)` kèm tuỳ chọn bàn giao **một** cap buffer trong send window.
    fn call(
        &mut self,
        target: u64,
        info: u64,
        mr: [u64; 4],
        cap: Option<BufferCap<'_>>,
    ) -> Result<IpcReply, FsError>;

    /// Số đo IPC của kênh (mặc định rỗng — mock host không đo).
    fn stats(&self) -> IpcStats {
        IpcStats::ZERO
    }
}

/// `KError::Busy` (14) — `NBRecv` trên hàng rỗng: **chưa** có reply, thử lại (không phải lỗi).
const NB_RECV_BUSY: u64 = 14;
/// `KError::Cancelled` (15) — `Call` tới server dùng `NBRecv`: kernel **không** có reply cap để
/// cài vào lượt nhận ⇒ người gọi bị đánh thức với mã này (đo được ở `KT-438`).
const IPC_CANCELLED: u64 = 15;
/// Ô endpoint **reply** của ảnh (`ep::REPLY_U64` = 4 — cùng object `fssrv` trả về). Không phải
/// cửa ABI mới: `fs_qemu` (server) `NBSend` reply lên **đúng** endpoint shell đang dùng.
pub const REPLY_EP: u64 = 4;
/// Trần vòng `NBRecv` chờ reply (mỗi vòng một `Yield` — server có lượt để chạy). Hết hạn ⇒
/// [`FsError::TimedOut`] **có tên**, **không treo**: đây là đường phát hiện "server vắng/im" của
/// client (khi endpoint cap có mà không ai phục vụ). **Không** nới ở `KT-438`.
pub const REPLY_BUDGET: u32 = 200_000;

/// IPC thật của ảnh. **Mặc định (`KT-447`): `Call` chặn** — client ngủ trong kernel tới khi
/// server trả lời (server `Recv` **kèm reply slot**); `IpcStats.turns` = **0** vì không có vòng
/// `NBRecv`/`Yield` nào. [`IpcMode::Bounded`] (`NBSend` + `NBRecv` có hạn) vẫn còn nguyên cho host
/// test + ca âm `TimedOut`. Dữ liệu đi qua **vùng đã map** của buffer cap ở cả hai chế độ.
///
/// # Vì sao mặc định là `Blocking` (`KT-447`, sau khi `KT-438` đo được hai chỗ chặn)
///
/// `KT-438` cài [`IpcMode::Blocking`] để **đo** và kết luận **chưa** bật, vì:
///
/// 1. **Rig chưa có `Reply` cap.** `Call` chặn của kernel chỉ trả lời được khi bên nhận `Recv`
///    **kèm reply slot** đang giữ một object `Reply` (`vifast-core::core_ipc::recv` →
///    `require_cap_type(…, ObjType::Reply)`); rig `proc_fs_srv` chỉ **copy** endpoint `fs` (ô 7)
///    và `ep::REPLY` (ô 4). U-mode **không** tự tạo được `Reply` (`Untyped.Retype` chỉ cài
///    `Frame`/`PageTable`/`VSpace` ⇒ `NotSupported` 18) ⇒ đo được `BadReply` (client đọc vùng
///    nhận cũ sau `Cancelled` 15).
/// 2. **Vòng phục vụ phải poll `ns.vidl`.** `fs_qemu` vừa phục vụ vừa poll `ns.vidl` để mount NVMe
///    (`nvmesrv` đăng ký `blk` **sau** khi shell `run` nó) — `Recv` chặn cứng sẽ không bao giờ
///    chạy mount (kernel không có `Recv` timeout).
///
/// `KT-447` gỡ **đúng hai** chỗ đó ở phía server, không phải bằng cách nới ngưỡng:
/// rig `proc_fs_srv` `retype(ObjType::Reply)` rồi đặt vào cnode fs ở ô 33 (khuôn
/// `NS_REPLY_SLOT` = 29 của `proc_namesrv`), `fs_qemu` `Recv(ep::FS, 33)` + `Send(33)`, và vòng
/// phục vụ **chỉ** poll `ns.vidl` khi ảnh **có** thiết bị NVMe (`# fs: nvme_present=1`) — không
/// NVMe (`bench-fs`/`vishell`) thì `Recv` chặn ngay từ lượt đầu. Vì thế mặc định đổi sang
/// [`IpcMode::Blocking`]; [`IpcMode::Bounded`] **không** bị xoá (host test `TimedOut` + đường dự
/// phòng), và [`crate::fs::REPLY_BUDGET`] vẫn là trần của nó.
///
/// # Buffer cap: vùng đã map
///
/// Request `read`/`write`/… mang **một** cap `Frame` (CPTR trong send window). Ảnh thật map Frame
/// đó vào VSpace của mình một lần ([`DmaRegion`](vifast_urt::dma::DmaRegion)) rồi truyền lát cắt
/// đã map qua [`Self::window`]: client chép **vào** cửa sổ trước khi gửi và chép **ra** sau reply
/// — server đọc/ghi **cùng** byte vật lý, không copy qua dây. Không có cửa sổ (host test / chưa
/// map) thì [`BufferCap::bytes`] là vùng giả của mock.
#[derive(Debug)]
pub struct KernelIpc<'w> {
    /// CPTR endpoint reply (mặc định [`REPLY_EP`] = 4) — chỉ dùng ở chế độ bounded.
    pub reply: u64,
    /// Cửa sổ đã map của buffer cap (`None` ⇔ chưa map / test host).
    pub window: Option<&'w mut [u8]>,
    /// Chế độ IPC (**mặc định `Blocking`** từ `KT-447`).
    mode: IpcMode,
    /// Ngân sách chờ reply của kênh — production luôn là [`REPLY_BUDGET`]; phép đo QEMU được
    /// thu nhỏ **có khai báo** (`with_budget`) để không đốt hết thời gian boot.
    budget: u32,
    /// Số đo của kênh (đếm trong client).
    stats: IpcStats,
}

impl Default for KernelIpc<'_> {
    fn default() -> Self {
        Self {
            reply: 0,
            window: None,
            mode: IpcMode::Blocking,
            budget: REPLY_BUDGET,
            stats: IpcStats::ZERO,
        }
    }
}

impl<'w> KernelIpc<'w> {
    /// IPC thật trên endpoint reply `reply` (không có cửa sổ map sẵn) — **mặc định `Blocking`**
    /// (`KT-447`); đổi sang bounded bằng [`Self::with_mode`].
    pub const fn new(reply: u64) -> Self {
        Self {
            reply,
            window: None,
            mode: IpcMode::Blocking,
            budget: REPLY_BUDGET,
            stats: IpcStats::ZERO,
        }
    }

    /// Gắn cửa sổ đã map của **buffer cap** (cùng CPTR truyền cho [`Fs::new`]).
    pub fn with_window(window: &'w mut [u8]) -> Self {
        Self {
            reply: REPLY_EP,
            window: Some(window),
            mode: IpcMode::Blocking,
            budget: REPLY_BUDGET,
            stats: IpcStats::ZERO,
        }
    }

    /// Đổi chế độ IPC (mặc định **`Blocking`** từ `KT-447`; `Bounded` dùng cho host test +
    /// ca âm `TimedOut` và cho ảnh chưa cấp `Reply` cap).
    pub fn with_mode(self, mode: IpcMode) -> Self {
        Self {
            reply: self.reply,
            window: self.window,
            mode,
            budget: self.budget,
            stats: self.stats,
        }
    }

    /// Thu nhỏ ngân sách chờ reply **chỉ cho phép đo** (production không dùng: mặc định luôn
    /// [`REPLY_BUDGET`]; đây **không** phải cửa nới ngưỡng — ngân sách chỉ giảm).
    pub fn with_budget(self, budget: u32) -> Self {
        Self {
            reply: self.reply,
            window: self.window,
            mode: self.mode,
            budget,
            stats: self.stats,
        }
    }

    /// Số đo của kênh tại thời điểm gọi (số nguyên, không cấp phát).
    pub const fn stats(&self) -> IpcStats {
        self.stats
    }

    /// Chế độ đang dùng — để log bằng chứng in **đúng** chế độ (`mode=bounded|blocking`)
    /// thay vì chép tay một chuỗi có thể trôi khỏi mã.
    pub const fn mode(&self) -> IpcMode {
        self.mode
    }
}

impl Ipc for KernelIpc<'_> {
    fn call(
        &mut self,
        target: u64,
        info: u64,
        mr: [u64; 4],
        cap: Option<BufferCap<'_>>,
    ) -> Result<IpcReply, FsError> {
        let mut cap = cap;
        // (1) Send window: đúng số cap stub đã khai, lệch ⇒ fail-closed **trước** khi đốt IPC.
        let count = match cap {
            Some(ref buffer) => set_send_caps(&[buffer.cptr]),
            None => set_send_caps(&[]),
        };
        if usize::from(info_caps(info)) != count {
            return Err(FsError::Invalid);
        }
        // (2) Chép request vào **vùng đã map** (server đọc Frame, không đọc slice Rust của client).
        if let (Some(window), Some(buffer)) = (self.window.as_deref_mut(), cap.as_mut()) {
            let n = buffer.bytes.len().min(window.len());
            window[..n].copy_from_slice(&buffer.bytes[..n]);
        }
        // (3) Request — một `Call` chặn **hoặc** `NBSend` + vòng `NBRecv` có hạn.
        self.stats.calls = self.stats.calls.saturating_add(1);
        let reply = match self.mode {
            IpcMode::Bounded => {
                // `NBSend` — không chặn (server có thể đang poll `ns.vidl`); hàng đầy ⇒ `Busy`.
                let sent = nb_send(target, info, mr);
                if sent[0] != 0 {
                    return Err(FsError::Abi(sent[0]));
                }
                // `NBRecv` có hạn: `Busy` ⇒ `Yield` cho server chạy rồi thử lại; hết hạn ⇒
                // `TimedOut` (ca "server vắng/im" — không treo, không đoán dữ liệu).
                let reply_ep = self.reply;
                let mut turns = 0u32;
                let outcome = wait_bounded_reply(
                    || nb_recv(reply_ep),
                    || {
                        let _ = yield_now();
                    },
                    self.budget,
                    &mut turns,
                );
                // Đếm **cả** khi cạn ngân sách (số đo đầy đủ, không mất vòng cuối).
                self.stats.turns = self.stats.turns.saturating_add(turns);
                outcome?
            }
            IpcMode::Blocking => {
                // **`KT-447`** — `Call` chặn: kernel giữ client tới khi server **trả lời**; server
                // `Recv` kèm reply slot (ô 33 — rig `proc_fs_srv` cấp `Reply`) rồi `Send` trên ô
                // đó, nên `turns` **không** tăng (không có vòng `NBRecv` nào). `Cancelled` (15)
                // chỉ còn khi ảnh **thiếu** `Reply` cap (rig cũ) ⇒ `BadState` có tên; mã khác giữ
                // nguyên mã ABI.
                let reply = ipc_call(target, info, mr);
                if reply[0] != 0 {
                    return if reply[0] == IPC_CANCELLED {
                        Err(FsError::BadState)
                    } else {
                        Err(FsError::Abi(reply[0]))
                    };
                }
                reply
            }
        };
        // (4) Chép kết quả **ra** slice của caller (server vừa ghi vào Frame).
        if let (Some(window), Some(buffer)) = (self.window.as_deref(), cap.as_mut()) {
            let n = buffer.bytes.len().min(window.len());
            buffer.bytes[..n].copy_from_slice(&window[..n]);
        }
        Ok(IpcReply {
            info: reply[2],
            mr: [reply[3], reply[4], reply[5], reply[6]],
        })
    }

    fn stats(&self) -> IpcStats {
        self.stats
    }
}

/// Chờ **một** reply trong `budget` vòng `NBRecv`/`Yield` (tách khỏi syscall để host test đo
/// đúng ngân sách — `KT-438`).
///
/// `*turns` = số vòng **Busy** đã chờ (0 nếu reply có sẵn) — cộng dồn vào số đo của kênh **kể cả
/// khi cạn ngân sách**. `Busy` (14) ⇒ chưa có reply, nhường lượt rồi thử lại; `budget` vòng cạn
/// ⇒ [`FsError::TimedOut`] **có tên**; lỗi khác ⇒ [`FsError::Abi`] giữ mã (không đoán reply).
fn wait_bounded_reply(
    mut recv: impl FnMut() -> [u64; 7],
    mut yield_turn: impl FnMut(),
    budget: u32,
    turns: &mut u32,
) -> Result<[u64; 7], FsError> {
    loop {
        let reply = recv();
        if reply[0] == 0 {
            return Ok(reply);
        }
        if reply[0] != NB_RECV_BUSY {
            return Err(FsError::Abi(reply[0]));
        }
        *turns = turns.saturating_add(1);
        if *turns >= budget {
            return Err(FsError::TimedOut);
        }
        yield_turn();
    }
}

/// Client `fs.vidl`: giữ endpoint cap + buffer cap của **một** phiên.
pub struct Fs<I: Ipc> {
    ipc: I,
    endpoint: u64,
    buffer: u64,
}

impl<I: Ipc> Fs<I> {
    /// Client trên `endpoint` (cap `Endpoint` của `fssrv`) + `buffer` (CPTR cap `Frame` buffer).
    pub const fn new(ipc: I, endpoint: u64, buffer: u64) -> Self {
        Self {
            ipc,
            endpoint,
            buffer,
        }
    }

    /// Đổi buffer cap (khi đã map Frame khác).
    pub fn set_buffer(&mut self, buffer: u64) {
        self.buffer = buffer;
    }

    /// Endpoint đang dùng (chẩn đoán).
    pub const fn endpoint(&self) -> u64 {
        self.endpoint
    }

    /// Kênh IPC (đọc số đo của mock trong test).
    pub const fn ipc(&self) -> &I {
        &self.ipc
    }

    /// **`KT-438`** — số đo IPC của client: `calls` (request) và `turns` (vòng chờ `NBRecv`).
    /// Ảnh in thành dòng `# fs: ipc stats calls=… turns=…` (bằng chứng trước/sau).
    pub fn stats(&self) -> IpcStats {
        self.ipc.stats()
    }

    /// Gửi **một** request đã encode và giải reply thành `status | value<<8`.
    fn request(
        &mut self,
        info: u64,
        mr: [u64; 4],
        expected: u32,
        cap: Option<BufferCap<'_>>,
    ) -> Result<u32, FsError> {
        let reply = self.ipc.call(self.endpoint, info, mr, cap)?;
        let label = info_label(reply.info);
        let length = info_length(reply.info);
        match wire::decode_reply(label, length, &reply.mr) {
            Some((method, value)) => {
                if method != expected || value > u64::from(u32::MAX) {
                    return Err(FsError::BadReply);
                }
                Ok(value as u32)
            }
            None => Err(FsError::BadReply),
        }
    }

    /// Giải `status | value<<8`; `ERR` ⇒ `Abi(value)`, `NOFS` ⇒ `NoService`, còn lại trả `(status, value)`.
    pub const fn split(reply: u32) -> Result<(u32, u32), FsError> {
        let status = reply & STATUS_MASK;
        let value = (reply >> 8) & VALUE_MASK;
        match status {
            ERR => Err(FsError::Abi(value as u64)),
            NOFS => Err(FsError::NoService),
            OK | END => Ok((status, value)),
            _ => Ok((status, value)),
        }
    }

    /// `open(path)` → fd (`fs.vidl`: O_CREAT, không có cờ `O_EXCL`).
    pub fn open(&mut self, path: &[u8]) -> Result<u32, FsError> {
        let (field, len) = self.path(path)?;
        let (info, mr) = wire::encode_open(field, len);
        let reply = self.request(info, mr, wire::METHOD_OPEN, None)?;
        let (status, value) = Self::split(reply)?;
        if status != OK || value == 0 {
            return Err(FsError::BadReply);
        }
        Ok(value)
    }

    /// `read(fd, off, buf)` → số byte đọc (`END` ⇒ 0, hết tệp).
    ///
    /// **`KT-442`** — `buf` lớn hơn [`MAX_IO`] được đọc **liền mạch**: mỗi lô tối đa [`MAX_IO`]
    /// byte là **một** request `fs.vidl` (khung dây không đổi), `off` tăng dần; dừng khi gặp lô
    /// ngắn (hết dữ liệu hiện có) hoặc đủ `buf`. Lỗi giữa đường: đã nhận được > 0 byte thì trả
    /// `Ok(số byte đã đọc)` — phần đã ghi vào `buf` **không** mất; chưa có byte nào thì trả `Err`.
    /// Quy ước này khác [`Fs::write`] (ghi lỗi ⇒ `Err` ngay); cả hai ghi ở tài liệu [`File`].
    pub fn read(&mut self, fd: u32, off: u64, buf: &mut [u8]) -> Result<usize, FsError> {
        let mut total = 0usize;
        while total < buf.len() {
            let end = total.saturating_add(MAX_IO).min(buf.len());
            let chunk_len = end - total;
            match self.read_once(fd, off.saturating_add(total as u64), &mut buf[total..end]) {
                Ok(0) => break, // `END`/hết tệp — không còn lô nào
                Ok(read) => {
                    total += read;
                    if read < chunk_len {
                        break; // lô ngắn ⇒ hết dữ liệu hiện có
                    }
                }
                Err(error) => {
                    return if total > 0 { Ok(total) } else { Err(error) };
                }
            }
        }
        Ok(total)
    }

    /// **Một** message `read` (khung dây ≤ [`MAX_IO`]): `END`/hết tệp ⇒ `Ok(0)`.
    fn read_once(&mut self, fd: u32, off: u64, buf: &mut [u8]) -> Result<usize, FsError> {
        if buf.is_empty() {
            return Ok(0);
        }
        if buf.len() > MAX_IO {
            return Err(FsError::Invalid);
        }
        let len = u32::try_from(buf.len()).map_err(|_| FsError::Invalid)?;
        let (info, mr) = wire::encode_read(fd, off, len);
        let reply = self.request(
            info,
            mr,
            wire::METHOD_READ,
            Some(BufferCap {
                cptr: self.buffer,
                bytes: buf,
            }),
        )?;
        let (status, value) = Self::split(reply)?;
        if status == END {
            return Ok(0);
        }
        if status != OK || value as usize > buf.len() {
            return Err(FsError::BadReply);
        }
        Ok(value as usize)
    }

    /// `write(fd, off, buf)` → số byte đã ghi.
    ///
    /// **`KT-442`** — `buf` lớn hơn [`MAX_IO`] được ghi **liền mạch** theo lô [`MAX_IO`] B
    /// (`off` tăng dần, mỗi lô một request). Ghi ngắn (`value < len`) ⇒ gửi tiếp phần còn lại ở
    /// `off + đã ghi` (đúng `fs.vidl`). Lỗi giữa đường ⇒ trả `Err` **ngay** (không giả vờ thành
    /// công): các lô trước đã nằm ở server và **không** rollback. Reply `OK` mà không ghi được
    /// byte nào ⇒ [`FsError::BadReply`] (fail-closed, không lặp vô hạn).
    pub fn write(&mut self, fd: u32, off: u64, buf: &[u8]) -> Result<usize, FsError> {
        let mut total = 0usize;
        while total < buf.len() {
            let end = total.saturating_add(MAX_IO).min(buf.len());
            match self.write_once(fd, off.saturating_add(total as u64), &buf[total..end]) {
                Ok(0) => return Err(FsError::BadReply),
                Ok(written) => total += written,
                Err(error) => return Err(error),
            }
        }
        Ok(total)
    }

    /// **Một** message `write` (khung dây ≤ [`MAX_IO`]); chỉ [`Fs::write`] (đường chia lô) gọi.
    fn write_once(&mut self, fd: u32, off: u64, buf: &[u8]) -> Result<usize, FsError> {
        if buf.is_empty() {
            return Ok(0);
        }
        if buf.len() > MAX_IO {
            return Err(FsError::Invalid);
        }
        let len = u32::try_from(buf.len()).map_err(|_| FsError::Invalid)?;
        let (info, mr) = wire::encode_write(fd, off, len);
        // `BufferCap` cần `&mut`; server chỉ **đọc** buffer của `write` nên bản `&mut` chỉ để
        // chung một kiểu — không có nhánh nào ghi vào đây.
        let mut copy = [0u8; MAX_IO];
        copy[..buf.len()].copy_from_slice(buf);
        let reply = self.request(
            info,
            mr,
            wire::METHOD_WRITE,
            Some(BufferCap {
                cptr: self.buffer,
                bytes: &mut copy[..buf.len()],
            }),
        )?;
        let (status, value) = Self::split(reply)?;
        if status != OK || value as usize > buf.len() {
            return Err(FsError::BadReply);
        }
        Ok(value as usize)
    }

    /// `close(fd)`.
    pub fn close(&mut self, fd: u32) -> Result<(), FsError> {
        let (info, mr) = wire::encode_close(fd);
        let reply = self.request(info, mr, wire::METHOD_CLOSE, None)?;
        Self::expect_ok(reply)
    }

    /// `mkdir(path)` — idempotent theo kiểu `mkdir -p`.
    pub fn mkdir(&mut self, path: &[u8]) -> Result<(), FsError> {
        let (field, len) = self.path(path)?;
        let (info, mr) = wire::encode_mkdir(field, len);
        let reply = self.request(info, mr, wire::METHOD_MKDIR, None)?;
        Self::expect_ok(reply)
    }

    /// `unlink(path)` — thư mục còn con ⇒ `ERR` + `Busy` (14).
    pub fn unlink(&mut self, path: &[u8]) -> Result<(), FsError> {
        let (field, len) = self.path(path)?;
        let (info, mr) = wire::encode_unlink(field, len);
        let reply = self.request(info, mr, wire::METHOD_UNLINK, None)?;
        Self::expect_ok(reply)
    }

    /// `rename(old, new)` — hai đường dẫn đi qua buffer `scratch` (≥ 48 B) theo `fs.vidl`.
    pub fn rename(&mut self, scratch: &mut [u8], old: &[u8], new: &[u8]) -> Result<(), FsError> {
        if scratch.len() < PATH_MAX * 2 || old.is_empty() || new.is_empty() {
            return Err(FsError::BadPath);
        }
        if old.len() > PATH_MAX || new.len() > PATH_MAX {
            return Err(FsError::BadPath);
        }
        scratch[..old.len()].copy_from_slice(old);
        scratch[PATH_MAX..PATH_MAX + new.len()].copy_from_slice(new);
        let (info, mr) =
            wire::encode_rename(0, old.len() as u32, PATH_MAX as u32, new.len() as u32);
        let reply = self.request(
            info,
            mr,
            wire::METHOD_RENAME,
            Some(BufferCap {
                cptr: self.buffer,
                bytes: scratch,
            }),
        )?;
        Self::expect_ok(reply)
    }

    /// `readdir(fd, index, names)` → độ dài tên (`END` ⇒ 0, hết entry).
    pub fn readdir(&mut self, fd: u32, index: u32, names: &mut [u8]) -> Result<usize, FsError> {
        if names.is_empty() {
            return Ok(0);
        }
        let (info, mr) = wire::encode_readdir(fd, index);
        let reply = self.request(
            info,
            mr,
            wire::METHOD_READDIR,
            Some(BufferCap {
                cptr: self.buffer,
                bytes: names,
            }),
        )?;
        let (status, value) = Self::split(reply)?;
        if status == END {
            return Ok(0);
        }
        if status != OK || value as usize > names.len() {
            return Err(FsError::BadReply);
        }
        Ok(value as usize)
    }

    /// `stat(fd)` → [`Stat`] (`size`/`ino` 16 B little-endian trong buffer, `kind` ở `value`).
    pub fn stat(&mut self, fd: u32) -> Result<Stat, FsError> {
        let mut info_bytes = [0u8; 16];
        let (info, mr) = wire::encode_stat(fd);
        let reply = self.request(
            info,
            mr,
            wire::METHOD_STAT,
            Some(BufferCap {
                cptr: self.buffer,
                bytes: &mut info_bytes,
            }),
        )?;
        let (status, kind) = Self::split(reply)?;
        if status != OK {
            return Err(FsError::BadReply);
        }
        let mut size = [0u8; 8];
        let mut ino = [0u8; 8];
        size.copy_from_slice(&info_bytes[..8]);
        ino.copy_from_slice(&info_bytes[8..]);
        Ok(Stat {
            size: u64::from_le_bytes(size),
            ino: u64::from_le_bytes(ino),
            kind,
        })
    }

    /// `sync(fd)` — đẩy dữ liệu xuống phương tiện.
    pub fn sync(&mut self, fd: u32) -> Result<(), FsError> {
        let (info, mr) = wire::encode_sync(fd);
        let reply = self.request(info, mr, wire::METHOD_SYNC, None)?;
        Self::expect_ok(reply)
    }

    /// **`KT-428`** — mở tệp và trả [`File`] (vị trí tuần tự bắt đầu ở `0`).
    pub fn file(&mut self, path: &[u8]) -> Result<File<'_, I>, FsError> {
        let fd = self.open(path)?;
        Ok(File {
            fs: self,
            fd,
            offset: 0,
            closed: false,
        })
    }

    /// **`KT-428`** — mở thư mục và trả [`Dir`] (lặp `readdir` từ `index = 0`).
    pub fn dir(&mut self, path: &[u8]) -> Result<Dir<'_, I>, FsError> {
        let fd = self.open(path)?;
        Ok(Dir {
            fs: self,
            fd,
            index: 0,
            closed: false,
        })
    }

    /// **`KT-428`** — ghi trọn `data` vào `path` (`open` → `write` → `close`), trả số byte.
    ///
    /// `close` chạy **cả** khi `write` lỗi (best-effort) để không bỏ fd ở server — lỗi `write`
    /// vẫn là lỗi trả về (không nuốt mã nguồn). **`KT-442`** — `data` lớn hơn [`MAX_IO`] được
    /// [`Fs::write`] chia lô nội bộ, nên `write_file` ghi được tệp lớn liền mạch.
    pub fn write_file(&mut self, path: &[u8], data: &[u8]) -> Result<usize, FsError> {
        let fd = self.open(path)?;
        let written = self.write(fd, 0, data);
        let closed = self.close(fd);
        match written {
            Ok(written) => {
                closed?;
                Ok(written)
            }
            Err(error) => Err(error),
        }
    }

    /// Đường dẫn `bytes24` + `len`; fail-closed trước khi gửi.
    fn path(&self, path: &[u8]) -> Result<([u8; PATH_MAX], u32), FsError> {
        if path.is_empty() || path.len() > PATH_MAX {
            return Err(FsError::BadPath);
        }
        let mut field = [0u8; PATH_MAX];
        field[..path.len()].copy_from_slice(path);
        Ok((field, path.len() as u32))
    }

    fn expect_ok(reply: u32) -> Result<(), FsError> {
        let (status, _) = Self::split(reply)?;
        if status == OK {
            Ok(())
        } else {
            Err(FsError::BadReply)
        }
    }
}

/// Khung dây của **một** message I/O: một request `read`/`write` chở tối đa 512 B.
///
/// **`KT-428`** — hạ `4096 → 512`: `write` cần một bản `&mut` trên **stack**, mà ảnh `exec` chỉ
/// có **1 trang stack** (4 KiB, `exec_bytes_with_stack(…, 1)`) ⇒ mảng 4 KiB làm tràn guard; server
/// `fs_qemu` cũng staging đúng 512 B/lượt (`CLIENT_STAGE_BYTES`). Hằng này **giữ 512**: nó là
/// trần **một message**, không phải trần buffer của client.
///
/// **`KT-442`** — [`Fs::read`]/[`Fs::write`] (và qua đó [`File::read`]/[`File::write`]) chia
/// buffer **lớn hơn** `MAX_IO` thành nhiều lô `MAX_IO` theo `off` tăng dần (server đã hỗ trợ
/// `off`, `fs.vidl` **không** đổi). Một lô vượt trần ⇒ [`FsError::Invalid`] (không cắt ngầm).
pub const MAX_IO: usize = 512;

/// **`KT-428`** — tệp đang mở, API mức `std::fs::File` trên **cùng** client `fs.vidl`.
///
/// `File` giữ con trỏ vị trí tuần tự ([`File::read`]/[`File::write`] tự dời `offset`), còn
/// [`File::read_at`]/[`File::write_at`] không đụng vị trí — đúng hình dạng `Read`/`Write`/`Seek`
/// của `std` mà `KT-364a` sẽ cần. Handle **mượn** [`Fs`] (`&mut`) nên chỉ một tệp mở tại một thời
/// điểm trong PoC; `std` thật sẽ dùng fd + bảng của kernel.
///
/// **`KT-442`** — bốn method I/O nhận **buffer lớn hơn [`MAX_IO`]**: client chia lô `MAX_IO` B
/// theo `off` tăng dần (server đã hỗ trợ `off`; `fs.vidl` không đổi). Quy ước lỗi giữa đường:
/// **`read`** giữ byte đã đọc (trả `Ok(n)` nếu `n > 0`), **`write`** trả `Err` ngay (byte của lô
/// trước đã ở server, không rollback) — xem [`Fs::read`]/[`Fs::write`].
pub struct File<'a, I: Ipc> {
    fs: &'a mut Fs<I>,
    fd: u32,
    offset: u64,
    closed: bool,
}

impl<'a, I: Ipc> File<'a, I> {
    /// fd do server cấp (`fs.vidl` ≥ 1).
    pub const fn fd(&self) -> u32 {
        self.fd
    }

    /// Vị trí tuần tự hiện tại (byte).
    pub const fn offset(&self) -> u64 {
        self.offset
    }

    /// Đọc tuần tự vào `buf`; trả số byte đọc được (`0` = hết tệp, **không** phải lỗi).
    ///
    /// **`KT-442`** — `buf` lớn hơn [`MAX_IO`] được chia lô trong [`Fs::read`]; lỗi giữa đường
    /// sau khi đã đọc > 0 byte ⇒ trả số byte đã đọc (quy ước `read`).
    pub fn read(&mut self, buf: &mut [u8]) -> Result<usize, FsError> {
        let read = self.read_at(self.offset, buf)?;
        self.offset = self.offset.saturating_add(read as u64);
        Ok(read)
    }

    /// Đọc tại `off`, **không** dời vị trí tuần tự. **`KT-442`** — chia lô qua [`Fs::read`].
    pub fn read_at(&mut self, off: u64, buf: &mut [u8]) -> Result<usize, FsError> {
        self.check_open()?;
        self.fs.read(self.fd, off, buf)
    }

    /// Ghi tuần tự; dời `offset` theo số byte server đã nhận.
    ///
    /// **`KT-442`** — `buf` lớn hơn [`MAX_IO`] được chia lô trong [`Fs::write`]; lỗi giữa đường
    /// ⇒ `Err` ngay, `offset` **không** dời (xem quy ước ở [`File`]).
    pub fn write(&mut self, buf: &[u8]) -> Result<usize, FsError> {
        let written = self.write_at(self.offset, buf)?;
        self.offset = self.offset.saturating_add(written as u64);
        Ok(written)
    }

    /// Ghi tại `off`, **không** dời vị trí tuần tự. **`KT-442`** — chia lô qua [`Fs::write`].
    pub fn write_at(&mut self, off: u64, buf: &[u8]) -> Result<usize, FsError> {
        self.check_open()?;
        self.fs.write(self.fd, off, buf)
    }

    /// Đặt lại vị trí tuần tự (không kiểm biên — `fs.vidl` không có `seek`, lần đọc quá cuối
    /// trả `ok(0)` nên đây là thao tác client thuần, không đốt IPC).
    pub fn seek(&mut self, off: u64) -> Result<u64, FsError> {
        self.check_open()?;
        self.offset = off;
        Ok(self.offset)
    }

    /// `stat(fd)` của `fs.vidl`.
    pub fn stat(&mut self) -> Result<Stat, FsError> {
        self.check_open()?;
        self.fs.stat(self.fd)
    }

    /// `sync(fd)` — đẩy dữ liệu xuống phương tiện.
    pub fn sync(&mut self) -> Result<(), FsError> {
        self.check_open()?;
        self.fs.sync(self.fd)
    }

    /// `close(fd)`; gọi lần hai ⇒ [`FsError::Closed`] (fail-closed, không gửi IPC).
    pub fn close(&mut self) -> Result<(), FsError> {
        self.check_open()?;
        self.fs.close(self.fd)?;
        self.closed = true;
        Ok(())
    }

    fn check_open(&self) -> Result<(), FsError> {
        if self.closed {
            Err(FsError::Closed)
        } else {
            Ok(())
        }
    }
}

/// **`KT-428`** — thư mục đang mở: lặp `readdir(index)` của `fs.vidl` **một nguồn** một chiều.
///
/// `next` tăng `index` sau mỗi tên; `END` (0 byte) ⇒ `None`. Bộ đệm tên do **người gọi** giữ
/// (không cấp phát), đúng quy ước buffer cap của `fs.vidl`.
pub struct Dir<'a, I: Ipc> {
    fs: &'a mut Fs<I>,
    fd: u32,
    index: u32,
    closed: bool,
}

impl<'a, I: Ipc> Dir<'a, I> {
    /// fd của thư mục.
    pub const fn fd(&self) -> u32 {
        self.fd
    }

    /// Chỉ số entry kế tiếp (`readdir` index).
    pub const fn index(&self) -> u32 {
        self.index
    }

    /// Tên entry kế tiếp trong `names`; `None` = hết (`status = END`).
    ///
    /// Trả **lát cắt của `names`** (không copy, không cấp phát). `names` phải ≥ 1 byte; tên dài
    /// hơn `names` ⇒ server fail-closed `InvalidArgument` (5) theo `fs.vidl`.
    pub fn next<'n>(&mut self, names: &'n mut [u8]) -> Result<Option<&'n [u8]>, FsError> {
        if self.closed {
            return Err(FsError::Closed);
        }
        let len = self.fs.readdir(self.fd, self.index, names)?;
        if len == 0 {
            return Ok(None);
        }
        self.index = self.index.saturating_add(1);
        Ok(Some(&names[..len]))
    }

    /// `close(fd)`; lần hai ⇒ [`FsError::Closed`].
    pub fn close(&mut self) -> Result<(), FsError> {
        if self.closed {
            return Err(FsError::Closed);
        }
        self.fs.close(self.fd)?;
        self.closed = true;
        Ok(())
    }
}

/// Kết quả `stat` (`fs.vidl`: `[size u64, ino u64]` + `kind` ở `value`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stat {
    /// Kích thước tệp (byte).
    pub size: u64,
    /// Số inode.
    pub ino: u64,
    /// `kind`: 0 tệp thường, 1 thư mục, 2 liên kết cứng (`fs.vidl`).
    pub kind: u32,
}

/// **Mock server `fs.vidl`** — dùng cho host test **và** ứng dụng PoC (chưa có `fssrv` IPC).
///
/// Mock **không** chép layout: nó nhận `MessageInfo` + MR, gọi `vifast_idl::fs::decode` để kiểm
/// **arity/phương thức** rồi trả reply do `encode_*_reply` của cùng stub sinh. Nhờ vậy hai bên
/// (client/mock) chia sẻ đúng một nguồn dây; lệch arity/cap ⇒ reply `ERR` + `InvalidArgument` (5).
///
/// Mô hình dữ liệu tối thiểu: **một** tệp `/u1b-demo.txt` trong bộ đệm tĩnh (không `alloc`).
pub mod mock {
    use super::*;

    /// Sức chứa tệp của mock (byte) — **`KT-442`** nâng `256 → 4096` để host test kiểm được
    /// buffer lớn hơn [`MAX_IO`] (tối thiểu 8 lô × 512 B = 4 KiB).
    pub const MAX_FILE: usize = 4096;
    /// Số byte đầu của `rename` (hai đường dẫn 24 B nối tiếp).
    pub const RENAME_BYTES: usize = PATH_MAX * 2;
    /// Số request `write` tối đa mock ghi lại `(off, len)` — đủ 8 lô của 4 KiB `KT-442`.
    const WRITE_TRACE: usize = 16;

    /// Server mock một tệp + một thư mục, không cấp phát.
    pub struct MockFs {
        name: [u8; PATH_MAX],
        name_len: usize,
        data: [u8; MAX_FILE],
        len: usize,
        fd_open: bool,
        calls: usize,
        errors: usize,
        /// Vết `(off, len)` của các request `write` — host test `KT-442` kiểm `off` tăng dần.
        trace: [(u64, u32); WRITE_TRACE],
        traced: usize,
    }

    impl Default for MockFs {
        fn default() -> Self {
            Self::new()
        }
    }

    impl MockFs {
        /// Tệp rỗng tên `/u1b-demo.txt` (đúng đường dẫn ứng dụng PoC dùng).
        pub const fn new() -> Self {
            let mut name = [0u8; PATH_MAX];
            let source = b"/u1b-demo.txt";
            let mut index = 0;
            while index < source.len() {
                name[index] = source[index];
                index += 1;
            }
            Self {
                name,
                name_len: source.len(),
                data: [0; MAX_FILE],
                len: 0,
                fd_open: false,
                calls: 0,
                errors: 0,
                trace: [(0, 0); WRITE_TRACE],
                traced: 0,
            }
        }

        /// Số request đã phục vụ (số đo thật, test so).
        pub const fn calls(&self) -> usize {
            self.calls
        }

        /// Số request bị từ chối (decode/cap sai).
        pub const fn errors(&self) -> usize {
            self.errors
        }

        /// Vết `(off, len)` của các request `write` đã nhận (tối đa [`WRITE_TRACE`] lượt) —
        /// host test `KT-442` dùng để kiểm `off` tăng dần của buffer lớn.
        pub fn write_trace(&self) -> &[(u64, u32)] {
            &self.trace[..self.traced]
        }

        /// Nội dung tệp hiện tại.
        pub fn contents(&self) -> &[u8] {
            &self.data[..self.len]
        }

        fn matches(&self, path: &[u8]) -> bool {
            path.len() == self.name_len && path == &self.name[..self.name_len]
        }

        /// Một request → một reply word (`status | value<<8`).
        fn handle(&mut self, label: u32, length: u8, mr: &[u64; 4], cap: Option<&mut [u8]>) -> u32 {
            self.calls += 1;
            let Some(request) = wire::decode(label, length, mr) else {
                self.errors += 1;
                return ERR | (5 << 8);
            };
            match request {
                wire::Request::Open { path, len } => {
                    let Ok(len) = usize::try_from(len) else {
                        return ERR | (5 << 8);
                    };
                    if !self.matches(&path[..len.min(PATH_MAX)]) {
                        return ERR | (8 << 8); // SlotEmpty: chưa có tệp khác
                    }
                    self.fd_open = true;
                    OK | (1 << 8)
                }
                wire::Request::Read { fd, off, len } => {
                    let Some(buffer) = cap else {
                        return ERR | (5 << 8);
                    };
                    if fd != 1 || !self.fd_open {
                        return ERR | (1 << 8);
                    }
                    let Some(off) = usize::try_from(off).ok() else {
                        return ERR | (5 << 8);
                    };
                    if off > self.len {
                        return ERR | (5 << 8);
                    }
                    let take = (self.len - off).min(len as usize).min(buffer.len());
                    buffer[..take].copy_from_slice(&self.data[off..off + take]);
                    if take == 0 && off >= self.len {
                        END
                    } else {
                        OK | ((take as u32) << 8)
                    }
                }
                wire::Request::Write { fd, off, len } => {
                    // **`KT-442`** — ghi lại `off`/`len` **trước** mọi kiểm khác: test lớn đối
                    // chiếu đúng vết request mà client đã gửi.
                    if self.traced < WRITE_TRACE {
                        self.trace[self.traced] = (off, len);
                        self.traced += 1;
                    }
                    let Some(buffer) = cap else {
                        return ERR | (5 << 8);
                    };
                    if fd != 1 || !self.fd_open {
                        return ERR | (1 << 8);
                    }
                    let Some(off) = usize::try_from(off).ok() else {
                        return ERR | (5 << 8);
                    };
                    let take = (len as usize)
                        .min(buffer.len())
                        .min(MAX_FILE - off.min(MAX_FILE));
                    if off + take > MAX_FILE {
                        return ERR | (9 << 8);
                    }
                    self.data[off..off + take].copy_from_slice(&buffer[..take]);
                    self.len = self.len.max(off + take);
                    OK | ((take as u32) << 8)
                }
                wire::Request::Close { fd } => {
                    if fd != 1 {
                        return ERR | (1 << 8);
                    }
                    self.fd_open = false;
                    OK
                }
                wire::Request::Stat { fd } => {
                    let Some(info) = cap else {
                        return ERR | (5 << 8);
                    };
                    if fd != 1 {
                        return ERR | (1 << 8);
                    }
                    if info.len() < 16 {
                        return ERR | (5 << 8);
                    }
                    info[..8].copy_from_slice(&(self.len as u64).to_le_bytes());
                    info[8..16].copy_from_slice(&7u64.to_le_bytes());
                    OK // kind = 0 (tệp thường)
                }
                wire::Request::Readdir { fd, index } => {
                    let Some(names) = cap else {
                        return ERR | (5 << 8);
                    };
                    if fd != 1 {
                        return ERR | (1 << 8);
                    }
                    if index != 0 {
                        return END;
                    }
                    names[..self.name_len].copy_from_slice(&self.name[..self.name_len]);
                    OK | ((self.name_len as u32) << 8)
                }
                wire::Request::Mkdir { .. } | wire::Request::Unlink { .. } => OK,
                wire::Request::Rename {
                    off1,
                    len1,
                    off2,
                    len2,
                } => {
                    let Some(paths) = cap else {
                        return ERR | (5 << 8);
                    };
                    let (a, b) = (off1 as usize, off2 as usize);
                    let (la, lb) = (len1 as usize, len2 as usize);
                    if a + la > paths.len() || b + lb > paths.len() {
                        return ERR | (5 << 8);
                    }
                    if !self.matches(&paths[a..a + la]) || lb == 0 {
                        return ERR | (8 << 8);
                    }
                    // Đổi tên: copy tên mới vào `name` (≤ PATH_MAX).
                    let take = lb.min(PATH_MAX);
                    self.name = [0; PATH_MAX];
                    self.name[..take].copy_from_slice(&paths[b..b + take]);
                    self.name_len = take;
                    OK
                }
                wire::Request::Sync { fd } => {
                    if fd != 1 {
                        return ERR | (1 << 8);
                    }
                    OK
                }
                // **`KT-843`** — method append-only id 10 (trả `u64` trực tiếp, không status|value);
                // mock này không gọi generation ⇒ 0 (client `u1b-std` không dùng watcher).
                wire::Request::Generation => 0,
            }
        }
    }

    impl Ipc for MockFs {
        fn call(
            &mut self,
            _target: u64,
            info: u64,
            mr: [u64; 4],
            cap: Option<BufferCap<'_>>,
        ) -> Result<IpcReply, FsError> {
            let label = info_label(info);
            let length = info_length(info);
            let caps = info_caps(info);
            let method = label & !wire::REPLY_BIT;
            let want_caps = wire::cap_count(method).ok_or(FsError::BadReply)?;
            if caps != want_caps {
                self.errors += 1;
                return Err(FsError::BadReply);
            }
            let buffer = cap.map(|cap| cap.bytes);
            let reply = self.handle(label, length, &mr, buffer);
            Ok(IpcReply {
                info: wire::encode_info(method | wire::REPLY_BIT, 0, 1),
                mr: [u64::from(reply), 0, 0, 0],
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client() -> Fs<mock::MockFs> {
        Fs::new(mock::MockFs::new(), 7, 21)
    }

    #[test]
    fn open_tra_fd_va_ghi_doc_lai_dung_byte() {
        let mut fs = client();
        let fd = fs.open(b"/u1b-demo.txt").expect("open");
        assert_eq!(fd, 1);
        let written = fs.write(fd, 0, b"hello u1b").expect("write");
        assert_eq!(written, 9);
        fs.sync(fd).expect("sync");
        fs.close(fd).expect("close");
        let fd = fs.open(b"/u1b-demo.txt").expect("open lai");
        let mut buffer = [0u8; 32];
        let read = fs.read(fd, 0, &mut buffer).expect("read");
        assert_eq!(read, 9);
        assert_eq!(&buffer[..read], b"hello u1b");
        assert_eq!(fs.ipc().calls(), 6);
        assert_eq!(fs.ipc().errors(), 0);
    }

    #[test]
    fn stat_tra_size_ino_kind_qua_buffer_cap() {
        let mut fs = client();
        let fd = fs.open(b"/u1b-demo.txt").expect("open");
        fs.write(fd, 0, b"abc").expect("write");
        let stat = fs.stat(fd).expect("stat");
        assert_eq!(stat.size, 3);
        assert_eq!(stat.ino, 7);
        assert_eq!(stat.kind, 0);
    }

    #[test]
    fn duong_dan_sai_bi_tu_choi_truoc_khi_gui() {
        let mut fs = client();
        assert_eq!(fs.open(b""), Err(FsError::BadPath));
        assert_eq!(fs.open(&[b'a'; PATH_MAX + 1]), Err(FsError::BadPath));
        assert_eq!(fs.ipc().calls(), 0, "không đốt IPC cho đường dẫn sai");
    }

    #[test]
    fn tep_khong_ton_tai_tra_loi_abi_slot_empty() {
        let mut fs = client();
        assert_eq!(fs.open(b"/khong-co.txt"), Err(FsError::Abi(8)));
        assert_eq!(fs.ipc().errors(), 0);
    }

    #[test]
    fn read_het_tep_tra_end_thanh_khong_byte() {
        let mut fs = client();
        let fd = fs.open(b"/u1b-demo.txt").expect("open");
        fs.write(fd, 0, b"xyz").expect("write");
        let mut buffer = [0u8; 8];
        assert_eq!(fs.read(fd, 3, &mut buffer), Ok(0));
        assert_eq!(fs.read(fd, 99, &mut buffer), Err(FsError::Abi(5)));
    }

    #[test]
    fn reply_sai_label_bi_tu_choi_fail_closed() {
        /// IPC giả trả reply sai label (dùng reply word cũ) — client **không** được nhận.
        struct BadIpc;
        impl Ipc for BadIpc {
            fn call(
                &mut self,
                _target: u64,
                info: u64,
                _mr: [u64; 4],
                _cap: Option<BufferCap<'_>>,
            ) -> Result<IpcReply, FsError> {
                let label = info_label(info);
                // Trả reply mang label của **method khác** (METHOD_SYNC thay vì METHOD_OPEN).
                Ok(IpcReply {
                    info: wire::encode_info(wire::METHOD_SYNC | wire::REPLY_BIT, 0, 1),
                    mr: [u64::from(label), 0, 0, 0],
                })
            }
        }
        let mut fs = Fs::new(BadIpc, 7, 21);
        assert_eq!(fs.open(b"/u1b-demo.txt"), Err(FsError::BadReply));
    }

    #[test]
    fn so_cap_sai_bi_tu_choi_o_client() {
        /// IPC đếm số lần `call`; client phải từ chối trước khi gửi khi số cap lệch.
        #[derive(Default)]
        struct CountingIpc {
            calls: usize,
        }
        impl Ipc for CountingIpc {
            fn call(
                &mut self,
                _target: u64,
                _info: u64,
                _mr: [u64; 4],
                _cap: Option<BufferCap<'_>>,
            ) -> Result<IpcReply, FsError> {
                self.calls += 1;
                Err(FsError::BadReply)
            }
        }
        let mut fs = Fs::new(CountingIpc::default(), 7, 21);
        // `write` cần cap; endpoint/buffer = 0 vẫn encode đủ cap (21) ⇒ đi qua client, mock từ chối.
        assert_eq!(fs.write(1, 0, b"x"), Err(FsError::BadReply));
        assert_eq!(fs.ipc().calls, 1);
    }

    #[test]
    fn readdir_va_rename_dung_bo_cuc_buffer() {
        let mut fs = client();
        let fd = fs.open(b"/u1b-demo.txt").expect("open");
        let mut names = [0u8; 32];
        let n = fs.readdir(fd, 0, &mut names).expect("readdir");
        assert_eq!(&names[..n], b"/u1b-demo.txt");
        assert_eq!(fs.readdir(fd, 1, &mut names), Ok(0), "index 1 ⇒ END");
        let mut scratch = [0u8; mock::RENAME_BYTES];
        fs.rename(&mut scratch, b"/u1b-demo.txt", b"/u1b-moi.txt")
            .expect("rename");
        assert_eq!(fs.open(b"/u1b-moi.txt"), Ok(1));
    }

    #[test]
    fn mock_tu_choi_arity_sai_va_dem_loi() {
        // Gọi mock bằng tay với `length` sai (không qua stub encode).
        let mut mock = mock::MockFs::new();
        let info = wire::encode_info(wire::METHOD_OPEN, 0, 2); // `open` cần 4 MR
        let reply = mock.call(7, info, [0; 4], None).expect("mock tra reply");
        let (method, value) = wire::decode_reply(
            vifast_user_abi::info_label(reply.info),
            vifast_user_abi::info_length(reply.info),
            &reply.mr,
        )
        .expect("reply hop le");
        assert_eq!(method, wire::METHOD_OPEN);
        assert_eq!(value & 0xFF, u64::from(ERR));
        assert_eq!(value >> 8, 5, "InvalidArgument");
        assert_eq!(mock.errors(), 1);
    }

    // ------------------------------------------------------------------ `KT-428`: `File`/`Dir`
    // Ba ca dưới đây chạy **cùng** stub dây `vifast_idl::fs` mà server thật (`fssrv`) dùng —
    // chứng minh API mức `std` không mở đường dây thứ hai.

    #[test]
    fn file_api_ghi_doc_tuan_tu_va_offset_chay_dung() {
        let mut fs = client();
        {
            let mut file = fs.file(b"/u1b-demo.txt").expect("mo tep");
            assert_eq!(file.fd(), 1);
            assert_eq!(file.offset(), 0);
            assert_eq!(file.write(b"abcd"), Ok(4));
            assert_eq!(file.offset(), 4, "write dời vị trí tuần tự");
            assert_eq!(file.seek(0), Ok(0));
            let mut buffer = [0u8; 8];
            assert_eq!(file.read(&mut buffer), Ok(4));
            assert_eq!(&buffer[..4], b"abcd");
            assert_eq!(file.offset(), 4, "read dời vị trí tuần tự");
            assert_eq!(file.stat().expect("stat").size, 4);
            file.sync().expect("sync");
            file.close().expect("close");
            // Handle đã đóng: **không** gửi thêm IPC nào, fail-closed có tên.
            assert_eq!(file.close(), Err(FsError::Closed));
            assert_eq!(file.read(&mut buffer), Err(FsError::Closed));
            assert_eq!(file.seek(2), Err(FsError::Closed));
        }
        // `File` nhả `&mut Fs` sau scope ⇒ dùng lại client được, số request đúng bằng 5.
        assert_eq!(fs.ipc().calls(), 6);
        assert_eq!(fs.ipc().errors(), 0);
    }

    #[test]
    fn file_api_doc_het_tep_va_read_at_loi_giu_ma_abi() {
        let mut fs = client();
        let mut file = fs.file(b"/u1b-demo.txt").expect("mo tep");
        assert_eq!(file.write(b"xyz"), Ok(3));
        assert_eq!(file.seek(3), Ok(3));
        let mut buffer = [0u8; 4];
        assert_eq!(file.read(&mut buffer), Ok(0), "hết tệp ⇒ 0 byte, không lỗi");
        assert_eq!(file.offset(), 3, "0 byte không dời vị trí");
        // `off` vượt cuối: server (mock) trả `InvalidArgument`; `read_at` **không** dời vị trí.
        assert_eq!(file.read_at(99, &mut buffer), Err(FsError::Abi(5)));
        assert_eq!(file.offset(), 3);
    }

    #[test]
    fn dir_api_lap_ten_den_end_va_dong_lai_fail_closed() {
        let mut fs = client();
        let mut dir = fs.dir(b"/u1b-demo.txt").expect("mo thu muc");
        assert_eq!(dir.fd(), 1);
        let mut names = [0u8; 32];
        assert_eq!(
            dir.next(&mut names).expect("entry dau"),
            Some(&b"/u1b-demo.txt"[..])
        );
        assert_eq!(dir.index(), 1);
        assert_eq!(dir.next(&mut names).expect("het entry"), None, "END");
        assert_eq!(dir.next(&mut names).expect("van het"), None);
        dir.close().expect("close");
        assert_eq!(dir.next(&mut names), Err(FsError::Closed));
    }

    #[test]
    fn write_file_mot_luot_ghi_tron_va_khong_bo_fd() {
        let mut fs = client();
        assert_eq!(fs.write_file(b"/u1b-demo.txt", b"mot luot"), Ok(8));
        // Mở lại được ngay (fd của server đã đóng):
        let mut file = fs.file(b"/u1b-demo.txt").expect("mo lai");
        let mut buffer = [0u8; 16];
        assert_eq!(file.read(&mut buffer), Ok(8));
        assert_eq!(&buffer[..8], b"mot luot");
        file.close().expect("close");
    }

    // ------------------------------------------- `KT-442`: buffer lớn — chia lô `MAX_IO` B

    /// Dữ liệu mẫu `8 × MAX_IO` byte (4 KiB) — mọi vị trí một giá trị khác nhau.
    fn mau_lon() -> [u8; 8 * MAX_IO] {
        let mut data = [0u8; 8 * MAX_IO];
        for (index, byte) in data.iter_mut().enumerate() {
            *byte = ((index * 7 + 3) & 0xFF) as u8;
        }
        data
    }

    /// `KT-442` — ghi 4 KiB: client gửi **đúng 8** message `write`, `off` 0/512/…/3584,
    /// nội dung trên dây khớp **từng byte** (mock đếm message + ghi vết `off`/`len`).
    #[test]
    fn file_ghi_4096_thanh_8_lo_off_tang_dan() {
        let mut fs = client();
        let data = mau_lon();
        {
            let mut file = fs.file(b"/u1b-demo.txt").expect("mo tep");
            assert_eq!(file.write(&data), Ok(data.len()), "ghi trọn 4096 B");
            assert_eq!(
                file.offset(),
                data.len() as u64,
                "offset dời theo tổng byte"
            );
            file.close().expect("close");
        }
        let trace = fs.ipc().write_trace();
        assert_eq!(trace.len(), 8, "4096 B ⇒ đúng 8 message write (không thừa)");
        for (index, (off, len)) in trace.iter().enumerate() {
            assert_eq!(*off, (index * MAX_IO) as u64, "off lô {index}");
            assert_eq!(*len, MAX_IO as u32, "lô {index} đầy 512 B");
        }
        assert_eq!(
            fs.ipc().contents(),
            &data[..],
            "byte trên dây khớp dữ liệu ghi"
        );
        // open + 8 write + close = 10 request.
        assert_eq!(
            fs.ipc().calls(),
            10,
            "đúng 10 message, không lặp/không thừa"
        );
    }

    /// `KT-442` — đọc 4 KiB: **8** message `read`, nội dung khớp từng byte.
    #[test]
    fn file_doc_4096_thanh_8_lo_noi_dung_khop() {
        let mut fs = client();
        let data = mau_lon();
        assert_eq!(fs.write_file(b"/u1b-demo.txt", &data), Ok(data.len()));
        let calls_before = fs.ipc().calls();
        let mut buffer = [0u8; 8 * MAX_IO];
        {
            let mut file = fs.file(b"/u1b-demo.txt").expect("mo lai");
            assert_eq!(file.read(&mut buffer), Ok(data.len()), "đọc trọn 4096 B");
            assert_eq!(file.offset(), data.len() as u64);
            file.close().expect("close");
        }
        assert_eq!(&buffer[..], &data[..], "byte đọc về khớp từng byte");
        // open + 8 read + close = 10 request cho riêng lượt đọc 4 KiB.
        assert_eq!(fs.ipc().calls() - calls_before, 10);
    }

    /// `KT-442` — lô cuối **ngắn** dừng ở EOF (không gửi lô thừa), buffer rỗng ⇒ 0 message.
    #[test]
    fn lo_cuoi_ngan_dung_o_eof_va_rong_khong_gui() {
        let mut fs = client();
        let data = mau_lon();
        let ngan = &data[..MAX_IO + 100]; // 612 B: lô 1 đầy 512, lô 2 ngắn 100
        {
            let mut file = fs.file(b"/u1b-demo.txt").expect("mo tep");
            assert_eq!(file.write(ngan), Ok(ngan.len()));
            file.close().expect("close");
        }
        let want: &[(u64, u32)] = &[(0, MAX_IO as u32), (MAX_IO as u64, 100)];
        assert_eq!(fs.ipc().write_trace(), want, "lô cuối ngắn đúng 100 B");
        let calls_before = fs.ipc().calls();
        let mut buffer = [0u8; 8 * MAX_IO];
        {
            let mut file = fs.file(b"/u1b-demo.txt").expect("mo lai");
            assert_eq!(
                file.read(&mut buffer),
                Ok(ngan.len()),
                "lô 2 ngắn ⇒ dừng, không đọc lô 3"
            );
            assert_eq!(&buffer[..ngan.len()], ngan);
            assert_eq!(
                file.read(&mut buffer[..1]),
                Ok(0),
                "đọc ở EOF ⇒ 0, không lỗi"
            );
            let mut rong: [u8; 0] = [];
            assert_eq!(file.read(&mut rong), Ok(0), "buffer rỗng ⇒ 0 message");
            assert_eq!(file.write(&rong), Ok(0), "buffer rỗng ⇒ 0 message");
            file.close().expect("close");
        }
        // open + 2 read (lô 1 đầy, lô 2 ngắn) + 1 read EOF + close = 5; hai lượt rỗng không đốt IPC.
        assert_eq!(fs.ipc().calls() - calls_before, 5);
    }

    /// IPC giả chuyển tiếp [`mock::MockFs`] nhưng message `read`/`write` thứ `fail_at` trả lỗi
    /// ABI **giữa đường** — kiểm quy ước lỗi của `KT-442` (không có lô nào “xanh giả”).
    struct FailNth {
        inner: mock::MockFs,
        method: u32,
        fail_at: usize,
        seen: usize,
    }

    impl FailNth {
        fn new(method: u32, fail_at: usize) -> Self {
            Self {
                inner: mock::MockFs::new(),
                method,
                fail_at,
                seen: 0,
            }
        }
    }

    impl Ipc for FailNth {
        fn call(
            &mut self,
            target: u64,
            info: u64,
            mr: [u64; 4],
            cap: Option<BufferCap<'_>>,
        ) -> Result<IpcReply, FsError> {
            if vifast_user_abi::info_label(info) == self.method {
                self.seen += 1;
                if self.seen == self.fail_at {
                    return Err(FsError::Abi(5));
                }
            }
            self.inner.call(target, info, mr, cap)
        }
    }

    /// `KT-442` — **`read`** lỗi giữa đường: trả số byte đã đọc (`Ok(512)`), không mất lô 1, không
    /// ghi bừa các lô sau.
    #[test]
    fn read_loi_giua_duong_giu_byte_da_doc() {
        let mut fs = Fs::new(FailNth::new(wire::METHOD_READ, 2), 7, 21);
        let data = mau_lon();
        assert_eq!(fs.write_file(b"/u1b-demo.txt", &data), Ok(data.len()));
        let mut buffer = [0u8; 8 * MAX_IO];
        {
            let mut file = fs.file(b"/u1b-demo.txt").expect("mo tep");
            assert_eq!(
                file.read(&mut buffer),
                Ok(MAX_IO),
                "lô 2 lỗi ⇒ trả byte lô 1, không mất dữ liệu đã đọc"
            );
            assert_eq!(&buffer[..MAX_IO], &data[..MAX_IO]);
            assert!(
                buffer[MAX_IO..].iter().all(|byte| *byte == 0),
                "các lô sau lỗi không bị ghi bừa"
            );
            assert_eq!(file.offset(), MAX_IO as u64, "offset chỉ dời phần đã đọc");
            file.close().expect("close");
        }
    }

    /// `KT-442` — **`write`** lỗi giữa đường: trả `Err` **ngay** (không `Ok` một phần), byte lô 1
    /// đã ở server (không rollback) — quy ước ghi rõ trong tài liệu [`File`].
    #[test]
    fn write_loi_giua_duong_tra_err_ngay_khong_ok() {
        let mut fs = Fs::new(FailNth::new(wire::METHOD_WRITE, 2), 7, 21);
        let data = mau_lon();
        {
            let mut file = fs.file(b"/u1b-demo.txt").expect("mo tep");
            assert_eq!(
                file.write(&data),
                Err(FsError::Abi(5)),
                "lô 2 lỗi ⇒ Err ngay (không Ok byte đã ghi)"
            );
            assert_eq!(file.offset(), 0, "write lỗi không dời vị trí");
            file.close().expect("close");
        }
        assert_eq!(
            fs.ipc().inner.contents().len(),
            MAX_IO,
            "lô 1 đã ở server (không rollback)"
        );
        assert_eq!(
            fs.ipc().inner.write_trace().len(),
            1,
            "lô lỗi không tới server"
        );
    }

    /// `KT-442` — **`NOFS`** (`status = 3`, dịch vụ chưa sẵn sàng) trên đường **ghi** buffer lớn:
    /// trả [`FsError::NoService`] **có tên** ngay, không giả vờ thành công (không lô nào “xanh”).
    #[test]
    fn write_khi_nofs_tra_no_service_co_ten() {
        /// IPC giả trả **đúng** `status = NOFS` với **cùng** method của request (read/write).
        struct NoFs;
        impl Ipc for NoFs {
            fn call(
                &mut self,
                _target: u64,
                info: u64,
                _mr: [u64; 4],
                _cap: Option<BufferCap<'_>>,
            ) -> Result<IpcReply, FsError> {
                let method = vifast_user_abi::info_label(info) & !wire::REPLY_BIT;
                Ok(IpcReply {
                    info: wire::encode_info(method | wire::REPLY_BIT, 0, 1),
                    mr: [u64::from(NOFS), 0, 0, 0],
                })
            }
        }
        let mut fs = Fs::new(NoFs, 7, 21);
        let mut buffer = [0u8; 8 * MAX_IO];
        assert_eq!(
            fs.write(1, 0, &buffer),
            Err(FsError::NoService),
            "ghi khi FS chưa sẵn sàng ⇒ NoService có tên"
        );
        assert_eq!(
            fs.read(1, 0, &mut buffer),
            Err(FsError::NoService),
            "đọc khi FS chưa sẵn sàng ⇒ NoService có tên"
        );
    }

    #[test]
    fn nofs_that_duoc_anh_xa_thanh_no_service_khong_doan() {
        /// IPC giả trả **đúng** `status = NOFS` (3) của `fs.vidl` — không phải lỗi khác.
        struct NoFs;
        impl Ipc for NoFs {
            fn call(
                &mut self,
                _target: u64,
                _info: u64,
                _mr: [u64; 4],
                _cap: Option<BufferCap<'_>>,
            ) -> Result<IpcReply, FsError> {
                Ok(IpcReply {
                    info: wire::encode_info(wire::METHOD_OPEN | wire::REPLY_BIT, 0, 1),
                    mr: [u64::from(NOFS), 0, 0, 0],
                })
            }
        }
        let mut fs = Fs::new(NoFs, 7, 21);
        assert_eq!(fs.open(b"/x"), Err(FsError::NoService));
        assert_eq!(fs.file(b"/x").err(), Some(FsError::NoService));
        assert_eq!(fs.dir(b"/x").err(), Some(FsError::NoService));
    }

    // ------------------------------------------------- `KT-438`: ngân sách chờ + số đo IPC

    #[test]
    fn het_ngan_sach_cho_reply_tra_timed_out_co_ten() {
        let mut receives = 0u32;
        let mut yields = 0u32;
        let mut turns = 0u32;
        let result = wait_bounded_reply(
            || {
                receives += 1;
                [u64::from(NB_RECV_BUSY), 0, 0, 0, 0, 0, 0]
            },
            || yields += 1,
            3,
            &mut turns,
        );
        // `TimedOut` **có tên** (không phải `NoService` của "server vắng") — fail-closed.
        assert_eq!(result, Err(FsError::TimedOut));
        assert_eq!(receives, 3, "đúng ngân sách 3 vòng Busy");
        assert_eq!(yields, 2, "vòng cuối cùng cạn ngân sách ⇒ không Yield thêm");
        assert_eq!(turns, 3, "cạn ngân sách **vẫn** giữ số vòng đã chờ");
    }

    #[test]
    fn reply_co_san_khong_yield_va_dem_turns_0() {
        let mut yields = 0u32;
        let mut turns = 0u32;
        let reply = wait_bounded_reply(
            || [0, 0, 0xABC, 1, 2, 3, 4],
            || yields += 1,
            REPLY_BUDGET,
            &mut turns,
        )
        .expect("reply co san");
        assert_eq!(turns, 0);
        assert_eq!(yields, 0);
        assert_eq!(reply[2], 0xABC);
        assert_eq!(reply[3..], [1, 2, 3, 4]);
    }

    #[test]
    fn busy_roi_moi_co_reply_dem_dung_turns() {
        let mut received = 0u32;
        let mut yields = 0u32;
        let mut turns = 0u32;
        let reply = wait_bounded_reply(
            || {
                received += 1;
                if received < 3 {
                    [u64::from(NB_RECV_BUSY), 0, 0, 0, 0, 0, 0]
                } else {
                    [0, 0, 0xDEF, 0, 0, 0, 0]
                }
            },
            || yields += 1,
            REPLY_BUDGET,
            &mut turns,
        )
        .expect("reply sau 2 Busy");
        assert_eq!(turns, 2);
        assert_eq!(yields, 2);
        assert_eq!(reply[2], 0xDEF);
    }

    #[test]
    fn loi_khac_busy_giu_ma_abi_khong_doan() {
        let mut turns = 0u32;
        let result = wait_bounded_reply(|| [5, 0, 0, 0, 0, 0, 0], || {}, 8, &mut turns);
        assert_eq!(result, Err(FsError::Abi(5)));
        assert_eq!(turns, 0);
    }

    #[test]
    fn stats_mac_dinh_rong_va_trung_binh_turns_dung() {
        let fs = client();
        assert_eq!(fs.stats(), IpcStats::ZERO);
        assert_eq!(IpcStats::ZERO.avg_turns_x100(), 0);
        assert_eq!(IpcStats { calls: 6, turns: 7 }.avg_turns_x100(), 116);
        // Tên lỗi ổn định cho log bằng chứng (không phụ thuộc `Debug` của Rust).
        assert_eq!(FsError::TimedOut.name(), "TimedOut");
        assert_eq!(FsError::BadState.name(), "BadState");
        assert_eq!(FsError::Abi(15).name(), "Abi");
        assert_eq!(FsError::Abi(15).abi(), 15);
    }

    // ------------------------------------------- `KT-445`: 64 KiB theo lô — đúng 128 message

    /// Byte thứ `offset` của lô `chunk` — **cùng** mẫu tất định mà `bin/bench_fs.rs` dùng trên
    /// QEMU (một công thức, hai phép kiểm: host + ảnh thật).
    fn test_pattern(chunk: usize, offset: usize) -> u8 {
        ((chunk * 7 + offset * 13 + 3) & 0xFF) as u8
    }

    /// IPC **đếm** message của buffer lớn: `write`/`read` trả `OK | 512<<8` và kiểm `off` tăng dần
    /// theo lô + byte trên dây khớp mẫu. Không `window` (host test) ⇒ server giả ghi thẳng vào
    /// [`BufferCap::bytes`] — cùng đường `MockFs` dùng.
    #[derive(Default)]
    struct ChunkIpc {
        calls: u32,
        writes: usize,
        reads: usize,
        bad_len: usize,
        bad_off: usize,
        bad_bytes: usize,
    }

    impl ChunkIpc {
        fn reply(&self, method: u32, value: u32) -> IpcReply {
            IpcReply {
                info: wire::encode_info(method | wire::REPLY_BIT, 0, 1),
                mr: [u64::from(value), 0, 0, 0],
            }
        }
    }

    impl Ipc for ChunkIpc {
        fn call(
            &mut self,
            _target: u64,
            info: u64,
            mr: [u64; 4],
            cap: Option<BufferCap<'_>>,
        ) -> Result<IpcReply, FsError> {
            self.calls = self.calls.saturating_add(1);
            let method = info_label(info) & !wire::REPLY_BIT;
            let Some(cap) = cap else {
                return Ok(self.reply(method, ERR | (5 << 8)));
            };
            match method {
                wire::METHOD_WRITE => {
                    let index = self.writes;
                    if mr[2] != MAX_IO as u64 || cap.bytes.len() != MAX_IO {
                        self.bad_len += 1;
                    }
                    if mr[1] != (index * MAX_IO) as u64 {
                        self.bad_off += 1;
                    }
                    for (offset, byte) in cap.bytes.iter().enumerate() {
                        if *byte != test_pattern(index, offset) {
                            self.bad_bytes += 1;
                            break;
                        }
                    }
                    self.writes += 1;
                    Ok(self.reply(method, OK | ((MAX_IO as u32) << 8)))
                }
                wire::METHOD_READ => {
                    let index = self.reads;
                    if mr[2] != MAX_IO as u64 || cap.bytes.len() != MAX_IO {
                        self.bad_len += 1;
                    }
                    if mr[1] != (index * MAX_IO) as u64 {
                        self.bad_off += 1;
                    }
                    for (offset, byte) in cap.bytes.iter_mut().enumerate() {
                        *byte = test_pattern(index, offset);
                    }
                    self.reads += 1;
                    Ok(self.reply(method, OK | ((MAX_IO as u32) << 8)))
                }
                wire::METHOD_OPEN => Ok(self.reply(method, OK | (1 << 8))),
                wire::METHOD_CLOSE | wire::METHOD_SYNC => Ok(self.reply(method, OK)),
                _ => Ok(self.reply(method, ERR | (5 << 8))),
            }
        }
    }

    /// **`KT-445`** — ghi **64 KiB** qua client thật phát **đúng 128** message `write` 512 B,
    /// `off` = 0/512/…/65024, nội dung trên dây khớp **từng byte** (số đếm từ chính `Ipc::call`,
    /// không suy từ hằng của bench).
    #[test]
    fn ghi_64_kib_thanh_128_message_512_b() {
        let mut fs = Fs::new(ChunkIpc::default(), 7, 21);
        let mut data = [0u8; 64 * 1024];
        for (index, byte) in data.iter_mut().enumerate() {
            *byte = test_pattern(index / MAX_IO, index % MAX_IO);
        }
        assert_eq!(fs.write(1, 0, &data), Ok(64 * 1024), "ghi trọn 64 KiB");
        let ipc = fs.ipc();
        assert_eq!(ipc.writes, 128, "64 KiB ⇒ đúng 128 message write");
        assert_eq!(ipc.calls, 128, "không có message thừa");
        assert_eq!(ipc.bad_len, 0, "mỗi lô đúng 512 B");
        assert_eq!(ipc.bad_off, 0, "off tăng dần theo lô");
        assert_eq!(ipc.bad_bytes, 0, "byte trên dây khớp mẫu");
    }

    /// **`KT-445`** — đọc **64 KiB** phát **đúng 128** message `read` 512 B và nhận về khớp
    /// **từng byte** (cùng mẫu của [`ghi_64_kib_thanh_128_message_512_b`]).
    #[test]
    fn doc_64_kib_thanh_128_message_512_b_khop_tung_byte() {
        let mut fs = Fs::new(ChunkIpc::default(), 7, 21);
        let mut buffer = [0u8; 64 * 1024];
        assert_eq!(fs.read(1, 0, &mut buffer), Ok(64 * 1024), "đọc trọn 64 KiB");
        {
            let ipc = fs.ipc();
            assert_eq!(ipc.reads, 128, "64 KiB ⇒ đúng 128 message read");
            assert_eq!(ipc.calls, 128, "không có message thừa");
            assert_eq!(ipc.bad_len, 0, "mỗi lô đúng 512 B");
            assert_eq!(ipc.bad_off, 0, "off tăng dần theo lô");
        }
        for (index, byte) in buffer.iter().enumerate() {
            assert_eq!(
                *byte,
                test_pattern(index / MAX_IO, index % MAX_IO),
                "byte {index} lệch"
            );
        }
    }
}
