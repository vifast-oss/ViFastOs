# 05. Headless UI Gateway & Semantic UI

Kiến trúc chi tiết: [`../../agent/JOURNAL/kien-truc-headless-ui-gateway.md`](../../agent/JOURNAL/kien-truc-headless-ui-gateway.md).
Lộ trình lát dọc: [`../ROADMAP.md`](../ROADMAP.md). Nhu cầu kernel phát sinh: [`../../agent/DEMAND.md`](../../agent/DEMAND.md).

## 1. Cấu trúc crate (tầng 4–5, 0 phụ thuộc ngoài, `#![forbid(unsafe_code)]`)

| Crate | Môi trường | Trách nhiệm |
|---|---|---|
| [`lib/vifast-ui-proto`](../../lib/vifast-ui-proto/src/lib.rs) | `no_std + alloc` | Kiểu dữ liệu Semantic UI v1 (`Node`, `Role`, `Value`, `Action`, `Envelope`, `Event`, `RejectReason`), codec nhị phân LEB128/zigzag kiểm giới hạn trước cấp phát, khung **COBS** cho kênh serial, vector vàng `golden/v1.txt` |
| [`lib/vifast-gateway-core`](../../lib/vifast-gateway-core/src/lib.rs) | `no_std + alloc` | State Store authoritative (`NodeId` ổn định, `version`), Event Log có `seq` liên tục (delta vs snapshot khi reconnect), **Writer Lease** + heartbeat/timeout, khử trùng `action_id` (idempotent), lạc quan `expected_version`, **Policy + Confirmation + Audit log**, trait `AppBackend`, bộ mô phỏng đa client tất định |
| [`lib/vifast-gateway-hosted`](../../lib/vifast-gateway-hosted/src/lib.rs) | `no_std + alloc` *(host-only)* | **KT-881** `DemoWorkspace`/`LiveGuestWorkspace` + fixture (`CommandSink`, `SHELL_MAX_LINE_BYTES`) — **chỉ** dev/test + `tools/vifast-uigw`, tách khỏi bao đóng guest `product-desktop`; cổng `tools/check-product-path.py` chặn quay lại nguồn sản phẩm |
| [`lib/vifast-ui-elm`](../../lib/vifast-ui-elm/src/lib.rs) | `no_std + alloc` | **KT-871** SDK app Elm-style (`State`/`Msg`/`update`/`view`), keyed diff `NodeId` ổn định theo key ngữ nghĩa, chỉ `Upsert` node đổi/`Remove` (không `Snapshot` toàn cây); `IdBlock` + mirror `expected_version`; host test `tests/diff_identity.rs`, `tests/elm_runtime.rs` |
| [`tools/vifast-uigw`](../../tools/vifast-uigw/src/main.rs) | `std` *(host)* | Máy chủ **hosted** (HTTP + WebSocket RFC 6455 thuần `std`), app mẫu (terminal + file manager giả), web UI DOM thuần (`web/index.html`, `web/proto.js`, `web/app.js`), và **agent CLI** thao tác cây + kiểm tra audit |
| `user/uigw` | U-mode ViFastOs | Dịch vụ chạy cùng `vifast-gateway-core`, nối `procsrv`/`termsrv`/`fssrv` qua `.vidl`; trong `product-desktop` (từ `KT-831`) vừa xuất khung COBS/serial, vừa chạy WS `/ws` trực tiếp trong guest (`KT-846b`) |

### 1.1 SDK app `vifast-ui-elm` (`KT-871`) — API ngắn

`no_std + alloc`, `#![forbid(unsafe_code)]`, 0 phụ thuộc ngoài `vifast-ui-proto`; chưa nối
renderer/app nào (chờ `KT-870`/`KT-872`). Tệp:
[`src/lib.rs`](../../lib/vifast-ui-elm/src/lib.rs) (tổng quan),
[`src/key.rs`](../../lib/vifast-ui-elm/src/key.rs) (`Key`, `Elem`),
[`src/diff.rs`](../../lib/vifast-ui-elm/src/diff.rs) (`Renderer`, `Op`, `DiffError`, `IdBlock`),
[`src/elm.rs`](../../lib/vifast-ui-elm/src/elm.rs) (`App`, `Runtime`).

```rust
use vifast_ui_elm::{App, Elem, IdBlock, Renderer, Role, Runtime};

impl App for MyApp {
    type State = MyState;
    type Msg = MyMsg;
    fn update(&mut self, state: &mut MyState, msg: MyMsg) { /* luật state */ }
    fn view(&self, state: &MyState) -> Elem {
        Elem::new("win", Role::Window)
            .child(Elem::new("count", Role::Label).label(format!("count={}", state.count)))
    }
}

let mut rt = Runtime::new(
    MyApp,
    MyState::default(),
    Renderer::with_host_root(IdBlock::new(base, max_nodes)),
);
let ops = rt.render()?; // frame đầu: chỉ con (host-root); Renderer::new phát cả root
let ops = rt.dispatch(MyMsg::Inc)?; // update → view → keyed diff: chỉ node đổi
for batch in vifast_ui_elm::chunk_ops(&ops, vifast_ui_elm::APP_MAX_OPS_PER_PATCH) {
    /* Patch.ops = batch (≤ APP_MAX_OPS_PER_PATCH) */
}
rt.on_patched(&versions); // mirror version từ Patched.versions / TreeUpsert
```

- **Danh tính**: `NodeId` ổn định theo key ngữ nghĩa `(NodeId cha, Key)`; cấp phát đơn điệu trong
  `IdBlock [base, base + count)` (`base` = root `Window`), **không** tái sử dụng (key xoá rồi thêm
  lại nhận id mới). Thứ tự con đổi ⇒ chỉ `Upsert` cha; key đổi/chuyển cha ⇒ `Remove` cũ + `Upsert`
  mới; xoá cây con ⇒ `Remove` postorder + `Upsert` cha.
- **Diff**: chỉ `Op::Upsert` cho node mới/đổi (so role/label/value/actions/state/parent/children) và
  `Op::Remove`; frame không đổi trả rỗng; **không** có đường phát `Snapshot`. `expected_version`:
  node mới `None`; node đổi `Some(v)` theo mirror; node phát ra mang `version = v + 1` (dự đoán
  theo khuôn `TreeStore`; gateway là trọng tài — đồng bộ lại bằng `on_patched`/`on_tree_upsert`).
- **Lỗi fail-closed**: `DuplicateKey`, `RootKeyChanged`, `IdBlockExhausted`, `BadBlock`,
  `VersionOverflow`; `render` lỗi thì cây/mirror/cấp phát id **không đổi**.
- **Hai chế độ**: `Renderer::new` (SDK sở hữu root, frame đầu `Upsert` root) hoặc
  `Renderer::with_host_root` (`KT-869` §2.5: gateway đã tạo root tại `base`; SDK chỉ phát op cho con).
- **Hằng `[TK]`** khớp `KT-869` §3.2: `APP_MAX_NODES = 16`, `APP_MAX_OPS_PER_PATCH = 16`.
- **Nối bridge còn lại (`KT-870`/`KT-872`)**: `Op` mang `Node` đầy đủ (`children`/`version`), còn
  `AppNode` của `KT-869` không có hai trường này ⇒ adapter bỏ `children`/`version` khi đóng gói và
  cần chốt cách biểu diễn **thứ tự con** trên dây (thiết kế `KT-869` chưa có op đổi thứ tự);
  `field_kind`/Input (`Focus`/`Commit`/`Replace`) chưa nằm trong SDK (`KT-870`/`KT-879`).

## 2. Bất biến bảo mật & đồng bộ

1. **Client không bao giờ tự khai `Actor`**: `Envelope` trên dây không có trường `actor`; gateway gán `Actor::Local | Remote(id) | Agent(id)` theo kết nối.
2. **Một người ghi tại một thời điểm**: mọi `Action` ghi (`Invoke`, `SetValue`, `Key`) phải giữ **writer lease** hiện hành; `Remote` mặc định read-only cho tới khi được cấp quyền ghi.
3. **Chống ghi đè & lặp lệnh**: `expected_version` lệch ⇒ `RejectReason::VersionMismatch`; gửi lại cùng `action_id` của cùng actor ⇒ trả lại `Ack`/`Rejected` đã lưu, **không** chạy backend lần hai.
4. **Hành động phá huỷ (ví dụ `delete`) của `Agent`/`Remote`**: trả `NeedsConfirmation { ticket }` + phát `ConfirmRequest` tới `Local`; chỉ thực thi khi `Local` gửi `SessionOp::Confirm { ticket, approve: true }`.
5. **Audit log bất biến**: mọi hành động (kể cả bị từ chối/chờ duyệt) ghi `(seq, tick, client, actor, action_id, node, summary, outcome)`.
6. **Không đưa UI protocol vào `spec/abi.toml`**: kernel chỉ thấy IPC, không biết khái niệm UI.

## 3. Chạy nhanh (vòng lặp tính bằng giây)

```bash
cargo test -p vifast-ui-proto -p vifast-gateway-core -p vifast-gateway-hosted -p vifast-ui-elm -p vifast-uigw   # số test hiện tại: `agent/JOURNAL/g1-cong.log`
cargo build -p vifast-uigw
./target/debug/vifast-uigw serve --bind 127.0.0.1:8787                 # chỉ web + demo workspace
./target/debug/vifast-uigw agent --addr 127.0.0.1:8787 --tree          # đọc cây ngữ nghĩa
bash tools/uigw-demo.sh                    # demo trọn vòng không cần QEMU
bash tools/uigw-demo.sh <bin> --from-log /tmp/qemu-console.log   # phát lại log QEMU thật
bash tools/uigw-live.sh --build            # QEMU thật → hub → `agent --tree`
bash tools/uigw-live.sh --fs               # thêm ảnh product-fs: cửa sổ Files (guest) + rm thật
bash tools/uigw-live.sh --all --seconds 10     # TOÀN BỘ bằng chứng trong một lần boot (bàn giao)

# U1 (`KT-820..KT-824`): OS thật trên đĩa bền, dùng ngay từ trình duyệt bằng MỘT lệnh
./bin/vifast ui os --disk os.img --build        # = `ui start`; OpenSBI/OVMF tự dò, Ctrl+C để thoát
bash test/boot/uigw-os-e2e.sh                   # e2e 2 lần boot trên cùng đĩa: tạo/sửa/sync → tắt → còn nguyên
```

**U1 — Web Desktop dùng được (0 dòng `kernel/`, 0 dòng `spec/`)**: `./bin/vifast ui os --disk os.img`
dựng ảnh `product-all`, đĩa raw bền (đĩa đã có thì **không** format lại, chỉ seed lần đầu), QEMU nền +
`hub` Live. Trong trình duyệt: Terminal sạch (lọc `ps-frame`/nhịp poll; `--log` vẫn nguyên văn), cửa sổ
`Files (guest)` thật (`cwd`, `Lên (..)`, tạo thư mục/tệp, mở tệp → Preview bằng `cat`, lưu → `write`+`sync`,
đổi tên → `mv`, xoá → `rm`; lệnh vượt `MAX_LINE` của shell bị từ chối fail-closed, không cắt), cửa sổ
`System` (`uname`/`uptime`/`date`/`free`/`df` + nút `Làm mới`/`Đồng bộ đĩa`/`Khởi động lại`/`Tắt máy`),
`Processes` có `Dừng` (`kill`), panel `Ứng dụng` (`*.elf` → `Chạy (spawn)`). `Local` tự xin writer lease;
`Agent`/`Remote` vẫn phải qua `NeedsConfirmation` cho `rm`/`mv`/`write`/`truncate`/`kill`/`reboot`/`shutdown`…

**U3 — `product-desktop` (KT-829..KT-831, KT-835) — đồng bộ Native ↔ Web/Agent**: ảnh `product-desktop` chạy
`termsrv` trong guest với `GuestDesktop`; terminal thật của shell, panel Files **đọc `/` thật qua
`fs.vidl`** (KT-835: `hello.txt`/`notes.txt`/`z-alpha.txt`; `open` đọc nội dung, `delete` `unlink`+`sync`)
và cây ngữ nghĩa đồng bộ hai chiều qua relay `hub --desktop-relay`
(WebSocket) theo khung COBS. `Actor::Local` (bàn phím/màn hình native) là người duy nhất duyệt `Confirm`
và có thể preempt writer lease; kênh relay là `Actor::Agent(1)` (phải xin lease; `delete`/`mv`/`write` qua
`NeedsConfirmation` → Confirm native; audit đủ chuỗi). `KT-831` chốt event log compact, delta terminal
theo prompt và ngân sách heap guest 64 KiB; harness `test/boot/desktop-sync.sh` là bằng chứng e2e 2 mặt,
`test/boot/desktop.sh` giữ hồi quy renderer; KT-835 nâng `desktop-sync.sh` lên **16 check** (check 16 đọc
đĩa bằng `fsutil` sau khi tắt QEMU) — chi tiết ở [`agent/JOURNAL/kt831-desktop-dong-bo-20261217.md`](../../agent/JOURNAL/kt831-desktop-dong-bo-20261217.md)
và [`agent/JOURNAL/kt835-files-that-20261218.md`](../../agent/JOURNAL/kt835-files-that-20261218.md).

**Phạm vi trung thực**: **`KT-742`** nối audit bền qua [`fs.vidl`](../../spec/protocols/fs.vidl) (endpoint 31 +
Frame 32; `audit-persist.sh` 10/10 qua 2 boot); **`KT-835`** nối panel Files vào cùng client (list/open/delete
tác động đĩa thật; `desktop-sync.sh` 16/16, `audit-persist.sh` 10/10, `desktop.sh` 15/15; T2 107 bước tại
`b75278b7`); **`KT-847`** thêm **hash-chain SHA-256** cho audit bền (`FLAG_HASH_CHAIN`, `Tamper` khi mở chuỗi hỏng;
giới hạn: không phát hiện cắt đuôi khi không có head ngoài, bản ghi legacy không nối chuỗi; T2 107/107 `@56d0b5ae`,
hợp nhất `56b26bc8`). Giới hạn: chỉ tệp thường ở gốc `/`, tên ≤23 B, Preview ≤256 B, chưa create/write/rename, ẩn
`audit.log`; bền của xoá chứng minh bằng `fsutil` sau khi tắt QEMU (`audit-persist.sh` boot 2 lần với Files thật);
nợ harness 2-boot riêng có xoá là `KT-835b`. Không thêm rig `fsbridge` vào `product-desktop` (tốn
slot/init page); client `fs.vidl` nằm trong tiến trình guest hiện có. Kế hoạch U4 (chuột `virtio-tablet`, Ctrl-C,
Editor, watcher): [`agent/JOURNAL/ke-hoach-u4-20261218.md`](../../agent/JOURNAL/ke-hoach-u4-20261218.md) (`D2-376`).

**U4 đã DONE (`D2-376`/`D2-378`)**: chuột `virtio-tablet` + renderer thường trú 0-heap (`KT-840`, `DM-15`), `Ctrl-C 0x03` (`KT-841a`),
Editor 512 B + Clipboard 256 B (`KT-842`), generation counter `fssrv` + `fs.vidl` method 10 (`KT-843`, `DM-06`), harness xoá bền 2-boot
(`KT-835b`). T2 113/113 `@1fb96a5f`, nightly core 3/3 `@82eda38a`, soak 7/7 `@03b4b7f6`. Giới hạn: Editor chỉ append+backspace,
tệp >512 B từ chối, Local save không audit; Processes rỗng; chưa chuột phải/cuộn/kéo; không kill con foreground.

**U5 đã DONE (`D2-379`/`D2-383`)**: Resize terminal `term.vidl` (`KT-841b`, `DM-04`; `gpusrv` vẫn lưới tĩnh
80×24, driver giãn 120 ms/action vì nợ `DM-17` preemption), heartbeat/lease timeout (`KT-845`, `DM-05`; nợ busy-poll `DM-18`), TCP passive-open
(`KT-844a`), `socket.vidl` `listen`/`accept` + netsrv (`KT-844b`, `DM-07`), WS codec + tách `Remote(id)`/`Agent(id)` (`KT-846a`),
WS `/ws` trực tiếp trong guest (`KT-846b`, `DM-07` — chạm kernel tối thiểu); `KT-849` vá cửa sổ đỏ T2 (mất phím Editor dưới tải,
retry relay hub, socket monitor ngắn, mouse no-tablet readiness). Cổng cuối `@f794143f`: T2 118/118, nightly core 3/3, soak 7/7,
`check` PASS. Hồ sơ: [`../../agent/JOURNAL/u5-ke-hoach-20261218.md`](../../agent/JOURNAL/u5-ke-hoach-20261218.md),
[`../../agent/JOURNAL/kt849-t2-hardening-20261218.md`](../../agent/JOURNAL/kt849-t2-hardening-20261218.md).

**U5.2 đã DONE (`D2-384`, `f62fe6c7`)**: `KT-850` sửa gốc preemption U-mode (`DM-17` đóng; gỡ workaround 120 ms —
`term-resize` unpaced, bước T2 120 chạy 97980 ms), `KT-851` netsrv đa listener 2 cổng, `KT-852` 4th WS 503 +
WATCH `generated_socket.rs` + `uigw-desktop` retry + socket ngắn. Cổng cuối `@0020f5d3`: T2 118/118, nightly core 3/3,
soak 7/7, `check` PASS. Nợ: `DM-18` busy-poll, RTO, 2 listener/accept queue 2.

**U5.3 đã DONE (`D2-386`, `35881251`)**: `KT-853` đóng race conn thứ 4 đã bị 503 (accept không bao giờ
trả conn đã reject; netsrv host 60/60, guest-ws 12/12); `KT-854` sửa watch path `kernel/vifast-kbin-<arch>`
(hết rerun build script mỗi lượt). Cổng cuối `@f8198e48`: T2 118/118, nightly core 3/3, soak 7/7, `check` PASS.

**Kế hoạch v0.1 — bản v0.1.3 (`D2-387`..`D2-395`, 2026-12-19; M0 ĐẠT)**: bản dùng được cho một người
dùng trên QEMU, tính theo **mốc M0–M4** + M5 hậu phát hành (không lịch/tuần) — xem
[`../../agent/JOURNAL/v0.1-ke-hoach-20261219.md`](../../agent/JOURNAL/v0.1-ke-hoach-20261219.md) và
[`../ROADMAP.md`](../ROADMAP.md) §3g. **41 task** (`KT-855..KT-892`, gồm `865b/866b/880b`): 28 DONE,
5 READY (`KT-865b`/`KT-866b`/`KT-870`/`KT-883`/`KT-889`), 0 REVIEW, 8 BLOCKED trong
[`../../agent/QUEUE.md`](../../agent/QUEUE.md).
Trọng tâm: **chốt kiến trúc nền + cấm đường demo/host relay/console-parse trong sản phẩm** (`KT-877`/
`KT-881`, DONE), guest-direct Web + generic renderer (Web `KT-860` DONE; **native
chưa — `KT-883`**), `DM-18` timeout/wfi (`KT-858` DONE), **`DM-19` RNG
ảnh sản phẩm (`KT-882` DONE)** + **`DM-20` rig app CNode riêng (`KT-886` DONE)**, token/pairing/scope/audit
đầy đủ + fail-closed (`KT-865` DONE; `KT-865b`/`KT-866b` READY) + head ngoài (`KT-866b` READY), TLS edge host cho dev preview (**TLS ngoài `termsrv_desktop.elf`**), app bridge **user-space**
(`KT-869` DONE) + app ngoài process riêng subtree scoped (`KT-870`/`KT-872`), **Processes thật (`KT-884`
DONE)**, SDK Rust + Elm-style (`KT-871`, DONE), và
**input tiếng Việt tối thiểu**: `KT-878` spike stock không lắp (+≈47 trang, heap ≥112 KiB) → `KT-885`
hướng A **đạt trong harness** (+9,4 trang, heap 0 B, 10.404/10.404; chỉ riscv64; DONE)
→ `KT-889` vendor/pin + đo ELF thật (READY); `KT-879` raw-key/IME user-space (DONE; 0 `spec/`);
`KT-880` Terminal/Editor, `KT-880b` native TextField + Web boundary.
**ViScript ngoài v0.1**; kernel v0.1 `DM-18` + `DM-19` + `DM-20` + **`DM-21b`** (A2 cho biên stack
boot) + **`DM-21`** (cap 160, `KT-888` DONE).
**Nút thắt stack boot/trần trang**: `termsrv_desktop.elf` = **101/160** (KT-865 +5 trang; còn 59; cap
profile-gated 160/96; `KT-888` DONE; ratchet M2 ≤115, M3 ≤140, M4 ≤148). **`KT-887` DONE — NO-GO `DM-21` nguyên trạng** vì stack boot 64 KiB
(55.696/65.536 B; cap 160 cần thêm 9.984 B > 9.840 B dư). **`D2-395` chọn A2**: **`KT-891` DONE**
(A2 khả thi; A1 phá envelope) → **`KT-892` DONE** (A2: stack đỉnh @160 tạm **28.312 B** ≤49.152, biên tới
guard 37.224 B; 0 đổi `smp.rs`/asm/linker; 0 byte termsrv; T2 118/118 `@d60e0e3c` + nightly core 3/3
`@c0ebaaa0`, inputs `58372a0efb54c6d3`) → **`KT-888` DONE** (`DM-21`, `7e79df11`: profile-gated
`MAX_INIT_PAGES=160/96`, ratchet `<used>/<cap>` host-side; `termsrv_desktop.elf` **96/160**, 0 byte
delta; 97/160 PASS, 161 reject sạch; T2 118/118 `@ca53c497` + core 3/3 `@ca53c497`, inputs
`9f86e4fc655b12ef`); B/C/D/E không phải hướng chính.
`KT-863` DONE (leak-slope 0 B, 0 byte delta); `KT-890` DONE (tách `termsrv_qemu/`, ELF size/ABI/trang
giữ, sha đổi do thứ tự module/line); `KT-861` DONE (Web parity 17/17, ELF delta=0; nợ Terminal run/modal
mở sau KT-888); **READY**: `KT-865b`/`KT-866b`/`KT-870`/`KT-883`/`KT-889`; `KT-880` chờ `KT-889`.
**T2 118/118 PASS `@b2424d22`** + **nightly --core 3/3 PASS `@b2424d22`** (KT-865+KT-886, inputs
`9a54042303286e98`; 2 lượt T2 đỏ trước là race harness/procsrv đã phân loại); trước đó KT-888 T2+core
`@ca53c497` (inputs `9f86e4fc655b12ef`); trước đó KT-892 T2 `@d60e0e3c` + core `@c0ebaaa0`; T2 Đợt 0 118/118 `@94808892` + core 3/3 `@38b54684` + soak 7/7 `@ad1de18e`
(inputs `1da7be5802df77dc`). 8 task M1 **DONE**, **M1 ĐẠT**. Local seat = native desktop;
Web renderer đã generic (`KT-860` DONE); `KT-862`/`KT-868` đã DONE; host relay/console-parse còn nợ
(`KT-861` DONE; `KT-881` DONE); **native renderer vẫn 3 panel (`KT-883` READY)**;
Files/Processes thật: Processes DONE (`KT-884`), Files chờ `KT-873`.

## 4. Kênh phản hồi về kernel (Demand Ticket)

Khi triển khai app thật trong ViFastOs hoặc dịch vụ gateway mà gặp giới hạn ở kernel/ABI (ví dụ timeout `Recv`/`Wait` cho busy-poll của `KT-845`, hoặc preemption `DM-17`), viết test đỏ-trước và ghi phiếu vào [`../../agent/DEMAND.md`](../../agent/DEMAND.md) trước khi đụng mã kernel. Các phiếu đã đóng: `DM-02`, `DM-06`, `DM-07` (phần mã), `DM-11`, `DM-13`, `DM-14`, `DM-15`, `DM-16`.
`DM-18` đang mở, đã duyệt hướng (`D2-389`): syscall 16/17 `RecvTimeout`/`WaitTimeout`, `Timeout` 16, deadline kernel
idle `wfi`; task `KT-856`/`KT-857`/`KT-858`.

## 5. Đã đạt tới 2026-12-13 (mức host, **0 dòng `kernel/`, 0 dòng `spec/`**)

| Pha | Nội dung | Bằng chứng |
|---|---|---|
| G1 **ĐẠT** | Shell U-mode phát `Event::Snapshot` của `ps` dạng **hex text** trên console (encoder viết tay; test byte-for-byte với encoder chuẩn); `bridge`/`hub` giải khung vào gateway | `bridge --serial file:<log> --frames 1` → `frames_ok=1 events=1`; chạy sống `tools/uigw-live.sh` → `pid=38/40/42` |
| G2 một phần | Terminal hai chiều; **`Files (guest)`** từ `ls` thật, mỗi mục có `open`/`delete` ⇒ `cat`/`rm` trên shell thật (qua policy/lease) | live: `# shell: rm path=/hello.elf ok` rồi `ls n=0` |
| G3 một phần | 2 tab thấy cùng cập nhật; mất mạng nối lại bằng `last_seq` ⇒ **delta**, rơi khỏi `MAX_EVENT_LOG` ⇒ tự `Snapshot` | live `--g3`: `# resume: … nodes=5 snapshot=0 text_ok=1` |
| G4 một phần | Policy/scope: agent bị hạn mức 30 hành động/cửa sổ (`RateLimited`); phá huỷ hai pha `NeedsConfirmation → Local Confirm`; audit JSONL `GET /audit` + `hub --audit-log` | live `--g4`: `sent=35 ok=30 rejected=5`; live `--g4b`: `ticket=1 → confirm` ⇒ `README.txt` bị xoá, audit `confirmed` |
| G5 **ĐẠT mức QEMU** | Renderer **trong guest** (`gpusrv::render`) vẽ cùng cây Semantic UI bằng font 16×16 (`glyph16`: tiếng Việt đủ dấu; CJK tắt trong ảnh guest vì ngân sách trang) | `bash test/boot/gpu.sh` ca UI (tín hiệu `-device virtio-rng-pci`, PPM riêng `ui.ppm`); xanh trong T2 #76 |

### Font: hai khối glyph + `feature = "cjk"` (`KT-757`/`KT-762`)

`lib/vifast-virtio/src/glyph16_table.rs` là **bảng 16×16 dùng chung** cho host PNG và renderer guest
(`glyph16`/`glyph16_or_fallback`/`draw_text16`/`text16_width`). Bảng chia **hai khối**:

* `FONT16_LATIN` — Latin + **tiếng Việt đầy đủ dấu** + dấu câu UI; **luôn** có mặt.
* `FONT16_CJK` — Hán phổ thông + kana + Hangul mẫu; sau `feature = "cjk"`, mặc định **bật** cho
  host (`cargo`), **tắt** trong ảnh guest (`build.rs` gọi rustc trực tiếp nên không có default
  feature) để vừa ngân sách `MAX_INIT_PAGES` = 32 trang (`KT-771`/`KT-780`; chi tiết cũ ở tag lịch sử).

ASCII trong bảng 16×16 là **bản phóng 2×** của `FONT_8X8`, nên mọi mốc PPM/terminal cũ giữ nguyên
từng pixel; terminal lưới ký tự dùng ô **8×16** (`term.rs`, `KT-780`); bảng 8×8 còn ở `gpu_console`/`FONT_8X8` (kernel không dùng `vifast-virtio`).

**Terminal tiếng Việt (`KT-780`, đóng `DM-12`)**: terminal 80×24 nay dùng ô **8×16** — bề rộng nhỏ
vẫn đủ nét, chiều cao mới là chỗ chứa dấu thanh ở trên và dấu nặng ở dưới của cùng một chữ. Bảng
`FONT8X16` (**ASCII in được + toàn bộ ký tự Việt**) nằm **song song** bảng vuông cũ, nên `gpu_console`
và mọi mốc PPM cũ của ô vuông **không đổi**. `term.rs` giải **UTF-8** rồi ánh xạ ký tự → mã ô, vẫn
**một byte mỗi ô**; lưới cột × dòng nhân chiều cao mới vẫn nằm trong framebuffer. Ký tự ngoài bảng
(ví dụ chữ Hán như `漢`) hiện `?` — đúng luật fail-closed, không bỏ im lặng. Ký tự ngoài khối
đang bật ⇒ glyph thay thế `?` (không tô đặc ô, không mất dấu lặng).

**DM-02 đã đóng** ở `KT-825`: `user/uigw` chạy trong `product-desktop` từ `KT-831`, cùng `termsrv`/`fssrv`/`netsrv`;
slot tiến trình `MAX_PROCS=12` chỉ mở trên `profile-general` (giữ Mission `StaticStore` 0 đổi). Ghi chú cũ
"`user/uigw` chưa cần" chỉ còn là lịch sử trước U2/U3.
