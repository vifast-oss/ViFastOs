// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`thread`** — PAL luồng/đồng bộ của U-mode trên **`WaitAddr`** (9) / **`WakeAddr`** (10) +
//! invocation `Tcb.*`:
//!
//! | Thành phần | Dây | Dùng ở đâu |
//! |---|---|---|
//! | [`KernelFutex`] | syscall 9/10/8 | `Mutex` (ảnh thật), `join` |
//! | [`Mutex`] | `WaitAddr`/`WakeAddr` trên `&self` | 2 worker của ứng dụng PoC + host test |
//! | [`KernelThreads`] | `Tcb.Configure` (0) + `Tcb.Resume` (12) qua `Call` | spawn/join thật (fail-closed trên ảnh hôm nay) |
//! | [`Coop`] | **không syscall** — cùng `Mutex`/`Futex` | 2 task của PoC trên **một** TCB |
//!
//! # `WaitAddr` của kernel hôm nay — nói thẳng (không giấu)
//!
//! `core_sync.rs::wait_addr_steps` so `expected` với **bản ghi từ** `Machine::addr_words`, **không**
//! so bộ nhớ user (mô hình KT-28). Bản ghi đó chỉ được đặt bởi test/kernel (`set_addr_word`), nên
//! với U-mode thật nó luôn là `0`; `expected != 0` ⇒ `InvalidArgument` (5). Vì vậy:
//!
//! * [`Mutex`] giữ state `0` = tự do, `1` = đang giữ, và chỉ park với `expected = 0` — khớp bản
//!   ghi kernel;
//! * **lost wake** là khả năng thật (unlock xảy ra giữa `try_acquire` và `wait` ⇒ waiter ngủ mãi
//!   vì kernel không có timeout và không đọc bộ nhớ). [`Mutex::acquire`] giới hạn số lần park
//!   ([`MAX_PARK_RETRIES`]) và trả [`ThreadError::Deadlock`] **fail-closed** thay vì treo im lặng;
//!   khi kernel so bộ nhớ user (việc của `KT-424`), cùng API chạy đúng futex chuẩn.
//! * [`MAX_PARK_RETRIES`]/[`MAX_COOP_TURNS`] là **trần chống treo** của PoC — không phải ngưỡng
//!   nghiệm thu, không nới bất biến nào.
//!
//! # `Mutex<T>` vì sao chỉ `u32`
//!
//! Payload nằm trong `AtomicU32` (chia sẻ an toàn, 0 `unsafe`). `Mutex<T>` tổng quát cần
//! `UnsafeCell::get` ⇒ `unsafe` — ngoài danh sách đóng (D2-17) nên **không** làm ở `KT-424c`
//! ("nếu PAL buộc `unsafe` cho allocator: báo Lead trước" — cùng tinh thần). `Mutex<u32>` là đủ
//! cho ứng dụng PoC (`Mutex<u32>` chia sẻ giữa 2 worker) và chứng minh **đường** lên `std`.
//!
//! # `KernelThreads` trên ảnh hôm nay
//!
//! `Tcb.Configure` cần cap `Tcb` của luồng mới + cap `VSpace` + Frame IPC buffer của luồng mới.
//! **`KT-428`** — [`KernelThreads::check_spawn_caps`] kiểm **trước khi gửi** và trả
//! [`ThreadError::Missing`] nói **đúng** cap còn thiếu (`Tcb` → `cspace` → `vspace` → IPC-Frame)
//! thay cho `NotSupported` chung. **`D2-283`** đã cấp đủ cap: rig `proc_exec::bundle_exec_caps`
//! cho ảnh `exec` **VSpace** ô 35, **IPC buffer** ô 50 (bind `Tcb.Configure`), **Frame buffer**
//! ô 49, **TCB** ô 42, **SC** ô 44 — nên trên ảnh sản phẩm `spawn` chạy **thật**
//! (`Tcb.Configure` + `Tcb.Resume`, đo QEMU: `# u1b: thread spawn ok tasks=1 running=1`).
//!
//! **`KT-434`** — [`KernelThreads::join`] chạy **thật**: vòng `proc_rt` cấp **một lượt ngắn**
//! cho TCB dự phòng của bundle khi nó `Running` (sau `Tcb.Resume`), nên luồng con chạy được tới
//! `Exit`; `join` **poll** cờ [`exit_done`] trong bảng chia sẻ (cùng VSpace) bằng `Yield`, rồi
//! **thu hồi slot** và trả exit code. `MAX_TCBS`/`MAX_THREADS` **không nới**: một TCB dự phòng
//! của bundle đủ cho `spawn → join` tuần tự, slot cấp lại được sau `join`.
//!
//! # `join` vì sao poll bằng `Yield` (không park `WaitAddr`)
//!
//! Hai lý do **đo được** trên thiết kế hiện tại:
//!
//! 1. `WaitAddr` của kernel so **bản ghi** `Machine::addr_words` chứ không đọc bộ nhớ user (mô
//!    hình `KT-28`): cha park được (`expected = 0` khớp bản ghi rỗng), nhưng đường **resume**
//!    sau `WakeAddr` chỉ nạp `a0..a6` khi TCB **đã nhận message IPC** (`apply_ipc_return`) — với
//!    futex thì `a0` vẫn là tham số `addr` ⇒ client đọc sai kết quả. Sửa đường đó là việc của
//!    `v2/kernel/vifast-plat-riscv64/**` (ngoài phạm vi `KT-434`).
//! 2. `Yield` **rẻ hơn**: trả lượt về vòng `proc_rt`, đúng nơi TCB con được cấp lượt chạy ngắn
//!    (`KT-434`); lượt sau `join` đọc lại bảng. Trần [`KernelThreads::set_budget`] lần `Yield`
//!    ⇒ [`ThreadError::Deadlock`] **fail-closed**, không treo im lặng.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use vifast_abi::{SYS_WAIT_ADDR, SYS_WAKE_ADDR, TCB_CONFIGURE, TCB_RESUME};
use vifast_user_abi::{
    call, info, syscall7, CONFIGURE_MASK_CSPACE, CONFIGURE_MASK_ENTRY, CONFIGURE_MASK_PRIORITY,
    CONFIGURE_MASK_VSPACE, SYS_YIELD,
};

/// Số lần park tối đa của một lần [`Mutex::acquire`] trước khi báo [`ThreadError::Deadlock`].
///
/// Trần **chống treo** của PoC (kernel futex không có timeout — D2-53 Q4); không phải ngưỡng
/// nghiệm thu.
pub const MAX_PARK_RETRIES: u32 = 64;

/// Số lượt tối đa của [`Coop::run`] trước khi báo [`ThreadError::Deadlock`] (fail-closed).
pub const MAX_COOP_TURNS: u32 = 128;

/// Số luồng tối đa của [`KernelThreads`] (bảng tĩnh, không cấp phát).
pub const MAX_THREADS: usize = 4;

/// Trần số task của [`Coop`] (mặc định).
pub const MAX_TASKS: usize = 4;

/// Lỗi của lớp luồng — fail-closed, giữ **nguyên** mã ABI khi kernel trả.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadError {
    /// Kernel/nền tảng không hỗ trợ (ảnh chưa cấp cap Tcb cho luồng mới ⇒ `18`).
    NotSupported,
    /// **`KT-428`** — fail-closed **trước khi gửi**: chuỗi nói **đúng** cap nào còn thiếu
    /// (vd `"cap VSpace cua luong moi (config.vspace)"`), không nới bảng/không đoán.
    Missing(&'static str),
    /// Không còn slot/bảng tĩnh đầy.
    NoSpace,
    /// Trạng thái gọi sai (luồng chưa spawn, đã join, slot lạ).
    BadState,
    /// Bị tranh chấp: chế độ hợp tác không được phép chặn (caller nên `Yield` rồi thử lại).
    WouldBlock,
    /// Trần chống treo bị chạm ⇒ **fail-closed**, không treo im lặng.
    Deadlock,
    /// Kernel trả mã `[error]` (1..19).
    Abi(u64),
}

impl ThreadError {
    /// Tên **ổn định** của lỗi cho log/evidence — không `{:?}` (Rust đổi định dạng Debug được,
    /// log bằng chứng thì không). Mã ABI giữ nguyên ở [`ThreadError::Abi`].
    pub const fn name(self) -> &'static str {
        match self {
            Self::NotSupported => "NotSupported",
            Self::Missing(_) => "Missing",
            Self::NoSpace => "NoSpace",
            Self::BadState => "BadState",
            Self::WouldBlock => "WouldBlock",
            Self::Deadlock => "Deadlock",
            Self::Abi(_) => "Abi",
        }
    }
}

/// Kết quả một lần chờ `WaitAddr`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitOutcome {
    /// Đã park và được đánh thức (hoặc kernel coi như đã chờ xong).
    Parked,
    /// Không park được (giá trị đã đổi / chế độ hợp tác) — caller phải thử lại.
    WouldBlock,
}

/// Tập syscall tối thiểu của lớp luồng — tách ra để host test thay kernel (`D2-05`).
pub trait Syscalls {
    /// `Call(cap, MessageInfo, MR0..MR3)` → `[error, value, info, MR0..MR3]`.
    fn call(&mut self, target: u64, info: u64, mr: [u64; 4]) -> [u64; 7];
    /// `WaitAddr(addr, expected)`.
    fn wait_addr(&mut self, addr: u64, expected: u64) -> [u64; 7];
    /// `WakeAddr(addr, n)`.
    fn wake_addr(&mut self, addr: u64, n: u32) -> [u64; 7];
    /// `Yield` (8).
    fn yield_now(&mut self) -> [u64; 7];
    /// Ghi vùng tham số mở rộng của `Tcb.Configure` (byte 608..640 của IPC buffer) — tách khỏi
    /// syscall để host test **không** ghi vào VA 0x400E_0000 (trang IPC buffer; KT-831).
    fn configure_params(&mut self, cspace: u64, vspace: u64, entry: u64, priority: u64);
}

/// Syscall thật của U-mode (shim an toàn `vifast_user_abi`).
#[derive(Clone, Copy, Debug, Default)]
pub struct System;

impl Syscalls for System {
    fn call(&mut self, target: u64, info: u64, mr: [u64; 4]) -> [u64; 7] {
        call(target, info, mr)
    }

    fn wait_addr(&mut self, addr: u64, expected: u64) -> [u64; 7] {
        syscall7(SYS_WAIT_ADDR, addr, expected, 0, 0, 0, 0)
    }

    fn wake_addr(&mut self, addr: u64, n: u32) -> [u64; 7] {
        syscall7(SYS_WAKE_ADDR, addr, u64::from(n), 0, 0, 0, 0)
    }

    fn yield_now(&mut self) -> [u64; 7] {
        syscall7(SYS_YIELD, 0, 0, 0, 0, 0, 0)
    }

    fn configure_params(&mut self, cspace: u64, vspace: u64, entry: u64, priority: u64) {
        vifast_user_abi::set_configure_params(cspace, vspace, entry, priority);
    }
}

/// Futex tối thiểu mà [`Mutex`] cần.
pub trait Futex {
    /// Chờ tới khi `*addr == expected` được đánh thức. Kernel thật park **thật**; chế độ hợp tác
    /// trả [`WaitOutcome::WouldBlock`] để caller `Yield`.
    fn wait(&mut self, addr: u64, expected: u64) -> Result<WaitOutcome, ThreadError>;
    /// Đánh thức tối đa `n` waiter ở `addr`; trả số đã đánh thức.
    ///
    /// Tên theo wrapper syscall `WakeAddr` (10) — **không** đặt `wake` trần: `check-wake-paths`
    /// (D2-144) coi `wake(` trong mã sản phẩm là API chỉ-dùng-cho-test; `wake_addr(` mới là dạng
    /// được phép.
    fn wake_addr(&mut self, addr: u64, n: u32) -> Result<u32, ThreadError>;
}

/// `WaitAddr`/`WakeAddr` thật trên [`System`].
#[derive(Clone, Copy, Debug, Default)]
pub struct KernelFutex<S: Syscalls = System> {
    sys: S,
}

impl<S: Syscalls> KernelFutex<S> {
    /// Bọc bộ syscall.
    pub const fn new(sys: S) -> Self {
        Self { sys }
    }

    /// Bộ syscall (đọc số đo của mock trong test).
    pub const fn syscalls(&self) -> &S {
        &self.sys
    }
}

impl<S: Syscalls> Futex for KernelFutex<S> {
    fn wait(&mut self, addr: u64, expected: u64) -> Result<WaitOutcome, ThreadError> {
        let reply = self.sys.wait_addr(addr, expected);
        match reply[0] {
            0 => Ok(WaitOutcome::Parked),
            // 5 = `InvalidArgument`: kernel báo giá trị "từ" khác `expected` ⇒ thử lại, không park.
            5 => Ok(WaitOutcome::WouldBlock),
            code => Err(ThreadError::Abi(code)),
        }
    }

    fn wake_addr(&mut self, addr: u64, n: u32) -> Result<u32, ThreadError> {
        let reply = self.sys.wake_addr(addr, n);
        if reply[0] != 0 {
            return Err(ThreadError::Abi(reply[0]));
        }
        Ok(reply[1] as u32)
    }
}

/// Khoá tương hỗ **một payload `u32`** trên `WaitAddr`/`WakeAddr`.
///
/// Hai trạng thái: `0` = tự do, `1` = đang giữ. Payload nằm trong `AtomicU32` nên chia sẻ giữa
/// nhiều luồng/hart là **an toàn kiểu** (không `unsafe`, không `UnsafeCell`).
///
/// # Ví dụ (an toàn, không `unwrap`)
///
/// ```ignore
/// static TOTAL: Mutex = Mutex::new(0);
/// let mut futex = KernelFutex::new(System);
/// let value = TOTAL.with_lock(&mut futex, |v| v + 1)?;
/// ```
pub struct Mutex {
    state: AtomicU32,
    value: AtomicU32,
}

/// Trạng thái "tự do".
const UNLOCKED: u32 = 0;
/// Trạng thái "đang giữ".
const LOCKED: u32 = 1;

impl Mutex {
    /// Khoá mới với payload ban đầu `value`.
    pub const fn new(value: u32) -> Self {
        Self {
            state: AtomicU32::new(UNLOCKED),
            value: AtomicU32::new(value),
        }
    }

    /// Địa chỉ VA của **word khoá** — chính là `addr` cho `WaitAddr`/`WakeAddr`.
    pub fn address(&self) -> u64 {
        (&self.state as *const AtomicU32) as usize as u64
    }

    /// Payload hiện tại (đọc `Acquire`).
    pub fn value(&self) -> u32 {
        self.value.load(Ordering::Acquire)
    }

    /// Thử lấy khoá không chặn. `Ok(value)` = đã giữ; `Err(WouldBlock)` = đang bận.
    pub fn try_acquire(&self) -> Result<u32, ThreadError> {
        match self
            .state
            .compare_exchange(UNLOCKED, LOCKED, Ordering::Acquire, Ordering::Relaxed)
        {
            Ok(_) => Ok(self.value()),
            Err(_) => Err(ThreadError::WouldBlock),
        }
    }

    /// Lấy khoá, park trên `WaitAddr` khi bận; trả payload lúc lấy được.
    ///
    /// Trần [`MAX_PARK_RETRIES`] lần park: chạm trần ⇒ [`ThreadError::Deadlock`] (fail-closed,
    /// không treo im lặng khi kernel futex không đọc bộ nhớ user).
    pub fn acquire<F: Futex + ?Sized>(&self, futex: &mut F) -> Result<u32, ThreadError> {
        let mut parks = 0;
        loop {
            match self.try_acquire() {
                Ok(value) => return Ok(value),
                Err(ThreadError::WouldBlock) => {
                    if parks >= MAX_PARK_RETRIES {
                        return Err(ThreadError::Deadlock);
                    }
                    parks += 1;
                    match futex.wait(self.address(), 0)? {
                        WaitOutcome::Parked => continue,
                        WaitOutcome::WouldBlock => return Err(ThreadError::WouldBlock),
                    }
                }
                Err(error) => return Err(error),
            }
        }
    }

    /// Nhả khoá: ghi payload mới, đưa state về `0`, đánh thức **một** waiter. Trả payload đã ghi.
    pub fn release<F: Futex + ?Sized>(
        &self,
        value: u32,
        futex: &mut F,
    ) -> Result<u32, ThreadError> {
        self.value.store(value, Ordering::Release);
        self.state.store(UNLOCKED, Ordering::Release);
        let _ = futex.wake_addr(self.address(), 1)?;
        Ok(value)
    }

    /// `acquire` → `body(value)` → `release(kết quả)` trong **một** lời gọi (không kẹt khoá khi
    /// `body` trả sớm).
    pub fn with_lock<F: Futex + ?Sized>(
        &self,
        futex: &mut F,
        body: impl FnOnce(u32) -> u32,
    ) -> Result<u32, ThreadError> {
        let value = self.acquire(futex)?;
        let next = body(value);
        self.release(next, futex)
    }
}

/// Cấu hình một luồng kernel mới (`Tcb.Configure` kênh đầy đủ, `length = 3`).
///
/// Mọi CPTR là trong CSpace **caller**; `ipc_frame` là Frame cap cho IPC buffer của luồng mới
/// (kênh `ipc_buffer?` = MR0 + MR1 = offset).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThreadConfig {
    /// CPTR `CNode` (CSpace của luồng mới).
    pub cspace: u64,
    /// CPTR `VSpace` của luồng mới.
    pub vspace: u64,
    /// CPTR `Frame` dùng làm trang IPC buffer của luồng mới.
    pub ipc_frame: u64,
    /// **VA** của trang IPC buffer trong VSpace của luồng mới (`spec/abi.toml` `Tcb.Configure`:
    /// `MR1` là **VA**, không phải offset — `USER_IPC_BUFFER_VA` của ảnh (0x400E_0000, KT-831)).
    pub ipc_va: u64,
    /// Độ ưu tiên (0 = giữ mặc định).
    pub priority: u8,
}

/// Định danh luồng do [`KernelThreads`] cấp (chỉ số slot, không phải pid kernel).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThreadId(u32);

impl ThreadId {
    /// Chỉ số slot (0..[`MAX_THREADS`]).
    pub const fn index(self) -> usize {
        self.0 as usize
    }

    /// **`KT-434`** — luồng **đầu tiên** của bảng tĩnh (`spawn` cấp slot 0 khi bảng trống).
    /// Trampoline của luồng con là `fn()` **không mang tham số** (ABI `entry` của `Tcb.Configure`),
    /// nên nó đọc hằng này để ghi đúng slot của mình.
    pub const FIRST: ThreadId = ThreadId(0);
}

/// Bảng exit code chia sẻ giữa các luồng của **cùng** tiến trình (VA chung — thread cùng VSpace).
static EXIT_CODES: [AtomicU64; MAX_THREADS] = [const { AtomicU64::new(0) }; MAX_THREADS];
/// **`KT-434`** — `1` ⇔ luồng con đã ghi exit code **xong** (`Release`) trước `Exit`; `join`
/// poll cờ này (`Acquire`) rồi đọc [`EXIT_CODES`]. `spawn` xoá cờ khi cấp lại slot.
static EXIT_DONE: [AtomicU32; MAX_THREADS] = [const { AtomicU32::new(0) }; MAX_THREADS];
/// Word join của từng slot — `addr` cho `WaitAddr`/`WakeAddr`.
static JOIN_WORDS: [AtomicU32; MAX_THREADS] = [const { AtomicU32::new(0) }; MAX_THREADS];

/// Địa chỉ VA của join word slot `slot` (`None` khi ngoài biên).
pub fn join_word_addr(slot: usize) -> Option<u64> {
    if slot >= MAX_THREADS {
        return None;
    }
    Some((&JOIN_WORDS[slot] as *const AtomicU32) as usize as u64)
}

/// Trạng thái "luồng con đã exit" của slot (đọc `Acquire`) — `true` ⇔ [`exit_current`] đã chạy.
pub fn exit_done(slot: usize) -> bool {
    slot < MAX_THREADS && EXIT_DONE[slot].load(Ordering::Acquire) != 0
}

/// Luồng con gọi **một lần** ở cuối trampoline: ghi exit code + cờ [`EXIT_DONE`] + `WakeAddr`.
///
/// Đây là nửa còn lại của [`KernelThreads::join`]: `join` poll cờ (`Acquire`) rồi đọc bảng exit;
/// `WakeAddr` giữ nguyên hợp đồng futex cho caller nào park `WaitAddr` (join hiện tại **không**
/// park — xem đầu tệp §"`join` vì sao poll bằng `Yield`").
pub fn exit_current<S: Syscalls>(sys: &mut S, id: ThreadId, code: u32) -> Result<(), ThreadError> {
    let slot = id.index();
    if slot >= MAX_THREADS {
        return Err(ThreadError::BadState);
    }
    EXIT_CODES[slot].store(u64::from(code), Ordering::Release);
    // `Release`: `join` (`Acquire`) thấy cờ là thấy **cả** exit code ở trên.
    EXIT_DONE[slot].store(1, Ordering::Release);
    JOIN_WORDS[slot].store(0, Ordering::Release);
    let addr = join_word_addr(slot).ok_or(ThreadError::BadState)?;
    let reply = sys.wake_addr(addr, u32::MAX);
    if reply[0] != 0 {
        return Err(ThreadError::Abi(reply[0]));
    }
    Ok(())
}

/// Bảng luồng kernel: mỗi slot giữ **cap `Tcb` đã có** (không tự `Retype` — việc của người tạo
/// cap: `Untyped.Retype(Tcb)` + cấp `VSpace`/Frame IPC buffer).
pub struct KernelThreads<S: Syscalls = System> {
    sys: S,
    config: ThreadConfig,
    tcb: [u64; MAX_THREADS],
    used: [bool; MAX_THREADS],
    /// **`KT-428`** — slot đã `join` (distinguish "chưa từng spawn" khỏi "đã join rồi" trong
    /// [`ThreadState`]; `used = false` một mình không nói được điều đó).
    joined: [bool; MAX_THREADS],
    next: usize,
    budget: u32,
}

impl<S: Syscalls> KernelThreads<S> {
    /// Bảng rỗng; `tcb[i] == 0` / `0xFFFF` = slot trống (sentinel `BootCapLayout` v3).
    pub const fn new(sys: S, config: ThreadConfig) -> Self {
        Self {
            sys,
            config,
            tcb: [0; MAX_THREADS],
            used: [false; MAX_THREADS],
            joined: [false; MAX_THREADS],
            next: 0,
            budget: 1_024,
        }
    }

    /// Cấp một slot với cap `Tcb` **đã có** (do người tạo cap cấp; `0`/`0xFFFF` bị từ chối).
    pub fn register_tcb(&mut self, slot: usize, tcb_cptr: u64) -> Result<(), ThreadError> {
        if slot >= MAX_THREADS || tcb_cptr == 0 || tcb_cptr == 0xFFFF {
            return Err(ThreadError::BadState);
        }
        if self.tcb[slot] != 0 {
            return Err(ThreadError::NoSpace);
        }
        self.tcb[slot] = tcb_cptr;
        self.joined[slot] = false;
        Ok(())
    }

    /// Cấu hình `Tcb.Configure` đang dùng (chẩn đoán/`check_spawn_caps`).
    pub const fn config(&self) -> ThreadConfig {
        self.config
    }

    /// **`KT-428`** — kiểm **trước khi gửi** bảng cap + config; lỗi có **tên đúng thứ còn thiếu**
    /// theo thứ tự `Tcb` → `cspace` → `vspace` → IPC-Frame.
    ///
    /// Ảnh sản phẩm hôm nay (u1b-demo `exec` từ shell) hỏng ở cả ba chỗ đầu: cspace thừa hưởng
    /// chỉ có TCB `10..13` (đã dùng bởi procsrv/shell/victim/kern), **không có** ô cap `VSpace`
    /// (ô 35 của `BootCapLayout` không được `put_cap` cho shell) và **không có** Frame IPC buffer.
    /// Trả lỗi ở đây thay vì gửi `Tcb.Configure` nửa vời; **không** nới `MAX_TCBS`/`MAX_THREADS`.
    pub fn check_spawn_caps(&self) -> Result<(), ThreadError> {
        if !self.tcb.iter().any(|cap| *cap != 0 && *cap != 0xFFFF) {
            return Err(ThreadError::Missing("cap Tcb cho luong moi (register_tcb)"));
        }
        if self.config.cspace == 0 || self.config.cspace == 0xFFFF {
            return Err(ThreadError::Missing("cap CNode cspace (config.cspace)"));
        }
        if self.config.vspace == 0 || self.config.vspace == 0xFFFF {
            return Err(ThreadError::Missing(
                "cap VSpace cua luong moi (config.vspace)",
            ));
        }
        if self.config.ipc_frame == 0 || self.config.ipc_frame == 0xFFFF {
            return Err(ThreadError::Missing(
                "cap Frame IPC buffer (config.ipc_frame)",
            ));
        }
        Ok(())
    }

    /// Đặt trần vòng chờ `join` (mặc định `1024`).
    pub fn set_budget(&mut self, budget: u32) {
        self.budget = budget;
    }

    /// Syscall của mock/ảnh thật (đọc số đo trong test).
    pub const fn syscalls(&self) -> &S {
        &self.sys
    }

    /// **`KT-428`** — syscall nền tảng (mock cần đổi cờ giữa hai lượt trong test).
    pub fn syscalls_mut(&mut self) -> &mut S {
        &mut self.sys
    }

    /// **`KT-428`** — trạng thái của một slot theo [`ThreadState`] (không đụng kernel).
    pub fn state(&self, id: ThreadId) -> Result<ThreadState, ThreadError> {
        let slot = id.index();
        if slot >= MAX_THREADS {
            return Err(ThreadError::BadState);
        }
        if self.used[slot] {
            return Ok(ThreadState::Running);
        }
        if self.tcb[slot] == 0 || self.tcb[slot] == 0xFFFF {
            return Ok(ThreadState::Empty);
        }
        if self.joined[slot] {
            return Ok(ThreadState::Joined);
        }
        Ok(ThreadState::Ready)
    }

    /// Lua chọn slot trống kế tiếp (con trỏ vòng).
    fn free_slot(&mut self) -> Option<usize> {
        let mut scanned = 0;
        while scanned < MAX_THREADS {
            let slot = self.next % MAX_THREADS;
            self.next = (self.next + 1) % MAX_THREADS;
            if self.tcb[slot] != 0 && self.tcb[slot] != 0xFFFF && !self.used[slot] {
                return Some(slot);
            }
            scanned += 1;
        }
        None
    }

    /// `Tcb.Configure` (mask `cspace|vspace|entry|priority`) rồi `Tcb.Resume`.
    ///
    /// [check_spawn_caps](Self::check_spawn_caps) chạy **trước** mọi lời gọi kernel ⇒ ảnh thiếu
    /// cap nhận [`ThreadError::Missing`] **có tên**, không gửi invocation nửa vời.
    pub fn spawn(&mut self, entry: fn()) -> Result<ThreadId, ThreadError> {
        self.check_spawn_caps()?;
        let slot = match self.free_slot() {
            Some(slot) => slot,
            // Đủ cap `Tcb` nhưng mọi slot đang bận ⇒ hết slot (khác "thiếu cap" ở trên).
            None => return Err(ThreadError::NoSpace),
        };
        if self.tcb[slot] == 0 || self.tcb[slot] == 0xFFFF {
            return Err(ThreadError::NoSpace);
        }
        let entry_addr = entry as usize as u64;
        let mut mask = CONFIGURE_MASK_CSPACE | CONFIGURE_MASK_VSPACE | CONFIGURE_MASK_ENTRY;
        if self.config.priority != 0 {
            mask |= CONFIGURE_MASK_PRIORITY;
        }
        self.sys.configure_params(
            self.config.cspace,
            self.config.vspace,
            entry_addr,
            u64::from(self.config.priority),
        );
        let configure = info(TCB_CONFIGURE, 0, false, 3);
        let reply = self.sys.call(
            self.tcb[slot],
            configure,
            [self.config.ipc_frame, self.config.ipc_va, mask, 0],
        );
        if reply[0] != 0 {
            return Err(ThreadError::Abi(reply[0]));
        }
        let resume = info(TCB_RESUME, 0, false, 0);
        let reply = self.sys.call(self.tcb[slot], resume, [0; 4]);
        if reply[0] != 0 {
            return Err(ThreadError::Abi(reply[0]));
        }
        self.used[slot] = true;
        self.joined[slot] = false;
        // **`KT-434`** — slot có thể đã dùng ở lần `spawn` trước (sau `join` thì `used` về
        // `false`): xoá cờ/exit code cũ, nếu không `join` lần này đọc nhầm giá trị lần trước.
        EXIT_DONE[slot].store(0, Ordering::Release);
        EXIT_CODES[slot].store(0, Ordering::Release);
        Ok(ThreadId(slot as u32))
    }

    /// `join`: chờ luồng con ghi exit code ([`exit_done`], `Acquire`) rồi **thu hồi slot** và trả
    /// exit code; slot đã join ⇒ [`ThreadError::BadState`] (ca âm join hai lần).
    ///
    /// Mỗi lượt chờ là **một `Yield`** (không phải `WaitAddr` — xem đầu tệp): `Yield` trả lượt về
    /// vòng `proc_rt`, nơi TCB con được cấp **một lượt ngắn** (`KT-434`) để chạy tới `Exit`; lượt
    /// sau `join` đọc lại bảng. Chạm trần [`Self::set_budget`] lần `Yield` ⇒
    /// [`ThreadError::Deadlock`] **fail-closed** (không treo im lặng).
    ///
    /// # Thứ tự "TCB con đã `Inactive`"
    ///
    /// Cha chỉ chạy lại **sau khi** lượt U-mode của con kết thúc — mà lượt đó kết thúc bằng
    /// `Exit` (core chuyển TCB con `Inactive`). Vì vậy khi `join` trả về, TCB con đã `Inactive`:
    /// slot cấp lại được cho `spawn` sau (CNode giữ cap TCB/SC của bundle, không cấp mới).
    pub fn join(&mut self, id: ThreadId) -> Result<u32, ThreadError> {
        let slot = id.index();
        if slot >= MAX_THREADS || !self.used[slot] {
            return Err(ThreadError::BadState);
        }
        let mut yields = 0;
        while !exit_done(slot) {
            if yields >= self.budget {
                return Err(ThreadError::Deadlock);
            }
            yields += 1;
            let reply = self.sys.yield_now();
            if reply[0] != 0 {
                return Err(ThreadError::Abi(reply[0]));
            }
        }
        self.used[slot] = false;
        self.joined[slot] = true;
        Ok(EXIT_CODES[slot].load(Ordering::Acquire) as u32)
    }
}

/// **`KT-428`** — trạng thái một slot của [`KernelThreads`] (máy trạng thái thuần, kiểm được
/// trên host: `Empty → Ready → Running → Joined → Running …`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadState {
    /// Chưa có cap `Tcb` ở slot (ảnh chưa cấp cap cho luồng mới).
    Empty,
    /// Có cap `Tcb`, chưa `spawn`.
    Ready,
    /// Đã `Tcb.Configure` + `Tcb.Resume`, chưa `join`.
    Running,
    /// Đã `join` (exit code đã đọc); slot cấp lại được cho lần `spawn` sau.
    Joined,
}

/// Bước của một task hợp tác.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoopStep {
    /// Chưa xong — nhường cho task kế tiếp.
    Yield,
    /// Xong, trả giá trị (join value).
    Done(u32),
}

/// Ngữ cảnh truyền cho một task hợp tác.
pub struct TaskCtx<'a, C> {
    /// Chỉ số slot (0..N).
    pub slot: usize,
    /// Trạng thái riêng của task (giữ nguyên giữa các lượt).
    pub state: u32,
    /// Futex hợp tác (không chặn cả tiến trình).
    pub futex: &'a mut CoopFutex,
    /// Dữ liệu chia sẻ (thường là `&Mutex` của ứng dụng).
    pub shared: &'a C,
}

/// Futex **hợp tác**: không park cả tiến trình (một TCB); `wait` luôn trả `WouldBlock` để task
/// `Yield` rồi thử lại ở lượt sau. Mô phỏng **cùng** ngữ nghĩa tranh chấp/park-wake trên host và
/// trên QEMU khi chưa có luồng kernel thật.
pub struct CoopFutex {
    waiters: u32,
    total_waits: u32,
    wakes: u32,
}

impl Default for CoopFutex {
    fn default() -> Self {
        Self::new()
    }
}

impl CoopFutex {
    /// Chưa có waiter.
    pub const fn new() -> Self {
        Self {
            waiters: 0,
            total_waits: 0,
            wakes: 0,
        }
    }

    /// Tổng số lần một task đã "sẽ park" (số đo thật của tranh chấp, cộng dồn).
    pub const fn waits(&self) -> u32 {
        self.total_waits
    }

    /// Số lần task được đánh thức (số đo thật).
    pub const fn wakes(&self) -> u32 {
        self.wakes
    }
}

impl Futex for CoopFutex {
    fn wait(&mut self, _addr: u64, _expected: u64) -> Result<WaitOutcome, ThreadError> {
        self.waiters = self.waiters.saturating_add(1);
        self.total_waits = self.total_waits.saturating_add(1);
        Ok(WaitOutcome::WouldBlock)
    }

    fn wake_addr(&mut self, _addr: u64, n: u32) -> Result<u32, ThreadError> {
        let woken = n.min(self.waiters);
        self.waiters -= woken;
        self.wakes = self.wakes.saturating_add(woken);
        Ok(woken)
    }
}

/// Bộ chạy task hợp tác vòng tròn (2+ "luồng" trên **một** TCB): cùng `Mutex`, cùng
/// `WaitAddr`-ngữ nghĩa, không cần cap kernel.
///
/// `run` chạm [`MAX_COOP_TURNS`] ⇒ [`ThreadError::Deadlock`] (fail-closed, không treo).
/// Một task hợp tác: hàm nhận [`TaskCtx`] và trả [`CoopStep`].
pub type CoopEntry<C> = fn(&mut TaskCtx<'_, C>) -> CoopStep;

pub struct Coop<C, const N: usize = MAX_TASKS> {
    entries: [Option<CoopEntry<C>>; N],
    states: [u32; N],
    values: [Option<u32>; N],
    live: usize,
    turns: u32,
}

/// Kết quả một lượt [`Coop::run`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CoopReport<const N: usize> {
    /// Giá trị join của từng slot (`None` = chưa chạy/chưa xong).
    pub values: [Option<u32>; N],
    /// Số task đã xong.
    pub joined: usize,
    /// Số lượt vòng tròn đã chạy.
    pub turns: u32,
    /// Số lần một task đã "sẽ park" (đo tranh chấp).
    pub waits: u32,
}

impl<C, const N: usize> Default for Coop<C, N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<C, const N: usize> Coop<C, N> {
    /// Bộ chạy rỗng.
    pub const fn new() -> Self {
        Self {
            entries: [None; N],
            states: [0; N],
            values: [None; N],
            live: 0,
            turns: 0,
        }
    }

    /// Thêm task; trả slot. Bảng đầy ⇒ [`ThreadError::NoSpace`].
    pub fn spawn(
        &mut self,
        entry: fn(&mut TaskCtx<'_, C>) -> CoopStep,
    ) -> Result<usize, ThreadError> {
        let mut slot = 0;
        while slot < N {
            if self.entries[slot].is_none() {
                self.entries[slot] = Some(entry);
                self.live += 1;
                return Ok(slot);
            }
            slot += 1;
        }
        Err(ThreadError::NoSpace)
    }

    /// Số lượt đã chạy.
    pub const fn turns(&self) -> u32 {
        self.turns
    }

    /// Chạy tới khi mọi task `Done`; chạm `max_turns` ⇒ [`ThreadError::Deadlock`].
    pub fn run(
        &mut self,
        futex: &mut CoopFutex,
        shared: &C,
        max_turns: u32,
    ) -> Result<CoopReport<N>, ThreadError> {
        if self.live == 0 {
            return Err(ThreadError::BadState);
        }
        let limit = max_turns.clamp(1, MAX_COOP_TURNS);
        let mut joined = 0;
        while joined < self.live {
            if self.turns >= limit {
                return Err(ThreadError::Deadlock);
            }
            self.turns += 1;
            let mut slot = 0;
            while slot < N {
                if self.values[slot].is_some() {
                    slot += 1;
                    continue;
                }
                let Some(entry) = self.entries[slot] else {
                    slot += 1;
                    continue;
                };
                let step = {
                    let mut ctx = TaskCtx {
                        slot,
                        state: self.states[slot],
                        futex,
                        shared,
                    };
                    let step = entry(&mut ctx);
                    self.states[slot] = ctx.state;
                    step
                };
                if let CoopStep::Done(value) = step {
                    self.values[slot] = Some(value);
                    joined += 1;
                }
                slot += 1;
            }
        }
        Ok(CoopReport {
            values: self.values,
            joined,
            turns: self.turns,
            waits: futex.waits(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **`KT-434`** — khoá tuần tự cho các ca chạm bảng **toàn cục** [`EXIT_CODES`]/[`EXIT_DONE`]
    /// của slot 0 (test harness chạy song song theo thread).
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Kernel giả: futex đếm + invocation `Tcb.*` ghi lại; cho phép mô phỏng "luồng con thoát".
    #[derive(Default)]
    struct MockSys {
        waits: u32,
        wakes: u32,
        parked: bool,
        calls: Vec<(u64, u32, u8)>,
        /// `true` ⇒ `wait_addr` luôn trả `InvalidArgument` (mô phỏng kernel chưa so bộ nhớ user).
        wait_rejects: bool,
        yield_count: u32,
        /// **`KT-434`** — `Some(code)` ⇒ lần `Yield` **kế tiếp** mô phỏng lượt chạy của luồng con:
        /// ghi exit code + cờ [`EXIT_DONE`] của slot 0 rồi "con `Exit`" (một lần).
        child_code: Option<u32>,
        /// **`KT-428`** — mã lỗi ABI giả cho `Tcb.Configure`/`Tcb.Resume` (`0` = thành công), dùng
        /// để kiểm client **giữ nguyên** mã kernel trả và **không** đánh dấu slot đang chạy.
        configure_err: u64,
        resume_err: u64,
    }

    impl Syscalls for MockSys {
        fn call(&mut self, target: u64, info: u64, _mr: [u64; 4]) -> [u64; 7] {
            let label = vifast_user_abi::info_label(info);
            let length = vifast_user_abi::info_length(info);
            self.calls.push((target, label, length));
            let injected = match label {
                TCB_CONFIGURE => self.configure_err,
                TCB_RESUME => self.resume_err,
                _ => 0,
            };
            [injected, 0, 0, 0, 0, 0, 0]
        }

        fn wait_addr(&mut self, _addr: u64, _expected: u64) -> [u64; 7] {
            if self.wait_rejects {
                return [5, 0, 0, 0, 0, 0, 0];
            }
            self.waits += 1;
            self.parked = true;
            [0, 0, 0, 0, 0, 0, 0]
        }

        fn wake_addr(&mut self, _addr: u64, n: u32) -> [u64; 7] {
            self.wakes += n;
            [0, u64::from(n), 0, 0, 0, 0, 0]
        }

        fn yield_now(&mut self) -> [u64; 7] {
            self.yield_count += 1;
            if let Some(code) = self.child_code.take() {
                EXIT_CODES[0].store(u64::from(code), Ordering::Release);
                EXIT_DONE[0].store(1, Ordering::Release);
            }
            [0, 0, 0, 0, 0, 0, 0]
        }

        fn configure_params(&mut self, _cspace: u64, _vspace: u64, _entry: u64, _priority: u64) {}
    }

    #[test]
    fn mutex_lay_nha_khong_tranh_chap_giu_payload() {
        let mutex = Mutex::new(7);
        let mut futex = CoopFutex::new();
        assert_eq!(mutex.value(), 7);
        assert_eq!(mutex.try_acquire(), Ok(7));
        // Đang giữ: lần hai phải bận.
        assert_eq!(mutex.try_acquire(), Err(ThreadError::WouldBlock));
        assert_eq!(mutex.release(9, &mut futex), Ok(9));
        assert_eq!(mutex.value(), 9);
        assert_eq!(mutex.try_acquire(), Ok(9));
    }

    #[test]
    fn mutex_tranh_chap_dung_futex_wait_va_wake() {
        let mutex = Mutex::new(0);
        let mut futex = CoopFutex::new();
        assert_eq!(mutex.try_acquire(), Ok(0));
        // Người thứ hai: acquire trong chế độ hợp tác ⇒ WouldBlock (không treo).
        assert_eq!(mutex.acquire(&mut futex), Err(ThreadError::WouldBlock));
        assert_eq!(futex.waits(), 1, "đã gọi WaitAddr một lần");
        // Nhả khoá đánh thức một waiter.
        assert_eq!(mutex.release(1, &mut futex), Ok(1));
        assert_eq!(futex.wakes(), 1);
        assert_eq!(mutex.acquire(&mut futex), Ok(1));
    }

    #[test]
    fn mutex_phat_hien_deadlock_fail_closed() {
        /// Futex luôn "parked" nhưng không ai giải phóng khoá ⇒ chạm trần park.
        struct NeverWake;
        impl Futex for NeverWake {
            fn wait(&mut self, _addr: u64, _expected: u64) -> Result<WaitOutcome, ThreadError> {
                Ok(WaitOutcome::Parked)
            }
            fn wake_addr(&mut self, _addr: u64, _n: u32) -> Result<u32, ThreadError> {
                Ok(0)
            }
        }
        let mutex = Mutex::new(0);
        assert_eq!(
            mutex.try_acquire(),
            Ok(0),
            "khoá phải lấy được trước khi thử park"
        );
        assert_eq!(mutex.acquire(&mut NeverWake), Err(ThreadError::Deadlock));
    }

    #[test]
    fn kernel_futex_anh_xa_ma_loi_va_expected_lech() {
        let sys = MockSys::default();
        let mut futex = KernelFutex::new(sys);
        assert_eq!(futex.wait(0x1000, 0), Ok(WaitOutcome::Parked));
        assert_eq!(futex.syscalls().waits, 1, "WaitAddr đã gọi kernel một lần");
        assert_eq!(futex.wake_addr(0x1000, 2), Ok(2));
        sys_mut(&mut futex).wait_rejects = true;
        assert_eq!(futex.wait(0x1000, 1), Ok(WaitOutcome::WouldBlock));
    }

    /// Mượn lại `MockSys` bên trong `KernelFutex` (test-only).
    fn sys_mut(futex: &mut KernelFutex<MockSys>) -> &mut MockSys {
        // `KernelFutex` không có `syscalls_mut` công khai (không cần cho API) — dùng vòng qua
        // `wait`/`wake` là đủ cho các ca khác; helper này chỉ để bật cờ mock.
        // Vì trường `sys` là private trong module cha, test con cùng module đọc được.
        &mut futex.sys
    }

    #[test]
    fn kernel_threads_spawn_gui_dung_configure_va_resume() {
        let config = ThreadConfig {
            cspace: 20,
            vspace: 35,
            ipc_frame: 12,
            ipc_va: 0,
            priority: 3,
        };
        let mut threads = KernelThreads::new(MockSys::default(), config);
        // Chưa có cap Tcb ⇒ fail-closed **có tên**, không gửi invocation nào.
        assert_eq!(
            threads.spawn(worker_entry),
            Err(ThreadError::Missing("cap Tcb cho luong moi (register_tcb)"))
        );
        assert!(threads.syscalls().calls.is_empty());
        threads.register_tcb(0, 10).expect("cap Tcb slot 0");
        assert_eq!(
            threads.state(ThreadId(0)),
            Ok(ThreadState::Ready),
            "cap đã đăng ký, chưa spawn"
        );
        let id = threads.spawn(worker_entry).expect("spawn");
        assert_eq!(id.index(), 0);
        assert_eq!(threads.state(id), Ok(ThreadState::Running));
        let calls = &threads.syscalls().calls;
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].1, TCB_CONFIGURE);
        assert_eq!(calls[0].2, 3, "Tcb.Configure kênh đầy đủ");
        assert_eq!(calls[1].1, TCB_RESUME);
        assert_eq!(calls[1].2, 0);
    }

    #[test]
    fn kernel_threads_thieu_cap_bao_dung_ten_theo_thu_tu() {
        // (1) thiếu VSpace: có Tcb + cspace nhưng vspace = 0/0xFFFF.
        let mut threads = KernelThreads::new(
            MockSys::default(),
            ThreadConfig {
                cspace: 20,
                vspace: 0,
                ipc_frame: 12,
                ipc_va: 0,
                priority: 0,
            },
        );
        threads.register_tcb(0, 10).expect("cap Tcb");
        assert_eq!(
            threads.spawn(worker_entry),
            Err(ThreadError::Missing(
                "cap VSpace cua luong moi (config.vspace)"
            ))
        );
        assert_eq!(threads.state(ThreadId(0)), Ok(ThreadState::Ready));
        assert!(threads.syscalls().calls.is_empty(), "không gửi invocation");

        // (2) thiếu IPC-Frame: vspace có nhưng `ipc_frame = 0`.
        let mut threads = KernelThreads::new(
            MockSys::default(),
            ThreadConfig {
                cspace: 20,
                vspace: 35,
                ipc_frame: 0,
                ipc_va: 0,
                priority: 0,
            },
        );
        threads.register_tcb(0, 10).expect("cap Tcb");
        assert_eq!(
            threads.spawn(worker_entry),
            Err(ThreadError::Missing(
                "cap Frame IPC buffer (config.ipc_frame)"
            ))
        );
        assert!(threads.syscalls().calls.is_empty());

        // (3) thiếu cspace.
        let threads = KernelThreads::new(
            MockSys::default(),
            ThreadConfig {
                cspace: 0xFFFF,
                vspace: 35,
                ipc_frame: 12,
                ipc_va: 0,
                priority: 0,
            },
        );
        assert_eq!(
            threads.check_spawn_caps(),
            Err(ThreadError::Missing("cap Tcb cho luong moi (register_tcb)")),
            "thiếu Tcb xét trước (thứ tự ổn định)"
        );
    }

    #[test]
    fn kernel_threads_configure_loi_giu_nguyen_ma_va_khong_chay_slot() {
        let config = ThreadConfig {
            cspace: 20,
            vspace: 35,
            ipc_frame: 12,
            ipc_va: 0,
            priority: 0,
        };
        let sys = MockSys {
            configure_err: 1, // InvalidCapability của kernel
            ..MockSys::default()
        };
        let mut threads = KernelThreads::new(sys, config);
        threads.register_tcb(0, 10).expect("cap");
        assert_eq!(threads.spawn(worker_entry), Err(ThreadError::Abi(1)));
        assert_eq!(
            threads.state(ThreadId(0)),
            Ok(ThreadState::Ready),
            "Configure lỗi ⇒ slot **không** Running"
        );
        assert_eq!(threads.syscalls().calls.len(), 1, "không gửi Resume");
        // Lần sau (kernel hết lỗi) dùng lại được đúng slot.
        threads.syscalls_mut().configure_err = 0;
        let id = threads.spawn(worker_entry).expect("spawn lai");
        assert_eq!(id.index(), 0);
        assert_eq!(threads.state(id), Ok(ThreadState::Running));
    }

    #[test]
    fn kernel_threads_resume_loi_giu_nguyen_ma_va_khong_chay_slot() {
        let config = ThreadConfig {
            cspace: 20,
            vspace: 35,
            ipc_frame: 12,
            ipc_va: 0,
            priority: 0,
        };
        let sys = MockSys {
            resume_err: 5,
            ..MockSys::default()
        };
        let mut threads = KernelThreads::new(sys, config);
        threads.register_tcb(0, 10).expect("cap");
        assert_eq!(threads.spawn(worker_entry), Err(ThreadError::Abi(5)));
        assert_eq!(threads.state(ThreadId(0)), Ok(ThreadState::Ready));
    }

    #[test]
    fn kernel_threads_trang_thai_empty_ready_running_joined() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let config = ThreadConfig {
            cspace: 20,
            vspace: 35,
            ipc_frame: 12,
            ipc_va: 0,
            priority: 0,
        };
        let mut threads = KernelThreads::new(MockSys::default(), config);
        assert_eq!(
            threads.state(ThreadId(0)),
            Ok(ThreadState::Empty),
            "chưa cấp cap Tcb"
        );
        assert_eq!(
            threads.state(ThreadId(MAX_THREADS as u32)),
            Err(ThreadError::BadState)
        );
        threads.register_tcb(0, 10).expect("cap");
        assert_eq!(threads.state(ThreadId(0)), Ok(ThreadState::Ready));
        let id = threads.spawn(worker_entry).expect("spawn");
        assert_eq!(threads.state(id), Ok(ThreadState::Running));
        // Luồng con thoát ⇒ join trả mã, slot về `Joined`.
        exit_current(&mut MockSys::default(), id, 7).expect("exit");
        assert_eq!(threads.join(id), Ok(7));
        assert_eq!(threads.state(id), Ok(ThreadState::Joined));
        // Cấp lại được: `spawn` lần hai trên cùng slot ⇒ Running.
        let again = threads.spawn(worker_entry).expect("spawn lai");
        assert_eq!(again.index(), 0);
        assert_eq!(threads.state(again), Ok(ThreadState::Running));
    }

    #[test]
    fn kernel_threads_join_cho_wake_va_tra_exit_code() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let config = ThreadConfig {
            cspace: 20,
            vspace: 35,
            ipc_frame: 12,
            ipc_va: 0,
            priority: 0,
        };
        let mut threads = KernelThreads::new(MockSys::default(), config);
        threads.register_tcb(0, 10).expect("cap");
        let id = threads.spawn(worker_entry).expect("spawn");
        // Mô phỏng luồng con thoát trước khi cha join: cờ đã đặt ⇒ **không** cần Yield nào.
        let mut sys = MockSys::default();
        exit_current(&mut sys, id, 42).expect("exit");
        assert!(exit_done(id.index()));
        assert_eq!(threads.join(id), Ok(42));
        assert_eq!(threads.syscalls().yield_count, 0);
        assert_eq!(threads.state(id), Ok(ThreadState::Joined));
        // Join lần hai: slot đã nhả ⇒ BadState.
        assert_eq!(threads.join(id), Err(ThreadError::BadState));
    }

    /// **`KT-434`** — máy trạng thái **spawn → Running → con Exit → join** trên mock: cờ chưa đặt
    /// ⇒ `join` `Yield` **một** lần; lượt đó mô phỏng con chạy xong (ghi bảng) ⇒ join trả đúng.
    #[test]
    fn kernel_threads_join_yield_mot_luot_roi_tra_exit_code() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let config = ThreadConfig {
            cspace: 20,
            vspace: 35,
            ipc_frame: 12,
            ipc_va: 0,
            priority: 0,
        };
        let sys = MockSys {
            child_code: Some(0x2A),
            ..MockSys::default()
        };
        let mut threads = KernelThreads::new(sys, config);
        threads.register_tcb(0, 10).expect("cap");
        let id = threads.spawn(worker_entry).expect("spawn");
        assert_eq!(threads.state(id), Ok(ThreadState::Running));
        assert!(!exit_done(id.index()), "con chưa chạy ⇒ cờ chưa đặt");
        assert_eq!(threads.join(id), Ok(0x2A));
        assert_eq!(threads.syscalls().yield_count, 1, "đúng một lượt Yield");
        assert_eq!(threads.state(id), Ok(ThreadState::Joined));
        // Ca âm **có tên**: join hai lần trên cùng slot ⇒ BadState (không Deadlock, không treo).
        assert_eq!(threads.join(id), Err(ThreadError::BadState));
        assert_eq!(ThreadError::BadState.name(), "BadState");
    }

    /// **`KT-434`** — ca âm: slot **chưa spawn** (chưa cấp) ⇒ `BadState` ngay, không `Yield`.
    #[test]
    fn kernel_threads_join_slot_chua_spawn_tra_bad_state() {
        let config = ThreadConfig {
            cspace: 20,
            vspace: 35,
            ipc_frame: 12,
            ipc_va: 0,
            priority: 0,
        };
        let mut threads = KernelThreads::new(MockSys::default(), config);
        assert_eq!(threads.join(ThreadId::FIRST), Err(ThreadError::BadState));
        assert_eq!(threads.syscalls().yield_count, 0);
    }

    /// **`KT-434`** — `spawn` lại trên cùng slot **xoá** exit code/cờ của lần trước: join lần hai
    /// phải chờ lượt chạy **mới** của con, không đọc nhầm giá trị cũ.
    #[test]
    fn kernel_threads_spawn_lai_xoa_exit_code_cu() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let config = ThreadConfig {
            cspace: 20,
            vspace: 35,
            ipc_frame: 12,
            ipc_va: 0,
            priority: 0,
        };
        let mut threads = KernelThreads::new(MockSys::default(), config);
        threads.register_tcb(0, 10).expect("cap");
        let first = threads.spawn(worker_entry).expect("spawn 1");
        exit_current(&mut MockSys::default(), first, 5).expect("exit 1");
        assert_eq!(threads.join(first), Ok(5));
        let second = threads.spawn(worker_entry).expect("spawn 2");
        assert_eq!(second.index(), 0, "slot 0 cấp lại được");
        assert!(!exit_done(0), "cờ của lần spawn trước đã bị xoá");
        threads.syscalls_mut().child_code = Some(9);
        assert_eq!(threads.join(second), Ok(9));
    }

    #[test]
    fn kernel_threads_join_cham_tran_thi_deadlock() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let config = ThreadConfig {
            cspace: 20,
            vspace: 35,
            ipc_frame: 12,
            ipc_va: 0,
            priority: 0,
        };
        // Con **không bao giờ** chạy (mock không mô phỏng lượt): join chạm trần ⇒ Deadlock có tên.
        let mut threads = KernelThreads::new(MockSys::default(), config);
        threads.register_tcb(0, 10).expect("cap");
        threads.set_budget(3);
        let id = threads.spawn(worker_entry).expect("spawn");
        assert_eq!(threads.join(id), Err(ThreadError::Deadlock));
        assert_eq!(threads.syscalls().yield_count, 3);
        assert_eq!(ThreadError::Deadlock.name(), "Deadlock");
    }

    #[test]
    fn kernel_threads_bang_day_va_cap_sentinel() {
        let config = ThreadConfig {
            cspace: 20,
            vspace: 35,
            ipc_frame: 12,
            ipc_va: 0,
            priority: 0,
        };
        let mut threads = KernelThreads::new(MockSys::default(), config);
        assert_eq!(threads.register_tcb(0, 0xFFFF), Err(ThreadError::BadState));
        assert_eq!(threads.register_tcb(0, 0), Err(ThreadError::BadState));
        for slot in 0..MAX_THREADS {
            threads.register_tcb(slot, 10 + slot as u64).expect("cap");
        }
        assert_eq!(threads.register_tcb(0, 10), Err(ThreadError::NoSpace));
        for _ in 0..MAX_THREADS {
            threads.spawn(worker_entry).expect("spawn");
        }
        assert_eq!(
            threads.spawn(worker_entry).err(),
            Some(ThreadError::NoSpace)
        );
    }

    /// Hai task hợp tác chia sẻ **một** `Mutex`: tranh chấp thật (task A giữ khoá qua một lượt
    /// `Yield`, task B park rồi thử lại), join trả tổng đúng.
    struct Shared {
        total: Mutex,
    }

    /// Bit đánh dấu "đang giữ khoá" (giá trị payload nằm ở 31 bit thấp).
    const HOLDING: u32 = 0x8000_0000;

    fn coop_worker_a(ctx: &mut TaskCtx<'_, Shared>) -> CoopStep {
        // Giữ khoá qua một lượt: lượt 1 acquire, lượt 2 release.
        if ctx.state & HOLDING == 0 {
            match ctx.shared.total.try_acquire() {
                Ok(value) => {
                    ctx.state = HOLDING | value;
                    CoopStep::Yield
                }
                Err(ThreadError::WouldBlock) => {
                    let _ = ctx.futex.wait(ctx.shared.total.address(), 0);
                    CoopStep::Yield
                }
                Err(_) => CoopStep::Done(0),
            }
        } else {
            let next = (ctx.state & !HOLDING).wrapping_add(1);
            match ctx.shared.total.release(next, ctx.futex) {
                Ok(value) => CoopStep::Done(value),
                Err(_) => CoopStep::Done(next),
            }
        }
    }

    fn coop_worker_b(ctx: &mut TaskCtx<'_, Shared>) -> CoopStep {
        match ctx.shared.total.try_acquire() {
            Ok(value) => {
                let next = value + 1;
                match ctx.shared.total.release(next, ctx.futex) {
                    Ok(value) => CoopStep::Done(value),
                    Err(_) => CoopStep::Done(value),
                }
            }
            Err(ThreadError::WouldBlock) => {
                let _ = ctx.futex.wait(ctx.shared.total.address(), 0);
                CoopStep::Yield
            }
            Err(_) => CoopStep::Done(0),
        }
    }

    #[test]
    fn coop_hai_task_tranh_chap_va_join_tong() {
        let shared = Shared {
            total: Mutex::new(0),
        };
        let mut coop: Coop<Shared> = Coop::new();
        coop.spawn(coop_worker_a).expect("task a");
        coop.spawn(coop_worker_b).expect("task b");
        let mut futex = CoopFutex::new();
        let report = coop.run(&mut futex, &shared, 16).expect("run");
        assert_eq!(report.joined, 2);
        assert_eq!(report.values[0], Some(1));
        assert_eq!(report.values[1], Some(2));
        assert_eq!(shared.total.value(), 2);
        assert_eq!(report.turns, 2, "lượt 1 tranh chấp, lượt 2 xong");
        assert!(report.waits >= 1, "task B đã gặp tranh chấp");
    }

    fn never_progress(_ctx: &mut TaskCtx<'_, Shared>) -> CoopStep {
        CoopStep::Yield
    }

    #[test]
    fn coop_cham_tran_thi_deadlock_fail_closed() {
        let shared = Shared {
            total: Mutex::new(0),
        };
        let mut coop: Coop<Shared> = Coop::new();
        coop.spawn(never_progress).expect("task");
        let mut futex = CoopFutex::new();
        assert_eq!(coop.run(&mut futex, &shared, 8), Err(ThreadError::Deadlock));
        assert_eq!(coop.turns(), 8);
    }

    #[test]
    fn coop_bang_day_va_rong_tra_loi_dung() {
        let mut coop: Coop<Shared> = Coop::new();
        assert_eq!(
            coop.run(
                &mut CoopFutex::new(),
                &Shared {
                    total: Mutex::new(0)
                },
                4
            ),
            Err(ThreadError::BadState)
        );
        for _ in 0..MAX_TASKS {
            coop.spawn(never_progress).expect("task");
        }
        assert_eq!(coop.spawn(never_progress), Err(ThreadError::NoSpace));
    }

    /// Entry giả cho ca wire `Tcb.*` (không bao giờ chạy trên host).
    fn worker_entry() {}
}
