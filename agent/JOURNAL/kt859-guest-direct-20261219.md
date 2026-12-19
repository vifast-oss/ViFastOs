# KT-859 — đường sản phẩm guest-direct (Web → WS guest qua hostfwd, host chỉ tĩnh)

**Trạng thái**: xong phần cốt lõi, **REVIEW** (root review/commit; không commit/push trong nhiệm vụ).
**Ngày**: 2026-12-19 · **Nhánh**: `task/kt859` · **Base**: `main` `e9002afe` (đã có KT-877 ADR + KT-855 baseline).
**Không sửa** `spec/`, `kernel/`, `lib/`; **không** nới ngưỡng/giới hạn; **không** thêm bước T2.

## 1. Thay đổi

| Tệp | Nội dung |
|---|---|
| `tools/vifast-uigw/src/static_host_cli.rs` (mới) | `vifast-uigw static --bind 127.0.0.1:<port> --ws-url ws://127.0.0.1:<port>/ws?role=remote\|agent&id=N`: host **tĩnh** chỉ phục vụ `/`, `/app.js`, `/proto.js`, `/config.js`; `/ws` (kể cả Upgrade), `/audit`, `/health` ⇒ 404; **không** state/relay/workspace/serial. Loopback guard: từ chối bind non-loopback; từ chối `ws-url` non-loopback, userinfo, path lạ, query lạ, `role=local`, role lạ, id ≤ 0. `config_js` sinh `window.VIFAST_ENDPOINT = { mode: 'guest-direct', wsUrl: '…' }`. Unit test 4 ca. |
| `tools/vifast-uigw/src/main.rs` | Thêm subcommand `static` + usage; giữ nguyên `hub`/`serve`/`agent`/`bridge`/`render`. |
| `tools/vifast-uigw/web/app.js` | `endpoint()` đọc `window.VIFAST_ENDPOINT`; có cấu hình ⇒ nối thẳng `ep.wsUrl`, **không** dùng `location.host`, ẩn `#role-row`, tắt tự xin lease khi `Hello Local`, tắt poll `/audit`; không có cấu hình ⇒ fallback dev/legacy `ws://${location.host}/ws?role=…` như cũ. Reconnect vẫn gửi `Attach{last_seq}`. |
| `tools/vifast-uigw/web/index.html` | Nạp `/config.js` trước `app.js`; thêm `id="role-row"` cho select vai dev (không có option Local). |
| `tools/uigw-desktop.sh` | Đường sản phẩm: QEMU `product-desktop` với `-netdev user,hostfwd=tcp:127.0.0.1:<ws-port>-:8080` + `vifast-uigw static`; **không** hub/relay/serial/workspace. Cờ mới `--ws-port`, `--web-role remote\|agent` (mặc định agent), `--web-id` (mặc định 2); từ chối `local`. Hostfwd/host tĩnh chỉ loopback. QEMU `-serial none`. |
| `tools/uigw-os.sh`, `bin/vifast`, `bin/lib/help.sh` | Ghi rõ `ui os` là dev/legacy; cập nhật usage `ui desktop`; thêm dòng trợ giúp. |
| `tools/vifast-uigw/tests/web_app_harness.js`, `tests/web_app.rs` | Thêm case M (guest-direct): URL lấy từ endpoint, không `location.host`, ẩn `#role-row`, 2 tab cùng cây/seq/lease, reconnect `Attach{last_seq}` nhận delta, không tự xin lease cho Local, fallback legacy dùng `location.host`; khoá tĩnh `VIFAST_ENDPOINT`/`/config.js`/không `role=local`. |
| `tools/vifast-uigw/tests/static_host.rs` (mới) | Host test HTTP cho `static`: files + config, `/ws` 404 không 101, `/audit`/`/health` 404, từ chối `role=local`/non-loopback, loopback guard. |
| `test/boot/guest-direct-web.sh`, `test/boot/lib/desktop_guest_web.js` (mới) | E2E QEMU guest-direct: host tĩnh + WS thẳng guest (không relay): 8 check — config/paths, 2 tab cùng cây/seq/lease, tắt host tĩnh phiên WS vẫn sống, reconnect delta không lệch lease, Confirm chỉ Local (Agent Confirm ⇒ Forbidden), `role=local` ⇒ 403, quét launcher sản phẩm, ảnh không nhúng web tĩnh. **Chưa thêm vào T2** (chờ duyệt). |
| `agent/JOURNAL/kt859-guest-direct-20261219.md` | Bài này. |

## 2. Bằng chứng chạy (nguyên văn output)

- `cargo fmt --all -- --check` ⇒ không diff.
- `CARGO_TARGET_DIR=target-task/kt859 cargo clippy -p vifast-uigw --all-targets -- -D warnings` ⇒ `Finished \`dev\` profile [unoptimized + debuginfo] target(s)` (0 warning).
- `cargo test -p vifast-uigw --test hub --test web_app --test static_host --test relay_roles`:
  `hub`: `26 passed; 0 failed`; `relay_roles`: `1 passed; 0 failed`; `static_host`: `3 passed; 0 failed`; `web_app`: `2 passed; 0 failed`.
- `cargo test -p vifast-uigw --bin vifast-uigw static_host_cli` ⇒ `4 passed; 0 failed` (lọc unit test module `static_host_cli`).
- `cargo test -p vifast-gateway-core` ⇒ `8 passed; 0 failed`; `cargo test --manifest-path user/uigw/Cargo.toml --test ws_guest` ⇒ `5 passed; 0 failed`.
- Node harness trực tiếp: `node tools/vifast-uigw/tests/web_app_harness.js tools/vifast-uigw/web/proto.js tools/vifast-uigw/web/app.js` ⇒ `webapp-ok A B C D E F G H I J K L M`.
- QEMU (ảnh build thủ công `target-task/kt859`, `image_sha256_16=7d69690121957f20`; **không** có `kt859-build-identity.txt`):
  - `KT846B_TARGET=target-task/kt859 KT846B_SKIP_BUILD=1 KT846B_LOGDIR=/tmp/kt859-guest-ws-sanity bash test/boot/guest-ws-direct.sh` ⇒ `12/12 phép kiểm xanh` (kiểm hồi quy WS guest).
  - `KT859_TARGET=target-task/kt859 KT859_LOGDIR=/tmp/kt859-guest-direct-web bash test/boot/guest-direct-web.sh --no-build` ⇒ `8/8 phép kiểm xanh`:
    - `# check 1: host tĩnh: / + /config.js (ws=ws://127.0.0.1:57754/ws?role=agent&id=2) + /app.js OK; /ws,/audit,/health ⇒ 404; không relay`
    - `# check 2: 2 tab WS guest-direct (client=3/4) cùng cây/seq=6; Lease Agent(2) tới cả 2; Upsert broadcast, Ack chỉ tới chủ`
    - `# check 3: host tĩnh đã tắt; WS A/B vẫn sống, Invoke open ⇒ Upsert tới 2 tab (seq=9) — host không nằm trên luồng dữ liệu`
    - `# check 4: B cũ client=4 đóng; A Upsert trong lúc vắng (seq 9→12); B2 client=5 Attach{last_seq=9} ⇒ delta không Snapshot, cùng cây (seq=15); lease A giữ nguyên`
    - `# check 5: Agent delete ⇒ NeedsConfirmation ticket=1; Agent Confirm ⇒ Forbidden; không Remove, hello.txt còn, không ConfirmRequest tới Web`
    - `# check 6: WS guest /ws?role=local ⇒ HTTP/1.1 403 Forbidden (không Accept; Local chỉ native trong guest)`
- Smoke launcher `bash tools/uigw-desktop.sh --disk /tmp/kt859-launcher2/disk.img --display none --web-port 18788 --ws-port 18081` (với `CARGO_TARGET_DIR=target-task/kt859`): `curl /config.js` in đúng `window.VIFAST_ENDPOINT = { mode: 'guest-direct', wsUrl: 'ws://127.0.0.1:18081/ws?role=agent&id=2' };`; `curl /ws?role=agent&id=2` ⇒ `404`; Node WebSocket tới guest ⇒ `WS_HELLO_BYTES=5`; sau TERM, `ps` không còn QEMU/static của lượt này (`cleaned`). QEMU chạy `-serial none` vẫn boot và WS guest nhận Hello.

## 3. Quyết định & nợ (ghi rõ, không che)

1. **`?role=` tạm thời**: guest-direct dùng `ws://127.0.0.1:<hostfwd>/ws?role=agent&id=2` (mặc định launcher). Đây là ngoại lệ chuyển tiếp ADR-877 §2.5/§6.3 item 11 (KT-865 thay bằng token, bỏ `?role=`); static host đã chặn `role=local`/query lạ; KT-865 phải cập nhật validator khi thêm token. Web không bao giờ Local: guest `/ws` trả 403, launcher từ chối `--web-role local`, app ẩn role select và không tự xin lease Local ở guest-direct.
2. **Relay/hub còn ở dev**: `tools/uigw-desktop.sh` **không** còn gọi hub/relay/`--serial`/workspace. Công cụ dev vẫn giữ: `vifast-uigw hub --desktop-relay`, `test/boot/desktop-sync.sh`, `tools/uigw-os.sh` (`ui os` — đã ghi dev/legacy). Không thêm cờ `--dev-relay` vào launcher sản phẩm (tránh chuỗi cấm cho KT-881); nếu lead muốn cờ này, thêm tệp dev riêng.
3. **Vai mặc định Web**: chọn `agent&id=2` (không dùng `Agent(1)` dự phòng D-13; `remote` chỉ đọc, có thể đặt `--web-role remote`). Cần lead/Agent 0 xác nhận mặc định này cho sản phẩm.
4. **Nợ Web parity (KT-861/881)**: UI còn chrome dev (form lệnh dạng dòng, Confirm box, các panel Files/toolbar cũ); guest `DesktopBackend` chưa có `run`; chưa chứng minh Files/Processes/Terminal/Confirm đầy đủ qua Web guest-direct. `/audit` không phục vụ ở host tĩnh (đúng ADR: Web không đọc audit). `guest-direct-web.sh` không nằm trong T2/`check`; chưa có checker KT-881 trong `bin/vifast`.
5. **Chưa chạy**: T2 (`gate --fast`), `desktop-sync.sh` (relay dev), `guest-ws-direct.sh`/`desktop-sync` trên ảnh release có identity; chưa chạy vế đỏ K7 trên commit cũ (đỏ-trước kỳ vọng: launcher cũ gọi `hub --desktop-relay`, host relay có `/ws` 101, app dùng `location.host`). Ảnh build thủ công `target-task/kt859` không có `kt859-build-identity.txt` — không dùng làm neo bằng chứng phát hành.
6. **QEMU launcher**: `-serial none` (không log serial khi tương tác); harness e2e tự bật serial của nó. `-monitor none`.
7. **Không sửa** `spec/`, kernel, `lib/`, `agent/QUEUE.md`/`STATE.md`/`NOW.md`; root cập nhật sổ + chạy T2/check.
