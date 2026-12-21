# Giới hạn đo được + IME — ViFastOs v0.1.0 (phát hành; merge KT-880b + KT-873 + KT-874/875, cycle5)

**Phạm vi:** mọi giới hạn có số phải trích từ output máy/log trong repo (không viết tay). Bảng dưới
đây ghi **số — nguồn**; nhãn thiết kế `[TK]` khi là hằng trong code. Nền:
[`../hien-trang/05-ui-gateway.md`](../hien-trang/05-ui-gateway.md), [`quickstart.md`](quickstart.md),
[`security-model.md`](security-model.md), [`app-sdk.md`](app-sdk.md).

> **Trạng thái số (KT-875, đã phát hành v0.1.0):** các số **cổng cuối** của merge đã đo trên cây
> sạch và lưu log trong repo — T2 **118/118** (`83a08e1f9488`, wall 1.708.445 ms, inputs
> `bc6049c82e72db3b`, dirty=0), nightly --core **3/3** (`81b293585`), soak **7/7** (`d1639fbda`),
> `check` **PASS**, ELF merge **124/160**, ảnh `app-rig-kt872` merge **119/160** — xem
> [`../releases/v0.1.0.md`](../releases/v0.1.0.md) §8 và
> [`../../agent/JOURNAL/kt880b-873-merge-20261221/`](../../agent/JOURNAL/kt880b-873-merge-20261221/).
> Số nhánh/merge trích nguyên văn từ journal/log (ghi nguồn); **không** dùng số nhánh (123/130)
> làm số merge. Mã tham chiếu: merge `KT-880b` + `KT-873` + sửa cycle5 `028cc157e`/`83a08e1f9`
> (`WS_TX_CAP=1024`, compat `app-rig-kt872`, `Proc label` tên state sau `KT-895`, IME Editor hoãn metadata) và
> `KT-874` (docs/workflow demo) + `KT-875` (release tooling).

## 1. Trần ảnh & kernel

| Hạng mục | Số / kết luận | Nguồn |
|---|---|---|
| `termsrv_desktop.elf`, nhánh **KT-873** (LTO fat, `--features product-desktop`) | **123/160** (`PT_LOAD=115` + stack 7 + IPC 1); 401.928 B; sha256 `92f39f8ba05acbc303352dd18cf9b8ba85ea103e95d348867a1d433d1a904542` | [`kt873-sdk-files-editor-20261220.md`](../../agent/JOURNAL/kt873-sdk-files-editor-20261220.md) §"Số cuối cùng"; `logs/kt873-build-lto4.log` |
| `termsrv_desktop.elf`, nhánh **KT-880b** (không LTO) | **130/160** (`PT_LOAD=122`); 426.504 B; sha256 `dfe3107219230cc74ca570acacf9e9194d5cf08026c28695aad77f1d286483c9` | [`kt880b-textfield-web-20261220.md`](../../agent/JOURNAL/kt880b-textfield-web-20261220.md) §2.5 |
| Trước KT-873 (base merge KT-880+KT-872) | 129/160; 422.408 B | journal KT-880b §2.5; `agent/STATE.md` |
| **Merge cuối KT-880b + KT-873 (product-desktop, LTO)** | **124/160** (`PT_LOAD=116` + 7 stack + 1 IPC); 406.024 B; sha256 `259db6bcf4e4859c7ff7b7316538430820c39e1c28dd23a848ab1fe04142ca86` | T2 pass3 `@83a08e1f9488` (`/tmp/kt880b-873-t2-pass3-20261221.log`); [`../releases/v0.1.0.md`](../releases/v0.1.0.md) §8 |
| Ảnh `product-desktop,app-rig-kt872` (KT-872, trước LTO KT-873) | 118/160; 377.352 B; sha `7637e7d5…` | [`kt872-sample-app-20261220.md`](../../agent/JOURNAL/kt872-sample-app-20261220.md) §2 |
| **Ảnh `app-rig-kt872` merge cuối (compat direct tree, LTO)** | **119/160** (`PT_LOAD=111` + 7 stack + 1 IPC); 385.544 B; sha256 `3025c6614c0fe520676297bb6d1a381bc8aa4b41f50c6ec6de7ce7f67366921f` — compat giữ root app=10 + heap 64 KiB đủ relaunch (`028cc157e`); đo trên cây sửa cycle5 trước commit tài liệu `028cc157e`/`83a08e1f9` | commit `028cc157e`; [release notes](../releases/v0.1.0.md) §7–8 |
| Cap/ratchet ELF | `MAX_INIT_PAGES` profile-gated **160** (`profile-general`: `product-general/smp/desktop`) / **96** (`product-all`); build script in `KT-888 ratchet termsrv_desktop.elf: used/cap` và **panic** nếu `used > cap`; biên: 160 boot OK, 161/160 bị từ chối `kind=Image` (fail-soft, 0 PANIC) | [`kt888-tran-trang-20261220.md`](../../agent/JOURNAL/kt888-tran-trang-20261220.md) §1–2 |
| Kernel 2 MiB headroom (ảnh `app-rig`) | no-LTO **136/160** ⇒ boot **PANIC** `mmu: guard khong o 0x8040_0000` (`.perhart` kết thúc `0x80402C00 > 0x80400000`, vượt miền kernel 11.264 B); baseline còn ~17,4 KB headroom, ảnh `app-rig` chỉ chịu ELF ≤ ~+4 trang ⇒ buộc **LTO fat** đưa ELF về **123/160** (boot OK, `desktop.sh` 21/21) | [`kt873` journal](../../agent/JOURNAL/kt873-sdk-files-editor-20261220.md) §"Phát hiện chặn: kernel 2 MiB cho ảnh `app-rig`" |
| Mục tiêu M3/M4 (ROADMAP) `[TK]` | M3 ≤ 140/160; M4 ≤ 148/160; trần 160 | `docs/ROADMAP.md` §3g (M3/M4) |

## 2. Heap & bộ nhớ

| Hạng mục | Số / kết luận | Nguồn |
|---|---|---|
| Heap `termsrv` (desktop) | cap **65536 B**; harness yêu cầu `used < 57344/65536`; ready: `12688/65536` (KT-880), `12768/65536` (KT-880b TextField), `20192/65536` (`editor.sh` LTO, lazy buffer; trước đó 28416); 10 chu kỳ mở/sửa/lưu Editor `36104/65536 -> 36104/65536` (0 B tăng) | `kt880` journal; `kt880b` journal; `kt873` journal §2 (`logs/kt873-editor-final2.out`) |
| IME native (KT-880) | preedit/commit `dseq=0 daudit=0`; heap preedit 5 chu kỳ đầu=cuối `25320/65536`; ready `12688/65536`; TextField (KT-880b) 5 chu kỳ `22608/65536` → `22640/65536` (warm-up +32 B rồi ổn định) | `kt880` journal §2.3; `kt880b` journal §2.3 |
| App mẫu (KT-872) | bump heap **96 KiB** (`rt_heap_96k`); đỉnh phiên 2 **17.856/98.304 B**; 64 KiB không đủ 2 phiên Register; 128 KiB làm termsrv boot `Obj(NotEnoughMemory)` | [`kt872-sample-app-20261220.md`](../../agent/JOURNAL/kt872-sample-app-20261220.md) §1, §3 |
| `freelist` U-mode (KT-862) | phiên 2 còn lỗi treo/alloc fail trong `Renderer::render` (chưa tái hiện host) ⇒ app dùng bump; ảnh `app-rig-kt872*` dùng stub IME ZST + bỏ self-test KT-870 do heap 64 KiB; `editor.sh` ca 11 đã xử lý bằng cập nhật Label tại chỗ | `kt872` journal §3; `kt880`/`kt880b`; `kt873` journal |
| Ảnh gộp IME + app | **chưa vừa** heap termsrv 64 KiB (đánh đổi: stub IME ZST ở `app-rig-kt872*`, tắt self-test KT-870); ảnh thường/app-rig giữ IME thật | `kt872` journal §3; `kt880b` journal §4 |
| **Compat `app-rig-kt872` (merge cycle5)** | `#[cfg(app_rig_kt872)]` ⇒ cây trực tiếp cũ 9 node, **root app=10**, không reserve `ELM_BLOCK_IDS`; heap termsrv 64 KiB đủ relaunch; ảnh sản phẩm/app-rig không bật (dùng Elm + block 1024 id) | commit `028cc157e`; `user/programs/termsrv_qemu/desktop.rs`; `user/uigw/src/backend.rs` |
| KPI máy rảnh (KT-855/858) | idle CPU 3 cửa sổ 10 s: **4,10 / 4,31 / 4,09 %**; poll `7,10/s`; get `0,03/s`; recv timeout `6,17/s` — host bận loadavg 5–6 (trước cổng cuối) | `agent/JOURNAL/kt858-dm18c-20261219/after-dm18-idle.out` dòng 31–40 |

## 3. IME (Telex/VNI) — hành vi & biên

Nguồn chính: [`user/uigw/src/ime.rs`](../../user/uigw/src/ime.rs),
[`user/programs/termsrv_qemu/desktop_ime.rs`](../../user/programs/termsrv_qemu/desktop_ime.rs),
journal [`kt880-ime-terminal-editor-20261220.md`](../../agent/JOURNAL/kt880-ime-terminal-editor-20261220.md),
[`kt880b-textfield-web-20261220.md`](../../agent/JOURNAL/kt880b-textfield-web-20261220.md).

- **Toggle native `Alt+I`**: `Off → Telex → VNI → Off`; không đụng `Alt+P/T/O/R` (pairing), `Alt+E/C/V/S`
  (Editor), `Alt+N/M/W/U` (Files prompt).
- **Telex** `tieengs` + `Space` ⇒ `tiếng`, `Vieejt` + `Enter` ⇒ `Việt`; **VNI** `tie61ng`,
  `Vie65t`; `Backspace` xoá phím thô cuối trong preedit; `Esc`/`Tab`/`Ctrl`/`Alt`/mất focus/đổi field/
  đóng Editor huỷ preedit (không commit); `Enter`/space/dấu câu/điều hướng chốt preedit rồi pass.
- **Biên `[TK]`** (hằng trong `ime.rs`): preedit ≤ **128 B**, ≤ **24 phím thô** tự chốt; gating
  `FieldKind::compose()`: Terminal/Editor/Text compose; Password/URL/Number/None **không** compose.
- **Không rò nội dung**: preedit không vào cây/`seq`/audit; log chỉ `len`/`dseq`/`daudit`/`heap`;
  audit/serial không chứa raw key/preedit/nội dung (`kt880-ime.sh` 21/21, `kt880b-textfield.sh`
  14/14; `OK ime_lines=114 tf_lines=11 groups=10 preedit_dseq0=1`).
- **IME Editor (merge cycle5 `028cc157e`)**: preedit/commit dùng `editor_backspace_quiet`/
  `editor_insert_bytes_quiet`; metadata Label `editor` đồng bộ **sau** marker `ime:`
  (`sync_editor_meta_now`) ⇒ marker preedit/commit giữ `dseq=0`/`daudit=0`.
- **TextField native** (cửa sổ `Text`, node `TextField "note"`): gõ dấu bằng `sendkey` thật; giá trị
  node kiểm từng byte qua giải COBS (`OK upserts=11 len=40 expected_len=40`); commit đi gateway
  `SetValue` (lease/policy/audit/Upsert); mode Off ghi ASCII trực tiếp không qua engine.
- **Web boundary (KT-880b)**: node `TextField` trong cây render `readOnly inputmode="none"
  data-ime="guest"`; `composition*`/`beforeinput` bị chặn; raw key → `Action::Input(RawKey)` +
  `preventDefault`; preedit/commit (`Preedit/PreeditClear/Commit/Replace/PassThrough`) từ guest
  gateway hiển thị và ghi node qua `SetValue`; `Alt+I` → `ToggleIme`; blur → `Blur`; **không
  double-compose**; chrome ngoài cây (`#token`) giữ compose trình duyệt. Bằng chứng: host
  `text_field.rs` 5/5, `ime.rs` 11/11, `web_app.rs` 2/2, Node harness case O.
- **Nợ IME công khai**: app TextField chưa test QEMU (ảnh `app-rig-kt872` dùng stub IME ZST); Web
  chưa gửi `Surrounding`; chèn/xoá tại con trỏ Web đã hỗ trợ (click, Arrow/Home/End, Backspace —
  KT-903), vùng chọn (Shift+Arrow/kéo chuột, Shift+End — KT-904) và Tab/Shift+Tab giữa các ô
  TextField (KT-905); Replace trên Web vẫn fallback theo
  giá trị node); Password/URL/Number **chưa có ô native** (chỉ service + host test, không thêm UI
  giả); nhánh `Replace` chỉ test bằng engine giả; chưa lưu log đỏ-trước host KT-880; QEMU WS driver
  bấm phím TextField chưa có (boundary chứng minh bằng Node case O + host test); `desktop-sync`
  từng có flake serial mất phím khi chạy riêng, **16/16** trong T2 pass3 (log lưu; xem §5).

## 4. Giới hạn cấu trúc/SDK/app/Web khác

| Hạng mục | Giá trị / ghi chú | Nguồn |
|---|---|---|
| Editor | `EDITOR_MAX = 4096` B `[TK]` (KT-873, nâng từ 512); buffer cấp trễ, tái dùng; `CLIP_MAX` 256 B (KT-842); **chưa có ca QEMU đo đúng biên 4096 B** — chỉ chu kỳ heap `36104/65536`; tệp lớn hơn bị chặn êm | `user/uigw/src/editor.rs`; `kt873` journal; `kt842` journal |
| Tên tệp/thư mục Files | `NAME_MAX = 23` B `[TK]`; đường dẫn tương đối lồng nhau ≥2 đoạn (chặn `.`/`..`/`audit.log`); `ListItem` là con trực tiếp của `Window "Files"` (cycle5 `b9b7d5d9b`), `Window` mang `create`/`mkdir`/`up` | `user/uigw/src/elm_desktop.rs`; `kt873` journal; `b9b7d5d9b` |
| SDK Elm | `APP_MAX_NODES = 16`, `APP_MAX_OPS_PER_PATCH = 16`; `ELM_BLOCK_IDS = 1024` id dự trữ. Ảnh sản phẩm/app-rig: `tree.reserve_id_block(1024)` + `with_host_root_from(IdBlock::new(root, extra+1024), first_child=5)` ⇒ node SDK cấp từ id thấp trong block [5, 1028]; **node host/gateway cấp thêm sau boot bắt đầu ≥ 1029** (vd app root). Riêng compat `app-rig-kt872` dựng cây trực tiếp 9 node, root=10, không reserve block | `lib/vifast-ui-elm/src/diff.rs`; `user/uigw/src/{elm_desktop.rs,backend.rs}`; `028cc157e`; `kt873` journal |
| Processes | `PS_PANEL_MAX = 8`; nhãn `pid=<pid> state=<tên>` (`format_proc_label` dùng `proc_state_name`; `format_proc_label_named` là bí danh — `KT-895` trả `DEBT-1`, cùng bảng shell `ps`); ELF vẫn **124/160**; host **78**, `kt884` **15/15**, `kt872` **35/35 + 31/31**, `kt861` **17/17** (check12 trả ở `KT-896`) | `user/uigw/src/proc_panel.rs`; `kt895`/`kt896` journal; `kt884` journal |
| App bridge | 3 cap slot 49/50/51; `Frame` 4 KiB (`[0,3072)` req/resp, `[3072,4096)` event); subtree 16 node/4096 B/30 patch mỗi 12 s/pending 8/dedupe 16; 1 app sống; heartbeat timeout 50 tick; `STACK_PAGES=6` (24 KiB); app heap 96 KiB; compat `app-rig-kt872` root app=10 | `kt870`/`kt872` journals; `user/programs/termsrv_qemu/app_bridge.rs`; `028cc157e` |
| WS | Tối đa **3** WS client (thứ 4 ⇒ 503); 1 listener trong guest (cổng 8080, hostfwd loopback); `MAX_SESSIONS=4`; `WS_HANDSHAKE_MAX=1024`; **`WS_TX_CAP = 1024` B mỗi slot** (`768 → 1024`, cycle5 `028cc157e`; `WS_RX_CAP = 14 + 512`); `WS_MAX_CLIENTS` | `user/uigw/src/ws_guest.rs`; `kt865b` journal; `guest-ws-direct.sh` |
| Mạng | netsrv tối đa **2** listener, accept queue **2**, chưa có TX-data RTO/linger close (nợ KT-868) | `agent/STATE.md` nợ; `kt868` |
| Web | `#token` chỉ bộ nhớ tab; không localStorage/cookie/URL; Tab/Shift+Tab chuyển focus giữa các ô TextField đã hỗ trợ nhưng chưa chuyển focus cửa sổ/panel; mũi tên điều khiển con trỏ/vùng chọn; chưa có Surrounding; chèn/xoá tại con trỏ và vùng chọn (Shift+Arrow/kéo chuột, Shift+End) đã hỗ trợ (KT-903/904), Tab focus (KT-905); `Rejected` chỉ bỏ draft lạc quan của TextField khi đúng `action_id` SetValue (KT-901) | `kt880b` journal §4; `kt901` journal; `kt903` journal; `kt904` journal; `kt905` journal |
| Audit | `/audit.log` chỉ tệp gốc `/`, ẩn/chặn ở fssrv; hash-chain SHA-256; head qua serial (launcher ghi `$LOGDIR/serial.desktop.log`); `audit-verify` TOFU; chưa lock anchor đa tiến trình; không phát hiện cắt đuôi nếu thiếu anchor/head ngoài | `kt866b` journal; `docs/guides/security-model.md`; `tools/uigw-desktop.sh` |
| Harness/QEMU | Chưa có harness QEMU `kt873-*` (E2E Files/Editor/Notes/Processes trên SDK mới); `editor.sh` **15/15**, `desktop.sh` **21/21** (T2 pass3, ảnh `product-desktop,app-rig`, LTO); `kt880b-textfield.sh` **14/14**; `kt872-sample-app.sh` **35/35** + `--fault` **31/31**; workflow demo đầy đủ 5/6 chặng một lượt (`roles` T-INFRA boot-hang, chẩn đoán riêng 6/6); T2 **118/118** (không thêm bước), nightly --core 3/3, soak 7/7, check PASS — log trong `agent/JOURNAL/kt880b-873-merge-20261221/` |

## 5. Nợ công khai (chốt v0.1.0; cập nhật hậu v0.1.0 `KT-893`/`KT-894`)

**Hậu v0.1.0 — `KT-893` DONE (2026-12-21):** flake `spawn caps` 203/202 đã định vị: cap `Frame`
của cửa sổ nhận `termsrv` (client `shell` gửi `BUF_CAP` khi `term.get`/`term.put`), hợp lệ và ngoài
phạm vi spawn; harness cũ so `caps` toàn cục nên đỏ oan. Sửa bằng `spawn_caps` (chỉ cap
`slot=None` hoặc trong CNode gốc) trên cả dòng pool/reap + đồng bộ `wait`/reap cho pid tái dùng;
giữ TAP 93, không nới ngưỡng, 0 đổi `spec/`/ABI/user ELF. T2 pass2 **118/118** `@874a7c054`
(inputs `4235c221b9f9021d`, wall 1.708.714 ms; pass1 chỉ đỏ flake `product-smp` TLB đã biết),
nightly --core **3/3** `@874a7c054`, check PASS — log
[`kt893-spawn-caps-20261221/`](../../agent/JOURNAL/kt893-spawn-caps-20261221/) và
[`kt893-spawn-caps-20261221.md`](../../agent/JOURNAL/kt893-spawn-caps-20261221.md).

**Hậu v0.1.0 — `KT-894` DONE (2026-12-21):** flake `product-smp` TLB `timeouts=1` (mất 1 ack ở
một hart phụ) đã định vị: timer S-mode chen giữa lúc `drain_hart_current` đã tiêu kind `TlbFlush`
và lúc `handle_kinds` công bố `ACKED`, trap vào `with_machine` chờ BKL mà shooter đang giữ. Sửa
bằng `IrqGuard` giữ `SIE = 0` suốt cửa sổ drain (không đổi thứ tự ack/không nới deadline); thêm
hook ktest đỏ-trước TAP 65 (`ktest` 70/71 → 71/71, 9/9 ảnh); T2 pass1 **118/118** `@f8f2c9792`
(product-smp 56/56 `timeouts=0`, spawn 93/93; inputs `6031af112109cc4a`), nightly --core **3/3**,
nightly --soak **7/7** `@44e5f76c6` (164/372/501/503/9/6/10 s), check PASS — log
[`kt894-tlb-drain-20261221/`](../../agent/JOURNAL/kt894-tlb-drain-20261221/) và
[`kt894-tlb-drain-20261221.md`](../../agent/JOURNAL/kt894-tlb-drain-20261221.md).

**Hậu v0.1.0 — `KT-895` DONE (2026-12-21):** trả `DEBT-1`: nhãn Processes chuyển từ mã
`0..=10` sang tên đọc được (`format_proc_label` → `proc_state_name`; `format_proc_label_named`
thành bí danh), test host và regex `kt861`/`kt872`/`kt884` cập nhật theo tên; đỏ-trước host
`40 passed; 3 failed` → xanh **43 lib + 34 integration**; `kt884` **15/15**, `kt872`
**35/35 + 31/31**; ELF không tăng trang (**124/160**, 406.024 B); 0 đổi ABI/`spec`/kernel.
`kt861` còn check12 `static-host-off-ws-alive` đỏ — tái hiện y hệt trên base main `157dc9112`
(không chứa KT-895), không thuộc phạm vi task (đã trả riêng ở `KT-896`); log
[`kt895-process-states-20261221/`](../../agent/JOURNAL/kt895-process-states-20261221/).

**Hậu v0.1.0 — `KT-896` DONE (2026-12-21):** đóng `DEBT-16`: `Invoke open` lặp lại tệp đã mở vẫn
phát `Upsert` (`DesktopElm::notify_file_open` chạm node + đồng bộ mirror SDK; `open_node` so
version trước/sau), **không sửa harness/kỳ vọng**; test host mới đỏ-trước `seq 18 -> 18` → xanh
**44 lib + 34 integration**; `kt861` **17/17** (check12 xanh, heap 36088/65536, ELF 124/160),
`kt884` **15/15**, `kt872` **35/35 + 31/31**; 0 đổi ABI/`spec`/kernel. Log
[`kt896-open-upsert-20261221/`](../../agent/JOURNAL/kt896-open-upsert-20261221/).

**Hậu v0.1.0 — `KT-897` DONE (2026-12-21):** tái hiện và bỏ một đỉnh heap của `DEBT-11`: stress
`kt861` **5 lượt → 4 đỏ** `# u1a: alloc fail size=1560 align=8` ngay sau `confirm=pending`
(`free=15408 largest=1472`/`free=15536 largest=1384` do view/render toàn cây mỗi nhịp process
refresh). Sửa `DesktopElm::set_processes_in_place` + fast-path `refresh_processes` (nhãn cập
nhật tại chỗ khi số mục không đổi; thêm/gỡ vẫn qua Elm), **không nới heap 65536/ngưỡng, không
sửa `freelist`/harness**; host **44 lib + 34 integration**, **14/14 lượt** `kt861` 17/17 (clean
heap 36032/65536, ELF **124/160**, 406.024 B, sha `8822bb18ec489426`), `kt884` **15/15**,
`kt872` **35/35 + 31/31**; 0 đổi ABI/`spec`/kernel. Log
[`kt897-heap-oom-20261221/`](../../agent/JOURNAL/kt897-heap-oom-20261221/). `DEBT-11` vẫn mở:
ngân sách 64 KiB và `freelist` tổng quát chưa sửa.

**Hậu v0.1.0 — `KT-899` DONE (2026-12-22 JST):** trả một phần `DEBT-12`: Web/Agent `Invoke run`
trên node Terminal giờ đi qua `DesktopBackend` (hàng đợi cố định 160 B; rỗng ⇒
`InvalidArgument`, vượt trần ⇒ `too_long`) và `termsrv_qemu` bơm chunk vào `TermSrv::push_input`
(partial giữ lại cho lượt sau); policy/lease/Confirm/audit vẫn do gateway. Đỏ-trước host
`Rejected UnknownAction` + ảnh cũ `kt861` check6 timeout Ack; xanh host **46 lib + 11/7/4/2/5/5**,
`kt861` **17/17** (check6 `echo web-run-ok` chạy shell thật, Upsert cả 2 Web client; heap
`36376/65536`, ELF **124/160**), `tools` tests xanh, `check` PASS `260.714 ms`; T2 pass1 flake
`desktop-sync` h05 (T-INFRA, phân loại riêng) → pass2 **118/118** `@9709e3981`; 0 đổi
ABI/`spec`/kernel, 0 thêm bước T2. Log
[`kt899-web-terminal-run-20261221/`](../../agent/JOURNAL/kt899-web-terminal-run-20261221/).
`DEBT-12` còn phần modal Confirm native cần render mark; `DEBT-11` vẫn mở.

**Hậu v0.1.0 — `KT-900` DONE (2026-12-22 JST):** đóng nốt `DEBT-12`: phiếu `NeedsConfirmation`
từ Web/Agent mở modal native **ngay** trong `after_ws_feed` (`render_now()` + marker
`desktop: confirm=open panel=<tên> index=<n>`), không chờ `render_if_quiet` hay output shell;
`kt861` check7 bỏ workaround `echo kt861-render-1` và chờ marker render. Đỏ-trước ảnh KT-899
check7 timeout (7/17 đỏ cascade); xanh **17/17** (heap `36320/65536`, ELF **124/160**), host
**46 lib + 11/7/4/2/5/5**, `check` PASS `263.455 ms`; T2 pass1 flake `product-smp` smp8
`timeouts=1` (T-INFRA/`DEBT-15` tái diễn; pass2/pass3 xanh), pass2 flake `desktop-sync` h05
(chạy riêng 16/16), **pass3 118/118** `@5cbb511f3`; 0 đổi ABI/`spec`/kernel, 0 thêm bước T2.
Log [`kt900-confirm-modal-render-20261222/`](../../agent/JOURNAL/kt900-confirm-modal-render-20261222/).
`DEBT-12` **đã đóng**; `DEBT-11`/`DEBT-14`/`DEBT-15` vẫn mở.

1. Ảnh gộp IME + app chưa vừa heap termsrv 64 KiB (stub IME ZST/self-test ở `app-rig-kt872*`;
   ảnh thường/app-rig giữ IME thật + cây Elm).
2. `freelist` KT-862 phiên 2 (app dùng bump 96 KiB); `rt_freelist` chưa điều tra xong (KT-897
   chỉ bỏ đỉnh render toàn cây của refresh Processes, không sửa lõi cấp phát).
3. Chưa có harness QEMU `kt873-*` (E2E Files/Editor/IME Editor/Notes/Processes trên host +
   `editor.sh`/`desktop.sh` mới); hồi quy merge cycle5 có trong §4; T2 **118/118** (gồm
   `desktop-sync` 16/16), nightly --core **3/3**, soak **7/7**, check **PASS** — log trong
   [`../releases/v0.1.0.md`](../releases/v0.1.0.md) §8. `desktop-sync` từng flake serial mất
   phím khi chạy riêng; workflow demo `roles` boot-hang T-INFRA rồi chẩn đoán riêng 6/6.
4. App TextField chưa test QEMU (stub IME); Web chưa gửi `Surrounding` (đã chèn/xoá tại con trỏ
   bằng click/Arrow/Home/End/Backspace — KT-903; vùng chọn — KT-904); Tab/Shift+Tab giữa các ô
   TextField đã hỗ trợ (KT-905); chuyển focus cửa sổ/panel vẫn chưa.
5. Password/URL/Number chưa có ô native; không lưu log đỏ-trước host KT-880; chưa lưu red-before
   ảnh base cũ KT-872.
6. Kernel 2 MiB headroom ảnh app-rig (~17,4 KB còn lại) ⇒ LTO fat bắt buộc cho tới khi có biện pháp
   khác; ELF merge cuối **124/160** (406.024 B, sha `259db6bc…`), ảnh `app-rig-kt872` merge cuối
   **119/160** (385.544 B, sha `3025c661…`) — không dùng 123/130/118 làm số merge.
7. TLS chỉ dev preview ngoài guest; không TLS sản phẩm; anchor TOFU/không lock; SHA-256 chain không
   HMAC.
8. Không có harness/check mới thêm vào T2 (`test/boot/expected.txt` giữ 118); `desktop-sync` từng
   flake serial mất phím khi chạy riêng, T2 pass3 **16/16** (log lưu); workflow demo `roles`
   boot-hang T-INFRA rồi chẩn đoán riêng **6/6**.
9. Serial log của launcher (`$LOGDIR/serial.desktop.log`) chứa token Local plaintext một lần + head
    marker; người dùng đọc thủ công, launcher không relay/parse; **KT-902** đặt quyền thư mục log
    mới 0700 và tệp log 0600 (kể cả tệp cũ được `chmod` lại); vẫn phải xoá tệp log sau khi dùng, không
    commit; `--display none` không có ghế Local để mint token.
10. `procsrv wait <pid>` trả mã exit **cũ** nếu pid được cấp lại trước khi entry cũ bị xoá (harness
    `spawn.sh` đã đồng bộ `spawn #8` (`KT-893`) và `spawn #1` (`KT-906`) chờ `proc: recv exit` +
    `reap` mới rồi mới kiểm/`wait`; sản phẩm chưa xoá entry cũ lúc spawn). Xem
    `agent/JOURNAL/kt893-spawn-caps-20261221.md` §5 và `kt906-spawn-sync-20261222.md`.
11. Drain IPI/timer của `aarch64`/`x86_64` chưa được soi/đo sau `KT-894` (guard `SIE=0` chỉ áp cho
    đường `vifast-plat-riscv64::ipi::drain_hart_current`); flake TLB riscv64 đã đóng ở `KT-894`
    (đoạn trên). Nếu timeout TLB tái diễn trên nền khác cần mở task riêng.

## 6. Cách kiểm nhẹ (không QEMU)

```bash
bash -n tools/uigw-desktop.sh tools/make-sample-disk.sh tools/release-v0.1.0.sh
bash -n tools/workflow-agent-demo.sh
python3 tools/check-doc-links.py --root .
python3 tools/check-filenames.py --staged     # sau khi `git add`
./bin/vifast-agentctl lint                    # nếu có
```

E2E (chỉ chạy khi không có T2 khác): xem [`workflow-agent.md`](workflow-agent.md) §3 và
[`../../tools/workflow-agent-demo.sh`](../../tools/workflow-agent-demo.sh). `tools/release-v0.1.0.sh`
chỉ được kiểm `bash -n` trong KT-875; lead chạy sau cổng cuối (xem
[`../releases/v0.1.0.md`](../releases/v0.1.0.md) §6).
