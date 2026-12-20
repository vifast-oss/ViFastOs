// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-742 B1** — test codec audit bền [`vifast_gateway_core::audit_store`]: vector CRC chuẩn,
//! round-trip mọi `AuditOutcome`/`Actor`/`node`, cắt `summary` + `flags`, torn-write + resync,
//! tamper, file rỗng/toàn rác, `file_len` rất lớn và buffer encode quá nhỏ.

use vifast_gateway_core::audit_store::{
    crc32, decode_audit, encode_audit, encode_audit_chained, recover, AuditRead, EncodeError,
    Recovery, FLAG_HASH_CHAIN, FLAG_SUMMARY_TRUNCATED, GENESIS_HASH, HEADER_LEN, MAX_RECORD,
    MAX_SUMMARY_BYTES,
};
use vifast_gateway_core::{AuditEntry, AuditOutcome};
use vifast_ui_proto::Actor;

/// File trong bộ nhớ hiện thực [`AuditRead`] như `read_at` của `fssrv` (copy theo offset).
struct MemFile {
    bytes: Vec<u8>,
}

impl MemFile {
    fn new(bytes: Vec<u8>) -> Self {
        Self { bytes }
    }
}

impl AuditRead for MemFile {
    fn read_at(&mut self, off: u64, buf: &mut [u8]) -> Result<usize, ()> {
        let start = match usize::try_from(off) {
            Ok(v) => v,
            Err(_) => return Ok(0),
        };
        let Some(tail) = self.bytes.get(start..) else {
            return Ok(0);
        };
        let n = tail.len().min(buf.len());
        buf[..n].copy_from_slice(&tail[..n]);
        Ok(n)
    }
}

fn recover_bytes(bytes: &[u8]) -> Recovery {
    recover_with_len(bytes, bytes.len() as u64)
}

fn recover_with_len(bytes: &[u8], file_len: u64) -> Recovery {
    let mut file = MemFile::new(bytes.to_vec());
    recover(&mut file, file_len)
}

fn entry(seq: u64, actor: Actor, outcome: AuditOutcome) -> AuditEntry {
    AuditEntry {
        seq,
        tick: 0x1234_5678_9ABC_DEF0,
        client: 7,
        actor,
        action_id: 0x00FF_00FF_00FF_00FF,
        node: Some(42),
        summary: String::from("local open hello.txt"),
        outcome,
    }
}

fn encode_vec(seq: u64, entry: &AuditEntry) -> Vec<u8> {
    encode_vec_after(seq, entry, &GENESIS_HASH).0
}

fn encode_vec_after(seq: u64, entry: &AuditEntry, prev: &[u8; 32]) -> (Vec<u8>, [u8; 32]) {
    let mut buf = [0u8; MAX_RECORD];
    let (n, hash) =
        encode_audit_chained(seq, entry, prev, &mut buf).expect("encode phải thành công");
    assert!(n <= MAX_RECORD, "bản ghi {n} B vượt MAX_RECORD");
    (buf[..n].to_vec(), hash)
}

/// Toàn bộ `AuditOutcome` với mã `Rejected` đã biết (giá trị mong đợi sau decode).
fn all_known_outcomes() -> Vec<AuditOutcome> {
    vec![
        AuditOutcome::Allowed,
        AuditOutcome::LeaseGranted,
        AuditOutcome::PendingConfirm(1),
        AuditOutcome::PendingConfirm(u64::MAX),
        AuditOutcome::Confirmed(2),
        AuditOutcome::ConfirmDenied(3),
        AuditOutcome::Rejected("not_attached"),
        AuditOutcome::Rejected("unknown_node"),
        AuditOutcome::Rejected("rate_limited"),
        AuditOutcome::Rejected("no_write_lease"),
        AuditOutcome::Rejected("version_mismatch"),
        AuditOutcome::Rejected("unknown_action"),
        AuditOutcome::Rejected("forbidden"),
        AuditOutcome::Rejected("lease_busy"),
        AuditOutcome::Rejected("confirm_non_local"),
        AuditOutcome::Rejected("app_err"),
        AuditOutcome::Rejected("unknown"),
    ]
}

#[test]
fn crc32_vector_chuan() {
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    assert_eq!(crc32(b""), 0);
}

#[test]
fn bo_cuc_khung_va_crc_phu_header_payload() {
    let e = entry(0x1122_3344, Actor::Remote(9), AuditOutcome::Allowed);
    let seq = 0x0102_0304_0506_0708u64;
    let bytes = encode_vec(seq, &e);
    assert!(bytes.len() <= MAX_RECORD);
    assert_eq!(&bytes[..4], &b"VFAU"[..]);
    assert_eq!(bytes[4], 1, "ver = 1");
    assert_eq!(bytes[5], FLAG_HASH_CHAIN, "summary ngắn + hash-chain");
    let payload_len = usize::from(u16::from_le_bytes([bytes[6], bytes[7]]));
    assert_eq!(bytes.len(), HEADER_LEN + payload_len + 4);
    assert_eq!(&bytes[8..16], &seq.to_le_bytes());
    let stored = u32::from_le_bytes(bytes[bytes.len() - 4..].try_into().expect("4 byte CRC"));
    assert_eq!(
        stored,
        crc32(&bytes[..bytes.len() - 4]),
        "CRC phủ toàn bộ 16 B header + payload"
    );
}

#[test]
fn round_trip_du_actor_outcome_node_va_truong() {
    for actor in [Actor::Local, Actor::Remote(2), Actor::Agent(7)] {
        for node in [None, Some(0), Some(7), Some(u32::MAX)] {
            for outcome in all_known_outcomes() {
                let mut expected = entry(0x0102_0304_0506_0708, actor, outcome);
                expected.tick = 0xFFFF_FFFF_FFFF_FFFE;
                expected.client = u32::MAX;
                expected.action_id = u64::MAX;
                expected.node = node;
                expected.summary = String::from("mở tệp hello.txt");

                let seq = 0xA5A5_5A5A_1234_5678u64;
                let bytes = encode_vec(seq, &expected);
                let (got_seq, got) = decode_audit(&bytes).expect("decode phải thành công");
                assert_eq!(got_seq, seq, "record_seq bền phải tách khỏi entry.seq");
                assert_ne!(
                    got_seq, got.seq,
                    "test phải phân biệt record_seq với gateway_seq"
                );
                assert_eq!(got, expected, "actor={actor:?} node={node:?}");
            }
        }
    }

    // Mã Rejected lạ ⇒ encode "unknown", không đoán mã gần đúng.
    let weird = entry(
        1,
        Actor::Local,
        AuditOutcome::Rejected("ma_la_khong_co_trong_bang"),
    );
    let (_, got) = decode_audit(&encode_vec(1, &weird)).expect("decode");
    assert_eq!(got.outcome, AuditOutcome::Rejected("unknown"));
}

#[test]
fn summary_dai_bi_cat_theo_bien_utf8_va_bat_flag() {
    // 301 byte ASCII ⇒ cắt còn đúng 300 byte, bật bit 0 của flags.
    let mut e = entry(1, Actor::Local, AuditOutcome::Allowed);
    e.summary = "a".repeat(MAX_SUMMARY_BYTES + 1);
    let bytes = encode_vec(5, &e);
    assert_eq!(bytes[5] & FLAG_SUMMARY_TRUNCATED, FLAG_SUMMARY_TRUNCATED);
    let (seq, got) = decode_audit(&bytes).expect("decode");
    assert_eq!(seq, 5);
    assert_eq!(got.summary.len(), MAX_SUMMARY_BYTES);
    assert_eq!(got.summary, "a".repeat(MAX_SUMMARY_BYTES));

    // Đúng 300 byte ⇒ không cắt, flag tắt.
    let mut e = entry(1, Actor::Local, AuditOutcome::Allowed);
    e.summary = "b".repeat(MAX_SUMMARY_BYTES);
    let bytes = encode_vec(6, &e);
    assert_eq!(bytes[5] & FLAG_SUMMARY_TRUNCATED, 0);
    let (_, got) = decode_audit(&bytes).expect("decode");
    assert_eq!(got.summary, e.summary);

    // UTF-8 nhiều byte: cắt tại biên ký tự (298 = 'a' + 99 '€'), không sinh UTF-8 hỏng.
    let mut e = entry(1, Actor::Local, AuditOutcome::Allowed);
    e.summary = format!("a{}", "€".repeat(150));
    let bytes = encode_vec(7, &e);
    assert_eq!(bytes[5] & FLAG_SUMMARY_TRUNCATED, FLAG_SUMMARY_TRUNCATED);
    assert!(bytes.len() <= MAX_RECORD);
    let (_, got) = decode_audit(&bytes).expect("payload UTF-8 phải giải mã được");
    assert_eq!(got.summary.len(), 298);
    assert_eq!(got.summary, format!("a{}", "€".repeat(99)));
}

#[test]
fn torn_tail_va_append_seq_tai_eof_duoc_quet_lai() {
    let (r1, h1) = encode_vec_after(
        1,
        &entry(1, Actor::Local, AuditOutcome::Allowed),
        &GENESIS_HASH,
    );
    let (r2, h2) = encode_vec_after(
        2,
        &entry(2, Actor::Agent(7), AuditOutcome::LeaseGranted),
        &h1,
    );
    let e3 = entry(3, Actor::Local, AuditOutcome::LeaseGranted);
    let (r3, _h3) = encode_vec_after(3, &e3, &h2);

    let mut bytes = Vec::new();
    bytes.extend_from_slice(&r1);
    bytes.extend_from_slice(&r2);
    let torn = r3.len() / 2;
    bytes.extend_from_slice(&r3[..torn]);

    let rec = recover_bytes(&bytes);
    assert_eq!(rec.file_len, bytes.len() as u64);
    assert_eq!(rec.valid_records, 2);
    assert_eq!(rec.last_seq, 2);
    assert_eq!(rec.next_seq, 3);
    assert!(rec.torn_tail, "đuôi cụt phải bật torn_tail");
    assert_eq!(rec.corrupt, 0, "thiếu byte (đuôi cụt) không tính corrupt");

    // Append seq bền kế tiếp tại EOF (sau đuôi cụt) — writer không truncate mà ghi tại stat_size.
    let append_off = rec.file_len;
    assert_eq!(append_off, bytes.len() as u64);
    bytes.extend_from_slice(&r3);
    assert_eq!(bytes.len() as u64, append_off + r3.len() as u64);

    let rec2 = recover_bytes(&bytes);
    assert_eq!(rec2.valid_records, 3);
    assert_eq!(rec2.last_seq, 3);
    assert_eq!(rec2.next_seq, 4);
    assert!(!rec2.torn_tail);
    assert_eq!(
        rec2.corrupt, 1,
        "đuôi cụt nửa khung nằm trước bản ghi mới là một ứng viên CRC sai"
    );

    // Quét trực tiếp thấy đúng seq 1,2,3 tại các offset đã biết.
    let (s1, _) = decode_audit(&bytes[..r1.len()]).expect("record 1");
    let (s2, _) = decode_audit(&bytes[r1.len()..r1.len() + r2.len()]).expect("record 2");
    let off3 = r1.len() + r2.len() + torn;
    let (s3, _) = decode_audit(&bytes[off3..]).expect("record 3");
    assert_eq!((s1, s2, s3), (1, 2, 3));
}

#[test]
fn rac_giua_hai_ban_ghi_duoc_resync() {
    let (r1, h1) = encode_vec_after(
        1,
        &entry(1, Actor::Local, AuditOutcome::Allowed),
        &GENESIS_HASH,
    );
    let (r2, _h2) = encode_vec_after(
        2,
        &entry(2, Actor::Agent(7), AuditOutcome::LeaseGranted),
        &h1,
    );

    // Rác thường (không chứa magic) giữa 2 bản ghi.
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&r1);
    bytes.extend_from_slice(b"rac khong phai ban ghi");
    bytes.extend_from_slice(&r2);
    let rec = recover_bytes(&bytes);
    assert_eq!((rec.valid_records, rec.last_seq, rec.next_seq), (2, 2, 3));
    assert!(!rec.torn_tail);
    assert_eq!(rec.corrupt, 0);

    // Rác có magic giả "VFAU" + ver 1 + len vượt trần rồi tới bản ghi lành.
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&r1);
    bytes.extend_from_slice(b"VFAU\x01\x00\xff\xff");
    bytes.extend_from_slice(b"junk");
    bytes.extend_from_slice(&r2);
    let rec = recover_bytes(&bytes);
    assert_eq!((rec.valid_records, rec.last_seq, rec.next_seq), (2, 2, 3));
    assert!(!rec.torn_tail);
    assert_eq!(
        rec.corrupt, 0,
        "len vượt trần bị bỏ qua, không tính CRC sai"
    );

    // Bản ghi thật bị hỏng CRC nằm giữa 2 bản ghi lành: bị loại + đếm corrupt, resync qua nó.
    let mut bad = encode_vec(9, &entry(9, Actor::Agent(1), AuditOutcome::Allowed));
    bad[HEADER_LEN + 2] ^= 0xFF; // trong payload
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&r1);
    bytes.extend_from_slice(&bad);
    bytes.extend_from_slice(&r2);
    let rec = recover_bytes(&bytes);
    assert_eq!((rec.valid_records, rec.last_seq, rec.next_seq), (2, 2, 3));
    assert!(!rec.torn_tail);
    assert_eq!(rec.corrupt, 1);
}

#[test]
fn tamper_payload_header_crc_len_bi_loai_khong_panic() {
    let base = encode_vec(
        4,
        &entry(11, Actor::Remote(3), AuditOutcome::PendingConfirm(77)),
    );
    let (seq, _) = decode_audit(&base).expect("bản ghi gốc");
    assert_eq!(seq, 4);

    let mut cases: Vec<(&str, Vec<u8>, u32)> = Vec::new();

    // Sửa 1 byte payload.
    let mut v = base.clone();
    v[HEADER_LEN + 1] ^= 0x01;
    cases.push(("payload", v, 1));

    // Sửa record_seq trong header (CRC phủ header nên phải bị loại).
    let mut v = base.clone();
    v[8] ^= 0x01;
    cases.push(("record_seq", v, 1));

    // Sửa CRC.
    let mut v = base.clone();
    let last = v.len() - 1;
    v[last] ^= 0x80;
    cases.push(("crc", v, 1));

    // Sửa magic.
    let mut v = base.clone();
    v[0] = b'X';
    cases.push(("magic", v, 0));

    // Sửa version.
    let mut v = base.clone();
    v[4] = 2;
    cases.push(("version", v, 0));

    // len = 0xFFFF quá trần.
    let mut v = base.clone();
    v[6..8].copy_from_slice(&0xFFFFu16.to_le_bytes());
    cases.push(("len_quad_tran", v, 0));

    // len vượt trần đúng 1 byte (493 > 492).
    let max_payload = (MAX_RECORD - HEADER_LEN - 4) as u16;
    let mut v = base.clone();
    v[6..8].copy_from_slice(&(max_payload + 1).to_le_bytes());
    cases.push(("len_493", v, 0));

    // flags lạ nhưng CRC tính lại đúng: decode vẫn phải từ chối.
    let mut v = base.clone();
    v[5] = 0x80;
    let covered = v.len() - 4;
    let crc = crc32(&v[..covered]);
    v[covered..].copy_from_slice(&crc.to_le_bytes());
    cases.push(("flags_la_crc_dung", v, 1));

    for (name, bytes, expected_corrupt) in cases {
        assert_eq!(decode_audit(&bytes), None, "decode phải loại case {name}");
        let rec = recover_bytes(&bytes);
        assert_eq!(
            rec.valid_records, 0,
            "recover không được nhận bản ghi {name}"
        );
        assert_eq!(rec.next_seq, 1, "next_seq cho {name}");
        assert!(rec.torn_tail, "torn_tail cho {name}");
        assert_eq!(rec.corrupt, expected_corrupt, "corrupt cho {name}");
    }

    // Cụt byte: decode None; không tính corrupt; không panic.
    for cut in [0usize, 1, 4, HEADER_LEN, base.len() - 4, base.len() - 1] {
        let v = &base[..cut];
        assert_eq!(decode_audit(v), None, "decode cụt {cut}");
        let rec = recover_bytes(v);
        assert_eq!(rec.valid_records, 0);
        assert_eq!(rec.next_seq, 1);
        assert_eq!(rec.corrupt, 0, "cụt byte không tính corrupt ({cut})");
        assert_eq!(rec.torn_tail, cut > 0, "torn_tail cho cụt {cut}");
    }
}

#[test]
fn file_rong_va_toan_rac_cho_next_seq_1() {
    let rec = recover_bytes(b"");
    assert_eq!(
        rec,
        Recovery {
            file_len: 0,
            valid_records: 0,
            last_seq: 0,
            next_seq: 1,
            torn_tail: false,
            corrupt: 0,
            tail_hash: [0u8; 32],
            valid_end: 0,
        }
    );

    // Toàn rác 0xFF.
    let garbage = vec![0xFFu8; 2048];
    let rec = recover_bytes(&garbage);
    assert_eq!(rec.valid_records, 0);
    assert_eq!(rec.last_seq, 0);
    assert_eq!(rec.next_seq, 1);
    assert!(rec.torn_tail);
    assert_eq!(rec.corrupt, 0);

    // Magic nhưng version 0 + toàn 0.
    let mut fake = b"VFAU".to_vec();
    fake.extend_from_slice(&[0x00; 600]);
    let rec = recover_bytes(&fake);
    assert_eq!(rec.valid_records, 0);
    assert_eq!(rec.next_seq, 1);
    assert!(rec.torn_tail);

    // Dữ liệu giả ngẫu nhiên tất định: không panic, bất biến cơ bản giữ.
    let mut state = 0x1234_5678_9ABC_DEF0u64;
    let mut random = Vec::with_capacity(4096);
    for _ in 0..4096 {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        random.push((state >> 33) as u8);
    }
    let rec = recover_bytes(&random);
    assert_eq!(rec.file_len, 4096);
    assert_eq!(rec.next_seq, rec.last_seq.saturating_add(1));
    assert!(rec.corrupt <= 4096);

    // Vài lát cắt của dữ liệu ngẫu nhiên qua decode_audit: không panic.
    for chunk in random.chunks(600) {
        let _ = decode_audit(chunk);
    }
}

#[test]
fn file_len_rat_lon_duoc_xu_ly_an_toan_khong_cap_phat() {
    let (r1, h1) = encode_vec_after(
        1,
        &entry(1, Actor::Local, AuditOutcome::Allowed),
        &GENESIS_HASH,
    );
    let (r2, _h2) = encode_vec_after(2, &entry(2, Actor::Local, AuditOutcome::LeaseGranted), &h1);
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&r1);
    bytes.extend_from_slice(&r2);

    // file_len = u64::MAX nhưng dữ liệu thực ngắn: dừng ở EOF, không cấp phát theo file_len.
    let rec = recover_with_len(&bytes, u64::MAX);
    assert_eq!(rec.file_len, u64::MAX);
    assert_eq!(rec.valid_records, 2);
    assert_eq!(rec.last_seq, 2);
    assert_eq!(rec.next_seq, 3);
    assert!(rec.torn_tail, "last_valid_end < u64::MAX");
    assert_eq!(rec.corrupt, 0);

    let rec = recover_with_len(b"", u64::MAX);
    assert_eq!(rec.valid_records, 0);
    assert_eq!(rec.last_seq, 0);
    assert_eq!(rec.next_seq, 1);
    assert!(rec.torn_tail);
    assert_eq!(rec.corrupt, 0);
}

#[test]
fn encode_buffer_nho_tra_buffer_too_small_khong_ghi_tran() {
    let e = entry(0xABCD, Actor::Agent(5), AuditOutcome::Confirmed(123));
    let mut full = [0u8; MAX_RECORD];
    let n = encode_audit(9, &e, &mut full).expect("encode");
    assert!(n > HEADER_LEN + 4);
    assert!(n <= MAX_RECORD);

    for size in [0usize, 1, HEADER_LEN, n / 2, n - 1] {
        let mut buf = vec![0xA5u8; size];
        let err = encode_audit(9, &e, &mut buf).unwrap_err();
        assert_eq!(err, EncodeError::BufferTooSmall, "size={size}");
        assert!(
            buf.iter().all(|&b| b == 0xA5),
            "buffer size={size} không được bị ghi dù chỉ 1 byte"
        );
    }

    // Vừa đủ: thành công, đúng n byte, byte thừa không bị đụng.
    let mut out = vec![0xA5u8; n + 7];
    assert_eq!(encode_audit(9, &e, &mut out), Ok(n));
    assert_eq!(&out[..n], &full[..n]);
    assert!(out[n..].iter().all(|&b| b == 0xA5));
}

#[test]
fn ban_ghi_voi_moi_truong_cuc_dai_van_duoi_max_record() {
    let mut e = entry(
        u64::MAX,
        Actor::Agent(u32::MAX),
        AuditOutcome::PendingConfirm(u64::MAX),
    );
    e.tick = u64::MAX;
    e.client = u32::MAX;
    e.action_id = u64::MAX;
    e.node = Some(u32::MAX);
    e.summary = "x".repeat(MAX_SUMMARY_BYTES + 100);

    let bytes = encode_vec(u64::MAX, &e);
    assert!(bytes.len() <= MAX_RECORD);
    assert_eq!(bytes[5] & FLAG_SUMMARY_TRUNCATED, FLAG_SUMMARY_TRUNCATED);
    let (seq, got) = decode_audit(&bytes).expect("decode");
    assert_eq!(seq, u64::MAX);
    assert_eq!(got.seq, u64::MAX);
    assert_eq!(got.tick, u64::MAX);
    assert_eq!(got.client, u32::MAX);
    assert_eq!(got.actor, Actor::Agent(u32::MAX));
    assert_eq!(got.action_id, u64::MAX);
    assert_eq!(got.node, Some(u32::MAX));
    assert_eq!(got.outcome, AuditOutcome::PendingConfirm(u64::MAX));
    assert_eq!(got.summary.len(), MAX_SUMMARY_BYTES);
}

#[test]
fn chain_links_across_records_and_reports_tail_hash() {
    let (r1, h1) = encode_vec_after(
        1,
        &entry(1, Actor::Local, AuditOutcome::Allowed),
        &GENESIS_HASH,
    );
    let (r2, h2) = encode_vec_after(
        2,
        &entry(2, Actor::Remote(3), AuditOutcome::LeaseGranted),
        &h1,
    );
    let (r3, h3) = encode_vec_after(
        3,
        &entry(3, Actor::Agent(4), AuditOutcome::Confirmed(9)),
        &h2,
    );
    assert_ne!(h1, GENESIS_HASH);
    assert_ne!(h2, h1);
    assert_ne!(h3, h2);
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&r1);
    bytes.extend_from_slice(&r2);
    bytes.extend_from_slice(&r3);
    let rec = recover_bytes(&bytes);
    assert_eq!(rec.valid_records, 3);
    assert_eq!(rec.next_seq, 4);
    assert_eq!(rec.corrupt, 0);
    assert!(!rec.torn_tail);
    assert_eq!(rec.tail_hash, h3);
}

#[test]
fn chain_detects_middle_payload_tamper_even_with_valid_crc() {
    let (r1, h1) = encode_vec_after(
        1,
        &entry(1, Actor::Local, AuditOutcome::Allowed),
        &GENESIS_HASH,
    );
    let (r2, h2) = encode_vec_after(2, &entry(2, Actor::Local, AuditOutcome::LeaseGranted), &h1);
    let (r3, _h3) = encode_vec_after(3, &entry(3, Actor::Local, AuditOutcome::Confirmed(8)), &h2);
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&r1);
    bytes.extend_from_slice(&r2);
    bytes.extend_from_slice(&r3);
    let off = r1.len();
    bytes[off + HEADER_LEN + 2] ^= 0xFF;
    let plen = usize::from(u16::from_le_bytes([bytes[off + 6], bytes[off + 7]]));
    let crc_off = off + HEADER_LEN + plen;
    let crc = crc32(&bytes[off..crc_off]);
    bytes[crc_off..crc_off + 4].copy_from_slice(&crc.to_le_bytes());
    let rec = recover_bytes(&bytes);
    assert_eq!(rec.valid_records, 1, "chỉ bản ghi đầu còn hợp lệ");
    assert!(rec.corrupt >= 1, "hash sai dù CRC đúng phải bị loại");
    assert!(rec.torn_tail);
    assert_eq!(
        rec.tail_hash, h1,
        "tail_hash không được nhảy sang bản ghi bị sửa"
    );
}

#[test]
fn chain_detects_deleted_middle_record() {
    let (r1, h1) = encode_vec_after(
        1,
        &entry(1, Actor::Local, AuditOutcome::Allowed),
        &GENESIS_HASH,
    );
    let (_r2, h2) = encode_vec_after(2, &entry(2, Actor::Local, AuditOutcome::LeaseGranted), &h1);
    let (r3, _h3) = encode_vec_after(3, &entry(3, Actor::Local, AuditOutcome::Confirmed(8)), &h2);
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&r1);
    bytes.extend_from_slice(&r3);
    let rec = recover_bytes(&bytes);
    assert_eq!(rec.valid_records, 1, "r3 mồ côi vì thiếu prev hash của r2");
    assert!(rec.corrupt >= 1);
    assert!(rec.torn_tail);
    assert_eq!(rec.tail_hash, h1);
}
