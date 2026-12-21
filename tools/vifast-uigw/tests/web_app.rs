// SPDX-License-Identifier: MIT OR Apache-2.0
//! Harness Node cho `web/app.js` (DOM + WebSocket + timer giả, 0 phụ thuộc ngoài):
//! (A) cửa sổ `Files`/`Files (guest)`/`Processes` vẽ generic trong `#windows`; (B) mất WebSocket
//! tự nối lại có backoff và gửi `Attach{last_seq}` cũ; (C) `run` gửi `expected_version: null`,
//! giữ input tới Ack/không mất lệnh khi Rejected, paste nhiều dòng tách thành nhiều lệnh;
//! (D) hàng đợi `ConfirmRequest` hiện lần lượt; (E) poll delta `/audit`; (F) KT-821 — vai `Local`
//! tự xin `RequestWrite` khi lease trống, không lặp/không cướp lease người khác; (G/H) System/
//! Processes/Ứng dụng theo Role; (I/J) File Manager guest; (K) terminal resize; (L) KT-860 — cửa
//! sổ/app mới tự hiện, mọi Role + action generic điều khiển được; (M) KT-859 — guest-direct:
//! endpoint WS do host tĩnh cấp (`window.VIFAST_ENDPOINT`) thay `location.host`, 2 tab cùng
//! cây/seq, reconnect `Attach{last_seq}`, không Local, và dev fallback vẫn dùng `location.host`.
//! (N) KT-883 — cây fixture dùng chung Web/Native `test/fixtures/kt883-tree.tsv` (4 Window, mọi Role,
//! action generic). (O) KT-880b — TextField trong cây do IME guest compose: keydown thô →
//! `Action::Input(RawKey)` (+ Alt+I `ToggleIme`), Preedit/PreeditClear/Commit/PassThrough hiển thị/ghi
//! node qua `SetValue`, không double-compose; chrome ngoài cây (`#token`) vẫn do trình duyệt compose.
//! Kèm khoá tĩnh a11y và khoá tĩnh renderer generic (không dò nhãn cửa sổ) trên `index.html`/`app.js`.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn web_app_harness_node() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let harness = manifest_dir.join("tests/web_app_harness.js");
    let proto_js = manifest_dir.join("web/proto.js");
    let app_js = manifest_dir.join("web/app.js");
    let out = Command::new("node")
        .arg(&harness)
        .arg(&proto_js)
        .arg(&app_js)
        .output()
        .expect("chạy node cho harness web/app.js");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "harness web/app.js đỏ: stdout={stdout} stderr={stderr}"
    );
    assert!(
        stdout.contains("webapp-ok A B C D E F G H I J K L M N O P Q R S"),
        "harness phải in đủ A/B/C/D/E/F/G/H/I/J/K/L/M/N/O/P/Q/R/S, thấy: {stdout}"
    );
}

fn tag_with_id(html: &str, id: &str) -> String {
    let needle = format!("id=\"{id}\"");
    let pos = html
        .find(&needle)
        .unwrap_or_else(|| panic!("index.html thiếu id={id}"));
    let start = html[..pos].rfind('<').expect("thẻ bắt đầu");
    let end = html[pos..].find('>').expect("thẻ kết thúc") + pos;
    String::from(&html[start..=end])
}

#[test]
fn web_index_co_a11y_toi_thieu() {
    let html = include_str!("../web/index.html");
    let app_js = include_str!("../web/app.js");
    for id in ["status", "log", "audit"] {
        let tag = tag_with_id(html, id);
        assert!(tag.contains("aria-live"), "#{id} thiếu aria-live: {tag}");
    }
    let confirm = tag_with_id(html, "confirm-box");
    assert!(
        confirm.contains("role=\"alertdialog\""),
        "confirm-box thiếu role=alertdialog: {confirm}"
    );
    assert!(
        html.contains("for=\"term-in\""),
        "index.html thiếu <label for=\"term-in\">"
    );
    assert!(
        html.contains("for=\"file-new\""),
        "index.html thiếu <label for=\"file-new\">"
    );
    assert!(
        app_js.contains("aria-label"),
        "app.js thiếu aria-label cho nút Mở/Xoá"
    );
    // **KT-860** — renderer cây generic theo `Role`; cửa sổ/app mới tự hiện. Khoá tĩnh: mọi Role
    // có renderer, không còn dò cửa sổ theo nhãn (`findWindowByLabel`/`renderGuestWindow`) hay
    // nhãn cửa sổ hard-code trong JS; `#windows` là nơi duy nhất vẽ cây cửa sổ.
    assert!(
        html.contains("id=\"windows\""),
        "index.html thiếu #windows cho renderer cây generic"
    );
    for role in [
        "Root",
        "Window",
        "Terminal",
        "List",
        "ListItem",
        "Button",
        "TextField",
        "Label",
        "Group",
    ] {
        assert!(
            app_js.contains(&format!("'{role}'")),
            "app.js thiếu Role::{role} trong renderer generic"
        );
    }
    assert!(
        app_js.contains("Unknown"),
        "app.js thiếu xử lý Role::Unknown (phải vẽ graceful)"
    );
    for old in [
        "findWindowByLabel",
        "renderGuestWindow",
        "findGuestFilesList",
    ] {
        assert!(
            !app_js.contains(old),
            "app.js còn dò cửa sổ theo nhãn: {old}"
        );
    }
    for label in [
        "'Files'",
        "'Files (guest)'",
        "'Processes'",
        "'System'",
        "'Ứng dụng'",
    ] {
        assert!(
            !app_js.contains(label),
            "app.js còn nhãn cửa sổ hard-code: {label}"
        );
    }
    for gone in [
        "file-list",
        "preview",
        "proc-list",
        "guest-list",
        "apps-list",
        "system-list",
        "system-buttons",
    ] {
        assert!(
            !html.contains(&format!("id=\"{gone}\"")),
            "index.html còn panel hard-code id={gone} (phải vẽ trong #windows)"
        );
    }
    // **`KT-822`** — File Manager guest: cwd, nút Lên (..), form mkdir/create/rename/save + lỗi.
    for id in [
        "guest-cwd",
        "btn-guest-up",
        "guest-mkdir-form",
        "guest-mkdir-name",
        "guest-create-form",
        "guest-create-name",
        "guest-create-text",
        "guest-rename-form",
        "guest-rename-to",
        "guest-save-form",
        "guest-edit-text",
        "guest-error",
    ] {
        assert!(
            html.contains(&format!("id=\"{id}\"")),
            "index.html thiếu id={id} cho File Manager guest"
        );
    }
    for label in [
        "guest-mkdir-name",
        "guest-create-name",
        "guest-create-text",
        "guest-rename-to",
        "guest-edit-text",
    ] {
        assert!(
            html.contains(&format!("for=\"{label}\"")),
            "index.html thiếu <label for=\"{label}\">"
        );
    }
    // **`KT-841b`** — nút Maximize terminal + nhãn kích thước do guest phản chiếu.
    for id in ["btn-term-max", "term-size"] {
        assert!(
            html.contains(&format!("id=\"{id}\"")),
            "index.html thiếu id={id} cho Maximize terminal (KT-841b)"
        );
    }
    assert!(
        html.contains("aria-label=\"Maximize terminal\""),
        "nút Maximize terminal thiếu aria-label"
    );
    // **KT-859/KT-865b** — đường sản phẩm guest-direct: host tĩnh cấp endpoint qua `/config.js`
    // (`window.VIFAST_ENDPOINT`); Web không tự dựng URL từ `location.host` khi có cấu hình,
    // **không** select role/query (bỏ hẳn `?role=`), token nhập ở #token chỉ trong bộ nhớ tab,
    // gửi qua `Sec-WebSocket-Protocol: vifast-ui, vifast-token.<token>`.
    assert!(
        html.contains("<script src=\"/config.js\"></script>"),
        "index.html phải nạp /config.js (endpoint guest-direct do host tĩnh cấp)"
    );
    assert!(
        html.contains("id=\"token-row\"") && html.contains("id=\"token\""),
        "index.html thiếu #token/#token-row cho nhập token"
    );
    assert!(
        html.contains("id=\"btn-connect\""),
        "index.html thiếu nút #btn-connect"
    );
    assert!(
        !html.contains("id=\"role\"") && !html.contains("?role="),
        "index.html không còn selector role/query"
    );
    assert!(
        app_js.contains("window.VIFAST_ENDPOINT") && app_js.contains("ep.wsUrl"),
        "app.js phải đọc endpoint guest-direct từ window.VIFAST_ENDPOINT"
    );
    assert!(
        app_js.contains("guest-direct"),
        "app.js phải ghi rõ nhánh guest-direct"
    );
    assert!(
        app_js.contains("vifast-ui") && app_js.contains("vifast-token."),
        "app.js phải gửi token qua subprotocol vifast-ui/vifast-token"
    );
    assert!(
        app_js.contains("/ws`") && !app_js.contains("?role="),
        "app.js phải nối /ws không query/role"
    );
    for ban in [
        "localStorage",
        "sessionStorage",
        "history.pushState",
        "history.replaceState",
        "location.hash",
    ] {
        assert!(
            !app_js.contains(ban) && !html.contains(ban),
            "Web không được lưu/đưa token vào {ban}"
        );
    }
    assert!(
        !app_js.contains("role=local") && !html.contains("value=\"local"),
        "Web không được có role=local (Local chỉ native trong guest)"
    );
    // **`KT-880b`** — Web boundary: ô TextField trong cây tắt compose trình duyệt (readOnly +
    // inputmode=none + handler composition chặn + keydown thô → Action::Input); chrome ngoài cây
    // (`#token`) không bị đụng (`readOnly` chỉ gán trong renderTextField).
    for needle in [
        "input.readOnly = true",
        "input.setAttribute('inputmode', 'none')",
        "input.setAttribute('data-ime', 'guest')",
        "input.oncompositionstart",
        "input.onbeforeinput",
        "input.onkeydown",
        "kind: 'Input'",
        "kind: 'RawKey'",
        "kind: 'ToggleIme'",
        "kind: 'Blur'",
        "handleInputEvent",
    ] {
        assert!(
            app_js.contains(needle),
            "app.js thiếu Web boundary KT-880b: {needle}"
        );
    }
    assert!(
        !app_js.contains("tokenInput.readOnly") && !html.contains("readonly"),
        "chrome ngoài cây (#token) không được tắt compose"
    );
    assert!(
        app_js.contains("kind: 'Focus'"),
        "Web phải gửi Focus/Input tới guest gateway"
    );
}
