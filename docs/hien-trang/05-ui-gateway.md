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
7. **Mạng/edge không phải nguồn thẩm quyền**: mọi endpoint HTTP/WS **trần** của `vifast-uigw` (`static` sản phẩm + dev `serve`/`hub`/`--desktop-relay`) chỉ bind loopback, non-loopback bị **từ chối trước khi bind**; TLS chỉ nằm ở edge host **dev preview** (`tools/uigw-edge.py`) ngoài ảnh guest — edge chỉ chuyển tiếp nguyên văn, guest `/ws` vẫn xác thực token + policy + audit; `Actor::Local` không có đường mạng (xem §4).

## 3. Chạy nhanh (vòng lặp tính bằng giây)

> **Đường sản phẩm v0.1 (guest-direct, token Local):** xem [`../guides/quickstart.md`](../guides/quickstart.md)
> + [`../guides/workflow-agent.md`](../guides/workflow-agent.md) + [`../guides/security-model.md`](../guides/security-model.md).
> Các lệnh `serve`/`hub`/`uigw-demo.sh`/`ui os`/`ui live` bên dưới là **dev/test** (host relay,
> console-parse, `?role=`), không phải đường sản phẩm (`KT-881`, `tools/check-product-path.py`).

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
**`KT-899`** nối `Invoke run` trên node Terminal (`actions=["run","set_value"]`): Web/Agent gửi lệnh
→ hàng đợi `DesktopBackend` (160 B) → `termsrv_qemu` `TermSrv::push_input`; `kt861` check6 chứng
minh shell chạy thật `echo web-run-ok` và cả 2 client nhận Upsert (17/17; heap `36376/65536`,
ELF `124/160`); `KT-900` vẽ modal Confirm native ngay khi phiếu Web mở (`after_ws_feed`
`render_now` + marker `desktop: confirm=open`; check7 bỏ workaround echo; heap `36320/65536`,
ELF `124/160`), đóng hoàn toàn `DEBT-12`.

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

**Kế hoạch v0.1 — bản v0.1.3 (`D2-387`..`D2-395`, 2026-12-19) — ĐÃ PHÁT HÀNH v0.1.0 (tag annotated `v0.1.0`, cycle5).**
41 task (`KT-855..KT-892`, gồm `865b/866b/880b`) **41 DONE, 0 READY, 0 REVIEW**; toàn sổ 138 hàng
**137 DONE, 1 BLOCKED** (`KT-732`, ngoài v0.1) sau `KT-873`/`KT-880b` (merge cycle5, sửa
`028cc157e`/`83a08e1f9`), `KT-874` (docs guides + workflow demo), `KT-875` (đóng gói/release,
log/hash/tag) và `KT-876` (báo cáo ViScript **host-only / guest No-Go**, 0 code sản phẩm). Xem
[`../../agent/QUEUE.md`](../../agent/QUEUE.md) và [`../releases/v0.1.0.md`](../releases/v0.1.0.md).
**M0–M4 ĐẠT**; M5 ViScript report-only: giữ ViScript ngoài guest (host client qua WS guest-direct,
0 byte guest) — lý do/hạn chế trong [`../../agent/JOURNAL/kt876-viscript-go-nogo-20261221.md`](../../agent/JOURNAL/kt876-viscript-go-nogo-20261221.md).
- **Files/Processes/Editor/Notes (`KT-873`)**: Files `ListItem` trực tiếp con `Window "Files"` (bỏ
  wrapper `List`); Processes nhãn `state=<tên>` (`KT-895` trả `DEBT-1`); `Invoke open` lặp lại tệp
  đã mở vẫn phát `Upsert` (`KT-896`, trả `DEBT-16`); Editor `EDITOR_MAX=4096`;
  `Alt+E/C/V/S`; host `uigw-guest` 44 passed + integration (11,7,4,2,5,5); T2 pass3 `editor.sh`
  15/15, `desktop.sh` 21/21.
- **TextField native + Web boundary (`KT-880b`)**: node `TextField` readOnly/inputmode none, raw key
  `Input`, preedit/commit qua gateway (`SetValue`); host `text_field` 5/5, `ime` 11/11, `web_app` 2/2;
  `kt880b-textfield.sh` 14/14; IME Editor tin cậy (`dseq=0/daudit=0`, 21/21). **`KT-901`** Web
  TextField chỉ bỏ draft lạc quan khi `Rejected` đúng `action_id` SetValue của ô (`fieldSetAid`
  theo node); harness Node case P + T1 main PASS; 0 đổi guest/ABI.
- **Hậu v0.1.0 (`KT-902`..`KT-906`)**: `KT-902` log launcher `$VIFAST_OS_LOG_DIR` mới 0700, tệp
  serial/qemu/static 0600 kể cả tệp cũ; `KT-903` Web TextField chèn/xoá tại con trỏ (click,
  Arrow/Home/End, Backspace), `KT-904` vùng chọn (Shift+Arrow/kéo chuột, Shift+End, Commit thay
  vùng chọn), `KT-905` Tab/Shift+Tab chuyển focus giữa các ô (harness Node case Q/R/S); `KT-906`
  `spawn.sh` đồng bộ `spawn #1` chờ `proc: recv exit` + `reap` trước khi kiểm/`wait`. **T2
  118/118** @`c461d8f01` (pass1 flake `product-smp` smp8 boot-hang, chạy riêng 54/54), **nightly
  --core 3/3** @`0e5e617bf` (L1 579 s, Miri 818 s, đột biến 2979 s), `check` PASS; 0 đổi guest/
  `spec`/ABI/kernel.
- **Cổng cuối (cây sạch, inputs `bc6049c82e72db3b` không đổi)**: T2 `gate --fast` **118/118**
  `@83a08e1f9488` (wall 1.708.445 ms, dirty=0; pass2 đỏ 2 flake T-INFRA `product-smp`/`spawn caps`
  rồi pass3 xanh, log giữ); nightly --core **3/3** `@81b293585` (L1 565 s, Miri 786 s, đột biến
  2.965 s); nightly --soak **7/7** `@d1639fbda` (162/370/504/505/9/7/9 s); `check` **PASS**;
  `termsrv_desktop.elf` **124/160** (406.024 B, sha `259db6bc…`, M4 ≤148); ảnh `app-rig-kt872`
  compat **119/160** (385.544 B, sha `3025c661…`); ảnh phát hành 1.615.024 B sha `cfec66e0…`;
  checksum 8/8 OK.
- **Đóng gói (`KT-875`)**: `tools/release-v0.1.0.sh` dựng bundle `artifacts/release-v0.1.0/` +
  `docs/releases/v0.1.0.sha256`; `tools/make-sample-disk.sh` seed `/hello.txt` + `/notes.txt`;
  launcher ghi serial ra `$VIFAST_OS_LOG_DIR/serial.desktop.log` (`-serial file:`, vẫn `-monitor none`),
  không parse/relay token; headless E2E HTTP 200 + boot log sẵn sàng.
- **Workflow (`KT-874`)**: `tools/workflow-agent-demo.sh` chạy đủ 6 chặng một lượt: **5/6 xanh**;
  `roles` dính T-INFRA boot-hang (serial dừng ở `net: ifconfig`), chẩn đoán riêng **6/6** (không sửa
  harness/ngưỡng). Hậu v0.1.0: `KT-893` (flake `spawn caps`) và `KT-894` (flake `product-smp` TLB
  `timeouts=1`; `IrqGuard` giữ `SIE=0` suốt drain IPI), `KT-895` (Processes dùng tên state,
  trả `DEBT-1`), `KT-896` (`Invoke open` lặp phát `Upsert`, trả `DEBT-16`; `kt861` 17/17) và
  `KT-897` (bỏ đỉnh heap view toàn cây khi refresh Processes: `kt861` 4/5 đỏ OOM → 14/14 xanh;
  không nới heap/ngưỡng) DONE.
  Nợ công khai: `DEBT-14` `procsrv wait` mã cũ khi pid tái dùng, freelist
  KT-862, ảnh gộp IME + app chưa vừa heap 64 KiB, chưa có harness `kt873-*`,
  Password/URL/Number chưa có ô native, Web chưa `Surrounding`; serial log chứa token plaintext cần
  bảo vệ/xoá. Log gốc: [`../../agent/JOURNAL/kt880b-873-merge-20261221/`](../../agent/JOURNAL/kt880b-873-merge-20261221/).

## 4. Mô hình tin cậy host proxy / TLS edge / loopback guard (`KT-867`)

**Trạng thái:** `KT-867` triển khai **loopback guard** host-side + **TLS edge dev preview**
host-only (`tools/uigw-edge.py`, Python3 stdlib, 0 dependency Rust mới) + tài liệu mô hình tin cậy.
**TLS ngoài `termsrv_desktop.elf`**: 0 dòng `user/`/`kernel/`/`lib/` đổi, ELF giữ `102/160`
(`PT_LOAD=94` + stack `7` + IPC `1`) `[V1:ĐO]`. Hướng dẫn chạy + cảnh báo:
[`../guides/edge-tls-dev.md`](../guides/edge-tls-dev.md). Hồ sơ/bằng chứng:
[`../../agent/JOURNAL/kt867-tls-edge-20261220.md`](../../agent/JOURNAL/kt867-tls-edge-20261220.md)
và [`../../agent/JOURNAL/kt867-tls-edge-20261220/`](../../agent/JOURNAL/kt867-tls-edge-20261220/).

### 4.1. Ranh giới tin cậy

| Thành phần | Vị trí | Mức tin cậy / quyền | Không được làm |
|---|---|---|---|
| **Local seat** (native) | Trong guest (`termsrv`); bàn phím/màn hình native | Gốc tin cậy v0.1: duyệt Confirm, cấp/thu hồi token, preempt lease | Không bao giờ có đường mạng; không nhận token từ mạng |
| **Guest WS `/ws`** | Trong guest (TCB); `ws_guest` | **Authority duy nhất**: kiểm token (hash/TTL/revoke/boot), gán actor/scope, policy/lease/Confirm/audit | Không query (`?role=`/`?token=`/`?` rỗng ⇒ 403 trước 101); token chỉ `Authorization: Bearer` hoặc `Sec-WebSocket-Protocol: vifast-ui, vifast-token.<token>`; không nhận `Actor::Local` từ mạng |
| **Host tĩnh `vifast-uigw static`** | Host, loopback | Chỉ phục vụ `/`, `/app.js`, `/proto.js`, `/config.js`; cấu hình endpoint qua `--ws-url` (loopback `/ws`, không query) | Không `/ws`, không giữ cây/lease/snapshot/state, không phải Local, không quyết actor/audit; bind non-loopback bị từ chối **trước khi bind** |
| **TLS edge host (`tools/uigw-edge.py`)** | Host, **dev preview**, ngoài ảnh | Terminate TLS 1.2+ (self-signed ephemeral) + chuyển tiếp **nguyên văn** byte tới static host `/`/`/app.js`/`/proto.js`/`/config.js` và guest WS `/ws`; trần header/body/frame/timeout | **Không phải nguồn thẩm quyền**: không thêm/sửa `Authorization`/`Sec-WebSocket-Protocol`/`role`/`id`/`token`; không quyết actor/scope/Confirm/audit; không mint/revoke token; không log header/query/token; **không ghi anchor store/`audit.log`**; không cấp quyền khi thiếu token (guest vẫn 403) |
| **Anchor store + verifier (`audit-verify`)** | Host, thư mục/CLI riêng của launcher | So `audit.log` + head `audit-head` (tag boot) theo đĩa/seat, bền qua reboot | Không nằm trên đĩa guest, **không** do edge ghi; head phát qua serial, **không** qua edge |
| **Host operator/root** | Host | Ngoài mô hình phòng thủ: đọc/sửa được đĩa/bộ nhớ guest; root/TLS termination thấy traffic/token qua edge | v0.1 chấp nhận (token ephemeral, TTL/revoke); không tuyên bố chống host root/TPM/remote anchor |
| **Web** | Trình duyệt (client không tin cậy) | Nhập token vào bộ nhớ tab, mở `wss://…/ws` với subprotocol; hiển thị cây bằng `textContent` | Không `?role=`/`?token=`, không localStorage/cookie, không tự nhận Local/Confirm; không tự duyệt |

### 4.2. Bất biến loopback guard (host)

* `net_guard::parse_loopback_bind` là cửa duy nhất cho mọi `TcpListener::bind` của
  `vifast-uigw`: chỉ nhận `127.0.0.0/8`, `[::1]`, `localhost` (chuẩn hoá `127.0.0.1`); từ chối
  rỗng/sai cổng/IPv6 không `[]`/hostname lạ/non-loopback. Mọi chế độ `static`, `serve`, `hub`,
  `hub --desktop-relay` gọi guard **trước khi bind**, exit khác 0, không có listener nào.
* Mặc định bind của mọi chế độ là `127.0.0.1:8787` (loopback). HTTP/WS **trần** không bao giờ
  nghe non-loopback.
* Edge: HTTP/WS trần (`--no-tls`) chỉ loopback; non-loopback cần `--cert/--key` (TLS). Thiếu TLS
  ⇒ từ chối **trước khi bind**.
* `Actor::Local`/`loopback=Local` không có trên endpoint mạng của đường sản phẩm: guest `/ws`
  đã bỏ `?role=` (KT-865b) và trả 403 trước 101 cho mọi query/thiếu token/token sai; host tĩnh
  không có `/ws`; edge không thêm role/token. Hosted dev `serve`/`hub` còn `role=local` cho
  loopback **chỉ trong dev/test**, ngoài đường sản phẩm (launcher `uigw-desktop.sh` chỉ gọi
  `static`; `tools/check-product-path.py` chặn quay lại đường sản phẩm).

### 4.3. Cách dùng edge dev preview (tóm tắt — chi tiết ở guide)

```bash
python3 tools/uigw-edge.py --gen-cert /tmp/vf-edge-cert
./target/debug/vifast-uigw static --bind 127.0.0.1:8787 --ws-url wss://127.0.0.1:9443/ws &
python3 tools/uigw-edge.py --bind 127.0.0.1:9443 --static 127.0.0.1:8787 --ws 127.0.0.1:18080 \
    --cert /tmp/vf-edge-cert/edge-cert.pem --key /tmp/vf-edge-cert/edge-key.pem
```

Web mở `https://127.0.0.1:9443/`, nhập token Local cấp trong guest (bộ nhớ tab); kết nối
`wss://127.0.0.1:9443/ws`. Cảnh báo: self-signed chỉ để dev, không commit khoá riêng tư; token
ephemeral theo TTL/revoke + reboot; host root/TLS termination thấy traffic/token; **v0.1 không có
TLS trong guest**; **không tuyên bố tamper-proof** (anchor/head/verifier là lớp host riêng).

### 4.4. Bằng chứng đo `[V1:ĐO]`

| Phép kiểm | Kết quả | Nguồn (log trong repo) |
|---|---|---|
| Host guard (binary thật: `static`/`serve`/`hub`/relay, non-loopback trước bind) | đỏ-trước `0/6`, xanh `6/6` test | [`red-host-bind-guard.log`](../../agent/JOURNAL/kt867-tls-edge-20261220/red-host-bind-guard.log), [`green-host-bind-guard.log`](../../agent/JOURNAL/kt867-tls-edge-20261220/green-host-bind-guard.log) |
| Edge host test (TLS, static, WSS frame echo, 403, trần, log sạch) | đỏ-trước `not ok 1` (thiếu tool), xanh `26/26` | [`red-host-edge.log`](../../agent/JOURNAL/kt867-tls-edge-20261220/red-host-edge.log), [`green-host-edge.log`](../../agent/JOURNAL/kt867-tls-edge-20261220/green-host-edge.log) |
| QEMU E2E `kt867-tls-edge.sh` (ảnh `product-desktop`, token Local thật, HTTPS/WSS qua edge, 403 không token/query/token giả, log sạch, edge không audit/anchor, ảnh không TLS stack) | xanh `16/16` | [`qemu-kt867-tls-edge.log`](../../agent/JOURNAL/kt867-tls-edge-20261220/qemu-kt867-tls-edge.log) |
| Hồi quy host (`static_host`/`kt866b_audit_verify`/`relay_roles`) | xanh | [`host-regression-static-kt866b-relay.log`](../../agent/JOURNAL/kt867-tls-edge-20261220/host-regression-static-kt866b-relay.log) |
| Hồi quy QEMU (`guest-direct-web.sh`, `desktop-actor-roles.sh`, `kt865-auth.sh`) | xanh | [`regress-guest-direct-web.log`](../../agent/JOURNAL/kt867-tls-edge-20261220/regress-guest-direct-web.log), [`regress-desktop-actor-roles.log`](../../agent/JOURNAL/kt867-tls-edge-20261220/regress-desktop-actor-roles.log), [`regress-kt865-auth.log`](../../agent/JOURNAL/kt867-tls-edge-20261220/regress-kt865-auth.log) |
| ELF `termsrv_desktop.elf` (TLS ngoài ELF) | `102/160` (`PT_LOAD=94` + stack `7` + IPC `1`); 0 byte `user/`/`kernel/`/`lib/`/`Cargo*` đổi; 0 marker TLS stack | [`elf-proof.txt`](../../agent/JOURNAL/kt867-tls-edge-20261220/elf-proof.txt), [`build-product-desktop.log`](../../agent/JOURNAL/kt867-tls-edge-20261220/build-product-desktop.log) |
| `./bin/vifast check` (fmt/clippy/R1..R5/checkers/docs/evidence) | xanh | [`check.log`](../../agent/JOURNAL/kt867-tls-edge-20261220/check.log) |

## 5. Kênh phản hồi về kernel (Demand Ticket)

Khi triển khai app thật trong ViFastOs hoặc dịch vụ gateway mà gặp giới hạn ở kernel/ABI (ví dụ timeout `Recv`/`Wait` cho busy-poll của `KT-845`, hoặc preemption `DM-17`), viết test đỏ-trước và ghi phiếu vào [`../../agent/DEMAND.md`](../../agent/DEMAND.md) trước khi đụng mã kernel. Các phiếu đã đóng: `DM-02`, `DM-06`, `DM-07` (phần mã), `DM-11`, `DM-13`, `DM-14`, `DM-15`, `DM-16`.
`DM-18` đang mở, đã duyệt hướng (`D2-389`): syscall 16/17 `RecvTimeout`/`WaitTimeout`, `Timeout` 16, deadline kernel
idle `wfi`; task `KT-856`/`KT-857`/`KT-858`.

## 6. Đã đạt tới 2026-12-13 (mức host, **0 dòng `kernel/`, 0 dòng `spec/`**)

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
