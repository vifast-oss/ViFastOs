// SPDX-License-Identifier: MIT OR Apache-2.0
//! CLI cho Headless UI Gateway (`serve` / `agent`).
#![forbid(unsafe_code)]

use std::env;
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

mod bridge_cli;
mod hub_cli;

use vifast_ui_proto::{Action, Event, Role, Value};
use vifast_uigw::client::GatewayClient;
use vifast_uigw::server::HostedServer;

/// Một dòng mô tả sự kiện semantic (cho `agent --follow`).
fn describe(ev: &Event) -> String {
    match ev {
        Event::Hello { client, actor } => format!("hello client={client} actor={actor:?}"),
        Event::Snapshot { seq, root, nodes } => {
            format!("snapshot seq={seq} root={root} nodes={}", nodes.len())
        }
        Event::Upsert { seq, node } => format!(
            "upsert seq={seq} id={} role={:?} label={:?}",
            node.id, node.role, node.label
        ),
        Event::Remove { seq, id } => format!("remove seq={seq} id={id}"),
        Event::Lease { seq, holder } => format!("lease seq={seq} holder={holder:?}"),
        Event::Ack { action_id, seq } => format!("ack action={action_id} seq={seq}"),
        Event::Rejected { action_id, reason } => {
            format!("rejected action={action_id} reason={reason:?}")
        }
        Event::ConfirmRequest {
            ticket,
            actor,
            summary,
        } => format!("confirm ticket={ticket} actor={actor:?} summary={summary}"),
    }
}

fn usage() {
    eprintln!(
        "dùng:\n  \
         vifast-uigw serve [--bind 127.0.0.1:8787]\n  \
         vifast-uigw hub [--bind 127.0.0.1:8787] [--serial tcp:HOST:PORT] [--ps-cmd 'ps\\n'] [--log tệp]\n  \
         vifast-uigw agent --addr 127.0.0.1:8787 [--role agent|local|remote] [--id 1]\n  \
         [--tree | --cmd \"ls\" | --follow <giây>]"
    );
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        usage();
        return ExitCode::from(2);
    };

    match cmd {
        "bridge" => bridge_cli::run(&args[1..]),
        "hub" => hub_cli::run(&args[1..]),
        "serve" => {
            let mut bind = String::from("127.0.0.1:8787");
            let mut i = 1;
            while i < args.len() {
                if args[i] == "--bind" && i + 1 < args.len() {
                    bind = args[i + 1].clone();
                    i += 2;
                } else {
                    i += 1;
                }
            }
            match HostedServer::start(&bind, 150) {
                Ok(srv) => {
                    println!("vifast-uigw listening on http://{}", srv.addr());
                    loop {
                        thread::sleep(Duration::from_secs(60));
                    }
                }
                Err(e) => {
                    eprintln!("lỗi khởi động server: {e}");
                    ExitCode::from(1)
                }
            }
        }
        "agent" => {
            let mut addr = String::from("127.0.0.1:8787");
            let mut role = String::from("agent");
            let mut id: u32 = 1;
            let mut run_cmd: Option<String> = None;
            let mut show_tree = false;
            let mut follow: Option<u64> = None;
            let mut spam: Option<u64> = None;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--addr" if i + 1 < args.len() => {
                        addr = args[i + 1].clone();
                        i += 2;
                    }
                    "--role" if i + 1 < args.len() => {
                        role = args[i + 1].clone();
                        i += 2;
                    }
                    "--id" if i + 1 < args.len() => {
                        id = args[i + 1].parse().unwrap_or(1);
                        i += 2;
                    }
                    "--cmd" if i + 1 < args.len() => {
                        run_cmd = Some(args[i + 1].clone());
                        i += 2;
                    }
                    "--tree" => {
                        show_tree = true;
                        i += 1;
                    }
                    "--follow" if i + 1 < args.len() => {
                        follow = args[i + 1].parse().ok().or(Some(5));
                        i += 2;
                    }
                    "--spam" if i + 1 < args.len() => {
                        spam = args[i + 1].parse().ok();
                        i += 2;
                    }
                    _ => i += 1,
                }
            }
            let mut cli = match GatewayClient::connect(&addr, &role, id) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("kết nối thất bại: {e}");
                    return ExitCode::from(1);
                }
            };
            if let Err(e) = cli.attach(None) {
                eprintln!("attach lỗi: {e}");
                return ExitCode::from(1);
            }
            if let Some(c) = run_cmd {
                if let Err(e) = cli.request_write() {
                    eprintln!("xin lease lỗi: {e}");
                    return ExitCode::from(1);
                }
                match cli.run_terminal_cmd(&c) {
                    Ok(ev) => println!("kết quả: {ev:?}"),
                    Err(e) => {
                        eprintln!("gửi lệnh lỗi: {e}");
                        return ExitCode::from(1);
                    }
                }
            }
            if let Some(n) = spam {
                // **G4-hosted** — gửi dồn để thấy **scope** chặn thật: gateway có hạn mức
                // `max_actions_per_window` (agent mặc định 30) ⇒ phần vượt bị `Rejected`.
                if let Err(e) = cli.request_write() {
                    eprintln!("spam: xin lease lỗi: {e}");
                }
                if let Some(term) = cli.find_by_role(Role::Terminal) {
                    let mut ok = 0u64;
                    let mut rejected = 0u64;
                    let mut first_reason = String::new();
                    for k in 0..n {
                        let cmd = format!("echo spam-{k}");
                        match cli.call(
                            None,
                            Action::Invoke {
                                node: term,
                                name: String::from("run"),
                                arg: Value::Text(cmd),
                            },
                        ) {
                            Ok(Event::Ack { .. }) => ok += 1,
                            Ok(Event::Rejected { reason, .. }) => {
                                rejected += 1;
                                if first_reason.is_empty() {
                                    first_reason = format!("{reason:?}");
                                }
                            }
                            Ok(_) => ok += 1,
                            Err(e) => {
                                eprintln!("spam dừng: {e}");
                                break;
                            }
                        }
                    }
                    println!(
                        "# spam: sent={n} ok={ok} rejected={rejected} first_reason={first_reason}"
                    );
                } else {
                    eprintln!("spam: không thấy nút Terminal");
                }
            }
            if let Some(secs) = follow {
                let started = Instant::now();
                let span = Duration::from_secs(secs.max(1));
                while started.elapsed() < span {
                    match cli.recv_event() {
                        Ok(ev) => println!("# event: {}", describe(&ev)),
                        Err(e)
                            if matches!(
                                e.kind(),
                                std::io::ErrorKind::WouldBlock
                                    | std::io::ErrorKind::TimedOut
                                    | std::io::ErrorKind::Interrupted
                            ) => {}
                        Err(e) => {
                            eprintln!("dừng theo dõi: {e}");
                            break;
                        }
                    }
                }
            }
            if show_tree || cli.mirror.nodes.is_empty() {
                for n in cli.mirror.sorted_nodes() {
                    println!(
                        "#{:<3} {:?} label={:?} ver={} actions={:?} val={:?}",
                        n.id, n.role, n.label, n.version, n.actions, n.value
                    );
                }
            }
            ExitCode::SUCCESS
        }
        _ => {
            usage();
            ExitCode::from(2)
        }
    }
}
