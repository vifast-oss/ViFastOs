// SPDX-License-Identifier: MIT OR Apache-2.0
//! Vòng Elm (`State`/`Msg`/`update`/`view`) trên keyed diff.
//!
//! App giữ state nghiệp vụ và cài [`App::update`] (thuần) + [`App::view`] (thuần, trả cây `Elem`
//! keyed); SDK giữ identity/`NodeId` và chỉ phát op cho node đổi sau mỗi lượt `update`/`view`.

use alloc::vec::Vec;

use vifast_ui_proto::{Node, NodeId};

use crate::diff::{DiffError, Op, Renderer};
use crate::key::Elem;

/// App Elm-style: `State` + `Msg` + `update` + `view`.
pub trait App {
    /// Trạng thái nghiệp vụ của app (do app sở hữu).
    type State;
    /// Thông điệp đưa vào vòng lặp.
    type Msg;

    /// Cập nhật state theo `msg` (thuần logic, không phát op trực tiếp).
    fn update(&mut self, state: &mut Self::State, msg: Self::Msg);

    /// Dựng cây view keyed từ state (thuần, không sửa state).
    fn view(&self, state: &Self::State) -> Elem;
}

/// Vòng chạy Elm: giữ `app`, `state`, `renderer`; `render`/`dispatch` trả `Vec<Op>` cần gửi.
pub struct Runtime<A: App> {
    app: A,
    state: A::State,
    renderer: Renderer,
}

impl<A: App> Runtime<A> {
    /// Khởi tạo vòng chạy từ app, state ban đầu và renderer (mới hoặc host-root).
    pub fn new(app: A, state: A::State, renderer: Renderer) -> Self {
        Runtime {
            app,
            state,
            renderer,
        }
    }

    /// App (đọc).
    pub fn app(&self) -> &A {
        &self.app
    }

    /// App (sửa — cấu hình/dịch vụ, không phải state nghiệp vụ).
    pub fn app_mut(&mut self) -> &mut A {
        &mut self.app
    }

    /// State hiện tại (đọc).
    pub fn state(&self) -> &A::State {
        &self.state
    }

    /// State hiện tại (sửa trực tiếp — dùng khi áp event gateway như Focus/Commit/Replace).
    pub fn state_mut(&mut self) -> &mut A::State {
        &mut self.state
    }

    /// Renderer (đọc).
    pub fn renderer(&self) -> &Renderer {
        &self.renderer
    }

    /// Renderer (sửa — đồng bộ mirror từ gateway).
    pub fn renderer_mut(&mut self) -> &mut Renderer {
        &mut self.renderer
    }

    /// Frame đầu/không có `Msg`: `view(state)` rồi keyed diff.
    pub fn render(&mut self) -> Result<Vec<Op>, DiffError> {
        let view = self.app.view(&self.state);
        self.renderer.render(&view)
    }

    /// Một lượt Elm: `update(msg)` → `view(state)` → keyed diff → op cần gửi.
    pub fn dispatch(&mut self, msg: A::Msg) -> Result<Vec<Op>, DiffError> {
        self.app.update(&mut self.state, msg);
        let view = self.app.view(&self.state);
        self.renderer.render(&view)
    }

    /// Chuyển `Patched.versions` của gateway cho mirror version.
    pub fn on_patched(&mut self, versions: &[(NodeId, u64)]) {
        self.renderer.on_patched(versions);
    }

    /// Chuyển `TreeUpsert`/echo của gateway cho mirror version.
    pub fn on_tree_upsert(&mut self, node: &Node) {
        self.renderer.on_tree_upsert(node);
    }
}
