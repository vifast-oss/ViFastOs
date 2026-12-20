// SPDX-License-Identifier: MIT OR Apache-2.0
// **`KT-880`** — host test cho IME service native (Telex/VNI) trên engine ViFastKey vendored.
//
// Đỏ-trước: trên base `b8c2e8377` (chưa có `vifast_uigw_guest::ime`) tệp này không biên dịch.
// Không `#[ignore]`, không nới kỳ vọng. Kết quả `tiếng`/`Việt` lấy từ fixture KT-889
// (`tieengs`, `Vieejt`, `tie61ng`, `Vie65t` — xem `vfk-probe`/conformance 10.404/10.404).

use vifast_gateway_core::ime::{EngineContext, EngineUpdate, ImeEngine, ImeSession};
use vifast_ui_proto::{FieldKind, ImeMode, KeyCode, KeyPhase};
use vifast_uigw_guest::ime::{ImeService, ViFastKeyEngine};

fn key_for(ch: char) -> KeyCode {
    match ch {
        'a' => KeyCode::A,
        'b' => KeyCode::B,
        'c' => KeyCode::C,
        'd' => KeyCode::D,
        'e' => KeyCode::E,
        'f' => KeyCode::F,
        'g' => KeyCode::G,
        'h' => KeyCode::H,
        'i' => KeyCode::I,
        'j' => KeyCode::J,
        'k' => KeyCode::K,
        'l' => KeyCode::L,
        'm' => KeyCode::M,
        'n' => KeyCode::N,
        'o' => KeyCode::O,
        'p' => KeyCode::P,
        'q' => KeyCode::Q,
        'r' => KeyCode::R,
        's' => KeyCode::S,
        't' => KeyCode::T,
        'u' => KeyCode::U,
        'v' => KeyCode::V,
        'w' => KeyCode::W,
        'x' => KeyCode::X,
        'y' => KeyCode::Y,
        'z' => KeyCode::Z,
        '1' => KeyCode::DIGIT_1,
        '2' => KeyCode::DIGIT_2,
        '3' => KeyCode::DIGIT_3,
        '4' => KeyCode::DIGIT_4,
        '5' => KeyCode::DIGIT_5,
        '6' => KeyCode::DIGIT_6,
        '7' => KeyCode::DIGIT_7,
        '8' => KeyCode::DIGIT_8,
        '9' => KeyCode::DIGIT_9,
        '0' => KeyCode::DIGIT_0,
        '-' => KeyCode::MINUS,
        ' ' => KeyCode::SPACE,
        _ => panic!("test: không có mã phím cho {ch:?}"),
    }
}

fn tap<E: ImeEngine>(svc: &mut ImeService<E>, code: KeyCode) -> bool {
    let press = svc.on_key(code, KeyPhase::Press);
    let _release = svc.on_key(code, KeyPhase::Release);
    press.pass
}

fn type_str<E: ImeEngine>(svc: &mut ImeService<E>, text: &str) -> Vec<bool> {
    let mut passes = Vec::new();
    for ch in text.chars() {
        if ch.is_ascii_uppercase() {
            let _ = svc.on_key(KeyCode::LEFTSHIFT, KeyPhase::Press);
            passes.push(tap(svc, key_for(ch.to_ascii_lowercase())));
            let _ = svc.on_key(KeyCode::LEFTSHIFT, KeyPhase::Release);
        } else {
            passes.push(tap(svc, key_for(ch)));
        }
    }
    passes
}

fn alt_i<E: ImeEngine>(svc: &mut ImeService<E>) -> bool {
    let _ = svc.on_key(KeyCode::LEFTALT, KeyPhase::Press);
    let consumed = !svc.on_key(KeyCode::I, KeyPhase::Press).pass;
    let _ = svc.on_key(KeyCode::I, KeyPhase::Release);
    let _ = svc.on_key(KeyCode::LEFTALT, KeyPhase::Release);
    consumed
}

/// Toggle bằng Alt+I vòng Off → Telex → VNI → Off; không đụng Alt+P/T/O/R (pairing).
#[test]
fn toggle_alt_i_cycle_va_khong_dung_alt_pairing() {
    let mut svc = ImeService::new(ViFastKeyEngine);
    assert_eq!(svc.mode(), ImeMode::Off);
    assert!(alt_i(&mut svc));
    assert_eq!(svc.mode(), ImeMode::Telex);
    assert!(alt_i(&mut svc));
    assert_eq!(svc.mode(), ImeMode::Vni);
    assert!(alt_i(&mut svc));
    assert_eq!(svc.mode(), ImeMode::Off);
    // Alt+P (pair Agent), Alt+T (Remote), Alt+O (read-only), Alt+R (revoke) phải đi qua
    // nguyên vẹn — IME không nuốt, không đổi mode.
    for letter in [KeyCode::P, KeyCode::T, KeyCode::O, KeyCode::R] {
        let _ = svc.on_key(KeyCode::LEFTALT, KeyPhase::Press);
        let decision = svc.on_key(letter, KeyPhase::Press);
        assert!(
            decision.pass,
            "Alt+{letter:?} phải pass-through cho pairing"
        );
        assert_eq!(svc.mode(), ImeMode::Off);
        let _ = svc.on_key(letter, KeyPhase::Release);
        let _ = svc.on_key(KeyCode::LEFTALT, KeyPhase::Release);
    }
}

/// Telex: `tieengs` → preedit `tiếng`, Space commit + pass Space; `Vieejt` → `Việt`, Enter commit.
#[test]
fn telex_tieng_viet_preedit_commit() {
    let mut svc = ImeService::new(ViFastKeyEngine);
    svc.set_field(FieldKind::Terminal);
    assert!(alt_i(&mut svc));
    let passes = type_str(&mut svc, "tieengs");
    assert!(
        passes.iter().all(|p| !*p),
        "phím chữ compose phải được IME nuốt"
    );
    assert_eq!(svc.preedit(), "tiếng");
    assert!(svc.take_commit().is_none());
    // Space: chốt preedit rồi để phím cách đi tiếp vào target.
    let space = svc.on_key(KeyCode::SPACE, KeyPhase::Press);
    assert!(space.pass, "Space phải pass sau khi chốt từ");
    assert_eq!(svc.take_commit().as_deref(), Some("tiếng"));
    assert_eq!(svc.preedit(), "");
    let _ = svc.on_key(KeyCode::SPACE, KeyPhase::Release);
    // `Vieejt` (Shift+V) → `Việt`, Enter chốt + pass.
    let passes = type_str(&mut svc, "Vieejt");
    assert!(passes.iter().all(|p| !*p));
    assert_eq!(svc.preedit(), "Việt");
    let enter = svc.on_key(KeyCode::ENTER, KeyPhase::Press);
    assert!(enter.pass);
    assert_eq!(svc.take_commit().as_deref(), Some("Việt"));
    assert_eq!(svc.preedit(), "");
    assert!(svc.take_commit().is_none(), "mỗi lần chốt chỉ một commit");
}

/// VNI: `tie61ng` → `tiếng`; `Vie65t` → `Việt` (cùng vector fixture KT-889).
#[test]
fn vni_tieng_viet_preedit_commit() {
    let mut svc = ImeService::new(ViFastKeyEngine);
    svc.set_field(FieldKind::Terminal);
    assert!(alt_i(&mut svc));
    assert_eq!(svc.mode(), ImeMode::Telex);
    assert!(alt_i(&mut svc));
    assert_eq!(svc.mode(), ImeMode::Vni);
    let passes = type_str(&mut svc, "tie61ng");
    assert!(passes.iter().all(|p| !*p));
    assert_eq!(svc.preedit(), "tiếng");
    assert!(svc.on_key(KeyCode::SPACE, KeyPhase::Press).pass);
    assert_eq!(svc.take_commit().as_deref(), Some("tiếng"));
    let _ = svc.on_key(KeyCode::SPACE, KeyPhase::Release);
    let passes = type_str(&mut svc, "Vie65t");
    assert!(passes.iter().all(|p| !*p));
    assert_eq!(svc.preedit(), "Việt");
    assert!(svc.on_key(KeyCode::ENTER, KeyPhase::Press).pass);
    assert_eq!(svc.take_commit().as_deref(), Some("Việt"));
}

/// Sửa từ đang gõ: Backspace xoá phím thô cuối; hết preedit thì Backspace đi tiếp (không mất phím).
#[test]
fn backspace_sua_tu_va_khong_mat_phim() {
    let mut svc = ImeService::new(ViFastKeyEngine);
    svc.set_field(FieldKind::Editor);
    assert!(alt_i(&mut svc));
    let _ = type_str(&mut svc, "tieengs");
    assert_eq!(svc.preedit(), "tiếng");
    let back = svc.on_key(KeyCode::BACKSPACE, KeyPhase::Press);
    assert!(!back.pass, "Backspace trong preedit do IME xử lý");
    assert_ne!(svc.preedit(), "tiếng");
    assert!(svc.take_commit().is_none());
    let _ = svc.on_key(KeyCode::BACKSPACE, KeyPhase::Release);
    let _ = type_str(&mut svc, "s");
    assert_eq!(svc.preedit(), "tiếng", "gõ lại `s` phải trả lại `tiếng`");
    // Xoá hết phím thô: preedit rỗng, Backspace kế tiếp pass-through (xoá ký tự đã commit).
    for _ in 0..10 {
        let _ = svc.on_key(KeyCode::BACKSPACE, KeyPhase::Press);
        let _ = svc.on_key(KeyCode::BACKSPACE, KeyPhase::Release);
    }
    assert_eq!(svc.preedit(), "");
    let pass_back = svc.on_key(KeyCode::BACKSPACE, KeyPhase::Press);
    assert!(
        pass_back.pass,
        "hết preedit ⇒ Backspace phải tới Editor/PTY"
    );
    assert!(svc.take_commit().is_none());
}

/// Auto-chốt ở biên 24 phím thô: không mất phím, preedit ≤ 24 ký tự.
#[test]
fn bien_24_phim_tu_chot_khong_mat_phim() {
    let mut svc = ImeService::new(ViFastKeyEngine);
    svc.set_field(FieldKind::Terminal);
    assert!(alt_i(&mut svc));
    let mut all = String::new();
    for _ in 0..30 {
        let _ = tap(&mut svc, KeyCode::B);
        if let Some(commit) = svc.take_commit() {
            all.push_str(&commit);
        }
        assert!(svc.preedit().chars().count() <= 24);
    }
    all.push_str(svc.preedit());
    // `b` không biến đổi Telex ⇒ từng khúc chốt giữ nguyên ký tự: 24 + 6 = 30.
    assert_eq!(
        all,
        "b".repeat(30),
        "đủ 30 phím: commit + preedit = 30 ký tự"
    );
}

/// Field gating: Password/URL/Number/None không compose, không preedit/commit, phím pass nguyên vẹn.
#[test]
fn password_url_number_khong_compose() {
    for field in [
        FieldKind::Password,
        FieldKind::Url,
        FieldKind::Number,
        FieldKind::None,
    ] {
        let mut svc = ImeService::new(ViFastKeyEngine);
        svc.set_field(field);
        assert!(alt_i(&mut svc), "toggle vẫn hoạt động ngoài field compose");
        let passes = type_str(&mut svc, "tieengs");
        assert!(passes.iter().all(|p| *p), "{field:?}: mọi phím phải pass");
        assert_eq!(svc.preedit(), "");
        assert!(svc.take_commit().is_none());
        assert!(svc.on_key(KeyCode::ENTER, KeyPhase::Press).pass);
        assert!(svc.take_commit().is_none());
        // Chuyển sang field compose thì gõ được.
        svc.set_field(FieldKind::Terminal);
        let _ = type_str(&mut svc, "tieengs");
        assert_eq!(svc.preedit(), "tiếng");
    }
    // Editor/Text/Terminal đều compose.
    for field in [FieldKind::Terminal, FieldKind::Editor, FieldKind::Text] {
        let mut svc = ImeService::new(ViFastKeyEngine);
        svc.set_field(field);
        assert!(alt_i(&mut svc));
        let _ = type_str(&mut svc, "tieengs");
        assert_eq!(svc.preedit(), "tiếng", "{field:?} phải compose");
    }
}

/// Huỷ preedit (không commit) khi đổi field/mất focus, đổi cửa sổ, hoặc tắt toggle.
#[test]
fn huy_preedit_khi_mat_focus_doi_cua_so_tat_toggle() {
    let mut svc = ImeService::new(ViFastKeyEngine);
    svc.set_field(FieldKind::Terminal);
    assert!(alt_i(&mut svc));
    let _ = type_str(&mut svc, "tieeng");
    assert!(!svc.preedit().is_empty());
    // Mất focus / đổi cửa sổ (field khác, kể cả field compose khác).
    assert!(svc.set_field(FieldKind::Editor));
    assert_eq!(svc.preedit(), "");
    assert!(svc.take_commit().is_none());
    let _ = type_str(&mut svc, "Vieej");
    assert_eq!(svc.preedit(), "Việ");
    // Esc huỷ preedit nhưng vẫn pass ESC cho UI.
    let esc = svc.on_key(KeyCode::ESC, KeyPhase::Press);
    assert!(esc.pass);
    assert_eq!(svc.preedit(), "");
    assert!(svc.take_commit().is_none());
    // Tắt toggle cũng huỷ, không commit.
    let _ = type_str(&mut svc, "tieeng");
    assert!(!svc.preedit().is_empty());
    assert!(alt_i(&mut svc));
    assert_eq!(svc.mode(), ImeMode::Vni);
    assert_eq!(svc.preedit(), "");
    assert!(svc.take_commit().is_none());
    // Tắt hẳn: phím chữ đi thẳng ASCII.
    assert!(alt_i(&mut svc));
    assert_eq!(svc.mode(), ImeMode::Off);
    let passes = type_str(&mut svc, "tieengs");
    assert!(passes.iter().all(|p| *p));
    assert_eq!(svc.preedit(), "");
    assert!(svc.take_commit().is_none());
}

/// Tab (đổi cửa sổ) và Ctrl/Alt (phím tắt) huỷ preedit; Esc pass; Enter chốt.
#[test]
fn tab_va_phim_tat_huy_preedit() {
    let mut svc = ImeService::new(ViFastKeyEngine);
    svc.set_field(FieldKind::Terminal);
    assert!(alt_i(&mut svc));
    let _ = type_str(&mut svc, "tieeng");
    let tab = svc.on_key(KeyCode::TAB, KeyPhase::Press);
    assert!(tab.pass, "Tab phải tới UI để đổi cửa sổ");
    assert_eq!(svc.preedit(), "");
    assert!(svc.take_commit().is_none());
    // Ctrl+C: Ctrl nhấn ⇒ huỷ preedit; phím C đi tiếp.
    let _ = type_str(&mut svc, "tieeng");
    let _ = svc.on_key(KeyCode::LEFTCTRL, KeyPhase::Press);
    assert_eq!(svc.preedit(), "");
    let c = svc.on_key(KeyCode::C, KeyPhase::Press);
    assert!(c.pass);
    let _ = svc.on_key(KeyCode::C, KeyPhase::Release);
    let _ = svc.on_key(KeyCode::LEFTCTRL, KeyPhase::Release);
}

/// Engine giả trả `Replace`/`Ignore`: service không đánh rơi phím và chuyển đúng hợp đồng replace.
struct ReplaceSession;
impl ImeSession for ReplaceSession {
    fn push(&mut self, _ch: char, _ctx: &EngineContext<'_>) -> EngineUpdate {
        EngineUpdate::Replace {
            start: 1,
            end: 2,
            text: "ệ".into(),
        }
    }
    fn backspace(&mut self, _ctx: &EngineContext<'_>) -> EngineUpdate {
        EngineUpdate::Ignore
    }
    fn finish(&mut self) -> Option<String> {
        None
    }
    fn cancel(&mut self) {}
}

struct ReplaceEngine;
impl ImeEngine for ReplaceEngine {
    fn spawn(&self, _mode: ImeMode) -> Box<dyn ImeSession> {
        Box::new(ReplaceSession)
    }
    fn name(&self) -> &'static str {
        "replace-test"
    }
}

struct IgnoreSession;
impl ImeSession for IgnoreSession {
    fn push(&mut self, _ch: char, _ctx: &EngineContext<'_>) -> EngineUpdate {
        EngineUpdate::Ignore
    }
    fn backspace(&mut self, _ctx: &EngineContext<'_>) -> EngineUpdate {
        EngineUpdate::Ignore
    }
    fn finish(&mut self) -> Option<String> {
        None
    }
    fn cancel(&mut self) {}
}

struct IgnoreEngine;
impl ImeEngine for IgnoreEngine {
    fn spawn(&self, _mode: ImeMode) -> Box<dyn ImeSession> {
        Box::new(IgnoreSession)
    }
    fn name(&self) -> &'static str {
        "ignore-test"
    }
}

#[test]
fn engine_replace_va_ignore_giu_hop_dong() {
    let mut svc = ImeService::new(ReplaceEngine);
    svc.set_field(FieldKind::Editor);
    assert!(alt_i(&mut svc));
    let pass = svc.on_key(KeyCode::E, KeyPhase::Press);
    assert!(!pass.pass);
    assert_eq!(svc.take_replace(), Some((1, 2, "ệ".to_string())));
    let _ = svc.on_key(KeyCode::E, KeyPhase::Release);

    let mut svc = ImeService::new(IgnoreEngine);
    svc.set_field(FieldKind::Terminal);
    assert!(alt_i(&mut svc));
    let pass = svc.on_key(KeyCode::E, KeyPhase::Press);
    assert!(pass.pass, "engine Ignore ⇒ phím phải đi tiếp, không mất");
    assert_eq!(svc.preedit(), "");
    let _ = svc.on_key(KeyCode::E, KeyPhase::Release);
}

/// Vector conformance KT-889 đi qua adapter `ViFastKeyEngine` (cùng fixture, không sửa cờ).
#[test]
fn conformance_adapter_subset() {
    let cases: &[(&str, ImeMode, &str)] = &[
        ("tieengs", ImeMode::Telex, "tiếng"),
        ("thuowng", ImeMode::Telex, "thương"),
        ("nguowif", ImeMode::Telex, "người"),
        ("Vieejt", ImeMode::Telex, "Việt"),
        ("ddaay", ImeMode::Telex, "đây"),
        ("tie61ng", ImeMode::Vni, "tiếng"),
        ("Vie65t", ImeMode::Vni, "Việt"),
        ("thuong7", ImeMode::Vni, "thương"),
        ("nguoi72", ImeMode::Vni, "người"),
    ];
    for &(keys, mode, expected) in cases {
        let mut svc = ImeService::new(ViFastKeyEngine);
        svc.set_field(FieldKind::Terminal);
        svc.set_mode(mode);
        let passes = type_str(&mut svc, keys);
        assert!(passes.iter().all(|p| !*p), "{keys}: phím compose bị nuốt");
        assert_eq!(svc.preedit(), expected, "keys={keys} mode={mode:?}");
        assert!(svc.on_key(KeyCode::SPACE, KeyPhase::Press).pass);
        assert_eq!(svc.take_commit().as_deref(), Some(expected));
    }
}

/// Chuỗi QEMU dùng sửa từ: `tieengss` + Backspace ⇒ `tiếng` (gõ thừa `s` rồi xoá).
#[test]
fn telex_tieengss_backspace_thanh_tieng() {
    let mut svc = ImeService::new(ViFastKeyEngine);
    svc.set_field(FieldKind::Terminal);
    svc.set_mode(ImeMode::Telex);
    let _ = type_str(&mut svc, "tieengss");
    let before = svc.preedit().to_string();
    assert_ne!(before, "tiếng", "chuỗi thừa `s` chưa phải tiếng");
    let _ = svc.on_key(KeyCode::BACKSPACE, KeyPhase::Press);
    let _ = svc.on_key(KeyCode::BACKSPACE, KeyPhase::Release);
    assert_eq!(svc.preedit(), "tiếng");
    assert!(svc.on_key(KeyCode::ENTER, KeyPhase::Press).pass);
    assert_eq!(svc.take_commit().as_deref(), Some("tiếng"));
}
