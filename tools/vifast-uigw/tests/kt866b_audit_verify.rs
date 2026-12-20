// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-866b`** — test đỏ-trước CLI `vifast-uigw audit-verify` (AUD-10..14, 17..19, 23, 27, 28):
//! fixture `audit.log` VFAU v1 (legacy + chained), serial log/head đã trích, anchor store bền,
//! status/exit code/JSON. Chạy **binary thật** (`CARGO_BIN_EXE_vifast-uigw`) để kiểm cả mã thoát.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use vifast_gateway_core::audit_store::{
    crc32, encode_audit_chained, FLAG_HASH_CHAIN, GENESIS_HASH, HEADER_LEN, MAX_RECORD,
};
use vifast_gateway_core::{AuditEntry, AuditOutcome};
use vifast_ui_proto::Actor;

const TAG_A: [u8; 32] = [0xAA; 32];
const TAG_B: [u8; 32] = [0xBB; 32];

struct TmpDir {
    path: PathBuf,
}

impl TmpDir {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("kt866b-{tag}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("tạo thư mục tạm");
        Self { path }
    }
}

impl Drop for TmpDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

struct Outcome {
    code: i32,
    stdout: String,
    stderr: String,
}

fn run_verify(dir: &Path, args: &[&str]) -> Outcome {
    let exe = env!("CARGO_BIN_EXE_vifast-uigw");
    let mut full = vec!["audit-verify"];
    full.extend_from_slice(args);
    let out = Command::new(exe)
        .args(&full)
        .current_dir(dir)
        .output()
        .expect("chạy vifast-uigw");
    Outcome {
        code: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).to_string(),
        stderr: String::from_utf8_lossy(&out.stderr).to_string(),
    }
}

fn write_file(dir: &Path, name: &str, data: &[u8]) {
    fs::write(dir.join(name), data).expect("ghi fixture");
}

fn read_file(dir: &Path, name: &str) -> Vec<u8> {
    fs::read(dir.join(name)).expect("đọc fixture")
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn marker_line(tag: &[u8; 32], seq: u64, hash: &[u8; 32], len: u64) -> String {
    format!(
        "# [UIGW] audit-head v=1 tag={} seq={seq} hash={} len={len}\n",
        hex(tag),
        hex(hash)
    )
}

fn anchor_line(tag: &[u8; 32], seq: u64, hash: &[u8; 32], len: u64) -> String {
    format!(
        "VIFAST-AUDIT-ANCHOR v=1 tag={} seq={seq} hash={} len={len}\n",
        hex(tag),
        hex(hash)
    )
}

struct Chain {
    bytes: Vec<u8>,
    hashes: Vec<[u8; 32]>,
    ends: Vec<u64>,
}

impl Chain {
    fn head_line(&self, tag: &[u8; 32], count: usize) -> String {
        assert!(count >= 1 && count <= self.hashes.len());
        marker_line(
            tag,
            count as u64,
            &self.hashes[count - 1],
            self.ends[count - 1],
        )
    }

    fn prefix(&self, count: usize) -> Vec<u8> {
        if count == 0 {
            return Vec::new();
        }
        let end = self.ends[count - 1] as usize;
        self.bytes[..end].to_vec()
    }
}

fn entry(seq: u64, label: &str) -> AuditEntry {
    AuditEntry {
        seq,
        tick: seq + 10,
        client: 1,
        actor: Actor::Local,
        action_id: seq,
        node: None,
        summary: format!("{label} #{seq}"),
        outcome: AuditOutcome::Allowed,
    }
}

fn build_chain_seqs(seqs: &[u64], label: &str) -> Chain {
    let mut bytes = Vec::new();
    let mut hashes = Vec::new();
    let mut ends = Vec::new();
    let mut prev = GENESIS_HASH;
    for &seq in seqs {
        let mut buf = [0u8; MAX_RECORD];
        let (n, hash) =
            encode_audit_chained(seq, &entry(seq, label), &prev, &mut buf).expect("encode");
        bytes.extend_from_slice(&buf[..n]);
        hashes.push(hash);
        ends.push(bytes.len() as u64);
        prev = hash;
    }
    Chain {
        bytes,
        hashes,
        ends,
    }
}

fn build_chain(n: usize, label: &str) -> Chain {
    let seqs: Vec<u64> = (1..=n as u64).collect();
    build_chain_seqs(&seqs, label)
}

/// Khung legacy (không bit chain): bỏ 32 B hash cuối payload, sửa flags/len/CRC.
fn encode_legacy(seq: u64, label: &str, out: &mut Vec<u8>) -> usize {
    let mut frame = [0u8; MAX_RECORD];
    encode_audit_chained(seq, &entry(seq, label), &GENESIS_HASH, &mut frame).expect("encode");
    let plen = usize::from(u16::from_le_bytes([frame[6], frame[7]]));
    assert!(plen > 32);
    let fields_len = plen - 32;
    let mut legacy = frame[..HEADER_LEN + fields_len].to_vec();
    legacy[5] &= !FLAG_HASH_CHAIN;
    legacy[6..8].copy_from_slice(&(fields_len as u16).to_le_bytes());
    let crc = crc32(&legacy);
    legacy.extend_from_slice(&crc.to_le_bytes());
    let len = legacy.len();
    out.extend_from_slice(&legacy);
    len
}

fn flip_payload_recompute_crc(bytes: &mut [u8], record_start: usize) {
    let plen = usize::from(u16::from_le_bytes([
        bytes[record_start + 6],
        bytes[record_start + 7],
    ]));
    bytes[record_start + HEADER_LEN + 2] ^= 0xFF;
    let crc_off = record_start + HEADER_LEN + plen;
    let crc = crc32(&bytes[record_start..crc_off]);
    bytes[crc_off..crc_off + 4].copy_from_slice(&crc.to_le_bytes());
}

fn json_status(json: &str) -> String {
    let key = "\"status\":\"";
    let start = json
        .find(key)
        .unwrap_or_else(|| panic!("JSON thiếu status: {json}"))
        + key.len();
    let rest = &json[start..];
    let end = rest.find('"').expect("status đóng");
    rest[..end].to_string()
}

fn json_u64(json: &str, key: &str) -> u64 {
    let needle = format!("\"{key}\":");
    let start = json
        .find(&needle)
        .unwrap_or_else(|| panic!("JSON thiếu {key}: {json}"))
        + needle.len();
    let rest = &json[start..];
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    rest[..end]
        .parse()
        .unwrap_or_else(|_| panic!("{key} không phải số: {json}"))
}

fn json_bool(json: &str, key: &str) -> bool {
    let needle = format!("\"{key}\":");
    let start = json
        .find(&needle)
        .unwrap_or_else(|| panic!("JSON thiếu {key}: {json}"))
        + needle.len();
    rest_bool(&json[start..])
}

fn rest_bool(rest: &str) -> bool {
    if rest.starts_with("true") {
        true
    } else if rest.starts_with("false") {
        false
    } else {
        panic!("giá trị bool lạ: {rest}");
    }
}

fn assert_json_keys(json: &str) {
    for key in [
        "status",
        "records",
        "last_seq",
        "anchor_seq",
        "torn_tail",
        "corrupt",
        "unanchored_tail",
        "legacy",
        "tag_seen",
    ] {
        assert!(
            json.contains(&format!("\"{key}\":")),
            "JSON thiếu trường {key}: {json}"
        );
    }
}

fn assert_exit(out: &Outcome, code: i32, status: &str) {
    assert_eq!(
        out.code, code,
        "mã thoát sai (mong {code} {status}): stdout={} stderr={}",
        out.stdout, out.stderr
    );
    assert_eq!(
        json_status(&out.stdout),
        status,
        "status sai: stdout={} stderr={}",
        out.stdout,
        out.stderr
    );
    assert_json_keys(&out.stdout);
}

#[test]
fn aud10_legacy_va_chuoi_tuong_thich_voi_format_v1() {
    // (1) Chuỗi chained hợp lệ, chưa có anchor: --init-anchor tạo baseline rồi OK.
    let dir = TmpDir::new("aud10-ok");
    let chain = build_chain(2, "aud10");
    write_file(&dir.path, "audit.log", &chain.bytes);
    write_file(
        &dir.path,
        "serial.log",
        chain.head_line(&TAG_A, 2).as_bytes(),
    );
    let first = run_verify(
        &dir.path,
        &[
            "--log",
            "audit.log",
            "--serial",
            "serial.log",
            "--anchor",
            "anchor.txt",
            "--init-anchor",
        ],
    );
    assert_exit(&first, 0, "OK");
    assert_eq!(json_u64(&first.stdout, "records"), 2);
    assert_eq!(json_u64(&first.stdout, "last_seq"), 2);
    assert_eq!(json_u64(&first.stdout, "anchor_seq"), 0);
    assert!(json_bool(&first.stdout, "tag_seen"));
    assert!(dir.path.join("anchor.txt").exists(), "phải tạo anchor");
    let second = run_verify(
        &dir.path,
        &[
            "--log",
            "audit.log",
            "--serial",
            "serial.log",
            "--anchor",
            "anchor.txt",
        ],
    );
    assert_exit(&second, 0, "OK");
    assert_eq!(json_u64(&second.stdout, "anchor_seq"), 2);

    // (2) Legacy record (không bit chain) vẫn đọc được; verifier báo LEGACY, không OK.
    let dir2 = TmpDir::new("aud10-legacy");
    let mut legacy_bytes = Vec::new();
    encode_legacy(1, "legacy", &mut legacy_bytes);
    let (r2, h2) = {
        let mut buf = [0u8; MAX_RECORD];
        let (n, hash) =
            encode_audit_chained(2, &entry(2, "chain"), &GENESIS_HASH, &mut buf).expect("encode");
        (buf[..n].to_vec(), hash)
    };
    legacy_bytes.extend_from_slice(&r2);
    let total = legacy_bytes.len() as u64;
    write_file(&dir2.path, "audit.log", &legacy_bytes);
    write_file(
        &dir2.path,
        "serial.log",
        marker_line(&TAG_A, 2, &h2, total).as_bytes(),
    );
    let legacy = run_verify(
        &dir2.path,
        &[
            "--log",
            "audit.log",
            "--serial",
            "serial.log",
            "--anchor",
            "anchor.txt",
        ],
    );
    assert_exit(&legacy, 3, "LEGACY");
    assert!(json_bool(&legacy.stdout, "legacy"));
    assert_eq!(json_u64(&legacy.stdout, "records"), 2);
    assert!(
        !dir2.path.join("anchor.txt").exists(),
        "LEGACY không được tạo anchor"
    );
}

#[test]
fn aud11_sua_xoa_trao_chen_giua_deu_la_tamper() {
    let chain = build_chain(3, "aud11");
    let head3 = chain.head_line(&TAG_A, 3);
    let dir = TmpDir::new("aud11");
    let cases: Vec<(&str, Vec<u8>, bool)> = vec![
        (
            "sua-payload-crc-dung",
            {
                let mut v = chain.bytes.clone();
                flip_payload_recompute_crc(&mut v, chain.ends[0] as usize);
                v
            },
            false,
        ),
        (
            "xoa-ban-ghi-giua",
            {
                let mut v = Vec::new();
                v.extend_from_slice(&chain.bytes[..chain.ends[0] as usize]);
                v.extend_from_slice(&chain.bytes[chain.ends[1] as usize..]);
                v
            },
            false,
        ),
        (
            "trao-ban-ghi-1-2",
            {
                let mut v = Vec::new();
                v.extend_from_slice(&chain.bytes[chain.ends[0] as usize..chain.ends[1] as usize]);
                v.extend_from_slice(&chain.bytes[..chain.ends[0] as usize]);
                v.extend_from_slice(&chain.bytes[chain.ends[1] as usize..]);
                v
            },
            false,
        ),
        (
            "chen-lai-ban-ghi-cu",
            {
                let mut v = Vec::new();
                v.extend_from_slice(&chain.bytes[..chain.ends[0] as usize]);
                v.extend_from_slice(&chain.bytes[..chain.ends[0] as usize]);
                v.extend_from_slice(&chain.bytes[chain.ends[0] as usize..]);
                v
            },
            false,
        ),
        // Xoá bản ghi giữa rồi tính lại chuỗi cho hợp lệ ⇒ lộ hở record_seq (1,3) phải TAMPER.
        (
            "ho-seq-1-3-chain-hop-le",
            {
                let r1 = build_chain_seqs(&[1], "aud11");
                // Chain lại bản ghi seq=3 từ hash bản ghi 1.
                let mut buf = [0u8; MAX_RECORD];
                let (n, _) = encode_audit_chained(3, &entry(3, "aud11"), &r1.hashes[0], &mut buf)
                    .expect("encode seq3");
                let mut v = r1.bytes.clone();
                v.extend_from_slice(&buf[..n]);
                v
            },
            true,
        ),
    ];
    for (name, mutated, expect_seq_gap_only) in cases {
        write_file(&dir.path, "audit.log", &mutated);
        // Head lấy theo log bị sửa để không lẫn TRUNCATED; riêng ca seq-gap head khớp chain mới.
        let head = if expect_seq_gap_only {
            let mut buf = [0u8; MAX_RECORD];
            let r1 = build_chain_seqs(&[1], "aud11");
            let (n, h3) = encode_audit_chained(3, &entry(3, "aud11"), &r1.hashes[0], &mut buf)
                .expect("encode seq3");
            marker_line(&TAG_A, 3, &h3, (r1.bytes.len() + n) as u64)
        } else {
            head3.clone()
        };
        write_file(&dir.path, "serial.log", head.as_bytes());
        let out = run_verify(
            &dir.path,
            &[
                "--log",
                "audit.log",
                "--serial",
                "serial.log",
                "--anchor",
                "anchor.txt",
            ],
        );
        assert_exit(&out, 2, "TAMPER");
        if expect_seq_gap_only {
            assert_eq!(
                json_u64(&out.stdout, "corrupt"),
                0,
                "ca {name}: chain hợp lệ, lỗi nằm ở record_seq"
            );
        } else {
            assert!(
                json_u64(&out.stdout, "corrupt") > 0 || json_bool(&out.stdout, "torn_tail"),
                "ca {name}: phải có corrupt/torn: {}",
                out.stdout
            );
        }
        assert!(!dir.path.join("anchor.txt").exists());
    }
}

#[test]
fn aud12_cat_duoi_co_anchor_la_truncated() {
    let dir = TmpDir::new("aud12");
    let chain = build_chain(3, "aud12");
    write_file(&dir.path, "audit.log", &chain.prefix(2));
    write_file(
        &dir.path,
        "serial.log",
        chain.head_line(&TAG_A, 3).as_bytes(),
    );
    write_file(
        &dir.path,
        "anchor.txt",
        anchor_line(&TAG_A, 3, &chain.hashes[2], chain.ends[2]).as_bytes(),
    );
    let before = read_file(&dir.path, "anchor.txt");
    let out = run_verify(
        &dir.path,
        &[
            "--log",
            "audit.log",
            "--serial",
            "serial.log",
            "--anchor",
            "anchor.txt",
        ],
    );
    assert_exit(&out, 2, "TRUNCATED");
    assert_eq!(json_u64(&out.stdout, "records"), 2);
    assert_eq!(json_u64(&out.stdout, "last_seq"), 2);
    assert_eq!(json_u64(&out.stdout, "anchor_seq"), 3);
    assert!(!json_bool(&out.stdout, "torn_tail"));
    assert_eq!(json_u64(&out.stdout, "corrupt"), 0);
    assert_eq!(
        read_file(&dir.path, "anchor.txt"),
        before,
        "verify fail không được ghi đè anchor"
    );
}

#[test]
fn aud13_rollback_prefix_cu_la_rollback() {
    let dir = TmpDir::new("aud13");
    let chain = build_chain(3, "aud13");
    write_file(&dir.path, "audit.log", &chain.prefix(2));
    // Boot hiện tại chỉ thấy prefix cũ (head seq 2) trong khi anchor đã tới seq 3.
    write_file(
        &dir.path,
        "serial.log",
        chain.head_line(&TAG_B, 2).as_bytes(),
    );
    write_file(
        &dir.path,
        "anchor.txt",
        anchor_line(&TAG_A, 3, &chain.hashes[2], chain.ends[2]).as_bytes(),
    );
    let before = read_file(&dir.path, "anchor.txt");
    let out = run_verify(
        &dir.path,
        &[
            "--log",
            "audit.log",
            "--serial",
            "serial.log",
            "--anchor",
            "anchor.txt",
        ],
    );
    assert_exit(&out, 2, "ROLLBACK");
    assert_eq!(json_u64(&out.stdout, "anchor_seq"), 3);
    assert_eq!(json_u64(&out.stdout, "last_seq"), 2);
    assert_eq!(read_file(&dir.path, "anchor.txt"), before);
}

#[test]
fn aud14_ghi_lai_toan_bo_chuoi_hop_le_voi_anchor_cu_la_tamper() {
    let dir = TmpDir::new("aud14");
    let old = build_chain(2, "old");
    let new = build_chain(3, "new");
    write_file(&dir.path, "audit.log", &new.bytes);
    write_file(&dir.path, "serial.log", new.head_line(&TAG_B, 3).as_bytes());
    write_file(
        &dir.path,
        "anchor.txt",
        anchor_line(&TAG_A, 2, &old.hashes[1], old.ends[1]).as_bytes(),
    );
    let before = read_file(&dir.path, "anchor.txt");
    let out = run_verify(
        &dir.path,
        &[
            "--log",
            "audit.log",
            "--serial",
            "serial.log",
            "--anchor",
            "anchor.txt",
        ],
    );
    assert_exit(&out, 2, "TAMPER");
    assert_eq!(json_u64(&out.stdout, "anchor_seq"), 2);
    assert_eq!(
        json_u64(&out.stdout, "corrupt"),
        0,
        "chuỗi mới tự nó hợp lệ"
    );
    assert_eq!(read_file(&dir.path, "anchor.txt"), before);

    // Không anchor (và không --init-anchor): không được OK (AUD-14).
    let _ = fs::remove_file(dir.path.join("anchor.txt"));
    let no_anchor = run_verify(
        &dir.path,
        &[
            "--log",
            "audit.log",
            "--serial",
            "serial.log",
            "--anchor",
            "anchor.txt",
        ],
    );
    assert_exit(&no_anchor, 3, "NO_ANCHOR");
    assert!(!dir.path.join("anchor.txt").exists());
}

#[test]
fn aud17_unanchored_tail_va_torn_tach_biet() {
    let dir = TmpDir::new("aud17");
    let chain = build_chain(3, "aud17");
    // (1) Head/anchor dừng ở seq 2, log có thêm bản ghi seq 3 hợp lệ ⇒ UNANCHORED_TAIL.
    write_file(&dir.path, "audit.log", &chain.bytes);
    write_file(
        &dir.path,
        "serial.log",
        chain.head_line(&TAG_A, 2).as_bytes(),
    );
    write_file(
        &dir.path,
        "anchor.txt",
        anchor_line(&TAG_A, 2, &chain.hashes[1], chain.ends[1]).as_bytes(),
    );
    let out = run_verify(
        &dir.path,
        &[
            "--log",
            "audit.log",
            "--serial",
            "serial.log",
            "--anchor",
            "anchor.txt",
        ],
    );
    assert_exit(&out, 3, "UNANCHORED_TAIL");
    assert!(json_bool(&out.stdout, "unanchored_tail"));
    assert_eq!(json_u64(&out.stdout, "records"), 3);
    assert_eq!(json_u64(&out.stdout, "last_seq"), 3);
    assert!(!json_bool(&out.stdout, "torn_tail"));
    // --allow-unanchored-tail nới đúng ranh giới này, không nới TORN/legacy.
    let allowed = run_verify(
        &dir.path,
        &[
            "--log",
            "audit.log",
            "--serial",
            "serial.log",
            "--anchor",
            "anchor.txt",
            "--allow-unanchored-tail",
        ],
    );
    assert_exit(&allowed, 0, "OK");
    assert!(json_bool(&allowed.stdout, "unanchored_tail"));
    let anchor = String::from_utf8(read_file(&dir.path, "anchor.txt")).unwrap();
    assert!(
        anchor.contains(" seq=2 "),
        "anchor không được nhảy lên bản ghi chưa có head: {anchor}"
    );

    // (2) Torn EOF sau head seq 2: TORN (exit 3), không nhầm TAMPER; phần anchored còn nguyên.
    let mut torn = chain.prefix(2);
    torn.extend_from_slice(b"VFAU\x01\x00\x10\x00\x03\x00\x00\x00\x00");
    write_file(&dir.path, "audit.log", &torn);
    write_file(
        &dir.path,
        "serial.log",
        chain.head_line(&TAG_A, 2).as_bytes(),
    );
    write_file(
        &dir.path,
        "anchor.txt",
        anchor_line(&TAG_A, 2, &chain.hashes[1], chain.ends[1]).as_bytes(),
    );
    let torn_out = run_verify(
        &dir.path,
        &[
            "--log",
            "audit.log",
            "--serial",
            "serial.log",
            "--anchor",
            "anchor.txt",
        ],
    );
    assert_exit(&torn_out, 3, "TORN");
    assert!(json_bool(&torn_out.stdout, "torn_tail"));
    assert!(!json_bool(&torn_out.stdout, "unanchored_tail"));
    assert_eq!(json_u64(&torn_out.stdout, "corrupt"), 0);
    assert_eq!(json_u64(&torn_out.stdout, "records"), 2);

    // (3) Anchor/head vượt quá phần hợp lệ cuối (seq 3) do torn bản ghi 3 ⇒ TRUNCATED (exit 2).
    let torn3 = &chain.bytes[..chain.ends[1] as usize + 20];
    write_file(&dir.path, "audit.log", torn3);
    write_file(
        &dir.path,
        "serial.log",
        chain.head_line(&TAG_A, 3).as_bytes(),
    );
    write_file(
        &dir.path,
        "anchor.txt",
        anchor_line(&TAG_A, 3, &chain.hashes[2], chain.ends[2]).as_bytes(),
    );
    let trunc = run_verify(
        &dir.path,
        &[
            "--log",
            "audit.log",
            "--serial",
            "serial.log",
            "--anchor",
            "anchor.txt",
        ],
    );
    assert_exit(&trunc, 2, "TRUNCATED");
    assert!(json_bool(&trunc.stdout, "torn_tail"));
    assert_eq!(json_u64(&trunc.stdout, "records"), 2);
}

#[test]
fn aud18_marker_gia_sai_tag_bi_bo_va_cat_that_van_truncated() {
    let dir = TmpDir::new("aud18");
    let chain = build_chain(3, "aud18");
    write_file(&dir.path, "audit.log", &chain.prefix(2));
    // Serial: marker thật tag A seq 3 rồi marker giả tag B cố hợp thức hoá log seq 2.
    let mut serial = chain.head_line(&TAG_A, 3);
    serial.push_str(&chain.head_line(&TAG_B, 2));
    // Kẻ tấn công còn in body giả khác seq/hash/len.
    serial.push_str(&marker_line(&TAG_B, 99, &[0x99; 32], 9999));
    write_file(&dir.path, "serial.log", serial.as_bytes());
    write_file(
        &dir.path,
        "anchor.txt",
        anchor_line(&TAG_A, 3, &chain.hashes[2], chain.ends[2]).as_bytes(),
    );
    let out = run_verify(
        &dir.path,
        &[
            "--log",
            "audit.log",
            "--serial",
            "serial.log",
            "--anchor",
            "anchor.txt",
        ],
    );
    assert_exit(&out, 2, "TRUNCATED");
    assert!(json_bool(&out.stdout, "tag_seen"));
    assert_eq!(json_u64(&out.stdout, "anchor_seq"), 3);
}

#[test]
fn aud19_tag_khong_ro_trong_json_va_audit_log() {
    let dir = TmpDir::new("aud19");
    let chain = build_chain(2, "aud19");
    let secret_hex = hex(&TAG_A);
    write_file(&dir.path, "audit.log", &chain.bytes);
    write_file(
        &dir.path,
        "serial.log",
        chain.head_line(&TAG_A, 2).as_bytes(),
    );
    let out = run_verify(
        &dir.path,
        &[
            "--log",
            "audit.log",
            "--serial",
            "serial.log",
            "--anchor",
            "anchor.txt",
            "--init-anchor",
        ],
    );
    assert_exit(&out, 0, "OK");
    assert!(
        !out.stdout.contains(&secret_hex) && !out.stderr.contains(&secret_hex),
        "tag không được xuất hiện trong stdout/stderr"
    );
    let log = read_file(&dir.path, "audit.log");
    assert!(
        !String::from_utf8_lossy(&log).contains(&secret_hex),
        "audit.log không được chứa tag"
    );
    assert!(
        !log.windows(32).any(|w| w == TAG_A),
        "audit.log không được chứa 32 B tag thô"
    );
    let anchor = String::from_utf8(read_file(&dir.path, "anchor.txt")).unwrap();
    assert!(
        anchor.contains(&secret_hex),
        "anchor store host giữ tag để đối chiếu (chỉ host): {anchor}"
    );
}

#[test]
fn aud23b_loi_dung_va_io_exit1_json_error() {
    let dir = TmpDir::new("aud23b");
    // Thiếu --log ⇒ lỗi dùng, vẫn in JSON đủ trường, exit 1.
    let missing = run_verify(&dir.path, &["--serial", "serial.log"]);
    assert_eq!(missing.code, 1);
    assert_eq!(json_status(&missing.stdout), "ERROR");
    assert_json_keys(&missing.stdout);
    // Log không tồn tại ⇒ lỗi IO.
    let io = run_verify(&dir.path, &["--log", "khong-co.log"]);
    assert_eq!(io.code, 1);
    assert_eq!(json_status(&io.stdout), "ERROR");
    assert!(io.stdout.contains("\"error\":\"log-io\""));
    // --serial và --head-file cùng lúc ⇒ lỗi dùng.
    let conflict = run_verify(
        &dir.path,
        &["--log", "audit.log", "--serial", "a", "--head-file", "b"],
    );
    assert_eq!(conflict.code, 1);
    assert_eq!(json_status(&conflict.stdout), "ERROR");
    assert!(conflict.stdout.contains("\"error\":\"usage\""));
}

#[test]
fn aud27_hai_boot_anchor_ben_va_khong_cap_nhat_khi_fail() {
    let dir = TmpDir::new("aud27");
    let boot1 = build_chain(2, "aud27");
    write_file(&dir.path, "audit.log", &boot1.bytes);
    write_file(
        &dir.path,
        "serial.log",
        boot1.head_line(&TAG_A, 2).as_bytes(),
    );
    let ok = run_verify(
        &dir.path,
        &[
            "--log",
            "audit.log",
            "--serial",
            "serial.log",
            "--anchor",
            "anchor.txt",
            "--init-anchor",
        ],
    );
    assert_exit(&ok, 0, "OK");
    let anchor_after_boot1 = read_file(&dir.path, "anchor.txt");

    // Boot 2: log bị xoá về rỗng (reset), guest phát head rỗng với tag boot mới.
    write_file(&dir.path, "audit.log", b"");
    write_file(
        &dir.path,
        "serial.log",
        marker_line(&TAG_B, 0, &GENESIS_HASH, 0).as_bytes(),
    );
    let reset = run_verify(
        &dir.path,
        &[
            "--log",
            "audit.log",
            "--serial",
            "serial.log",
            "--anchor",
            "anchor.txt",
        ],
    );
    assert_exit(&reset, 2, "ROLLBACK");
    assert_eq!(json_u64(&reset.stdout, "records"), 0);
    assert_eq!(json_u64(&reset.stdout, "last_seq"), 0);
    assert_eq!(json_u64(&reset.stdout, "anchor_seq"), 2);
    assert_eq!(
        read_file(&dir.path, "anchor.txt"),
        anchor_after_boot1,
        "verify fail không được cập nhật anchor"
    );

    // Boot 2 (biến thể): log bị rút gọn còn prefix seq 1, head boot 2 khớp prefix ⇒ ROLLBACK.
    write_file(&dir.path, "audit.log", &boot1.prefix(1));
    write_file(
        &dir.path,
        "serial.log",
        boot1.head_line(&TAG_B, 1).as_bytes(),
    );
    let cut = run_verify(
        &dir.path,
        &[
            "--log",
            "audit.log",
            "--serial",
            "serial.log",
            "--anchor",
            "anchor.txt",
        ],
    );
    assert_exit(&cut, 2, "ROLLBACK");
    assert_eq!(json_u64(&cut.stdout, "records"), 1);
    assert_eq!(read_file(&dir.path, "anchor.txt"), anchor_after_boot1);

    // Boot 3 hợp lệ nối tiếp (log 2 bản ghi, head khớp, anchor cũ seq 2) ⇒ OK, anchor giữ seq 2.
    write_file(&dir.path, "audit.log", &boot1.bytes);
    write_file(
        &dir.path,
        "serial.log",
        boot1.head_line(&TAG_B, 2).as_bytes(),
    );
    let boot3 = run_verify(
        &dir.path,
        &[
            "--log",
            "audit.log",
            "--serial",
            "serial.log",
            "--anchor",
            "anchor.txt",
        ],
    );
    assert_exit(&boot3, 0, "OK");
    assert_eq!(json_u64(&boot3.stdout, "anchor_seq"), 2);
}

#[test]
fn aud23_cli_du_trang_thai_exit_code_va_json() {
    let dir = TmpDir::new("aud23");
    let chain = build_chain(3, "aud23");
    // Helper chạy một fixture và trả (code, status, json).
    let run_case = |name: &str, log: &[u8], serial: &str, anchor: Option<&[u8]>, extra: &[&str]| {
        let case_dir = dir.path.join(name);
        fs::create_dir_all(&case_dir).unwrap();
        fs::write(case_dir.join("audit.log"), log).unwrap();
        fs::write(case_dir.join("serial.log"), serial.as_bytes()).unwrap();
        if let Some(a) = anchor {
            fs::write(case_dir.join("anchor.txt"), a).unwrap();
        }
        let exe = env!("CARGO_BIN_EXE_vifast-uigw");
        let mut args = vec![
            "audit-verify",
            "--log",
            "audit.log",
            "--serial",
            "serial.log",
            "--anchor",
            "anchor.txt",
        ];
        args.extend_from_slice(extra);
        let out = Command::new(exe)
            .args(&args)
            .current_dir(&case_dir)
            .output()
            .unwrap();
        Outcome {
            code: out.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&out.stdout).to_string(),
            stderr: String::from_utf8_lossy(&out.stderr).to_string(),
        }
    };

    let anchor3 = anchor_line(&TAG_A, 3, &chain.hashes[2], chain.ends[2]).into_bytes();
    let anchor2 = anchor_line(&TAG_A, 2, &chain.hashes[1], chain.ends[1]).into_bytes();

    // OK (dùng --head-file thay serial để kiểm cả input head đã trích).
    let ok_dir = dir.path.join("ok-headfile");
    fs::create_dir_all(&ok_dir).unwrap();
    fs::write(ok_dir.join("audit.log"), &chain.bytes).unwrap();
    fs::write(
        ok_dir.join("head.txt"),
        chain.head_line(&TAG_A, 3).as_bytes(),
    )
    .unwrap();
    fs::write(ok_dir.join("anchor.txt"), &anchor3).unwrap();
    let exe = env!("CARGO_BIN_EXE_vifast-uigw");
    let ok_out = Command::new(exe)
        .args([
            "audit-verify",
            "--log",
            "audit.log",
            "--head-file",
            "head.txt",
            "--anchor",
            "anchor.txt",
        ])
        .current_dir(&ok_dir)
        .output()
        .unwrap();
    let ok = Outcome {
        code: ok_out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&ok_out.stdout).to_string(),
        stderr: String::from_utf8_lossy(&ok_out.stderr).to_string(),
    };
    assert_exit(&ok, 0, "OK");

    // TAMPER: sửa payload giữa chuỗi + CRC đúng.
    let mut tampered = chain.bytes.clone();
    flip_payload_recompute_crc(&mut tampered, chain.ends[0] as usize);
    let tamper = run_case(
        "tamper",
        &tampered,
        &chain.head_line(&TAG_A, 3),
        Some(&anchor3),
        &[],
    );
    assert_exit(&tamper, 2, "TAMPER");

    // TRUNCATED: anchor/head seq 3, log chỉ còn 2 bản ghi.
    let truncated = run_case(
        "truncated",
        &chain.prefix(2),
        &chain.head_line(&TAG_A, 3),
        Some(&anchor3),
        &[],
    );
    assert_exit(&truncated, 2, "TRUNCATED");

    // ROLLBACK: anchor seq 3, log + head boot hiện tại seq 2.
    let rollback = run_case(
        "rollback",
        &chain.prefix(2),
        &chain.head_line(&TAG_B, 2),
        Some(&anchor3),
        &[],
    );
    assert_exit(&rollback, 2, "ROLLBACK");

    // UNANCHORED_TAIL: head/anchor seq 2, log có thêm bản ghi 3.
    let unanchored = run_case(
        "unanchored",
        &chain.bytes,
        &chain.head_line(&TAG_A, 2),
        Some(&anchor2),
        &[],
    );
    assert_exit(&unanchored, 3, "UNANCHORED_TAIL");
    assert!(json_bool(&unanchored.stdout, "unanchored_tail"));

    // TORN: đuôi cụt sau bản ghi 2 (head/anchor seq 2 khớp phần hợp lệ).
    let mut torn = chain.prefix(2);
    torn.extend_from_slice(b"VFAU\x01\x00\x10\x00");
    let torn_out = run_case(
        "torn",
        &torn,
        &chain.head_line(&TAG_A, 2),
        Some(&anchor2),
        &[],
    );
    assert_exit(&torn_out, 3, "TORN");
    assert!(json_bool(&torn_out.stdout, "torn_tail"));

    // NO_ANCHOR: log/head khớp nhưng chưa có anchor và không --init-anchor.
    let no_anchor = run_case(
        "no-anchor",
        &chain.prefix(1),
        &chain.head_line(&TAG_A, 1),
        None,
        &[],
    );
    assert_exit(&no_anchor, 3, "NO_ANCHOR");
    assert!(json_bool(&no_anchor.stdout, "tag_seen"));

    // LEGACY: bản ghi legacy không chain.
    let mut legacy = Vec::new();
    encode_legacy(1, "legacy", &mut legacy);
    let legacy_anchor = run_case(
        "legacy",
        &legacy,
        &marker_line(&TAG_A, 1, &GENESIS_HASH, legacy.len() as u64),
        None,
        &[],
    );
    assert_exit(&legacy_anchor, 3, "LEGACY");
    assert!(json_bool(&legacy_anchor.stdout, "legacy"));

    // --strict mặc định: không cho OK khi chưa anchor.
    let strict_no_anchor = run_case(
        "strict-no-anchor",
        &chain.prefix(1),
        &chain.head_line(&TAG_A, 1),
        None,
        &["--strict"],
    );
    assert_exit(&strict_no_anchor, 3, "NO_ANCHOR");
    // --strict trên fixture OK giữ OK.
    let strict_ok = run_case(
        "strict-ok",
        &chain.bytes,
        &chain.head_line(&TAG_A, 3),
        Some(&anchor3),
        &["--strict"],
    );
    assert_exit(&strict_ok, 0, "OK");
}

#[test]
fn aud28_marker_cu_van_khop_va_head_moi_khong_lam_vo() {
    let dir = TmpDir::new("aud28");
    let chain = build_chain(1, "aud28");
    // Serial trộn marker cũ (nguyên văn regex audit-persist) + marker head mới.
    let serial = format!(
        "# [UIGW] audit-recover records=0 torn=0 corrupt=0\n{}\
         # [UIGW] audit-durable seq=1 ok=1\n\
         # [UIGW] audit seq=1 actor=local op=action decision=allow reason=- ticket=-\n",
        chain.head_line(&TAG_A, 1)
    );
    write_file(&dir.path, "audit.log", &chain.bytes);
    write_file(&dir.path, "serial.log", serial.as_bytes());
    let out = run_verify(
        &dir.path,
        &[
            "--log",
            "audit.log",
            "--serial",
            "serial.log",
            "--anchor",
            "anchor.txt",
            "--init-anchor",
        ],
    );
    assert_exit(&out, 0, "OK");
    // Marker cũ vẫn khớp nguyên văn (không bị head cắt dòng/đổi định dạng).
    assert!(serial.contains("# [UIGW] audit-recover records=0 torn=0 corrupt=0\n"));
    assert!(serial.contains("# [UIGW] audit-durable seq=1 ok=1\n"));
    assert!(serial
        .contains("# [UIGW] audit seq=1 actor=local op=action decision=allow reason=- ticket=-\n"));
    // Marker head vẫn đúng regex riêng, và extractor bỏ qua marker cũ.
    let head_line = chain.head_line(&TAG_A, 1);
    assert!(head_line.starts_with("# [UIGW] audit-head v=1 tag="));
    assert_eq!(json_u64(&out.stdout, "records"), 1);
}
