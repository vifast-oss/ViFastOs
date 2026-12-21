# Quickstart — dùng ViFastOs desktop (v0.1, guest-direct)

**Phạm vi:** đường **sản phẩm** của v0.1 là ảnh `product-desktop` + `termsrv_desktop.elf` (Local
native là ghế gốc) + **host tĩnh loopback** `vifast-uigw static` + trình duyệt nối **thẳng WS
trong guest** (`/ws`). Token/pairing/audit/IME/giới hạn: xem [`security-model.md`](security-model.md),
[`limits.md`](limits.md), [`app-sdk.md`](app-sdk.md), [`workflow-agent.md`](workflow-agent.md).
Kiến trúc: [`../hien-trang/05-ui-gateway.md`](../hien-trang/05-ui-gateway.md).

> Trạng thái tài liệu: viết cho **v0.1.0 đã phát hành** (tag annotated `v0.1.0`; docs dựa trên
> KT-874/875; mã tham chiếu `83a08e1f9488` + sửa cycle5). Số cổng cuối: T2 **118/118**, nightly
> --core **3/3**, soak **7/7**, `check` **PASS**, ELF merge **124/160** — nguồn và log trong
> [`../releases/v0.1.0.md`](../releases/v0.1.0.md) §8.

## 1. Chuẩn bị

- `qemu-system-riscv64` + OpenSBI `fw_dynamic` (macOS Homebrew hoặc gói hệ thống; đặt `OPENSBI=…`
  nếu không nằm ở đường mặc định — launcher dò
  `/opt/homebrew/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin`,
  `/usr/share/qemu/...`, `/usr/local/share/qemu/...`).
- Rust toolchain ghim (xem [`../../AGENTS.md`](../../AGENTS.md) §5); Node ≥ 22 chỉ cần cho driver
  WebSocket trong harness/ví dụ; `python3` cho launcher (chọn cổng trống) và cho
  `make-sample-disk.sh`/`release-v0.1.0.sh` (fallback sha256); `bash`, `shasum`/`sha256sum` cho
  đĩa mẫu/checksum.
- Lần đầu build ảnh `product-desktop`, `vifast-fsutil`, `vifast-uigw` (mất vài phút) bằng
  `./bin/vifast ui desktop --build`.

## 2. Một lệnh: bật desktop + Web

```bash
./bin/vifast ui desktop --disk os-desktop.img --build
# = tools/uigw-desktop.sh: QEMU ảnh product-desktop + host tĩnh 127.0.0.1:8787
#   + hostfwd loopback WS_PORT → guest:8080; Web mở http://127.0.0.1:8787/
```

- Tham số launcher (`tools/uigw-desktop.sh`): `--disk <path>` (mặc định `os-desktop.img`; đĩa mới
  được seed `/hello.txt` = `ViFast desktop\n` và `/notes.txt` = `notes`), `--display
  gtk|sdl|vnc|cocoa|none`, `--web-port 8787`, `--ws-port <p>` (mặc định cổng trống), `--build`,
  `--no-seed`. `--display none` chạy headless được nhưng **không có ghế Local** để bấm
  `Alt+P/O/T` — muốn pairing dùng `gtk`/`cocoa`/`vnc`.
- Build (`--build` hoặc khi thiếu binary) dùng **cùng** một `CARGO_TARGET_DIR` (`$TD`; mặc định
  `kernel/target`; nếu đặt tương đối thì tính từ `$PWD`) cho ảnh kernel `product-desktop`,
  `vifast-fsutil` và `vifast-uigw` ⇒ các đường khớp nhau:
  `$TD/riscv64gc-unknown-none-elf/release/vifast-kbin-riscv64`,
  `$TD/release/vifast-fsutil`, `$TD/debug/vifast-uigw`.
- **Đĩa mẫu tất định 4 MiB** (`tools/make-sample-disk.sh [--out <path>] [--fsutil <path>]
  [--force]`): `mkfs` + `put-file` với seed giống harness `desktop.sh`/`editor.sh`; helper đọc lại
  `/hello.txt` = `ViFast desktop`, `/notes.txt` = `notes` rồi kiểm kích thước 4.194.304 B. Launcher
  tự gọi helper khi đĩa mới (trừ `--no-seed`); helper **không** ghi đè đĩa đã có nếu thiếu
  `--force`. Đĩa là tệp nhị phân — không commit (`os-desktop.img` đã gitignore).
- QEMU chạy ảnh `product-desktop` với `virtio-gpu-pci`, `virtio-rng-pci`, `virtio-keyboard-pci`,
  `virtio-blk-pci` (đĩa raw bền), `virtio-net-pci` + `hostfwd=tcp:127.0.0.1:<WS_PORT>-:8080`.
  Serial guest ghi ra **tệp log** `$LOGDIR/serial.desktop.log`; vẫn `-monitor none`.
  Host tĩnh chỉ phục vụ `/`, `/app.js`, `/proto.js`, `/config.js`; **không** `/ws`, **không** giữ
  cây/lease/audit, **không** nối serial/relay. Web tải `/config.js` để biết endpoint
  `ws://127.0.0.1:<WS_PORT>/ws` (không query).
- Log: `LOGDIR="${VIFAST_OS_LOG_DIR:-${TMPDIR:-/tmp}/vifast-uigw-desktop}"`; launcher in đường dẫn
  `serial.desktop.log`, `qemu.desktop.log`, `static.desktop.log` (và URL Web ở stdout). Mỗi lần
  chạy launcher tạo tệp serial mới (xoá/tạo trước khi QEMU mở) ⇒ lưu bản cũ nếu cần
  `audit-verify` xuyên boot. **KT-902**: thư mục log mới tạo 0700 và ba tệp log 0600 (kể cả tệp
  cũ được `chmod` lại) vì serial log chứa token Local plaintext một lần; vẫn nên xoá log sau khi dùng.
- **Lấy token Local (KT-875 — nợ UX cũ đã đóng):** trên ghế native bấm `Alt+P` (Agent), `Alt+O`
  (Remote), `Alt+T` (Remote ngắn) hoặc `Alt+R` (thu hồi); mở `$LOGDIR/serial.desktop.log`, chép
  dòng `# [LOCAL] pair mint id=… actor=… profile=… ttl=… token=vf1_<64hex>` rồi dán token vào ô
  Token của Web. Launcher **không** parse/relay serial/token vào Web/host tĩnh/relay — chỉ ghi tệp
  log cục bộ cho người đọc (`user/programs/termsrv_qemu/desktop_pair.rs` phát dòng token một lần
  qua serial). Token chỉ in một lần; bảo vệ/xoá tệp log (có plaintext), không commit/chia sẻ.
- Launcher là đường sản phẩm duy nhất được khuyến nghị; nó giữ `-monitor none` và không mở
  monitor/relay.

## 3. Ghế Local + pairing (token)

Ghế **Local** là bàn phím/màn hình native của QEMU. Chỉ Local được cấp/thu hồi token và duyệt
Confirm; Local **không bao giờ** có đường mạng.

| Phím native | Hành vi | TTL |
|---|---|---|
| `Alt+P` | Mint token **Agent** (ghi được qua policy/lease) | mặc định 1 giờ (`TOKEN_DEFAULT_TTL_TICKS = 36_000`) |
| `Alt+O` | Mint token **Remote read-only** | mặc định 1 giờ |
| `Alt+T` | Mint token **Remote read-only** ngắn hạn | 10 s (`TOKEN_SHORT_TTL_TICKS = 100`) |
| `Alt+R` | Thu hồi mọi token đang sống | — |

Nguồn: [`desktop_pair.rs`](../../user/programs/termsrv_qemu/desktop_pair.rs),
[`auth.rs`](../../lib/vifast-gateway-core/src/auth.rs), journal
[`kt865b-ws-auth-20261220.md`](../../agent/JOURNAL/kt865b-ws-auth-20261220.md) §2.
Token lấy 32 B từ RNG guest; thiếu RNG ⇒ fail-closed (`pair fail … reason=no-entropy`, audit
`Rejected(pair_denied)`), không có token yếu. Token chỉ phát một lần trên dòng Local, không vào
audit/WS/cây/log `<UIGW>`; reboot guest làm mất registry (token chết). `Alt+O`/`Alt+T` là
`RemoteReadOnly`: `RequestWrite` ⇒ `Forbidden`.

## 4. Web: nhập token và kết nối

1. Mở `http://127.0.0.1:8787/`.
2. Nhập token vào ô **Token** (`input#token`, `type=password`, `autocomplete=off`) rồi bấm
   **Kết nối** (`#btn-connect`).
3. Web gọi `new WebSocket(wsUrl, ['vifast-ui', 'vifast-token.' + token])` — token đi qua
   `Sec-WebSocket-Protocol`, **không** URL/query/cookie/localStorage/sessionStorage, không auto-connect,
   không tự xin lease; token bị xoá khi rời trang. Với đường `Authorization`, client ngoài có thể gửi
   `Bearer vf1_…` (WS thô/Bearer) — không hỗ trợ trên trình duyệt.
4. Guest `/ws` là **authority duy nhất**: path phải đúng `/ws`; mọi query kể cả `?` rỗng ⇒ 403
   trước 101; thiếu/sai/giả/hết hạn/thu hồi token, scheme sai, header trùng/xung đột ⇒ 403; đúng ⇒ 101
   (subprotocol Web được echo `vifast-ui`), actor/scope lấy từ token (`Agent(2)`, `Remote(3)`).
   Tối đa 3 WS client; kết nối thứ 4 ⇒ `503` (không 101). Web không bao giờ là Local.
5. Cây ngữ nghĩa do guest phát; Web chỉ hiển thị bằng `textContent`, không tự nhận Local/Confirm.

Nguồn: [`kt865b-ws-auth-20261220.md`](../../agent/JOURNAL/kt865b-ws-auth-20261220.md),
[`guest-direct-web.sh`](../../test/boot/guest-direct-web.sh),
[`guest-ws-direct.sh`](../../test/boot/guest-ws-direct.sh).

## 5. Làm gì trong desktop

- **Terminal** (cửa sổ 0): shell thật của guest. Phím native đi vào shell khi focus cửa sổ 0.
- **Files** (focus bằng `Tab`): đọc `/` thật qua `fs.vidl`; `open` tệp ⇒ Preview (`cat`), `delete` ⇒
  `rm` thật + sync; thao tác ghi của **Local** đi qua gateway (lease → policy → backend → audit).
  Từ KT-873 (sửa cycle5 `b9b7d5d9b`): tạo tệp/thư mục, thư mục con và đổi tên bằng prompt nhập tên —
  khi focus Files: `Alt+N` tạo tệp, `Alt+M` tạo thư mục, `Alt+W` đổi tên mục đang chọn, `Alt+U` lên
  thư mục cha; trong prompt ASCII/Backspace, `Enter` gửi action, `Esc` huỷ. Cây Files: `Window "Files"` (action `create`/`mkdir`/`up`) có `ListItem` là **con trực tiếp**, kèm `Label "prompt"`
  (khi nhập) và `Label "editor"`; không còn `List` trung gian. `audit.log` bị ẩn/chặn.
- **Editor**: `Alt+E` mở tệp đang chọn; gõ chèn cuối buffer, `Enter`, `Backspace`, `Ctrl+S`/`Alt+S`
  lưu, `Alt+C` copy, `Alt+V` paste, `Esc` đóng. Giới hạn buffer `EDITOR_MAX = 4096` B (KT-873; xem
  [`limits.md`](limits.md)); buffer cấp trễ + tái dùng; lưu của Local có audit (KT-866/873).
  Trong Editor, IME preedit/commit hoãn đồng bộ metadata Label `editor` tới **sau** marker `ime:`
  (cycle5 `028cc157e`) ⇒ marker preedit/commit giữ `dseq=0`/`daudit=0`.
- **Processes**: danh sách tiến trình thật từ `PS_REPLY` (không parse console), tối đa 8 mục;
  nhãn `pid=<pid> state=<tên>` (`format_proc_label`; `KT-895` trả `DEBT-1`), cùng bảng tên với
  shell `ps` (`Ready`, `BlockedOnReply`, `Inactive`, …). Mọi action ghi (nếu policy cho phép) đi qua
  gateway/lease/Confirm/audit như trên.
- **Text / TextField — Notes** (cửa sổ 4, node `TextField "note"`, giá trị mặc định `ViFastOs`):
  gõ bằng IME native (mục 6); commit ghi node qua gateway `SetValue` (lease/policy/audit/Upsert),
  preedit không vào cây/`seq`/audit.
- Agent/Remote mặc định **read-only** cho tới khi Local cấp lease; hành động phá huỷ
  (`delete`/`mv`/`write`/`truncate`/`kill`/`reboot`/`shutdown`, `rename`…) của Agent/Remote trả
  `NeedsConfirmation` + mở modal Confirm **chỉ ở native**; Agent không thể tự duyệt (`Forbidden`).
  Local preempt được writer lease. Policy fail-closed khi audit Tamper/lỗi sink (không ghi backend).

## 6. Gõ tiếng Việt (IME)

- `Alt+I` vòng **Off → Telex → VNI → Off** (native, trong Terminal/Editor/TextField).
- Telex: `tieengs` + `Space` ⇒ `tiếng`; VNI: `tie61ng` + `Space` ⇒ `tiếng`; `Backspace` sửa từ
  trong preedit; `Enter`/space/dấu câu chốt preedit; `Esc`/`Tab`/`Ctrl`/`Alt`/mất focus huỷ preedit.
- Preedit hiển thị native (status bar/Editor/FieldView) nhưng **không** vào cây/`seq`/audit/log nội
  dung; log chỉ `len`/`dseq`/`daudit`/`heap`. Giới hạn `[TK]`: preedit ≤ 128 B, ≤ 24 phím thô.
- **Web boundary**: node `TextField` trong cây được render `<input readOnly inputmode="none"
  data-ime="guest">`; browser **không compose** ô trong cây — `keydown` thô đi thành
  `Action::Input(RawKey)`, `composition*`/`beforeinput` bị chặn; preedit/commit do guest gửi về
  (span preedit, `Commit`/`PassThrough` ⇒ `SetValue`); `Alt+I` ⇒ `ToggleIme`; blur ⇒ `Blur`.
  **Chrome ngoài cây** (ví dụ ô token) vẫn compose bằng trình duyệt bình thường.
- Gating `FieldKind`: Terminal/Editor/Text compose; Password/URL/Number/None không compose. v0.1
  **chưa có ô native** cho Password/URL/Number (chỉ chứng minh ở service + host test). Web chưa gửi
  `Surrounding` (chèn/xoá tại con trỏ/vùng chọn Web đã hỗ trợ — KT-903/904; Tab focus giữa các ô — KT-905); app field chưa test QEMU vì ảnh
  `app-rig-kt872` dùng stub IME ZST. Chi tiết: [`limits.md`](limits.md).
- Bằng chứng IME: `kt880-ime.sh` **21/21** (nhánh KT-880; đo lại trên merge cycle5 theo commit
  `028cc157e`), `kt880b-textfield.sh` **14/14** (nhánh KT-880b; ngoài T2); host `text_field`
  **5/5**, `ime` **11/11**, `web_app` **2/2**. T2 cuối **118/118** (gồm `editor.sh` 15/15,
  `desktop.sh` 21/21, `desktop-sync` 16/16); xem [`../releases/v0.1.0.md`](../releases/v0.1.0.md) §8.

## 7. Audit và xác minh

- Mọi hành động (kể cả bị từ chối/chờ duyệt) ghi audit bền trong guest (`/audit.log`, VFAU, CRC +
  hash-chain SHA-256); mỗi record bền xong mới phát head. Audit không chứa token/plaintext/preedit/nội
  dung gõ.
- Boot (có `virtio-rng-pci`) sinh **tag boot** 32 B và phát marker
  `# [UIGW] audit-head v=1 tag=<64hex> seq=<u64> hash=<64hex> len=<u64>` qua serial (nay launcher
  ghi vào `$LOGDIR/serial.desktop.log`; không qua edge/Web). Thiếu RNG ⇒ không head
  (`# [UIGW] audit-head-absent err=no-rng`), fail-closed.
- Host xác minh bản trích `/audit.log` + head + anchor store bằng CLI. Sau khi dừng QEMU, trích
  audit từ đĩa bằng `vifast-fsutil` rồi dùng binary `vifast-uigw` vừa build (hoặc trong
  `artifacts/release-v0.1.0/`):

```bash
TD="${CARGO_TARGET_DIR:-$PWD/kernel/target}"
LOGDIR="${VIFAST_OS_LOG_DIR:-${TMPDIR:-/tmp}/vifast-uigw-desktop}"
"$TD/release/vifast-fsutil" get os-desktop.img /audit.log > /tmp/vifast-audit.log
"$TD/debug/vifast-uigw" audit-verify --log /tmp/vifast-audit.log \
    --serial "$LOGDIR/serial.desktop.log" --anchor /tmp/vifast-anchor.txt --init-anchor
# lần sau bỏ --init-anchor (TOFU chỉ ghim head tốt đầu tiên);
# tuỳ chọn: [--strict] [--no-update-anchor]
# exit 0 OK; 2 TAMPER / TRUNCATED / ROLLBACK; 3 UNVERIFIED (UNANCHORED_TAIL/TORN/LEGACY/NO_ANCHOR); 1 lỗi
```

  `--init-anchor` là TOFU: ghim head tốt đầu tiên thành anchor; anchor ghi atomic/đơn điệu, chỉ ghi
  sau verify OK, **không** do edge ghi và không nằm trên đĩa guest. Giới hạn: không phát hiện cắt
  đuôi nếu không có anchor/head ngoài; legacy không nối chuỗi; chưa lock anchor đa tiến trình.
  Launcher tạo tệp serial mới mỗi lần chạy (xoá/tạo trước khi QEMU mở) — lưu bản serial cũ nếu
  cần verify xuyên reboot. Nếu dùng gói phát hành: thay `$TD/release/vifast-fsutil` và
  `$TD/debug/vifast-uigw` bằng `artifacts/release-v0.1.0/vifast-fsutil` và
  `artifacts/release-v0.1.0/vifast-uigw`.
- Quy trình thực tế (harness): `test/boot/kt866b-audit-head.sh` (34/34) chứng minh 2 boot, tamper,
  cắt đuôi, torn, rollback, no-RNG; `test/boot/kt865-auth.sh` (15/15) chứng minh mint/revoke/expire
  + chuỗi audit. Bằng chứng: journal [`kt866b-audit-head-20261220.md`](../../agent/JOURNAL/kt866b-audit-head-20261220.md),
  [`kt865-auth-core-20261220.md`](../../agent/JOURNAL/kt865-auth-core-20261220.md) và thư mục
  `agent/JOURNAL/kt865-auth-core-20261220/`.

## 8. Reboot & restore

- Tắt QEMU (hoặc action `reboot`/`shutdown`, cần quyền/Confirm như mọi action phá huỷ) rồi chạy lại
  launcher với cùng `--disk`: dữ liệu trong `/` còn nguyên (đĩa raw bền, không format lại); token
  registry mất theo boot (phải mint lại).
- Audit bền sống qua reboot (`audit-persist` 10/10; `kt866b` boot 2); verify bằng `audit-verify`
  với anchor cũ sẽ phát hiện rollback/cắt đuôi.
- Token/pairing/lease: lease không sống qua reboot; Local preempt lease bất cứ lúc nào.
- Serial log: mỗi lần chạy launcher là tệp mới (`$LOGDIR/serial.desktop.log`); lưu bản cũ trước
  khi reboot nếu cần giữ head marker cho `audit-verify`.

## 9. Không phải sản phẩm (đừng dùng làm sản phẩm)

Theo `KT-877`/`KT-881` (`tools/check-product-path.py`), các đường sau là **dev/test**:
`vifast-uigw serve`/`hub`/`hub --desktop-relay` (host relay, console-parse, `?role=`/`?id=`,
`role=local` loopback); `./bin/vifast ui`/`ui os`/`ui live` (Web Desktop/hub dev); `DemoWorkspace`/
fixture; `--fault` harness; TLS edge `tools/uigw-edge.py` (dev preview, **không phải TLS sản phẩm** —
xem [`edge-tls-dev.md`](edge-tls-dev.md)). Không dùng console-parse/host relay/`?role=` trong bản
phát hành; không tuyên bố TLS/ tamper-proof trong guest.

## 10. Kiểm nhẹ (không chạy QEMU)

```bash
bash -n tools/uigw-desktop.sh tools/make-sample-disk.sh tools/release-v0.1.0.sh
bash -n tools/workflow-agent-demo.sh
node --check tools/vifast-uigw/web/app.js   # và proto.js nếu cần
python3 tools/check-doc-links.py --root .
./bin/vifast-agentctl lint                   # nếu có, nhẹ
```

Ví dụ workflow Agent đầu-cuối + bằng chứng tái dùng: [`workflow-agent.md`](workflow-agent.md) và
[`../../tools/workflow-agent-demo.sh`](../../tools/workflow-agent-demo.sh).
