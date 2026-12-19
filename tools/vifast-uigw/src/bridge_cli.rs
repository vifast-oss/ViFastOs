// SPDX-License-Identifier: MIT OR Apache-2.0
//! Lệnh `vifast-uigw bridge` (G1, `KT-739`): đọc kênh byte của chardev QEMU, tách **text console**
//! khỏi **khung COBS**, đẩy khung vào `Gateway` ở host, ghi text ra `--log` (để harness `grep -a`).
//!
//! Đường lui 0-kernel: `--ps-cmd 'ps\n'` bơm lệnh vào guest, đọc tới khi kênh im lặng, rồi dựng
//! `Event::Snapshot` từ bảng `ps` **thật** ⇒ browser thấy danh sách tiến trình trước khi G1-b xong.

use std::io::{self, BufWriter, Read, Write};
use std::net::TcpStream;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use vifast_gateway_core::Policy;
use vifast_gateway_hosted::DemoWorkspace;
use vifast_ui_proto::Event;
use vifast_uigw::bridge::{
    parse_ps_text, ps_event, Bridge, BridgeStats, HexFrameScanner, BRIDGE_ACTOR,
};

/// Mốc im lặng coi như hết một lượt `--ps-cmd` `[TK]`.
pub const PS_IDLE: Duration = Duration::from_millis(600);
/// Trần một lượt đọc mặc định `[TK]` (đổi bằng `--wall-ms`).
const WALL_MS_DEFAULT: u64 = 20_000;

struct Opts {
    serial: String,
    log: Option<String>,
    ps_cmd: Option<String>,
    frames: Option<u64>,
    timeout_ms: u64,
    wall_ms: u64,
    root: String,
}

fn usage() {
    eprintln!(
        "dùng:\n  \
         vifast-uigw bridge --serial tcp:127.0.0.1:7000 [--log tệp] [--root NHÃN]\n  \
         vifast-uigw bridge --serial tcp:127.0.0.1:7000 --ps-cmd 'ps\\n' [--log tệp] [--wall-ms MS]\n\
         \n\
         kênh: `tcp:HOST:PORT` (chardev socket của QEMU) · `file:TỆP` · `-` (stdin)"
    );
}

fn parse_args(args: &[String]) -> Option<Opts> {
    let mut o = Opts {
        serial: String::new(),
        log: None,
        ps_cmd: None,
        frames: None,
        timeout_ms: 5000,
        wall_ms: WALL_MS_DEFAULT,
        root: String::from("ViFastOs Guest"),
    };
    let mut i = 0;
    while i < args.len() {
        let need = |i: usize| args.get(i + 1).cloned();
        match args[i].as_str() {
            "--serial" => {
                o.serial = need(i)?;
                i += 2;
            }
            "--log" => {
                o.log = Some(need(i)?);
                i += 2;
            }
            "--ps-cmd" => {
                o.ps_cmd = Some(unescape(&need(i)?));
                i += 2;
            }
            "--frames" => {
                o.frames = need(i)?.parse().ok();
                i += 2;
            }
            "--timeout-ms" => {
                o.timeout_ms = need(i)?.parse().ok()?;
                i += 2;
            }
            "--wall-ms" => {
                o.wall_ms = need(i)?.parse().ok()?;
                i += 2;
            }
            "--root" => {
                o.root = need(i)?;
                i += 2;
            }
            "-h" | "--help" => return None,
            _ => i += 1,
        }
    }
    if o.serial.is_empty() {
        return None;
    }
    Some(o)
}

/// Đổi `\n`/`\r`/`\t` trong đối số CLI thành byte thật (shell không tự làm).
pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

pub enum Chan {
    Tcp(TcpStream),
    File(std::fs::File),
    Stdin,
}

impl Chan {
    pub fn connect(spec: &str, timeout_ms: u64) -> io::Result<Self> {
        if let Some(rest) = spec.strip_prefix("tcp:") {
            let s = TcpStream::connect(rest)?;
            s.set_read_timeout(Some(Duration::from_millis(timeout_ms.max(1))))?;
            s.set_nodelay(true)?;
            return Ok(Chan::Tcp(s));
        }
        if let Some(rest) = spec.strip_prefix("file:") {
            return Ok(Chan::File(std::fs::File::open(rest)?));
        }
        Ok(Chan::Stdin)
    }

    pub fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        match self {
            Chan::Tcp(s) => s.write_all(bytes),
            Chan::File(_) => Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "kênh tệp chỉ đọc; `--ps-cmd` cần socket chardev",
            )),
            Chan::Stdin => io::stdout().write_all(bytes),
        }
    }

    pub fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Chan::Tcp(s) => s.read(buf),
            Chan::File(f) => f.read(buf),
            Chan::Stdin => io::stdin().read(buf),
        }
    }
}

pub struct Log {
    out: Box<dyn Write>,
    file: Option<BufWriter<std::fs::File>>,
}

impl Log {
    pub fn new(path: &Option<String>) -> io::Result<Self> {
        let file = match path {
            Some(p) => Some(BufWriter::new(
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(p)?,
            )),
            None => None,
        };
        Ok(Self {
            out: Box::new(io::stdout()),
            file,
        })
    }

    pub fn text(&mut self, bytes: &[u8]) -> io::Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        if let Some(f) = self.file.as_mut() {
            f.write_all(bytes)?;
            f.flush()?;
        }
        self.out.write_all(bytes)?;
        self.out.flush()
    }
}

/// Số nút của một `Snapshot` (để in bằng chứng `nodes=`).
fn b_nodes(ev: &Event) -> usize {
    match ev {
        Event::Snapshot { nodes, .. } => nodes.len(),
        _ => 0,
    }
}

/// Chạy lệnh `bridge`; trả mã thoát của tiến trình.
pub fn run(args: &[String]) -> ExitCode {
    let Some(o) = parse_args(args) else {
        usage();
        return ExitCode::from(2);
    };

    let mut chan = match Chan::connect(&o.serial, o.timeout_ms) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("# bridge: không mở được kênh `{}`: {e}", o.serial);
            return ExitCode::from(4);
        }
    };
    let mut log = match Log::new(&o.log) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("# bridge: không mở được log: {e}");
            return ExitCode::from(4);
        }
    };

    let mut bridge = Bridge::new(DemoWorkspace::new(), &o.root, 150, Policy::new(120));
    let _client = bridge.attach(BRIDGE_ACTOR);

    let wall = Duration::from_millis(o.wall_ms.max(1));
    let mut all_text: Vec<u8> = Vec::new();
    let mut buf = [0u8; 4096];
    let mut scanner = HexFrameScanner::new();
    let started = Instant::now();
    let mut last_rx = Instant::now();
    // `--ps-cmd` chỉ bơm khi thấy byte đầu tiên: guest đã in gì đó ⇒ shell/UART đã sống.
    let mut ps_pending = o.ps_cmd.clone();
    if ps_pending.is_none() {
        last_rx = Instant::now();
    }

    loop {
        match chan.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                last_rx = Instant::now();
                if let Some(cmd) = ps_pending.take() {
                    if let Err(e) = chan.write_all(cmd.as_bytes()) {
                        eprintln!("# bridge: không ghi được lệnh vào kênh: {e}");
                        return ExitCode::from(4);
                    }
                }
                let _ = bridge.feed(&buf[..n]);
                let text = bridge.take_text();
                all_text.extend_from_slice(&text);
                // **Không** nhị phân: khung guest nằm trong text console dưới dạng hex (`# shell: ps-frame …`).
                let mut frames = Vec::new();
                scanner.push(&text, &mut frames);
                for frame in frames {
                    let _ = bridge.feed(&frame);
                }
                if let Err(e) = log.text(&text) {
                    eprintln!("# bridge: lỗi ghi log: {e}");
                    return ExitCode::from(4);
                }
                if o.frames
                    .is_some_and(|want| bridge.stats().frames_ok >= want)
                {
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
                if o.ps_cmd.is_some() && last_rx.elapsed() >= PS_IDLE {
                    break;
                }
                if bridge.stats().frames_ok == 0 && started.elapsed() >= wall {
                    break;
                }
            }
            Err(_) => break,
        }
        if started.elapsed() >= wall && o.ps_cmd.is_none() {
            break;
        }
    }

    // Đường lui `--ps-cmd`: dựng Snapshot từ bảng `ps` thật rồi nạp vào gateway của bridge.
    // Nạp thẳng qua `gateway_mut()` để `frames_*` chỉ còn đếm khung **thật** từ guest (luật số).
    let mut ps_n = 0usize;
    if o.ps_cmd.is_some() {
        let text = String::from_utf8_lossy(&all_text);
        let entries = parse_ps_text(&text);
        ps_n = entries.len();
        if !entries.is_empty() {
            let ev = ps_event(&entries, &o.root);
            match bridge.gateway_mut().ingest(&ev) {
                Ok(ds) => println!(
                    "# ps: n={ps_n} src=console nodes={} deliveries={}",
                    b_nodes(&ev),
                    ds.len()
                ),
                Err(e) => eprintln!("# bridge: không nạp được bảng ps: {e}"),
            }
            for e in &entries {
                println!(
                    "  pid={} state={}{}",
                    e.pid,
                    e.state,
                    if e.suspended { " suspended" } else { "" }
                );
            }
        } else {
            eprintln!("# bridge: không thấy bảng `# shell: ps n=` trong text console");
        }
    }

    let stats: BridgeStats = bridge.stats();
    println!("{}", stats.line());
    let want = o.frames.unwrap_or(1);
    if stats.frames_ok >= want || (o.ps_cmd.is_some() && ps_n > 0) {
        ExitCode::SUCCESS
    } else {
        eprintln!(
            "# bridge: no link (khung hợp lệ={} < cần={}, {} byte, {} ms)",
            stats.frames_ok,
            want,
            stats.bytes,
            started.elapsed().as_millis()
        );
        ExitCode::from(3)
    }
}
