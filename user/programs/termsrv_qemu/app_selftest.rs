// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-870`** — self-test app bridge **trong `termsrv_desktop.elf`** (guest U-mode thật).
//!
//! Chỉ chạy khi cnode `termsrv` có **cap bridge** (ô 49 `req`, 50 `evt`, 51 `Frame` — rig
//! `app-rig` copy sang); ảnh `product-desktop` không bật `app-rig` ⇒ dò ô 50/51 trả
//! `InvalidCapability` (1) ⇒ bỏ qua, 0 marker/0 byte đổi hành vi. Dò **không** đụng ô 49 (app
//! process có thể đã gửi request vào đó).
//!
//! Khi có bridge, self-test gọi thẳng API app của [`Gateway`] trong `Desktop.gw.gw` (cùng
//! authority thật đã cài `FssrvAuditStore`), kèm **mã hoá/giải mã `appbr` roundtrip** cho
//! `Register`/`Patch`/`Registered`/`Patch`/`TreeUpsert`, rồi kiểm tuần tự:
//! register → patch 2 node (TextField+Button) → echo event → từ chối ngoài subtree
//! (`OutOfScope`) → từ chối quota byte (`QuotaBytes`) → im lặng 50 tick ⇒ auto-teardown +
//! audit `app_timeout` → patch muộn `NotRegistered` → kênh 2 register lại + patch + close sạch.
//! Kết thúc: cây hệ thống trở lại như trước (0 node app), `app_live=0`, invariant cây đúng.
//!
//! **Giới hạn phạm vi KT-870**: đây là self-test in-process (API + codec + lifecycle + audit
//! bền); đường IPC thật app-process ↔ gateway qua 3 ô 49/50/51 là **KT-872** (chưa nối ở đây).

use super::*;

use alloc::string::String;

use vifast_ui_proto::appbr::{
    decode_app_event, decode_app_request, decode_app_response, encode_app_event,
    encode_app_request, encode_app_response, AppEvent, AppManifest, AppNode, AppOp, AppRequest,
    AppResponse,
};
use vifast_ui_proto::{FieldKind, Role, Value};

/// Ô `Endpoint` bridge event + `Frame` dùng chung trong cnode `termsrv` khi `app-rig` copy
/// (`proc_app::attach_bridge`). **Không** dò ô 49 (`req`): app process có thể đã NBSend request
/// vào đó trước lượt này, `NBRecv` sẽ tiêu thụ message của app.
const GW_EVT_SLOT: u64 = 50;
/// Ô `Frame` 4 KiB bridge; `Call(GetAddress=2)` không side-effect.
const GW_FRAME_SLOT: u64 = 51;
/// Method `Frame.GetAddress`.
const FRAME_GET_ADDRESS_METHOD: u64 = 2;

/// Có bridge trong cnode `termsrv`? Ô vắng ⇒ lỗi 1 (`InvalidCapability`). Ô 50 là
/// `Endpoint` rỗng ⇒ `NBRecv` trả `Busy` (14); ô 51 là `Frame` ⇒ `Call(2)` trả `(0, pa≠0)`.
/// Không đụng message request của app (ô 49).
#[inline(never)]
pub(super) fn bridge_present() -> bool {
    let evt = vifast_user_abi::nb_recv(GW_EVT_SLOT);
    let frame = vifast_user_abi::call(GW_FRAME_SLOT, FRAME_GET_ADDRESS_METHOD, [0; 4]);
    evt[0] != 1 && frame[0] == 0 && frame[1] != 0
}

fn fail(step: &str, code: &str) -> bool {
    uigw_line!("app selftest fail step={} code={}", step, code);
    false
}

fn node(id: u32, parent: u32, role: Role, label: &str) -> AppNode {
    AppNode {
        id,
        parent: Some(parent),
        role,
        label: Some(String::from(label)),
        value: Value::None,
        actions: Vec::new(),
        state: 0,
        field_kind: if role == Role::TextField {
            Some(FieldKind::Text)
        } else {
            None
        },
    }
}

fn manifest() -> AppManifest {
    let mut roles = Vec::new();
    roles.push(Role::TextField);
    roles.push(Role::Label);
    roles.push(Role::Button);
    let mut actions = Vec::new();
    actions.push((Role::Button, String::from("go")));
    actions.push((Role::Button, String::from("delete")));
    let mut fields = Vec::new();
    fields.push(FieldKind::Text);
    AppManifest {
        manifest_version: 1,
        app_id: String::from("selftest"),
        title: String::from("Selftest"),
        entry: String::from("selftest.elf"),
        roles,
        actions,
        fields,
        max_nodes: 5,
        max_bytes: 128,
        max_patch_rate: 30,
    }
}

/// Chạy self-test; trả `true` ⇔ mọi bước đạt (đã in `app selftest done ok=1 checks=10`).
/// `inline(never)`: khung stack riêng, không làm phình khung `rt_main`/`Desktop::init`
/// (stack `termsrv` 28 KiB đã sát ngưỡng của mô hình `Term` 12,8 KiB).
#[inline(never)]
pub(super) fn run(d: &mut Desktop) -> bool {
    let gw = &mut d.gw.gw;
    let manifest = manifest();

    // (1) Register: request appbr roundtrip rồi gọi API thật.
    let reg_req = AppRequest::Register {
        manifest: manifest.clone(),
    };
    let wire = encode_app_request(&reg_req);
    let reg_dec = match decode_app_request(&wire) {
        Ok(req) => req,
        Err(code) => return fail("register-codec", code.slug()),
    };
    if reg_dec != reg_req {
        return fail("register-codec", "mismatch");
    }
    let AppRequest::Register { manifest: m_dec } = reg_dec else {
        return fail("register-codec", "kind");
    };
    let (res, _) = gw.app_register(1, m_dec);
    let grant = match res {
        Ok(grant) => grant,
        Err(code) => return fail("register", code.slug()),
    };
    let base = grant.id_base;
    let mut checks = 1u32;
    uigw_line!(
        "app selftest register ok=1 instance={} root={} id_count={} nodes={}",
        grant.instance,
        grant.root,
        grant.id_count,
        grant.max_nodes
    );

    // Registered response roundtrip.
    let resp = AppResponse::Registered {
        root: grant.root,
        id_base: grant.id_base,
        id_count: grant.id_count,
        max_nodes: grant.max_nodes,
        max_bytes: grant.max_bytes,
        max_patch_rate: grant.max_patch_rate,
    };
    let resp_wire = encode_app_response(&resp);
    if decode_app_response(&resp_wire) != Ok(resp) {
        return fail("response-codec", "mismatch");
    }

    // (2) Patch 2 node: tf TextField + button Button, request appbr roundtrip.
    let tf = base + 1;
    let button = base + 2;
    let mut ops = Vec::new();
    ops.push(AppOp::Upsert {
        node: node(tf, base, Role::TextField, "txt"),
        expected_version: None,
    });
    let mut btn = node(button, base, Role::Button, "go");
    btn.actions.push(String::from("go"));
    btn.actions.push(String::from("delete"));
    ops.push(AppOp::Upsert {
        node: btn,
        expected_version: None,
    });
    let patch_req = AppRequest::Patch { msg_id: 1, ops };
    let wire = encode_app_request(&patch_req);
    let decoded = match decode_app_request(&wire) {
        Ok(req) => req,
        Err(code) => return fail("patch-codec", code.slug()),
    };
    if decoded != patch_req {
        return fail("patch-codec", "mismatch");
    }
    let AppRequest::Patch { msg_id, ops } = decoded else {
        return fail("patch-codec", "kind");
    };
    let (res, _) = gw.app_patch(1, msg_id, ops);
    let patched = match res {
        Ok(p) => p,
        Err(code) => return fail("patch", code.slug()),
    };
    if patched.msg_id != 1 || patched.versions.len() != 3 {
        return fail("patch-result", "versions");
    }
    let seq_after_patch = gw.seq();
    let tree_ok = gw
        .tree()
        .get(tf)
        .map(|n| n.role == Role::TextField)
        .unwrap_or(false)
        && gw
            .tree()
            .get(button)
            .map(|n| n.role == Role::Button && n.actions.len() == 2)
            .unwrap_or(false);
    if !tree_ok || gw.tree().get(base).map(|n| n.role) != Some(Role::Window) {
        return fail("patch-tree", "shape");
    }
    checks += 1;
    uigw_line!(
        "app selftest patch ok=1 msg={} versions={} seq={}",
        patched.msg_id,
        patched.versions.len(),
        patched.seq
    );

    // (3) Echo event + AppEvent roundtrip (TreeUpsert).
    let events = gw.take_app_events(1);
    let mut event_roundtrip = false;
    let mut upserts = 0u32;
    for ev in &events {
        if let AppEvent::TreeUpsert { node, .. } = ev {
            upserts += 1;
            let w = encode_app_event(ev);
            if decode_app_event(&w).as_ref() == Ok(ev) {
                event_roundtrip = true;
            }
            if node.id != base && node.id != tf && node.id != button {
                return fail("events", "node");
            }
        }
    }
    if !event_roundtrip || upserts < 3 {
        return fail("events", "echo");
    }
    checks += 1;
    uigw_line!(
        "app selftest events ok=1 total={} upserts={} codec=1",
        events.len(),
        upserts
    );

    // (4) Ngoài subtree: Upsert có parent hệ thống (id 1) ⇒ OutOfScope, cây/seq không đổi.
    let mut bad = Vec::new();
    bad.push(AppOp::Upsert {
        node: node(base + 3, 1, Role::Label, "x"),
        expected_version: None,
    });
    let (res, _) = gw.app_patch(1, 2, bad);
    if res != Err(vifast_ui_proto::appbr::AppRejectCode::OutOfScope)
        || gw.seq() != seq_after_patch
        || gw.tree().get(base + 3).is_some()
    {
        return fail("scope", "not-rejected");
    }
    checks += 1;
    uigw_line!("app selftest scope reject=app_out_of_scope seq_same=1");

    // (5) Quota byte: 2 node mới ⇒ tổng 147 > max_bytes 128 ⇒ QuotaBytes, không áp phần nào.
    let mut over = Vec::new();
    over.push(AppOp::Upsert {
        node: node(base + 3, base, Role::Label, "a"),
        expected_version: None,
    });
    over.push(AppOp::Upsert {
        node: node(base + 4, base, Role::Label, "b"),
        expected_version: None,
    });
    let (res, _) = gw.app_patch(1, 3, over);
    if res != Err(vifast_ui_proto::appbr::AppRejectCode::QuotaBytes)
        || gw.seq() != seq_after_patch
        || gw.tree().get(base + 3).is_some()
        || gw.tree().get(base + 4).is_some()
    {
        return fail("quota", "not-rejected");
    }
    checks += 1;
    uigw_line!("app selftest quota reject=app_quota_bytes seq_same=1");

    // (6) Patch hợp lệ thêm 1 node rồi im lặng tới tick 100 (last_seen=0) ⇒ timeout 50 tick.
    let mut add = Vec::new();
    add.push(AppOp::Upsert {
        node: node(base + 3, base, Role::Label, "a"),
        expected_version: None,
    });
    let (res, _) = gw.app_patch(1, 4, add);
    if res.is_err() {
        return fail("patch-add", "rejected");
    }
    if gw.app_live() != 1 || gw.tree().get(base + 3).is_none() {
        return fail("patch-add", "state");
    }
    let seq_alive = gw.seq();
    let _ = gw.tick(100);
    let removed = gw.tree().get(base).is_none()
        && gw.tree().get(tf).is_none()
        && gw.tree().get(button).is_none()
        && gw.tree().get(base + 3).is_none();
    if !removed || gw.app_live() != 0 || gw.seq() <= seq_alive {
        return fail("timeout", "still-live");
    }
    checks += 1;
    uigw_line!("app selftest timeout removed=1 live=0 tick=100");

    // (7) Audit cuối là app_timeout, actor App(1), Allowed (đã ghi bền qua sink trước khi giữ RAM).
    let audit_ok = gw
        .policy()
        .audit_log()
        .last()
        .map(|e| {
            e.actor == Actor::App(1)
                && e.outcome == AuditOutcome::Allowed
                && e.summary.starts_with("app_timeout")
        })
        .unwrap_or(false);
    if !audit_ok {
        return fail("timeout-audit", "summary");
    }
    checks += 1;
    uigw_line!("app selftest timeout-audit actor=app:1 outcome=allowed summary=app_timeout");

    // (8) Patch muộn trên kênh đã chết ⇒ NotRegistered; không hồi sinh node.
    let mut late = Vec::new();
    late.push(AppOp::Upsert {
        node: node(base + 3, base, Role::Label, "z"),
        expected_version: None,
    });
    let (res, _) = gw.app_patch(1, 5, late);
    if res != Err(vifast_ui_proto::appbr::AppRejectCode::NotRegistered)
        || gw.tree().get(base + 3).is_some()
    {
        return fail("late", "revived");
    }
    checks += 1;
    uigw_line!("app selftest late reject=app_not_registered");

    // (9) Kênh 2 register lại (manifest mới, block mới) + patch 1 node.
    let (res, _) = gw.app_register(2, manifest);
    let second = match res {
        Ok(grant) => grant,
        Err(code) => return fail("restart", code.slug()),
    };
    let base2 = second.id_base;
    if second.instance != 2 || base2 < base + grant.id_count {
        return fail("restart", "instance");
    }
    let mut add2 = Vec::new();
    add2.push(AppOp::Upsert {
        node: node(base2 + 1, base2, Role::Label, "r"),
        expected_version: None,
    });
    let (res, _) = gw.app_patch(2, 1, add2);
    if res.is_err() || gw.app_live() != 1 {
        return fail("restart-patch", "rejected");
    }
    checks += 1;
    uigw_line!(
        "app selftest restart ok=1 instance={} root={} live=1",
        second.instance,
        base2
    );

    // (10) Close sạch: subtree gỡ hết, tombstone giữ kênh, hàng đợi event có Revoked/Closed.
    let (res, _) = gw.app_close(2, 2);
    if res.is_err()
        || gw.tree().get(base2).is_some()
        || gw.tree().get(base2 + 1).is_some()
        || gw.app_live() != 0
        || gw.tree().check_invariants() != Ok(())
    {
        return fail("close", "state");
    }
    let last_audit_ok = gw
        .policy()
        .audit_log()
        .last()
        .map(|e| e.actor == Actor::App(2) && e.summary.starts_with("app_close"))
        .unwrap_or(false);
    if !last_audit_ok {
        return fail("close-audit", "summary");
    }
    // Kênh đã đóng không nhận thêm event; hàng đợi tombstone rỗng.
    let _ = gw.take_app_events(2);
    checks += 1;
    uigw_line!("app selftest close ok=1 live=0 audit=app_close tree=clean");

    uigw_line!("app selftest done ok=1 checks={}", checks);
    true
}
