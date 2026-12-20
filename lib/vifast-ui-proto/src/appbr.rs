// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-870`** (theo thiết kế `KT-869` / `D2-393`, §4.6) — protocol **app bridge v1**
//! user-space giữa app ngoài và Headless UI Gateway: wire riêng, không `.vidl`, không `spec/`,
//! không dùng `Envelope`/`ClientId`/`Lease` của UI protocol.
//!
//! # Khung dây (version riêng `APP_BRIDGE_VERSION = 1`)
//!
//! Mọi thông điệp = `version: uv` (= 1) + `tag: u8` + thân; toàn bộ nằm trong **một `Frame`
//! 4 KiB** (`APP_BRIDGE_MAX_FRAME`), vượt ⇒ `TooLarge` **trước** khi đọc. Hằng quota theo
//! `[TK]` KT-869: 16 node, 4096 B subtree, frame 4096 B, 30 patch/12 s, pending 8, dedupe 16,
//! heartbeat 50 tick; app v0.1 chỉ khai `FieldKind::Text` (`D2-393`).
//!
//! * `AppRequest` (app → gateway): `Register{manifest}` | `Patch{msg_id, ops}` |
//!   `ActionDone{action_id, ok}` | `Heartbeat{msg_id}` | `Close{msg_id}` |
//!   `Surrounding{session, node, cursor, text}`.
//! * `AppResponse` (gateway → app): `Registered{root, id_base, id_count, max_nodes, max_bytes,
//!   max_patch_rate}` | `Patched{msg_id, seq, versions}` | `Ok{msg_id}` |
//!   `Rejected{msg_id, code}`.
//! * `AppEvent` (gateway → app): `TreeUpsert`/`TreeRemove` (echo subtree, gồm parent version
//!   bump) | `Focus`/`Blur` | `Commit`/`Replace` | `Invoke` | `Revoked`.
//! * `AppManifest` gửi trong `Register` là **dữ liệu không tin cậy**, parse strict (đủ trường,
//!   đúng thứ tự, không đuôi thừa, trần riêng cho từng chuỗi/mảng, manifest ≤ 512 B) và
//!   [`validate_manifest`] kiểm ngữ nghĩa (charset, role/action/field/quota) ⇒ `AppRejectCode`.
//!
//! Mọi lỗi decode có tên (`AppRejectCode`) và **không panic** trên byte bất kỳ; hàm encode
//! không cấp phát ngoài `Vec` kết quả. `Actor::App(u32)` (tag 3 append-only) nằm ở `msg.rs` +
//! audit `audit_store.rs` — **không** thêm vào đường WS.

use alloc::string::String;
use alloc::vec::Vec;

use crate::codec::{DecodeError, Reader, Writer};
use crate::input::FieldKind;
use crate::msg::{NodeId, Role, Value};

/// Phiên bản protocol app bridge (riêng `PROTOCOL_VERSION` của UI).
pub const APP_BRIDGE_VERSION: u16 = 1;
/// Magic 2 byte đầu khung app bridge (`AP`-style): bảo đảm byte `Envelope` UI (mở đầu bằng
/// `PROTOCOL_VERSION = 1`) **không bao giờ** parse thành message app bridge, kể cả khi trùng
/// tình cờ tag/trường (`T-869-C4`).
pub const APP_BRIDGE_MAGIC: [u8; 2] = [0xa7, 0x50];
/// Phiên bản manifest hiện hành.
pub const APP_MANIFEST_VERSION: u16 = 1;
/// Số app instance sống tối đa v0.1 `[TK]` (§4.6).
pub const APP_MAX_INSTANCES: usize = 1;
/// Trần khung payload bridge (một `Frame` 4 KiB) `[TK]`.
pub const APP_BRIDGE_MAX_FRAME: usize = 4096;
/// Trần byte manifest đã mã hoá `[TK]`.
pub const APP_MANIFEST_MAX: usize = 512;
/// Trần tổng số node trong subtree app (kể cả root) `[TK]`.
pub const APP_MAX_NODES: u32 = 16;
/// Trần tổng byte subtree app `[TK]`.
pub const APP_MAX_NODE_BYTES: u32 = 4096;
/// Trần số op trong một `Patch` `[TK]`.
pub const APP_MAX_OPS_PER_PATCH: usize = 16;
/// Trần số pair `(node, version)` trong `AppResponse::Patched`.
pub const APP_MAX_VERSIONS: usize = 32;
/// Trần patch / cửa sổ `[TK]`.
pub const APP_MAX_PATCH_RATE: u32 = 30;
/// Cửa sổ rate (tick 10 Hz): 12 s `[TK]`.
pub const APP_PATCH_WINDOW_TICKS: u64 = 120;
/// Hạn heartbeat (tick 10 Hz): 50 tick = 5 s `[TK]`.
pub const APP_HEARTBEAT_DEADLINE: u64 = 50;
/// Trần pending action (Invoke) mỗi app `[TK]`.
pub const APP_MAX_PENDING_ACTIONS: usize = 8;
/// Số `msg_id` gần nhất nhớ để khử trùng lặp `[TK]`.
pub const APP_DEDUPE_PER_APP: usize = 16;
/// Trần số role trong manifest `[TK]`.
pub const APP_MAX_ROLES: usize = 8;
/// Trần số action trong manifest `[TK]`.
pub const APP_MAX_ACTIONS: usize = 8;
/// Trần số field kind trong manifest `[TK]`.
pub const APP_MAX_FIELDS: usize = 4;
/// Trần action trên một node `[TK]`.
pub const APP_MAX_ACTIONS_PER_NODE: usize = 8;
/// Trần byte `label` node `[TK]`.
pub const APP_LABEL_MAX: usize = 64;
/// Trần byte `Value::Text` của node `[TK]`.
pub const APP_TEXT_MAX: usize = 256;
/// Trần byte tên action `[TK]`.
pub const APP_ACTION_NAME_MAX: usize = 16;
/// Trần byte `app_id` `[TK]`.
pub const APP_APP_ID_MAX: usize = 24;
/// Trần byte `title` `[TK]`.
pub const APP_TITLE_MAX: usize = 32;
/// Trần byte `entry` (tên tệp ELF app) `[TK]`.
pub const APP_ENTRY_MAX: usize = 24;
/// Trần byte `Surrounding.text` (vùng quanh con trỏ, không toàn buffer) `[TK]`.
pub const APP_SURROUNDING_MAX: usize = 64;
/// Hằng byte cố định mỗi node khi tính quota subtree `[TK]` (KT-869 §3.2).
pub const APP_NODE_BASE_BYTES: u32 = 24;

/// Mã từ chối app bridge (tên ổn định; map 1-1 sang audit reject code `app_*` append-only).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppRejectCode {
    /// `version`/`manifest_version` khác 1.
    BadVersion,
    /// Khung hỏng/thiếu/thừa/sai tag/UTF-8/trùng/giá trị không hợp lệ ở lớp hình thức.
    BadMessage,
    /// Vượt trần trường/mảng/khung/manifest.
    TooLarge,
    /// Kênh chưa/không còn instance (đã đóng/đã gỡ).
    NotRegistered,
    /// Kênh đang có instance sống.
    AlreadyRegistered,
    /// Đã có `APP_MAX_INSTANCES` app sống.
    Busy,
    /// Manifest sai ngữ nghĩa (charset/role/action/field/quota 0/trùng).
    BadManifest,
    /// Manifest xin quota > trần toàn cục.
    QuotaTooHigh,
    /// Chạm node/parent/id ngoài block/subtree được cấp.
    OutOfScope,
    /// Thao tác bị cấm trong subtree (root/re-parent/role/action/leaf/field kind…).
    Forbidden,
    /// Node không tồn tại trong subtree.
    UnknownNode,
    /// `expected_version` sai (hoặc `None` trên node đã có); `current` là version hiện tại.
    VersionMismatch { current: u64 },
    /// Vượt trần node subtree.
    QuotaNodes,
    /// Vượt trần byte subtree.
    QuotaBytes,
    /// Vượt 30 patch / 120 tick.
    RateLimited,
    /// Instance đã bị thu hồi (revoke).
    Revoked,
    /// Surrounding/Session không khớp focus hiện hành.
    NotFocused,
    /// Loại field/action không hỗ trợ ở v0.1.
    Unsupported,
    /// `ActionDone` cho invoke không pending/của app khác/đã dùng.
    UnknownPending,
}

impl AppRejectCode {
    /// Mã wire ổn định (append-only).
    pub const fn code(self) -> u8 {
        match self {
            AppRejectCode::BadVersion => 0,
            AppRejectCode::BadMessage => 1,
            AppRejectCode::TooLarge => 2,
            AppRejectCode::NotRegistered => 3,
            AppRejectCode::AlreadyRegistered => 4,
            AppRejectCode::Busy => 5,
            AppRejectCode::BadManifest => 6,
            AppRejectCode::QuotaTooHigh => 7,
            AppRejectCode::OutOfScope => 8,
            AppRejectCode::Forbidden => 9,
            AppRejectCode::UnknownNode => 10,
            AppRejectCode::VersionMismatch { .. } => 11,
            AppRejectCode::QuotaNodes => 12,
            AppRejectCode::QuotaBytes => 13,
            AppRejectCode::RateLimited => 14,
            AppRejectCode::Revoked => 15,
            AppRejectCode::NotFocused => 16,
            AppRejectCode::Unsupported => 17,
            AppRejectCode::UnknownPending => 18,
        }
    }

    /// Tên Pascal ổn định (marker/test).
    pub const fn name(self) -> &'static str {
        match self {
            AppRejectCode::BadVersion => "BadVersion",
            AppRejectCode::BadMessage => "BadMessage",
            AppRejectCode::TooLarge => "TooLarge",
            AppRejectCode::NotRegistered => "NotRegistered",
            AppRejectCode::AlreadyRegistered => "AlreadyRegistered",
            AppRejectCode::Busy => "Busy",
            AppRejectCode::BadManifest => "BadManifest",
            AppRejectCode::QuotaTooHigh => "QuotaTooHigh",
            AppRejectCode::OutOfScope => "OutOfScope",
            AppRejectCode::Forbidden => "Forbidden",
            AppRejectCode::UnknownNode => "UnknownNode",
            AppRejectCode::VersionMismatch { .. } => "VersionMismatch",
            AppRejectCode::QuotaNodes => "QuotaNodes",
            AppRejectCode::QuotaBytes => "QuotaBytes",
            AppRejectCode::RateLimited => "RateLimited",
            AppRejectCode::Revoked => "Revoked",
            AppRejectCode::NotFocused => "NotFocused",
            AppRejectCode::Unsupported => "Unsupported",
            AppRejectCode::UnknownPending => "UnknownPending",
        }
    }

    /// Mã audit reject (`REJECT_CODES`, append-only sau index 14) tương ứng.
    pub const fn slug(self) -> &'static str {
        match self {
            AppRejectCode::BadVersion => "app_bad_version",
            AppRejectCode::BadMessage => "app_bad_message",
            AppRejectCode::TooLarge => "app_too_large",
            AppRejectCode::NotRegistered => "app_not_registered",
            AppRejectCode::AlreadyRegistered => "app_already_registered",
            AppRejectCode::Busy => "app_busy",
            AppRejectCode::BadManifest => "app_bad_manifest",
            AppRejectCode::QuotaTooHigh => "app_quota_too_high",
            AppRejectCode::OutOfScope => "app_out_of_scope",
            AppRejectCode::Forbidden => "app_forbidden",
            AppRejectCode::UnknownNode => "app_unknown_node",
            AppRejectCode::VersionMismatch { .. } => "app_version_mismatch",
            AppRejectCode::QuotaNodes => "app_quota_nodes",
            AppRejectCode::QuotaBytes => "app_quota_bytes",
            AppRejectCode::RateLimited => "app_rate_limited",
            AppRejectCode::Revoked => "app_revoked",
            AppRejectCode::NotFocused => "app_not_focused",
            AppRejectCode::Unsupported => "app_unsupported",
            AppRejectCode::UnknownPending => "app_unknown_pending",
        }
    }

    fn from_wire(code: u8, current: u64) -> Option<Self> {
        Some(match code {
            0 => AppRejectCode::BadVersion,
            1 => AppRejectCode::BadMessage,
            2 => AppRejectCode::TooLarge,
            3 => AppRejectCode::NotRegistered,
            4 => AppRejectCode::AlreadyRegistered,
            5 => AppRejectCode::Busy,
            6 => AppRejectCode::BadManifest,
            7 => AppRejectCode::QuotaTooHigh,
            8 => AppRejectCode::OutOfScope,
            9 => AppRejectCode::Forbidden,
            10 => AppRejectCode::UnknownNode,
            11 => AppRejectCode::VersionMismatch { current },
            12 => AppRejectCode::QuotaNodes,
            13 => AppRejectCode::QuotaBytes,
            14 => AppRejectCode::RateLimited,
            15 => AppRejectCode::Revoked,
            16 => AppRejectCode::NotFocused,
            17 => AppRejectCode::Unsupported,
            18 => AppRejectCode::UnknownPending,
            _ => return None,
        })
    }
}

/// Lý do gateway thu hồi app (không chứa secret).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppRevokeReason {
    LocalRevoke,
    Quota,
    Policy,
}

impl AppRevokeReason {
    pub const fn code(self) -> u8 {
        match self {
            AppRevokeReason::LocalRevoke => 0,
            AppRevokeReason::Quota => 1,
            AppRevokeReason::Policy => 2,
        }
    }
    pub const fn name(self) -> &'static str {
        match self {
            AppRevokeReason::LocalRevoke => "local",
            AppRevokeReason::Quota => "quota",
            AppRevokeReason::Policy => "policy",
        }
    }
    fn from_code(c: u8) -> Option<Self> {
        match c {
            0 => Some(AppRevokeReason::LocalRevoke),
            1 => Some(AppRevokeReason::Quota),
            2 => Some(AppRevokeReason::Policy),
            _ => None,
        }
    }
}

/// Manifest app tự khai trong `Register` — **không tin cậy**, parse/validate strict.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppManifest {
    pub manifest_version: u16,
    pub app_id: String,
    pub title: String,
    pub entry: String,
    pub roles: Vec<Role>,
    pub actions: Vec<(Role, String)>,
    pub fields: Vec<FieldKind>,
    pub max_nodes: u32,
    pub max_bytes: u32,
    pub max_patch_rate: u32,
}

/// Node app gửi/ nhận: phản chiếu của gateway; `children`/`version` do gateway quản lý (không
/// nằm trên wire của `Upsert`; version trả trong `Patched.versions`/echo `TreeUpsert`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppNode {
    pub id: NodeId,
    pub parent: Option<NodeId>,
    pub role: Role,
    pub label: Option<String>,
    pub value: Value,
    pub actions: Vec<String>,
    pub state: u32,
    pub field_kind: Option<FieldKind>,
}

/// Một biến đổi trong `Patch` (đơn điệu, áp nguyên khối).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppOp {
    Upsert {
        node: AppNode,
        expected_version: Option<u64>,
    },
    Remove {
        id: NodeId,
        expected_version: Option<u64>,
    },
}

/// Yêu cầu app → gateway.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppRequest {
    Register {
        manifest: AppManifest,
    },
    Patch {
        msg_id: u64,
        ops: Vec<AppOp>,
    },
    ActionDone {
        action_id: u64,
        ok: bool,
    },
    Heartbeat {
        msg_id: u64,
    },
    Close {
        msg_id: u64,
    },
    Surrounding {
        session: u64,
        node: NodeId,
        cursor: u32,
        text: String,
    },
}

/// Phản hồi gateway → app (một reply cho mỗi request).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppResponse {
    Registered {
        root: NodeId,
        id_base: NodeId,
        id_count: u32,
        max_nodes: u32,
        max_bytes: u32,
        max_patch_rate: u32,
    },
    Patched {
        msg_id: u64,
        seq: u64,
        versions: Vec<(NodeId, u64)>,
    },
    Ok {
        msg_id: u64,
    },
    Rejected {
        msg_id: u64,
        code: AppRejectCode,
    },
}

/// Sự kiện gateway → app (kênh `evt`, đọc bất đồng bộ).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppEvent {
    TreeUpsert {
        seq: u64,
        node: AppNode,
    },
    TreeRemove {
        seq: u64,
        id: NodeId,
    },
    Focus {
        session: u64,
        node: NodeId,
        field_kind: FieldKind,
    },
    Blur {
        session: u64,
    },
    Commit {
        session: u64,
        node: NodeId,
        text: String,
    },
    Replace {
        session: u64,
        node: NodeId,
        start: u32,
        end: u32,
        text: String,
    },
    Invoke {
        action_id: u64,
        node: NodeId,
        name: String,
        arg: Value,
    },
    Revoked {
        reason: AppRevokeReason,
    },
}

/// Vai trò app được phép khai v0.1 (không `Root`/`Window`/`Terminal`/`Unknown`).
pub const fn is_app_role(role: Role) -> bool {
    matches!(
        role,
        Role::Label | Role::List | Role::ListItem | Role::Button | Role::TextField | Role::Group
    )
}

/// Kiểm ngữ nghĩa manifest (strict, không tin cậy). Trả `BadVersion`/`BadManifest`/`QuotaTooHigh`.
pub fn validate_manifest(m: &AppManifest) -> Result<(), AppRejectCode> {
    if m.manifest_version != APP_MANIFEST_VERSION {
        return Err(AppRejectCode::BadVersion);
    }
    if m.app_id.is_empty()
        || m.app_id.len() > APP_APP_ID_MAX
        || !m
            .app_id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
    {
        return Err(AppRejectCode::BadManifest);
    }
    if m.title.is_empty()
        || m.title.len() > APP_TITLE_MAX
        || m.title.chars().any(|c| c.is_control())
    {
        return Err(AppRejectCode::BadManifest);
    }
    if m.entry.is_empty()
        || m.entry.len() > APP_ENTRY_MAX
        || !m
            .entry
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_')
        || m.entry == "."
        || m.entry == ".."
    {
        return Err(AppRejectCode::BadManifest);
    }
    if m.roles.is_empty() || m.roles.len() > APP_MAX_ROLES {
        return Err(AppRejectCode::BadManifest);
    }
    for (i, r) in m.roles.iter().enumerate() {
        if !is_app_role(*r) || m.roles[..i].contains(r) {
            return Err(AppRejectCode::BadManifest);
        }
    }
    if m.actions.len() > APP_MAX_ACTIONS {
        return Err(AppRejectCode::BadManifest);
    }
    for (i, (role, name)) in m.actions.iter().enumerate() {
        if !m.roles.contains(role)
            || !valid_action_name(name)
            || m.actions[..i].iter().any(|(r, n)| r == role && n == name)
        {
            return Err(AppRejectCode::BadManifest);
        }
    }
    if m.fields.len() > APP_MAX_FIELDS {
        return Err(AppRejectCode::BadManifest);
    }
    for (i, f) in m.fields.iter().enumerate() {
        // `D2-393` (v0.1): app ngoài chỉ khai `FieldKind::Text`; Password/Url/Number chỉ cho
        // field hệ thống.
        if *f != FieldKind::Text || m.fields[..i].contains(f) {
            return Err(AppRejectCode::BadManifest);
        }
    }
    let has_text_field = m.roles.contains(&Role::TextField);
    if has_text_field {
        if m.fields != [FieldKind::Text] {
            return Err(AppRejectCode::BadManifest);
        }
    } else if !m.fields.is_empty() {
        return Err(AppRejectCode::BadManifest);
    }
    if m.max_nodes == 0 {
        return Err(AppRejectCode::BadManifest);
    }
    if m.max_nodes > APP_MAX_NODES {
        return Err(AppRejectCode::QuotaTooHigh);
    }
    if m.max_bytes == 0 {
        return Err(AppRejectCode::BadManifest);
    }
    if m.max_bytes > APP_MAX_NODE_BYTES {
        return Err(AppRejectCode::QuotaTooHigh);
    }
    if m.max_patch_rate == 0 {
        return Err(AppRejectCode::BadManifest);
    }
    if m.max_patch_rate > APP_MAX_PATCH_RATE {
        return Err(AppRejectCode::QuotaTooHigh);
    }
    Ok(())
}

impl AppManifest {
    /// Xem [`validate_manifest`].
    pub fn validate(&self) -> Result<(), AppRejectCode> {
        validate_manifest(self)
    }
}

fn valid_action_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= APP_ACTION_NAME_MAX
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// Byte của một node theo công thức quota KT-869 §3.2:
/// `24 + len(label) + Σ(len(action)+2) + value_bytes` (Text = len, Int = 8, Bool = 1, None = 0).
pub fn node_bytes(node: &AppNode) -> Option<u32> {
    let mut total: u64 = u64::from(APP_NODE_BASE_BYTES);
    if let Some(label) = &node.label {
        total += label.len() as u64;
    }
    for action in &node.actions {
        total = total.checked_add(action.len() as u64 + 2)?;
    }
    total = total.checked_add(match &node.value {
        Value::None => 0,
        Value::Bool(_) => 1,
        Value::Int(_) => 8,
        Value::Text(text) => text.len() as u64,
    })?;
    u32::try_from(total).ok()
}

fn map_err(e: DecodeError) -> AppRejectCode {
    match e {
        DecodeError::Truncated
        | DecodeError::BadUtf8
        | DecodeError::BadTag(_)
        | DecodeError::Trailing
        | DecodeError::Overflow => AppRejectCode::BadMessage,
        DecodeError::TooLong => AppRejectCode::TooLarge,
        DecodeError::BadVersion(_) => AppRejectCode::BadVersion,
    }
}

fn map_manifest_err(e: DecodeError) -> AppRejectCode {
    match e {
        DecodeError::TooLong => AppRejectCode::BadManifest,
        DecodeError::BadVersion(_) => AppRejectCode::BadVersion,
        _ => AppRejectCode::BadManifest,
    }
}

fn map_len_err(e: DecodeError) -> AppRejectCode {
    match e {
        DecodeError::TooLong => AppRejectCode::TooLarge,
        other => map_err(other),
    }
}

const HEADER_LEN: usize = 4;

fn open_frame(bytes: &[u8]) -> Result<Reader<'_>, AppRejectCode> {
    if bytes.len() > APP_BRIDGE_MAX_FRAME {
        return Err(AppRejectCode::TooLarge);
    }
    if bytes.len() < 2 {
        return Err(AppRejectCode::BadMessage);
    }
    if bytes[..2] != APP_BRIDGE_MAGIC {
        return Err(AppRejectCode::BadMessage);
    }
    if bytes.len() < HEADER_LEN {
        return Err(AppRejectCode::BadMessage);
    }
    let version = u16::from_le_bytes([bytes[2], bytes[3]]);
    if version != APP_BRIDGE_VERSION {
        return Err(AppRejectCode::BadVersion);
    }
    Ok(Reader::new(&bytes[HEADER_LEN..]))
}

fn write_header(w: &mut Writer) {
    w.u8(APP_BRIDGE_MAGIC[0]);
    w.u8(APP_BRIDGE_MAGIC[1]);
    w.u8(APP_BRIDGE_VERSION as u8);
    w.u8((APP_BRIDGE_VERSION >> 8) as u8);
}

fn w_value(w: &mut Writer, v: &Value) {
    match v {
        Value::None => w.u8(0),
        Value::Text(s) => {
            w.u8(1);
            w.str(s);
        }
        Value::Int(i) => {
            w.u8(2);
            w.iv(*i);
        }
        Value::Bool(b) => {
            w.u8(3);
            w.bool(*b);
        }
    }
}

fn r_value(r: &mut Reader) -> Result<Value, AppRejectCode> {
    match r.u8().map_err(map_err)? {
        0 => Ok(Value::None),
        1 => Ok(Value::Text(
            r.str_bounded(APP_TEXT_MAX).map_err(map_len_err)?,
        )),
        2 => Ok(Value::Int(r.iv().map_err(map_err)?)),
        3 => Ok(Value::Bool(r.bool().map_err(map_err)?)),
        _ => Err(AppRejectCode::BadMessage),
    }
}

fn w_node(w: &mut Writer, n: &AppNode) {
    w.uv(u64::from(n.id));
    w.opt_uv(n.parent.map(u64::from));
    w.uv(u64::from(n.role.code()));
    match &n.label {
        None => w.u8(0),
        Some(label) => {
            w.u8(1);
            w.str(label);
        }
    }
    w_value(w, &n.value);
    w.uv(n.actions.len() as u64);
    for a in &n.actions {
        w.str(a);
    }
    w.uv(u64::from(n.state));
    match n.field_kind {
        None => w.u8(0),
        Some(kind) => {
            w.u8(1);
            w.u8(kind.code());
        }
    }
}

fn r_node(r: &mut Reader) -> Result<AppNode, AppRejectCode> {
    let id = r.u32v().map_err(map_err)?;
    let parent = match r.bool().map_err(map_err)? {
        true => Some(r.u32v().map_err(map_err)?),
        false => None,
    };
    let role = Role::from_code(r.u16v().map_err(map_err)?);
    let label = match r.u8().map_err(map_err)? {
        0 => None,
        1 => Some(r.str_bounded(APP_LABEL_MAX).map_err(map_len_err)?),
        _ => return Err(AppRejectCode::BadMessage),
    };
    let value = r_value(r)?;
    let action_count = r
        .vec_len_bounded(APP_MAX_ACTIONS_PER_NODE)
        .map_err(map_len_err)?;
    let mut actions = Vec::new();
    for _ in 0..action_count {
        actions.push(r.str_bounded(APP_ACTION_NAME_MAX).map_err(map_len_err)?);
    }
    let state = r.u32v().map_err(map_err)?;
    let field_kind = match r.u8().map_err(map_err)? {
        0 => None,
        1 => {
            let code = r.u8().map_err(map_err)?;
            Some(FieldKind::from_code(code).ok_or(AppRejectCode::BadMessage)?)
        }
        _ => return Err(AppRejectCode::BadMessage),
    };
    Ok(AppNode {
        id,
        parent,
        role,
        label,
        value,
        actions,
        state,
        field_kind,
    })
}

fn w_reject(w: &mut Writer, code: AppRejectCode) {
    w.u8(code.code());
    if let AppRejectCode::VersionMismatch { current } = code {
        w.uv(current);
    }
}

fn r_reject(r: &mut Reader) -> Result<AppRejectCode, AppRejectCode> {
    let code = r.u8().map_err(map_err)?;
    let current = if code == 11 {
        r.uv().map_err(map_err)?
    } else {
        0
    };
    AppRejectCode::from_wire(code, current).ok_or(AppRejectCode::BadMessage)
}

fn w_manifest(w: &mut Writer, m: &AppManifest) {
    w.uv(u64::from(m.manifest_version));
    w.str(&m.app_id);
    w.str(&m.title);
    w.str(&m.entry);
    w.uv(m.roles.len() as u64);
    for role in &m.roles {
        w.uv(u64::from(role.code()));
    }
    w.uv(m.actions.len() as u64);
    for (role, name) in &m.actions {
        w.uv(u64::from(role.code()));
        w.str(name);
    }
    w.uv(m.fields.len() as u64);
    for f in &m.fields {
        w.u8(f.code());
    }
    w.uv(u64::from(m.max_nodes));
    w.uv(u64::from(m.max_bytes));
    w.uv(u64::from(m.max_patch_rate));
}

fn r_manifest_body(body: &[u8]) -> Result<AppManifest, AppRejectCode> {
    let mut r = Reader::new(body);
    let manifest_version = r.uv().map_err(map_manifest_err)?;
    if manifest_version != u64::from(APP_MANIFEST_VERSION) {
        return Err(AppRejectCode::BadVersion);
    }
    let app_id = r.str_bounded(APP_APP_ID_MAX).map_err(map_manifest_err)?;
    let title = r.str_bounded(APP_TITLE_MAX).map_err(map_manifest_err)?;
    let entry = r.str_bounded(APP_ENTRY_MAX).map_err(map_manifest_err)?;
    let role_count = r.vec_len_bounded(APP_MAX_ROLES).map_err(map_manifest_err)?;
    let mut roles = Vec::new();
    for _ in 0..role_count {
        let code = r.uv().map_err(map_manifest_err)?;
        let code = u16::try_from(code).map_err(|_| AppRejectCode::BadManifest)?;
        roles.push(Role::from_code(code));
    }
    let action_count = r
        .vec_len_bounded(APP_MAX_ACTIONS)
        .map_err(map_manifest_err)?;
    let mut actions = Vec::new();
    for _ in 0..action_count {
        let code = r.uv().map_err(map_manifest_err)?;
        let code = u16::try_from(code).map_err(|_| AppRejectCode::BadManifest)?;
        let name = r
            .str_bounded(APP_ACTION_NAME_MAX)
            .map_err(map_manifest_err)?;
        actions.push((Role::from_code(code), name));
    }
    let field_count = r
        .vec_len_bounded(APP_MAX_FIELDS)
        .map_err(map_manifest_err)?;
    let mut fields = Vec::new();
    for _ in 0..field_count {
        let code = r.u8().map_err(map_manifest_err)?;
        fields.push(FieldKind::from_code(code).ok_or(AppRejectCode::BadManifest)?);
    }
    let max_nodes = r.u32v().map_err(map_manifest_err)?;
    let max_bytes = r.u32v().map_err(map_manifest_err)?;
    let max_patch_rate = r.u32v().map_err(map_manifest_err)?;
    r.finish().map_err(map_manifest_err)?;
    let m = AppManifest {
        manifest_version: manifest_version as u16,
        app_id,
        title,
        entry,
        roles,
        actions,
        fields,
        max_nodes,
        max_bytes,
        max_patch_rate,
    };
    validate_manifest(&m)?;
    Ok(m)
}

/// Mã hoá `AppRequest` (không kiểm trần khung; caller kiểm `len() <= APP_BRIDGE_MAX_FRAME`).
pub fn encode_app_request(req: &AppRequest) -> Vec<u8> {
    let mut w = Writer::new();
    write_header(&mut w);
    match req {
        AppRequest::Register { manifest } => {
            w.u8(0);
            let mut body = Writer::new();
            w_manifest(&mut body, manifest);
            let body = body.into_bytes();
            w.uv(body.len() as u64);
            w.extend(&body);
        }
        AppRequest::Patch { msg_id, ops } => {
            w.u8(1);
            w.uv(*msg_id);
            w.uv(ops.len() as u64);
            for op in ops {
                match op {
                    AppOp::Upsert {
                        node,
                        expected_version,
                    } => {
                        w.u8(0);
                        w.opt_uv(*expected_version);
                        w_node(&mut w, node);
                    }
                    AppOp::Remove {
                        id,
                        expected_version,
                    } => {
                        w.u8(1);
                        w.opt_uv(*expected_version);
                        w.uv(u64::from(*id));
                    }
                }
            }
        }
        AppRequest::ActionDone { action_id, ok } => {
            w.u8(2);
            w.uv(*action_id);
            w.bool(*ok);
        }
        AppRequest::Heartbeat { msg_id } => {
            w.u8(3);
            w.uv(*msg_id);
        }
        AppRequest::Close { msg_id } => {
            w.u8(4);
            w.uv(*msg_id);
        }
        AppRequest::Surrounding {
            session,
            node,
            cursor,
            text,
        } => {
            w.u8(5);
            w.uv(*session);
            w.uv(u64::from(*node));
            w.uv(u64::from(*cursor));
            w.str(text);
        }
    }
    w.into_bytes()
}

/// Giải mã `AppRequest` strict (trần riêng, đủ byte, không panic).
pub fn decode_app_request(bytes: &[u8]) -> Result<AppRequest, AppRejectCode> {
    let mut r = open_frame(bytes)?;
    let req = match r.u8().map_err(map_err)? {
        0 => {
            let len = r.vec_len_bounded(APP_MANIFEST_MAX).map_err(map_len_err)?;
            let body = r.take(len).map_err(map_err)?;
            let manifest = r_manifest_body(body)?;
            AppRequest::Register { manifest }
        }
        1 => {
            let msg_id = r.uv().map_err(map_err)?;
            let count = r
                .vec_len_bounded(APP_MAX_OPS_PER_PATCH)
                .map_err(map_len_err)?;
            let mut ops = Vec::new();
            for _ in 0..count {
                let tag = r.u8().map_err(map_err)?;
                let expected = match r.bool().map_err(map_err)? {
                    true => Some(r.uv().map_err(map_err)?),
                    false => None,
                };
                let op = match tag {
                    0 => AppOp::Upsert {
                        node: r_node(&mut r)?,
                        expected_version: expected,
                    },
                    1 => AppOp::Remove {
                        id: r.u32v().map_err(map_err)?,
                        expected_version: expected,
                    },
                    _ => return Err(AppRejectCode::BadMessage),
                };
                ops.push(op);
            }
            AppRequest::Patch { msg_id, ops }
        }
        2 => AppRequest::ActionDone {
            action_id: r.uv().map_err(map_err)?,
            ok: r.bool().map_err(map_err)?,
        },
        3 => AppRequest::Heartbeat {
            msg_id: r.uv().map_err(map_err)?,
        },
        4 => AppRequest::Close {
            msg_id: r.uv().map_err(map_err)?,
        },
        5 => AppRequest::Surrounding {
            session: r.uv().map_err(map_err)?,
            node: r.u32v().map_err(map_err)?,
            cursor: r.u32v().map_err(map_err)?,
            text: r.str_bounded(APP_SURROUNDING_MAX).map_err(map_len_err)?,
        },
        _ => return Err(AppRejectCode::BadMessage),
    };
    r.finish().map_err(map_err)?;
    Ok(req)
}

/// Mã hoá `AppResponse`.
pub fn encode_app_response(resp: &AppResponse) -> Vec<u8> {
    let mut w = Writer::new();
    write_header(&mut w);
    match resp {
        AppResponse::Registered {
            root,
            id_base,
            id_count,
            max_nodes,
            max_bytes,
            max_patch_rate,
        } => {
            w.u8(0);
            w.uv(u64::from(*root));
            w.uv(u64::from(*id_base));
            w.uv(u64::from(*id_count));
            w.uv(u64::from(*max_nodes));
            w.uv(u64::from(*max_bytes));
            w.uv(u64::from(*max_patch_rate));
        }
        AppResponse::Patched {
            msg_id,
            seq,
            versions,
        } => {
            w.u8(1);
            w.uv(*msg_id);
            w.uv(*seq);
            w.uv(versions.len() as u64);
            for (id, version) in versions {
                w.uv(u64::from(*id));
                w.uv(*version);
            }
        }
        AppResponse::Ok { msg_id } => {
            w.u8(2);
            w.uv(*msg_id);
        }
        AppResponse::Rejected { msg_id, code } => {
            w.u8(3);
            w.uv(*msg_id);
            w_reject(&mut w, *code);
        }
    }
    w.into_bytes()
}

/// Giải mã `AppResponse` strict.
pub fn decode_app_response(bytes: &[u8]) -> Result<AppResponse, AppRejectCode> {
    let mut r = open_frame(bytes)?;
    let resp = match r.u8().map_err(map_err)? {
        0 => AppResponse::Registered {
            root: r.u32v().map_err(map_err)?,
            id_base: r.u32v().map_err(map_err)?,
            id_count: r.u32v().map_err(map_err)?,
            max_nodes: r.u32v().map_err(map_err)?,
            max_bytes: r.u32v().map_err(map_err)?,
            max_patch_rate: r.u32v().map_err(map_err)?,
        },
        1 => {
            let msg_id = r.uv().map_err(map_err)?;
            let seq = r.uv().map_err(map_err)?;
            let count = r.vec_len_bounded(APP_MAX_VERSIONS).map_err(map_len_err)?;
            let mut versions = Vec::new();
            for _ in 0..count {
                versions.push((r.u32v().map_err(map_err)?, r.uv().map_err(map_err)?));
            }
            AppResponse::Patched {
                msg_id,
                seq,
                versions,
            }
        }
        2 => AppResponse::Ok {
            msg_id: r.uv().map_err(map_err)?,
        },
        3 => AppResponse::Rejected {
            msg_id: r.uv().map_err(map_err)?,
            code: r_reject(&mut r)?,
        },
        _ => return Err(AppRejectCode::BadMessage),
    };
    r.finish().map_err(map_err)?;
    Ok(resp)
}

/// Mã hoá `AppEvent`.
pub fn encode_app_event(ev: &AppEvent) -> Vec<u8> {
    let mut w = Writer::new();
    write_header(&mut w);
    match ev {
        AppEvent::TreeUpsert { seq, node } => {
            w.u8(0);
            w.uv(*seq);
            w_node(&mut w, node);
        }
        AppEvent::TreeRemove { seq, id } => {
            w.u8(1);
            w.uv(*seq);
            w.uv(u64::from(*id));
        }
        AppEvent::Focus {
            session,
            node,
            field_kind,
        } => {
            w.u8(2);
            w.uv(*session);
            w.uv(u64::from(*node));
            w.u8(field_kind.code());
        }
        AppEvent::Blur { session } => {
            w.u8(3);
            w.uv(*session);
        }
        AppEvent::Commit {
            session,
            node,
            text,
        } => {
            w.u8(4);
            w.uv(*session);
            w.uv(u64::from(*node));
            w.str(text);
        }
        AppEvent::Replace {
            session,
            node,
            start,
            end,
            text,
        } => {
            w.u8(5);
            w.uv(*session);
            w.uv(u64::from(*node));
            w.uv(u64::from(*start));
            w.uv(u64::from(*end));
            w.str(text);
        }
        AppEvent::Invoke {
            action_id,
            node,
            name,
            arg,
        } => {
            w.u8(6);
            w.uv(*action_id);
            w.uv(u64::from(*node));
            w.str(name);
            w_value(&mut w, arg);
        }
        AppEvent::Revoked { reason } => {
            w.u8(7);
            w.u8(reason.code());
        }
    }
    w.into_bytes()
}

/// Giải mã `AppEvent` strict.
pub fn decode_app_event(bytes: &[u8]) -> Result<AppEvent, AppRejectCode> {
    let mut r = open_frame(bytes)?;
    let ev = match r.u8().map_err(map_err)? {
        0 => AppEvent::TreeUpsert {
            seq: r.uv().map_err(map_err)?,
            node: r_node(&mut r)?,
        },
        1 => AppEvent::TreeRemove {
            seq: r.uv().map_err(map_err)?,
            id: r.u32v().map_err(map_err)?,
        },
        2 => {
            let session = r.uv().map_err(map_err)?;
            let node = r.u32v().map_err(map_err)?;
            let code = r.u8().map_err(map_err)?;
            let field_kind = FieldKind::from_code(code).ok_or(AppRejectCode::BadMessage)?;
            AppEvent::Focus {
                session,
                node,
                field_kind,
            }
        }
        3 => AppEvent::Blur {
            session: r.uv().map_err(map_err)?,
        },
        4 => AppEvent::Commit {
            session: r.uv().map_err(map_err)?,
            node: r.u32v().map_err(map_err)?,
            text: r.str_bounded(APP_TEXT_MAX).map_err(map_len_err)?,
        },
        5 => AppEvent::Replace {
            session: r.uv().map_err(map_err)?,
            node: r.u32v().map_err(map_err)?,
            start: r.u32v().map_err(map_err)?,
            end: r.u32v().map_err(map_err)?,
            text: r.str_bounded(APP_TEXT_MAX).map_err(map_len_err)?,
        },
        6 => AppEvent::Invoke {
            action_id: r.uv().map_err(map_err)?,
            node: r.u32v().map_err(map_err)?,
            name: r.str_bounded(APP_ACTION_NAME_MAX).map_err(map_len_err)?,
            arg: r_value(&mut r)?,
        },
        7 => AppEvent::Revoked {
            reason: AppRevokeReason::from_code(r.u8().map_err(map_err)?)
                .ok_or(AppRejectCode::BadMessage)?,
        },
        _ => return Err(AppRejectCode::BadMessage),
    };
    r.finish().map_err(map_err)?;
    Ok(ev)
}
