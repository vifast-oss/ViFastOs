// SPDX-License-Identifier: MIT OR Apache-2.0
//! Máy chủ hosted cho Headless UI Gateway: phục vụ Web UI DOM thuần qua HTTP và kết nối client
//! (web/native/agent) qua WebSocket nhị phân dùng chung `vifast-gateway-core`.

use std::collections::BTreeMap;
use std::io;
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

use vifast_gateway_core::{
    ActorScope, AppBackend, AuditEntry, AuditOutcome, AuditSinkError, Delivery, FsSink, Gateway,
    Policy, TreeStore,
};
use vifast_gateway_hosted::{CommandSink, DemoWorkspace, LiveGuestWorkspace};

use crate::bridge::{join_path, FsEntry, SystemInfo};
use vifast_ui_proto::{
    decode_envelope, encode_event, Action, Actor, ClientId, Event, NodeId, Role, Value,
};

use crate::ws::{self, WsFrame};

/// Trần scrollback console giữ trong nút `Terminal` `[TK]`.
const MAX_CONSOLE_BYTES: usize = 32 * 1024;

/// Nhãn cửa sổ chứa danh sách lấy từ guest (G1).
const PROCESSES_LABEL: &str = "Processes";
/// Nhãn `List` con của cửa sổ `Processes` `[TK]`.
const PROCESSES_LIST_LABEL: &str = "Tiến trình";
/// Nhãn cửa sổ tệp lấy từ `ls` của guest (G2-hosted).
const GUEST_FILES_LABEL: &str = "Files (guest)";
/// **`KT-822`** — hành động trên mục `Files (guest)` theo loại: `d` chỉ `open` (`cd` + `ls`),
/// `f`/`l` mang `open` (`cat`), `delete` (`rm`), `save` (`write` + `sync`), `rename` (`mv`).
const GUEST_DIR_ACTIONS: &[&str] = &["open"];
const GUEST_FILE_ACTIONS: &[&str] = &["open", "delete", "save", "rename"];
/// **`KT-822`** — hành động trên `List` của `Files (guest)`: `up` (`cd ..` + `ls`), `mkdir`, `create`.
const GUEST_LIST_ACTIONS: &[&str] = &["up", "mkdir", "create"];
/// Trần số item nhận từ một `Snapshot` của guest `[TK]`.
const MAX_GUEST_ITEMS: usize = 32;
/// **`KT-823`** — cửa sổ `System`: nhãn cửa sổ, năm `Role::Label` và bốn `Role::Button` điều
/// khiển (`refresh`/`sync`/`reboot`/`shutdown`) theo đặc tả `KT-823`.
const SYSTEM_WINDOW_LABEL: &str = "System";
const SYSTEM_LABELS: &[&str] = &["uname", "uptime", "date", "RAM", "Disk"];
const SYSTEM_BUTTONS: &[(&str, &str)] = &[
    ("Làm mới", "refresh"),
    ("Đồng bộ đĩa", "sync"),
    ("Khởi động lại", "reboot"),
    ("Tắt máy", "shutdown"),
];
/// **`KT-823`** — panel/nhóm `Ứng dụng`: các tệp `*.elf` phát hiện từ `Files (guest)`.
const APPS_WINDOW_LABEL: &str = "Ứng dụng";
const APPS_LIST_LABEL: &str = "ELF";
/// Hành động trên mỗi mục tiến trình của `Processes`: `kill <pid>` (bảng `ps`).
const GUEST_PROCESS_ACTIONS: &[&str] = &["kill"];
/// Hành động trên mỗi ứng dụng `.elf`: `spawn <path>` (giữ ảnh shell, khác `run`).
const GUEST_APP_ACTIONS: &[&str] = &["spawn"];

const INDEX_HTML: &[u8] = include_bytes!("../web/index.html");
const PROTO_JS: &[u8] = include_bytes!("../web/proto.js");
const APP_JS: &[u8] = include_bytes!("../web/app.js");

/// Chế độ backend của [`HostedServer`] (`KT-821`):
/// - `Demo`: workspace mẫu trong RAM (`serve`, `hub` không có `--serial`, `--demo-workspace`);
/// - `Live`: workspace của **guest thật** (`hub --serial ...`) — cây sạch, lệnh/tệp đi về guest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceMode {
    Demo,
    Live,
}

/// Backend cụ thể của gateway trong `Hub` — chọn một lần lúc khởi động, không rẽ nhánh theo client.
enum Workspace {
    Demo(DemoWorkspace),
    Live(LiveGuestWorkspace),
}

/// **`KT-823`** — dựng cửa sổ `System` một lần lúc khởi động hub: năm `Label` dữ liệu
/// (`uname`/`uptime`/`date`/`RAM`/`Disk`) và bốn `Button` điều khiển nguồn/đĩa. Hub cập nhật
/// `Label` từ log console thật qua [`HostedServer::ingest_system_text`].
fn install_system_window(gw: &mut Gateway<Workspace>) {
    gw.with_tree(|tree| {
        let root = tree.root();
        let Some(win) = tree.add_node(
            root,
            Role::Window,
            Some(SYSTEM_WINDOW_LABEL),
            Value::None,
            &[],
        ) else {
            return;
        };
        for label in SYSTEM_LABELS {
            tree.add_node(
                win,
                Role::Label,
                Some(label),
                Value::Text(String::from("(chưa có)")),
                &[],
            );
        }
        for (label, action) in SYSTEM_BUTTONS {
            tree.add_node(win, Role::Button, Some(label), Value::None, &[*action]);
        }
    });
}

/// `true` nếu `node` là `Role::Button` con trực tiếp của cửa sổ `System`.
fn is_system_button(tree: &TreeStore, node: NodeId) -> bool {
    let Some(n) = tree.get(node) else {
        return false;
    };
    if n.role != Role::Button {
        return false;
    }
    n.parent
        .and_then(|p| tree.get(p))
        .is_some_and(|p| p.role == Role::Window && p.label.as_deref() == Some(SYSTEM_WINDOW_LABEL))
}

/// Lệnh shell thật cho từng nút `System`. `refresh` hỏi lại bốn lệnh poll (không gửi `uname`:
/// đặc tả `KT-823` chỉ hỏi `uname` một lần sau khi `shell>` xuất hiện lần đầu).
fn system_button_commands(name: &str) -> Option<&'static [&'static str]> {
    match name {
        "refresh" => Some(&["free", "df", "uptime", "date"]),
        "sync" => Some(&["sync"]),
        "reboot" => Some(&["reboot"]),
        "shutdown" => Some(&["shutdown"]),
        _ => None,
    }
}

/// Giá trị `Int` của một mục (`pid` của tiến trình trong `Processes`).
fn item_int_value(tree: &TreeStore, node: NodeId) -> Option<i64> {
    match tree.get(node) {
        Some(n) if n.role == Role::ListItem => match n.value {
            Value::Int(v) => Some(v),
            _ => None,
        },
        _ => None,
    }
}

/// Giá trị `Text` của một mục (đường dẫn ứng dụng `.elf` trong `Ứng dụng`).
fn item_text_value(tree: &TreeStore, node: NodeId) -> Option<String> {
    match tree.get(node) {
        Some(n) if n.role == Role::ListItem => match &n.value {
            Value::Text(s) => Some(s.clone()),
            _ => None,
        },
        _ => None,
    }
}

impl Workspace {
    /// **`KT-823`** — gửi lệnh thẳng ra console guest qua `CommandSink` (nút `System`, `kill`,
    /// `spawn`). Không có sink ⇒ `Err` rõ ràng, không giả vờ đã gửi.
    fn send_guest_command(&mut self, cmd: &str) -> Result<(), String> {
        match self {
            Workspace::Demo(w) => w.send_guest_command(cmd),
            Workspace::Live(w) => w.send_guest_command(cmd),
        }
    }

    /// **`KT-822`** — đăng ký mục guest kèm loại (`f`/`d`/`l`) + đường dẫn đầy đủ.
    fn register_guest_entry(&mut self, node: NodeId, kind: char, path: String) {
        match self {
            Workspace::Demo(w) => w.register_guest_entry(node, kind, path),
            Workspace::Live(w) => w.register_guest_entry(node, kind, path),
        }
    }

    /// **`KT-822`** — nút `List` của `Files (guest)` (nhận `up`/`mkdir`/`create`).
    fn set_guest_list(&mut self, node: NodeId) {
        match self {
            Workspace::Demo(w) => w.set_guest_list(node),
            Workspace::Live(w) => w.set_guest_list(node),
        }
    }

    /// **`KT-822`** — `cwd` hiện tại của guest.
    fn set_guest_cwd(&mut self, cwd: String) {
        match self {
            Workspace::Demo(w) => w.set_guest_cwd(cwd),
            Workspace::Live(w) => w.set_guest_cwd(cwd),
        }
    }

    fn guest_files_len(&self) -> usize {
        match self {
            Workspace::Demo(w) => w.guest_files_len(),
            Workspace::Live(w) => w.guest_files_len(),
        }
    }

    fn clear_guest_files(&mut self) {
        match self {
            Workspace::Demo(w) => w.clear_guest_files(),
            Workspace::Live(w) => w.clear_guest_files(),
        }
    }

    fn set_command_sink(&mut self, sink: Box<dyn CommandSink>) {
        match self {
            Workspace::Demo(w) => w.set_command_sink(sink),
            Workspace::Live(w) => w.set_command_sink(sink),
        }
    }

    /// **`KT-741`** — đường Files có cấu trúc (`fs.vidl`/`fssrv`) cho File Manager guest.
    fn set_fs_sink(&mut self, sink: Box<dyn FsSink>) {
        match self {
            Workspace::Demo(w) => w.set_fs_sink(sink),
            Workspace::Live(w) => w.set_fs_sink(sink),
        }
    }
}

impl AppBackend for Workspace {
    fn init(&mut self, tree: &mut TreeStore) {
        match self {
            Workspace::Demo(w) => w.init(tree),
            Workspace::Live(w) => w.init(tree),
        }
    }

    fn handle(
        &mut self,
        action: &Action,
        actor: Actor,
        tree: &mut TreeStore,
    ) -> Result<String, String> {
        // **`KT-823`** — hành động do hub tạo nút/mục (`System`, `Processes`, `Ứng dụng`) kết thúc
        // ở đây dưới dạng lệnh shell thật (qua `CommandSink`); policy/lease đã kiểm ở gateway.
        if let Action::Invoke { node, name, .. } = action {
            if is_system_button(tree, *node) {
                if let Some(cmds) = system_button_commands(name) {
                    for cmd in cmds {
                        self.send_guest_command(cmd)?;
                    }
                    return Ok(format!("→ guest: {}", cmds.join("; ")));
                }
            }
            if name == "kill" {
                if let Some(pid) = item_int_value(tree, *node) {
                    if pid > 0 {
                        let cmd = format!("kill {pid}");
                        self.send_guest_command(&cmd)?;
                        return Ok(format!("→ guest: {cmd}"));
                    }
                }
            }
            if name == "spawn" {
                if let Some(path) = item_text_value(tree, *node) {
                    if path.ends_with(".elf") {
                        let cmd = format!("spawn {path}");
                        self.send_guest_command(&cmd)?;
                        return Ok(format!("→ guest: {cmd}"));
                    }
                }
            }
        }
        match self {
            Workspace::Demo(w) => w.handle(action, actor, tree),
            Workspace::Live(w) => w.handle(action, actor, tree),
        }
    }
}

/// Dòng khung nhị phân G1 (`# shell: ps-frame … hex=…`) — luôn bị bỏ khỏi Terminal.
const PS_FRAME_PREFIX: &str = "# shell: ps-frame ";

/// Trần phần dòng chưa đủ đang giữ lại chờ chunk sau `[TK]` (chống phình nếu gặp rác không `\n`).
const MAX_CONSOLE_CARRY: usize = 16 * 1024;

/// Bộ lọc text console cho nút `Terminal` (`KT-821`): bỏ khung hex ở mọi chế độ; khi **không** có
/// lệnh người dùng đang chạy (`user == false`) thì bỏ cả bảng `ps`/`ls` của nhịp poll nội bộ.
/// Có carry theo dòng vì chunk serial có thể cắt ngang một dòng.
#[derive(Default)]
struct ConsoleFilter {
    carry: String,
    /// Hub đang có lệnh **người dùng** chạy (Terminal / file manager qua `CommandSink`): mọi dòng
    /// (trừ khung hex) đều hiển thị đầy đủ.
    user: bool,
}

impl ConsoleFilter {
    fn set_user(&mut self, active: bool) {
        self.user = active;
    }

    /// Nạp chunk text console; trả phần **được hiển thị** trên Terminal.
    fn push(&mut self, text: &str) -> String {
        self.carry.push_str(text);
        let mut out = String::new();
        while let Some(pos) = self.carry.find('\n') {
            let line = String::from(&self.carry[..=pos]);
            self.carry.drain(..=pos);
            if !is_hidden_line(&line, self.user) {
                out.push_str(&line);
            }
        }
        if !self.carry.is_empty() {
            if may_be_hidden_prefix(&self.carry, self.user) && self.carry.len() <= MAX_CONSOLE_CARRY
            {
                // Chờ chunk sau để biết đây có phải dòng bị lọc không (không lọt nửa dòng khung).
            } else {
                out.push_str(&self.carry);
                self.carry.clear();
            }
        }
        out
    }
}

/// `true` nếu dòng hoàn chỉnh phải bị ẩn khỏi Terminal.
fn is_hidden_line(line: &str, user: bool) -> bool {
    if line.starts_with(PS_FRAME_PREFIX) {
        return true;
    }
    if user {
        return false;
    }
    line.starts_with("# shell: ps n=")
        || line.starts_with("  pid=")
        || line.starts_with("# shell: ls n=")
        || line.starts_with("  f ")
        || line.starts_with("  d ")
        || line.starts_with("  l ")
        // **`KT-823`** — kết quả poll `System` nội bộ (`uname`/`uptime`/`date`/`free`/`df`) cũng
        // bị ẩn khỏi Terminal khi không có lệnh người dùng; node `System` vẫn được cập nhật từ
        // log thô ở hub (không đi qua bộ lọc này).
        || line.starts_with("# shell: uname ")
        || line.starts_with("# shell: uptime ms=")
        || line.starts_with("# shell: date ")
        || line.starts_with("# shell: free ")
        || line.starts_with("# shell: df ")
}

/// `true` nếu phần dòng chưa có `\n` **có thể** là đầu một dòng bị ẩn ⇒ phải giữ lại chờ.
fn may_be_hidden_prefix(rest: &str, user: bool) -> bool {
    let hit = |p: &str| rest.starts_with(p) || (rest.len() < p.len() && p.starts_with(rest));
    if hit(PS_FRAME_PREFIX) {
        return true;
    }
    if user {
        return false;
    }
    hit("# shell: ps n=")
        || hit("  pid=")
        || hit("# shell: ls n=")
        || hit("  f ")
        || hit("  d ")
        || hit("  l ")
        || hit("# shell: uname ")
        || hit("# shell: uptime ms=")
        || hit("# shell: date ")
        || hit("# shell: free ")
        || hit("# shell: df ")
}

struct Hub {
    gw: Gateway<Workspace>,
    senders: BTreeMap<ClientId, mpsc::Sender<Vec<u8>>>,
    console: ConsoleFilter,
    /// **`KT-822`** — thư mục hiện tại của guest (`# shell: cd`/`pwd`/`ls path=`, bắt đầu `/`).
    guest_cwd: String,
}

impl Hub {
    fn new(lease_ttl_ticks: u64, mode: WorkspaceMode) -> Self {
        let mut policy = Policy::new(120);
        // Cho phép Remote(2) có quyền điều khiển khi thử nghiệm đa client; Remote(1) giữ read-only mặc định
        policy.set_scope(Actor::Remote(2), ActorScope::remote_control());
        let backend = match mode {
            WorkspaceMode::Demo => Workspace::Demo(DemoWorkspace::new()),
            WorkspaceMode::Live => Workspace::Live(LiveGuestWorkspace::new()),
        };
        let mut gw = Gateway::new(backend, "ViFastOs Workspace", lease_ttl_ticks, policy);
        install_system_window(&mut gw);
        Self {
            gw,
            senders: BTreeMap::new(),
            console: ConsoleFilter::default(),
            guest_cwd: String::from("/"),
        }
    }

    fn dispatch(&mut self, deliveries: Vec<Delivery>) {
        for d in deliveries {
            if let Some(tx) = self.senders.get(&d.client) {
                let bytes = encode_event(&d.event);
                if tx.send(bytes).is_err() {
                    self.senders.remove(&d.client);
                }
            }
        }
    }
}

/// Máy chủ chạy trên nền luồng riêng, trả về địa chỉ thực tế (hỗ trợ `:0` cho test song song).
pub struct HostedServer {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    hub: Arc<Mutex<Hub>>,
}

impl HostedServer {
    /// Khởi động ở chế độ **demo** (`DemoWorkspace::new()`) — tương thích cũ cho test/`serve`.
    pub fn start(bind: &str, lease_ttl_ticks: u64) -> io::Result<Self> {
        Self::start_with(bind, lease_ttl_ticks, WorkspaceMode::Demo)
    }

    /// Khởi động ở chế độ **live guest** (`KT-821`): cây sạch, không tệp demo giả.
    pub fn start_live(bind: &str, lease_ttl_ticks: u64) -> io::Result<Self> {
        Self::start_with(bind, lease_ttl_ticks, WorkspaceMode::Live)
    }

    /// Khởi động với chế độ backend chọn tường minh.
    pub fn start_with(bind: &str, lease_ttl_ticks: u64, mode: WorkspaceMode) -> io::Result<Self> {
        // **`KT-867`** — dev `serve`/`hub` cũng chỉ bind loopback, kiểm **trước** `TcpListener::bind`
        // (HTTP/WS trần không có TLS edge đứng trước; non-loopback ⇒ từ chối).
        let bind_addr = crate::net_guard::parse_loopback_bind(bind).map_err(|e| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("từ chối bind {bind}: {e}"),
            )
        })?;
        let listener = TcpListener::bind(bind_addr)?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        let stop = Arc::new(AtomicBool::new(false));
        let hub = Arc::new(Mutex::new(Hub::new(lease_ttl_ticks, mode)));

        // Luồng tick định kỳ (200 ms/tick) để thu hồi writer lease hết hạn
        let stop_tick = Arc::clone(&stop);
        let hub_tick = Arc::clone(&hub);
        thread::spawn(move || {
            let mut tick: u64 = 0;
            while !stop_tick.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(200));
                tick += 1;
                if let Ok(mut h) = hub_tick.lock() {
                    let ds = h.gw.tick(tick);
                    h.dispatch(ds);
                }
            }
        });

        // Luồng accept TCP
        let stop_acc = Arc::clone(&stop);
        let hub_acc = Arc::clone(&hub);
        thread::spawn(move || {
            while !stop_acc.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, peer)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_nodelay(true);
                        let hub_c = Arc::clone(&hub_acc);
                        thread::spawn(move || handle_conn(stream, peer, hub_c));
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(15));
                    }
                    Err(_) => break,
                }
            }
        });

        Ok(Self { addr, stop, hub })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Nối text console guest vào nút `Terminal` của cây (G2-hosted): browser thấy log chạy thật.
    ///
    /// **`KT-821`** — text đi qua [`ConsoleFilter`]: dòng khung `# shell: ps-frame … hex=…` bị bỏ
    /// ở mọi chế độ; khi hub **không** báo lệnh người dùng đang chạy (`set_console_user(false)`),
    /// bảng `ps`/`ls` của nhịp poll nội bộ cũng bị bỏ khỏi Terminal. Lệnh/kết quả người dùng gõ
    /// vẫn hiện đầy đủ (hub bật `set_console_user(true)` lúc ghi lệnh từ `CommandSink` xuống
    /// console và tắt lại khi guest trả `shell>`). Log thô `--log` do hub ghi riêng, **không** đi
    /// qua hàm này.
    /// Trả `1` nếu cập nhật được, `0` nếu không còn gì để hiển thị/chưa có nút `Terminal`/khoá lỗi.
    pub fn append_console(&self, text: &str) -> usize {
        if text.is_empty() {
            return 0;
        }
        let Ok(mut h) = self.hub.lock() else {
            return 0;
        };
        let shown = h.console.push(text);
        if shown.is_empty() {
            return 0;
        }
        let term =
            h.gw.tree()
                .snapshot()
                .into_iter()
                .find(|n| n.role == Role::Terminal)
                .map(|n| n.id);
        let Some(term) = term else {
            return 0;
        };
        let deliveries = h.gw.with_tree(|tree| {
            tree.update_node(term, |n| {
                let mut s = match &n.value {
                    Value::Text(t) => t.clone(),
                    _ => String::new(),
                };
                s.push_str(&shown);
                if s.len() > MAX_CONSOLE_BYTES {
                    s = tail_chars(&s, MAX_CONSOLE_BYTES);
                }
                n.value = Value::Text(s);
            });
        });
        h.dispatch(deliveries);
        1
    }

    /// **`KT-821`** — hub báo có lệnh **người dùng** (Terminal hoặc file manager qua
    /// `CommandSink`, khác nhịp poll nội bộ) đang chạy trên console hay không. Khi `false`,
    /// `append_console` ẩn bảng `ps`/`ls` của nhịp poll nội bộ; khi `true` thì hiện đầy đủ (trừ
    /// khung hex). Chỉ ảnh hưởng phần hiển thị Terminal, không ảnh hưởng `--log` hay các adapter
    /// `ingest_guest_*`.
    pub fn set_console_user(&self, active: bool) {
        if let Ok(mut h) = self.hub.lock() {
            h.console.set_user(active);
        }
    }

    /// **G1/G2-hosted** — `Event::Snapshot` từ guest cập nhật **cửa sổ `Processes`** của cây thay vì
    /// thay cả cây: giữ nguyên `Terminal` (scrollback console) và `Files` của workspace, nếu không
    /// lần `ps` đầu tiên sẽ xoá mất nút `Terminal` ⇒ lệnh browser và log console đứt.
    ///
    /// Trả số item đã áp (0 nếu không phải `Snapshot` hoặc khoá lỗi).
    pub fn ingest_guest_snapshot(&self, ev: &Event) -> usize {
        let Event::Snapshot { nodes, .. } = ev else {
            return 0;
        };
        let items: Vec<(Option<String>, Value, Vec<&'static str>)> = nodes
            .iter()
            .filter(|n| n.parent.is_some())
            .take(MAX_GUEST_ITEMS)
            .map(|n| {
                (
                    n.label.clone(),
                    n.value.clone(),
                    GUEST_PROCESS_ACTIONS.to_vec(),
                )
            })
            .collect();
        self.ingest_guest_items(PROCESSES_LABEL, PROCESSES_LIST_LABEL, items)
    }

    /// **G2-hosted + `KT-822`** — bảng `ls` của guest → cửa sổ `Files (guest)`; cùng đường với
    /// `Processes` (giữ `Terminal`, xoá mục cũ, chặn trần). `List` mang nhãn `cwd` hiện tại (từ
    /// `# shell: cd`/`pwd`/`ls path=` — xem [`Self::ingest_guest_cwd`]); mỗi mục mang đường dẫn
    /// **đầy đủ** (`cwd` + tên) và hành động theo loại: `d` = `["open"]` (→ `cd` + `ls`), `f`/`l`
    /// = `["open", "delete", "save", "rename"]` (→ `cat`/`rm`/`write`+`sync`/`mv`).
    pub fn ingest_guest_files(&self, entries: &[FsEntry]) -> usize {
        let Ok(mut h) = self.hub.lock() else {
            return 0;
        };
        let cwd = h.guest_cwd.clone();
        let specs: Vec<(String, String, char)> = entries
            .iter()
            .take(MAX_GUEST_ITEMS)
            .map(|e| {
                (
                    format!("{} {}", e.kind, e.name),
                    join_path(&cwd, &e.name),
                    e.kind,
                )
            })
            .collect();
        let mut applied = 0usize;
        let mut registered: Vec<(NodeId, char, String)> = Vec::new();
        let mut list_id: Option<NodeId> = None;
        let deliveries = h.gw.with_tree(|tree| {
            let existing: Vec<_> = tree
                .snapshot()
                .into_iter()
                .filter(|n| n.role == Role::Window && n.label.as_deref() == Some(GUEST_FILES_LABEL))
                .collect();
            let list = match existing.first() {
                Some(win) => win
                    .children
                    .first()
                    .copied()
                    .filter(|id| tree.get(*id).is_some()),
                None => None,
            };
            let list = match list {
                Some(id) => id,
                None => {
                    let win = match tree.add_node(
                        tree.root(),
                        Role::Window,
                        Some(GUEST_FILES_LABEL),
                        Value::None,
                        &[],
                    ) {
                        Some(id) => id,
                        None => return,
                    };
                    match tree.add_node(
                        win,
                        Role::List,
                        Some(&cwd),
                        Value::None,
                        GUEST_LIST_ACTIONS,
                    ) {
                        Some(id) => id,
                        None => return,
                    }
                }
            };
            // **`KT-822`** — List phản ánh `cwd` hiện tại và mang `up`/`mkdir`/`create`.
            tree.update_node(list, |n| {
                n.label = Some(cwd.clone());
                n.actions = GUEST_LIST_ACTIONS
                    .iter()
                    .map(|s| String::from(*s))
                    .collect();
            });
            list_id = Some(list);
            for child in tree
                .get(list)
                .map(|n| n.children.clone())
                .unwrap_or_default()
            {
                tree.remove_subtree(child);
            }
            for (label, path, kind) in specs {
                let actions = if kind == 'd' {
                    GUEST_DIR_ACTIONS
                } else {
                    GUEST_FILE_ACTIONS
                };
                if let Some(id) = tree.add_node(
                    list,
                    Role::ListItem,
                    Some(&label),
                    Value::Text(path.clone()),
                    actions,
                ) {
                    applied += 1;
                    registered.push((id, kind, path));
                }
            }
        });
        // Nút cũ đã bị `remove_subtree` khỏi cây nhưng map `guest_files` của backend vẫn giữ
        // ⇒ dọn trước khi đăng ký lô mới (nếu không, mỗi lần `ls` phình map mãi).
        h.gw.backend_mut().set_guest_cwd(cwd);
        if let Some(list) = list_id {
            h.gw.backend_mut().set_guest_list(list);
        }
        h.gw.backend_mut().clear_guest_files();
        for (id, kind, path) in registered {
            h.gw.backend_mut().register_guest_entry(id, kind, path);
        }
        h.dispatch(deliveries);
        // **`KT-823`** — danh sách `*.elf` trong `Files (guest)` → panel `Ứng dụng`.
        drop(h);
        self.ingest_guest_apps(entries);
        applied
    }

    /// **`KT-741`** — áp kết quả `List` **có cấu trúc** từ fssrv (qua `FilesService::list_dir`):
    /// đặt `cwd = path` rồi nạp danh sách (tên + kind + size thật) vào `Files (guest)`. Đây là
    /// điểm vào duy nhất của đường fs.vidl; `ingest_guest_files` (đường text `ls`) giữ nguyên
    /// cho tới khi guest có adapter fs.vidl.
    pub fn ingest_guest_fs_listing(&self, path: &str, entries: &[FsEntry]) -> usize {
        let _ = self.ingest_guest_cwd(path);
        self.ingest_guest_files(entries)
    }

    /// **`KT-741`** — áp nội dung `Read` **có cấu trúc** từ fssrv vào nút `Preview` (cùng đích
    /// với `ingest_guest_cat` của đường text `cat`).
    pub fn ingest_guest_fs_content(&self, path: &str, content: &[u8]) -> usize {
        self.ingest_guest_cat(Some(path), content)
    }

    /// **`KT-822`** — hub theo dõi `cwd` guest từ console (`# shell: cd <path>`, `# shell: pwd
    /// <path>`, `path=<p>` của `# shell: ls n=<n> path=<p>`): lưu lại và cập nhật nhãn `List` của
    /// `Files (guest)` nếu cửa sổ đã có (chưa có thì [`Self::ingest_guest_files`] dùng khi dựng).
    /// Trả `1` nếu nhãn List đã đổi.
    pub fn ingest_guest_cwd(&self, cwd: &str) -> usize {
        if !cwd.starts_with('/') {
            return 0;
        }
        let Ok(mut h) = self.hub.lock() else {
            return 0;
        };
        h.guest_cwd = String::from(cwd);
        h.gw.backend_mut().set_guest_cwd(String::from(cwd));
        let mut applied = 0usize;
        let deliveries = h.gw.with_tree(|tree| {
            if let Some(list) = guest_files_list_id(tree) {
                if tree
                    .get(list)
                    .is_some_and(|n| n.label.as_deref() != Some(cwd))
                {
                    tree.update_node(list, |n| n.label = Some(String::from(cwd)));
                    applied = 1;
                }
            }
        });
        h.dispatch(deliveries);
        applied
    }

    /// **`KT-822`** — nội dung `cat <path>` bắt từ console (giữa lệnh và dòng `# shell: cat ok
    /// bytes=<n> first=…`) → cập nhật nút `Preview` (Role::Label, `Value::Text`) trong cửa sổ
    /// `Files`: nhãn `Preview: <path>`. Trả `1` nếu nút Preview tồn tại và đã cập nhật.
    pub fn ingest_guest_cat(&self, path: Option<&str>, content: &[u8]) -> usize {
        let Ok(mut h) = self.hub.lock() else {
            return 0;
        };
        let label = match path {
            Some(p) => format!("Preview: {p}"),
            None => String::from("Preview"),
        };
        let text = tail_chars(&String::from_utf8_lossy(content), MAX_CONSOLE_BYTES);
        let mut applied = 0usize;
        let deliveries = h.gw.with_tree(|tree| {
            let Some(id) = preview_node_id(tree) else {
                return;
            };
            if tree.update_node(id, |n| {
                n.label = Some(label.clone());
                n.value = Value::Text(text.clone());
            }) {
                applied = 1;
            }
        });
        h.dispatch(deliveries);
        applied
    }

    /// **`KT-823`** — cập nhật cửa sổ `Ứng dụng`: các tệp `*.elf` (loại `f`) phát hiện từ
    /// `Files (guest)`, mỗi mục mang hành động `spawn` (giữ ảnh shell, khác `run`).
    pub fn ingest_guest_apps(&self, entries: &[FsEntry]) -> usize {
        let items: Vec<(Option<String>, Value, Vec<&'static str>)> = entries
            .iter()
            .filter(|e| e.kind == 'f' && e.name.ends_with(".elf"))
            .take(MAX_GUEST_ITEMS)
            .map(|e| {
                (
                    Some(e.name.clone()),
                    Value::Text(format!("/{}", e.name)),
                    GUEST_APP_ACTIONS.to_vec(),
                )
            })
            .collect();
        self.ingest_guest_items(APPS_WINDOW_LABEL, APPS_LIST_LABEL, items)
    }

    /// **`KT-823`** — cập nhật các `Role::Label` của cửa sổ `System` từ log console đã parse
    /// (`uname`/`uptime`/`date`/`free`/`df`). Trường nào chưa có trong log thì giữ nguyên nhãn cũ.
    /// Trả số nhãn đã cập nhật.
    pub fn ingest_system_text(&self, info: &SystemInfo) -> usize {
        let mut updates: Vec<(&str, String)> = Vec::new();
        if let Some(uname) = &info.uname {
            updates.push(("uname", uname.clone()));
        }
        if let Some(ms) = info.uptime_ms {
            updates.push(("uptime", format!("{ms} ms")));
        }
        if let Some(date) = &info.date {
            updates.push(("date", date.clone()));
        }
        if let Some((free, total)) = info.mem_kib {
            updates.push(("RAM", format!("{free}/{total} KiB")));
        }
        if let Some((used, total)) = info.disk_blocks {
            updates.push(("Disk", format!("{used}/{total} block")));
        }
        if updates.is_empty() {
            return 0;
        }
        let Ok(mut h) = self.hub.lock() else {
            return 0;
        };
        let mut changed = 0usize;
        let deliveries = h.gw.with_tree(|tree| {
            let Some(win) = tree
                .snapshot()
                .into_iter()
                .find(|n| n.role == Role::Window && n.label.as_deref() == Some(SYSTEM_WINDOW_LABEL))
                .map(|n| n.id)
            else {
                return;
            };
            for (label, value) in &updates {
                let target = tree
                    .snapshot()
                    .into_iter()
                    .find(|n| {
                        n.role == Role::Label
                            && n.parent == Some(win)
                            && n.label.as_deref() == Some(*label)
                    })
                    .map(|n| n.id);
                if let Some(id) = target {
                    let same = tree
                        .get(id)
                        .is_some_and(|n| matches!(&n.value, Value::Text(t) if t == value));
                    if !same && tree.update_node(id, |n| n.value = Value::Text(value.clone())) {
                        changed += 1;
                    }
                }
            }
        });
        h.dispatch(deliveries);
        changed
    }

    /// Hạ tầng chung: tìm/tạo cửa sổ + `List` con theo nhãn, xoá mục cũ, thêm mục mới.
    fn ingest_guest_items(
        &self,
        window_label: &str,
        list_label: &str,
        items: Vec<(Option<String>, Value, Vec<&'static str>)>,
    ) -> usize {
        let Ok(mut h) = self.hub.lock() else {
            return 0;
        };
        let mut applied = 0usize;
        let deliveries = h.gw.with_tree(|tree| {
            let existing: Vec<_> = tree
                .snapshot()
                .into_iter()
                .filter(|n| n.role == Role::Window && n.label.as_deref() == Some(window_label))
                .collect();
            let list = match existing.first() {
                Some(win) => win
                    .children
                    .first()
                    .copied()
                    .filter(|id| tree.get(*id).is_some()),
                None => None,
            };
            let list = match list {
                Some(id) => id,
                None => {
                    let win = match tree.add_node(
                        tree.root(),
                        Role::Window,
                        Some(window_label),
                        Value::None,
                        &[],
                    ) {
                        Some(id) => id,
                        None => return,
                    };
                    match tree.add_node(win, Role::List, Some(list_label), Value::None, &[]) {
                        Some(id) => id,
                        None => return,
                    }
                }
            };
            for child in tree
                .get(list)
                .map(|n| n.children.clone())
                .unwrap_or_default()
            {
                tree.remove_subtree(child);
            }
            for (label, value, actions) in items {
                let label_ref = label.as_deref();
                if tree
                    .add_node(list, Role::ListItem, label_ref, value, &actions)
                    .is_some()
                {
                    applied += 1;
                }
            }
        });
        h.dispatch(deliveries);
        applied
    }

    /// Nạp nhiều sự kiện từ guest: `Snapshot` đi qua adapter **giữ Terminal** ([`Self::ingest_guest_snapshot`]),
    /// biến thể khác đi đường thô. Trả số sự kiện áp được.
    pub fn ingest_guest_events(&self, events: Vec<Event>) -> usize {
        let mut applied = 0;
        for ev in events {
            if matches!(ev, Event::Snapshot { .. }) {
                if self.ingest_guest_snapshot(&ev) > 0 {
                    applied += 1;
                }
            } else if self.ingest_events(vec![ev]) > 0 {
                applied += 1;
            }
        }
        applied
    }

    /// **G4-hosted** — nhật ký kiểm toán của gateway dưới dạng **JSONL** (mỗi dòng một bản ghi).
    ///
    /// Gateway giữ audit trong bộ nhớ; hub ghi thêm ra tệp (`--audit-log`) và phục vụ `GET /audit`
    /// để agent/người vận hành đọc được **cùng** dữ liệu — chưa cần kernel hay `fssrv` ghi bền.
    pub fn audit_jsonl(&self) -> String {
        self.hub.lock().map(|h| audit_jsonl(&h)).unwrap_or_default()
    }

    /// Cắm đích nhận lệnh terminal: browser gõ lệnh → host chuyển ra chardev của guest.
    /// Dòng JSON chẩn đoán (cùng dữ liệu route `GET /health` phục vụ).
    pub fn health_jsonl(&self) -> String {
        self.hub.lock().map(|h| health_json(&h)).unwrap_or_default()
    }

    /// Số khoá khử trùng lặp còn giữ (chẩn đoán rò rỉ khi client kết nối/ngắt liên tục).
    pub fn dedupe_len(&self) -> usize {
        self.hub.lock().map(|h| h.gw.dedupe_len()).unwrap_or(0)
    }

    /// Số nút tệp guest backend đang đăng ký (chẩn đoán rò rỉ map khi `ls` được nạp lại).
    pub fn guest_files_len(&self) -> usize {
        self.hub
            .lock()
            .map(|h| h.gw.backend().guest_files_len())
            .unwrap_or(0)
    }

    /// **DM-11 lát host (`KT-753`)**: gắn đích ghi audit xuống tệp. Mỗi bản ghi được ghi +
    /// đồng bộ **trong** `record_audit`, tức **trước** khi `Ack` chảy về client — thay thế
    /// thread poll 300 ms cũ (vẫn mất entry trong cửa sổ poll khi hub chết). Trả `Err` nếu
    /// không mở được tệp (để hub báo rõ thay vì lặng lẽ mất audit). Gọi một lần lúc khởi động.
    pub fn set_audit_file(&self, path: &std::path::Path) -> std::io::Result<()> {
        use std::io::Write as _;
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        let file = std::sync::Arc::new(std::sync::Mutex::new(file));
        let mut hub = self
            .hub
            .lock()
            .map_err(|_| std::io::Error::other("hub khoá hỏng"))?;
        // **`KT-866`** — sink trả `Err` khi ghi/sync lỗi ⇒ policy chuyển read-only, action ghi
        // không được Ack `Allowed` (fail-closed thay vì nuốt lỗi như trước).
        hub.gw.set_audit_sink(Box::new(move |entry: &AuditEntry| {
            let line = audit_line(entry);
            let mut f = file.lock().map_err(|_| AuditSinkError("audit-lock"))?;
            f.write_all(line.as_bytes())
                .map_err(|_| AuditSinkError("audit-write"))?;
            f.sync_all().map_err(|_| AuditSinkError("audit-sync"))?;
            Ok(())
        }));
        Ok(())
    }

    pub fn set_command_sink(&self, sink: Box<dyn CommandSink>) {
        if let Ok(mut h) = self.hub.lock() {
            h.gw.backend_mut().set_command_sink(sink);
        }
    }

    /// **`KT-741`** — cắm đích nhận [`FsRequest`](vifast_gateway_core::FsRequest) có cấu trúc.
    /// Không cắm ⇒ File Manager guest đi đường shell `KT-822` (không hồi quy U1). Adapter
    /// (`user/uigw`/hub) thực thi qua `FilesService<B: FsVidl>` rồi trả kết quả vào cây bằng
    /// [`Self::ingest_guest_fs_listing`]/[`Self::ingest_guest_fs_content`].
    pub fn set_fs_sink(&self, sink: Box<dyn FsSink>) {
        if let Ok(mut h) = self.hub.lock() {
            h.gw.backend_mut().set_fs_sink(sink);
        }
    }

    /// Nạp sự kiện do **bridge ở host** sinh ra (G1-a2): `Snapshot` từ console guest thay cây của
    /// gateway rồi phát cho client đã attach. Trả số sự kiện áp được.
    pub fn ingest_events(&self, events: Vec<Event>) -> usize {
        let mut applied = 0;
        let Ok(mut h) = self.hub.lock() else {
            return 0;
        };
        let mut deliveries = Vec::new();
        for ev in events {
            if let Ok(ds) = h.gw.ingest(&ev) {
                applied += 1;
                deliveries.extend(ds);
            }
        }
        h.dispatch(deliveries);
        applied
    }

    pub fn audit_len(&self) -> usize {
        self.hub
            .lock()
            .map(|h| h.gw.policy().audit_log().len())
            .unwrap_or(0)
    }

    /// **`KT-898`** — số client đã attach xong (đọc từ gateway); test `agent_follow` dùng để
    /// đồng bộ thay cho `sleep(500 ms)` cố định.
    pub fn attached_clients(&self) -> usize {
        self.hub
            .lock()
            .map(|h| h.gw.attached_clients())
            .unwrap_or(0)
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Drop for HostedServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn parse_actor(path: &str, peer_ip: IpAddr) -> Actor {
    let query = path.split_once('?').map(|(_, q)| q).unwrap_or("");
    let mut role = "remote";
    let mut id: u32 = 1;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            match k {
                "role" => role = v,
                "id" => id = v.parse().unwrap_or(1),
                _ => {}
            }
        }
    }
    match role {
        // R4: chỉ kết nối loopback mới được nhận vai `Local` trong chế độ hosted
        "local" if peer_ip.is_loopback() => Actor::Local,
        "agent" => Actor::Agent(id),
        _ => Actor::Remote(id),
    }
}

/// Tham số `since` của `GET /audit`: số bản ghi client đã nhận (chỉ số bắt đầu của phần delta).
/// Thiếu hoặc hỏng ⇒ `None` (trả toàn bộ — không mất bằng chứng).
fn audit_since(path: &str) -> Option<usize> {
    let query = path.split_once('?').map(|(_, q)| q)?;
    for pair in query.split('&') {
        if let Some(v) = pair.strip_prefix("since=") {
            if let Ok(n) = v.parse::<usize>() {
                return Some(n);
            }
        }
    }
    None
}

/// **Chẩn đoán sống** (`GET /health`): một dòng JSON với số liệu vận hành tối thiểu —
/// `seq` hiện tại, số nút trong cây, số bản ghi audit, số khoá khử trùng lặp đang giữ.
/// Trước đây phải vào trong tiến trình mới đo được rò rỉ cache; nay `curl` một lần là thấy.
fn health_json(hub: &Hub) -> String {
    let gw = &hub.gw;
    format!(
        "{{\"seq\":{},\"nodes\":{},\"audit\":{},\"dedupe_keys\":{},\"clients\":{}}}\n",
        gw.seq(),
        gw.tree().len(),
        gw.policy().audit_log().len(),
        gw.dedupe_len(),
        hub.senders.len(),
    )
}

/// Nhật ký kiểm toán JSONL từ trạng thái hub (dùng cho cả `HostedServer::audit_jsonl` và route
/// `GET /audit`).
fn audit_jsonl(hub: &Hub) -> String {
    audit_lines(hub, 0).0
}

/// JSONL các bản ghi từ chỉ số `start` (0 = từ đầu); trả kèm tổng số hiện có. Dùng cho
/// `GET /audit?since=N` để web poll delta thay vì tải lại cả nhật ký mỗi 2 s.
fn audit_jsonl_from(hub: &Hub, start: usize) -> (String, usize) {
    audit_lines(hub, start)
}

/// Như [`audit_jsonl`] nhưng chỉ từ bản ghi thứ `start` (để hub ghi **nối** ra tệp).
/// Một bản ghi audit thành một dòng JSONL (dùng chung cho `GET /audit` và sink ghi đĩa đồng bộ).
fn audit_line(e: &AuditEntry) -> String {
    let actor = match e.actor {
        Actor::Local => String::from("local"),
        Actor::Remote(id) => format!("remote:{id}"),
        Actor::Agent(id) => format!("agent:{id}"),
        // **`KT-870`** — audit app bridge (không phải client; không parse được từ query).
        Actor::App(id) => format!("app:{id}"),
    };
    let outcome = match e.outcome {
        AuditOutcome::Allowed => String::from("allowed"),
        AuditOutcome::LeaseGranted => String::from("lease-granted"),
        AuditOutcome::PendingConfirm(t) => format!("pending:{t}"),
        AuditOutcome::Confirmed(t) => format!("confirmed:{t}"),
        AuditOutcome::ConfirmDenied(t) => format!("confirm-denied:{t}"),
        AuditOutcome::Rejected(r) => format!("rejected:{r}"),
    };
    let node = e
        .node
        .map(|n| n.to_string())
        .unwrap_or_else(|| String::from("null"));
    format!(
        "{{\"seq\":{},\"tick\":{},\"client\":{},\"actor\":\"{}\",\"action\":{},\"node\":{},\"summary\":\"{}\",\"outcome\":\"{}\"}}\n",
        e.seq,
        e.tick,
        e.client,
        actor,
        e.action_id,
        node,
        escape_json(&e.summary),
        outcome
    )
}

fn audit_lines(hub: &Hub, start: usize) -> (String, usize) {
    let log = hub.gw.policy().audit_log();
    let total = log.len();
    let mut out = String::new();
    for e in log.iter().skip(start) {
        out.push_str(&audit_line(e));
    }
    (out, total)
}

/// Thoát ký tự cho chuỗi JSON (đủ cho `summary` kiểm toán).
fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn handle_conn(mut stream: TcpStream, peer: SocketAddr, hub: Arc<Mutex<Hub>>) {
    let Ok(req) = ws::read_http_request(&mut stream) else {
        return;
    };
    let clean_path = req
        .path
        .split_once('?')
        .map(|(p, _)| p)
        .unwrap_or(&req.path);

    if clean_path == "/ws" {
        let Some(key) = req.ws_key else {
            let _ = ws::write_http_response(
                &mut stream,
                "400 Bad Request",
                "text/plain",
                b"need websocket",
            );
            return;
        };
        if ws::write_ws_upgrade(&mut stream, &key).is_err() {
            return;
        }
        let actor = parse_actor(&req.path, peer.ip());
        serve_ws(stream, actor, hub);
        return;
    }

    match clean_path {
        "/" | "/index.html" => {
            let _ = ws::write_http_response(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                INDEX_HTML,
            );
        }
        "/proto.js" => {
            let _ = ws::write_http_response(
                &mut stream,
                "200 OK",
                "application/javascript; charset=utf-8",
                PROTO_JS,
            );
        }
        "/health" => {
            // Chẩn đoán sống một dòng JSON (seq/nodes/audit/dedupe_keys/clients) — không cần WS.
            let body = hub.lock().map(|h| health_json(&h)).unwrap_or_default();
            let _ = ws::write_http_response(
                &mut stream,
                "200 OK",
                "application/json; charset=utf-8",
                body.as_bytes(),
            );
        }
        "/audit" => {
            // G4-hosted: nhật ký kiểm toán cho agent/người vận hành (JSONL, một dòng một bản ghi).
            // Không query = toàn bộ như cũ; `?since=N` (N = số bản ghi đã nhận) chỉ trả phần sau mốc.
            let body = match audit_since(&req.path) {
                Some(start) => hub
                    .lock()
                    .map(|h| audit_jsonl_from(&h, start).0)
                    .unwrap_or_default(),
                None => hub.lock().map(|h| audit_jsonl(&h)).unwrap_or_default(),
            };
            let _ = ws::write_http_response(
                &mut stream,
                "200 OK",
                "application/x-ndjson; charset=utf-8",
                body.as_bytes(),
            );
        }
        "/app.js" => {
            let _ = ws::write_http_response(
                &mut stream,
                "200 OK",
                "application/javascript; charset=utf-8",
                APP_JS,
            );
        }
        _ => {
            let _ =
                ws::write_http_response(&mut stream, "404 Not Found", "text/plain", b"not found");
        }
    }
}

fn serve_ws(mut reader: TcpStream, actor: Actor, hub: Arc<Mutex<Hub>>) {
    let Ok(mut writer) = reader.try_clone() else {
        return;
    };
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let cid = {
        let Ok(mut h) = hub.lock() else {
            return;
        };
        let (cid, hello) = h.gw.connect(actor);
        h.senders.insert(cid, tx);
        h.dispatch(vec![hello]);
        cid
    };

    // Luồng ghi riêng để broadcast không chặn luồng đọc
    thread::spawn(move || {
        while let Ok(payload) = rx.recv() {
            if ws::write_frame(&mut writer, 0x2, &payload, None).is_err() {
                break;
            }
        }
    });

    loop {
        match ws::read_frame(&mut reader, true) {
            Ok(WsFrame::Binary(bytes)) => {
                if let Ok(env) = decode_envelope(&bytes) {
                    if let Ok(mut h) = hub.lock() {
                        let ds = h.gw.handle_envelope(cid, env);
                        h.dispatch(ds);
                    }
                }
            }
            Ok(WsFrame::Ping(p)) => {
                let _ = ws::write_frame(&mut reader, 0xA, &p, None);
            }
            Ok(WsFrame::Pong(_)) => {}
            Ok(WsFrame::Close) | Err(_) => break,
        }
    }

    if let Ok(mut h) = hub.lock() {
        h.senders.remove(&cid);
        let ds = h.gw.disconnect(cid);
        h.dispatch(ds);
    }
}

/// Cắt chuỗi còn `max` byte cuối nhưng **không** cắt giữa ký tự UTF-8.
fn tail_chars(s: &str, max: usize) -> String {
    if s.len() <= max {
        return String::from(s);
    }
    let mut start = s.len() - max;
    while start < s.len() && !s.is_char_boundary(start) {
        start += 1;
    }
    String::from(&s[start..])
}

/// **`KT-822`** — nút `List` con của cửa sổ `Files (guest)` (nếu đã dựng).
fn guest_files_list_id(tree: &TreeStore) -> Option<NodeId> {
    let win = tree
        .snapshot()
        .into_iter()
        .find(|n| n.role == Role::Window && n.label.as_deref() == Some(GUEST_FILES_LABEL))?;
    win.children
        .iter()
        .copied()
        .find(|id| tree.get(*id).is_some_and(|n| n.role == Role::List))
}

/// **`KT-822`** — nút `Preview` (Role::Label) trong cửa sổ `Files` của workspace.
fn preview_node_id(tree: &TreeStore) -> Option<NodeId> {
    let files_win = tree
        .snapshot()
        .into_iter()
        .find(|n| n.role == Role::Window && n.label.as_deref() == Some("Files"));
    if let Some(win) = files_win {
        if let Some(id) = win
            .children
            .iter()
            .copied()
            .find(|id| tree.get(*id).is_some_and(|n| n.role == Role::Label))
        {
            return Some(id);
        }
    }
    tree.snapshot()
        .into_iter()
        .find(|n| n.role == Role::Label)
        .map(|n| n.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loopback() -> IpAddr {
        IpAddr::from([127, 0, 0, 1])
    }

    fn remote_ip() -> IpAddr {
        IpAddr::from([10, 0, 0, 7])
    }

    /// D: khoá hành vi `parse_actor` với query trùng key / giá trị lạ / thiếu key — server **không**
    /// đổi ngữ nghĩa: key trùng thì phần tử **cuối** thắng; `id` hỏng ⇒ 1; thiếu `role` ⇒ `remote`;
    /// `role` lạ ⇒ `remote`; chỉ loopback mới được `local`.
    #[test]
    fn parse_actor_trung_key_va_gia_tri_la_giu_nguyen_ngu_nghia() {
        assert_eq!(
            parse_actor("/ws?role=agent&id=8&id=1", loopback()),
            Actor::Agent(1),
            "id trùng: phần tử cuối thắng (hợp đồng hiện tại)"
        );
        assert_eq!(
            parse_actor("/ws?role=local&role=agent&id=2", loopback()),
            Actor::Agent(2),
            "role trùng: phần tử cuối thắng"
        );
        assert_eq!(
            parse_actor("/ws", loopback()),
            Actor::Remote(1),
            "thiếu role/id ⇒ remote:1"
        );
        assert_eq!(
            parse_actor("/ws?id=5", loopback()),
            Actor::Remote(5),
            "thiếu role ⇒ remote với id đã cho"
        );
        assert_eq!(
            parse_actor("/ws?role=agent&id=abc", loopback()),
            Actor::Agent(1),
            "id không phải số ⇒ 1"
        );
        assert_eq!(
            parse_actor("/ws?role=agent&id=8&id=abc", loopback()),
            Actor::Agent(1),
            "id hỏng ở phần tử cuối ⇒ 1 (không giữ id cũ)"
        );
        assert_eq!(
            parse_actor("/ws?role=admin&id=3", loopback()),
            Actor::Remote(3),
            "role lạ ⇒ remote"
        );
        assert_eq!(
            parse_actor("/ws?role=local", loopback()),
            Actor::Local,
            "loopback + role=local ⇒ Local"
        );
        assert_eq!(
            parse_actor("/ws?role=local&id=4", remote_ip()),
            Actor::Remote(4),
            "không phải loopback ⇒ không được Local"
        );
    }
}
