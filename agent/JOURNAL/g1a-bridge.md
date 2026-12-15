# G1-a — bridge console ↔ Gateway ở host (`KT-739`)

**Phạm vi**: **0 dòng** `kernel/`, **0 dòng** `spec/`, 0 phụ thuộc mới. Chỉ `tools/vifast-uigw` (+ thêm
hàm thuần vào 2 crate lõi sẵn có). Tầng kiểm: T0/T1 + `cargo test -p vifast-uigw`; T2 gom theo đợt
tích hợp (`D2-371`).

## 1. Vì sao làm lát này trước

Recon `agent/JOURNAL/recon-g1.md` chốt: `MAX_PROCS = 6` **kín 6/6** nên `user/uigw` là tiến trình
thật phải mở `DM-02` + sửa kernel + T2 (G1-b). Nhưng **đường lui 0-kernel** đã đủ cho DoD "browser
thấy danh sách tiến trình **thật**": kênh byte của chardev QEMU đã chở được text console, và shell
sản phẩm đã in bảng `# shell: ps n=N` + `  pid=… state=…`. G1-a biến kênh đó thành dữ liệu cho
`Gateway` ⇒ hết chờ kernel.

## 2. Luật kênh (đây là phần dễ sai nhất)

Một ống byte chở **hai** loại dữ liệu:

```
… text console (không chứa 0x00) … 0x00 COBS(payload) 0x00 … text … 0x00 COBS(payload) 0x00
```

* `0x00` **mở** khung; `0x00` kế tiếp **đóng** khung; byte ngoài khung là text console.
* Vì `frame::encode` chỉ thêm `0x00` ở **cuối**, khung **bắt buộc** có `0x00` mở. Thiếu byte mở ⇒
  body rơi vào text và `0x00` cuối lại mở một khung mới ⇒ **mất khung** (có test riêng ghi nhận
  đúng hành vi này, không "sửa" bằng cách nới luật).
* Khung hỏng (`COBS` sai/`Event` lạ) chỉ **đếm** `frames_bad`, không panic, không đổi trạng thái đã áp.

## 3. Đã thêm gì

| Tệp | Nội dung |
|---|---|
| `lib/vifast-gateway-core/src/store.rs` | `TreeStore::replace_from_snapshot(root, nodes)` — kiểm **trước** khi cài (gốc `Role::Root`, không `NodeId` trùng, cha↔con đối xứng, không mồ côi/vòng lặp), lỗi không để lại cây nửa vời |
| `lib/vifast-gateway-core/src/gateway.rs` | `Gateway::ingest(&Event)` — `Snapshot` thay cây rồi phát cho client đã `Attach` (đúng ngữ nghĩa nhánh attach); biến thể khác trả `Err` thay vì đoán |
| `tools/vifast-uigw/src/bridge.rs` | `Bridge`: máy trạng thái text/khung, `attach()`, `feed()`, `take_text()`, `stats()` (`# bridge: bytes=… text=… frames_ok=… frames_bad=… events=…`); `parse_ps_text` + `ps_snapshot` + `ps_event` |
| `tools/vifast-uigw/src/bridge_cli.rs` | Lệnh `vifast-uigw bridge --serial tcp:HOST:PORT [--log tệp] [--ps-cmd 'ps\n'] [--frames N] [--timeout-ms] [--wall-ms] [--root NHÃN]` |
| `tools/vifast-uigw/tests/{bridge,bridge_cli}.rs` | 10 ca host (0 QEMU): text/khung lẫn nhau, khung liền nhau, khung hỏng, thiếu `0x00`, Snapshot → `ClientMirror`, Snapshot sai bị từ chối **không** đổi cây, bảng `ps`, `ps_snapshot`; và 5 ca **CLI thật** trên TCP giả lập console |
| `tools/vifast-uigw/src/hub_cli.rs` + `server.rs` (`ingest_events`, `append_console`, `set_command_sink`) + `tests/hub.rs` | **G1-a2 + G2-hosted**: lệnh `hub` = HTTP/WS **và** bridge console trong **một** tiến trình ⇒ browser thấy danh sách tiến trình thật **và** terminal hai chiều; 6 ca: Snapshot → WS client, Snapshot hỏng không bẩn cây, khung guest → Bridge → server, text console vào nút `Terminal`, lệnh browser ra `CommandSink` (không chạy demo), scrollback bị cắt trần |

`--ps-cmd` hoạt động đúng như console thật: bridge chờ **byte đầu tiên** của guest rồi mới bơm lệnh
(không bơm trước khi boot xong), đọc tới khi im lặng `PS_IDLE` hoặc hết `--wall-ms`, dựng
`Event::Snapshot` rồi nạp **thẳng** vào gateway của bridge — nên `frames_*` vẫn chỉ đếm khung **thật**
của guest (luật số: không trộn số giả vào số đo).

## 3b. Đường browser (G1-a2)

```bash
./target/debug/vifast-uigw hub --bind 127.0.0.1:8787 \
  --serial tcp:127.0.0.1:7000 --ps-cmd 'ps\n' --log /tmp/console.log
# http://127.0.0.1:8787/  →  cây ListItem "pid=1 state=Running" … lấy từ console THẬT của QEMU
```

`hub` không chết khi console chưa có (kênh chưa mở ⇒ in cảnh báo, web vẫn phục vụ) — đúng tinh thần
"UI tách khỏi nguồn dữ liệu": kênh đứt chỉ mất dữ liệu, không mất phiên.

## 3c. G2-hosted: console ↔ terminal hai chiều (không đổi kernel)

`hub` còn nối **hai chiều** trên cùng kênh console:

* **guest → browser**: text console được `append_console` vào nút `Terminal` (cắt trần 32 KiB, không
  cắt giữa ký tự UTF-8) ⇒ browser thấy log chạy thật; `Event::Upsert` vẫn do gateway cấp `seq`.
* **browser → guest**: `DemoWorkspace` có `CommandSink`; khi cắm sink, `Invoke{name:"run"}` trên nút
  `Terminal` **không** chạy demo cục bộ nữa mà đẩy lệnh ra chardev (qua policy/lease của gateway như
  mọi hành động ghi khác). Không cắm sink ⇒ hành vi demo cũ nguyên vẹn (24 test G0 không đổi).

## 3d. Dữ liệu **có cấu trúc** từ ảnh thật, vẫn 0 dòng kernel (`KT-739f`)

`--ps-cmd` đọc **text** nên phụ thuộc khuôn in của shell. Để hết phụ thuộc đó mà **không** mở tiến
trình mới (`MAX_PROCS` đang kín 6/6 ⇒ cần `DM-02` + T2), shell U-mode tự phát **khung `Snapshot`**
ngay sau bảng `ps` trên **cùng** dòng console:

```text
# shell: ps n=3
  pid=1 state=Running
  …
<0x00><COBS(payload Event::Snapshot)><0x00>
# shell: ps-frame n=3 bytes=…
```

* Console U-mode chỉ có **một** người đọc và shell là người đọc đó ⇒ shell là chỗ tự nhiên phát khung;
  không thêm endpoint, không thêm tiến trình, không đụng `spec/`.
* Shell là `no_std` **không có allocator** và `build.rs` chỉ biên dịch shim + chương trình ⇒ **không**
  link được `vifast-ui-proto`, nên encoder được viết tay đúng khuôn `msg.rs` (uv LEB128, iv zigzag,
  `opt_*` một byte hiện diện, `state = ENABLED`).
* Vì là **bản cài đặt thứ hai** của cùng khuôn, có test `lib/vifast-ui-proto/tests/ps_frame.rs` so
  **byte-for-byte** với encoder chuẩn (`encode_event`) trên 3 ca (3 tiến trình; 0 và 8 tiến trình;
  pid lớn + `suspended`). Test này đã bắt **hai** lỗi thật khi viết: thiếu `uv(len)` trước nhãn và
  ghi `state = 0` thay vì `ENABLED`.
* Chốt cuối ở ảnh thật: `test/boot/product-riscv64.sh` gửi thêm `ps` và đòi dòng
  `^# shell: ps-frame n=[1-9][0-9]* bytes=[0-9]+$`; muốn đọc lại khung từ log thì
  `vifast-uigw bridge --serial file:<log> --frames 1` (hoặc `tools/uigw-demo.sh --from-log <log>`).

## 3e. Tệp và kiểm toán — hai cửa sổ nữa, vẫn không đụng kernel (`KT-739j`/`KT-739k`)

* **Files (guest)**: shell đã in `  f <tên>` / `  d <tên>` **trước** dòng tổng kết `# shell: ls n=… path=…`.
  `parse_ls_text` đọc đúng thứ tự đó (chỉ nhận lần liệt kê **hoàn chỉnh**, lấy lần **cuối**), `hub
  --ls-every-ms` hỏi lại theo nhịp, cửa sổ `Files (guest)` xoá mục cũ và thêm mục mới. Phát lại log
  QEMU thật cho `f hello.elf`, `f u1a.elf` (ảnh sản phẩm in ra khi chạy `ls` ở `/`).
* **Audit**: `GET /audit` trả **JSONL** từ `policy().audit_log()`; `hub --audit-log <tệp>` ghi **nối**
  các bản ghi mới (theo dõi số bản ghi, không đọc lại toàn bộ). Demo chạy một lệnh **qua agent** và in
  bản ghi thật:

  ```text
  {"seq":27,"tick":10,"client":3,"actor":"agent:1","action":3,"node":3,
   "summary":"invoke(3, run, Text(\"echo demo-audit\"))","outcome":"allowed"}
  ```

  Đây là "audit ghi bền" **mức host** (tệp trên máy chạy bridge); bền trong ảnh cần `fssrv` ⇒ `DM-11`.

## 3f. Hai tab, nối lại và cái nhìn của người vận hành (`KT-739l`/`KT-739m`)

* **Hai tab**: cùng một cây, cùng `seq`. Test dựng 2 client WS thật (`local` + `remote#2`), đẩy một dòng
  console ⇒ **cả hai** nhận `Upsert` và thấy cùng nội dung.
* **Nối lại**: trang giữ trạng thái của nó và xin `Attach { last_seq }`.
  - `last_seq == seq` ⇒ gateway **không** gửi lại `Snapshot`, chỉ `Ack` (đo bằng: mirror của client mới
    **rỗng**, chứng minh không có Snapshot lén).
  - `last_seq` nằm trong cửa sổ log ⇒ phát **delta** đúng `seq+1` liền mạch.
  - `last_seq` đã rơi khỏi cửa sổ log (đẩy > `MAX_EVENT_LOG = 256` sự kiện) ⇒ tự rơi về `Snapshot`
    đầy đủ (mirror dựng lại được cây) — đúng luật "không chắc thì đồng bộ lại toàn bộ".
* **Người vận hành thấy gì**: trang chủ thêm bảng **Cây ngữ nghĩa** (dump mọi nút, nên cửa sổ do guest
  đẩy lên như `Processes`, `Files (guest)` hiện ra dù bảng điều khiển riêng chưa biết chúng) và bảng
  **Kiểm toán** poll `GET /audit` mỗi 2 giây — cùng dữ liệu agent đọc, không phải log riêng.

## 3g. Chạy **sống**: QEMU thật → hub → cây ngữ nghĩa, một lệnh (`KT-739n`)

`bash tools/uigw-live.sh` (thêm `--build` nếu ảnh chưa có) làm đúng chuỗi thật:

1. dựng ảnh `--features product-shell` cho riscv64 (nếu `--build`);
2. bật QEMU với `-serial tcp:127.0.0.1:<port>,server=on,wait=off` (kernel thật, OpenSBI thật, đĩa rỗng);
3. `vifast-uigw hub` nối vào cổng đó, bơm `ps` mỗi 1,5 s, ghi console ra tệp;
4. client `agent --tree` in **đúng cây browser thấy**, rồi script in bằng chứng máy đọc được và thoát 0.

Kết quả một lần chạy (guest thật, pids đổi mỗi lần boot):

```text
# shell: ps n=3
  pid=38 state=Ready
  pid=40 state=Ready
  pid=42 state=Ready
# shell: ps-frame n=3 bytes=125 hex=000301…020100
# live: OK — shell thật trả về danh sách tiến trình, khung Snapshot đi qua bridge
```

Cây in ra có `Processes` (`pid=38/40/42 state=Ready`), `Terminal` giữ nguyên console. Đây là bằng chứng
**sống** cho G1/G2-hosted; đường phát lại (`--from-log`) vẫn dùng khi không muốn bật QEMU.

Thêm `--two-tabs` để đóng dấu **G3 trên guest thật**: tab A (`local`, có lease) gõ `echo live-a` ⇒ shell thật
chạy, tab B (`remote`, chỉ đọc) thấy **cùng** nội dung, và `GET /audit` trả đúng bản ghi:

```text
# live: tabA live-a=1 pid=4 | tabB live-a=1 pid=4
{"seq":359,"tick":21,"client":2,"actor":"local","action":3,"node":3,
 "summary":"invoke(3, run, Text(\"echo live-a\"))","outcome":"allowed"}
# live: audit allowed=1
```

Thêm `--fs` để đóng dấu **G2 Files trên ảnh thật**: đĩa format bằng `vifast-fsutil` + `/hello.elf`, ảnh
`--features product-fs`, `hub --ls-every-ms 2500` ⇒ guest mount được (`# fs: medium=virtio-blk … used=19`)
và `ls` trả `f hello.elf`; cây in ra có **`Files (guest)`** với `ListItem label=Some("f hello.elf")`.

Mỗi mục tệp guest mang **hành động** `open`/`delete` và được đăng ký với backend (`register_guest_file`):
bấm `open` ⇒ `cat <path>`, bấm `delete` ⇒ `rm <path>` **trên shell thật** (qua policy/lease như mọi action).
Cùng một lần chạy `--fs`, script còn gõ `rm /hello.elf` qua agent rồi đòi bằng chứng của **guest**:

```text
# shell: rm path=/hello.elf ok
# live: rm trên guest = ok
# live: ls sau khi xoá = n=0 ⇒ Files (guest) rỗng theo dữ liệu mới
```

Test in-process tương ứng: `guest_file_delete_routes_to_shell_command` — client `local` xin lease, gọi
`delete` trên mục `f hello.elf`, sink nhận đúng `rm /hello.elf`.

## 3h. Scope chặn thật: agent gửi dồn bị hạn mức, audit ghi `rejected` (`KT-739p`)

`agent --spam <n>` xin writer lease rồi gửi `n` hành động liên tiếp, đếm `Ack`/`Rejected` và lý do đầu
tiên. Chạy sống trên QEMU (`bash tools/uigw-live.sh --g4`):

```text
# spam: sent=35 ok=30 rejected=5 first_reason=RateLimited
# live: scope chặn 5 hành động vượt hạn mức
# live: audit ghi rejected=1
```

Đúng luật `ActorScope::agent_default()`: 30 hành động mỗi cửa sổ; phần vượt bị `Rejected{RateLimited}` và
`GET /audit` ghi `"outcome":"rejected:…"` — tức scope **có tác dụng** với agent thật, không chỉ trên giấy.
Test in-process tương ứng: `agent_rate_limit_rejects_extra_actions` (30 allowed + 5 rejected + audit).

## 3i. Mất mạng rồi nối lại **trên QEMU thật** (`KT-739q`)

`agent --resume-test` làm đúng kịch bản ba bước trong **một** tiến trình, trên gateway thật:

1. tab B (`remote`, chỉ đọc) attach, ghi nhớ `seq` từ `Ack`;
2. **đóng** B (mất mạng); tab A (`local`) xin lease và gõ một lệnh ⇒ console guest đổi, sự kiện sinh ra
   trong lúc B vắng mặt;
3. B nối lại bằng `Attach { last_seq }` ⇒ gateway gửi **delta**, **không** gửi `Snapshot`.

Chạy sống (`bash tools/uigw-live.sh --g3`):

```text
# resume: last_seq=347 delta_after_ack=0 nodes=5 snapshot=0 text_ok=1
# live: nối lại nhận delta, KHÔNG nhận Snapshot
```

`nodes=5` là cây dựng lại **chỉ từ delta** (Terminal + Files + Processes rỗng), `snapshot=0` chứng minh
không có Snapshot lén, `text_ok=1` chứng minh thấy đúng lệnh đã gõ trong lúc mất mạng.

## 3j. Phá huỷ cần **người duyệt**: hai pha `NeedsConfirmation → Local Confirm` (`KT-739r`)

`agent --delete <nhãn>` gửi `Invoke{delete}` trên nút workspace; policy coi `delete` là **phá huỷ** nên
gateway không làm ngay mà trả `Rejected{NeedsConfirmation{ticket}}` và phát `ConfirmRequest` cho các client
`Local`. `agent --confirm <ticket>` (chỉ `Local`) duyệt ⇒ backend chạy thật, sự kiện `Remove` phát cho mọi
tab, audit ghi `confirmed:<ticket>`.

Chạy sống (`bash tools/uigw-live.sh --g4b`):

```text
# delete: ticket=1 reason=needs-confirmation
# confirm: ticket=1 approve=1
# live: duyệt xong README.txt đã bị xoá
# live: audit ghi confirmed=1
```

Test in-process: `destructive_action_needs_local_confirmation_then_applies` — chưa duyệt thì tệp còn
nguyên; duyệt xong `Remove` và audit `confirmed`; agent/remote **không** tự duyệt được (luật `Forbidden`).

## 3k. Renderer **không dùng browser** — lát đầu của G5 (`KT-739s`)

`vifast-uigw render --addr <hub> --out ui.svg` đọc **đúng cây Semantic UI v1** rồi vẽ **SVG**: mỗi
`Role::Window` một cột, `Terminal` là text monospace (ngắt theo độ rộng cột), `List`/`ListItem` có
bullet, mọi nhãn đều **thoát XML**. Đây là bằng chứng protocol đủ cho một renderer khác hẳn DOM.

Chạy sống từ cây QEMU thật (`bash tools/uigw-live.sh --fs --render /tmp/g5-ui.svg`):

```text
# render: nodes=13 out=/tmp/g5-ui.svg bytes=3103
# live: render ok 3103 B ⇒ /tmp/g5-ui.svg
```

SVG sinh ra có 3 cột `Terminal`/`Files (guest)`/`Processes`, 31 phần tử `<text>`, tiêu đề đã thoát
(`hub &amp; &lt;svg&gt;`); mỗi cửa sổ có `<clipPath>` riêng để chữ không tràn khung. Bản mẫu để trong
[`g5-render-example.svg`](g5-render-example.svg) (mở bằng browser/Preview là thấy). Test: `svg_contains_windows_and_text`, `svg_handles_empty_tree`,
`svg_renders_guest_window_and_escapes_label`, `cli_render_writes_svg_from_live_hub` — 4/4.

**Hai lỗi thật gặp khi làm lát này** (đã sửa, có test):

1. `hub --ls-every-ms` gửi `ls` theo đồng hồ **trong lúc guest đang bận** ⇒ dòng bị cắt
   (`# shell: ls n=#`), parser đọc rác và cửa sổ `Files (guest)` nhấp nháy rỗng/có. Sửa: chỉ gửi
   lệnh mới khi thấy prompt `shell>` (điều tiết theo prompt, không theo đồng hồ).
2. Thư mục **rỗng** (`ls n=0`) từng **không** xoá mục cũ vì `parse_ls_text` trả `[]` cho cả "chưa có
   lần liệt kê" và "rỗng". Sửa: thêm `parse_ls_count` (đọc `n=` của dòng tổng kết gần nhất) ⇒ `n=0`
   gọi `ingest_guest_files(&[])` để xoá; test `guest_files_window_is_cleared_when_listing_becomes_empty`.

## 3l. Một lệnh cho người bàn giao + panel guest trên web (`KT-739t`)

* `./bin/vifast ui` → `tools/uigw-demo.sh --poll` (không cần QEMU, thấy cây + `Processes` + `Files (guest)`).
* `./bin/vifast ui live [--fs] [--two-tabs --g3 --g4 --g4b] [--render F]` → chạy QEMU thật.
* `./bin/vifast ui build` → dựng ảnh rồi chạy live.
* Web có **panel riêng** `Tiến trình trên guest` (`#proc-list`) và `Tệp trên guest` (`#guest-list`): dựng từ
  cửa sổ `Processes`/`Files (guest)` do guest đẩy lên; nút **Mở/Xoá** chỉ hiện khi nút có hành động
  `open`/`delete` ⇒ bấm là `cat`/`rm` thật trên shell (qua policy/lease). Kèm bảng dump toàn cây để
  debug và bảng kiểm toán poll `GET /audit`.

## 3m. Renderer **raster** — PNG bằng đúng font 8×8 của GPU console (`KT-739u`)

`vifast-uigw render --out ui.png` vẽ cùng cây ra **PNG 960×640** (RGB8). Điểm đáng nói: bảng glyph dùng
lại `vifast_virtio::gpu::FONT_8X8` — **đúng** bộ chữ mà `gpu_console` trong guest blit, không chép lại
(`glyph_pixel`: `bits[row] >> col & 1`), nên host và guest cùng một khuôn chữ.

* Không thêm crate ảnh: PNG tự đóng gói (signature/IHDR/IDAT/IEND, CRC32 tự tính, zlib **stored block**
  + Adler32) — test kiểm từng CRC, NLEN = ~LEN, giải nén ra đúng raw, Adler32 khớp.
* Layout: mỗi `Window` một cột, `Terminal` xanh, `List`/`ListItem` vàng, `Label` xanh dương; ký tự
  ngoài ASCII 32..126 bị bỏ (font chỉ có ASCII) nên chữ Việt có dấu đã hiện đủ (bảng 16×16, `KT-757`/`KT-773`), không
  phải lỗi dữ liệu.
* Chạy sống từ QEMU: `bash tools/uigw-live.sh --fs --render /tmp/g5-ui.png` → `# render: nodes=13 …
  fmt=png bytes=1844048`; ảnh 960×640 mở được bằng mọi trình xem.
* Test: `png_has_valid_chunks_and_dimensions`, `png_zlib_stored_stream_is_decodable`,
  `png_raster_has_pixels_where_text_is_drawn`, `cli_render_png_by_extension` — 8/8 test render.

## 3n. Xem lại bằng chứng **không cần QEMU**: `render --from-log` + `--scale`

`vifast-uigw render --from-log <log QEMU> --out ui.png --scale 2` phát lại log qua đúng đường giải mã
(`Bridge` + `HexFrameScanner`), rồi dựng ảnh 2 cửa sổ: **Console (log)** (nguyên text, cắt 6 000 ký tự)
và **Processes** (bảng pid đọc từ log). Không cần QEMU/hub ⇒ dùng được khi đang chạy cổng hoặc trong
worktree khác.

```text
$ ./target/debug/vifast-uigw render --from-log /tmp/kt343-product.log --out /tmp/g5-log.png --scale 2
# render: nodes=8 out=/tmp/g5-log.png fmt=png bytes=7374708 scale=2 src=log
```

Ảnh 2× (1920×1280) đọc được OpenSBI banner + bảng `pid=45/47/49`; `--scale` phóng nearest-neighbour,
test kiểm IHDR 1920×1280. Test mới: `cli_render_from_log_without_qemu`, `cli_render_scale_doubles_png_dimensions`.

## 3o. Nối lại **sau khi log trượt cửa sổ** ⇒ gateway gửi Snapshot (`KT-739w`)

`MAX_EVENT_LOG = 256`: tab vắng đủ lâu (300 sự kiện) thì `last_seq` của nó rơi khỏi cửa sổ. Đúng luật,
lần `Attach { last_seq }` kế tiếp **không** trả delta nữa mà trả **Snapshot** (rồi Lease). Client nay đếm
`snapshot_seen` (kể cả Snapshot bị `attach()` đọc trước `Ack`) để phân biệt hai nhánh:

| Nhánh | Điều kiện | Bằng chứng |
|---|---|---|
| delta | `last_seq` còn trong cửa sổ | live `--g3`: `nodes=5 snapshot=0 snapshot_seen=0 delta_after_ack=…` |
| **Snapshot** | `last_seq` đã trượt | live `--g3b`: `last_seq=2 … snapshot_seen=1 overflow=300 text_ok=1` |

Chạy sống: `bash tools/uigw-live.sh --g3b` (tab B vắng trong lúc A gõ 300 lệnh). Test in-process:
`reattach_outside_event_window_gets_snapshot` (300 lệnh > 256 ⇒ đúng 1 Snapshot, text mới nhất có mặt).

## 3p. Scope: `remote` **không** lấy được lease, `local` ghi được (`KT-739x`)

`agent --try-write` xin lease rồi thử xoá `notes.txt`, in một dòng máy đọc được:

```text
$ bash tools/uigw-live.sh --g4b --g4c
# write: role=remote&id=9 lease=rejected:Forbidden outcome=no-lease
# live: remote bị chặn đúng (không có quyền ghi)
# write: role=local lease=ok outcome=ok
# live: local ghi được ⇒ notes.txt đã xoá
```

Điểm cần biết: client **luôn** phải xin **writer lease** (kể cả `local`), nên "Remote chỉ đọc" được
cưỡng chế ở tầng lease (`Rejected{Forbidden}`) **trước** khi tới policy hành động. Hai probe trả lease
ngay sau khi xong ⇒ chạy liên tiếp `--g4b` rồi `--g4c` không bị TTL 150 s chặn (đã gặp lỗi thật này).

Test in-process: `remote_cannot_obtain_write_lease_but_local_can_write`.

## 3q. Một lần boot, nhiều bằng chứng: `--all` + hai lỗi thật đã sửa (`KT-739z`)

`bash tools/uigw-live.sh --all --seconds 10` chạy trọn: `Files (guest)` + `rm`, hai tab, resume delta, phá huỷ
hai pha, scope remote/local, overflow⇒Snapshot, hạn mức agent, renderer — transcript mẫu ở
`agent/JOURNAL/g1-live-all.log`.

Hai lỗi thật phát hiện khi ghép chuỗi (đều đã có test):

1. **Khử trùng lặp theo `actor` làm mất lệnh**: `action_id` là bộ đếm **của từng kết nối**, nhưng
   gateway lưu cache theo `Actor` — hai tiến trình `local` đều gửi `action_id=3` ⇒ lệnh của tiến trình
   thứ hai bị coi là "gửi lại" và trả `Ack` **mà không chạy**. Triệu chứng: `--cmd 'echo live-a'` sau
   `--cmd 'rm …'` không hề tới guest. Sửa: khoá cache `(Actor, ClientId)` — `gateway.rs`; test
   `hai_client_local_cung_action_id_deu_chay`.
2. **Prompt-gate chết cứng khi lỡ lời nhắc**: kết nối console sau khi guest đã in `shell>` thì hub không
   bao giờ thấy prompt nên không gửi gì (console 0 byte). Sửa: nếu chưa nhận byte nào trong 3 s thì vẫn
   gửi một poll "bootstrap"; lệnh browser **xếp hàng** tới khi thấy prompt, và poll nhường chỗ khi hàng
   đợi không rỗng.

Thứ tự `--all` cũng được xếp lại (spam hạn mức xuống cuối) để các probe không giẫm chân nhau.
Hub còn **dọn cache khử trùng lặp** khi client ngắt (`dedupe.retain`), có `dedupe_len()` để đo; test
`nhieu_client_ket_noi_roi_ngat_khong_de_rac_cache` mở/đóng 40 kết nối rồi khẳng định cache rỗng và
server vẫn phục vụ client mới.

## 3r. Chẩn đoán sống không cần WS: `GET /health` (`KT-747`)

`curl http://<hub>/health` trả một dòng JSON với `seq`, `nodes`, `audit`, `dedupe_keys`, `clients`.
Trước đây muốn đo rò rỉ cache khử trùng lặp phải vào trong tiến trình; nay hub tự phơi số liệu.
Test: `health_endpoint_reports_live_counters` (attach + lease + một lệnh thật ⇒ có khoá dedupe và audit).

## 3s. Web UI sửa race/đồng bộ (`KT-751`)

Khảo sát tĩnh web (chưa có kiểm thị giác) cho thấy 7 lỗi: đổi role không xoá cây cũ + socket cũ
ghi đè trạng thái; nhánh `Remove` bỏ qua kiểm hở `seq`; bấm Mở đổi nhãn Preview nhưng giữ nội
dung demo cũ; mỗi `Ack` (heartbeat 5 s) dựng lại toàn bộ DOM phá focus; terminal tự cuộn đáy phá
việc đọc scrollback; panel rỗng trắng lặng; `decodeEvent` không có try/catch; audit không kiểm
`res.ok`. Đã sửa cả 7 trong `app.js` (+ CSS `min-width:0`), `open` đặt cả value Preview trỏ sang
Terminal. Test: `guest_file_open_routes_to_cat_and_updates_preview` (đỏ trước, xanh sau) + bổ sung
assertion HTTP cho `/app.js`/`/proto.js`, id duy nhất và nhãn panel ở `http_audit_route_serves_jsonl`.
Chưa kiểm thị giác bằng browser thật — ghi rõ để sau.

## 3t. Audit bền tối thiểu ở host: ghi + `sync_all` trước Ack (`KT-753` / `DM-11` lát host)

Trước đây hub poll audit mỗi 300 ms ra tệp (`flush`, không `sync_all`): hub chết trong cửa sổ
poll là mất entry cuối, host mất điện là mất cả khi đã ghi vào page cache. Nay `Policy` có sink
đồng bộ (`AuditSink`): `record_audit` gọi sink ngay trong cùng lượt xử lý, hub ghi một dòng JSONL
+ `sync_all()` **trước khi Ack chảy về client** — Ack đã về là bản ghi đã ở trên đĩa. Test thật:
spawn `vifast-uigw hub --audit-log`, gửi lệnh qua WS, nhận Ack, `SIGKILL` hub, đọc file còn dòng
`allowed` với summary của lệnh (mã poll cũ đỏ ở đây). Phần ghi trong guest qua `fssrv` vẫn chờ
đúng trigger của `DM-11` (audit sống qua reboot ảnh/mất điện host) — IPC đã đủ, không sửa spec.

## 3u. Renderer trong guest — lát MVP one-shot (`KT-754`)

Cây Semantic UI nay vẽ được **trong guest**: `user/gpusrv/src/render.rs` tô thẳng lên
framebuffer DMA bằng `fill_rect`/`draw_text` của `vifast-virtio` — đúng bảng `glyph16` 16×16 và
đường `flush` mà host `render_png.rs` dùng (một nguồn `D2-110A`), không canvas `Vec` 1,8 MB,
không `Gateway` trong guest, 0 dòng kernel/spec. Thử đầu nối vào `gpu_qemu` cho thấy ảnh
chụp PPM của ca terminal bị lần vẽ UI ghi đè (chấm ảnh của `gpu.sh` chụp ở cuối phiên) ⇒ đã
**rút đầu nối khỏi `gpu_qemu`** trong cùng đợt, giữ module + test host làm bằng chứng; ca QEMU
riêng cho UI (PPM riêng, không đụng ca terminal) là việc còn lại của lát này. Test host
`user/gpusrv/tests/render.rs` (5 ca) đếm pixel từ bảng font độc lập. Hai sửa đi kèm bắt buộc
để ảnh thật link được: thêm `vifast-ui-proto` vào danh sách `--extern` **trước** `gpusrv`
trong hai bảng `rlibs` của `kernel/vifast-kbin-riscv64/build.rs` (chỉ số extern là vị trí
trong bảng tại thời điểm biên dịch), và `extern crate alloc` trong `gpusrv`. Renderer thường
trú hai chiều vẫn là `DM-02`/`DM-04` khi có kịch bản thật kéo theo.

## 4. Cách chạy trên QEMU (G1-b, khi có `DM-02`)

```bash
# 1) QEMU chỉ bật chardev, không display
qemu-system-riscv64 … -display none \
  -chardev socket,id=uigw,host=127.0.0.1,port=7000,server=on,wait=off \
  -serial chardev:uigw
# 2) bridge ở host
./bin/…/vifast-uigw bridge --serial tcp:127.0.0.1:7000 --ps-cmd 'ps\n' --log /tmp/console.log
# 3) kỳ vọng: "# ps: n=<số thật> src=console" + "# bridge: bytes=… frames_ok=0 …" và text console
#    trong /tmp/console.log (grep -a được) — **không** cần kernel đổi gì.
```

Khi `user/uigw` có mặt (G1-b), guest tự phát `0x00 ++ COBS(Event::Snapshot)` sau mỗi `ps`; cùng lệnh
bridge chuyển sang đếm `frames_ok=1` và **không** cần `--ps-cmd` nữa.

## 5. Còn nợ (đã có phiếu)

* `DM-02` — `MAX_PROCS` 6→7 + `proc_uigw.rs` + 2 endpoint riêng cho `uigw` (G1-b, cần T2).
* `DM-03` — chiều browser → guest (input/resize): lệnh terminal trên **đường host** đã đi qua
  `CommandSink` (`KT-739c`; xem §3c, test `terminal_command_goes_to_console_sink_not_demo`), còn
  **resize**/stream tần suất cao từ guest vẫn **chưa** có: ring console hiện **một** người đọc
  (`uart_console::attach(shell.vspace)`) và bridge chỉ nhận TX từ guest.
* `DM-09` — `product-smp` từng đỏ oan `# tlb timeouts=1` dưới tải (đã cách ly làn; gốc kernel chờ sửa).
