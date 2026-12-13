// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-739f`** — khung `Snapshot` do **shell U-mode** phát ra (`user/programs/shell.rs`,
//! `emit_ps_snapshot`) phải **giống byte-for-byte** khung do encoder chuẩn
//! (`vifast_ui_proto::encode_event`) sinh ra.
//!
//! Vì sao có test này: shell **không** link được `vifast-ui-proto` (ảnh U-mode không có allocator và
//! `build.rs` chỉ biên dịch shim + chương trình), nên nó ghi tay đúng khuôn trong `msg.rs`. Bản ghi
//! tay đó là một **cài đặt thứ hai** của cùng khuôn ⇒ phải có phép so sánh với bản chuẩn. Không có
//! test này thì lệch một byte chỉ lộ ra ở QEMU (bridge báo `frames_bad`), muộn và khó lần.
//!
//! Hàm `ref_frame` dưới đây là **bản chép nguyên văn** thuật toán của `emit_ps_snapshot`; sửa bên
//! shell thì phải sửa cả đây — và QEMU (`test/boot/product-riscv64.sh` + bridge replay) là chốt
//! cuối cho đường thật.

use vifast_ui_proto::{encode_event, frame, Event, Node, NodeId, Role, Value};

const RAW: usize = 448;
const WIRE: usize = RAW + RAW / 254 + 4;

fn uv_put(out: &mut [u8], pos: &mut usize, mut v: u64) -> bool {
    loop {
        let b = (v & 0x7F) as u8;
        v >>= 7;
        if *pos >= out.len() {
            return false;
        }
        if v == 0 {
            out[*pos] = b;
            *pos += 1;
            return true;
        }
        out[*pos] = b | 0x80;
        *pos += 1;
    }
}

fn raw_put(out: &mut [u8], pos: &mut usize, bytes: &[u8]) -> bool {
    if *pos + bytes.len() > out.len() {
        return false;
    }
    out[*pos..*pos + bytes.len()].copy_from_slice(bytes);
    *pos += bytes.len();
    true
}

fn str_put(out: &mut [u8], pos: &mut usize, s: &[u8]) -> bool {
    uv_put(out, pos, s.len() as u64) && raw_put(out, pos, s)
}

fn dec_put(out: &mut [u8], pos: &mut usize, mut v: u64) -> bool {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    if v == 0 {
        i -= 1;
        buf[i] = b'0';
    }
    while v > 0 {
        i -= 1;
        buf[i] = b'0' + (v % 10) as u8;
        v /= 10;
    }
    raw_put(out, pos, &buf[i..])
}

fn state_name(code: u64) -> &'static [u8] {
    match code {
        0 => b"Inactive",
        1 => b"Ready",
        2 => b"Running",
        3 => b"BlockedOnSend",
        4 => b"BlockedOnRecv",
        5 => b"BlockedOnReply",
        6 => b"BlockedOnNotification",
        7 => b"BlockedOnAddress",
        8 => b"Sleeping",
        9 => b"Stopping",
        10 => b"Dead",
        _ => b"Unknown",
    }
}

/// Bản chép thuật toán `emit_ps_snapshot` của shell: trả **cả khung** (`0x00 … 0x00`).
fn ref_frame(list: &[u64], count: usize) -> Vec<u8> {
    let mut raw = [0u8; RAW];
    let mut p = 0usize;
    let mut ok = uv_put(&mut raw, &mut p, 1)
        && raw_put(&mut raw, &mut p, &[1])
        && uv_put(&mut raw, &mut p, 0)
        && uv_put(&mut raw, &mut p, 1)
        && uv_put(&mut raw, &mut p, (count + 1) as u64)
        && uv_put(&mut raw, &mut p, 1)
        && raw_put(&mut raw, &mut p, &[0])
        && uv_put(&mut raw, &mut p, 0)
        && raw_put(&mut raw, &mut p, &[1])
        && str_put(&mut raw, &mut p, b"ViFastOs Guest")
        && raw_put(&mut raw, &mut p, &[0])
        && uv_put(&mut raw, &mut p, 0)
        && uv_put(&mut raw, &mut p, 1)
        && uv_put(&mut raw, &mut p, count as u64);
    let mut i = 0usize;
    while ok && i < count {
        ok = uv_put(&mut raw, &mut p, (i + 2) as u64);
        i += 1;
    }
    ok = ok && uv_put(&mut raw, &mut p, 1);
    for (idx, entry) in list.iter().take(count).enumerate() {
        let pid = entry >> 5;
        let state = (entry >> 1) & 0x0F;
        let mut label = [0u8; 64];
        let mut lp = 0usize;
        let mut lok = raw_put(&mut label, &mut lp, b"pid=")
            && dec_put(&mut label, &mut lp, pid)
            && raw_put(&mut label, &mut lp, b" state=")
            && raw_put(&mut label, &mut lp, state_name(state));
        if entry & 1 != 0 {
            lok = lok && raw_put(&mut label, &mut lp, b" suspended");
        }
        ok = ok
            && lok
            && uv_put(&mut raw, &mut p, (idx + 2) as u64)
            && raw_put(&mut raw, &mut p, &[1])
            && uv_put(&mut raw, &mut p, 1)
            && uv_put(&mut raw, &mut p, 4)
            && raw_put(&mut raw, &mut p, &[1])
            && str_put(&mut raw, &mut p, &label[..lp])
            && raw_put(&mut raw, &mut p, &[2])
            && uv_put(&mut raw, &mut p, pid << 1)
            && uv_put(&mut raw, &mut p, 0)
            && uv_put(&mut raw, &mut p, 1)
            && uv_put(&mut raw, &mut p, 0)
            && uv_put(&mut raw, &mut p, 1);
    }
    assert!(ok, "reference encoder tràn bộ đệm");

    let mut wire = [0u8; WIRE];
    let mut code_pos = 1usize;
    let mut code: u8 = 1;
    let mut w = 2usize;
    let mut fit = true;
    for &b in &raw[..p] {
        if b == 0 {
            if w >= wire.len() {
                fit = false;
                break;
            }
            wire[code_pos] = code;
            code_pos = w;
            wire[w] = 0;
            w += 1;
            code = 1;
        } else {
            if w >= wire.len() {
                fit = false;
                break;
            }
            wire[w] = b;
            w += 1;
            code += 1;
            if code == 0xFF {
                wire[code_pos] = code;
                if w >= wire.len() {
                    fit = false;
                    break;
                }
                code_pos = w;
                wire[w] = 0;
                w += 1;
                code = 1;
            }
        }
    }
    assert!(fit, "wire overflow");
    wire[code_pos] = code;
    wire[w] = 0;
    wire[..w + 1].to_vec()
}

/// Dựng `Event::Snapshot` **bằng encoder chuẩn** cho cùng danh sách `ps`.
fn canonical_payload(list: &[u64], count: usize) -> Vec<u8> {
    let mut nodes: Vec<Node> = Vec::new();
    let mut children: Vec<NodeId> = Vec::new();
    for (idx, entry) in list.iter().take(count).enumerate() {
        let pid = entry >> 5;
        let state = (entry >> 1) & 0x0F;
        let mut label = format!(
            "pid={pid} state={}",
            String::from_utf8_lossy(state_name(state))
        );
        if entry & 1 != 0 {
            label.push_str(" suspended");
        }
        let id = (idx + 2) as NodeId;
        let mut n = Node::new(id, Some(1), Role::ListItem);
        n.label = Some(label);
        n.value = Value::Int(pid as i64);
        n.version = 1;
        children.push(id);
        nodes.push(n);
    }
    let mut root = Node::new(1, None, Role::Root);
    root.label = Some(String::from("ViFastOs Guest"));
    root.children = children;
    root.version = 1;
    nodes.insert(0, root);
    encode_event(&Event::Snapshot {
        seq: 0,
        root: 1,
        nodes,
    })
}

fn check_case(list: &[u64], count: usize) {
    let wire = ref_frame(list, count);
    assert_eq!(wire[0], 0, "khung phải mở bằng 0x00");
    assert_eq!(*wire.last().unwrap(), 0, "khung phải đóng bằng 0x00");
    let payload = frame::decode(&wire[1..wire.len() - 1]).expect("COBS của shell phải giải được");
    assert_eq!(
        payload,
        canonical_payload(list, count),
        "khung shell lệch khung chuẩn (count={count})"
    );
}

#[test]
fn shell_frame_matches_canonical_encoder() {
    // Ba tiến trình: Running, Ready, Blocked + suspended (đúng dạng kernel đóng gói).
    check_case(
        &[
            (1 << 5) | (2 << 1),
            (2 << 5) | (1 << 1),
            (6 << 5) | (4 << 1) | 1,
        ],
        3,
    );
}

#[test]
fn shell_frame_handles_zero_and_eight_entries() {
    check_case(&[0; 8], 0);
    let eight = [
        (1 << 5) | (2 << 1),
        (2 << 5) | (1 << 1),
        (3 << 5) | (1 << 1),
        (4 << 5) | (1 << 1),
        (5 << 5) | (1 << 1),
        (6 << 5) | (1 << 1),
        (7 << 5) | (1 << 1),
        (8 << 5) | (1 << 1),
    ];
    check_case(&eight, 8);
}

#[test]
fn shell_frame_carries_suspended_and_big_pids() {
    check_case(&[(4095 << 5) | (2 << 1) | 1, (1 << 5) | (10 << 1)], 2);
}
