// SPDX-License-Identifier: MIT OR Apache-2.0
//! Bảo mật, phân quyền capability theo Actor, xác nhận hành động phá huỷ, giới hạn tần suất
//! và nhật ký kiểm toán bất biến (AuditLog).
//!
//! Nguyên tắc chống prompt-injection: nội dung ứng dụng là dữ liệu không tin cậy, không thể
//! mở rộng `ActorScope`. Chỉ `Actor::Local` mới được duyệt `Confirm` hoặc mở rộng quyền.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use vifast_ui_proto::{Action, ActionId, Actor, ClientId, NodeId, Role, Seq};

/// Phán quyết của policy cho một hành động ghi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Allow,
    NeedsConfirm,
    Deny,
}

/// Phạm vi quyền cấp cho một `Actor::Agent` hoặc `Actor::Remote`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActorScope {
    /// Có được phép xin writer lease để gửi hành động ghi không.
    pub can_write: bool,
    /// Danh sách `(Role, tên hành động)` được phép thực thi (rỗng + `allow_all` = toàn bộ trừ phá huỷ).
    pub allow_all_non_destructive: bool,
    pub allowed_actions: Vec<(Role, String)>,
    /// Hành động bắt buộc có xác nhận từ `Actor::Local` ngay cả khi nằm trong scope.
    pub confirm_actions: Vec<String>,
    /// Hạn mức hành động trong mỗi cửa sổ `rate_window_ticks` (0 = không giới hạn).
    pub max_actions_per_window: u32,
}

impl ActorScope {
    /// Mặc định cho `Remote`: chỉ đọc (an toàn — tránh điều khiển từ xa ngoài ý muốn).
    pub fn remote_readonly() -> Self {
        Self {
            can_write: false,
            allow_all_non_destructive: false,
            allowed_actions: Vec::new(),
            confirm_actions: default_destructive(),
            max_actions_per_window: 120,
        }
    }

    /// `Remote` đã được người local cấp quyền điều khiển từ xa (phá huỷ vẫn cần xác nhận).
    pub fn remote_control() -> Self {
        Self {
            can_write: true,
            allow_all_non_destructive: true,
            allowed_actions: Vec::new(),
            confirm_actions: default_destructive(),
            max_actions_per_window: 120,
        }
    }

    /// `Agent` mặc định: scope hẹp — chạy lệnh terminal và mở/tạo tệp, **không** xoá nếu chưa
    /// được `Local` xác nhận, và bị giới hạn tần suất.
    pub fn agent_default() -> Self {
        Self {
            can_write: true,
            allow_all_non_destructive: false,
            allowed_actions: alloc::vec![
                (Role::Terminal, String::from("run")),
                (Role::List, String::from("create")),
                (Role::ListItem, String::from("open")),
                (Role::ListItem, String::from("delete")),
                (Role::Button, String::from("click")),
            ],
            confirm_actions: default_destructive(),
            max_actions_per_window: 30,
        }
    }
}

fn default_destructive() -> Vec<String> {
    alloc::vec![
        String::from("delete"),
        String::from("rm"),
        String::from("kill"),
        String::from("reset"),
        String::from("config"),
    ]
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuditOutcome {
    Allowed,
    PendingConfirm(u64),
    Confirmed(u64),
    ConfirmDenied(u64),
    Rejected(&'static str),
}

/// Bản ghi kiểm toán bất biến (append-only).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditEntry {
    pub seq: Seq,
    pub tick: u64,
    pub client: ClientId,
    pub actor: Actor,
    pub action_id: ActionId,
    pub node: Option<NodeId>,
    pub summary: String,
    pub outcome: AuditOutcome,
}

struct RateBucket {
    window_start: u64,
    count: u32,
}

/// Đích ghi audit đồng bộ do hub cài (xem `Policy::set_audit_sink`).
pub type AuditSink = alloc::boxed::Box<dyn FnMut(&AuditEntry) + Send>;

/// Điểm thi hành chính sách duy nhất của Gateway.
pub struct Policy {
    scopes: BTreeMap<Actor, ActorScope>,
    rates: BTreeMap<Actor, RateBucket>,
    rate_window_ticks: u64,
    audit: Vec<AuditEntry>,
    /// **DM-11 lát host (`KT-753`)**: đích ghi audit đồng bộ (hub cài = ghi JSONL + `sync_all`
    /// **trước khi** Ack chảy về client). `None` = chỉ giữ RAM (đường cũ, test/sim không đổi hành vi).
    sink: Option<AuditSink>,
}

impl Default for Policy {
    fn default() -> Self {
        Self::new(100)
    }
}

impl Policy {
    pub fn new(rate_window_ticks: u64) -> Self {
        Self {
            scopes: BTreeMap::new(),
            rates: BTreeMap::new(),
            rate_window_ticks: rate_window_ticks.max(1),
            audit: Vec::new(),
            sink: None,
        }
    }

    pub fn set_scope(&mut self, actor: Actor, scope: ActorScope) {
        self.scopes.insert(actor, scope);
    }

    pub fn scope_for(&self, actor: Actor) -> ActorScope {
        if let Some(s) = self.scopes.get(&actor) {
            return s.clone();
        }
        match actor {
            Actor::Local => ActorScope {
                can_write: true,
                allow_all_non_destructive: true,
                allowed_actions: Vec::new(),
                confirm_actions: Vec::new(),
                max_actions_per_window: 0,
            },
            Actor::Remote(_) => ActorScope::remote_readonly(),
            Actor::Agent(_) => ActorScope::agent_default(),
        }
    }

    /// Kiểm và tăng bộ đếm tần suất; trả `false` nếu vượt hạn mức.
    pub fn check_rate(&mut self, actor: Actor, now_tick: u64) -> bool {
        let limit = self.scope_for(actor).max_actions_per_window;
        if limit == 0 {
            return true;
        }
        let b = self.rates.entry(actor).or_insert(RateBucket {
            window_start: now_tick,
            count: 0,
        });
        if now_tick.saturating_sub(b.window_start) >= self.rate_window_ticks {
            b.window_start = now_tick;
            b.count = 0;
        }
        if b.count >= limit {
            return false;
        }
        b.count += 1;
        true
    }

    pub fn can_request_write(&self, actor: Actor) -> bool {
        matches!(actor, Actor::Local) || self.scope_for(actor).can_write
    }

    /// Đánh giá một hành động ghi lên nút có `role` đã biết.
    pub fn evaluate(&self, actor: Actor, role: Role, action: &Action) -> Decision {
        if matches!(actor, Actor::Local) {
            return Decision::Allow;
        }
        let scope = self.scope_for(actor);
        if !scope.can_write {
            return Decision::Deny;
        }
        match action {
            Action::Invoke { name, arg, .. } => {
                let allowed = scope.allow_all_non_destructive
                    || scope
                        .allowed_actions
                        .iter()
                        .any(|(r, a)| *r == role && a == name);
                if !allowed {
                    return Decision::Deny;
                }
                let destructive_name = scope.confirm_actions.iter().any(|c| c == name);
                // Lệnh terminal chứa verb phá huỷ **ở bất kỳ vị trí nào** hoặc ký tự điều khiển
                // shell cũng coi là phá huỷ (chống vượt qua qua shell; xem `is_destructive_cmd`).
                let destructive_cmd = name == "run"
                    && matches!(arg, vifast_ui_proto::Value::Text(s) if is_destructive_cmd(s));
                if destructive_name || destructive_cmd {
                    Decision::NeedsConfirm
                } else {
                    Decision::Allow
                }
            }
            Action::SetValue { .. } | Action::Key { .. } => {
                if scope.allow_all_non_destructive
                    || scope
                        .allowed_actions
                        .iter()
                        .any(|(r, a)| *r == role && (a == "set" || a == "key"))
                {
                    Decision::Allow
                } else {
                    Decision::Deny
                }
            }
            Action::Focus { .. } | Action::Session(_) => Decision::Allow,
        }
    }

    /// Cài đích ghi audit đồng bộ (xem `sink`). Hub dùng để bản ghi xuống đĩa + `sync_all` ngay
    /// trong `record_audit` ⇒ client nhận `Ack` chỉ sau khi bản ghi đã bền ở host.
    pub fn set_audit_sink(&mut self, sink: AuditSink) {
        self.sink = Some(sink);
    }

    /// Có đích ghi đồng bộ đang gắn không (hub/`GET /health` chẩn đoán).
    pub fn audit_sink_attached(&self) -> bool {
        self.sink.is_some()
    }

    pub fn record_audit(&mut self, entry: AuditEntry) {
        self.audit.push(entry.clone());
        if let Some(sink) = self.sink.as_mut() {
            sink(&entry);
        }
    }

    pub fn audit_log(&self) -> &[AuditEntry] {
        &self.audit
    }
}

/// Dấu hiệu **ghép lệnh / chuyển hướng / thay thế lệnh** của shell. Chỉ dùng để **bảo thủ**:
/// với actor ≠ `Local`, có một trong các dấu hiệu này là bắt `Local` xác nhận, không cố hiểu
/// ngữ nghĩa câu lệnh.
const SHELL_CONTROL_CHARS: &[char] = &[';', '&', '|', '\n', '\r', '`', '$', '(', ')', '>', '<'];

/// Verb phá huỷ trong **một token** (đã tách theo khoảng trắng): bỏ dấu nháy/backslash để bắt cả
/// `'rm`, `rm'`, `r"m"`, `\rm`; lấy basename để bắt `/bin/rm`. **Không phải shell parser đầy đủ**
/// — nó không mô hình hoá alias/hàm/biến môi trường, `eval`/`exec` với chuỗi ghép động, hay
/// shell-less exec; vì vậy policy trên không phải ranh giới an ninh duy nhất: hub vẫn chạy lệnh
/// qua shell thật, còn đây chỉ là lớp chặn *mọi lệnh trông có nguy cơ* để người `Local` quyết định.
fn is_destructive_verb(token: &str) -> bool {
    let cleaned: String = token
        .chars()
        .filter(|c| !matches!(c, '\'' | '"' | '\\'))
        .collect();
    let word = cleaned.rsplit('/').next().unwrap_or("");
    matches!(word, "rm" | "delete" | "del" | "kill" | "reset")
}

/// Lệnh terminal của actor ≠ `Local` có bị coi là phá huỷ không.
///
/// Trước đây chỉ xét **token đầu** nên agent lách được bằng `echo ok; rm x`, `ls && rm x`,
/// `sh -c 'rm x'`, newline, backtick, `$(...)`... Giờ:
/// - có bất kỳ ký tự điều khiển shell nào trong [`SHELL_CONTROL_CHARS`] ⇒ phá huỷ (bảo thủ);
/// - hoặc có verb phá huỷ ở **bất kỳ token nào** (kể cả trong dấu nháy) ⇒ phá huỷ.
///
/// **Giới hạn đã biết**: đây không phải shell parser đầy đủ. Nó không mô hình hoá alias/hàm/biến
/// môi trường, `eval`/`exec`, mã hoá `$'...'` (bắt được nhờ `$`), hay shell-less exec; vì vậy
/// mọi lệnh bị nghi ngờ đều phải qua `Local` xác nhận thay vì tin vào phân tích cú pháp.
fn is_destructive_cmd(cmd: &str) -> bool {
    if cmd.chars().any(|c| SHELL_CONTROL_CHARS.contains(&c)) {
        return true;
    }
    cmd.split_whitespace().any(is_destructive_verb)
}
