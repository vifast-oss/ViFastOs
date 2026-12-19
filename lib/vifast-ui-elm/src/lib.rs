// SPDX-License-Identifier: MIT OR Apache-2.0
//! `vifast-ui-elm` — **KT-871** SDK Rust Elm-style (`State`/`Msg`/`update`/`view`) + keyed diff cho
//! app của Headless UI Gateway (`KT-869`).
//!
//! `no_std + alloc`, `#![forbid(unsafe_code)]`, 0 phụ thuộc ngoài `vifast-ui-proto`.
//!
//! # API ngắn
//!
//! 1. App khai báo cây view keyed bằng [`Elem`]: mỗi node có [`Key`] ngữ nghĩa (duy nhất giữa các
//!    con cùng cha) + `Role`/`label`/`value`/`actions`/`state` + con theo thứ tự.
//! 2. Cài [`App`] (`type State`, `type Msg`, `update`, `view`) — state nghiệp vụ và luật cập nhật
//!    thuộc app; `update`/`view` là logic thuần.
//! 3. [`Runtime`] chạy vòng Elm: [`Runtime::render`] (frame đầu) / [`Runtime::dispatch`] (`update`
//!    → `view` → diff) trả `Vec<Op>` **chỉ cho node mới hoặc node đổi**.
//! 4. [`Renderer`] là lõi keyed diff không phụ thuộc trait:
//!    * `NodeId` ổn định theo key ngữ nghĩa: `(NodeId cha, Key)` → `NodeId`, cấp phát đơn điệu
//!      trong [`IdBlock`] `[base, base + count)` (`base` = root `Window`); id đã phát **không** tái
//!      sử dụng — key bị xoá rồi thêm lại nhận id mới.
//!    * Thứ tự con đổi ⇒ chỉ `Upsert` node cha (children list đổi); `NodeId` của con giữ nguyên.
//!    * Key đổi/move sang cha khác ⇒ `Remove` node cũ + `Upsert` node mới (id mới).
//!    * Xoá cây con ⇒ `Remove` postorder (con trước cha) + `Upsert` cha còn lại.
//!    * **Không** có đường nào phát `Snapshot` toàn cây; frame không đổi trả `Vec` rỗng.
//!    * `expected_version`: node mới `None`; node đổi `Some(v)` theo mirror; node phát ra mang
//!      `version = v + 1`. Mirror đồng bộ lại bằng [`Renderer::on_patched`] /
//!      [`Renderer::on_tree_upsert`] (`Patched.versions` / `TreeUpsert`).
//!    * `Renderer::new` (SDK sở hữu root, frame đầu `Upsert` root) hoặc
//!      [`Renderer::with_host_root`] (gateway đã tạo root tại `base` theo `KT-869` §2.5 — SDK chỉ
//!      phát op cho con).
//!    * Lỗi view (trùng key, root key đổi, hết block id) là [`DiffError`]; `render` lỗi thì trạng
//!      thái renderer + cấp phát id + cây đã phát **không đổi** (fail-closed, không panic).
//!
//! # Nối gateway (`KT-869`/`KT-870`)
//!
//! [`Op`] mang `Node` đầy đủ của protocol (`parent`/`children`/`version`). App bridge `AppOp` của
//! `KT-869` chỉ mang `AppNode` (không `children`, gateway quản `children`/`version`): lớp adapter
//! `KT-870`/`KT-872` bỏ `children`/`version` khi đóng gói và cần chốt cách biểu diễn **thứ tự con**
//! trên dây (thiết kế `KT-869` hiện chưa có op đổi thứ tự; xem journal `KT-871`). Giới hạn v0.1:
//! chưa có `field_kind`/Input (`Focus`/`Commit`/`Replace`) — thuộc `KT-870`/`KT-879`.
//!
//! # Giới hạn & chia batch
//!
//! * Không tự cấp id ngoài [`IdBlock`]; hết block ⇒ `DiffError::IdBlockExhausted`.
//! * [`chunk_ops`] chia `Vec<Op>` thành batch ≤ [`APP_MAX_OPS_PER_PATCH`] cho từng `Patch`.
//! * Hằng `APP_MAX_NODES`/`APP_MAX_OPS_PER_PATCH` khớp `KT-869` §3.2 `[TK]`; gateway vẫn là trọng
//!   tài quota/version.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod diff;
mod elm;
mod key;

pub use diff::{chunk_ops, DiffError, IdBlock, Op, Renderer, APP_MAX_NODES, APP_MAX_OPS_PER_PATCH};
pub use elm::{App, Runtime};
pub use key::{Elem, Key};
pub use vifast_ui_proto::{state, Node, NodeId, Role, Value};
