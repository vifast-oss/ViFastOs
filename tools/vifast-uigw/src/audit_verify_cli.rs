// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-866b`** — CLI **host-only** `audit-verify`: xác minh `audit.log` VFAU v1 (legacy +
//! hash-chain SHA-256) đối chiếu **serial head** (tag boot pin lần đầu) và **anchor store** bền
//! qua reboot.
//!
//! # Mô hình
//!
//! - `audit.log`: bản ghi VFAU v1 (`/audit.log` trích từ đĩa bằng `vifast-fsutil`).
//! - Serial log/head: marker `# [UIGW] audit-head v=1 tag=<64 hex> seq=<u64> hash=<64 hex>
//!   len=<u64>` do TCB guest phát sau `append` + `sync` (và lúc boot sau `recover`). Extractor
//!   **pin tag của marker hợp lệ đầu tiên**, bỏ marker khác tag (AUD-18), lấy head `seq` cao
//!   nhất cùng tag.
//! - Anchor store (host, theo đĩa/seat — caller chọn đường dẫn): dòng
//!   `VIFAST-AUDIT-ANCHOR v=1 tag=<64 hex> seq=<u64> hash=<64 hex> len=<u64>`; cập nhật **đơn
//!   điệu** (không giảm seq/hash), chỉ sau verify thành công; verify fail **không** ghi đè.
//!
//! # Trạng thái / mã thoát (§4.4)
//!
//! - `0 OK` — log khớp head hiện boot + anchor cũ (nếu có), chuỗi/CRC/record_seq sạch.
//! - `2 TAMPER | TRUNCATED | ROLLBACK` — sửa/xoá/tráo/chen giữa, cắt đuôi/rollback so anchor,
//!   ghi lại chuỗi hợp lệ khác anchor.
//! - `3 NO_ANCHOR | UNANCHORED_TAIL | TORN | LEGACY` — chưa đủ bằng chứng/chưa an toàn:
//!   chưa có anchor baseline (trừ `--init-anchor`), log dài hơn head cuối, đuôi cụt, legacy.
//! - `1` — lỗi dùng/IO (JSON `status=ERROR`, `error=<slug>`).
//!
//! `--strict` = chính sách an toàn mặc định (không OK khi unanchored/legacy/no-anchor);
//! `--allow-unanchored-tail` chỉ nới đúng `UNANCHORED_TAIL` (phần sau head cuối không được
//! nâng anchor); `--init-anchor` cho phép tạo anchor baseline lần đầu sau khi log khớp head;
//! `--no-update-anchor` chỉ đọc. Không in tag/secret ra stdout; JSON chỉ có status/count/cờ.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use vifast_gateway_core::audit_head::{
    extract_head, parse_head_line, write_head_marker, AuditHead, HeadMarker,
};
use vifast_gateway_core::audit_store::{
    decode_audit, recover, AuditRead, CHAIN_DOMAIN, FLAG_HASH_CHAIN, GENESIS_HASH, HEADER_LEN,
};
use vifast_gateway_core::crypto::Sha256;

const USAGE: &str = "dùng: vifast-uigw audit-verify --log <audit.log> [--serial <serial.log> | --head-file <head.txt>] [--anchor <anchor.txt>] [--strict] [--allow-unanchored-tail] [--init-anchor] [--no-update-anchor]\n  Mã thoát: 0 OK; 2 TAMPER/TRUNCATED/ROLLBACK; 3 NO_ANCHOR/UNANCHORED_TAIL/TORN/LEGACY; 1 lỗi dùng/IO.";
const ANCHOR_PREFIX: &str = "VIFAST-AUDIT-ANCHOR v=1 ";

struct Config {
    log: String,
    serial: Option<String>,
    head_file: Option<String>,
    anchor: Option<String>,
    allow_unanchored_tail: bool,
    init_anchor: bool,
    no_update_anchor: bool,
}

struct Report {
    status: &'static str,
    records: u32,
    last_seq: u64,
    anchor_seq: u64,
    torn_tail: bool,
    corrupt: u32,
    unanchored_tail: bool,
    legacy: bool,
    tag_seen: bool,
    head_seq: u64,
    head_len: u64,
    anchor_updated: bool,
    error: Option<&'static str>,
}

impl Default for Report {
    fn default() -> Self {
        Self {
            status: "ERROR",
            records: 0,
            last_seq: 0,
            anchor_seq: 0,
            torn_tail: false,
            corrupt: 0,
            unanchored_tail: false,
            legacy: false,
            tag_seen: false,
            head_seq: 0,
            head_len: 0,
            anchor_updated: false,
            error: None,
        }
    }
}

impl Report {
    fn json(&self) -> String {
        let mut out = format!(
            "{{\"status\":\"{}\",\"records\":{},\"last_seq\":{},\"anchor_seq\":{},\"torn_tail\":{},\"corrupt\":{},\"unanchored_tail\":{},\"legacy\":{},\"tag_seen\":{},\"head_seq\":{},\"head_len\":{},\"anchor_updated\":{}",
            self.status,
            self.records,
            self.last_seq,
            self.anchor_seq,
            self.torn_tail,
            self.corrupt,
            self.unanchored_tail,
            self.legacy,
            self.tag_seen,
            self.head_seq,
            self.head_len,
            self.anchor_updated
        );
        if let Some(error) = self.error {
            out.push_str(&format!(",\"error\":\"{error}\""));
        }
        out.push('}');
        out
    }
}

fn error_exit(error: &'static str) -> ExitCode {
    let report = Report {
        error: Some(error),
        ..Report::default()
    };
    println!("{}", report.json());
    ExitCode::from(1)
}

struct SliceReader<'a> {
    data: &'a [u8],
}

impl AuditRead for SliceReader<'_> {
    fn read_at(&mut self, off: u64, buf: &mut [u8]) -> Result<usize, ()> {
        let Ok(off) = usize::try_from(off) else {
            return Ok(0);
        };
        let Some(tail) = self.data.get(off..) else {
            return Ok(0);
        };
        let n = tail.len().min(buf.len());
        buf[..n].copy_from_slice(&tail[..n]);
        Ok(n)
    }
}

fn chain_hash(prev_hash: &[u8; 32], header: &[u8], fields: &[u8]) -> [u8; 32] {
    // **`KT-866b`** — dùng chung `vifast_gateway_core::crypto::Sha256` (KT-865), không tự viết
    // lại SHA-256; cùng domain/công thức hash-chain KT-847.
    let mut hasher = Sha256::new();
    hasher.update(CHAIN_DOMAIN);
    hasher.update(prev_hash);
    hasher.update(header);
    hasher.update(fields);
    hasher.finish()
}

struct RecordInfo {
    seq: u64,
    end: u64,
    /// Hash chuỗi **sau** bản ghi (với legacy: giữ nguyên hash chuỗi trước đó — đúng như
    /// `Recovery.tail_hash`/head phát lúc boot).
    chain_hash: [u8; 32],
    legacy: bool,
}

struct LogScan {
    valid_records: u32,
    last_seq: u64,
    valid_end: u64,
    torn_tail: bool,
    corrupt: u32,
    legacy: bool,
    tamper: bool,
    records: Vec<RecordInfo>,
}

fn scan_log(bytes: &[u8]) -> LogScan {
    let mut reader = SliceReader { data: bytes };
    let rec = recover(&mut reader, bytes.len() as u64);
    let mut out = LogScan {
        valid_records: rec.valid_records,
        last_seq: rec.last_seq,
        valid_end: rec.valid_end,
        torn_tail: rec.torn_tail,
        corrupt: rec.corrupt,
        legacy: false,
        tamper: rec.corrupt > 0,
        records: Vec::new(),
    };
    // Đi tuần tự từ offset 0 tới `valid_end`: kiểm chain + record_seq liên tục từ 1.
    let mut pos = 0usize;
    let mut prev = GENESIS_HASH;
    let mut expected_seq = 1u64;
    let limit = rec.valid_end as usize;
    while pos + HEADER_LEN + 4 <= limit {
        let Some(frame_head) = bytes.get(pos..pos + 16) else {
            out.tamper = true;
            break;
        };
        if &frame_head[..4] != b"VFAU" || frame_head[4] != 1 {
            out.tamper = true;
            break;
        }
        let flags = frame_head[5];
        let plen = usize::from(u16::from_le_bytes([frame_head[6], frame_head[7]]));
        let total = HEADER_LEN + plen + 4;
        let Some(frame) = bytes.get(pos..pos + total) else {
            out.tamper = true;
            break;
        };
        let Some((seq, _entry)) = decode_audit(frame) else {
            out.tamper = true;
            break;
        };
        let chained = flags & FLAG_HASH_CHAIN != 0;
        let chain_hash_after = if chained {
            if plen < 32 {
                out.tamper = true;
                break;
            }
            let fields = match frame.get(HEADER_LEN..HEADER_LEN + plen - 32) {
                Some(fields) => fields,
                None => {
                    out.tamper = true;
                    break;
                }
            };
            let stored_bytes = match frame.get(HEADER_LEN + plen - 32..HEADER_LEN + plen) {
                Some(stored) => stored,
                None => {
                    out.tamper = true;
                    break;
                }
            };
            let mut stored = [0u8; 32];
            stored.copy_from_slice(stored_bytes);
            let header = match frame.get(..HEADER_LEN) {
                Some(header) => header,
                None => {
                    out.tamper = true;
                    break;
                }
            };
            if chain_hash(&prev, header, fields) != stored {
                out.tamper = true;
            }
            prev = stored;
            stored
        } else {
            out.legacy = true;
            prev
        };
        if seq != expected_seq {
            out.tamper = true;
        }
        expected_seq = expected_seq.saturating_add(1);
        out.records.push(RecordInfo {
            seq,
            end: (pos + total) as u64,
            chain_hash: chain_hash_after,
            legacy: !chained,
        });
        pos += total;
    }
    if pos as u64 != rec.valid_end && !out.tamper {
        out.tamper = true;
    }
    if out.records.iter().any(|r| r.legacy) {
        out.legacy = true;
    }
    out
}

fn anchor_text(tag: &[u8; 32], head: &AuditHead) -> Option<String> {
    let mut buf = [0u8; 256];
    let n = write_head_marker(tag, head, &mut buf)?;
    let marker = core::str::from_utf8(&buf[..n]).ok()?;
    let marker = marker.trim_end_matches('\n');
    let fields = marker.strip_prefix("# [UIGW] audit-head v=1 ")?;
    Some(format!("{ANCHOR_PREFIX}{fields}\n"))
}

fn parse_anchor(bytes: &[u8]) -> Result<Option<HeadMarker>, &'static str> {
    let text = core::str::from_utf8(bytes).map_err(|_| "anchor-format")?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("anchor-format");
    }
    let rest = trimmed.strip_prefix(ANCHOR_PREFIX).ok_or("anchor-format")?;
    let marker = format!("# [UIGW] audit-head v=1 {rest}");
    let parsed = parse_head_line(marker.as_bytes()).ok_or("anchor-format")?;
    Ok(Some(parsed))
}

fn write_anchor(path: &Path, tag: &[u8; 32], head: &AuditHead) -> Result<(), &'static str> {
    let line = anchor_text(tag, head).ok_or("anchor-write")?;
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(".tmp");
    let tmp = std::path::PathBuf::from(tmp);
    {
        let mut file = fs::File::create(&tmp).map_err(|_| "anchor-write")?;
        file.write_all(line.as_bytes())
            .map_err(|_| "anchor-write")?;
        file.sync_all().map_err(|_| "anchor-write")?;
    }
    if fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(&tmp);
        return Err("anchor-write");
    }
    Ok(())
}

fn parse_args(args: &[String]) -> Result<Option<Config>, &'static str> {
    let mut log: Option<String> = None;
    let mut serial: Option<String> = None;
    let mut head_file: Option<String> = None;
    let mut anchor: Option<String> = None;
    let mut strict = false;
    let mut allow_unanchored_tail = false;
    let mut init_anchor = false;
    let mut no_update_anchor = false;
    let mut index = 0usize;
    while index < args.len() {
        let arg = args[index].as_str();
        let value = |index: &mut usize| -> Result<String, &'static str> {
            let Some(value) = args.get(*index + 1) else {
                return Err("usage");
            };
            *index += 2;
            Ok(value.clone())
        };
        match arg {
            "--log" => log = Some(value(&mut index)?),
            "--serial" => serial = Some(value(&mut index)?),
            "--head-file" => head_file = Some(value(&mut index)?),
            "--anchor" => anchor = Some(value(&mut index)?),
            "--strict" => {
                strict = true;
                index += 1;
            }
            "--allow-unanchored-tail" => {
                allow_unanchored_tail = true;
                index += 1;
            }
            "--init-anchor" => {
                init_anchor = true;
                index += 1;
            }
            "--no-update-anchor" => {
                no_update_anchor = true;
                index += 1;
            }
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(None);
            }
            _ => return Err("usage"),
        }
    }
    if strict && allow_unanchored_tail {
        return Err("usage");
    }
    let Some(log) = log else {
        return Err("usage");
    };
    if serial.is_some() && head_file.is_some() {
        return Err("usage");
    }
    Ok(Some(Config {
        log,
        serial,
        head_file,
        anchor,
        allow_unanchored_tail,
        init_anchor,
        no_update_anchor,
    }))
}

fn read_optional(path: Option<&str>) -> Result<Option<Vec<u8>>, &'static str> {
    let Some(path) = path else {
        return Ok(None);
    };
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err("io"),
    }
}

pub(crate) fn run(args: &[String]) -> ExitCode {
    let config = match parse_args(args) {
        Ok(Some(config)) => config,
        Ok(None) => return ExitCode::SUCCESS,
        Err(error) => return error_exit(error),
    };
    // 1. Đọc log + serial/head + anchor.
    let log_bytes = match fs::read(&config.log) {
        Ok(bytes) => bytes,
        Err(_) => return error_exit("log-io"),
    };
    let head_bytes = match (&config.serial, &config.head_file) {
        (Some(path), _) => match fs::read(path) {
            Ok(bytes) => Some(bytes),
            Err(_) => return error_exit("serial-io"),
        },
        (_, Some(path)) => match fs::read(path) {
            Ok(bytes) => Some(bytes),
            Err(_) => return error_exit("head-io"),
        },
        _ => None,
    };
    let head = head_bytes.as_deref().and_then(extract_head);
    let anchor_bytes = match read_optional(config.anchor.as_deref()) {
        Ok(bytes) => bytes,
        Err(error) => return error_exit(error),
    };
    let anchor = match anchor_bytes.as_deref().map(parse_anchor) {
        None => None,
        Some(Ok(anchor)) => anchor,
        Some(Err(error)) => return error_exit(error),
    };

    let scan = scan_log(&log_bytes);
    let mut report = Report {
        records: scan.valid_records,
        last_seq: scan.last_seq,
        anchor_seq: anchor.map(|a| a.head.seq).unwrap_or(0),
        torn_tail: scan.torn_tail,
        corrupt: scan.corrupt,
        legacy: scan.legacy,
        tag_seen: head.is_some(),
        head_seq: head.map(|h| h.head.seq).unwrap_or(0),
        head_len: head.map(|h| h.head.len).unwrap_or(0),
        ..Report::default()
    };
    let mut tamper = scan.tamper;
    let mut truncated = false;
    let mut rollback = false;
    let mut unanchored_tail = false;

    // 2. So anchor cũ (nếu có): record (seq, hash) của head cũ phải còn trong log hiện tại.
    if let Some(anchor) = anchor {
        let a = anchor.head;
        if a.seq > 0 {
            match scan.records.iter().find(|r| r.seq == a.seq) {
                Some(record) => {
                    if record.chain_hash != a.hash || record.end != a.len {
                        tamper = true;
                    }
                }
                None => {
                    if scan.last_seq < a.seq {
                        if head.map(|h| h.head.seq).unwrap_or(0) > scan.last_seq {
                            truncated = true;
                        } else {
                            rollback = true;
                        }
                    } else {
                        tamper = true;
                    }
                }
            }
        }
        if let Some(h) = head {
            if h.head.seq < a.seq && !tamper && !truncated && !rollback {
                rollback = true;
            }
        }
    }

    // 3. So head hiện boot (tag pin): record tương ứng phải khớp hash/len; log dài hơn ⇒
    //    UNANCHORED_TAIL; ngắn hơn/không thấy ⇒ TRUNCATED.
    if let Some(head_marker) = head {
        let h = head_marker.head;
        if h.seq == 0 {
            if scan.last_seq != 0 || !scan.records.is_empty() || scan.valid_end != 0 {
                unanchored_tail = true;
            }
            if h.hash != GENESIS_HASH || h.len != 0 {
                tamper = true;
            }
        } else {
            match scan.records.iter().find(|r| r.seq == h.seq) {
                Some(record) => {
                    if record.chain_hash != h.hash || record.end != h.len {
                        tamper = true;
                    }
                    if scan.records.iter().any(|r| r.seq > h.seq) {
                        unanchored_tail = true;
                    }
                }
                None => {
                    if scan.last_seq < h.seq {
                        truncated = true;
                    } else {
                        tamper = true;
                    }
                }
            }
        }
    } else if let Some(anchor) = anchor {
        // Không có head hiện boot: mọi bản ghi vượt anchor là unanchored.
        if scan.records.iter().any(|r| r.seq > anchor.head.seq) {
            unanchored_tail = true;
        }
    }
    report.unanchored_tail = unanchored_tail;

    // 4. Xếp hạng trạng thái theo §4.4.
    let status = if tamper {
        "TAMPER"
    } else if truncated {
        "TRUNCATED"
    } else if rollback {
        "ROLLBACK"
    } else if scan.legacy {
        "LEGACY"
    } else if unanchored_tail && !config.allow_unanchored_tail {
        "UNANCHORED_TAIL"
    } else if scan.torn_tail {
        "TORN"
    } else if head.is_none() || (anchor.is_none() && !config.init_anchor) {
        "NO_ANCHOR"
    } else {
        "OK"
    };
    report.status = status;

    // 5. Cập nhật anchor chỉ sau verify OK; đơn điệu; fail ⇒ không ghi đè.
    if status == "OK" && !config.no_update_anchor {
        if let (Some(anchor_path), Some(head_marker)) = (config.anchor.as_deref(), head) {
            let new_head = head_marker.head;
            let monotonic = match anchor {
                None => true,
                Some(old) => {
                    new_head.seq > old.head.seq
                        || (new_head.seq == old.head.seq
                            && new_head.hash == old.head.hash
                            && new_head.len == old.head.len)
                }
            };
            if monotonic {
                if let Err(error) =
                    write_anchor(Path::new(anchor_path), &head_marker.tag, &new_head)
                {
                    report.status = "ERROR";
                    report.error = Some(error);
                    println!("{}", report.json());
                    return ExitCode::from(1);
                }
                report.anchor_updated = true;
            }
        }
    }

    let code = match status {
        "OK" => 0,
        "TAMPER" | "TRUNCATED" | "ROLLBACK" => 2,
        _ => 3,
    };
    println!("{}", report.json());
    ExitCode::from(code)
}
