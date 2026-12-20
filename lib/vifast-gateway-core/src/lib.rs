// SPDX-License-Identifier: MIT OR Apache-2.0
//! `vifast-gateway-core` — lõi trung tâm của Headless UI Gateway (tầng 5, `no_std + alloc`,
//! `#![forbid(unsafe_code)]`, 0 phụ thuộc ngoài).
//!
//! Dùng chung ở hai nơi:
//! - Chế độ **hosted** (`tools/vifast-uigw`) để phát triển UI/protocol tính bằng giây không cần kernel;
//! - Dịch vụ U-mode (`user/uigw`, pha G1) chạy thật trong ViFastOs trên IPC `.vidl` + COBS/serial.
//!
//! **`KT-881`** (`ADR-877-04`) — `DemoWorkspace`/`LiveGuestWorkspace` (giàn giáo host, fixture) đã
//! tách sang crate host-only `vifast-gateway-hosted`; lõi này là nguồn dùng chung guest, không
//! chứa đường demo/console-parse nào.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod app;
pub mod audit_head;
pub mod audit_store;
pub mod auth;
pub mod crypto;
pub mod fs;
pub mod gateway;
pub mod ime;
pub mod input;
pub mod policy;
mod policy_gate;
mod sha256;
pub mod store;

pub use app::{AppPatched, AppRegistered, APP_EVENT_QUEUE_MAX};
pub use audit_head::{
    extract_head, parse_head_line, write_head_marker, AuditHead, HeadMarker, HEAD_MARKER_MAX,
    HEAD_MARKER_PREFIX,
};
pub use audit_store::{
    crc32, decode_audit, encode_audit, encode_audit_chained, recover, AuditRead, EncodeError,
    Recovery, CHAIN_DOMAIN, FLAG_HASH_CHAIN, FLAG_SUMMARY_TRUNCATED, GENESIS_HASH, HEADER_LEN,
    MAX_RECORD, MAX_SUMMARY_BYTES,
};
pub use auth::{
    token_hash, AuthError, AuthRegistry, ResolvedToken, TokenGrant, TokenProfile, TokenRecord,
    TokenRevocation, MAX_TOKENS, TOKEN_DEFAULT_TTL_TICKS, TOKEN_ENTROPY_BYTES, TOKEN_LEN,
    TOKEN_MAX_TTL_TICKS, TOKEN_PREFIX, TOKEN_SHORT_TTL_TICKS,
};
pub use fs::{FilesService, FsEntry, FsError, FsKind, FsRequest, FsSink, FsVidl};
pub use gateway::{AppBackend, BackendTextOutcome, ClientMirror, Delivery, Gateway, MAX_EVENT_LOG};
pub use ime::{EngineContext, EngineUpdate, ImeEngine, ImeSession, NoEngine};
pub use input::{
    InputCounters, InputFocus, InputHub, InputReject, MAX_PENDING_KEYS, MAX_PREEDIT_CHARS,
};
pub use policy::{
    ActorScope, AuditEntry, AuditOutcome, AuditSink, AuditSinkError, Decision, Policy,
};
pub use store::{Mutation, TreeStore};
pub use vifast_ui_proto::appbr::AppRejectCode;
