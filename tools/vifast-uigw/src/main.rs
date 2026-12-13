// SPDX-License-Identifier: MIT OR Apache-2.0
//! CLI cho Headless UI Gateway (`serve` / `agent`).
#![forbid(unsafe_code)]

use std::env;
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

mod bridge_cli;
mod hub_cli;

use vifast_uigw::client::GatewayClient;
use vifast_uigw::server::HostedServer;

fn usage() {
    eprintln!(
        "dùng:\n  \
         vifast-uigw serve [--bind 127.0.0.1:8787]\n  \
         vifast-uigw hub [--bind 127.0.0.1:8787] [--serial tcp:HOST:PORT] [--ps-cmd 'ps\\n'] [--log tệp]\n  \
         vifast-uigw agent --addr 127.0.0.1:8787 [--role agent|local|remote] [--id 1] [--tree | --cmd \"ls\"]"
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
