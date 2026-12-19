// SPDX-License-Identifier: MIT OR Apache-2.0
//! Kiểm thử đầy đủ + bộ mô phỏng đa client tất định cho `vifast-gateway-core`.

use vifast_gateway_core::*;
use vifast_gateway_hosted::*;
use vifast_ui_proto::*;

fn env(action_id: u64, expected_version: Option<u64>, action: Action) -> Envelope {
    Envelope {
        action_id,
        expected_version,
        action,
    }
}

fn gw() -> Gateway<DemoWorkspace> {
    Gateway::new(DemoWorkspace::new(), "ViFastOs", 10, Policy::new(100))
}

#[test]
fn attach_snapshot_and_two_clients_sync() {
    let mut g = gw();
    let (c1, h1) = g.connect(Actor::Local);
    let (c2, h2) = g.connect(Actor::Remote(1));
    assert!(matches!(
        h1.event,
        Event::Hello {
            actor: Actor::Local,
            ..
        }
    ));
    assert!(matches!(
        h2.event,
        Event::Hello {
            actor: Actor::Remote(1),
            ..
        }
    ));

    let mut m1 = ClientMirror::new();
    let mut m2 = ClientMirror::new();
    for d in g.handle_envelope(
        c1,
        env(
            1,
            None,
            Action::Session(SessionOp::Attach { last_seq: None }),
        ),
    ) {
        assert_eq!(d.client, c1);
        assert!(m1.apply(&d.event));
    }
    for d in g.handle_envelope(
        c2,
        env(
            1,
            None,
            Action::Session(SessionOp::Attach { last_seq: None }),
        ),
    ) {
        assert_eq!(d.client, c2);
        assert!(m2.apply(&d.event));
    }
    assert_eq!(m1.sorted_nodes(), g.tree().snapshot());
    assert_eq!(m2.sorted_nodes(), g.tree().snapshot());

    // c1 xin lease rồi chạy `echo xin chao` → cả c1 và c2 hội tụ đúng 100 %
    for d in g.handle_envelope(c1, env(2, None, Action::Session(SessionOp::RequestWrite))) {
        if d.client == c1 {
            assert!(m1.apply(&d.event));
        } else {
            assert!(m2.apply(&d.event));
        }
    }
    let term = g.backend().term_node;
    let ds = g.handle_envelope(
        c1,
        env(
            3,
            None,
            Action::Invoke {
                node: term,
                name: "run".into(),
                arg: Value::Text("echo xin chao".into()),
            },
        ),
    );
    for d in ds {
        if d.client == c1 {
            assert!(m1.apply(&d.event));
        } else if d.client == c2 {
            assert!(m2.apply(&d.event));
        }
    }
    assert_eq!(m1.sorted_nodes(), g.tree().snapshot());
    assert_eq!(m2.sorted_nodes(), g.tree().snapshot());
    assert!(matches!(
        &m2.nodes[&term].value,
        Value::Text(s) if s.contains("xin chao")
    ));
}

#[test]
fn writer_lease_timeout_and_optimistic_version_and_idempotency() {
    let mut g = gw();
    let (c1, _) = g.connect(Actor::Agent(1));
    let (c2, _) = g.connect(Actor::Agent(2));
    g.handle_envelope(
        c1,
        env(
            1,
            None,
            Action::Session(SessionOp::Attach { last_seq: None }),
        ),
    );
    g.handle_envelope(
        c2,
        env(
            1,
            None,
            Action::Session(SessionOp::Attach { last_seq: None }),
        ),
    );

    // Ghi khi chưa có lease ⇒ NoWriteLease
    let term = g.backend().term_node;
    let ds = g.handle_envelope(
        c1,
        env(
            10,
            None,
            Action::Invoke {
                node: term,
                name: "run".into(),
                arg: Value::Text("echo a".into()),
            },
        ),
    );
    assert!(ds.iter().any(|d| matches!(
        d.event,
        Event::Rejected {
            action_id: 10,
            reason: RejectReason::NoWriteLease
        }
    )));

    // c1 lấy lease; c2 xin lúc c1 còn sống ⇒ từ chối
    g.handle_envelope(c1, env(2, None, Action::Session(SessionOp::RequestWrite)));
    assert_eq!(g.lease_holder(), Some((c1, Actor::Agent(1))));
    let ds = g.handle_envelope(c2, env(2, None, Action::Session(SessionOp::RequestWrite)));
    assert!(ds.iter().any(|d| matches!(
        d.event,
        Event::Rejected {
            reason: RejectReason::NoWriteLease,
            ..
        }
    )));

    // Sai expected_version ⇒ VersionMismatch
    let cur_ver = g.tree().get(term).unwrap().version;
    let ds = g.handle_envelope(
        c1,
        env(
            11,
            Some(cur_ver + 99),
            Action::Invoke {
                node: term,
                name: "run".into(),
                arg: Value::Text("echo sai".into()),
            },
        ),
    );
    assert!(ds.iter().any(|d| matches!(
        d.event,
        Event::Rejected {
            action_id: 11,
            reason: RejectReason::VersionMismatch { current }
        } if current == cur_ver
    )));

    // Gửi đúng version + lặp lại cùng action_id=12 ⇒ chỉ chạy backend ĐÚNG 1 LẦN (idempotent)
    let act = env(
        12,
        Some(cur_ver),
        Action::Invoke {
            node: term,
            name: "run".into(),
            arg: Value::Text("echo once-only".into()),
        },
    );
    let ds1 = g.handle_envelope(c1, act.clone());
    assert!(ds1
        .iter()
        .any(|d| matches!(d.event, Event::Ack { action_id: 12, .. })));
    let ver_after = g.tree().get(term).unwrap().version;
    let ds2 = g.handle_envelope(c1, act);
    assert!(ds2
        .iter()
        .any(|d| matches!(d.event, Event::Ack { action_id: 12, .. })));
    assert_eq!(g.tree().get(term).unwrap().version, ver_after);

    // Quá TTL (10 tick) không heartbeat ⇒ thu hồi lease, c2 lấy được
    let expired = g.tick(10);
    assert!(expired
        .iter()
        .any(|d| matches!(d.event, Event::Lease { holder: None, .. })));
    assert_eq!(g.lease_holder(), None);
    g.handle_envelope(c2, env(3, None, Action::Session(SessionOp::RequestWrite)));
    assert_eq!(g.lease_holder(), Some((c2, Actor::Agent(2))));
}

#[test]
fn agent_destructive_requires_local_confirmation_and_cannot_self_approve() {
    let mut g = gw();
    let (local, _) = g.connect(Actor::Local);
    let (agent, _) = g.connect(Actor::Agent(7));
    let (remote, _) = g.connect(Actor::Remote(9));
    g.handle_envelope(
        local,
        env(
            1,
            None,
            Action::Session(SessionOp::Attach { last_seq: None }),
        ),
    );
    g.handle_envelope(
        agent,
        env(
            1,
            None,
            Action::Session(SessionOp::Attach { last_seq: None }),
        ),
    );
    g.handle_envelope(
        remote,
        env(
            1,
            None,
            Action::Session(SessionOp::Attach { last_seq: None }),
        ),
    );

    // Remote mặc định read-only ⇒ cấm RequestWrite
    let ds = g.handle_envelope(
        remote,
        env(2, None, Action::Session(SessionOp::RequestWrite)),
    );
    assert!(ds.iter().any(|d| matches!(
        d.event,
        Event::Rejected {
            reason: RejectReason::Forbidden,
            ..
        }
    )));

    // Agent lấy lease và cố xoá tệp `notes.txt` qua terminal `rm notes.txt`
    g.handle_envelope(
        agent,
        env(2, None, Action::Session(SessionOp::RequestWrite)),
    );
    let term = g.backend().term_node;
    let ds = g.handle_envelope(
        agent,
        env(
            3,
            None,
            Action::Invoke {
                node: term,
                name: "run".into(),
                arg: Value::Text("rm notes.txt".into()),
            },
        ),
    );
    let ticket = ds
        .iter()
        .find_map(|d| match d.event {
            Event::Rejected {
                reason: RejectReason::NeedsConfirmation { ticket },
                ..
            } => Some(ticket),
            _ => None,
        })
        .expect("phải yêu cầu xác nhận");
    assert!(ds.iter().any(|d| d.client == local
        && matches!(d.event, Event::ConfirmRequest { ticket: t, .. } if t == ticket)));

    // Agent cố TỰ DUYỆT phiếu của mình ⇒ Forbidden!
    let self_approve = g.handle_envelope(
        agent,
        env(
            4,
            None,
            Action::Session(SessionOp::Confirm {
                ticket,
                approve: true,
            }),
        ),
    );
    assert!(self_approve.iter().any(|d| matches!(
        d.event,
        Event::Rejected {
            reason: RejectReason::Forbidden,
            ..
        }
    )));
    // Tệp vẫn còn nguyên!
    let files_before = g
        .tree()
        .get(g.backend().files_list_node)
        .unwrap()
        .children
        .len();
    assert_eq!(files_before, 2);

    // Local duyệt phiếu ⇒ tệp mới bị xoá & có bản ghi AuditOutcome::Confirmed
    let approved = g.handle_envelope(
        local,
        env(
            5,
            None,
            Action::Session(SessionOp::Confirm {
                ticket,
                approve: true,
            }),
        ),
    );
    assert!(approved
        .iter()
        .any(|d| d.client == agent && matches!(d.event, Event::Ack { action_id: 3, .. })));
    let files_after = g
        .tree()
        .get(g.backend().files_list_node)
        .unwrap()
        .children
        .len();
    assert_eq!(files_after, 1);
    assert!(g
        .policy()
        .audit_log()
        .iter()
        .any(|e| e.outcome == AuditOutcome::Confirmed(ticket)));
}

#[test]
fn agent_composed_shell_commands_require_confirmation() {
    let mut g = gw();
    let (local, _) = g.connect(Actor::Local);
    let (agent, _) = g.connect(Actor::Agent(7));
    g.handle_envelope(
        local,
        env(
            1,
            None,
            Action::Session(SessionOp::Attach { last_seq: None }),
        ),
    );
    g.handle_envelope(
        agent,
        env(
            1,
            None,
            Action::Session(SessionOp::Attach { last_seq: None }),
        ),
    );
    g.handle_envelope(
        agent,
        env(2, None, Action::Session(SessionOp::RequestWrite)),
    );
    let term = g.backend().term_node;
    let run = |cmd: &str| Action::Invoke {
        node: term,
        name: String::from("run"),
        arg: Value::Text(String::from(cmd)),
    };

    // Ca dương: lệnh lành đơn giản vẫn `Allow` ⇒ chạy thật, có Ack, không hỏi xác nhận.
    let ds = g.handle_envelope(agent, env(3, None, run("echo hi")));
    assert!(
        ds.iter()
            .any(|d| d.client == agent && matches!(d.event, Event::Ack { action_id: 3, .. })),
        "lệnh lành `echo hi` phải được phép chạy ngay: {ds:?}"
    );
    assert!(
        !ds.iter().any(|d| matches!(
            d.event,
            Event::Rejected {
                reason: RejectReason::NeedsConfirmation { .. },
                ..
            } | Event::ConfirmRequest { .. }
        )),
        "lệnh lành không được đòi xác nhận: {ds:?}"
    );

    // Ca lách policy: verb phá huỷ nằm sau `;`, `&&`, trong `sh -c '...'`, sau newline/backtick/
    // `$()`, sau pipe hoặc kèm chuyển hướng ⇒ đều phải chờ `Local` xác nhận và gửi ConfirmRequest.
    for (i, cmd) in [
        "rm notes.txt",
        "echo hi; rm notes.txt",
        "ls && rm x",
        "sh -c 'rm x'",
        "echo hi\nrm notes.txt",
        "echo `rm x`",
        "echo $(rm x)",
        "ls | rm x",
        "echo ok > /hello.elf",
        "cat < /etc/passwd",
    ]
    .into_iter()
    .enumerate()
    {
        let aid = 10 + i as u64;
        let ds = g.handle_envelope(agent, env(aid, None, run(cmd)));
        let ticket = ds
            .iter()
            .find_map(|d| match &d.event {
                Event::Rejected {
                    action_id,
                    reason: RejectReason::NeedsConfirmation { ticket },
                } if *action_id == aid => Some(*ticket),
                _ => None,
            })
            .unwrap_or_else(|| panic!("agent run `{cmd}` phải cần xác nhận: {ds:?}"));
        assert!(
            ds.iter().any(|d| d.client == local
                && matches!(&d.event, Event::ConfirmRequest { ticket: t, .. } if *t == ticket)),
            "Local phải nhận ConfirmRequest cho `{cmd}`"
        );
    }

    // Chưa duyệt phiếu nào ⇒ chưa lệnh phá huỷ nào chạy: `notes.txt` còn nguyên.
    assert_eq!(
        g.tree()
            .get(g.backend().files_list_node)
            .unwrap()
            .children
            .len(),
        2,
        "lệnh chờ xác nhận không được xoá tệp"
    );

    // `Local` không bị siết: policy vẫn `Allow` ngay cả với chuỗi ghép lệnh.
    assert_eq!(
        g.policy()
            .evaluate(Actor::Local, Role::Terminal, &run("echo hi; rm notes.txt")),
        Decision::Allow
    );
}

#[test]
fn reconnect_delta_vs_snapshot_fallback() {
    let mut g = gw();
    let (c1, _) = g.connect(Actor::Local);
    let (c2, _) = g.connect(Actor::Remote(1));
    let mut m2 = ClientMirror::new();
    g.handle_envelope(
        c1,
        env(
            1,
            None,
            Action::Session(SessionOp::Attach { last_seq: None }),
        ),
    );
    g.handle_envelope(c1, env(2, None, Action::Session(SessionOp::RequestWrite)));
    for d in g.handle_envelope(
        c2,
        env(
            1,
            None,
            Action::Session(SessionOp::Attach { last_seq: None }),
        ),
    ) {
        assert!(m2.apply(&d.event));
    }
    let last = m2.seq;
    // c2 detach trong khi c1 chạy 3 lệnh
    g.handle_envelope(c2, env(2, None, Action::Session(SessionOp::Detach)));
    let term = g.backend().term_node;
    for i in 0..3u64 {
        g.handle_envelope(
            c1,
            env(
                10 + i,
                None,
                Action::Invoke {
                    node: term,
                    name: "run".into(),
                    arg: Value::Text(format!("echo msg-{i}")),
                },
            ),
        );
    }
    // c2 reconnect với last_seq ⇒ nhận DELTA (không phải Snapshot) và khớp 100 %
    let reconn = g.handle_envelope(
        c2,
        env(
            3,
            None,
            Action::Session(SessionOp::Attach {
                last_seq: Some(last),
            }),
        ),
    );
    assert!(!reconn
        .iter()
        .any(|d| matches!(d.event, Event::Snapshot { .. })));
    for d in reconn {
        assert!(m2.apply(&d.event));
    }
    assert_eq!(m2.sorted_nodes(), g.tree().snapshot());

    // Detach và bơm quá MAX_EVENT_LOG sự kiện ⇒ reconnect phải tự fallback sang Snapshot
    let old_seq = m2.seq;
    g.handle_envelope(c2, env(4, None, Action::Session(SessionOp::Detach)));
    for i in 0..(MAX_EVENT_LOG as u64 + 10) {
        g.handle_envelope(
            c1,
            env(
                100 + i,
                None,
                Action::Invoke {
                    node: term,
                    name: "run".into(),
                    arg: Value::Text(format!("echo flood-{i}")),
                },
            ),
        );
    }
    let fallback = g.handle_envelope(
        c2,
        env(
            5,
            None,
            Action::Session(SessionOp::Attach {
                last_seq: Some(old_seq),
            }),
        ),
    );
    assert!(fallback
        .iter()
        .any(|d| matches!(d.event, Event::Snapshot { .. })));
    for d in fallback {
        assert!(m2.apply(&d.event));
    }
    assert_eq!(m2.sorted_nodes(), g.tree().snapshot());
}

/// Bộ mô phỏng đa client tất định (seed cố định): 4 client (Local, Remote RO, Remote Ctrl, Agent)
/// thực hiện 500 bước ngẫu nhiên (attach/detach/reconnect/lease/tick/write/confirm). Bất biến:
/// (1) cây luôn thoả `check_invariants()`, (2) mọi client đang gắn hội tụ chính xác về `tree.snapshot()`.
#[test]
fn deterministic_multi_client_simulation_invariants() {
    let mut pol = Policy::new(50);
    pol.set_scope(Actor::Remote(2), ActorScope::remote_control());
    let mut g = Gateway::new(DemoWorkspace::new(), "Sim", 15, pol);

    let actors = [
        Actor::Local,
        Actor::Remote(1),
        Actor::Remote(2),
        Actor::Agent(1),
    ];
    let mut ids = Vec::new();
    let mut mirrors = Vec::new();
    let mut attached = vec![false; actors.len()];
    let mut next_aid = vec![1u64; actors.len()];
    for &a in &actors {
        let (cid, _) = g.connect(a);
        ids.push(cid);
        mirrors.push(ClientMirror::new());
    }

    let mut s: u64 = 0x51a7_cafe_1234_5678;
    let mut rnd = move || {
        s = s
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (s >> 32) as usize
    };
    let mut pending_tickets: Vec<u64> = Vec::new();

    for step in 0..500u64 {
        let ds = g.tick(step);
        for d in ds {
            if let Some(idx) = ids.iter().position(|&x| x == d.client) {
                assert!(mirrors[idx].apply(&d.event), "hở seq ở tick {step}");
            }
        }
        let idx = rnd() % actors.len();
        let cid = ids[idx];
        let aid = next_aid[idx];
        next_aid[idx] += 1;

        let op = rnd() % 7;
        let action = match op {
            0 => {
                attached[idx] = true;
                let ls = if mirrors[idx].seq > 0 {
                    Some(mirrors[idx].seq)
                } else {
                    None
                };
                Action::Session(SessionOp::Attach { last_seq: ls })
            }
            1 => {
                attached[idx] = false;
                Action::Session(SessionOp::Detach)
            }
            2 => Action::Session(SessionOp::RequestWrite),
            3 => Action::Session(SessionOp::ReleaseWrite),
            4 => Action::Invoke {
                node: g.backend().term_node,
                name: "run".into(),
                arg: Value::Text(format!("echo s{step}")),
            },
            5 => Action::Invoke {
                node: g.backend().files_list_node,
                name: "create".into(),
                arg: Value::Text(format!("f{step}.txt")),
            },
            _ => {
                if idx == 0 && !pending_tickets.is_empty() {
                    let t = pending_tickets.remove(0);
                    Action::Session(SessionOp::Confirm {
                        ticket: t,
                        approve: step % 2 == 0,
                    })
                } else {
                    Action::Invoke {
                        node: g.backend().term_node,
                        name: "run".into(),
                        arg: Value::Text(format!("rm f{}.txt", step.saturating_sub(1))),
                    }
                }
            }
        };

        let ds = g.handle_envelope(cid, env(aid, None, action));
        for d in ds {
            if let Event::ConfirmRequest { ticket, .. } = d.event {
                if !pending_tickets.contains(&ticket) {
                    pending_tickets.push(ticket);
                }
            }
            if let Some(j) = ids.iter().position(|&x| x == d.client) {
                assert!(mirrors[j].apply(&d.event), "hở seq ở bước {step}");
            }
        }
        assert_eq!(g.tree().check_invariants(), Ok(()));
    }

    let truth = g.tree().snapshot();
    let mut checked = 0usize;
    for i in 0..actors.len() {
        if attached[i] {
            assert_eq!(mirrors[i].sorted_nodes(), truth, "mirror {i} lệch state");
            checked += 1;
        }
    }
    assert!(checked > 0 || !truth.is_empty());
    assert!(!g.policy().audit_log().is_empty());
}

#[test]
fn hai_client_local_cung_action_id_deu_chay() {
    let mut g = gw();
    let terminal = g
        .tree()
        .snapshot()
        .into_iter()
        .find(|n| n.role == Role::Terminal)
        .expect("demo có Terminal");

    let (c1, _) = g.connect(Actor::Local);
    let (c2, _) = g.connect(Actor::Local);
    for (client, id) in [(c1, 1), (c2, 1)] {
        g.handle_envelope(
            client,
            env(
                id,
                None,
                Action::Session(SessionOp::Attach { last_seq: None }),
            ),
        );
    }

    // Client 1: lease + chạy lệnh (action_id 2, 3).
    g.handle_envelope(c1, env(2, None, Action::Session(SessionOp::RequestWrite)));
    g.handle_envelope(
        c1,
        env(
            3,
            None,
            Action::Invoke {
                node: terminal.id,
                name: String::from("run"),
                arg: Value::Text(String::from("echo a")),
            },
        ),
    );
    g.handle_envelope(c1, env(4, None, Action::Session(SessionOp::ReleaseWrite)));

    // Client 2: **cùng** action_id 2, 3 — trước đây bị coi là "gửi lại" của client 1 ⇒ Ack mà không chạy.
    g.handle_envelope(c2, env(2, None, Action::Session(SessionOp::RequestWrite)));
    g.handle_envelope(
        c2,
        env(
            3,
            None,
            Action::Invoke {
                node: terminal.id,
                name: String::from("run"),
                arg: Value::Text(String::from("echo b")),
            },
        ),
    );
    let text = g
        .tree()
        .snapshot()
        .into_iter()
        .find(|n| n.id == terminal.id)
        .map(|n| match n.value {
            Value::Text(t) => t,
            _ => String::new(),
        })
        .unwrap_or_default();
    assert!(text.contains("echo a"), "client 1 phải chạy: {text}");
    assert!(
        text.contains("echo b"),
        "client 2 cùng action_id **vẫn** phải chạy (khoá khử trùng lặp theo client): {text}"
    );

    // Cùng client gửi lại đúng action 3 ⇒ phải là replay (không chạy lần hai).
    let before = text.matches("echo b").count();
    g.handle_envelope(
        c2,
        env(
            3,
            None,
            Action::Invoke {
                node: terminal.id,
                name: String::from("run"),
                arg: Value::Text(String::from("echo b")),
            },
        ),
    );
    let after = g
        .tree()
        .snapshot()
        .into_iter()
        .find(|n| n.id == terminal.id)
        .map(|n| match n.value {
            Value::Text(t) => t.matches("echo b").count(),
            _ => 0,
        })
        .unwrap_or_default();
    assert_eq!(before, after, "gửi lại cùng client phải là replay");
}

#[test]
fn disconnect_don_gian_xoa_cache_khu_trung_lap_cua_ket_noi() {
    let mut g = gw();
    let (c1, _) = g.connect(Actor::Local);
    let (c2, _) = g.connect(Actor::Local);
    for (client, id) in [(c1, 1), (c2, 1)] {
        g.handle_envelope(
            client,
            env(
                id,
                None,
                Action::Session(SessionOp::Attach { last_seq: None }),
            ),
        );
    }
    g.handle_envelope(c1, env(2, None, Action::Session(SessionOp::RequestWrite)));
    let terminal = g
        .tree()
        .snapshot()
        .into_iter()
        .find(|n| n.role == Role::Terminal)
        .expect("Terminal");
    g.handle_envelope(
        c1,
        env(
            3,
            None,
            Action::Invoke {
                node: terminal.id,
                name: String::from("run"),
                arg: Value::Text(String::from("echo a")),
            },
        ),
    );
    assert!(g.dedupe_len() >= 1, "phải có cache của client 1");
    let before = g.dedupe_len();
    g.disconnect(c1);
    assert_eq!(
        g.dedupe_len(),
        before - 1,
        "disconnect phải dọn cache của đúng kết nối đó, không đụng client khác"
    );
}
