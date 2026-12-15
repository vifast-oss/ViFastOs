// SPDX-License-Identifier: MIT OR Apache-2.0
//! Lệnh `vifast-uigw hub` (G1-a2, `KT-739`): **một** tiến trình vừa phục vụ HTTP/WebSocket vừa đọc
//! console guest qua chardev, để browser thấy cây ngữ nghĩa **thật** của ViFastOs (danh sách tiến
//! trình từ `ps`) mà không cần kernel đổi gì.
//!
//! Luồng: chardev TCP → [`Bridge`] tách text/khung → text ra `--log`, khung (`Snapshot` guest) đẩy
//! vào gateway của [`HostedServer`] qua `ingest_events`. `--ps-cmd` giữ đường lui: bơm `ps\n`, đọc
//! bảng console, dựng `Snapshot` từ dữ liệu **thật** rồi nạp cùng đường.

use std::collections::VecDeque;
use std::io;
use std::process::ExitCode;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};

use vifast_gateway_core::{CommandSink, DemoWorkspace, Policy};
use vifast_uigw::bridge::{
    parse_ls_count, parse_ls_text, parse_ps_text, parse_system_text, ps_event, Bridge, FsEntry,
    HexFrameScanner, SystemInfo, BRIDGE_ACTOR,
};
use vifast_uigw::server::HostedServer;

use crate::bridge_cli::{Chan, Log, PS_IDLE};

/// Đích nhận lệnh terminal của browser → chuyển ra console guest.
struct ChanSink(mpsc::Sender<String>);

impl CommandSink for ChanSink {
    fn send_command(&mut self, cmd: &str) {
        let _ = self.0.send(String::from(cmd));
    }
}

fn usage() {
    eprintln!(
        "dùng: vifast-uigw hub [--bind 127.0.0.1:8787] [--serial tcp:HOST:PORT]\n  \
         [--ps-cmd 'ps\\n'] [--ps-every-ms MS] [--ls-every-ms MS] [--ls-cmd 'ls\\n']\n  \
         [--sys-every-ms MS]\n  \
         [--log tệp] [--audit-log tệp] [--root NHÃN] [--timeout-ms MS] [--demo-workspace]\n  \
         (--serial mặc định dùng LiveGuestWorkspace sạch; --demo-workspace giữ workspace demo\n  \
         có README.txt/notes.txt cho harness G4b/G4c)"
    );
}

/// Cửa sổ chờ prompt tối đa trước khi gửi lệnh browser dù chưa thấy `shell>` mới `[TK]`.
const PROMPT_WAIT_MAX: Duration = Duration::from_millis(1500);

/// **`KT-823`** — chu kỳ poll `System` (`free`/`df`/`uptime`/`date`) mặc định `[TK]`; `uname` chỉ
/// hỏi một lần sau khi `shell>` xuất hiện lần đầu. Nút `Làm mới` gửi lại bốn lệnh poll ngay.
const SYSTEM_POLL_MS: u64 = 8_000;

/// Có được gửi lệnh browser xuống console không: shell đã in `shell>` (`prompt_ready`), hoặc lệnh
/// đã chờ đủ [`PROMPT_WAIT_MAX`] kể từ lúc vào hàng đợi (hub nối muộn vào console đã in sẵn
/// `shell>` và không có `--ps-cmd`/`--ls-every-ms` sinh byte mới ⇒ `prompt_ready` không bao giờ bật).
fn should_flush(prompt_ready: bool, waited: Duration) -> bool {
    prompt_ready || waited >= PROMPT_WAIT_MAX
}

/// Chạy `hub`; trả mã thoát (server chạy tới khi tiến trình bị dừng — như `serve`).
pub fn run(args: &[String]) -> ExitCode {
    let mut bind = String::from("127.0.0.1:8787");
    let mut serial: Option<String> = None;
    let mut ps_cmd: Option<String> = None;
    let mut log: Option<String> = None;
    let mut root = String::from("ViFastOs Guest");
    let mut timeout_ms = 800u64;
    let mut ps_every_ms: Option<u64> = None;
    let mut ls_every_ms: Option<u64> = None;
    let mut ls_cmd: Option<String> = None;
    let mut sys_every_ms: Option<u64> = None;
    let mut audit_log: Option<String> = None;
    // **`KT-821`** — `hub --serial` mặc định là OS thật (`LiveGuestWorkspace`); cờ này giữ workspace
    // demo cũ cho harness cần `README.txt`/`notes.txt` (vd. `tools/uigw-live.sh --all` G4b/G4c).
    let mut demo_workspace = false;
    let mut i = 0;
    while i < args.len() {
        let need = |i: usize| args.get(i + 1).cloned();
        match args[i].as_str() {
            "--bind" => match need(i) {
                Some(v) => {
                    bind = v;
                    i += 2;
                }
                None => {
                    usage();
                    return ExitCode::from(2);
                }
            },
            "--serial" => match need(i) {
                Some(v) => {
                    serial = Some(v);
                    i += 2;
                }
                None => {
                    usage();
                    return ExitCode::from(2);
                }
            },
            "--ps-cmd" => {
                ps_cmd = need(i).map(|s| crate::bridge_cli::unescape(&s));
                i += 2;
            }
            "--log" => {
                log = need(i);
                i += 2;
            }
            "--audit-log" => {
                audit_log = need(i);
                i += 2;
            }
            "--root" => {
                root = need(i).unwrap_or(root);
                i += 2;
            }
            "--timeout-ms" => {
                timeout_ms = need(i).and_then(|v| v.parse().ok()).unwrap_or(timeout_ms);
                i += 2;
            }
            "--ps-every-ms" => {
                ps_every_ms = need(i).and_then(|v| v.parse().ok());
                i += 2;
            }
            "--ls-every-ms" => {
                ls_every_ms = need(i).and_then(|v| v.parse().ok());
                if ls_every_ms.is_some() && ls_cmd.is_none() {
                    ls_cmd = Some(String::from("ls\n"));
                }
                i += 2;
            }
            "--ls-cmd" => {
                ls_cmd = need(i).map(|s| crate::bridge_cli::unescape(&s));
                i += 2;
            }
            "--sys-every-ms" => {
                sys_every_ms = need(i).and_then(|v| v.parse().ok());
                i += 2;
            }
            "--demo-workspace" => {
                demo_workspace = true;
                i += 1;
            }
            "-h" | "--help" => {
                usage();
                return ExitCode::SUCCESS;
            }
            _ => i += 1,
        }
    }

    // **`KT-821`** — chọn backend theo chế độ: `hub --serial` (không có `--demo-workspace`) nối
    // guest thật ⇒ `LiveGuestWorkspace` sạch; `hub` không có `--serial` hoặc có `--demo-workspace`
    // (kể cả harness `tools/uigw-live.sh --all` cần G4b/G4c trên tệp demo) ⇒ `DemoWorkspace`.
    let mode = if serial.is_some() && !demo_workspace {
        vifast_uigw::server::WorkspaceMode::Live
    } else {
        vifast_uigw::server::WorkspaceMode::Demo
    };
    let srv = match HostedServer::start_with(&bind, 150, mode) {
        Ok(s) => Arc::new(s),
        Err(e) => {
            eprintln!("lỗi khởi động server: {e}");
            return ExitCode::from(1);
        }
    };
    println!("vifast-uigw hub listening on http://{}", srv.addr());

    // **G4-hosted + DM-11 lát host (`KT-753`)** — ghi nối nhật ký kiểm toán ra tệp **đồng bộ**:
    // sink ghi + `sync_all()` trong `record_audit`, tức trước Ack (thread poll 300 ms cũ đã bỏ —
    // nó vẫn mất entry sinh trong cửa sổ poll cuối khi hub chết giữa chừng). `GET /audit` vẫn
    // phục vụ cùng dữ liệu từ RAM.
    if let Some(path) = audit_log {
        if let Err(e) = srv.set_audit_file(std::path::Path::new(&path)) {
            eprintln!("# hub: không mở được audit-log `{path}`: {e}");
            return ExitCode::from(1);
        }
    }

    if let Some(serial) = serial {
        let (tx, rx) = mpsc::channel::<String>();
        srv.set_command_sink(Box::new(ChanSink(tx)));
        let srv2 = Arc::clone(&srv);
        thread::spawn(move || {
            pump(
                &srv2,
                &serial,
                ps_cmd,
                log,
                &root,
                timeout_ms,
                rx,
                ps_every_ms,
                ls_cmd,
                ls_every_ms,
                sys_every_ms,
            )
        });
    }
    loop {
        thread::sleep(Duration::from_secs(60));
    }
}

/// Vòng đọc console guest → gateway của server. Kết thúc khi kênh đóng; lỗi mở kênh chỉ in cảnh báo
/// (server vẫn phục vụ web, đúng tinh thần "web không chết vì console").
#[allow(clippy::too_many_arguments)]
fn pump(
    srv: &HostedServer,
    serial: &str,
    ps_cmd: Option<String>,
    log: Option<String>,
    root: &str,
    timeout_ms: u64,
    rx: mpsc::Receiver<String>,
    ps_every_ms: Option<u64>,
    ls_cmd: Option<String>,
    ls_every_ms: Option<u64>,
    sys_every_ms: Option<u64>,
) {
    let mut chan = match Chan::connect(serial, timeout_ms) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("# hub: không mở được kênh `{serial}`: {e}");
            return;
        }
    };
    let mut log = match Log::new(&log) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("# hub: không mở được log: {e}");
            return;
        }
    };
    let mut bridge = Bridge::new(DemoWorkspace::new(), root, 150, Policy::new(120));
    let _client = bridge.attach(BRIDGE_ACTOR);
    let mut ps_pending = ps_cmd.clone();
    let mut all_text: Vec<u8> = Vec::new();
    let mut last_rx = Instant::now();
    let poll = ps_every_ms.map(|ms| Duration::from_millis(ms.max(50)));
    let ls_poll = ls_every_ms.map(|ms| Duration::from_millis(ms.max(50)));
    let mut next_poll = Instant::now() + poll.unwrap_or(Duration::from_secs(86_400));
    let mut next_ls = Instant::now() + ls_poll.unwrap_or(Duration::from_secs(86_400));
    let mut last_pids: Vec<u64> = Vec::new();
    let mut last_files: Vec<FsEntry> = Vec::new();
    // **Điều tiết theo prompt**: chỉ gửi lệnh mới khi shell đã in lại `shell>`. Gửi theo đồng hồ
    // trong lúc guest đang bận làm **dòng bị cắt** (`# shell: ls n=#`) ⇒ parser đọc rác và cửa sổ
    // `Files (guest)` nhấp nháy giữa rỗng/có (đo được ở lần chạy `--fs --render`).
    let mut prompt_ready = false;
    // **Ưu tiên lệnh người dùng**: sau khi bơm một lệnh từ browser xuống console, tạm dừng `ps`/`ls`
    // tự động ~1,2 s. Không có nó, guest đang bận in bảng poll có thể **mất** dòng lệnh vừa gõ
    // (đo được: `--cmd 'echo live-a'` được Ack nhưng console không có dòng nào).
    let mut hold_polls_until: Option<Instant> = None;
    // Lệnh browser **xếp hàng** tới khi shell in lại `shell>` rồi mới bơm: ghi giữa lúc guest đang in
    // bảng poll thì UART của guest có thể nuốt mất dòng (quan sát: `--cmd 'echo live-a'` được Ack nhưng
    // console **không** có `# shell: echo live-a`).
    let mut queued_cmds: VecDeque<String> = VecDeque::new();
    // Mốc lệnh đầu hàng đợi vào `queued_cmds` — neo cho trần chờ prompt.
    let mut queued_since: Option<Instant> = None;
    // **`KT-821`** — số lệnh đã ghi xuống console mà chưa thấy `shell>` trả lời. Chặn nhịp poll
    // nội bộ xếp thêm lệnh vào UART khi guest còn bận: nếu không, output các lệnh xếp hàng lệch
    // pha với cờ "lệnh người dùng đang chạy" và bảng poll lọt vào Terminal.
    let mut awaiting_prompt: usize = 0;
    // **`KT-823`** — dashboard `System`: `uname` hỏi đúng một lần sau khi thấy `shell>` lần đầu
    // (hoặc `bootstrap` khi hub nối muộn); `free`/`df`/`uptime`/`date` theo chu kỳ thưa
    // (`SYSTEM_POLL_MS` / `--sys-every-ms`), lần đầu ngay khi prompt sẵn. Nút `Làm mới` gửi lại
    // bốn lệnh này qua `CommandSink` (đi như lệnh người dùng).
    let sys_poll = Duration::from_millis(sys_every_ms.unwrap_or(SYSTEM_POLL_MS).max(200));
    let mut uname_sent = false;
    let mut next_sys = Instant::now();
    let mut sys_queue: VecDeque<&'static str> = VecDeque::new();
    let mut last_system = SystemInfo::default();
    let mut buf = [0u8; 4096];
    let mut scanner = HexFrameScanner::new();

    loop {
        // Nhịp `--ps-every-ms`: hỏi lại bảng tiến trình để browser thấy danh sách cập nhật.
        // **Khởi động**: nếu chưa nhận byte nào (kết nối console sau khi guest đã boot ⇒ mất lời nhắc
        // `shell>`), vẫn gửi poll để tự phục hồi; nếu không, game prompt-gate sẽ chết cứng cả phiên.
        let bootstrap = last_rx.elapsed() >= Duration::from_secs(3);
        if let (Some(poll), Some(cmd)) = (poll, ps_cmd.as_deref()) {
            if queued_cmds.is_empty()
                && (prompt_ready || bootstrap)
                && (awaiting_prompt == 0 || bootstrap)
                && hold_polls_until.is_none_or(|t| Instant::now() >= t)
                && Instant::now() >= next_poll
            {
                let _ = chan.write_all(cmd.as_bytes());
                prompt_ready = false;
                awaiting_prompt = if bootstrap && awaiting_prompt > 0 {
                    1
                } else {
                    awaiting_prompt + 1
                };
                next_poll = Instant::now() + poll;
            }
        }
        // Nhịp `--ls-every-ms`: hỏi lại bảng tệp để cửa sổ `Files (guest)` cập nhật.
        if let (Some(poll), Some(cmd)) = (ls_poll, ls_cmd.as_deref()) {
            if queued_cmds.is_empty()
                && (prompt_ready || bootstrap)
                && (awaiting_prompt == 0 || bootstrap)
                && hold_polls_until.is_none_or(|t| Instant::now() >= t)
                && Instant::now() >= next_ls
            {
                let _ = chan.write_all(cmd.as_bytes());
                prompt_ready = false;
                awaiting_prompt = if bootstrap && awaiting_prompt > 0 {
                    1
                } else {
                    awaiting_prompt + 1
                };
                next_ls = Instant::now() + poll;
            }
        }
        // Lệnh browser gõ (đã qua policy/lease của gateway) → **xếp hàng**, chờ prompt rồi mới ghi.
        for cmd in rx.try_iter() {
            let mut line = cmd;
            if !line.ends_with('\n') {
                line.push('\n');
            }
            queued_cmds.push_back(line);
            if queued_since.is_none() {
                queued_since = Some(Instant::now());
            }
        }
        // **`KT-823`** — poll hệ thống nhường hàng đợi lệnh người dùng (`queued_cmds` vừa nạp ở
        // trên): chỉ gửi khi không còn lệnh browser chờ, không trong cửa sổ hold sau lệnh người
        // dùng, và shell đã in lại `shell>`. Mỗi nhịp tối đa một lệnh để mỗi lệnh có prompt riêng.
        let sys_hold_ok = hold_polls_until.is_none_or(|t| Instant::now() >= t);
        if queued_cmds.is_empty() && sys_hold_ok {
            if !uname_sent
                && (prompt_ready || bootstrap)
                && (awaiting_prompt == 0 || bootstrap)
                && chan.write_all(b"uname\n").is_ok()
            {
                uname_sent = true;
                prompt_ready = false;
                awaiting_prompt += 1;
            }
            if prompt_ready && awaiting_prompt == 0 {
                if sys_queue.is_empty() && Instant::now() >= next_sys {
                    sys_queue.extend(["free", "df", "uptime", "date"]);
                    next_sys = Instant::now() + sys_poll;
                }
                if let Some(cmd) = sys_queue.pop_front() {
                    let line = format!("{cmd}\n");
                    if chan.write_all(line.as_bytes()).is_err() {
                        break;
                    }
                    prompt_ready = false;
                    awaiting_prompt += 1;
                }
            }
        }
        // **Trước** poll: nếu để poll tiêu mất `prompt_ready`, lệnh browser chờ đói vĩnh viễn.
        // Prompt-gate có **trần thời gian**: hub nối muộn vào console đã in `shell>` (không có
        // `--ps-cmd`/`--ls-every-ms` sinh byte mới) thì `prompt_ready` không bao giờ bật; không có
        // trần này lệnh browser nằm mãi trong `queued_cmds` dù gateway đã Ack.
        let waited = queued_since.map_or(Duration::ZERO, |t| t.elapsed());
        if !queued_cmds.is_empty() && should_flush(prompt_ready, waited) {
            if let Some(line) = queued_cmds.pop_front() {
                if chan.write_all(line.as_bytes()).is_err() {
                    break;
                }
                prompt_ready = false;
                awaiting_prompt += 1;
                // Lệnh người dùng (Terminal / `cat`/`rm` từ file manager) ⇒ output của nó phải hiện
                // đầy đủ trên Terminal; bảng poll nội bộ đã bị ẩn từ trước lúc này.
                srv.set_console_user(true);
                hold_polls_until = Some(Instant::now() + Duration::from_millis(1200));
                queued_since = if queued_cmds.is_empty() {
                    None
                } else {
                    Some(Instant::now())
                };
            }
        }
        match chan.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                last_rx = Instant::now();
                let mut wrote_ps_pending = false;
                if let Some(cmd) = ps_pending.take() {
                    if let Err(e) = chan.write_all(cmd.as_bytes()) {
                        eprintln!("# hub: không ghi được lệnh vào kênh: {e}");
                        break;
                    }
                    wrote_ps_pending = true;
                }
                let deliveries = bridge.feed(&buf[..n]);
                let events: Vec<_> = deliveries.into_iter().map(|d| d.event).collect();
                if !events.is_empty() {
                    let ok = srv.ingest_guest_events(events);
                    println!("# hub: events={ok}");
                }
                let text = bridge.take_text();
                all_text.extend_from_slice(&text);
                // Prompt có thể kèm `\r\n` sau `shell>` ⇒ tìm trong 32 byte cuối, không so khớp đuôi.
                let tail_start = all_text.len().saturating_sub(32);
                let saw_prompt = all_text[tail_start..].windows(6).any(|w| w == b"shell>");
                let prompts_in_text = text.windows(6).filter(|w| *w == b"shell>").count();
                // **`KT-821`**: nạp Terminal theo chế độ hiện tại (bảng poll nội bộ đang bị ẩn) trước
                // khi cập nhật trạng thái prompt/lệnh người dùng cho chunk sau.
                srv.append_console(&String::from_utf8_lossy(&text));
                if saw_prompt {
                    prompt_ready = true;
                    awaiting_prompt = awaiting_prompt.saturating_sub(prompts_in_text.max(1));
                    // Chỉ nhả lại chế độ "hiện đầy đủ" khi không còn lệnh nào chờ prompt: prompt của
                    // một nhịp poll không được làm lộ output của lệnh người dùng còn đang chạy.
                    if awaiting_prompt == 0 {
                        srv.set_console_user(false);
                    }
                }
                if wrote_ps_pending {
                    // Lệnh `--ps-cmd` khởi động (poll nội bộ) vừa vào console ⇒ tính nó vào hàng chờ
                    // prompt (output của nó bị ẩn khỏi Terminal như mọi nhịp poll).
                    awaiting_prompt += 1;
                }
                // Khung nhúng trong **text** (`# shell: ps-frame … hex=…`) — đường G1 không nhị phân.
                let mut frames = Vec::new();
                scanner.push(&text, &mut frames);
                for frame in frames {
                    let ds = bridge.feed(&frame);
                    let evs: Vec<_> = ds.into_iter().map(|d| d.event).collect();
                    if !evs.is_empty() {
                        let ok = srv.ingest_guest_events(evs);
                        println!("# hub: frame events={ok}");
                    }
                }
                // Cập nhật danh sách tiến trình mỗi khi console có bảng `ps` mới.
                if all_text.len() > 256 * 1024 {
                    let keep = all_text.len() - 128 * 1024;
                    all_text.drain(..keep);
                }
                let entries = parse_ps_text(&String::from_utf8_lossy(&all_text));
                let pids: Vec<u64> = entries.iter().map(|e| e.pid).collect();
                if !pids.is_empty() && pids != last_pids {
                    let ok = srv.ingest_guest_snapshot(&ps_event(&entries, root));
                    println!("# hub: ps n={} src=console events={ok}", entries.len());
                    last_pids = pids;
                }
                let text_all = String::from_utf8_lossy(&all_text);
                if let Some(n) = parse_ls_count(&text_all) {
                    let fs = parse_ls_text(&text_all);
                    if n == 0 && !last_files.is_empty() {
                        // Thư mục **rỗng** ⇒ phải xoá mục cũ, không giữ ảnh chụp cũ.
                        let ok = srv.ingest_guest_files(&[]);
                        println!("# hub: fs n=0 events={ok}");
                        last_files.clear();
                    } else if !fs.is_empty() && fs != last_files {
                        let ok = srv.ingest_guest_files(&fs);
                        println!("# hub: fs n={} events={ok}", fs.len());
                        last_files = fs;
                    }
                }
                // **`KT-823`** — cập nhật cửa sổ `System` từ kết quả shell trong log đầy đủ (không
                // đi qua bộ lọc Terminal). Chỉ đẩy khi có trường thay đổi.
                let sys = parse_system_text(&text_all);
                if sys != last_system {
                    let labels = srv.ingest_system_text(&sys);
                    if labels > 0 {
                        println!("# hub: system labels={labels}");
                    }
                    last_system = sys;
                }
                if let Err(e) = log.text(&text) {
                    eprintln!("# hub: lỗi ghi log: {e}");
                    break;
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) =>
            {
                if poll.is_none() && ps_cmd.is_some() && last_rx.elapsed() >= PS_IDLE {
                    let text = String::from_utf8_lossy(&all_text);
                    let entries = parse_ps_text(&text);
                    if !entries.is_empty() {
                        let ok = srv.ingest_guest_snapshot(&ps_event(&entries, root));
                        println!("# hub: ps n={} src=console events={ok}", entries.len());
                    }
                    let fs = parse_ls_text(&text);
                    if !fs.is_empty() {
                        let ok = srv.ingest_guest_files(&fs);
                        println!("# hub: fs n={} events={ok}", fs.len());
                    }
                    break;
                }
            }
            Err(_) => break,
        }
    }
    println!("{}", bridge.stats().line());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_flush_theo_prompt_hoac_tran_thoi_gian() {
        assert!(should_flush(true, Duration::ZERO), "có prompt ⇒ gửi ngay");
        assert!(
            !should_flush(false, PROMPT_WAIT_MAX - Duration::from_millis(1)),
            "chưa hết trần chờ prompt thì chưa gửi"
        );
        assert!(
            should_flush(false, PROMPT_WAIT_MAX),
            "hết trần chờ prompt ⇒ gửi dù chưa thấy shell> mới"
        );
    }
}
