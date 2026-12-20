// SPDX-License-Identifier: MIT OR Apache-2.0
//! vi-syllable: mô hình âm tiết tiếng Việt (thuần, không I/O).
//!
//! Port nguyên văn từ `vi_syllable/__init__.py` (bản Python v4, là oracle).
//! Âm tiết = âm đầu (onset) + cụm nguyên âm (âm đệm + âm chính + bán âm cuối) + âm cuối (coda) + thanh.
//!
//! Quy ước:
//! * Mọi chỉ số (index, độ dài) tính theo `char` (Unicode scalar), KHÔNG theo byte.
//! * Các hàm phân tích (`parse`, `check`, `tone_index`) nhận chuỗi **thường, không thanh, NFC**.
//! * Thanh: 0 ngang, 1 sắc, 2 huyền, 3 hỏi, 4 ngã, 5 nặng.
//! * Bản `std` dùng `unicode-normalization`; bản `no_std` dùng bảng tĩnh chữ Việt (không kéo
//!   `unicode-normalization`/`spin`), nên `compose_char`/`decompose_char` chỉ chuẩn hoá chữ Việt.

#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

use alloc::string::{String, ToString};
use alloc::vec::Vec;
#[cfg(feature = "std")]
use core::iter;

#[cfg(feature = "std")]
use unicode_normalization::UnicodeNormalization;

// ---------------------------------------------------------------- kiểu dữ liệu

/// Trạng thái chính tả của 1 âm tiết.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Status {
    /// Âm tiết hoàn chỉnh hợp lệ.
    Valid,
    /// Chưa hoàn chỉnh nhưng có thể thành hợp lệ bằng cách gõ thêm chữ và/hoặc thêm dấu phụ.
    Partial,
    /// Không thể là âm tiết tiếng Việt.
    Invalid,
}

/// Kiểu đặt thanh cho `oa`, `oe`, `uy` không có âm cuối.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "lowercase"))]
pub enum ToneStyle {
    /// Kiểu cũ: hòa, thúy.
    #[default]
    Old,
    /// Kiểu mới: hoà, thuý.
    New,
}

/// Dấu phụ. Ký hiệu trong bản Python: `^` mũ, `(` trăng, `+` móc, `-` gạch (đ).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mark {
    Circumflex,
    Breve,
    Horn,
    Stroke,
}

impl Mark {
    /// Ký tự tổ hợp Unicode (Stroke không có, vì `đ` là ký tự riêng).
    pub fn combining(self) -> Option<char> {
        match self {
            Mark::Circumflex => Some('\u{0302}'),
            Mark::Breve => Some('\u{0306}'),
            Mark::Horn => Some('\u{031B}'),
            Mark::Stroke => None,
        }
    }

    #[cfg(feature = "std")]
    fn from_combining(c: char) -> Option<Mark> {
        match c {
            '\u{0302}' => Some(Mark::Circumflex),
            '\u{0306}' => Some(Mark::Breve),
            '\u{031B}' => Some(Mark::Horn),
            _ => None,
        }
    }
}

#[cfg(feature = "std")]
fn tone_combining(tone: u8) -> Option<char> {
    match tone {
        1 => Some('\u{0301}'),
        2 => Some('\u{0300}'),
        3 => Some('\u{0309}'),
        4 => Some('\u{0303}'),
        5 => Some('\u{0323}'),
        _ => None,
    }
}

#[cfg(feature = "std")]
fn combining_tone(c: char) -> Option<u8> {
    match c {
        '\u{0301}' => Some(1),
        '\u{0300}' => Some(2),
        '\u{0309}' => Some(3),
        '\u{0303}' => Some(4),
        '\u{0323}' => Some(5),
        _ => None,
    }
}

/// Kết quả tách âm tiết.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Syllable {
    pub onset: String,
    pub cluster: String,
    pub coda: String,
    /// Vị trí (theo char) bắt đầu cụm nguyên âm.
    pub cluster_start: usize,
}

impl Syllable {
    /// Vị trí (theo char) ngay sau cụm nguyên âm.
    pub fn cluster_end(&self) -> usize {
        self.cluster_start + self.cluster.chars().count()
    }
}

/// Ký tự đã tách: chữ cơ sở (thường), dấu phụ, thanh, viết hoa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decomposed {
    pub base: char,
    pub mark: Option<Mark>,
    pub tone: u8,
    pub upper: bool,
}

// ---------------------------------------------------------------- bảng dữ liệu

pub const VOWELS: &str = "aăâeêioôơuưy";
const MARKED_VOWELS: &str = "ăâêôơư";
const FRONT_VOWELS: &str = "eêiy";

/// Âm đầu, dài trước để so khớp dài nhất. "gi" và "qu" xử lý riêng trong `parse`.
const ONSETS: &[&str] = &[
    "ngh", "ng", "nh", "gh", "kh", "ph", "th", "tr", "ch", "b", "c", "d", "đ", "g", "h", "k", "l", "m", "n",
    "p", "r", "s", "t", "v", "x",
];

const CODAS: &[&str] = &["c", "ch", "m", "n", "ng", "nh", "p", "t"];
const STOP_CODAS: &[&str] = &["c", "ch", "p", "t"];
/// Âm cuối k chỉ dùng cho tên riêng/địa danh (Đắk Lắk); bật bằng `allow_coda_k`.
const CODAS_WITH_K: &[&str] = &["c", "ch", "m", "n", "ng", "nh", "p", "t", "k"];
const STOP_CODAS_WITH_K: &[&str] = &["c", "ch", "p", "t", "k"];
const CH_NH_CLUSTERS: &[&str] = &["a", "ê", "i", "oa", "uê", "uy"];

const OPEN_CLUSTERS: &[&str] = &[
    "a", "e", "ê", "i", "o", "ô", "ơ", "u", "ư", "y", "ai", "ao", "au", "ay", "âu", "ây", "eo", "êu", "ia",
    "iu", "oa", "oe", "oi", "ôi", "ơi", "ua", "uê", "ui", "uy", "ưa", "ưi", "ưu", "uơ", "iêu", "yêu", "oai",
    "oay", "oao", "oeo", "uây", "uôi", "ươi", "ươu", "uya", "uyu",
];

const CLOSED_CLUSTERS: &[&str] = &[
    "a", "ă", "â", "e", "ê", "i", "o", "ô", "ơ", "u", "ư", "oa", "oă", "oe", "uâ", "uê", "uy", "iê", "yê",
    "uô", "ươ", "uyê", "oo",
];

#[inline]
pub fn is_vowel(c: char) -> bool {
    VOWELS.contains(c)
}

#[inline]
fn is_letter(c: char) -> bool {
    c.is_ascii_lowercase() || c == 'đ' || is_vowel(c)
}

/// Chữ thường 1 ký tự.
///
/// Bản `std` dùng `char::to_lowercase` (giữ nguyên nếu lowercase sinh nhiều ký tự); bản `no_std`
/// chỉ hạ chữ ASCII + chữ Việt bằng bảng tĩnh (không kéo bảng Unicode của `core`).
#[inline]
pub fn lower(c: char) -> char {
    #[cfg(feature = "std")]
    {
        let mut it = c.to_lowercase();
        match (it.next(), it.next()) {
            (Some(l), None) => l,
            _ => c,
        }
    }
    #[cfg(not(feature = "std"))]
    {
        lower_table(c)
    }
}

/// Chữ hoa 1 ký tự.
///
/// Bản `std` dùng `char::to_uppercase`; bản `no_std` dùng bảng tĩnh như [`lower`].
#[inline]
pub fn upper(c: char) -> char {
    #[cfg(feature = "std")]
    {
        let mut it = c.to_uppercase();
        match (it.next(), it.next()) {
            (Some(u), None) => u,
            _ => c,
        }
    }
    #[cfg(not(feature = "std"))]
    {
        upper_table(c)
    }
}

fn demark(c: char) -> char {
    match c {
        'ă' | 'â' => 'a',
        'ê' => 'e',
        'ô' | 'ơ' => 'o',
        'ư' => 'u',
        _ => c,
    }
}

/// `cluster` có phải tiền tố (có thể mất dấu phụ) của `full` không?
/// Ví dụ `relax_prefix("u", "ươ")` và `relax_prefix("uo", "ươ")` đều đúng.
fn relax_prefix(cluster: &str, full: &str) -> bool {
    let mut it = full.chars();
    for c in cluster.chars() {
        match it.next() {
            Some(f) if c == f || c == demark(f) => {}
            _ => return false,
        }
    }
    true
}

/// `cluster` có phải biến thể bỏ dấu phụ đủ dài của `full` không?
/// Ví dụ `relax_exact("uo", "ươ")` đúng, `relax_exact("u", "ươ")` sai.
fn relax_exact(cluster: &str, full: &str) -> bool {
    cluster.chars().count() == full.chars().count() && relax_prefix(cluster, full)
}

/// `s` có phải tiền tố của một âm đầu (kể cả "gi"/"qu") không?
fn onset_prefix(s: &str) -> bool {
    !s.is_empty() && ONSETS.iter().copied().chain(["gi", "qu"]).any(|o| o.starts_with(s))
}

/// Cụm nguyên âm gõ dở (chưa đủ dấu) có thể hoàn thiện thành cụm mở/đóng không?
fn relaxable_any(cluster: &str) -> bool {
    OPEN_CLUSTERS
        .iter()
        .copied()
        .chain(CLOSED_CLUSTERS.iter().copied())
        .any(|full| relax_prefix(cluster, full))
}

/// Cụm đóng (có thể mất dấu) đi được với âm cuối `coda` (có thể mới gõ một phần) không?
fn coda_ok(cluster: &str, coda: &str, allow_coda_k: bool) -> bool {
    let codas = if allow_coda_k { CODAS_WITH_K } else { CODAS };
    codas.iter().copied().any(|full| {
        full.starts_with(coda)
            && CLOSED_CLUSTERS.iter().copied().any(|cl| {
                relax_exact(cluster, cl) && !((full == "ch" || full == "nh") && !CH_NH_CLUSTERS.contains(&cl))
            })
    })
}

// ---------------------------------------------------------------- ký tự

/// Ghép chữ cơ sở + dấu phụ + thanh thành 1 ký tự NFC.
///
/// Bản `std` dùng NFC của `unicode-normalization`; bản `no_std` dùng bảng tĩnh chữ Việt.
pub fn compose_char(base: char, mark: Option<Mark>, tone: u8, is_upper: bool) -> char {
    #[cfg(feature = "std")]
    let ch = compose_char_nfc(base, mark, tone);
    #[cfg(not(feature = "std"))]
    let ch = compose_char_table(base, mark, tone);
    if is_upper {
        upper(ch)
    } else {
        ch
    }
}

#[cfg(feature = "std")]
fn compose_char_nfc(base: char, mark: Option<Mark>, tone: u8) -> char {
    let mut buf: [char; 3] = ['\0'; 3];
    let mut n = 0;
    match mark {
        Some(Mark::Stroke) => {
            buf[n] = if base == 'd' { 'đ' } else { base };
            n += 1;
        }
        Some(m) => {
            buf[n] = base;
            n += 1;
            if let Some(c) = m.combining() {
                buf[n] = c;
                n += 1;
            }
        }
        None => {
            buf[n] = base;
            n += 1;
        }
    }
    if let Some(t) = tone_combining(tone) {
        buf[n] = t;
        n += 1;
    }
    let mut it = buf[..n].iter().copied().nfc();
    let ch = it.next().unwrap_or(base);
    debug_assert!(it.next().is_none(), "compose_char không ra 1 ký tự: {:?}", &buf[..n]);
    ch
}

/// Bảng chữ cái tiếng Việt dựng sẵn: (chữ cơ sở, dấu phụ, 6 thanh: ngang, sắc, huyền, hỏi, ngã, nặng).
#[cfg(any(not(feature = "std"), test))]
const VOWEL_TABLE: &[(char, Option<Mark>, [char; 6])] = &[
    ('a', None, ['a', 'á', 'à', 'ả', 'ã', 'ạ']),
    ('a', Some(Mark::Breve), ['ă', 'ắ', 'ằ', 'ẳ', 'ẵ', 'ặ']),
    ('a', Some(Mark::Circumflex), ['â', 'ấ', 'ầ', 'ẩ', 'ẫ', 'ậ']),
    ('e', None, ['e', 'é', 'è', 'ẻ', 'ẽ', 'ẹ']),
    ('e', Some(Mark::Circumflex), ['ê', 'ế', 'ề', 'ể', 'ễ', 'ệ']),
    ('i', None, ['i', 'í', 'ì', 'ỉ', 'ĩ', 'ị']),
    ('o', None, ['o', 'ó', 'ò', 'ỏ', 'õ', 'ọ']),
    ('o', Some(Mark::Circumflex), ['ô', 'ố', 'ồ', 'ổ', 'ỗ', 'ộ']),
    ('o', Some(Mark::Horn), ['ơ', 'ớ', 'ờ', 'ở', 'ỡ', 'ợ']),
    ('u', None, ['u', 'ú', 'ù', 'ủ', 'ũ', 'ụ']),
    ('u', Some(Mark::Horn), ['ư', 'ứ', 'ừ', 'ử', 'ữ', 'ự']),
    ('y', None, ['y', 'ý', 'ỳ', 'ỷ', 'ỹ', 'ỵ']),
];

/// Bảng hoa/thường chữ Việt (không gồm ASCII A-Z/a-z, xử lý bằng `to_ascii_*`).
#[cfg(any(not(feature = "std"), test))]
const CASE_PAIRS: &[(char, char)] = &[
    ('A', 'a'),
    ('Á', 'á'),
    ('À', 'à'),
    ('Ả', 'ả'),
    ('Ã', 'ã'),
    ('Ạ', 'ạ'),
    ('Ă', 'ă'),
    ('Ắ', 'ắ'),
    ('Ằ', 'ằ'),
    ('Ẳ', 'ẳ'),
    ('Ẵ', 'ẵ'),
    ('Ặ', 'ặ'),
    ('Â', 'â'),
    ('Ấ', 'ấ'),
    ('Ầ', 'ầ'),
    ('Ẩ', 'ẩ'),
    ('Ẫ', 'ẫ'),
    ('Ậ', 'ậ'),
    ('E', 'e'),
    ('É', 'é'),
    ('È', 'è'),
    ('Ẻ', 'ẻ'),
    ('Ẽ', 'ẽ'),
    ('Ẹ', 'ẹ'),
    ('Ê', 'ê'),
    ('Ế', 'ế'),
    ('Ề', 'ề'),
    ('Ể', 'ể'),
    ('Ễ', 'ễ'),
    ('Ệ', 'ệ'),
    ('I', 'i'),
    ('Í', 'í'),
    ('Ì', 'ì'),
    ('Ỉ', 'ỉ'),
    ('Ĩ', 'ĩ'),
    ('Ị', 'ị'),
    ('O', 'o'),
    ('Ó', 'ó'),
    ('Ò', 'ò'),
    ('Ỏ', 'ỏ'),
    ('Õ', 'õ'),
    ('Ọ', 'ọ'),
    ('Ô', 'ô'),
    ('Ố', 'ố'),
    ('Ồ', 'ồ'),
    ('Ổ', 'ổ'),
    ('Ỗ', 'ỗ'),
    ('Ộ', 'ộ'),
    ('Ơ', 'ơ'),
    ('Ớ', 'ớ'),
    ('Ờ', 'ờ'),
    ('Ở', 'ở'),
    ('Ỡ', 'ỡ'),
    ('Ợ', 'ợ'),
    ('U', 'u'),
    ('Ú', 'ú'),
    ('Ù', 'ù'),
    ('Ủ', 'ủ'),
    ('Ũ', 'ũ'),
    ('Ụ', 'ụ'),
    ('Ư', 'ư'),
    ('Ứ', 'ứ'),
    ('Ừ', 'ừ'),
    ('Ử', 'ử'),
    ('Ữ', 'ữ'),
    ('Ự', 'ự'),
    ('Y', 'y'),
    ('Ý', 'ý'),
    ('Ỳ', 'ỳ'),
    ('Ỷ', 'ỷ'),
    ('Ỹ', 'ỹ'),
    ('Ỵ', 'ỵ'),
    ('Đ', 'đ'),
];

#[cfg(any(not(feature = "std"), test))]
fn lower_table(c: char) -> char {
    if c.is_ascii_uppercase() {
        return c.to_ascii_lowercase();
    }
    CASE_PAIRS.iter().find(|(u, _)| *u == c).map(|(_, l)| *l).unwrap_or(c)
}

#[cfg(any(not(feature = "std"), test))]
fn upper_table(c: char) -> char {
    if c.is_ascii_lowercase() {
        return c.to_ascii_uppercase();
    }
    CASE_PAIRS.iter().find(|(_, l)| *l == c).map(|(u, _)| *u).unwrap_or(c)
}

/// Tách một chữ Việt đã dựng sẵn thành (chữ cơ sở, dấu phụ, thanh).
#[cfg(any(not(feature = "std"), test))]
fn vowel_shape(lo: char) -> Option<(char, Option<Mark>, u8)> {
    for &(base, mark, tones) in VOWEL_TABLE {
        if let Some(t) = tones.iter().position(|&c| c == lo) {
            return Some((base, mark, t as u8));
        }
    }
    None
}

/// Ghép chữ Việt không cần NFC/NFD (dùng cho profile `no_std`).
#[cfg(any(not(feature = "std"), test))]
fn compose_char_table(base: char, mark: Option<Mark>, tone: u8) -> char {
    if let Some(Mark::Stroke) = mark {
        return if base == 'd' { 'đ' } else { base };
    }
    let lo = lower(base);
    let base_upper = base != lo;
    let tone = if tone <= 5 { tone as usize } else { 0 };
    let mut out = lo;
    for &(b, m, tones) in VOWEL_TABLE {
        if b == lo && m == mark {
            out = tones[tone];
            break;
        }
    }
    if base_upper {
        upper(out)
    } else {
        out
    }
}

/// Tách 1 ký tự thành (chữ cơ sở thường, dấu phụ, thanh, viết hoa?).
pub fn decompose_char(ch: char) -> Decomposed {
    let lo = lower(ch);
    let is_upper = ch != lo;
    if lo == 'đ' {
        return Decomposed { base: 'd', mark: Some(Mark::Stroke), tone: 0, upper: is_upper };
    }
    #[cfg(feature = "std")]
    {
        let mut it = iter::once(lo).nfd();
        let base = it.next().unwrap_or(lo);
        let mut mark = None;
        let mut tone = 0;
        for c in it {
            if let Some(m) = Mark::from_combining(c) {
                mark = Some(m);
            } else if let Some(t) = combining_tone(c) {
                tone = t;
            }
        }
        Decomposed { base, mark, tone, upper: is_upper }
    }
    #[cfg(not(feature = "std"))]
    {
        match vowel_shape(lo) {
            Some((base, mark, tone)) => Decomposed { base, mark, tone, upper: is_upper },
            None => Decomposed { base: lo, mark: None, tone: 0, upper: is_upper },
        }
    }
}

/// Bỏ thanh khỏi chuỗi, trả về (chuỗi không thanh, thanh).
pub fn strip_tone(text: &str) -> (String, u8) {
    let mut out = String::with_capacity(text.len());
    let mut tone = 0;
    for ch in text.chars() {
        let d = decompose_char(ch);
        if d.tone != 0 {
            tone = d.tone;
        }
        out.push(compose_char(d.base, d.mark, 0, d.upper));
    }
    (out, tone)
}

// ---------------------------------------------------------------- phân tích

/// Tách chuỗi thường, không thanh thành âm đầu / cụm nguyên âm / phần còn lại.
pub fn parse(s: &str) -> Syllable {
    let cs: Vec<char> = s.chars().collect();
    let onset: &str = if s.starts_with("gi") && cs.len() > 2 && is_vowel(cs[2]) {
        "gi"
    } else if s.starts_with("qu") {
        "qu"
    } else {
        ONSETS.iter().copied().find(|o| s.starts_with(o)).unwrap_or("")
    };
    let i = onset.chars().count();
    let mut j = i;
    while j < cs.len() && is_vowel(cs[j]) {
        j += 1;
    }
    Syllable {
        onset: onset.to_string(),
        cluster: cs[i..j].iter().collect(),
        coda: cs[j..].iter().collect(),
        cluster_start: i,
    }
}

fn onset_ok(onset: &str, first: char) -> bool {
    let front = FRONT_VOWELS.contains(first);
    if matches!(onset, "k" | "gh" | "ngh") && !front {
        return false;
    }
    if matches!(onset, "c" | "ng" | "q") && front {
        return false;
    }
    if onset == "g" && (first == 'e' || first == 'ê') {
        return false;
    }
    if onset == "qu" && (first == 'u' || first == 'ư') {
        return false;
    }
    true
}

/// Kiểm tra chính tả 1 âm tiết (chuỗi thường, không thanh).
///
/// * `Valid`: âm tiết hoàn chỉnh.
/// * `Partial`: còn hoàn thiện được bằng cách gõ thêm chữ và/hoặc dấu phụ
///   (cho phép gõ dấu tự do: "chuyenj" + "e" -> "chuyện").
/// * `Invalid`: không thể thành âm tiết tiếng Việt.
pub fn check(s: &str, tone: u8) -> Status {
    check_with(s, tone, false)
}

/// Như [`check`] nhưng có tuỳ chọn cho âm cuối `k` (tên riêng: Đắk Lắk).
pub fn check_with(s: &str, tone: u8, allow_coda_k: bool) -> Status {
    if s.is_empty() {
        return Status::Partial;
    }
    if s.chars().any(|c| !is_letter(c)) {
        return Status::Invalid;
    }
    let syl = parse(s);
    if syl.cluster.is_empty() {
        if !syl.coda.is_empty() {
            return if onset_prefix(s) { Status::Partial } else { Status::Invalid };
        }
        return Status::Partial;
    }
    if syl.coda.chars().any(is_vowel) {
        return Status::Invalid;
    }
    let mut cluster = syl.cluster.clone();
    if syl.onset == "qu" && cluster.starts_with('y') {
        cluster.insert(0, 'u'); // quýt, quỳnh, quyết: kiểm tra như vần uy / uyê
    }
    let first = syl.cluster.chars().next().unwrap_or('a');
    if !onset_ok(&syl.onset, first) {
        return Status::Invalid;
    }
    let stop_bad = matches!(tone, 2..=4);
    let codas = if allow_coda_k { CODAS_WITH_K } else { CODAS };
    let stop_codas = if allow_coda_k { STOP_CODAS_WITH_K } else { STOP_CODAS };
    let coda = syl.coda.as_str();

    // --- hợp lệ hoàn chỉnh
    if coda.is_empty() {
        if OPEN_CLUSTERS.contains(&cluster.as_str()) {
            return Status::Valid;
        }
    } else if codas.contains(&coda)
        && CLOSED_CLUSTERS.contains(&cluster.as_str())
        && !((coda == "ch" || coda == "nh") && !CH_NH_CLUSTERS.contains(&cluster.as_str()))
    {
        if stop_codas.contains(&coda) && stop_bad {
            return Status::Invalid;
        }
        return Status::Valid;
    }

    // --- còn có thể hoàn thiện
    if coda.is_empty() {
        return if relaxable_any(&cluster) { Status::Partial } else { Status::Invalid };
    }
    if coda_ok(&cluster, coda, allow_coda_k) {
        if stop_bad && stop_codas.contains(&coda) {
            return Status::Invalid;
        }
        return Status::Partial;
    }
    Status::Invalid
}

/// Như [`check_with`] nhưng dùng khi kết thúc từ.
///
/// Âm tiết có âm cuối tắc (c, ch, p, t, và k khi bật tên riêng) phải mang thanh
/// sắc/nặng mới là từ hoàn chỉnh. Nhờ vậy `dât`/`bôt` bị coi là chưa hợp lệ ở cuối từ,
/// còn `lát`/`mút` vẫn hợp lệ.
pub fn check_final(s: &str, tone: u8, allow_coda_k: bool) -> Status {
    let st = check_with(s, tone, allow_coda_k);
    if st != Status::Valid {
        return st;
    }
    let syl = parse(s);
    let stop_codas = if allow_coda_k { STOP_CODAS_WITH_K } else { STOP_CODAS };
    if stop_codas.contains(&syl.coda.as_str()) && !matches!(tone, 1 | 5) {
        Status::Invalid
    } else {
        st
    }
}

/// Âm cuối tắc (c, ch, p, t) chỉ đi với thanh sắc / nặng.
pub fn tone_allowed(s: &str, tone: u8) -> bool {
    tone_allowed_with(s, tone, false)
}

/// Như [`tone_allowed`] nhưng tính cả âm cuối `k` khi bật tên riêng.
pub fn tone_allowed_with(s: &str, tone: u8, allow_coda_k: bool) -> bool {
    let syl = parse(s);
    let stop_codas = if allow_coda_k { STOP_CODAS_WITH_K } else { STOP_CODAS };
    !(stop_codas.contains(&syl.coda.as_str()) && matches!(tone, 2..=4))
}

/// Vị trí (theo char) đặt thanh trong chuỗi thường, không thanh.
pub fn tone_index(s: &str, style: ToneStyle) -> Option<usize> {
    let syl = parse(s);
    let c: Vec<char> = syl.cluster.chars().collect();
    let st = syl.cluster_start;
    if c.is_empty() {
        return None;
    }
    if let Some(p) = c.iter().position(|&x| x == 'ơ') {
        return Some(st + p); // ươ -> ơ, uơ -> ơ
    }
    if let Some(p) = c.iter().position(|&x| MARKED_VOWELS.contains(x)) {
        return Some(st + p); // ưa, uyê, uâ ...
    }
    if !syl.coda.is_empty() {
        return Some(st + c.len() - 1); // toán, huỳnh
    }
    if c.len() == 1 {
        return Some(st);
    }
    if c.len() == 3 {
        return Some(st + 1); // oái, khuỷu, ngoèo
    }
    if matches!(syl.cluster.as_str(), "oa" | "oe" | "uy") {
        return Some(st + if style == ToneStyle::New { 1 } else { 0 }); // hòa / hoà
    }
    Some(st) // mùa, kìa, hai
}

/// Đặt thanh lên một từ đã có dấu phụ (giữ hoa/thường).
pub fn place_tone(word: &str, tone: u8, style: ToneStyle) -> String {
    let (base, _) = strip_tone(word);
    if tone == 0 {
        return base;
    }
    #[cfg(feature = "std")]
    let lowered = base.to_lowercase();
    #[cfg(not(feature = "std"))]
    let lowered: String = base.chars().map(lower).collect();
    let idx = match tone_index(&lowered, style) {
        Some(i) => i,
        None => return base,
    };
    base.chars()
        .enumerate()
        .map(|(i, ch)| {
            if i == idx {
                let d = decompose_char(ch);
                compose_char(d.base, d.mark, tone, d.upper)
            } else {
                ch
            }
        })
        .collect()
}

#[cfg(test)]
mod unit {
    use super::*;

    #[test]
    fn relax_uo() {
        // "ươ" có 4 biến thể bỏ dấu; mỗi biến thể khớp đúng dạng gốc.
        for v in ["ươ", "uơ", "ưo", "uo"] {
            assert!(relax_exact(v, "ươ"), "{v}");
        }
        assert!(!relax_exact("u", "ươ"));
        assert!(relax_prefix("u", "ươ"));
    }

    #[test]
    fn compose_basic() {
        assert_eq!(compose_char('e', Some(Mark::Circumflex), 1, false), 'ế');
        assert_eq!(compose_char('d', Some(Mark::Stroke), 0, true), 'Đ');
        assert_eq!(compose_char('u', Some(Mark::Horn), 2, true), 'Ừ');
    }

    #[cfg(feature = "std")]
    #[test]
    fn table_matches_unicode_normalization() {
        for &(base, mark, _) in VOWEL_TABLE {
            for tone in 0..=5u8 {
                let ch = compose_char_nfc(base, mark, tone);
                assert_eq!(compose_char_table(base, mark, tone), ch, "{base:?} {mark:?} {tone}");
                assert_eq!(decompose_char(ch), Decomposed { base, mark, tone, upper: false }, "{ch:?}");
                assert_eq!(vowel_shape(lower(ch)), Some((base, mark, tone)));
            }
        }
    }

    #[cfg(feature = "std")]
    #[test]
    fn case_table_matches_unicode() {
        for &(u, l) in CASE_PAIRS {
            assert_eq!(lower(u), l);
            assert_eq!(upper(l), u);
            assert_eq!(lower_table(u), l);
            assert_eq!(upper_table(l), u);
        }
        for c in 'A'..='Z' {
            assert_eq!(lower(c), c.to_ascii_lowercase());
            assert_eq!(lower_table(c), lower(c));
            assert_eq!(upper(c.to_ascii_lowercase()), c);
            assert_eq!(upper_table(c.to_ascii_lowercase()), upper(c.to_ascii_lowercase()));
        }
    }

    #[test]
    fn check_final_stop_coda_requires_tone() {
        assert_eq!(check_final("dat", 0, false), Status::Invalid);
        assert_eq!(check_final("dat", 1, false), Status::Valid);
        assert_eq!(check_final("mô", 0, false), Status::Valid);
        assert_eq!(check_final("lat", 1, false), Status::Valid);
        assert_eq!(check_final("đăk", 1, true), Status::Valid);
        assert_eq!(check_final("đăk", 0, true), Status::Invalid);
    }

    #[test]
    fn coda_k_proper_names() {
        assert_eq!(check("đăk", 1), Status::Invalid);
        assert_eq!(check_with("đăk", 1, true), Status::Valid);
        assert_eq!(check_with("lăk", 5, true), Status::Valid);
        assert_eq!(check_with("đăk", 2, true), Status::Invalid);
        assert!(tone_allowed_with("đăk", 1, true));
        assert!(!tone_allowed_with("đăk", 3, true));
    }
}
