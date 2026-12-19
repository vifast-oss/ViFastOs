// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-741`** — đường `Files (guest)` có cấu trúc: khi workspace có `FsSink`, mọi thao tác của
//! File Manager (`open` thư mục/tệp, `save`, `rename`, `delete`, `up`, `mkdir`, `create`) gửi
//! `FsRequest` tới lớp fs.vidl thay vì dựng lệnh shell (`cd`/`ls`/`cat`/`write`/`mv`/`rm`) và
//! **không** gửi gì qua `CommandSink`. Không có `FsSink` ⇒ đường shell cũ giữ nguyên (KT-822).
//!
//! Also covers: response ingestion through `ingest_guest_fs_listing` / `ingest_guest_fs_content`
//! updates the Files window for a second client.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use vifast_gateway_core::{FsRequest, FsSink};
use vifast_gateway_hosted::CommandSink;
use vifast_ui_proto::{Action, Event, Value};
use vifast_uigw::bridge::FsEntry;
use vifast_uigw::client::GatewayClient;
use vifast_uigw::server::HostedServer;

type FsLog = Arc<Mutex<Vec<FsRequest>>>;
type CmdLog = Arc<Mutex<Vec<String>>>;

struct FsCollector(FsLog);

impl FsSink for FsCollector {
    fn send_fs(&mut self, req: FsRequest) {
        self.0.lock().expect("khoá fs").push(req);
    }
}

struct CmdCollector(CmdLog);

impl CommandSink for CmdCollector {
    fn send_command(&mut self, cmd: &str) {
        self.0.lock().expect("khoá cmd").push(String::from(cmd));
    }
}

fn entry(kind: char, name: &str) -> FsEntry {
    FsEntry {
        kind,
        name: String::from(name),
    }
}

fn start() -> (HostedServer, FsLog, CmdLog) {
    let srv = HostedServer::start_live("127.0.0.1:0", 100).expect("server live");
    let fs = Arc::new(Mutex::new(Vec::<FsRequest>::new()));
    let cmds = Arc::new(Mutex::new(Vec::<String>::new()));
    srv.set_fs_sink(Box::new(FsCollector(Arc::clone(&fs))));
    srv.set_command_sink(Box::new(CmdCollector(Arc::clone(&cmds))));
    (srv, fs, cmds)
}

fn local(addr: &str) -> GatewayClient {
    let mut cli = GatewayClient::connect(addr, "local", 0).expect("client local");
    cli.attach(None).expect("attach");
    cli.request_write().expect("lease");
    cli
}

fn find_node(cli: &GatewayClient, label: &str) -> vifast_ui_proto::Node {
    cli.mirror
        .sorted_nodes()
        .into_iter()
        .find(|n| n.label.as_deref() == Some(label))
        .unwrap_or_else(|| {
            let all: Vec<_> = cli
                .mirror
                .sorted_nodes()
                .into_iter()
                .filter_map(|n| n.label)
                .collect();
            panic!("không thấy node `{label}` trong cây: {all:?}")
        })
}

fn invoke(cli: &mut GatewayClient, node: u32, name: &str, arg: Value) -> Event {
    cli.call(
        None,
        Action::Invoke {
            node,
            name: String::from(name),
            arg,
        },
    )
    .expect("gửi invoke")
}

fn take_fs(fs: &FsLog) -> Vec<FsRequest> {
    core::mem::take(&mut *fs.lock().expect("khoá fs"))
}

fn assert_no_cmd(cmds: &CmdLog) {
    let got = cmds.lock().expect("khoá cmd").clone();
    assert!(
        got.is_empty(),
        "đường fs có cấu trúc KHÔNG được gửi lệnh shell, nhưng đã gửi: {got:?}"
    );
}

/// Nhận sự kiện tới khi mirror có node nhãn `label` (hoặc hết hạn `secs`).
fn drain_until_label(cli: &mut GatewayClient, label: &str, secs: u64) -> bool {
    let started = Instant::now();
    loop {
        if cli
            .mirror
            .sorted_nodes()
            .iter()
            .any(|n| n.label.as_deref() == Some(label))
        {
            return true;
        }
        if started.elapsed() > Duration::from_secs(secs) {
            return false;
        }
        if cli.recv_event().is_err() {
            break;
        }
    }
    cli.mirror
        .sorted_nodes()
        .iter()
        .any(|n| n.label.as_deref() == Some(label))
}

/// (1) Mở thư mục ⇒ `FsRequest::List`, mở tệp ⇒ `FsRequest::Read`; không `cd`/`ls`/`cat` shell.
/// Trên mã cũ: không có `FsSink` nên gửi `cd /sub` + `ls` / `cat /a.txt` ⇒ ĐỎ.
#[test]
fn open_thu_muc_va_tep_di_duong_fs_co_cau_truc() {
    let (srv, fs, cmds) = start();
    let entries = [entry('f', "a.txt"), entry('d', "sub")];
    assert_eq!(srv.ingest_guest_files(&entries), 2);
    let addr = srv.addr().to_string();
    let mut cli = local(&addr);

    let dir = find_node(&cli, "d sub");
    let ev = invoke(&mut cli, dir.id, "open", Value::None);
    assert!(matches!(ev, Event::Ack { .. }), "open thư mục: {ev:?}");
    assert_eq!(
        take_fs(&fs),
        vec![FsRequest::List {
            path: String::from("/sub")
        }]
    );
    assert_no_cmd(&cmds);

    let file = find_node(&cli, "f a.txt");
    let ev = invoke(&mut cli, file.id, "open", Value::None);
    assert!(matches!(ev, Event::Ack { .. }), "open tệp: {ev:?}");
    assert_eq!(
        take_fs(&fs),
        vec![FsRequest::Read {
            path: String::from("/a.txt")
        }]
    );
    assert_no_cmd(&cmds);
}

/// (2) `save` nội dung dài > 64 byte + có `\n`: đường fs có cấu trúc **nhận** (fs.vidl ghi byte
/// bất kỳ) và gửi `Write` + `List`; mã cũ fail-closed vì `MAX_LINE = 64` của shell ⇒ ĐỎ.
#[test]
fn save_noi_dung_dai_xuong_dong_qua_fs_khong_bi_gioi_han_shell() {
    let (srv, fs, cmds) = start();
    assert_eq!(srv.ingest_guest_files(&[entry('f', "a.txt")]), 1);
    let addr = srv.addr().to_string();
    let mut cli = local(&addr);
    let file = find_node(&cli, "f a.txt");
    let content = "dòng 1 tiếng Việt\n".repeat(6);
    assert!(content.len() > 64);
    let ev = invoke(&mut cli, file.id, "save", Value::Text(content.clone()));
    assert!(
        matches!(ev, Event::Ack { .. }),
        "save qua fs có cấu trúc phải Ack, nhận: {ev:?}"
    );
    assert_eq!(
        take_fs(&fs),
        vec![
            FsRequest::Write {
                path: String::from("/a.txt"),
                data: content,
            },
            FsRequest::List {
                path: String::from("/")
            }
        ]
    );
    assert_no_cmd(&cmds);
}

/// (3) `up`/`mkdir`/`create`/`rename`/`delete` đều đi `FsRequest` + refresh `List`; không shell.
#[test]
fn thao_tac_list_va_muc_dung_fs_co_cau_truc() {
    let (srv, fs, cmds) = start();
    srv.ingest_guest_cwd("/sub");
    assert_eq!(
        srv.ingest_guest_files(&[entry('f', "x.txt"), entry('d', "inner")]),
        2
    );
    let addr = srv.addr().to_string();
    let mut cli = local(&addr);

    let list = cli
        .mirror
        .sorted_nodes()
        .into_iter()
        .find(|n| n.role == vifast_ui_proto::Role::List && n.label.as_deref() == Some("/sub"))
        .expect("List của Files (guest)");

    // up → List("/")
    assert!(matches!(
        invoke(&mut cli, list.id, "up", Value::None),
        Event::Ack { .. }
    ));
    assert_eq!(
        take_fs(&fs),
        vec![FsRequest::List {
            path: String::from("/")
        }]
    );

    // mkdir → Mkdir + List(cwd)
    assert!(matches!(
        invoke(
            &mut cli,
            list.id,
            "mkdir",
            Value::Text(String::from("newdir"))
        ),
        Event::Ack { .. }
    ));
    assert_eq!(
        take_fs(&fs),
        vec![
            FsRequest::Mkdir {
                path: String::from("/sub/newdir")
            },
            FsRequest::List {
                path: String::from("/sub")
            }
        ]
    );

    // create → Write + List(cwd)
    assert!(matches!(
        invoke(
            &mut cli,
            list.id,
            "create",
            Value::Text(String::from("new.txt\nhello"))
        ),
        Event::Ack { .. }
    ));
    assert_eq!(
        take_fs(&fs),
        vec![
            FsRequest::Write {
                path: String::from("/sub/new.txt"),
                data: String::from("hello"),
            },
            FsRequest::List {
                path: String::from("/sub")
            }
        ]
    );

    // rename trên mục tệp → Rename + List(cwd)
    let file = find_node(&cli, "f x.txt");
    assert!(matches!(
        invoke(
            &mut cli,
            file.id,
            "rename",
            Value::Text(String::from("y.txt"))
        ),
        Event::Ack { .. }
    ));
    assert_eq!(
        take_fs(&fs),
        vec![
            FsRequest::Rename {
                from: String::from("/sub/x.txt"),
                to: String::from("/sub/y.txt"),
            },
            FsRequest::List {
                path: String::from("/sub")
            }
        ]
    );

    // delete trên mục tệp → Remove + List(cwd) và nút bị gỡ khỏi cây.
    assert!(matches!(
        invoke(&mut cli, file.id, "delete", Value::None),
        Event::Ack { .. }
    ));
    assert_eq!(
        take_fs(&fs),
        vec![
            FsRequest::Remove {
                path: String::from("/sub/x.txt")
            },
            FsRequest::List {
                path: String::from("/sub")
            }
        ]
    );
    assert_no_cmd(&cmds);
}

/// (4) Kết quả fs có cấu trúc (`ingest_guest_fs_listing` / `ingest_guest_fs_content`) tới được
/// client thứ hai: Files(guest) + Preview đúng dữ liệu fssrv trả về.
#[test]
fn ket_qua_fs_co_cau_truc_cap_nhat_cay_cho_client_khac() {
    let (srv, _fs, _cmds) = start();
    assert_eq!(
        srv.ingest_guest_fs_listing("/sub", &[entry('f', "b.txt")]),
        1
    );
    assert_eq!(
        srv.ingest_guest_fs_content("/sub/b.txt", b"noi dung tu fssrv"),
        1
    );
    let addr = srv.addr().to_string();
    let mut cli = GatewayClient::connect(&addr, "remote", 2).expect("client remote");
    cli.attach(None).expect("attach");
    let file = find_node(&cli, "f b.txt");
    assert_eq!(file.value, Value::Text(String::from("/sub/b.txt")));
    let preview = cli
        .mirror
        .sorted_nodes()
        .into_iter()
        .find(|n| {
            n.label
                .as_deref()
                .is_some_and(|l| l.starts_with("Preview:"))
        })
        .expect("nút Preview");
    assert_eq!(preview.label.as_deref(), Some("Preview: /sub/b.txt"));
    assert_eq!(
        preview.value,
        Value::Text(String::from("noi dung tu fssrv"))
    );
}

/// (5) Không có `FsSink` (hub mặc định tới khi guest có adapter fs.vidl) ⇒ đường shell cũ giữ
/// nguyên: `open` thư mục vẫn gửi `cd` + `ls`. Không hồi quy U1 (`KT-822`).
#[test]
fn khong_co_fs_sink_thi_duong_shell_cu_giu_nguyen() {
    let srv = HostedServer::start_live("127.0.0.1:0", 100).expect("server live");
    let cmds = Arc::new(Mutex::new(Vec::<String>::new()));
    srv.set_command_sink(Box::new(CmdCollector(Arc::clone(&cmds))));
    assert_eq!(srv.ingest_guest_files(&[entry('d', "sub")]), 1);
    let addr = srv.addr().to_string();
    let mut cli = local(&addr);
    let dir = find_node(&cli, "d sub");
    assert!(matches!(
        invoke(&mut cli, dir.id, "open", Value::None),
        Event::Ack { .. }
    ));
    let got = cmds.lock().expect("khoá cmd").clone();
    assert_eq!(got, vec![String::from("cd /sub"), String::from("ls")]);
}

/// (6) Hai client (Local + Remote) cùng thấy danh sách tệp cập nhật từ đường fs có cấu trúc:
/// `ingest_guest_fs_listing` đổi cây ⇒ **cả hai** mirror nhận `Upsert`/`Remove`, không client nào
/// cần làm mới thủ công; thêm tệp mới cũng tới cả hai.
#[test]
fn hai_client_dong_bo_danh_sach_tep_tu_fs_co_cau_truc() {
    let (srv, _fs, _cmds) = start();
    let addr = srv.addr().to_string();
    let mut a = local(&addr);
    let mut b = GatewayClient::connect(&addr, "remote", 21).expect("client remote");
    b.attach(None).expect("attach B");

    assert_eq!(srv.ingest_guest_fs_listing("/", &[entry('f', "a.txt")]), 1);
    assert!(
        drain_until_label(&mut a, "f a.txt", 10),
        "A không thấy f a.txt"
    );
    assert!(
        drain_until_label(&mut b, "f a.txt", 10),
        "B không thấy f a.txt"
    );

    assert_eq!(
        srv.ingest_guest_fs_listing("/", &[entry('f', "a.txt"), entry('f', "b.txt")]),
        2
    );
    assert!(
        drain_until_label(&mut a, "f b.txt", 10),
        "A không thấy f b.txt"
    );
    assert!(
        drain_until_label(&mut b, "f b.txt", 10),
        "B không thấy f b.txt"
    );
}

// ---------------------------------------------------------------------------
// **`KT-741` guest (`DM-16`)** — `FsReplyParser`: reply text của `fsbridge` trong ảnh
// QEMU (`# fsreply/# fsentry/# fsdata/# fsend`, xem `user/programs/fsbridge_qemu.rs`)
// → `FsReply` để hub gọi `ingest_guest_fs_listing/content`. Đỏ-trước: parser chưa có.
// ---------------------------------------------------------------------------

#[test]
fn fs_reply_parser_listing_chunked() {
    use vifast_uigw::bridge::{FsReply, FsReplyParser};
    let mut p = FsReplyParser::new();
    let mut out = Vec::new();
    // Chia giữa dòng để kiểm bộ đệm theo dòng (serial chunk biên tuỳ ý).
    p.push_text(
        b"# fsreply op=list path=/ ok=1\n# fsentry f 12 7 README\n# fse",
        &mut out,
    );
    assert!(out.is_empty(), "chưa đủ # fsend thì chưa phát");
    p.push_text(b"ntry d 0 9 docs\n# fsend\n", &mut out);
    assert_eq!(
        out,
        vec![FsReply::Listing {
            path: String::from("/"),
            entries: vec![entry('f', "README"), entry('d', "docs")],
        }]
    );
}

#[test]
fn fs_reply_parser_read_hex_and_err() {
    use vifast_uigw::bridge::{FsReply, FsReplyParser};
    let mut p = FsReplyParser::new();
    let mut out = Vec::new();
    p.push_text(
        b"junk khong lien quan\nshell> # fsreply op=read path=/README ok=1 bytes=5\n\
          # fsdata 68656c6c6f\n# fsend\n\
          # fsreply op=list err=NotFound\n# fsend\n",
        &mut out,
    );
    assert_eq!(
        out,
        vec![
            FsReply::Content {
                path: String::from("/README"),
                data: b"hello".to_vec(),
            },
            FsReply::Done {
                op: String::from("list"),
                ok: false,
            },
        ]
    );
}
