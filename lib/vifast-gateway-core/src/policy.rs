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
    /// **`KT-870`** — scope rỗng cho `Actor::App`: không ghi, không action, không resize.
    pub const fn app_none() -> Self {
        Self {
            can_write: false,
            allow_all_non_destructive: false,
            allowed_actions: Vec::new(),
            confirm_actions: Vec::new(),
            max_actions_per_window: 0,
        }
    }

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
                // **Bổ sung `KT-822`** — tạo thư mục là non-destructive, không nằm trong
                // `default_destructive()` ⇒ Agent được phép (khi Local chưa tắt scope).
                (Role::List, String::from("mkdir")),
                // **Bổ sung `KT-822` (chốt từ u1-822)** — điều hướng cha `up` cũng non-destructive,
                // không nằm trong `default_destructive()` ⇒ Agent được phép.
                (Role::List, String::from("up")),
                (Role::ListItem, String::from("open")),
                (Role::ListItem, String::from("delete")),
                // **`KT-823`** — `kill` tiến trình và bấm nút nguồn vẫn nằm trong scope `Agent`
                // nhưng đều có tên trong `default_destructive()` ⇒ luôn `NeedsConfirm` (Local duyệt).
                (Role::ListItem, String::from("kill")),
                // **Bổ sung `KT-822`** — action File Manager `save`/`rename` nằm trong scope
                // `Agent` nhưng phải qua `NeedsConfirm` (tên có trong `default_destructive()`).
                (Role::ListItem, String::from("save")),
                (Role::ListItem, String::from("rename")),
                (Role::Button, String::from("click")),
                (Role::Button, String::from("reboot")),
                (Role::Button, String::from("shutdown")),
                (Role::Button, String::from("poweroff")),
                // **`KT-872`** — app ngoài mẫu (`kt872_app.elf`) khai hai action **không phá
                // huỷ** trong manifest (`go`, `sleep`); Agent/Web cần bấm được (DoD "Web/Agent
                // bấm nút go → app xử lý → Patch"). Scope vẫn theo cặp `(Role, name)` toàn cục
                // như mọi Button khác: chỉ đúng hai tên này được mở, tên lạ vẫn `Deny`.
                (Role::Button, String::from("go")),
                (Role::Button, String::from("sleep")),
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
        // **`KT-823`** — điều khiển nguồn: `Agent`/`Remote` muốn tắt/khởi động lại máy phải qua
        // `NeedsConfirmation` do `Local` duyệt.
        String::from("reboot"),
        String::from("shutdown"),
        String::from("poweroff"),
        // **Bổ sung `KT-822`** — verb ghi/đổi tên/xoá rút gọn của shell (`mv`/`write`/`truncate`)
        // và tên action File Manager (`save`/`rename`/`create`) đều phải qua `Local` xác nhận.
        String::from("mv"),
        String::from("write"),
        String::from("truncate"),
        String::from("save"),
        String::from("rename"),
        String::from("create"),
    ]
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuditOutcome {
    Allowed,
    /// **KT-831** — `RequestWrite` được cấp/giành lease (hoặc Local preempt); KHÔNG đếm là `Allowed`
    /// hành động để không làm lệch các bộ đếm audit của các ca tần suất hiện có.
    LeaseGranted,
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

/// Lỗi của đích ghi audit đồng bộ (slug ổn định, không cấp phát).
///
/// **`KT-866`** — sink trả `Err` ⇒ `Policy` chuyển **read-only** và mọi action ghi sau bị
/// từ chối trước backend (D-06/D-09). Sink cũ `()` phải đổi sang trả `Result`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuditSinkError(pub &'static str);

impl AuditSinkError {
    /// Tên ngắn của lỗi (dùng cho marker/chẩn đoán, không số bịa).
    pub const fn slug(self) -> &'static str {
        self.0
    }
}

/// Đích ghi audit đồng bộ do hub cài (xem `Policy::set_audit_sink`).
///
/// **`KT-866`** — trả `Err` khi append/sync thất bại; `Policy` ghi nhận lỗi và chuyển
/// read-only (mọi action ghi sau bị từ chối trước backend).
pub type AuditSink = alloc::boxed::Box<dyn FnMut(&AuditEntry) -> Result<(), AuditSinkError> + Send>;

/// Điểm thi hành chính sách duy nhất của Gateway.
pub struct Policy {
    scopes: BTreeMap<Actor, ActorScope>,
    rates: BTreeMap<Actor, RateBucket>,
    rate_window_ticks: u64,
    audit: Vec<AuditEntry>,
    /// **DM-11 lát host (`KT-753`)**: đích ghi audit đồng bộ (hub cài = ghi JSONL + `sync_all`
    /// **trước khi** Ack chảy về client). `None` = chỉ giữ RAM (đường cũ, test/sim không đổi hành vi).
    sink: Option<AuditSink>,
    /// **`KT-866`** — lý do chuyển read-only khi audit không bền/nguyên vẹn (Tamper lúc boot,
    /// không map được FS, hoặc sink lỗi runtime). `None` = ghi được; `Some(slug)` = mọi action
    /// ghi bị từ chối trước backend cho tới khi tiến trình khởi động lại (không tự phục hồi).
    audit_read_only: Option<&'static str>,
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
            audit_read_only: None,
        }
    }

    pub fn set_scope(&mut self, actor: Actor, scope: ActorScope) {
        self.scopes.insert(actor, scope);
    }

    /// **`KT-865`** — quên scope + bucket rate của actor đã bị thu hồi/hết hạn token (actor
    /// id không tái sử dụng; xoá để map không phình theo số lần pairing).
    pub fn remove_scope(&mut self, actor: Actor) {
        self.scopes.remove(&actor);
        self.rates.remove(&actor);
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
            // **`KT-870`** — app không phải client, không có quyền ghi/duyệt gì trên cây chung.
            Actor::App(_) => ActorScope::app_none(),
        }
    }

    /// **`KT-841b`** — hạn mức action/cửa sổ của actor **không clone `ActorScope`** (đường nóng
    /// guest: bump heap 64 KiB không thu hồi; `scope_for(..)` clone `Vec` mỗi action).
    pub fn action_limit(&self, actor: Actor) -> u32 {
        if let Some(scope) = self.scopes.get(&actor) {
            return scope.max_actions_per_window;
        }
        match actor {
            Actor::Local => 0,
            Actor::Remote(_) => 120,
            Actor::Agent(_) => 30,
            Actor::App(_) => 0,
        }
    }

    /// **`KT-841b`** — `Resize` là hành động hình học **không phá huỷ**: `Local` luôn được,
    /// actor khác chỉ khi scope `can_write` (và gateway đã đòi writer lease trước đó). Không
    /// clone `ActorScope` ⇒ 0 cấp phát trên đường nóng.
    pub fn can_resize(&self, actor: Actor) -> bool {
        if matches!(actor, Actor::App(_)) {
            return false;
        }
        match actor {
            Actor::Local => true,
            _ => match self.scopes.get(&actor) {
                Some(scope) => scope.can_write,
                // Mặc định: Remote chỉ đọc (`can_write=false`); Agent được ghi (`can_write=true`).
                None => matches!(actor, Actor::Agent(_)),
            },
        }
    }

    /// Kiểm và tăng bộ đếm tần suất; trả `false` nếu vượt hạn mức.
    pub fn check_rate(&mut self, actor: Actor, now_tick: u64) -> bool {
        let limit = self.action_limit(actor);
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
        // **`KT-870`** — `Actor::App` không bao giờ đi qua policy như client; deny tuyệt đối.
        if matches!(actor, Actor::App(_)) {
            return Decision::Deny;
        }
        if matches!(actor, Actor::Local) {
            return Decision::Allow;
        }
        // **`KT-841b`** — `Resize` không phụ thuộc `role`/danh sách action của nút: cho phép
        // theo `can_write` của scope, không clone scope (đường nóng 0 cấp phát).
        if matches!(action, Action::Resize { .. }) {
            return if self.can_resize(actor) {
                Decision::Allow
            } else {
                Decision::Deny
            };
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
            Action::Focus { .. } | Action::Session(_) | Action::Resize { .. } => Decision::Allow,
            // **`KT-879`** — `Action::Input` được gateway xử lý trước `evaluate` (`handle_input`
            // tự kiểm lease/rate/focus/session/field kind). Nhánh này chỉ để đủ match; không cấp
            // thêm quyền gì (không có đường nào gọi `evaluate` cho Input rồi thi hành backend).
            Action::Input(_) => Decision::Allow,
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

    /// **`KT-866`** — chuyển read-only khi audit không mở được lúc boot (Tamper/mất FS) hoặc
    /// sink lỗi runtime. Gọi một lần; lý do đầu tiên được giữ (sticky — không tự phục hồi).
    pub fn set_audit_read_only(&mut self, reason: &'static str) {
        if self.audit_read_only.is_none() {
            self.audit_read_only = Some(reason);
        }
    }

    /// Lý do read-only hiện tại (`None` = audit bền–nguyên vẹn hoặc chưa gắn sink).
    pub fn audit_read_only(&self) -> Option<&'static str> {
        self.audit_read_only
    }

    /// Cổng ghi duy nhất: `true` ⇔ action ghi được phép chạy (audit đang bền–nguyên vẹn).
    pub fn write_allowed(&self) -> bool {
        self.audit_read_only.is_none()
    }

    /// Ghi một bản ghi audit: gọi sink bền trước, chỉ giữ vào RAM khi sink OK (hoặc không có
    /// sink — chế độ host/sim chỉ-RAM). Sink lỗi ⇒ ghi nhận read-only và trả `Err` để gateway
    /// không Ack/không coi action là thành công.
    pub fn record_audit(&mut self, entry: AuditEntry) -> Result<(), AuditSinkError> {
        if let Some(reason) = self.audit_read_only {
            return Err(AuditSinkError(reason));
        }
        if let Some(sink) = self.sink.as_mut() {
            if let Err(error) = sink(&entry) {
                self.audit_read_only = Some(error.0);
                return Err(error);
            }
        }
        self.audit.push(entry);
        Ok(())
    }

    /// **`KT-866`** — như [`record_audit`](Self::record_audit) nhưng khi đã có sink bền thì
    /// **không giữ bản sao RAM** (đường nóng `Resize` chấp nhận: 0 cấp phát thêm trên guest).
    /// Chưa có sink (host/sim) ⇒ clone vào RAM để không mất audit trong chế độ chỉ-RAM.
    pub fn record_audit_stream(&mut self, entry: &AuditEntry) -> Result<(), AuditSinkError> {
        if let Some(reason) = self.audit_read_only {
            return Err(AuditSinkError(reason));
        }
        match self.sink.as_mut() {
            Some(sink) => {
                if let Err(error) = sink(entry) {
                    self.audit_read_only = Some(error.0);
                    return Err(error);
                }
                Ok(())
            }
            None => {
                self.audit.push(entry.clone());
                Ok(())
            }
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
    matches!(
        word,
        "rm" | "delete"
            | "del"
            | "kill"
            | "reset"
            | "reboot"
            | "shutdown"
            | "poweroff"
            | "mv"
            | "write"
            | "truncate"
    )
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

#[cfg(test)]
mod tests {
    use super::*;
    use vifast_ui_proto::{Action, Actor, Role, Value};

    fn invoke(name: &str) -> Action {
        Action::Invoke {
            node: 7,
            name: String::from(name),
            arg: Value::None,
        }
    }

    fn terminal_run(cmd: &str) -> Action {
        Action::Invoke {
            node: 7,
            name: String::from("run"),
            arg: Value::Text(String::from(cmd)),
        }
    }

    fn policy_remote_control() -> Policy {
        let mut p = Policy::default();
        p.set_scope(Actor::Remote(2), ActorScope::remote_control());
        p
    }

    /// `KT-823`: `Agent` bấm nút nguồn hoặc gõ lệnh nguồn trên Terminal đều phải chờ `Local`
    /// xác nhận. Trước sửa: nút `reboot` trả `Deny` (không nằm trong scope) còn
    /// `Terminal::run("reboot")` trả `Allow` ⇒ ĐỎ.
    #[test]
    fn agent_reboot_shutdown_poweroff_qua_button_va_terminal_can_xac_nhan() {
        let p = Policy::default();
        for name in ["reboot", "shutdown", "poweroff"] {
            assert_eq!(
                p.evaluate(Actor::Agent(7), Role::Button, &invoke(name)),
                Decision::NeedsConfirm,
                "Agent bấm nút `{name}` phải chờ Local xác nhận"
            );
            assert_eq!(
                p.evaluate(Actor::Agent(7), Role::Terminal, &terminal_run(name)),
                Decision::NeedsConfirm,
                "Agent gõ `{name}` trên Terminal phải chờ Local xác nhận"
            );
        }
    }

    /// `Remote` điều khiển (đã được Local cấp quyền ghi) cũng phải qua xác nhận cho lệnh nguồn;
    /// `Remote` chỉ đọc vẫn bị `Deny` như cũ.
    #[test]
    fn remote_control_reboot_shutdown_can_xac_nhan_va_remote_chi_doc_bi_chan() {
        let p = policy_remote_control();
        assert_eq!(
            p.evaluate(Actor::Remote(2), Role::Button, &invoke("reboot")),
            Decision::NeedsConfirm
        );
        assert_eq!(
            p.evaluate(Actor::Remote(2), Role::Terminal, &terminal_run("shutdown")),
            Decision::NeedsConfirm
        );
        assert_eq!(
            p.evaluate(Actor::Remote(1), Role::Button, &invoke("reboot")),
            Decision::Deny
        );
        assert_eq!(
            p.evaluate(Actor::Remote(1), Role::Terminal, &terminal_run("shutdown")),
            Decision::Deny
        );
    }

    #[test]
    fn local_van_goi_thang_reboot_shutdown() {
        let p = Policy::default();
        assert_eq!(
            p.evaluate(Actor::Local, Role::Button, &invoke("reboot")),
            Decision::Allow
        );
        assert_eq!(
            p.evaluate(Actor::Local, Role::Button, &invoke("shutdown")),
            Decision::Allow
        );
        assert_eq!(
            p.evaluate(Actor::Local, Role::Terminal, &terminal_run("reboot")),
            Decision::Allow
        );
    }

    /// `KT-823`: `kill` trên mục tiến trình (`Role::ListItem`) phải qua xác nhận với
    /// `Agent`/`Remote` điều khiển; `Local` gọi thẳng. Trước sửa: `Agent` bị `Deny` vì tên
    /// `kill` chưa nằm trong scope của `ListItem` ⇒ ĐỎ.
    #[test]
    fn kill_tren_item_tien_trinh_can_xac_nhan_voi_agent_va_remote_dieu_khien() {
        let p = policy_remote_control();
        for actor in [Actor::Agent(7), Actor::Remote(2)] {
            assert_eq!(
                p.evaluate(actor, Role::ListItem, &invoke("kill")),
                Decision::NeedsConfirm,
                "{actor:?} phải chờ xác nhận khi kill tiến trình"
            );
        }
        let p = Policy::default();
        assert_eq!(
            p.evaluate(Actor::Local, Role::ListItem, &invoke("kill")),
            Decision::Allow
        );
    }

    /// Không đổi hành vi các lệnh/nút khác: lệnh an toàn vẫn `Allow`, `rm` vẫn `NeedsConfirm`,
    /// nút ngoài scope Agent vẫn `Deny`.
    #[test]
    fn khong_doi_hanh_vi_cac_lenh_khac() {
        let p = Policy::default();
        for cmd in [
            "echo ok",
            "sync",
            "free",
            "df",
            "uptime",
            "spawn /hello.elf",
        ] {
            assert_eq!(
                p.evaluate(Actor::Agent(7), Role::Terminal, &terminal_run(cmd)),
                Decision::Allow,
                "lệnh an toàn `{cmd}` không được đổi hành vi"
            );
        }
        assert_eq!(
            p.evaluate(Actor::Agent(7), Role::Terminal, &terminal_run("rm x")),
            Decision::NeedsConfirm
        );
        assert_eq!(
            p.evaluate(
                Actor::Agent(7),
                Role::Terminal,
                &terminal_run("echo shutdown")
            ),
            Decision::NeedsConfirm,
            "verb phá huỷ ở token sau vẫn bị bắt (bảo thủ)"
        );
        assert_eq!(
            p.evaluate(Actor::Agent(7), Role::Button, &invoke("click")),
            Decision::Allow
        );
        assert_eq!(
            p.evaluate(Actor::Agent(7), Role::Button, &invoke("sync")),
            Decision::Deny,
            "Agent không được tự bấm nút ngoài scope"
        );
        assert_eq!(
            p.evaluate(Actor::Agent(7), Role::ListItem, &invoke("open")),
            Decision::Allow
        );
        assert_eq!(
            p.evaluate(Actor::Agent(7), Role::ListItem, &invoke("delete")),
            Decision::NeedsConfirm
        );
    }

    /// **`KT-872`** — Agent/Web bấm được nút app mẫu `go`/`sleep` (không phá huỷ, app khai
    /// trong manifest); mọi tên Button khác ngoài scope vẫn `Deny` như trước.
    #[test]
    fn agent_bam_nut_app_mau_go_sleep_duoc_phep() {
        let p = Policy::default();
        for name in ["go", "sleep"] {
            assert_eq!(
                p.evaluate(Actor::Agent(7), Role::Button, &invoke(name)),
                Decision::Allow,
                "Agent phải bấm được nút app mẫu `{name}`"
            );
        }
        assert_eq!(
            p.evaluate(Actor::Agent(7), Role::Button, &invoke("quit")),
            Decision::Deny,
            "tên Button lạ vẫn ngoài scope Agent"
        );
    }

    /// **Bổ sung `KT-822` (Lead giao `KT-823` sở hữu `policy.rs` đợt này)** — `mv`/`write`/`truncate`
    /// là verb ghi/đổi tên/xoá ⇒ `Agent`/`Remote` điều khiển phải qua xác nhận; `mkdir`/`ln`/`ls`/
    /// `cat`/`sync` (lành) giữ `Allow`; `Local` vẫn gọi thẳng.
    #[test]
    fn agent_mv_write_truncate_can_xac_nhan_va_lenh_lanh_giu_allow() {
        let p = Policy::default();
        for cmd in ["mv a b", "write /x hi", "truncate /x 0"] {
            assert_eq!(
                p.evaluate(Actor::Agent(7), Role::Terminal, &terminal_run(cmd)),
                Decision::NeedsConfirm,
                "Agent gõ `{cmd}` phải chờ Local xác nhận"
            );
            assert_eq!(
                p.evaluate(Actor::Local, Role::Terminal, &terminal_run(cmd)),
                Decision::Allow,
                "Local gõ `{cmd}` vẫn gọi thẳng"
            );
        }
        for cmd in ["mkdir /a", "ln /a /b", "ls /", "cat /x", "sync"] {
            assert_eq!(
                p.evaluate(Actor::Agent(7), Role::Terminal, &terminal_run(cmd)),
                Decision::Allow,
                "lệnh lành `{cmd}` không được đổi hành vi"
            );
        }
        let pr = policy_remote_control();
        for cmd in ["mv a b", "write /x hi", "truncate /x 0"] {
            assert_eq!(
                pr.evaluate(Actor::Remote(2), Role::Terminal, &terminal_run(cmd)),
                Decision::NeedsConfirm,
                "Remote điều khiển gõ `{cmd}` phải chờ Local xác nhận"
            );
        }
    }

    /// **Bổ sung `KT-822`** — action File Manager `save`/`rename`/`create` phải `NeedsConfirm` với
    /// `Agent`/`Remote` điều khiển (Local vẫn `Allow`); `open` của Agent giữ `Allow`.
    #[test]
    fn save_rename_create_tren_file_manager_can_xac_nhan_voi_agent_va_remote() {
        let pr = policy_remote_control();
        let cases = [
            (Role::ListItem, "save"),
            (Role::ListItem, "rename"),
            (Role::List, "create"),
        ];
        for actor in [Actor::Agent(7), Actor::Remote(2)] {
            for (role, name) in cases {
                assert_eq!(
                    pr.evaluate(actor, role, &invoke(name)),
                    Decision::NeedsConfirm,
                    "{actor:?} gửi `{name}` phải chờ xác nhận"
                );
            }
        }
        let p = Policy::default();
        for (role, name) in cases {
            assert_eq!(
                p.evaluate(Actor::Local, role, &invoke(name)),
                Decision::Allow,
                "Local gửi `{name}` vẫn gọi thẳng"
            );
        }
        assert_eq!(
            p.evaluate(Actor::Agent(7), Role::ListItem, &invoke("open")),
            Decision::Allow
        );
    }

    /// **Bổ sung `KT-822`** — `mkdir` là non-destructive: `Agent` được phép gọi trên `List` và
    /// **không** nằm trong `default_destructive()` ⇒ `Allow`; trước sửa `Agent` bị `Deny` vì
    /// chưa có trong scope ⇒ ĐỎ.
    #[test]
    fn agent_mkdir_non_destructive_duoc_phep_tren_list() {
        let p = Policy::default();
        assert_eq!(
            p.evaluate(Actor::Agent(7), Role::List, &invoke("mkdir")),
            Decision::Allow,
            "Agent Invoke mkdir trên List phải Allow (mkdir không nằm trong confirm)"
        );
        let pr = policy_remote_control();
        assert_eq!(
            pr.evaluate(Actor::Remote(2), Role::List, &invoke("mkdir")),
            Decision::Allow
        );
        assert_eq!(
            p.evaluate(Actor::Local, Role::List, &invoke("mkdir")),
            Decision::Allow
        );
    }

    /// **Bổ sung `KT-822` (chốt từ u1-822)** — điều hướng cha `up` trên `List` là non-destructive:
    /// `Agent` được phép (`Allow`), không vào confirm. Trước sửa `Agent` bị `Deny` vì chưa có
    /// trong scope ⇒ ĐỎ. (Test giữ thêm `mkdir` với `arg: Text("x")` và `save`/`rename`/`create`.)
    #[test]
    fn agent_up_va_mkdir_non_destructive_duoc_phep_tren_list() {
        let p = Policy::default();
        assert_eq!(
            p.evaluate(Actor::Agent(7), Role::List, &invoke("up")),
            Decision::Allow,
            "Agent Invoke up trên List phải Allow (up không nằm trong confirm)"
        );
        assert_eq!(
            p.evaluate(Actor::Agent(7), Role::List, &invoke("mkdir")),
            Decision::Allow,
            "Agent Invoke mkdir trên List phải Allow"
        );
        // `save`/`rename`/`create` vẫn là NeedsConfirm cho Agent (đã kiểm ở test khác, kiểm lại tên).
        assert_eq!(
            p.evaluate(Actor::Agent(7), Role::ListItem, &invoke("save")),
            Decision::NeedsConfirm
        );
        assert_eq!(
            p.evaluate(Actor::Agent(7), Role::ListItem, &invoke("rename")),
            Decision::NeedsConfirm
        );
        assert_eq!(
            p.evaluate(Actor::Agent(7), Role::List, &invoke("create")),
            Decision::NeedsConfirm
        );
    }
}
