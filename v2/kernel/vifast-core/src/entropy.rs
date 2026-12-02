// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-423d** — API entropy của `vifast-core`: [`EntropyPool`] **chỉ** cấp byte sau khi được
//! `seed` từ **dịch vụ `rngsrv`** qua đường **IPC** ([`EntropySource`] +
//! [`EndpointEntropySource`]).
//!
//! # Vì sao API này ở **core**, không ở driver
//!
//! `rngsrv` (`v2/user/rngsrv/`, U-mode) biết cách **lấy** byte từ thiết bị RNG; nó **không** được
//! quyết định "byte này có phải entropy không" cho toàn kernel, và cũng không được là nơi duy
//! nhất giữ trạng thái — nếu vậy mọi consumer (khoá, ASLR, `getrandom` tương lai) sẽ phụ thuộc
//! trực tiếp vào một driver phần cứng. Tách ở đây cho **một** hợp đồng: core **không** biết
//! virtio, **không** tự lấy entropy (`0 boot`), chỉ đóng gói [`EntropySource`] +
//! [`EntropyPool::seed_from`]; core `no_std`, `forbid(unsafe_code)`, không cấp phát (D2-17).
//!
//! # Đường lấy entropy: **IPC tới `rngsrv`** (`KT-423d`, `D2-274` R1)
//!
//! * [`EntropySource`] là **API đóng** duy nhất mà pool nhận seed. Impl sản phẩm là
//!   [`EndpointEntropySource`] — hàm `call` (kiểu [`EndpointCall`]) do tầng IPC/nền tảng cấp,
//!   gọi endpoint `rng` đã đăng ký với `namesrv` (`ns.vidl`) và trả số byte đã ghi.
//! * Chưa có `rngsrv`/endpoint ⇒ [`NoEntropySource`] trả [`EntropyError::Unavailable`] với
//!   **mã ABI `NotSupported 18`** ([`EntropyError::abi_code`]) — fail-closed, **không** `Ok` giả.
//! * Endpoint trả **ngắn** hơn yêu cầu ⇒ [`EntropyError::SourceShort`]; trả mã ABI khác ⇒
//!   [`EntropyError::SourceFailed`] (giữ mã gốc) — cả hai đều **không** seed pool.
//!
//! # Fail-closed
//!
//! - Chưa `seed` ⇒ [`EntropyError::NotSeeded`], `out` **không** bị ghi một byte nào.
//! - Seed quá ngắn (< [`ENTROPY_MIN_SEED_BYTES`]) ⇒ [`EntropyError::SeedTooShort`].
//! - Seed **suy biến** (mọi byte giống nhau — đúng dạng "thiết bị trả toàn 0") ⇒
//!   [`EntropyError::SeedDegenerate`]. Đây là lớp thứ hai: `rngsrv` đã có cổng chất lượng
//!   (cổng `entropy_ok` trong crate driver), nhưng API core **không** tin người gọi.
//!
//! # Hàm trộn: **không** phải CSPRNG đã được đánh giá
//!
//! Trạng thái 256 bit ([`ENTROPY_STATE_WORDS`] × 64 bit) + bộ đếm khối, mỗi khối 32 byte chạy
//! bốn vòng `SipRound` (ARX: cộng–quay–xor, cùng họ với SipHash) sau khi trộn bộ đếm vào
//! `state[0]`. Mục tiêu **đo được** của KT-418b là ba bất biến: (a) hai lần `fill` liên tiếp khác
//! nhau, (b) 4 KiB ra **không** có khối 8 byte lặp, (c) 64 KiB ra phủ đủ 256 giá trị byte — cả ba
//! có test host (`entropy_tests.rs`). **Nợ có tên**: khi kernel cần entropy **mật mã** (khoá dài
//! hạn, chống kẻ tấn công biết seed), thay hàm trộn bằng ChaCha20 (hoặc tương đương đã được đánh
//! giá) — việc đó **không** đổi hợp đồng `seed`/`fill` ở đây.
//!
//! # Tất định theo seed — có chủ đích
//!
//! Cùng seed ⇒ cùng dòng ra. Đây là điều kiện để test host tái lập được **và** để một lần boot
//! có thể phát lại (replay) khi điều tra lỗi. Không có tính chất này thì "hai lần chạy khác nhau"
//! không phân biệt được với "hàm trộn hỏng".

/// Số word 64 bit của trạng thái (256 bit).
pub const ENTROPY_STATE_WORDS: usize = 4;
/// Số byte seed **tối thiểu** — dưới ngưỡng này không đủ trạng thái để khởi động pool.
pub const ENTROPY_MIN_SEED_BYTES: usize = 32;
/// Số byte một lần **hỏi endpoint** `rngsrv` — đúng một mẫu 64 B (`rng::MAX_REQUEST_BYTES` là
/// 256, nhưng 64 B đủ đa dạng và vừa một reply IPC 10 word: 16 B inline + 48 B qua IPC buffer).
pub const ENTROPY_SEED_BYTES: usize = 64;
/// Số byte một khối ra (4 word).
pub const ENTROPY_BLOCK_BYTES: usize = ENTROPY_STATE_WORDS * 8;

/// Hằng khởi động trạng thái — "nothing up my sleeve" (chữ số của π), **không** phải khoá.
const INIT: [u64; ENTROPY_STATE_WORDS] = [
    0x243f_6a88_85a3_08d3,
    0x1319_8a2e_0370_7344,
    0xa409_3822_299f_31d0,
    0x082e_fa98_ec4e_6c89,
];

/// Mã lỗi của API entropy — **tên** để in evidence (D2-102).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntropyError {
    /// `fill` trước `seed`.
    NotSeeded,
    /// Seed ngắn hơn [`ENTROPY_MIN_SEED_BYTES`].
    SeedTooShort,
    /// Seed suy biến: mọi byte giống nhau (thiết bị trả toàn 0/0xff).
    SeedDegenerate,
    /// **Chưa có `rngsrv`/endpoint** (hoặc endpoint trả `NotSupported`) — mã ABI **18**.
    /// Fail-closed: không byte nào được coi là entropy; kernel phải coi entropy là **vắng**.
    Unavailable,
    /// Endpoint trả **ngắn** hơn số byte đã hỏi — không seed từ một mẫu cụt.
    SourceShort,
    /// Endpoint trả mã lỗi ABI khác `NotSupported` — giữ **mã gốc** để in evidence (D2-102).
    SourceFailed(u16),
}

impl EntropyError {
    /// Tên để in evidence (D2-102).
    pub const fn name(self) -> &'static str {
        match self {
            EntropyError::NotSeeded => "not_seeded",
            EntropyError::SeedTooShort => "seed_too_short",
            EntropyError::SeedDegenerate => "seed_degenerate",
            EntropyError::Unavailable => "entropy_unavailable",
            EntropyError::SourceShort => "source_short",
            EntropyError::SourceFailed(_) => "source_error",
        }
    }

    /// Mã ABI khi lỗi có nghĩa với caller ngoài core; `None` cho lỗi nội bộ của pool.
    ///
    /// `Unavailable` ⇒ `NotSupported (18)` (tra `spec/abi.toml` qua [`not_supported_code`], không
    /// chép số); `SourceFailed(code)` ⇒ đúng mã endpoint trả (giữ nguyên để điều tra).
    pub const fn abi_code(self) -> Option<u16> {
        match self {
            EntropyError::Unavailable => Some(not_supported_code()),
            EntropyError::SourceFailed(code) => Some(code),
            _ => None,
        }
    }
}

/// Mã ABI `NotSupported` **từ spec** (`spec/abi.toml [error]`, qua `crate::spec::ERRORS`) —
/// không chép tay 18 (`D2-11`).
const fn not_supported_code() -> u16 {
    let want = "NotSupported".as_bytes();
    let mut index = 0;
    while index < crate::spec::ERRORS.len() {
        let (name, code) = crate::spec::ERRORS[index];
        let got = name.as_bytes();
        if got.len() == want.len() {
            let mut at = 0;
            let mut same = true;
            while at < want.len() {
                if got[at] != want[at] {
                    same = false;
                    break;
                }
                at += 1;
            }
            if same {
                return code;
            }
        }
        index += 1;
    }
    0
}

/// **API đóng** để nạp seed vào [`EntropyPool`]: nguồn **duy nhất** là dịch vụ `rngsrv` (qua
/// [`EndpointEntropySource`]) hoặc một nguồn giả trong test host.
///
/// Core **không** biết virtio/MMIO/DMA: mọi thứ phần cứng nằm sau trait này. `fill` trả **số
/// byte đã ghi** (phải bằng `out.len()` ở đường thành công) hoặc [`EntropyError`] — impl nào trả
/// `Ok(n < out.len())` sẽ bị [`EntropyPool::seed_from`] đóng bằng
/// [`EntropyError::SourceShort`].
pub trait EntropySource {
    /// Ghi entropy vào `out`; trả số byte **thực** đã ghi.
    fn fill(&mut self, out: &mut [u8]) -> Result<usize, EntropyError>;
}

/// Hàm gọi endpoint `rng` do tầng IPC/nền tảng cấp: ghi entropy vào `out`, trả số byte đã ghi
/// hoặc **mã ABI** (`spec/abi.toml [error]`). `18` = `NotSupported` được ánh xạ thành
/// [`EntropyError::Unavailable`].
///
/// Vì sao `fn` (không phải trait object): core `no_std`, **không** `alloc`; một con trỏ hàm đủ để
/// `KT-423f` nối `Recv`/`Send` của U-mode IPC mà **không** thêm phụ thuộc hay `static` mới.
pub type EndpointCall = fn(&mut [u8]) -> Result<usize, u16>;

/// Nguồn entropy **sản phẩm**: gọi endpoint `rngsrv` qua hàm [`EndpointCall`].
///
/// Đây là impl của "impl gọi endpoint" trong DoD `KT-423d`: phần **0 boot** của task này chỉ chốt
/// hợp đồng (kiểu + ánh xạ lỗi + test host); `KT-423f` cấp `call` thật khi nối QEMU.
#[derive(Clone, Copy, Debug)]
pub struct EndpointEntropySource {
    call: EndpointCall,
}

impl EndpointEntropySource {
    /// Nguồn trên hàm `call` do tầng IPC cấp.
    pub const fn new(call: EndpointCall) -> Self {
        Self { call }
    }
}

impl EntropySource for EndpointEntropySource {
    fn fill(&mut self, out: &mut [u8]) -> Result<usize, EntropyError> {
        match (self.call)(out) {
            Ok(written) if written == out.len() => Ok(written),
            Ok(_) => Err(EntropyError::SourceShort),
            Err(code) if code == not_supported_code() => Err(EntropyError::Unavailable),
            Err(code) => Err(EntropyError::SourceFailed(code)),
        }
    }
}

/// Nguồn **vắng**: dùng khi kernel chưa có `rngsrv`/endpoint. Luôn trả
/// [`EntropyError::Unavailable`] (mã ABI `NotSupported 18`) — fail-closed, **không** `Ok` giả.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoEntropySource;

impl EntropySource for NoEntropySource {
    fn fill(&mut self, _out: &mut [u8]) -> Result<usize, EntropyError> {
        Err(EntropyError::Unavailable)
    }
}

/// `ENTROPY_SEED_BYTES` phải đủ dài cho `seed` — kiểm ở **compile time** (lệch hằng = lỗi build).
const _: () = assert!(ENTROPY_SEED_BYTES >= ENTROPY_MIN_SEED_BYTES);
const _: () = assert!(ENTROPY_SEED_BYTES > 0);

/// Ảnh chụp bộ đếm — đọc một lần, in từ dữ liệu (D2-102).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EntropyStats {
    /// Số byte của seed **hiện hành** (0 khi chưa seed).
    pub seeded_bytes: u64,
    /// Tổng số byte đã cấp qua [`EntropyPool::fill`].
    pub bytes_out: u64,
    /// Số lần `seed` **thành công** sau lần đầu (0 ⇒ chưa seed lại).
    pub reseeds: u64,
    /// Số khối 32 byte đã sinh.
    pub blocks: u64,
}

/// Pool entropy: trạng thái 256 bit + bộ đếm khối, **chỉ** cấp byte sau khi `seed`.
#[derive(Clone, Copy, Debug)]
pub struct EntropyPool {
    state: [u64; ENTROPY_STATE_WORDS],
    counter: u64,
    seeded: bool,
    seeded_bytes: u64,
    bytes_out: u64,
    reseeds: u64,
    blocks: u64,
}

impl Default for EntropyPool {
    fn default() -> Self {
        Self::new()
    }
}

impl EntropyPool {
    /// Pool **chưa** seed — `fill` sẽ trả [`EntropyError::NotSeeded`].
    pub const fn new() -> Self {
        Self {
            state: INIT,
            counter: 0,
            seeded: false,
            seeded_bytes: 0,
            bytes_out: 0,
            reseeds: 0,
            blocks: 0,
        }
    }

    /// `true` ⇔ đã `seed` thành công ít nhất một lần.
    pub const fn is_seeded(&self) -> bool {
        self.seeded
    }

    /// Nạp seed **thô** đã lấy từ nguồn (kiểm chất lượng lớp hai ở đây). Đường **sản phẩm** là
    /// [`Self::seed_from`] (endpoint `rngsrv`); hàm này chỉ dành cho nguồn đã có byte trong tay.
    /// Seed **sau cùng** thay thế seed trước (không cộng dồn).
    ///
    /// Fail-closed: quá ngắn ⇒ [`EntropyError::SeedTooShort`]; mọi byte giống nhau ⇒
    /// [`EntropyError::SeedDegenerate`]. Lỗi **không** đổi trạng thái đã có (pool đang seed vẫn
    /// dùng được với seed cũ — không tự làm hỏng mình vì một lần nạp sai).
    pub fn seed(&mut self, bytes: &[u8]) -> Result<(), EntropyError> {
        if bytes.len() < ENTROPY_MIN_SEED_BYTES {
            return Err(EntropyError::SeedTooShort);
        }
        let first = bytes[0];
        if bytes.iter().all(|byte| *byte == first) {
            return Err(EntropyError::SeedDegenerate);
        }
        let mut state = INIT;
        // Trộn từng khối 8 byte vào word tương ứng, rồi chạy một vòng trộn cho mỗi khối — seed
        // dài hơn 32 byte vẫn ảnh hưởng toàn bộ trạng thái (không cắt im lặng).
        for (index, chunk) in bytes.chunks(8).enumerate() {
            let mut word = [0u8; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            state[index % ENTROPY_STATE_WORDS] ^= u64::from_le_bytes(word);
            mix(&mut state);
        }
        // Bộ đếm khởi động từ seed để hai seed khác nhau không cùng dòng ra ở khối 0.
        let mut counter = 0u64;
        for chunk in bytes.chunks(8) {
            let mut word = [0u8; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            counter = counter.rotate_left(7) ^ u64::from_le_bytes(word);
        }
        self.state = state;
        self.counter = counter;
        self.seeded = true;
        self.seeded_bytes = bytes.len() as u64;
        if self.blocks > 0 || self.bytes_out > 0 {
            self.reseeds += 1;
        }
        Ok(())
    }

    /// Nạp seed **từ endpoint `rngsrv`** qua [`EntropySource`] (đường sản phẩm duy nhất —
    /// `KT-423d`).
    ///
    /// Hỏi đúng [`ENTROPY_SEED_BYTES`] byte; nguồn trả **ngắn** ⇒ [`EntropyError::SourceShort`],
    /// nguồn vắng ⇒ [`EntropyError::Unavailable`] (mã ABI `NotSupported 18`). Mọi lỗi **không**
    /// đổi trạng thái pool (pool đang seed vẫn dùng seed cũ — không tự làm hỏng mình).
    pub fn seed_from<S: EntropySource>(&mut self, source: &mut S) -> Result<(), EntropyError> {
        let mut seed = [0u8; ENTROPY_SEED_BYTES];
        let written = source.fill(&mut seed)?;
        if written != ENTROPY_SEED_BYTES {
            return Err(EntropyError::SourceShort);
        }
        self.seed(&seed)
    }

    /// Cấp `out.len()` byte. Chưa seed ⇒ [`EntropyError::NotSeeded`] và `out` **không** đổi.
    pub fn fill(&mut self, out: &mut [u8]) -> Result<(), EntropyError> {
        if !self.seeded {
            return Err(EntropyError::NotSeeded);
        }
        let mut written = 0usize;
        while written < out.len() {
            let block = self.next_block();
            let take = (out.len() - written).min(ENTROPY_BLOCK_BYTES);
            out[written..written + take].copy_from_slice(&block[..take]);
            written += take;
        }
        self.bytes_out += out.len() as u64;
        Ok(())
    }

    /// Ảnh chụp bộ đếm.
    pub const fn stats(&self) -> EntropyStats {
        EntropyStats {
            seeded_bytes: self.seeded_bytes,
            bytes_out: self.bytes_out,
            reseeds: self.reseeds,
            blocks: self.blocks,
        }
    }

    /// Sinh một khối 32 byte: trộn bộ đếm vào trạng thái rồi chạy bốn vòng `SipRound`.
    fn next_block(&mut self) -> [u8; ENTROPY_BLOCK_BYTES] {
        self.counter = self.counter.wrapping_add(1);
        self.state[0] ^= self.counter;
        self.state[1] ^= self.counter.rotate_left(32);
        for _ in 0..4 {
            mix(&mut self.state);
        }
        self.blocks += 1;
        let mut block = [0u8; ENTROPY_BLOCK_BYTES];
        for (index, word) in self.state.iter().enumerate() {
            block[index * 8..index * 8 + 8].copy_from_slice(&word.to_le_bytes());
        }
        block
    }
}

/// Một vòng trộn ARX 4 nhánh (cùng họ `SipRound` của SipHash) — xem đầu tệp về giới hạn.
fn mix(state: &mut [u64; ENTROPY_STATE_WORDS]) {
    state[0] = state[0].wrapping_add(state[1]);
    state[1] = state[1].rotate_left(13);
    state[1] ^= state[0];
    state[0] = state[0].rotate_left(32);
    state[2] = state[2].wrapping_add(state[3]);
    state[3] = state[3].rotate_left(16);
    state[3] ^= state[2];
    state[0] = state[0].wrapping_add(state[3]);
    state[3] = state[3].rotate_left(21);
    state[3] ^= state[0];
    state[2] = state[2].wrapping_add(state[1]);
    state[1] = state[1].rotate_left(17);
    state[1] ^= state[2];
    state[2] = state[2].rotate_left(32);
}

// ---------------------------------------------------------------------------------------------
// **KT-423d** — test host cho **đường seed qua endpoint** (`rngsrv`), 0 boot, 0 driver trong core.
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod endpoint_tests {
    use super::*;
    use core::sync::atomic::{AtomicUsize, Ordering};

    /// Mã ABI `NotSupported` **của spec** — test khẳng định đúng hợp đồng DoD `KT-423d`.
    const ABI_NOT_SUPPORTED: u16 = 18;

    /// Độ dài `out` mà endpoint **giả** nhận được ở lần gọi gần nhất (chứng minh `seed_from`
    /// hỏi đúng [`ENTROPY_SEED_BYTES`], không hỏi 0/ngắn).
    static LAST_REQUEST: AtomicUsize = AtomicUsize::new(0);

    /// Endpoint giả: dãy giả ngẫu nhiên tất định (LCG) — đa dạng, qua được `seed` của pool.
    fn fake_entropy(out: &mut [u8]) -> Result<usize, u16> {
        LAST_REQUEST.store(out.len(), Ordering::Relaxed);
        let mut state = 0x2545_f491_4f6c_dd1du64;
        for byte in out.iter_mut() {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            *byte = (state >> 33) as u8;
        }
        Ok(out.len())
    }

    /// Endpoint giả: rngsrv **vắng** — kernel trả `NotSupported (18)`.
    fn unavailable_endpoint(_out: &mut [u8]) -> Result<usize, u16> {
        Err(ABI_NOT_SUPPORTED)
    }

    /// Endpoint giả: lỗi ABI khác — `Timeout (16)`.
    fn timeout_endpoint(_out: &mut [u8]) -> Result<usize, u16> {
        Err(16)
    }

    /// Endpoint giả: trả **ngắn** hơn yêu cầu (một mẫu cụt).
    fn short_endpoint(out: &mut [u8]) -> Result<usize, u16> {
        Ok(out.len() - 1)
    }

    /// **Ca âm 1** — chưa có `rngsrv`: `seed_from` trả `Unavailable` (mã ABI **18**), pool **không**
    /// seed, `fill` vẫn đóng và `out` không bị ghi byte nào.
    #[test]
    fn khong_co_rngsrv_thi_pool_khong_seed_va_fill_van_dong() {
        let mut pool = EntropyPool::new();
        assert_eq!(
            pool.seed_from(&mut NoEntropySource),
            Err(EntropyError::Unavailable)
        );
        assert_eq!(
            EntropyError::Unavailable.abi_code(),
            Some(ABI_NOT_SUPPORTED)
        );
        assert_eq!(EntropyError::Unavailable.name(), "entropy_unavailable");
        assert!(!pool.is_seeded());
        let mut out = [0x5au8; 32];
        assert_eq!(pool.fill(&mut out), Err(EntropyError::NotSeeded));
        assert_eq!(out, [0x5au8; 32], "fill thất bại không được ghi vào out");

        // Endpoint trả `18` được ánh xạ thành `Unavailable` — **không** phải `SourceFailed(18)`.
        let mut endpoint = EndpointEntropySource::new(unavailable_endpoint);
        assert_eq!(
            pool.seed_from(&mut endpoint),
            Err(EntropyError::Unavailable)
        );
        assert_eq!(pool.stats().bytes_out, 0);
        assert!(!pool.is_seeded());
    }

    /// **Ca âm 2** — endpoint trả mã lỗi khác `18` ⇒ `SourceFailed(16)` (giữ mã gốc); endpoint trả
    /// **ngắn** ⇒ `SourceShort` — cả hai **không** seed pool, `seeded_bytes` vẫn 0.
    #[test]
    fn endpoint_loi_hoac_tra_ngan_thi_dong() {
        let mut pool = EntropyPool::new();
        let mut endpoint = EndpointEntropySource::new(timeout_endpoint);
        assert_eq!(
            pool.seed_from(&mut endpoint),
            Err(EntropyError::SourceFailed(16))
        );
        assert_eq!(EntropyError::SourceFailed(16).abi_code(), Some(16));
        assert_eq!(EntropyError::SourceFailed(16).name(), "source_error");
        assert!(!pool.is_seeded());
        assert_eq!(pool.stats().seeded_bytes, 0);

        let mut endpoint = EndpointEntropySource::new(short_endpoint);
        assert_eq!(
            pool.seed_from(&mut endpoint),
            Err(EntropyError::SourceShort)
        );
        assert!(!pool.is_seeded());
        assert_eq!(
            pool.stats().seeded_bytes,
            0,
            "mẫu cụt không được tính là seed"
        );
    }

    /// **Ca dương** — endpoint giả trả đúng 64 B: `seed_from` hỏi đúng [`ENTROPY_SEED_BYTES`],
    /// pool seed được, `fill` ra khác nhau; cùng endpoint ⇒ cùng dòng ra (tất định theo seed);
    /// seed lần hai ⇒ `reseeds = 1`.
    #[test]
    fn endpoint_gia_seed_duoc_va_fill_ra() {
        LAST_REQUEST.store(0, Ordering::Relaxed);
        let mut pool = EntropyPool::new();
        let mut endpoint = EndpointEntropySource::new(fake_entropy);
        assert_eq!(pool.seed_from(&mut endpoint), Ok(()));
        assert!(pool.is_seeded());
        assert_eq!(pool.stats().seeded_bytes, ENTROPY_SEED_BYTES as u64);
        assert_eq!(
            LAST_REQUEST.load(Ordering::Relaxed),
            ENTROPY_SEED_BYTES,
            "endpoint phải được hỏi đúng 64 B"
        );

        let mut first = [0u8; 64];
        let mut second = [0u8; 64];
        pool.fill(&mut first).expect("fill 1");
        pool.fill(&mut second).expect("fill 2");
        assert_ne!(first, second, "hai lần fill phải khác nhau");

        // Tất định theo seed: pool thứ hai nạp cùng endpoint ⇒ cùng dòng ra.
        let mut twin = EntropyPool::new();
        let mut endpoint = EndpointEntropySource::new(fake_entropy);
        twin.seed_from(&mut endpoint).expect("seed twin");
        let mut twin_out = [0u8; 64];
        twin.fill(&mut twin_out).expect("fill twin");
        assert_eq!(first, twin_out, "cùng seed ⇒ cùng dòng ra");

        // Seed lại từ endpoint ⇒ `reseeds` tăng (bộ đếm của pool, không phải của driver).
        let mut endpoint = EndpointEntropySource::new(fake_entropy);
        pool.seed_from(&mut endpoint).expect("seed lần 2");
        assert_eq!(pool.stats().reseeds, 1);
    }
}
