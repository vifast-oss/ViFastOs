// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-866b`** — test đỏ-trước cho head ngoài/checkpoint (AUD-10, AUD-17, AUD-18):
//! - định dạng marker `# [UIGW] audit-head v=1 tag=<64 hex> seq=<u64> hash=<64 hex> len=<u64>`
//!   (ghi/parse, trần ≤ 224 B, trường hợp rỗng `seq=0 hash=GENESIS_HASH len=0`),
//! - extractor serial **pin tag boot đầu tiên**, bỏ marker khác tag (AUD-18),
//! - `Recovery.valid_end` (cuối bản ghi hợp lệ cuối) cho head torn-tail,
//! - legacy record (không bit chain) vẫn đọc được, không nối chuỗi; verifier báo `legacy` (AUD-10),
//! - hash chuỗi dùng chung engine crypto KT-865 (`crypto::Sha256`, cùng `vifast-audit-chain-v1`).

use vifast_gateway_core::audit_head::{
    extract_head, parse_head_line, write_head_marker, AuditHead, HeadMarker, HEAD_MARKER_MAX,
};
use vifast_gateway_core::audit_store::{
    crc32, decode_audit, encode_audit_chained, recover, AuditRead, Recovery, FLAG_HASH_CHAIN,
    GENESIS_HASH, HEADER_LEN, MAX_RECORD,
};
use vifast_gateway_core::crypto::Sha256;
use vifast_gateway_core::{AuditEntry, AuditOutcome};
use vifast_ui_proto::Actor;

const CHAIN_DOMAIN: &[u8] = b"vifast-audit-chain-v1";

struct SliceReader<'a> {
    data: &'a [u8],
}

impl AuditRead for SliceReader<'_> {
    fn read_at(&mut self, off: u64, buf: &mut [u8]) -> Result<usize, ()> {
        let off = off as usize;
        if off >= self.data.len() {
            return Ok(0);
        }
        let n = buf.len().min(self.data.len() - off);
        buf[..n].copy_from_slice(&self.data[off..off + n]);
        Ok(n)
    }
}

fn recover_bytes(bytes: &[u8]) -> Recovery {
    let mut reader = SliceReader { data: bytes };
    recover(&mut reader, bytes.len() as u64)
}

fn entry(seq: u64, summary: &str) -> AuditEntry {
    AuditEntry {
        seq,
        tick: 7,
        client: 1,
        actor: Actor::Local,
        action_id: seq,
        node: None,
        summary: String::from(summary),
        outcome: AuditOutcome::Allowed,
    }
}

fn encode_chained(seq: u64, e: &AuditEntry, prev: &[u8; 32]) -> (Vec<u8>, [u8; 32]) {
    let mut buf = [0u8; MAX_RECORD];
    let (n, hash) = encode_audit_chained(seq, e, prev, &mut buf).expect("encode chained");
    (buf[..n].to_vec(), hash)
}

/// Bản ghi **legacy** (KT-742, chưa có bit chain): lấy khung chained, bỏ 32 B hash cuối payload,
/// xoá bit 1 của `flags`, sửa `len` và tính lại CRC — đúng định dạng bản ghi cũ đọc được.
fn encode_legacy(seq: u64, e: &AuditEntry, out: &mut Vec<u8>) {
    let (frame, _) = encode_chained(seq, e, &GENESIS_HASH);
    let plen = usize::from(u16::from_le_bytes([frame[6], frame[7]]));
    assert!(plen > 32);
    let fields_len = plen - 32;
    let mut legacy = frame[..HEADER_LEN + fields_len].to_vec();
    legacy[5] &= !FLAG_HASH_CHAIN;
    legacy[6..8].copy_from_slice(&(fields_len as u16).to_le_bytes());
    let crc = crc32(&legacy);
    legacy.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&legacy);
}

#[test]
fn head_marker_roundtrip_dung_dinh_dang_va_parse_lai() {
    let tag = [0xA5u8; 32];
    let head = AuditHead {
        seq: 7,
        hash: [0x5Au8; 32],
        len: 1234,
    };
    let mut out = [0u8; 256];
    let n = write_head_marker(&tag, &head, &mut out).expect("ghi marker");
    let line = core::str::from_utf8(&out[..n]).expect("marker là UTF-8");
    assert_eq!(
        line,
        format!(
            "# [UIGW] audit-head v=1 tag={} seq=7 hash={} len=1234\n",
            "a5".repeat(32),
            "5a".repeat(32)
        ),
        "định dạng marker phải đúng đặc tả §4.4"
    );
    assert!(n <= HEAD_MARKER_MAX);
    let parsed = parse_head_line(line.as_bytes()).expect("parse marker có newline");
    assert_eq!(parsed, HeadMarker { tag, head });
    let parsed2 =
        parse_head_line(line.trim_end_matches('\n').as_bytes()).expect("parse không newline");
    assert_eq!(parsed2, HeadMarker { tag, head });
}

#[test]
fn head_rong_la_seq0_genesis_len0() {
    let tag = [0x11u8; 32];
    let head = AuditHead::EMPTY;
    assert_eq!(head.seq, 0);
    assert_eq!(head.hash, GENESIS_HASH);
    assert_eq!(head.len, 0);
    let mut out = [0u8; 256];
    let n = write_head_marker(&tag, &head, &mut out).expect("ghi marker rỗng");
    let line = core::str::from_utf8(&out[..n]).unwrap();
    assert!(line.contains("tag=1111111111111111111111111111111111111111111111111111111111111111 "));
    assert!(line.contains(" seq=0 "));
    assert!(line.contains(&format!(" hash={} ", "00".repeat(32))));
    assert!(line.ends_with(" len=0\n"));
    assert_eq!(
        parse_head_line(line.as_bytes()).unwrap().head,
        AuditHead::EMPTY
    );
}

#[test]
fn head_marker_cuc_dai_van_du_224_b() {
    let tag = [0xFFu8; 32];
    let head = AuditHead {
        seq: u64::MAX,
        hash: [0xEEu8; 32],
        len: u64::MAX,
    };
    let mut out = [0u8; 256];
    let n = write_head_marker(&tag, &head, &mut out).expect("ghi marker cực đại");
    assert_eq!(n, HEAD_MARKER_MAX);
    assert!(n <= 224, "marker phải vừa Line 224 B của termsrv: {n}");
    assert_eq!(parse_head_line(&out[..n]).unwrap().head, head);
}

#[test]
fn parse_head_tu_choi_sai_dinh_dang() {
    let good = "# [UIGW] audit-head v=1 tag=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa seq=1 hash=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb len=2";
    assert!(parse_head_line(good.as_bytes()).is_some());
    let bad = [
        // prefix/version sai
        "# [UIGW] audit-head v=2 tag=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa seq=1 hash=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb len=2",
        // tag ngắn
        "# [UIGW] audit-head v=1 tag=aaaa seq=1 hash=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb len=2",
        // hex sai
        "# [UIGW] audit-head v=1 tag=zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz seq=1 hash=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb len=2",
        // thiếu hash
        "# [UIGW] audit-head v=1 tag=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa seq=1 len=2",
        // seq không phải số
        "# [UIGW] audit-head v=1 tag=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa seq=x hash=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb len=2",
        // thừa field
        "# [UIGW] audit-head v=1 tag=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa seq=1 hash=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb len=2 extra=1",
        // có khoảng trắng cuối
        "# [UIGW] audit-head v=1 tag=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa seq=1 hash=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb len=2 ",
        // marker không phải audit-head
        "# [UIGW] audit-durable seq=1 ok=1",
    ];
    for case in bad {
        assert!(
            parse_head_line(case.as_bytes()).is_none(),
            "phải từ chối: {case}"
        );
    }
}

fn marker_line(tag: &[u8; 32], seq: u64, hash: &[u8; 32], len: u64) -> Vec<u8> {
    let mut out = [0u8; 256];
    let head = AuditHead {
        seq,
        hash: *hash,
        len,
    };
    let n = write_head_marker(tag, &head, &mut out).expect("marker");
    out[..n].to_vec()
}

#[test]
fn extractor_pin_tag_dau_tien_va_bo_marker_gia_khac_tag() {
    let tag_a = [0x11u8; 32];
    let tag_b = [0x22u8; 32];
    let h1 = [0x01u8; 32];
    let h2 = [0x02u8; 32];
    let mut serial = Vec::new();
    serial.extend_from_slice(&marker_line(&tag_a, 0, &GENESIS_HASH, 0));
    serial.extend_from_slice(b"# [UIGW] audit-durable seq=1 ok=1\n");
    serial.extend_from_slice(&marker_line(&tag_a, 1, &h1, 100));
    // Kẻ tấn công in marker giả qua terminal/serial với tag khác (AUD-18).
    serial.extend_from_slice(&marker_line(&tag_b, 9, &[0x09u8; 32], 9000));
    serial.extend_from_slice(&marker_line(&tag_a, 2, &h2, 200));
    serial.extend_from_slice(&marker_line(&tag_b, 99, &[0x99u8; 32], 99999));
    let got = extract_head(&serial).expect("phải có head");
    assert_eq!(got.tag, tag_a, "phải giữ tag boot đầu tiên");
    assert_eq!(got.head.seq, 2);
    assert_eq!(got.head.hash, h2);
    assert_eq!(got.head.len, 200);
}

#[test]
fn extractor_pin_marker_dau_tien_va_khong_co_thi_none() {
    let tag = [0x33u8; 32];
    let mut serial = Vec::new();
    serial.extend_from_slice(&marker_line(&tag, 0, &GENESIS_HASH, 0));
    // Head cao nhất cùng tag (thứ tự dòng không đảm bảo seq tăng).
    serial.extend_from_slice(&marker_line(&tag, 5, &[0x05u8; 32], 500));
    serial.extend_from_slice(&marker_line(&tag, 3, &[0x03u8; 32], 300));
    let got = extract_head(&serial).unwrap();
    assert_eq!(got.head.seq, 5);
    assert_eq!(got.head.hash, [0x05u8; 32]);
    assert_eq!(
        extract_head(b"# rng: nodev\n# [UIGW] ready heap=1/2\n"),
        None
    );
}

#[test]
fn recover_bao_valid_end_cho_head_va_torn_tail() {
    let (r1, h1) = encode_chained(1, &entry(1, "one"), &GENESIS_HASH);
    let (r2, h2) = encode_chained(2, &entry(2, "two"), &h1);
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&r1);
    bytes.extend_from_slice(&r2);
    let rec = recover_bytes(&bytes);
    assert_eq!(rec.valid_records, 2);
    assert_eq!(rec.last_seq, 2);
    assert_eq!(rec.corrupt, 0);
    assert!(!rec.torn_tail);
    assert_eq!(rec.tail_hash, h2);
    assert_eq!(rec.valid_end, bytes.len() as u64);

    // Đuôi cụt (nửa header bản ghi kế): valid_end vẫn là cuối bản ghi 2.
    let mut torn = bytes.clone();
    torn.extend_from_slice(b"VFAU\x01\x00\x10\x00\x03\x00\x00\x00\x00");
    let rec2 = recover_bytes(&torn);
    assert_eq!(rec2.valid_records, 2);
    assert_eq!(rec2.corrupt, 0);
    assert!(rec2.torn_tail);
    assert_eq!(rec2.valid_end, bytes.len() as u64);
    assert!(rec2.valid_end < torn.len() as u64);
}

#[test]
fn legacy_van_doc_duoc_va_khong_lam_doi_tail_hash() {
    let mut bytes = Vec::new();
    encode_legacy(1, &entry(1, "legacy"), &mut bytes);
    let legacy_len = bytes.len();
    // Bản ghi chained kế nối từ GENESIS (legacy không cập nhật tail_hash).
    let (r2, h2) = encode_chained(2, &entry(2, "chained"), &GENESIS_HASH);
    bytes.extend_from_slice(&r2);

    let rec = recover_bytes(&bytes);
    assert_eq!(rec.valid_records, 2);
    assert_eq!(rec.last_seq, 2);
    assert_eq!(rec.corrupt, 0, "legacy không bị coi là corrupt");
    assert!(!rec.torn_tail);
    assert_eq!(rec.tail_hash, h2);
    assert_eq!(rec.valid_end, bytes.len() as u64);

    let (seq, decoded) = decode_audit(&bytes[..legacy_len]).expect("legacy decode");
    assert_eq!(seq, 1);
    assert_eq!(decoded.summary, "legacy");
    assert_eq!(bytes[5] & FLAG_HASH_CHAIN, 0);
}

#[test]
fn chain_hash_dung_crypto_sha256_va_genesis() {
    let (r1, h1) = encode_chained(1, &entry(1, "one"), &GENESIS_HASH);
    let header: [u8; HEADER_LEN] = r1[..HEADER_LEN].try_into().unwrap();
    let plen = usize::from(u16::from_le_bytes([r1[6], r1[7]]));
    let fields = &r1[HEADER_LEN..HEADER_LEN + plen - 32];
    let mut hasher = Sha256::new();
    hasher.update(CHAIN_DOMAIN);
    hasher.update(&GENESIS_HASH);
    hasher.update(&header);
    hasher.update(fields);
    assert_eq!(
        hasher.finish(),
        h1,
        "hash chuỗi phải là SHA-256 domain||prev||header||fields (engine crypto KT-865)"
    );
    assert_ne!(h1, GENESIS_HASH);
}
