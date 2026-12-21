// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-873`** — `DesktopElm`: **Files/Processes/Editor/Notes trên SDK Elm `vifast-ui-elm`**
//! (`App`/`State`/`Msg`/`update`/`view` + keyed diff `Renderer`).
//!
//! * `Terminal` (cửa sổ 0 + node Terminal + Label `size`) giữ **ngoài** SDK: đường nóng
//!   `apply_backend_text_single_target`/`finish_resize` của `KT-831`/`KT-841b` không đổi 0 byte.
//! * SDK sở hữu 3 cửa sổ: `Files` (chứa `List` `files` + node `editor`), `Processes`, `Text`
//!   (TextField `note` — Notes). Gốc cây là root Gateway (`with_host_root_from`), id con đầu
//!   tiên = `first_child` (sau 3 node Terminal host đã tạo).
//! * Danh tính node theo **key ngữ nghĩa** (tên mục Files, `p<chỉ số>` cho process, …): node
//!   không đổi ⇒ 0 op; node đổi ⇒ đúng 1 `Upsert` (giữ `NodeId`); mục mới ⇒ `Upsert` mục + `Upsert`
//!   cha; mục bị xoá ⇒ `Remove` + `Upsert` cha. **Không** phát `Snapshot` toàn cây.
//! * `Op` của SDK được áp vào `TreeStore` (nguồn sự thật Web/Native/Agent) qua
//!   [`apply_ops`]: thêm bằng `add_node_with_id` (dải id đã `reserve_id_block`), cập nhật tại
//!   chỗ bằng `update_node`, xoá bằng `remove_subtree`; mirror version đồng bộ lại
//!   (`on_tree_upsert`) để dự đoán version khớp cây thật.
//! * Lỗi view/render (`DiffError`, hết block id) là **fail-closed**: 0 op, cây giữ nguyên, không
//!   panic.

use alloc::string::String;
use alloc::vec::Vec;

use vifast_gateway_core::store::TreeStore;
use vifast_ui_elm::{state, App, Elem, IdBlock, Op, Renderer, Runtime};
use vifast_ui_proto::{NodeId, Role, Value};

/// Số id SDK được cấp cho desktop (không tốn heap theo id; NodeId chỉ là số). Block gồm root +
/// node Terminal host + `ELM_BLOCK_IDS` id cho node SDK.
pub const ELM_BLOCK_IDS: u32 = 1024;

pub const ROOT_KEY: &str = "desktop";
pub const WIN_FILES_KEY: &str = "win-files";
pub const EDITOR_KEY: &str = "editor";
pub const WIN_PROCS_KEY: &str = "win-procs";
pub const WIN_TEXT_KEY: &str = "win-text";
pub const NOTE_KEY: &str = "note";
pub const PROMPT_KEY: &str = "prompt";

/// Trần tên mục khi người dùng nhập tạo/đổi tên (byte UTF-8; khớp `fs.vidl` bytes24).
pub const NAME_MAX: usize = 23;

/// Một mục của panel Files (thư mục / tệp) + preview đã đọc khi mở (`open`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelItem {
    pub name: String,
    /// Thư mục — key/nhãn hiển thị thêm `/` (không đổi tên thật trên đĩa).
    pub dir: bool,
    /// Preview ngắn (`PREVIEW_MAX`) của tệp đang mở; xoá khi đổi mục/refresh.
    pub preview: String,
}

impl PanelItem {
    /// Key ngữ nghĩa + nhãn hiển thị (`name` hoặc `name/` cho thư mục).
    pub fn key(&self) -> String {
        let mut key = String::with_capacity(self.name.len() + 1);
        key.push_str(&self.name);
        if self.dir {
            key.push('/');
        }
        key
    }
}

/// Một mục process thật (`PS_REPLY`, `KT-884`) — `pid` chỉ dùng ổn định key/nhãn (hiển thị).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcRow {
    pub pid: u32,
    pub label: String,
}

/// Loại prompt nhập tên tệp/thư mục (phím tắt native `Alt+N`/`Alt+M`/`Alt+W` khi focus Files).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptKind {
    CreateFile,
    CreateDir,
    Rename,
}

impl PromptKind {
    pub fn action(self) -> &'static str {
        match self {
            PromptKind::CreateFile => "create",
            PromptKind::CreateDir => "mkdir",
            PromptKind::Rename => "rename",
        }
    }
    pub fn prefix(self) -> &'static str {
        match self {
            PromptKind::CreateFile => "new file: ",
            PromptKind::CreateDir => "new dir: ",
            PromptKind::Rename => "rename: ",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            PromptKind::CreateFile => "create",
            PromptKind::CreateDir => "mkdir",
            PromptKind::Rename => "rename",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prompt {
    pub kind: PromptKind,
    pub text: String,
}

/// Trạng thái Editor nhìn thấy trong cây (`Label "editor"` dưới Window Files): đường dẫn +
/// status; nội dung buffer vẫn ở `Editor` cố định của `GuestDesktop` (overlay Native).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorMeta {
    pub open: bool,
    pub path: String,
    pub status: &'static str,
}

impl EditorMeta {
    pub fn closed() -> Self {
        Self {
            open: false,
            path: String::new(),
            status: "closed",
        }
    }
    pub fn text(&self) -> String {
        // Chưa từng mở ⇒ "closed" (state khởi tạo). Sau khi đóng, giữ tên tệp: "<path>: closed"
        // — cùng khuôn/cùng cỡ cấp phát với "<path>: opened|saved|editing" để event log (cap 8)
        // không đổi tổng cỡ theo pha (heap marker `editor op=close` ổn định như trước KT-873).
        if !self.open && self.path.is_empty() {
            return String::from("closed");
        }
        // **KT-873** — độ dài chuỗi cố định (`status` đệm space tới `STATUS_WIDTH`) để mọi
        // `Event::Upsert` của Label `editor` có cùng cỡ cấp phát: `event_log` cap 8 clone Node
        // (String theo len) nên tổng heap ring không đổi theo pha/độ lệch vòng
        // (`editor.sh` ca 11: marker `editor op=close` heap 0 tăng qua 10 chu kỳ).
        let mut s = String::with_capacity(self.path.len() + 2 + STATUS_WIDTH);
        s.push_str(&self.path);
        s.push_str(": ");
        s.push_str(self.status);
        while s.len() < self.path.len() + 2 + STATUS_WIDTH {
            s.push(' ');
        }
        s
    }
}

/// **KT-873** — bề rộng cố định của trường `status` trong chuỗi metadata Editor (mọi status của
/// `Editor` ≤ 12 ký tự: `write failed`, `invalid utf8`, `truncated`, `not found`, …).
pub const STATUS_WIDTH: usize = 12;

/// State nghiệp vụ của 4 mặt trên SDK (Files/Processes/Editor/Notes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopState {
    /// Thư mục hiện tại của panel Files (`""` = gốc `/`).
    pub cwd: String,
    pub entries: Vec<PanelItem>,
    pub selected: usize,
    pub procs: Vec<ProcRow>,
    pub note: String,
    pub editor: EditorMeta,
    pub prompt: Option<Prompt>,
    /// **compat `app-rig-kt872`** — ẩn Label `editor` khỏi cây ban đầu để giữ đúng số node/
    /// `NodeId` cũ (app root=10 của KT-872; xem `boot_elm` + `legacy_ids`).
    pub hide_editor: bool,
}

impl DesktopState {
    pub fn new(entries: Vec<PanelItem>, note: String) -> Self {
        Self {
            cwd: String::new(),
            entries,
            selected: 0,
            procs: Vec::new(),
            note,
            editor: EditorMeta::closed(),
            prompt: None,
            hide_editor: false,
        }
    }
}

/// Thông điệp của Elm app desktop.
pub enum Msg {
    /// Danh sách Files của thư mục `cwd` đổi (điều hướng/refresh/tạo/xoá/đổi tên).
    FilesList {
        cwd: String,
        entries: Vec<PanelItem>,
        selected: usize,
    },
    /// Chọn mục `index`; `preview = Some(text)` khi mở tệp thường (xoá preview các mục khác).
    FilesSelect {
        index: usize,
        preview: Option<String>,
    },
    /// Bật/tắt prompt nhập tên.
    Prompt(Option<Prompt>),
    /// Sửa buffer prompt đang mở (gõ/backspace).
    PromptEdit(String),
    /// Danh sách process thật mới (`KT-884`).
    Processes(Vec<ProcRow>),
    /// `SetValue` trên TextField `note` (Notes).
    Note(String),
    /// Editor mở/đóng/đổi status (metadata hiển thị trong cây).
    Editor(EditorMeta),
}

/// App Elm cho desktop (state ở `DesktopState`; logic thuần trong `update`/`view`).
pub struct DesktopApp;

impl App for DesktopApp {
    type State = DesktopState;
    type Msg = Msg;

    #[inline(never)]
    fn update(&mut self, state: &mut DesktopState, msg: Msg) {
        match msg {
            Msg::FilesList {
                cwd,
                entries,
                selected,
            } => {
                state.cwd = cwd;
                state.entries = entries;
                state.selected = if state.entries.is_empty() {
                    0
                } else {
                    selected.min(state.entries.len() - 1)
                };
            }
            Msg::FilesSelect { index, preview } => {
                if index >= state.entries.len() {
                    return;
                }
                let clear_others = preview.is_some();
                for (i, item) in state.entries.iter_mut().enumerate() {
                    if i == index {
                        if let Some(text) = &preview {
                            item.preview.clear();
                            item.preview.push_str(text);
                        }
                    } else if clear_others {
                        item.preview.clear();
                    }
                }
                state.selected = index;
            }
            Msg::Prompt(prompt) => state.prompt = prompt,
            Msg::PromptEdit(text) => {
                if let Some(prompt) = state.prompt.as_mut() {
                    prompt.text = text;
                }
            }
            Msg::Processes(rows) => state.procs = rows,
            Msg::Note(text) => state.note = text,
            Msg::Editor(meta) => state.editor = meta,
        }
    }

    #[inline(never)]
    fn view(&self, state: &DesktopState) -> Elem {
        // Files: Window "Files" (create/mkdir/up) → ListItem (open/select/delete/save/rename)
        //        + Label "prompt" (khi prompt mở) + Label "editor".
        // **`KT-873` fix** — ListItem là con **trực tiếp** của Window Files (như cây trước
        // KT-873): `desktop_sync`/`kt831` đòi `parent == Files window`; hit_test `kt840` đếm
        // mục từ dòng đầu, List lồng thêm sẽ chiếm 1 dòng tiêu đề làm click y=80 lệch index
        // (T2 `@c5f58ccc0` đỏ 4 bước KT-831/840/845/846a). Hành động create/mkdir/up nằm trên
        // Window Files; `files_list_id()` trả Window Files (đích invoke giữ nguyên).
        let mut list_kids: Vec<Elem> = Vec::with_capacity(state.entries.len() + 1);
        for (i, item) in state.entries.iter().enumerate() {
            let mut row = Elem::new(item.key(), Role::ListItem)
                .label(item.key())
                .value(Value::Text(item.preview.clone()))
                .actions(["open", "select", "delete", "save", "rename"]);
            if i == state.selected {
                row = row.state(state::SELECTED);
            }
            list_kids.push(row);
        }
        if let Some(prompt) = &state.prompt {
            let mut text = String::with_capacity(prompt.text.len() + 12);
            text.push_str(prompt.kind.prefix());
            text.push_str(&prompt.text);
            list_kids.push(Elem::new(PROMPT_KEY, Role::Label).label(text));
        }
        if !state.hide_editor {
            list_kids.push(
                Elem::new(EDITOR_KEY, Role::Label)
                    .label("editor")
                    .value(Value::Text(state.editor.text())),
            );
        }
        let win_files = Elem::new(WIN_FILES_KEY, Role::Window)
            .label("Files")
            .actions(["create", "mkdir", "up"])
            .children(list_kids);

        // Processes: ListItem con trực tiếp (key theo chỉ số ô ổn định — đổi nhãn tại chỗ).
        let mut procs: Vec<Elem> = Vec::with_capacity(state.procs.len());
        for (i, row) in state.procs.iter().enumerate() {
            let mut key = String::with_capacity(8);
            key.push('p');
            push_dec(&mut key, i as u32);
            procs.push(Elem::new(key, Role::ListItem).label(row.label.clone()));
        }
        let win_procs = Elem::new(WIN_PROCS_KEY, Role::Window)
            .label("Processes")
            .children(procs);

        // Notes: Window "Text" → TextField "note".
        let note = Elem::new(NOTE_KEY, Role::TextField)
            .label("note")
            .value(Value::Text(state.note.clone()))
            .action("set_value");
        let win_text = Elem::new(WIN_TEXT_KEY, Role::Window)
            .label("Text")
            .children([note]);

        Elem::new(ROOT_KEY, Role::Root).children([win_files, win_procs, win_text])
    }
}

fn push_dec(out: &mut String, mut value: u32) {
    let mut digits = [0u8; 10];
    let mut i = digits.len();
    loop {
        i -= 1;
        digits[i] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    if let Ok(text) = core::str::from_utf8(&digits[i..]) {
        out.push_str(text);
    }
}

/// Vòng SDK + bộ áp op vào `TreeStore`.
pub struct DesktopElm {
    rt: Runtime<DesktopApp>,
    /// **compat `app-rig-kt872`** — id SDK cao sau frame đầu để app root=10 như cây cũ.
    legacy_ids: bool,
}

impl DesktopElm {
    /// Dựng vòng SDK: root Gateway (host), id con đầu tiên `first_child`; `tree.next_id()` phải
    /// đang là `first_child` và `tree.reserve_id_block(ELM_BLOCK_IDS)` cấp đúng dải.
    /// `legacy_ids` (ảnh `app-rig-kt872`): không reserve `ELM_BLOCK_IDS`; frame đầu dùng id
    /// thấp đúng số node cũ (5..9), sau đó nhảy id SDK lên `boot_end+ELM_BLOCK_IDS` và chỉ
    /// reserve đúng số id đã dùng ⇒ app root kế tiếp = 10 (harness KT-872); node SDK mới (process/
    /// file) nhận id cao, không đụng block app 10..25.
    #[inline(never)]
    pub fn new(
        state: DesktopState,
        tree: &mut TreeStore,
        first_child: NodeId,
        legacy_ids: bool,
    ) -> Option<Self> {
        let root = tree.root();
        let extra = first_child.checked_sub(root)?;
        let count = if legacy_ids {
            extra.checked_add(ELM_BLOCK_IDS.checked_mul(2)?)?
        } else {
            extra.checked_add(ELM_BLOCK_IDS)?
        };
        if !legacy_ids {
            tree.reserve_id_block(ELM_BLOCK_IDS)?;
        }
        let block = IdBlock::new(root, count);
        let rt = Runtime::new(
            DesktopApp,
            state,
            Renderer::with_host_root_from(block, first_child),
        );
        Some(Self { rt, legacy_ids })
    }

    /// Frame đầu: `view(state)` → keyed diff → áp op. `false` ⇒ lỗi fail-closed, cây không đổi.
    #[inline(never)]
    pub fn render_first(&mut self, tree: &mut TreeStore) -> bool {
        match self.rt.render() {
            Ok(ops) => {
                apply_ops(&mut self.rt, tree, &ops);
                if self.legacy_ids {
                    self.legacy_ids = false;
                    let boot_end = self.rt.renderer().next_id();
                    let skip_to = boot_end.saturating_add(ELM_BLOCK_IDS);
                    if !self.rt.renderer_mut().skip_ids_to(skip_to) {
                        return false;
                    }
                    let reserve = boot_end.saturating_sub(tree.next_id());
                    if tree.reserve_id_block(reserve).is_none() {
                        return false;
                    }
                }
                true
            }
            Err(_) => false,
        }
    }

    /// Một lượt Elm: `update(msg)` → `view` → keyed diff → áp op. Trả `false` nếu render lỗi
    /// (fail-closed: `Runtime` không commit cây/mirror/id khi lỗi; `TreeStore` không đổi).
    #[inline(never)]
    pub fn dispatch(&mut self, tree: &mut TreeStore, msg: Msg) -> bool {
        match self.rt.dispatch(msg) {
            Ok(ops) => {
                apply_ops(&mut self.rt, tree, &ops);
                true
            }
            Err(_) => false,
        }
    }

    pub fn state(&self) -> &DesktopState {
        self.rt.state()
    }

    /// **`KT-897`** — cập nhật nhãn Processes **tại chỗ** khi số mục không đổi; tránh dựng
    /// `Elem`/`Renderer::render` toàn cây cho mỗi lần shell đổi state process (đỉnh heap ~10 KiB
    /// trên heap 64 KiB, gây `alloc fail size=1560` khi có Confirm đang chờ — `kt861`). Thêm/gỡ
    /// mục vẫn đi `dispatch` đầy đủ để giữ NodeId/keyed diff. `None` ⇒ caller dùng `dispatch`.
    /// `state.procs` được cập nhật để frame render đầy đủ sau không phát nhãn cũ trở lại.
    #[inline(never)]
    pub fn set_processes_in_place(
        &mut self,
        tree: &mut TreeStore,
        rows: &mut Vec<ProcRow>,
    ) -> Option<bool> {
        let window = self.procs_window_id()?;
        let children = tree.get(window)?.children.clone();
        if children.len() != rows.len() || children.iter().any(|id| tree.get(*id).is_none()) {
            return None;
        }
        let mut changed = false;
        for (id, row) in children.iter().copied().zip(rows.iter()) {
            let same = tree.get(id).and_then(|n| n.label.as_deref()) == Some(row.label.as_str());
            if same {
                continue;
            }
            if !tree.update_node(id, |n| n.label = Some(row.label.clone())) {
                return None;
            }
            changed = true;
        }
        self.rt.state_mut().procs = core::mem::take(rows);
        if changed {
            for id in children {
                if let Some(node) = tree.get(id) {
                    self.rt.on_tree_upsert(node);
                }
            }
        }
        Some(changed)
    }

    /// **`KT-873`** — cập nhật metadata Editor **tại chỗ**, **không render toàn cây**: đổi
    /// `state.editor`, `TreeStore::update_node` Label `editor` (1 `Mutation`), rồi đồng bộ version
    /// mirror (`on_tree_upsert`). Dùng khi chỉ Label này đổi (mở/lưu/đóng Editor): tránh churn
    /// BTreeMap/Elem của `Renderer::render` mỗi phím (nguồn fragment free-list làm `editor.sh`
    /// ca 11 dao động). Trả `false` nếu không có node (caller dùng đường `dispatch` đầy đủ).
    #[inline(never)]
    pub fn set_editor_meta(&mut self, tree: &mut TreeStore, meta: EditorMeta) -> bool {
        if self.rt.state().editor == meta {
            return false;
        }
        let Some(id) = self.id_of(&[ROOT_KEY, WIN_FILES_KEY, EDITOR_KEY]) else {
            return self.dispatch(tree, Msg::Editor(meta));
        };
        let value = Value::Text(meta.text());
        if !tree.update_node(id, |n| {
            n.value = value;
        }) {
            return self.dispatch(tree, Msg::Editor(meta));
        }
        self.rt.state_mut().editor = meta;
        if let Some(node) = tree.get(id) {
            self.rt.on_tree_upsert(node);
        }
        true
    }

    pub fn id_of(&self, path: &[&str]) -> Option<NodeId> {
        self.rt.renderer().id_of(path)
    }

    pub fn files_window_id(&self) -> Option<NodeId> {
        self.id_of(&[ROOT_KEY, WIN_FILES_KEY])
    }
    pub fn files_list_id(&self) -> Option<NodeId> {
        // KT-873 fix: ListItem con trực tiếp Window Files; đích create/mkdir/up là Window.
        self.id_of(&[ROOT_KEY, WIN_FILES_KEY])
    }
    pub fn procs_window_id(&self) -> Option<NodeId> {
        self.id_of(&[ROOT_KEY, WIN_PROCS_KEY])
    }
    /// `NodeId` của mục Files thứ `index` (đang sống trong mirror SDK).
    pub fn file_node_id(&self, index: usize) -> Option<NodeId> {
        let state = self.rt.state();
        let item = state.entries.get(index)?;
        let key = item.key();
        self.id_of(&[ROOT_KEY, WIN_FILES_KEY, key.as_str()])
    }
    /// **`KT-896`** — phát `Upsert` cho mục Files `index` dù preview/selection không đổi: hợp
    /// đồng `Invoke open` (harness `KT-861` check12) luôn có delta; `update_node` tăng version,
    /// `on_tree_upsert` giữ mirror SDK khớp cây thật.
    #[inline(never)]
    pub fn notify_file_open(&mut self, tree: &mut TreeStore, index: usize) -> bool {
        let Some(id) = self.file_node_id(index) else {
            return false;
        };
        if !tree.update_node(id, |_| {}) {
            return false;
        }
        let Some(node) = tree.get(id) else {
            return false;
        };
        self.rt.on_tree_upsert(node);
        true
    }
    /// `NodeId` của mục đang chọn (theo `state.selected`).
    pub fn selected_node_id(&self) -> Option<NodeId> {
        let state = self.rt.state();
        if state.entries.is_empty() {
            return None;
        }
        self.file_node_id(state.selected.min(state.entries.len() - 1))
    }
}

/// Áp `Vec<Op>` của SDK vào `TreeStore` thật (nguồn sự thật chung Web/Native/Agent).
///
/// Thứ tự: (1) `Remove` (postorder của SDK) bằng `remove_subtree`; (2) `Upsert` node **mới** bằng
/// `add_node_with_id` (id trong dải đã reserve; cha preorder nên đã có); (3) `Upsert` node **đã
/// có** nhưng nội dung/children khác cây thật ⇒ `update_node` tại chỗ (1 `Mutation`); (4) đồng bộ
/// version mirror từ cây thật (`on_tree_upsert`). Node không đổi thật sự ⇒ 0 mutation/0 `seq`.
#[inline(never)]
pub fn apply_ops(rt: &mut Runtime<DesktopApp>, tree: &mut TreeStore, ops: &[Op]) {
    let mut added: Vec<NodeId> = Vec::new();
    for op in ops {
        if let Op::Remove { id, .. } = op {
            if tree.get(*id).is_some() {
                tree.remove_subtree(*id);
            }
        }
    }
    for op in ops {
        if let Op::Upsert { node, .. } = op {
            if tree.get(node.id).is_some() {
                continue;
            }
            let Some(parent) = node.parent else {
                continue;
            };
            if tree.add_node_with_id(
                node.id,
                parent,
                node.role,
                node.label.as_deref(),
                node.value.clone(),
                &node.actions,
                node.state,
            ) {
                added.push(node.id);
            }
        }
    }
    for op in ops {
        if let Op::Upsert { node, .. } = op {
            if added.contains(&node.id) {
                continue;
            }
            let differs = match tree.get(node.id) {
                Some(cur) => {
                    cur.role != node.role
                        || cur.label != node.label
                        || cur.value != node.value
                        || cur.actions != node.actions
                        || cur.state != node.state
                        || cur.children != node.children
                }
                None => false,
            };
            if differs {
                let _ = tree.update_node(node.id, |cur| {
                    cur.role = node.role;
                    cur.label = node.label.clone();
                    cur.value = node.value.clone();
                    cur.actions = node.actions.clone();
                    cur.state = node.state;
                    cur.children = node.children.clone();
                });
            }
        }
    }
    for op in ops {
        if let Some(actual) = tree.get(op.id()) {
            rt.on_tree_upsert(actual);
        }
    }
}
