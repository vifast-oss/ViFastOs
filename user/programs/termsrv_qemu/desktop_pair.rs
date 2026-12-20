// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-865`** — pairing **chỉ Local** (phím native): Alt+P mint token Agent (TTL mặc định
//! 1 giờ), Alt+T mint token Remote read-only TTL ngắn (10 s), Alt+R thu hồi mọi token sống.
//! **`KT-865b`** — Alt+O mint token Remote read-only TTL mặc định (1 giờ) cho vai Remote
//! thường (spec §2.5: Local chọn loại actor + hạn; giữ nguyên Alt+P/T/R).
//!
//! Token lấy 32 B từ RNG guest (`termsrv_rng`/KT-882); vắng thiết bị ⇒ `fill` trả `false`
//! ⇒ auth fail-closed (không token, audit `Rejected("pair_denied")`), không fallback yếu.
//! Plaintext token chỉ in **một lần** trên dòng `# [LOCAL] pair mint …` (Local seat); không
//! vào audit/WS/cây/log `[UIGW]`. Phần còn lại (bỏ `?role=`, Web/CLI/harness) là `KT-865b`.

use super::*;

use vifast_rngsrv::FILL_TIMEOUT_NS;
use vifast_uigw_guest::{TokenProfile, TOKEN_DEFAULT_TTL_TICKS, TOKEN_SHORT_TTL_TICKS};

impl Desktop {
    /// Xử lý phím pairing của Local seat (native). Trả `true` nếu đã nuốt phím.
    pub(super) fn handle_pair_key(&mut self, bytes: &[u8]) -> bool {
        match bytes {
            [0x1b, b'p'] => {
                self.pair_mint(TokenProfile::Agent, TOKEN_DEFAULT_TTL_TICKS);
                true
            }
            [0x1b, b't'] => {
                self.pair_mint(TokenProfile::RemoteReadOnly, TOKEN_SHORT_TTL_TICKS);
                true
            }
            [0x1b, b'o'] => {
                self.pair_mint(TokenProfile::RemoteReadOnly, TOKEN_DEFAULT_TTL_TICKS);
                true
            }
            [0x1b, b'r'] => {
                self.pair_revoke_all();
                true
            }
            _ => false,
        }
    }

    /// Mint token từ RNG guest; `rng` vắng/hỏng ⇒ fail-closed (audit pair_denied).
    fn pair_mint(&mut self, profile: TokenProfile, ttl_ticks: u64) {
        let rng = self.rng.as_mut();
        let gw = &mut self.gw;
        let result = gw.pair_mint(profile, ttl_ticks, |buf| match rng {
            Some(rng) => rng
                .fill(buf, FILL_TIMEOUT_NS)
                .map(|n| n == buf.len())
                .unwrap_or(false),
            None => false,
        });
        match result {
            Ok(grant) => match grant.actor {
                Actor::Agent(id) => local_line!(
                    "pair mint id={} actor=agent:{} profile={} ttl={} token={}",
                    grant.token_id,
                    id,
                    grant.profile.name(),
                    ttl_ticks,
                    grant.token
                ),
                Actor::Remote(id) => local_line!(
                    "pair mint id={} actor=remote:{} profile={} ttl={} token={}",
                    grant.token_id,
                    id,
                    grant.profile.name(),
                    ttl_ticks,
                    grant.token
                ),
                Actor::Local => local_line!("pair fail profile={} reason=local", profile.name()),
                Actor::App(_) => {
                    local_line!("pair fail profile={} reason=app_forbidden", profile.name())
                }
            },
            Err(error) => {
                local_line!(
                    "pair fail profile={} reason={}",
                    profile.name(),
                    error.slug()
                );
            }
        }
        self.flush_gateway_out();
    }

    /// Thu hồi mọi token sống của Local; token hết hạn/thu hồi đóng WS + nhả lease (gateway).
    fn pair_revoke_all(&mut self) {
        let ids = self.gw.token_ids();
        let mut revoked = 0usize;
        let mut failed = 0usize;
        let mut unaudited = 0usize;
        for id in ids {
            match self.gw.pair_revoke(id) {
                Ok(true) => revoked += 1,
                Ok(false) => {
                    revoked += 1;
                    unaudited += 1;
                }
                Err(_) => failed += 1,
            }
        }
        local_line!(
            "pair revoke ok={} fail={} unaudited={}",
            revoked,
            failed,
            unaudited
        );
        self.flush_gateway_out();
    }
}
