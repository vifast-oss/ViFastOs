// SPDX-License-Identifier: MIT OR Apache-2.0
//! `vifast-uigw-guest` (`KT-831`, `D2-373` / U3-4).
//!
//! Guest-side Headless UI Gateway for `product-desktop / profile-general`.
//! `no_std + alloc`, `#![forbid(unsafe_code)]`.
//!
//! Guest là authority duy nhất: Policy + Audit + Confirm chạy ở đây.
//! Host (`tools/vifast-uigw hub --desktop-relay`) chỉ là cầu nối WS <-> serial COBS.
//!
//! # Bố cục module (`KT-863`)
//!
//! * `backend` — `DesktopBackend`: cây ngữ nghĩa desktop, action Files và hàng đợi `Resize`.
//! * `editor` — buffer Editor/Clipboard cố định (`EDITOR_MAX`/`CLIP_MAX`), 0 realloc.
//! * `file_panel` — thao tác panel Files trên `GuestDesktop` (chọn/xoá/poll generation).
//! * `guest` — `GuestDesktop`: bọc `Gateway`, lease/confirm, COBS serial, fast-path terminal.
//! * `text` — helper chuỗi/kích thước thuần, 0 cấp phát.
//! * `ws_guest` — WS RFC 6455 trong guest (`/ws`).
//! * `audit_fs`, `files_fs` — audit bền và `fs.vidl` cho Files.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod audit_fs;
mod backend;
mod editor;
mod elm_desktop;
mod file_panel;
mod file_prompt;
mod files_fs;
mod guest;
pub mod ime;
mod proc_panel;
mod text;
pub mod ws_guest;

// **KT-831** — termsrv (cùng ảnh desktop) đọc audit/actor qua re-export này, không cần phụ thuộc
// trực tiếp `vifast-gateway-core`/`vifast-ui-proto` trong `user/programs`.
pub use audit_fs::{AuditStoreError, FssrvAuditStore, AUDIT_LOG_PATH};
pub use backend::{DesktopBackend, PENDING_RESIZE_MAX};
pub use editor::{CLIP_MAX, EDITOR_MAX, EDITOR_PATH_MAX};
/// **`KT-873`** — Files/Processes/Editor/Notes trên SDK Elm `vifast-ui-elm`.
pub use elm_desktop::{
    DesktopApp, DesktopElm, DesktopState, EditorMeta, Msg, PanelItem, ProcRow, Prompt, PromptKind,
    ELM_BLOCK_IDS, STATUS_WIDTH,
};
pub use file_prompt::PromptOutcome;
pub use files_fs::{DesktopFs, FileItem, ServiceDesktopFs, PREVIEW_MAX};
pub use guest::{FeedResult, GuestDesktop, PendingConfirm};
// **`KT-884`** — nguồn process thật: giải mã `PS_REPLY` + refresh panel Processes (host-test).
pub use proc_panel::{
    decode_ps_reply, format_proc_label, format_proc_label_named, proc_state_name, ProcEntry,
    PROC_LABEL_BUF, PS_PANEL_MAX,
};
pub use vifast_gateway_core::{
    AuditEntry, AuditOutcome, AuditSinkError, AuthError, FsVidl, TokenGrant, TokenProfile,
    TOKEN_DEFAULT_TTL_TICKS, TOKEN_ENTROPY_BYTES, TOKEN_SHORT_TTL_TICKS,
};
pub use vifast_ui_proto::Actor;
pub use ws_guest::{
    WsReject, WsState, WS_HANDSHAKE_MAX, WS_LISTEN_PORT, WS_MAX_CLIENTS, WS_MAX_MESSAGE, WS_RX_CAP,
    WS_SUBPROTOCOL_TOKEN_PREFIX, WS_SUBPROTOCOL_UI, WS_TX_CAP,
};

#[cfg(test)]
mod tests;
