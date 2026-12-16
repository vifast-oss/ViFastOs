// SPDX-License-Identifier: MIT OR Apache-2.0
//! Bridge G1 (`KT-739`): kênh byte của QEMU chardev (console guest) ↔ `Gateway` ở host.
//!
//! Một ống hai chiều chở **hai** loại dữ liệu trên cùng dòng byte: text console thường (không chứa
//! `0x00`) và khung `vifast-ui-proto` = `0x00 ++ COBS(payload) ++ 0x00`. Bridge tách theo đúng luật
//! đó: một `0x00` **mở** khung, `0x00` kế tiếp **đóng** khung; byte ngoài khung là text console
//! (chuyển ra `--log` để harness `grep -a` vẫn thấy bằng chứng của guest).
//!
//! Đường lui 0-kernel: `--ps-cmd` bơm `ps\n` vào guest rồi [`parse_ps_text`] đọc bảng
//! `# shell: ps n=N` + `  pid=…` ⇒ [`ps_snapshot`] dựng `Event::Snapshot` để browser thấy danh sách
//! tiến trình **thật** ngay cả khi guest chưa có adapter `user/uigw` (G1-b).

use std::string::String;
use std::vec::Vec;

use vifast_gateway_core::{AppBackend, Delivery, Gateway, Policy};
use vifast_ui_proto::frame;
use vifast_ui_proto::{
    decode_event, Action, Actor, ClientId, Envelope, Event, Node, NodeId, Role, SessionOp, Value,
};

/// Trần text giữ lại giữa hai lần [`Bridge::take_text`] (chống phình khi cấu hình sai).
const MAX_TEXT: usize = 1 << 20;

/// Thống kê một lượt bridge; đủ để làm bằng chứng máy đọc được.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct BridgeStats {
    pub bytes: u64,
    pub text_bytes: u64,
    pub frames_ok: u64,
    pub frames_bad: u64,
    pub events_applied: u64,
}

impl BridgeStats {
    /// Dòng bằng chứng một dòng (khuôn `# bridge: …`, harness `grep -a` được).
    pub fn line(&self) -> String {
        format!(
            "# bridge: bytes={} text={} frames_ok={} frames_bad={} events={}",
            self.bytes, self.text_bytes, self.frames_ok, self.frames_bad, self.events_applied
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Ngoài khung: byte là text console.
    Text,
    /// Trong khung: byte là thân COBS, chờ `0x00` đóng.
    Frame,
}

/// Bộ ghép kênh console ↔ `Gateway`. Không giữ socket: người gọi tự đọc/ghi byte.
pub struct Bridge<B: AppBackend> {
    gw: Gateway<B>,
    mode: Mode,
    frame: Vec<u8>,
    frame_overflow: bool,
    text: Vec<u8>,
    stats: BridgeStats,
}

impl<B: AppBackend> Bridge<B> {
    pub fn new(backend: B, root_label: &str, lease_ttl: u64, policy: Policy) -> Self {
        Self {
            gw: Gateway::new(backend, root_label, lease_ttl, policy),
            mode: Mode::Text,
            frame: Vec::new(),
            frame_overflow: false,
            text: Vec::new(),
            stats: BridgeStats::default(),
        }
    }

    pub fn gateway(&self) -> &Gateway<B> {
        &self.gw
    }

    pub fn gateway_mut(&mut self) -> &mut Gateway<B> {
        &mut self.gw
    }

    pub fn stats(&self) -> BridgeStats {
        self.stats
    }

    /// Lấy (và làm rỗng) text console tích luỹ — ghi ra `--log`.
    pub fn take_text(&mut self) -> Vec<u8> {
        core::mem::take(&mut self.text)
    }

    /// Đăng ký một client vận chuyển nội bộ đã `Attach` ⇒ sự kiện guest chảy vào `Delivery` của nó.
    pub fn attach(&mut self, actor: Actor) -> ClientId {
        let (cid, _hello) = self.gw.connect(actor);
        let _ = self.gw.handle_envelope(
            cid,
            Envelope {
                action_id: 1,
                expected_version: None,
                action: Action::Session(SessionOp::Attach { last_seq: None }),
            },
        );
        cid
    }

    /// Nạp byte từ kênh; trả các `Delivery` phát sinh cho client đã attach.
    ///
    /// Byte rác trước `0x00` mở khung được tính là text; khung hỏng/không giải mã được chỉ tăng
    /// `frames_bad` — **không** panic, không làm hỏng trạng thái đã áp.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Delivery> {
        let mut out = Vec::new();
        for &b in bytes {
            self.stats.bytes += 1;
            if b == 0 {
                if self.mode == Mode::Frame {
                    let body = core::mem::take(&mut self.frame);
                    let overflow = core::mem::replace(&mut self.frame_overflow, false);
                    self.mode = Mode::Text;
                    self.close_frame(&body, overflow, &mut out);
                } else {
                    self.mode = Mode::Frame;
                }
                continue;
            }
            if self.mode == Mode::Frame {
                if self.frame.len() < frame::MAX_FRAME {
                    self.frame.push(b);
                } else {
                    // Vượt trần: bỏ byte tới `0x00` đóng, khung này tính là hỏng.
                    self.frame_overflow = true;
                }
            } else {
                self.stats.text_bytes += 1;
                if self.text.len() < MAX_TEXT {
                    self.text.push(b);
                }
            }
        }
        out
    }

    fn close_frame(&mut self, body: &[u8], overflow: bool, out: &mut Vec<Delivery>) {
        if body.is_empty() && !overflow {
            // `00 00`: nhịp rỗng, không phải khung.
            return;
        }
        let ev = if overflow {
            None
        } else {
            frame::decode(body)
                .ok()
                .and_then(|payload| decode_event(&payload).ok())
        };
        let Some(ev) = ev else {
            self.stats.frames_bad += 1;
            return;
        };
        match self.gw.ingest(&ev) {
            Ok(deliveries) => {
                self.stats.frames_ok += 1;
                self.stats.events_applied += 1;
                out.extend(deliveries);
            }
            Err(_) => self.stats.frames_bad += 1,
        }
    }

    /// Đóng gói một sự kiện thành khung sẵn sàng ghi ra kênh (`0x00 ++ COBS ++ 0x00`).
    ///
    /// Dùng cho phía guest/giả lập trong test và cho `--ps-cmd` khi cần bơm sự kiện ngược.
    pub fn encode_frame(ev: &Event) -> Vec<u8> {
        let payload = vifast_ui_proto::encode_event(ev);
        let mut out = Vec::with_capacity(payload.len() + 4);
        out.push(0);
        out.extend(frame::encode(&payload));
        out
    }

    /// `feed` một sự kiện dưới dạng khung (tiện cho test và cho lệnh `ps`).
    pub fn feed_event(&mut self, ev: &Event) -> Vec<Delivery> {
        let bytes = Self::encode_frame(ev);
        self.feed(&bytes)
    }
}

/// Trích khung nhúng **trong text** console: dòng `# shell: ps-frame … hex=<hex>` (G1).
///
/// Vì sao hex thay vì byte nhị phân: log console chảy vào mọi harness `grep`; chỉ cần **một** byte
/// `0x00` là `grep` coi tệp là binary (`Binary file … matches`) và các phép so sánh số dòng vỡ —
/// đúng chuỗi đỏ của T2 #50. Hex giữ log là text thuần mà vẫn chở nguyên khung COBS.
///
/// Bộ quét giữ **phần đuôi chưa có `\n`** giữa hai lần nạp (frame ~600 ký tự hex nên có thể bị
/// cắt ngang ranh giới lần đọc).
#[derive(Default)]
pub struct HexFrameScanner {
    carry: Vec<u8>,
}

/// Trần đệm dở dang (chặn phình khi gặp dòng rác khổng lồ) `[TK]`.
const MAX_CARRY: usize = 16 * 1024;

impl HexFrameScanner {
    pub fn new() -> Self {
        Self::default()
    }

    /// Nạp text; đẩy các khung hex hoàn chỉnh vào `out`; trả số khung tìm được.
    pub fn push(&mut self, text: &[u8], out: &mut Vec<Vec<u8>>) -> usize {
        if text.is_empty() {
            return 0;
        }
        self.carry.extend_from_slice(text);
        let cut = match self.carry.iter().rposition(|&b| b == b'\n') {
            Some(pos) => pos + 1,
            None => {
                if self.carry.len() > MAX_CARRY {
                    self.carry.clear();
                }
                return 0;
            }
        };
        let complete: Vec<u8> = self.carry.drain(..cut).collect();
        let Ok(text) = core::str::from_utf8(&complete) else {
            return 0;
        };
        let mut n = 0usize;
        for line in text.lines() {
            let Some(rest) = line.strip_prefix("# shell: ps-frame ") else {
                continue;
            };
            let Some((_, hex)) = rest.split_once("hex=") else {
                continue;
            };
            if let Some(bytes) = hex_to_bytes(hex.trim()) {
                out.push(bytes);
                n += 1;
            }
        }
        n
    }
}

/// Đổi chuỗi hex (độ dài chẵn) thành byte; `None` nếu lẻ/ký tự lạ.
pub fn hex_to_bytes(hex: &str) -> Option<Vec<u8>> {
    if hex.is_empty() || !hex.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(hex.len() / 2);
    let bytes = hex.as_bytes();
    for pair in bytes.chunks(2) {
        let hi = (pair[0] as char).to_digit(16)?;
        let lo = (pair[1] as char).to_digit(16)?;
        out.push((hi * 16 + lo) as u8);
    }
    Some(out)
}

/// Một mục trong bảng `ls` của shell sản phẩm: `kind` là `f`/`d`/`l`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FsEntry {
    pub kind: char,
    pub name: String,
}

/// **`KT-822`** — một lần liệt kê `ls` **hoàn chỉnh** của shell: đường dẫn của dòng tổng kết
/// `# shell: ls n=<n> path=<p>` (`cwd` của lần liệt kê) kèm các mục đứng trước nó.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LsListing {
    pub path: String,
    pub entries: Vec<FsEntry>,
}

/// Đọc lần liệt kê `ls` hoàn chỉnh **gần nhất** kèm `path=<p>` (khuôn thật: các dòng entry đứng
/// trước dòng tổng kết `# shell: ls n=<n> path=<p>`).
///
/// Khác [`parse_ls_text`] ở chỗ trả cả đường dẫn (`path=`) và phân biệt `n=0` (thư mục rỗng) với
/// "chưa có lần liệt kê nào" — `None` khi chưa có dòng tổng kết nào.
pub fn parse_ls_listing(text: &str) -> Option<LsListing> {
    let mut pending: Vec<FsEntry> = Vec::new();
    let mut done: Option<LsListing> = None;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("# shell: ls n=") {
            if let Some((_, tail)) = rest.split_once("path=") {
                let path = tail.trim_end();
                if !path.is_empty() {
                    done = Some(LsListing {
                        path: String::from(path),
                        entries: core::mem::take(&mut pending),
                    });
                }
            }
            continue;
        }
        // Dòng entry: đúng hai dấu cách, một ký tự loại, một dấu cách, rồi tên.
        let bytes = line.as_bytes();
        if bytes.len() > 4 && line.starts_with("  ") {
            let kind = bytes[2] as char;
            if matches!(kind, 'f' | 'd' | 'l') && bytes[3] == b' ' {
                pending.push(FsEntry {
                    kind,
                    name: line[4..].trim_end().to_string(),
                });
                continue;
            }
        }
        // Dòng khác (prompt, log) cắt mạch tích luỹ nhưng không xoá kết quả đã có.
        if !line.starts_with("  ") && !line.is_empty() {
            pending.clear();
        }
    }
    done
}

/// Đọc các dòng entry **trước** dòng tổng kết `# shell: ls n=<n> path=<p>` và trả mục của lần
/// liệt kê **hoàn chỉnh gần nhất** (dòng entry đứng trước dòng tổng kết — xem log QEMU thật).
pub fn parse_ls_text(text: &str) -> Vec<FsEntry> {
    parse_ls_listing(text)
        .map(|l| l.entries)
        .unwrap_or_default()
}

/// **`KT-741` guest (`DM-16`)** — một **reply trọn** của `fsbridge` trong guest
/// (`# fsreply …` + các dòng `# fsentry/# fsdata` + `# fsend`; xem
/// `user/programs/fsbridge_qemu.rs`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FsReply {
    /// `op=list ok=1` — nạp bằng `ingest_guest_fs_listing`.
    Listing { path: String, entries: Vec<FsEntry> },
    /// `op=read ok=1` — nạp bằng `ingest_guest_fs_content`.
    Content { path: String, data: Vec<u8> },
    /// Mọi reply còn lại (lỗi hoặc thao tác ghi): chỉ để hub/ghi log biết lượt đã xong.
    Done { op: String, ok: bool },
}

/// **`KT-741` guest (`DM-16`)** — máy trạng thái **theo dòng** cho reply của `fsbridge`:
/// nót từng chunk serial (`push_text`, biên chunk tuỳ ý như [`HexFrameScanner`]), gom
/// `# fsentry`/`# fsdata` tới khi gặp `# fsend` thì phát một [`FsReply`]. Dòng lạ (echo,
/// prompt `shell>` đứng trước marker) bị bỏ qua; marker được tìm **bất cứ đâu trong dòng**
/// vì prompt của shell có thể đứng ngay trước. Reply hỏng (hex sai, thiếu `op=`) bị bỏ
/// lặng — hub poll lại bằng đường cũ, không đoán dữ liệu.
#[derive(Default)]
pub struct FsReplyParser {
    buf: Vec<u8>,
    op: String,
    path: String,
    ok: bool,
    entries: Vec<FsEntry>,
    data: Vec<u8>,
    active: bool,
}

impl FsReplyParser {
    pub fn new() -> Self {
        Self::default()
    }

    /// Nạp một lát text mới; reply hoàn chỉnh được đẩy vào `out` theo thứ tự.
    pub fn push_text(&mut self, text: &[u8], out: &mut Vec<FsReply>) {
        self.buf.extend_from_slice(text);
        while let Some(nl) = self.buf.iter().position(|&b| b == b'\n') {
            let mut line: Vec<u8> = self.buf.drain(..=nl).collect();
            if line.last() == Some(&b'\n') {
                line.pop();
            }
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            self.line(&line, out);
        }
        // Chống phình khi guest không bao giờ xuống dòng: giữ tối đa 8 KiB đuôi.
        if self.buf.len() > 8192 {
            let keep = self.buf.len() - 4096;
            self.buf.drain(..keep);
        }
    }

    fn line(&mut self, raw: &[u8], out: &mut Vec<FsReply>) {
        let text = String::from_utf8_lossy(raw);
        if let Some(at) = text.find("# fsreply ") {
            let rest = &text[at + "# fsreply ".len()..];
            let (mut op, mut path, mut ok) = (String::new(), String::new(), false);
            for field in rest.split_whitespace() {
                if let Some(v) = field.strip_prefix("op=") {
                    op = String::from(v);
                } else if let Some(v) = field.strip_prefix("path=") {
                    path = String::from(v);
                } else if field == "ok=1" {
                    ok = true;
                }
            }
            if op.is_empty() {
                self.active = false;
                return;
            }
            self.op = op;
            self.path = path;
            self.ok = ok;
            self.entries.clear();
            self.data.clear();
            self.active = true;
            return;
        }
        if !self.active {
            return;
        }
        if let Some(at) = text.find("# fsentry ") {
            let rest = &text[at + "# fsentry ".len()..];
            let mut it = rest.splitn(4, ' ');
            let kind = it.next().and_then(|k| k.chars().next());
            let _size = it.next();
            let _ino = it.next();
            if let (Some(kind), Some(name)) = (kind, it.next()) {
                if matches!(kind, 'f' | 'd' | 'l') && !name.is_empty() {
                    self.entries.push(FsEntry {
                        kind,
                        name: String::from(name),
                    });
                }
            }
        } else if let Some(at) = text.find("# fsdata ") {
            let hex = text[at + "# fsdata ".len()..].trim_end();
            let bytes = hex.as_bytes();
            let mut i = 0usize;
            let mut good = bytes.len().is_multiple_of(2);
            while good && i < bytes.len() {
                let (Some(h), Some(l)) = (
                    char::from(bytes[i]).to_digit(16),
                    char::from(bytes[i + 1]).to_digit(16),
                ) else {
                    good = false;
                    break;
                };
                self.data.push(((h << 4) | l) as u8);
                i += 2;
            }
            if !good {
                self.data.clear();
                self.active = false;
            }
        } else if text.contains("# fsend") {
            let reply = if !self.ok {
                FsReply::Done {
                    op: core::mem::take(&mut self.op),
                    ok: false,
                }
            } else if self.op == "list" {
                FsReply::Listing {
                    path: core::mem::take(&mut self.path),
                    entries: core::mem::take(&mut self.entries),
                }
            } else if self.op == "read" {
                FsReply::Content {
                    path: core::mem::take(&mut self.path),
                    data: core::mem::take(&mut self.data),
                }
            } else {
                FsReply::Done {
                    op: core::mem::take(&mut self.op),
                    ok: true,
                }
            };
            self.active = false;
            out.push(reply);
        }
    }
}

/// **`KT-822`** — thư mục hiện tại (`cwd`) theo dấu vết shell trong log console: dòng thành công
/// `# shell: cd <path>`, `# shell: pwd <path>`, và `path=<p>` của `# shell: ls n=<n> path=<p>`.
/// Lần xuất hiện **cuối** thắng; chỉ nhận đường dẫn tuyệt đối (bắt đầu bằng `/`) nên các dòng lỗi
/// (`# shell: cd khong co …`, `# shell: cd loi code=…`, `# shell: cd khong phai thu muc …`) bị bỏ.
pub fn parse_cwd(text: &str) -> Option<String> {
    let mut cwd: Option<String> = None;
    for line in text.lines() {
        let raw = if let Some(rest) = line.strip_prefix("# shell: cd ") {
            Some(rest)
        } else if let Some(rest) = line.strip_prefix("# shell: pwd ") {
            Some(rest)
        } else if let Some(rest) = line.strip_prefix("# shell: ls n=") {
            rest.split_once("path=").map(|(_, p)| p)
        } else {
            None
        };
        let Some(raw) = raw else { continue };
        let path = raw.trim_end();
        if path.starts_with('/') {
            cwd = Some(String::from(path));
        }
    }
    cwd
}

/// Ghép `cwd` + tên mục thành đường dẫn tuyệt đối (chuẩn hoá `/` kép ở gốc).
pub fn join_path(cwd: &str, name: &str) -> String {
    if name.starts_with('/') {
        return String::from(name);
    }
    let base = cwd.trim_end_matches('/');
    if base.is_empty() {
        format!("/{name}")
    } else {
        format!("{base}/{name}")
    }
}

/// Thư mục cha của một đường dẫn tuyệt đối (`/` với gốc).
pub fn parent_path(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return String::from("/");
    }
    match trimmed.rfind('/') {
        Some(0) | None => String::from("/"),
        Some(i) => String::from(&trimmed[..i]),
    }
}

/// **`KT-822`** — nội dung một lệnh `cat <path>` bắt từ console guest: đúng `bytes=<n>` byte nằm
/// ngay trước dòng `# shell: cat ok bytes=<n> first=<…>` (shell in nội dung rồi `\n` + marker).
/// Nhờ cắt theo `bytes=<n>`, dòng prompt/echo không lọt vào nội dung; `marker_pos` là vị trí byte
/// của `#` đầu dòng marker trong buffer đã quét (hub dùng để nhận marker mới sau khi buffer trượt).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatCapture {
    pub content: Vec<u8>,
    pub bytes: usize,
    pub marker_pos: usize,
}

/// Quét **mọi** marker `# shell: cat ok bytes=<n>` hoàn chỉnh trong buffer (theo thứ tự xuất hiện)
/// và cắt đúng `n` byte nội dung đứng trước `\n# shell: cat ok …`. Marker chưa có `\n` kết dòng
/// (chunk serial cắt ngang) bị bỏ qua cho tới chunk sau.
pub fn parse_cat_captures(text: &[u8]) -> Vec<CatCapture> {
    const MARKER: &[u8] = b"# shell: cat ok bytes=";
    let mut out = Vec::new();
    let mut from = 0usize;
    while let Some(rel) = find_bytes(&text[from..], MARKER) {
        let pos = from + rel;
        from = pos + MARKER.len();
        if pos > 0 && text[pos - 1] != b'\n' {
            continue;
        }
        let digits_start = pos + MARKER.len();
        let mut i = digits_start;
        while i < text.len() && text[i].is_ascii_digit() {
            i += 1;
        }
        if i == digits_start {
            continue;
        }
        let Some(n) = core::str::from_utf8(&text[digits_start..i])
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
        else {
            continue;
        };
        // Sau số phải là dấu cách (` first=`) hoặc xuống dòng; marker phải đủ dòng (`\n` cuối).
        if i < text.len() && text[i] != b' ' && text[i] != b'\n' {
            continue;
        }
        let Some(rel_nl) = text[i..].iter().position(|&b| b == b'\n') else {
            break;
        };
        let line_end = i + rel_nl;
        if pos == 0 {
            continue;
        }
        // Shell in `<nội dung>\n# shell: cat ok …` ⇒ ký tự ngay trước marker là `\n`, bỏ nó đi.
        let end = pos - 1;
        if n > end {
            // Nội dung nằm trước buffer (đã bị cắt) — không đoán nửa vời.
            continue;
        }
        out.push(CatCapture {
            content: text[end - n..end].to_vec(),
            bytes: n,
            marker_pos: pos,
        });
        from = line_end + 1;
    }
    out
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Số mục của **lần liệt kê hoàn chỉnh gần nhất** (`# shell: ls n=<n> path=…`), `None` nếu chưa có.
///
/// Cần riêng vì `n=0` (thư mục rỗng) phải **xoá** cửa sổ `Files (guest)` — nếu chỉ dựa vào
/// `parse_ls_text` thì "không có mục" và "chưa có lần liệt kê nào" không phân biệt được.
pub fn parse_ls_count(text: &str) -> Option<usize> {
    let mut last = None;
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("# shell: ls n=") else {
            continue;
        };
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(n) = digits.parse::<usize>() {
            last = Some(n);
        }
    }
    last
}

/// Dòng bằng chứng cho bảng `ls` (không phải khung — dùng cho log).
pub fn fs_entries_line(entries: &[FsEntry]) -> String {
    let names: Vec<String> = entries
        .iter()
        .map(|e| format!("{}:{}", e.kind, e.name))
        .collect();
    format!("# guest-fs: n={} [{}]", entries.len(), names.join(" "))
}

/// Một dòng bảng `ps` của shell sản phẩm: `  pid=1 state=Running` (+ ` suspended`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PsEntry {
    pub pid: u64,
    pub state: String,
    pub suspended: bool,
}

/// Phân tích bảng `ps` trong log console của guest.
///
/// Khuôn thật (`test/boot/product-aarch64.sh`):
/// ```text
/// # shell: ps n=2
///   pid=1 state=Running
///   pid=2 state=Ready
/// ```
pub fn parse_ps_text(text: &str) -> Vec<PsEntry> {
    let mut out = Vec::new();
    let mut in_table = false;
    for line in text.lines() {
        if line.starts_with("# shell: ps n=") {
            in_table = true;
            out.clear();
            continue;
        }
        if !in_table {
            continue;
        }
        let Some(rest) = line.strip_prefix("  pid=") else {
            in_table = false;
            continue;
        };
        let mut it = rest.split_whitespace();
        let Some(pid) = it.next().and_then(|v| v.parse::<u64>().ok()) else {
            in_table = false;
            continue;
        };
        let Some(state) = it.next().and_then(|v| v.strip_prefix("state=")) else {
            in_table = false;
            continue;
        };
        let suspended = it.any(|w| w == "suspended");
        out.push(PsEntry {
            pid,
            state: String::from(state),
            suspended,
        });
    }
    out
}

/// Dựng `(root, nodes)` của một `Event::Snapshot` từ các dòng `ps`.
///
/// Gốc `Role::Root` nhãn `root_label`; mỗi tiến trình một `Role::ListItem` nhãn `pid=N state=S`.
pub fn ps_snapshot(entries: &[PsEntry], root_label: &str) -> (NodeId, Vec<Node>) {
    const ROOT_ID: NodeId = 1;
    let mut root = Node::new(ROOT_ID, None, Role::Root);
    root.label = Some(String::from(root_label));
    root.version = 1;

    let mut nodes: Vec<Node> = Vec::with_capacity(entries.len() + 1);
    let mut children = Vec::with_capacity(entries.len());
    for (i, e) in entries.iter().enumerate() {
        let Ok(id) = NodeId::try_from(i + 2) else {
            break;
        };
        let mut n = Node::new(id, Some(ROOT_ID), Role::ListItem);
        n.label = Some(if e.suspended {
            format!("pid={} state={} suspended", e.pid, e.state)
        } else {
            format!("pid={} state={}", e.pid, e.state)
        });
        n.value = Value::Int(e.pid as i64);
        n.version = 1;
        children.push(id);
        nodes.push(n);
    }
    root.children = children;
    nodes.insert(0, root);
    (ROOT_ID, nodes)
}

/// `Event::Snapshot` từ bảng `ps` — dùng cho đường lui `--ps-cmd`.
pub fn ps_event(entries: &[PsEntry], root_label: &str) -> Event {
    let (root, nodes) = ps_snapshot(entries, root_label);
    Event::Snapshot {
        seq: 0,
        root,
        nodes,
    }
}

/// **`KT-823`** — thông tin hệ thống đọc từ log console thật của shell sản phẩm (cùng nguồn với
/// `uname`/`uptime`/`date`/`free`/`df` trong `user/programs/shell.rs` + `shell_cmds.rs`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SystemInfo {
    /// `# shell: uname ViFastOs <arch> bootinfo-v3` → `ViFastOs <arch> bootinfo-v3`.
    pub uname: Option<String>,
    /// `# shell: uptime ms=<n>`.
    pub uptime_ms: Option<u64>,
    /// Phần sau `# shell: date ` — `epoch=<s> utc=YYYY-MM-DDTHH:MM:SSZ`, hoặc `err=…` khi không
    /// có RTC (shell in `# shell: date err=18 name=NotSupported`).
    pub date: Option<String>,
    /// `# shell: free <free>/<total> KiB` → `(free, total)` (KiB).
    pub mem_kib: Option<(u64, u64)>,
    /// `# shell: df <used>/<total> block` → `(used, total)` (block dữ liệu).
    pub disk_blocks: Option<(u64, u64)>,
}

impl SystemInfo {
    /// Chưa đọc được trường nào (log chưa có lệnh hệ thống nào).
    pub fn is_empty(&self) -> bool {
        self.uname.is_none()
            && self.uptime_ms.is_none()
            && self.date.is_none()
            && self.mem_kib.is_none()
            && self.disk_blocks.is_none()
    }
}

/// Phân tích các dòng kết quả thật của shell trong log console: `uname`, `uptime`, `date`, `free`,
/// `df`. Mỗi trường lấy **lần xuất hiện gần nhất**; dòng lỗi của `free`/`df` (`khong san sang`,
/// `loi code=…`) không ghi đè giá trị hợp lệ trước đó — không đoán, thiếu marker ⇒ `None`.
pub fn parse_system_text(text: &str) -> SystemInfo {
    let mut info = SystemInfo::default();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("# shell: uname ") {
            let value = rest.trim();
            if !value.is_empty() {
                info.uname = Some(String::from(value));
            }
        } else if let Some(rest) = line.strip_prefix("# shell: uptime ms=") {
            if let Ok(ms) = rest.trim().parse::<u64>() {
                info.uptime_ms = Some(ms);
            }
        } else if let Some(rest) = line.strip_prefix("# shell: date ") {
            let value = rest.trim();
            if value.starts_with("epoch=") || value.starts_with("err=") {
                info.date = Some(String::from(value));
            }
        } else if let Some(rest) = line.strip_prefix("# shell: free ") {
            if let Some(pair) = parse_pair(rest.trim().strip_suffix("KiB").map(str::trim)) {
                info.mem_kib = Some(pair);
            }
        } else if let Some(rest) = line.strip_prefix("# shell: df ") {
            if let Some(pair) = parse_pair(rest.trim().strip_suffix("block").map(str::trim)) {
                info.disk_blocks = Some(pair);
            }
        }
    }
    info
}

/// `"a/b"` → `(a, b)`; thiếu, không phải số, hoặc lẻ ⇒ `None`.
fn parse_pair(value: Option<&str>) -> Option<(u64, u64)> {
    let (a, b) = value?.split_once('/')?;
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
}

/// Actor mặc định cho kết nối loopback của bridge (R4: `Local` chỉ cho loopback).
pub const BRIDGE_ACTOR: Actor = Actor::Local;
