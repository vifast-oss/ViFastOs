// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-865`** — auth core: pairing **chỉ Local**, token registry (chỉ lưu hash SHA-256, actor,
//! profile/scope, TTL, revoke), actor suy từ token, audit mint/revoke qua cổng fail-closed
//! KT-866. `no_std + alloc`, 0 phụ thuộc, 0 `unsafe`.
//!
//! # Bất biến
//!
//! * **Chỉ `Actor::Local`** gọi được [`Gateway::pair_mint`]/[`Gateway::pair_revoke`] (đối chiếu
//!   `clients` của gateway; client mạng không bao giờ là Local). Không có action/query nào
//!   trên đường mạng mint/revoke token.
//! * Token = `vf1_` + 32 B entropy (RNG guest, KT-882) viết hex thường ⇒ 68 B. Registry **chỉ
//!   giữ** `SHA-256("vifast-token-v1" || token)`; plaintext chỉ nằm trong [`TokenGrant`] trả
//!   về Local một lần, `Debug` của nó bị che.
//! * Actor/profile/scope/hạn do guest cấp lúc mint; `Envelope`/query của client không tham
//!   gia. Mọi profile map ra `Actor::Remote(_)`/`Actor::Agent(_)` — **không bao giờ** `Local`.
//!   `Agent(1)` nội bộ được reserve (actor id bắt đầu từ 2).
//! * Tra cứu fail-closed: sai định dạng/không có/hết hạn (now ≥ expires) ⇒ `Err`; so sánh hash
//!   constant-time trên toàn bộ registry (không thoát sớm).
//! * Audit mint/revoke/hết hạn đi qua `Policy::record_audit` (KT-866): mint lỗi audit ⇒ **không**
//!   cấp token; revoke/hết hạn vẫn thu hồi/đóng kết nối (an toàn hơn) + policy read-only và
//!   `audited=false`/audit `token_expire` bị bỏ qua. Summary **không** chứa token/hash/entropy.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use vifast_ui_proto::{Actor, ClientId};

use crate::crypto::Sha256;
use crate::gateway::{AppBackend, Delivery, Gateway};
use crate::policy::{ActorScope, AuditEntry, AuditOutcome};

/// Tiền tố token v1 (ký tự an toàn cho HTTP header/subprotocol).
pub const TOKEN_PREFIX: &str = "vf1_";
/// Entropy tối thiểu của token (32 B = 256 bit).
pub const TOKEN_ENTROPY_BYTES: usize = 32;
/// Độ dài token v1: `vf1_` (4) + 64 hex.
pub const TOKEN_LEN: usize = 68;
/// Trần số token sống trong registry `[TK]`.
pub const MAX_TOKENS: usize = 8;
/// TTL mặc định cho Agent/Remote (10 Hz): 1 giờ `[TK]`.
pub const TOKEN_DEFAULT_TTL_TICKS: u64 = 36_000;
/// TTL ngắn cho pairing tạm (10 Hz): 10 giây `[TK]` (Local chọn ngắn hơn).
pub const TOKEN_SHORT_TTL_TICKS: u64 = 100;
/// Trần TTL (10 Hz): 24 giờ `[TK]`.
pub const TOKEN_MAX_TTL_TICKS: u64 = 864_000;
/// Domain separation của token hash (v1).
const TOKEN_HASH_DOMAIN: &[u8] = b"vifast-token-v1";

/// Profile quyền của token do Local chọn lúc mint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenProfile {
    /// Remote chỉ đọc (`ActorScope::remote_readonly`).
    RemoteReadOnly,
    /// Remote điều khiển (`ActorScope::remote_control`; phá huỷ vẫn cần Local Confirm).
    RemoteControl,
    /// Agent (`ActorScope::agent_default`).
    Agent,
}

impl TokenProfile {
    /// Toàn bộ profile (dùng cho test đối chiếu không có profile nào ra `Local`).
    pub const ALL: [TokenProfile; 3] = [
        TokenProfile::RemoteReadOnly,
        TokenProfile::RemoteControl,
        TokenProfile::Agent,
    ];

    /// Tên ngắn trong audit (không phải secret).
    pub const fn name(self) -> &'static str {
        match self {
            TokenProfile::RemoteReadOnly => "remote-ro",
            TokenProfile::RemoteControl => "remote-ctl",
            TokenProfile::Agent => "agent",
        }
    }

    /// Scope áp cho actor khi token được xác thực (một nguồn với `Policy`).
    pub fn scope(self) -> ActorScope {
        match self {
            TokenProfile::RemoteReadOnly => ActorScope::remote_readonly(),
            TokenProfile::RemoteControl => ActorScope::remote_control(),
            TokenProfile::Agent => ActorScope::agent_default(),
        }
    }

    /// Actor tương ứng; **không có** nhánh `Local`.
    pub const fn actor(self, actor_id: u32) -> Actor {
        match self {
            TokenProfile::RemoteReadOnly | TokenProfile::RemoteControl => Actor::Remote(actor_id),
            TokenProfile::Agent => Actor::Agent(actor_id),
        }
    }
}

/// Lỗi auth core (fail-closed; `slug` ổn định cho marker/chẩn đoán, không cấp phát).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthError {
    /// RNG callback trả lỗi/không đủ byte.
    NoEntropy,
    /// Entropy toàn 0 hoặc hash trùng token đang sống.
    WeakEntropy,
    /// Registry đã đủ [`MAX_TOKENS`] token sống (không evict token cũ).
    RegistryFull,
    /// TTL 0 hoặc vượt [`TOKEN_MAX_TTL_TICKS`].
    BadTtl,
    /// Token sai định dạng (`vf1_` + 64 hex thường).
    InvalidToken,
    /// Token đúng định dạng nhưng không có trong registry.
    UnknownToken,
    /// Token có trong registry nhưng `now >= expires_tick`.
    ExpiredToken,
    /// Cùng hash token đã tồn tại (RNG lặp ⇒ từ chối, không ghi đè actor).
    DuplicateToken,
    /// Client gọi mint/revoke không phải `Actor::Local`.
    NotLocal,
    /// Policy đang read-only (audit lỗi/tamper) ⇒ không cấp token.
    AuditReadOnly,
    /// Không có token với `token_id` này.
    UnknownTokenId,
}

impl AuthError {
    /// Tên ngắn cho marker (không dấu, không cấp phát).
    pub const fn slug(self) -> &'static str {
        match self {
            AuthError::NoEntropy => "no-entropy",
            AuthError::WeakEntropy => "weak-entropy",
            AuthError::RegistryFull => "registry-full",
            AuthError::BadTtl => "bad-ttl",
            AuthError::InvalidToken => "invalid-token",
            AuthError::UnknownToken => "unknown-token",
            AuthError::ExpiredToken => "expired-token",
            AuthError::DuplicateToken => "duplicate-token",
            AuthError::NotLocal => "not-local",
            AuthError::AuditReadOnly => "audit-read-only",
            AuthError::UnknownTokenId => "unknown-token-id",
        }
    }
}

/// Token vừa mint — **plaintext chỉ có ở đây**, trả về Local một lần; `Debug` bị che.
#[derive(Clone, PartialEq, Eq)]
pub struct TokenGrant {
    pub token: String,
    pub token_id: u64,
    pub actor: Actor,
    pub profile: TokenProfile,
    pub expires_tick: u64,
}

impl core::fmt::Debug for TokenGrant {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("TokenGrant")
            .field("token", &"<redacted>")
            .field("token_id", &self.token_id)
            .field("actor", &self.actor)
            .field("profile", &self.profile)
            .field("expires_tick", &self.expires_tick)
            .finish()
    }
}

/// Kết quả xác thực token (không chứa plaintext/hash).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolvedToken {
    pub token_id: u64,
    pub actor: Actor,
    pub profile: TokenProfile,
}

/// Bản ghi registry — **chỉ hash** token, không plaintext.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenRecord {
    pub token_id: u64,
    pub actor: Actor,
    pub profile: TokenProfile,
    pub created_tick: u64,
    pub expires_tick: u64,
    hash: [u8; 32],
}

/// Kết quả thu hồi token bởi Local (kèm `Delivery` để caller phát cho client còn sống).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenRevocation {
    pub token_id: u64,
    pub actor: Actor,
    pub profile: TokenProfile,
    /// `true` ⇔ audit `pair revoke` đã ghi thành công; `false` ⇒ policy đã read-only nhưng
    /// revoke vẫn có hiệu lực (an toàn hơn).
    pub audited: bool,
    pub deliveries: Vec<Delivery>,
}

/// SHA-256 domain-separated của token (giá trị registry lưu).
pub fn token_hash(token: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(TOKEN_HASH_DOMAIN);
    hasher.update(token.as_bytes());
    hasher.finish()
}

fn valid_token_format(token: &str) -> bool {
    let bytes = token.as_bytes();
    bytes.len() == TOKEN_LEN
        && token.starts_with(TOKEN_PREFIX)
        && bytes[TOKEN_PREFIX.len()..]
            .iter()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn format_token(entropy: &[u8; TOKEN_ENTROPY_BYTES]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut token = String::with_capacity(TOKEN_LEN);
    token.push_str(TOKEN_PREFIX);
    for byte in entropy {
        token.push(HEX[usize::from(byte >> 4)] as char);
        token.push(HEX[usize::from(byte & 0x0f)] as char);
    }
    token
}

fn ct_eq(left: &[u8; 32], right: &[u8; 32]) -> bool {
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

/// Registry token trong RAM (ephemeral theo boot, mất khi reboot).
pub struct AuthRegistry {
    tokens: Vec<TokenRecord>,
    next_token_id: u64,
}

impl Default for AuthRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl AuthRegistry {
    pub fn new() -> Self {
        Self {
            tokens: Vec::new(),
            next_token_id: 1,
        }
    }

    /// Số token đang sống (chưa hết hạn/chưa thu hồi).
    pub fn len(&self) -> usize {
        self.tokens.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tokens.is_empty()
    }

    /// Bản ghi theo `token_id` (Local/fixture dùng để kiểm).
    pub fn get(&self, token_id: u64) -> Option<&TokenRecord> {
        self.tokens.iter().find(|r| r.token_id == token_id)
    }

    /// Id các token đang sống (Local dùng để thu hồi tất cả).
    pub fn ids(&self) -> Vec<u64> {
        self.tokens.iter().map(|r| r.token_id).collect()
    }

    /// Cấp token mới từ 32 B entropy (caller lấy từ RNG guest); **chỉ lưu hash**.
    pub fn mint(
        &mut self,
        now_tick: u64,
        profile: TokenProfile,
        ttl_ticks: u64,
        entropy: &[u8; TOKEN_ENTROPY_BYTES],
    ) -> Result<TokenGrant, AuthError> {
        if ttl_ticks == 0 || ttl_ticks > TOKEN_MAX_TTL_TICKS {
            return Err(AuthError::BadTtl);
        }
        if self.tokens.len() >= MAX_TOKENS {
            return Err(AuthError::RegistryFull);
        }
        if entropy.iter().all(|&b| b == 0) {
            return Err(AuthError::WeakEntropy);
        }
        let token = format_token(entropy);
        let hash = token_hash(&token);
        if self.tokens.iter().any(|r| ct_eq(&r.hash, &hash)) {
            return Err(AuthError::DuplicateToken);
        }
        let token_id = self.next_token_id;
        let next_token_id = token_id.checked_add(1).ok_or(AuthError::RegistryFull)?;
        let actor_id = u32::try_from(token_id.checked_add(1).ok_or(AuthError::RegistryFull)?)
            .map_err(|_| AuthError::RegistryFull)?;
        let actor = profile.actor(actor_id);
        if matches!(actor, Actor::Local) {
            return Err(AuthError::InvalidToken);
        }
        let expires_tick = now_tick.saturating_add(ttl_ticks);
        self.tokens.push(TokenRecord {
            token_id,
            actor,
            profile,
            created_tick: now_tick,
            expires_tick,
            hash,
        });
        self.next_token_id = next_token_id;
        Ok(TokenGrant {
            token,
            token_id,
            actor,
            profile,
            expires_tick,
        })
    }

    /// Tra cứu token fail-closed (sai định dạng/không có/hết hạn ⇒ `Err`). Không tiêu thụ
    /// token; so sánh hash constant-time trên toàn bộ registry.
    pub fn resolve(&self, token: &str, now_tick: u64) -> Result<ResolvedToken, AuthError> {
        if !valid_token_format(token) {
            return Err(AuthError::InvalidToken);
        }
        let hash = token_hash(token);
        let mut found: Option<&TokenRecord> = None;
        for record in &self.tokens {
            if ct_eq(&record.hash, &hash) {
                found = Some(record);
            }
        }
        let Some(record) = found else {
            return Err(AuthError::UnknownToken);
        };
        if now_tick >= record.expires_tick {
            return Err(AuthError::ExpiredToken);
        }
        Ok(ResolvedToken {
            token_id: record.token_id,
            actor: record.actor,
            profile: record.profile,
        })
    }

    /// Thu hồi theo `token_id`; trả bản ghi đã gỡ (caller cần actor để đóng client).
    pub fn revoke(&mut self, token_id: u64) -> Option<TokenRecord> {
        let index = self.tokens.iter().position(|r| r.token_id == token_id)?;
        Some(self.tokens.remove(index))
    }

    /// Gỡ mọi token hết hạn tại `now_tick` (`now >= expires`) và trả danh sách để đóng client
    /// + audit; registry không giữ token hết hạn.
    pub fn expire(&mut self, now_tick: u64) -> Vec<TokenRecord> {
        let mut expired = Vec::new();
        let mut index = 0;
        while index < self.tokens.len() {
            if now_tick >= self.tokens[index].expires_tick {
                expired.push(self.tokens.remove(index));
            } else {
                index += 1;
            }
        }
        expired
    }
}

fn actor_display(actor: Actor) -> String {
    match actor {
        Actor::Local => String::from("local"),
        Actor::Remote(id) => format!("remote:{id}"),
        Actor::Agent(id) => format!("agent:{id}"),
        Actor::App(id) => format!("app:{id}"),
    }
}

fn is_local_client<B: AppBackend>(gateway: &Gateway<B>, client: ClientId) -> bool {
    gateway
        .clients
        .get(&client)
        .map(|state| matches!(state.actor, Actor::Local))
        .unwrap_or(false)
}

impl<B: AppBackend> Gateway<B> {
    /// **`KT-865`** — Local mint token (pairing). Chỉ client `Actor::Local` tồn tại trong
    /// gateway gọi được; entropy lấy từ `fill` (RNG guest do caller nối vào; trả `false` ⇒
    /// fail-closed). Audit `pair mint` đi qua `Policy::record_audit` (KT-866): lỗi ⇒ **không**
    /// cấp token, trả [`AuthError::AuditReadOnly`].
    pub fn pair_mint<F>(
        &mut self,
        local_client: ClientId,
        profile: TokenProfile,
        ttl_ticks: u64,
        fill: F,
    ) -> Result<TokenGrant, AuthError>
    where
        F: FnOnce(&mut [u8; TOKEN_ENTROPY_BYTES]) -> bool,
    {
        if !is_local_client(self, local_client) {
            return Err(AuthError::NotLocal);
        }
        if self.policy.audit_read_only().is_some() {
            return Err(AuthError::AuditReadOnly);
        }
        let mut entropy = [0u8; TOKEN_ENTROPY_BYTES];
        if !fill(&mut entropy) {
            self.audit_pair_denied(local_client, profile, ttl_ticks, "no_rng")?;
            return Err(AuthError::NoEntropy);
        }
        let grant = match self.auth.mint(self.now_tick, profile, ttl_ticks, &entropy) {
            Ok(grant) => grant,
            Err(error) => {
                self.audit_pair_denied(local_client, profile, ttl_ticks, error.slug())?;
                return Err(error);
            }
        };
        let summary = format!(
            "pair mint {} profile={} expires={}",
            actor_display(grant.actor),
            profile.name(),
            grant.expires_tick
        );
        let entry = AuditEntry {
            seq: self.seq,
            tick: self.now_tick,
            client: local_client,
            actor: Actor::Local,
            action_id: 0,
            node: None,
            summary,
            outcome: AuditOutcome::Allowed,
        };
        if self.policy.record_audit(entry).is_err() {
            let _ = self.auth.revoke(grant.token_id);
            return Err(AuthError::AuditReadOnly);
        }
        Ok(grant)
    }

    /// **`KT-865`** — Local thu hồi token: audit `pair revoke` (actor Local) + `token_revoke`
    /// (actor token) + đóng mọi kết nối của actor (lease/confirm nhả qua `disconnect`). Audit
    /// lỗi ⇒ vẫn thu hồi + policy read-only, `audited=false`.
    pub fn pair_revoke(
        &mut self,
        local_client: ClientId,
        token_id: u64,
    ) -> Result<TokenRevocation, AuthError> {
        if !is_local_client(self, local_client) {
            return Err(AuthError::NotLocal);
        }
        let Some(record) = self.auth.get(token_id).cloned() else {
            return Err(AuthError::UnknownTokenId);
        };
        let actor = record.actor;
        let profile = record.profile;
        let audited = self
            .policy
            .record_audit(AuditEntry {
                seq: self.seq,
                tick: self.now_tick,
                client: local_client,
                actor: Actor::Local,
                action_id: 0,
                node: None,
                summary: format!("pair revoke {} target={}", token_id, actor_display(actor)),
                outcome: AuditOutcome::Allowed,
            })
            .is_ok();
        let _ = self.auth.revoke(token_id);
        self.policy.remove_scope(actor);
        if audited {
            let _ = self.policy.record_audit(AuditEntry {
                seq: self.seq,
                tick: self.now_tick,
                client: 0,
                actor,
                action_id: 0,
                node: None,
                summary: format!("token_revoke target={}", actor_display(actor)),
                outcome: AuditOutcome::Allowed,
            });
        }
        let mut deliveries = Vec::new();
        let clients: Vec<ClientId> = self
            .clients
            .iter()
            .filter(|(_, state)| state.actor == actor)
            .map(|(client, _)| *client)
            .collect();
        for client in clients {
            deliveries.extend(self.disconnect(client));
        }
        Ok(TokenRevocation {
            token_id,
            actor,
            profile,
            audited,
            deliveries,
        })
    }

    /// **`KT-865`** — xác thực token tại `now_tick` của gateway và tạo client với actor từ
    /// token (scope theo profile). Token giả/hết hạn/không có ⇒ `Err`, không tạo client.
    pub fn connect_token(
        &mut self,
        token: &str,
    ) -> Result<(ClientId, Delivery, ResolvedToken), AuthError> {
        let resolved = self.auth.resolve(token, self.now_tick)?;
        if matches!(resolved.actor, Actor::Local) {
            return Err(AuthError::InvalidToken);
        }
        self.policy
            .set_scope(resolved.actor, resolved.profile.scope());
        let (client, delivery) = self.connect(resolved.actor);
        Ok((client, delivery, resolved))
    }

    /// Số token đang sống trong registry.
    pub fn token_count(&self) -> usize {
        self.auth.len()
    }

    /// Id token đang sống (Local thu hồi tất cả).
    pub fn token_ids(&self) -> Vec<u64> {
        self.auth.ids()
    }

    /// Client còn sống trong gateway (WS sweep sau khi token hết hạn/thu hồi).
    pub fn is_connected(&self, client: ClientId) -> bool {
        self.clients.contains_key(&client)
    }

    /// Registry chỉ đọc (test/chẩn đoán).
    pub fn auth(&self) -> &AuthRegistry {
        &self.auth
    }

    fn audit_pair_denied(
        &mut self,
        local_client: ClientId,
        profile: TokenProfile,
        ttl_ticks: u64,
        reason: &str,
    ) -> Result<(), AuthError> {
        let entry = AuditEntry {
            seq: self.seq,
            tick: self.now_tick,
            client: local_client,
            actor: Actor::Local,
            action_id: 0,
            node: None,
            summary: format!(
                "pair mint {} ttl={} reason={}",
                profile.name(),
                ttl_ticks,
                reason
            ),
            outcome: AuditOutcome::Rejected("pair_denied"),
        };
        self.policy
            .record_audit(entry)
            .map_err(|_| AuthError::AuditReadOnly)
    }

    /// Gọi từ `Gateway::tick`: token hết hạn bị gỡ, audit `token_expire` (actor token), quên
    /// scope + đóng mọi client của actor (lease/confirm nhả qua `disconnect`). Audit lỗi
    /// không chặn việc đóng (fail-safe) nhưng policy chuyển read-only.
    pub(crate) fn expire_tokens(&mut self, out: &mut Vec<Delivery>) {
        let expired = self.auth.expire(self.now_tick);
        for record in expired {
            let _ = self.policy.record_audit(AuditEntry {
                seq: self.seq,
                tick: self.now_tick,
                client: 0,
                actor: record.actor,
                action_id: 0,
                node: None,
                summary: format!("token_expire target={}", actor_display(record.actor)),
                outcome: AuditOutcome::Allowed,
            });
            self.policy.remove_scope(record.actor);
            let clients: Vec<ClientId> = self
                .clients
                .iter()
                .filter(|(_, state)| state.actor == record.actor)
                .map(|(client, _)| *client)
                .collect();
            for client in clients {
                out.extend(self.disconnect(client));
            }
        }
    }
}
