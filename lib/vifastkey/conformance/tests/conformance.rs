// SPDX-License-Identifier: MIT OR Apache-2.0
//! KT-889 — conformance ViFastKey trên crate **đã vendor** trong ViFastOs.
//!
//! Fixture: `test/fixtures/vifastkey-conformance-core.jsonl` (nguyên văn
//! `rust/conformance/core.jsonl` của ViFastKey commit `71e1a68771bbead9c97e7c5111813085b9347b2a`,
//! sha256 `fc6c504e995a68ba7b09ff14ec0a0116775ec9224f2713d8fd7ee1b8f9d9dad9`).
//! Lọc `im ∈ {telex, vni}` — 10.404 vector (Telex 5.252, VNI 5.152) — và chạy **cả hai**
//! đường: `transform_str` và `Composer` (push + result(false) từng phím, rồi result(final)).
//! Không dùng `serde_json`: parser JSON tối giản dưới đây chỉ nhận đúng schema của fixture.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

use vfk_core::{transform_str, Composer, InputMethodSpec, ToneStyle, TransformOptions, TELEX, VNI};

const EXPECTED_TOTAL: usize = 10_404;
const EXPECTED_TELEX: usize = 5_252;
const EXPECTED_VNI: usize = 5_152;
#[derive(Debug)]
enum Json {
    Str(String),
    Bool(bool),
    Obj(Vec<(String, Json)>),
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(text: &'a str) -> Self {
        Self { bytes: text.as_bytes(), pos: 0 }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> u8 {
        self.skip_ws();
        self.bytes[self.pos]
    }

    fn expect(&mut self, byte: u8) {
        let got = self.peek();
        assert_eq!(got, byte, "fixture JSON: chờ {:?}, gặp {:?} tại {}", byte as char, got as char, self.pos);
        self.pos += 1;
    }

    fn parse_string(&mut self) -> String {
        self.expect(b'"');
        let mut out = String::new();
        loop {
            let byte = self.bytes[self.pos];
            self.pos += 1;
            match byte {
                b'"' => return out,
                b'\\' => {
                    let esc = self.bytes[self.pos];
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let code = self.hex4();
                            let ch = if (0xD800..=0xDBFF).contains(&code) {
                                assert_eq!(self.bytes[self.pos], b'\\');
                                assert_eq!(self.bytes[self.pos + 1], b'u');
                                self.pos += 2;
                                let low = self.hex4();
                                let combined =
                                    0x10000 + (((code as u32) - 0xD800) << 10) + ((low as u32) - 0xDC00);
                                char::from_u32(combined).expect("surrogate pair")
                            } else {
                                char::from_u32(code as u32).expect("char")
                            };
                            out.push(ch);
                        }
                        other => panic!("fixture JSON: escape lạ \\{}", other as char),
                    }
                }
                other if other < 0x80 => out.push(other as char),
                _ => {
                    // UTF-8 nhiều byte: chép nguyên chuỗi từ vị trí byte bắt đầu.
                    let start = self.pos - 1;
                    let len = if byte >= 0xF0 {
                        4
                    } else if byte >= 0xE0 {
                        3
                    } else {
                        2
                    };
                    let end = start + len;
                    out.push_str(std::str::from_utf8(&self.bytes[start..end]).expect("utf8"));
                    self.pos = end;
                }
            }
        }
    }

    fn hex4(&mut self) -> u16 {
        let raw = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4]).expect("hex");
        self.pos += 4;
        u16::from_str_radix(raw, 16).expect("hex4")
    }

    fn parse_value(&mut self) -> Json {
        match self.peek() {
            b'"' => Json::Str(self.parse_string()),
            b'{' => {
                self.pos += 1;
                let mut fields = Vec::new();
                loop {
                    self.skip_ws();
                    if self.bytes[self.pos] == b'}' {
                        self.pos += 1;
                        break;
                    }
                    if self.bytes[self.pos] == b',' {
                        self.pos += 1;
                        continue;
                    }
                    let key = self.parse_string();
                    self.expect(b':');
                    let value = self.parse_value();
                    fields.push((key, value));
                }
                Json::Obj(fields)
            }
            b't' => {
                assert_eq!(&self.bytes[self.pos..self.pos + 4], b"true");
                self.pos += 4;
                Json::Bool(true)
            }
            b'f' => {
                assert_eq!(&self.bytes[self.pos..self.pos + 5], b"false");
                self.pos += 5;
                Json::Bool(false)
            }
            other => panic!("fixture JSON: giá trị lạ {:?} tại {}", other as char, self.pos),
        }
    }
}

fn get<'a>(obj: &'a [(String, Json)], key: &str) -> &'a Json {
    obj.iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value)
        .unwrap_or_else(|| panic!("fixture JSON: thiếu khoá {key}"))
}

fn as_str(value: &Json) -> &str {
    match value {
        Json::Str(text) => text,
        other => panic!("fixture JSON: chờ chuỗi, gặp {other:?}"),
    }
}

fn as_bool(value: &Json) -> bool {
    match value {
        Json::Bool(flag) => *flag,
        other => panic!("fixture JSON: chờ bool, gặp {other:?}"),
    }
}

struct Row {
    im: String,
    options: TransformOptions,
    final_: bool,
    keys: String,
    expected: String,
}

fn parse_row(line: &str) -> Row {
    let mut parser = Parser::new(line);
    let value = parser.parse_value();
    let fields = match value {
        Json::Obj(fields) => fields,
        other => panic!("fixture JSON: dòng không phải object: {other:?}"),
    };
    let opts = match get(&fields, "opts") {
        Json::Obj(opts) => opts,
        other => panic!("fixture JSON: opts không phải object: {other:?}"),
    };
    let opts = opts.as_slice();
    let options = TransformOptions {
        tone_style: if as_str(get(opts, "tone_style")) == "new" { ToneStyle::New } else { ToneStyle::Old },
        spell_check: as_bool(get(opts, "spell_check")),
        w_as_u: as_bool(get(opts, "w_as_u")),
        bracket_keys: as_bool(get(opts, "bracket_keys")),
        quick_telex: as_bool(get(opts, "quick_telex")),
        allow_coda_k: as_bool(get(opts, "allow_coda_k")),
    };
    Row {
        im: as_str(get(&fields, "im")).to_string(),
        options,
        final_: as_bool(get(&fields, "final")),
        keys: as_str(get(&fields, "keys")).to_string(),
        expected: as_str(get(&fields, "expected")).to_string(),
    }
}

/// Kiểm tra nhanh kết quả `transform_str` + `Composer` trên toàn bộ fixture.
#[test]
fn core_conformance_vendored() {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../test/fixtures/vifastkey-conformance-core.jsonl");
    let text = std::fs::read_to_string(&fixture)
        .unwrap_or_else(|e| panic!("không đọc được {}: {e}", fixture.display()));

    let mut total = 0usize;
    let mut by_im: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut str_pass = 0usize;
    let mut comp_pass = 0usize;
    let mut str_fails: Vec<String> = Vec::new();
    let mut comp_fails: Vec<String> = Vec::new();
    let start = Instant::now();

    for (lineno, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let row = parse_row(line);
        let im: &'static InputMethodSpec = match row.im.as_str() {
            "telex" => &TELEX,
            "vni" => &VNI,
            _ => continue,
        };
        total += 1;
        *by_im.entry(if row.im == "telex" { "telex" } else { "vni" }).or_default() += 1;

        let got = transform_str(&row.keys, im, &row.options, row.final_);
        if got.text == row.expected {
            str_pass += 1;
        } else if str_fails.len() < 10 {
            str_fails.push(format!(
                "line {} {} keys={:?} final={} got={:?} want={:?}",
                lineno + 1,
                row.im,
                row.keys,
                row.final_,
                got.text,
                row.expected
            ));
        }

        let mut composer = Composer::new(im, row.options);
        for key in row.keys.chars() {
            composer.push(key);
            let partial = composer.result(false);
            std::hint::black_box(partial.text.len());
        }
        let done = composer.result(row.final_);
        if done.text == row.expected {
            comp_pass += 1;
        } else if comp_fails.len() < 10 {
            comp_fails.push(format!(
                "line {} {} keys={:?} final={} got={:?} want={:?}",
                lineno + 1,
                row.im,
                row.keys,
                row.final_,
                done.text,
                row.expected
            ));
        }
    }

    let elapsed = start.elapsed();
    println!(
        "vifastkey-conformance: fixture={} vectors={} telex={} vni={} \
         transform_str={}/{} composer={}/{} elapsed={:?}",
        fixture.display(),
        total,
        by_im.get("telex").copied().unwrap_or(0),
        by_im.get("vni").copied().unwrap_or(0),
        str_pass,
        total,
        comp_pass,
        total,
        elapsed
    );
    if !str_fails.is_empty() {
        println!("transform_str failures:\n  {}", str_fails.join("\n  "));
    }
    if !comp_fails.is_empty() {
        println!("composer failures:\n  {}", comp_fails.join("\n  "));
    }
    assert_eq!(total, EXPECTED_TOTAL, "số vector Telex+VNI phải khớp pin");
    assert_eq!(by_im.get("telex").copied().unwrap_or(0), EXPECTED_TELEX);
    assert_eq!(by_im.get("vni").copied().unwrap_or(0), EXPECTED_VNI);
    assert_eq!(str_pass, total, "transform_str phải đạt toàn bộ");
    assert_eq!(comp_pass, total, "Composer phải đạt toàn bộ");
}
