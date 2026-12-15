// SPDX-License-Identifier: MIT OR Apache-2.0
//! `LiveGuestWorkspace` (`KT-821`): workspace của **guest thật** (`hub --serial ...` trên OS).
//!
//! Khác `DemoWorkspace::new()` (chế độ demo không QEMU / `--demo-workspace`) ở đúng ba điểm:
//! - cây khởi tạo **không** có `README.txt`/`notes.txt` giả và `Terminal` không gieo chữ demo;
//! - `Terminal` chỉ chuyển lệnh qua [`CommandSink`] (chardev guest), không chạy lệnh cục bộ;
//! - tạo/xem/xoá tệp đi về guest (`write`/`cat`/`rm`), không rơi vào map demo trong RAM.
//!
//! Hành vi dùng chung (`run`, `open`/`delete` tệp guest, `register_guest_file`, `guest_files`) nằm
//! trong `demo.rs` và được bọc ở đây để tầng gọi (`HostedServer`) chọn đúng chế độ mà không phải
//! rẽ nhánh ở mọi method.

use alloc::boxed::Box;
use alloc::string::String;

use vifast_ui_proto::{Action, Actor, NodeId};

use crate::demo::{CommandSink, DemoWorkspace};
use crate::gateway::AppBackend;
use crate::store::TreeStore;

/// Workspace live: xem tài liệu module. Dựng bằng [`LiveGuestWorkspace::new`].
pub struct LiveGuestWorkspace {
    inner: DemoWorkspace,
}

impl Default for LiveGuestWorkspace {
    fn default() -> Self {
        Self::new()
    }
}

impl LiveGuestWorkspace {
    pub fn new() -> Self {
        Self {
            inner: DemoWorkspace::new_live(),
        }
    }

    /// Đăng ký nút tệp do guest phát lên (`Files (guest)`) với đường dẫn guest thật.
    pub fn register_guest_file(&mut self, node: NodeId, path: String) {
        self.inner.register_guest_file(node, path);
    }

    /// Số nút tệp guest đang đăng ký (chẩn đoán rò rỉ map khi `ls` được nạp lại nhiều lần).
    pub fn guest_files_len(&self) -> usize {
        self.inner.guest_files_len()
    }

    /// Dọn đăng ký tệp guest cũ trước khi nạp lô `ls` mới.
    pub fn clear_guest_files(&mut self) {
        self.inner.clear_guest_files();
    }

    /// Cắm đích chuyển lệnh terminal ra ngoài (console guest thật).
    pub fn set_command_sink(&mut self, sink: Box<dyn CommandSink>) {
        self.inner.set_command_sink(sink);
    }

    /// **`KT-823`** — gửi lệnh shell thẳng ra console guest (nút `System`/`kill`/`spawn`).
    pub fn send_guest_command(&mut self, cmd: &str) -> Result<(), String> {
        self.inner.send_guest_command(cmd)
    }
}

impl AppBackend for LiveGuestWorkspace {
    fn init(&mut self, tree: &mut TreeStore) {
        self.inner.init(tree);
    }

    fn handle(
        &mut self,
        action: &Action,
        actor: Actor,
        tree: &mut TreeStore,
    ) -> Result<String, String> {
        self.inner.handle(action, actor, tree)
    }
}
