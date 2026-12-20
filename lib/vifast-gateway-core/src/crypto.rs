// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-865`** — API crypto công khai `no_std`, 0 cấp phát, 0 `unsafe`, dùng chung cho auth
//! core (token hash) và **`KT-866b`** (head/anchor/verifier: HMAC-SHA256 + SHA-256).
//!
//! Không nhân bản SHA-256: [`Sha256`] là chính engine `crate::sha256` (audit hash-chain
//! KT-847) được mở công khai; HMAC-SHA256 (RFC 2104) dựng trên cùng engine.
//!
//! # Hợp đồng public cho `KT-866b`
//!
//! - [`sha256`] — một lượt, `&[u8] -> [u8; 32]` (FIPS 180-4).
//! - [`Sha256`] — streaming: [`Sha256::new`], [`Sha256::update`], [`Sha256::finish`].
//! - [`hmac_sha256`] — `(key: &[u8], data: &[u8]) -> [u8; 32]` (RFC 2104, block 64 B, key dài
//!   hơn block bị băm trước theo RFC 2104 §2).
//! - [`hmac_sha256_parts`] — `(key: &[u8], parts: &[&[u8]]) -> [u8; 32]`: HMAC trên nhiều mảnh
//!   (header/anchor/payload) không cần cấp phát/ghép đệm; tương đương nối các mảnh.
//! - [`HmacSha256`] — streaming: [`HmacSha256::new`], [`HmacSha256::update`],
//!   [`HmacSha256::finish`].
//!
//! Vector kiểm: FIPS 180-4 ("abc", "abcdbcdec...") và RFC 4231 Test Case 1–4, 6, 7 trong
//! `lib/vifast-gateway-core/tests/kt865_auth.rs`. `KT-866b` KHÔNG được viết lại SHA-256/HMAC;
//! dùng các hàm/kiểu trên và thêm vector nếu cần.

pub use crate::sha256::Sha256;

/// Kích thước block của SHA-256 (HMAC, RFC 2104).
const HMAC_BLOCK: usize = 64;
const IPAD: u8 = 0x36;
const OPAD: u8 = 0x5c;

/// SHA-256 một lượt của `data` (FIPS 180-4).
pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hasher.finish()
}

/// HMAC-SHA256 streaming (RFC 2104) trên engine SHA-256 của repo.
pub struct HmacSha256 {
    inner: Sha256,
    outer: Sha256,
}

impl HmacSha256 {
    /// Khởi tạo HMAC với `key` (rỗng/ngắn được đệm 0; dài hơn 64 B bị băm trước).
    pub fn new(key: &[u8]) -> Self {
        let mut block = [0u8; HMAC_BLOCK];
        if key.len() > HMAC_BLOCK {
            let mut hasher = Sha256::new();
            hasher.update(key);
            block[..32].copy_from_slice(&hasher.finish());
        } else {
            block[..key.len()].copy_from_slice(key);
        }
        let mut ipad = [IPAD; HMAC_BLOCK];
        let mut opad = [OPAD; HMAC_BLOCK];
        for (out, key) in ipad.iter_mut().zip(block.iter()) {
            *out ^= *key;
        }
        for (out, key) in opad.iter_mut().zip(block.iter()) {
            *out ^= *key;
        }
        let mut inner = Sha256::new();
        inner.update(&ipad);
        let mut outer = Sha256::new();
        outer.update(&opad);
        Self { inner, outer }
    }

    /// Nạp thêm một mảnh thông điệp.
    pub fn update(&mut self, data: &[u8]) {
        self.inner.update(data);
    }

    /// Hoàn tất và trả HMAC-SHA256 32 B.
    pub fn finish(self) -> [u8; 32] {
        let inner_hash = self.inner.finish();
        let mut outer = self.outer;
        outer.update(&inner_hash);
        outer.finish()
    }
}

/// HMAC-SHA256 một lượt của `data` với `key`.
pub fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut mac = HmacSha256::new(key);
    mac.update(data);
    mac.finish()
}

/// HMAC-SHA256 trên nhiều mảnh `parts` (tương đương `hmac_sha256(key, parts.concat())`,
/// 0 cấp phát). Dùng cho head/anchor/verifier `KT-866b` (HMAC trên header + payload).
pub fn hmac_sha256_parts(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut mac = HmacSha256::new(key);
    for part in parts {
        mac.update(part);
    }
    mac.finish()
}
