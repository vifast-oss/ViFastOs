# Giới hạn đo được + IME — ViFastOs v0.1 (base `b5a34892a`)

**Phạm vi:** mọi giới hạn có số phải trích từ output máy/log trong repo (không viết tay). Bảng dưới
đây ghi **số — nguồn**; nhãn thiết kế `[TK]` khi là hằng trong code. Nền:
[`../hien-trang/05-ui-gateway.md`](../hien-trang/05-ui-gateway.md), [`quickstart.md`](quickstart.md),
[`security-model.md`](security-model.md), [`app-sdk.md`](app-sdk.md).
**Chưa chạy lại E2E trong đợt KT-874**; các số ELF sau merge KT-880b+KT-873 chờ T2 của lead.

## 1. Trần ảnh & kernel

| Hạng mục | Số / kết luận | Nguồn |
|---|---|---|
| `termsrv_desktop.elf`, ảnh `product-desktop`, nhánh **KT-873** (LTO fat, `--features product-desktop`) | **123/160** (`PT_LOAD=115` + stack 7 + IPC 1); 401.928 B; sha256 `92f39f8ba05acbc303352dd18cf9b8ba85ea103e95d348867a1d433d1a904542` | [`kt873-sdk-files-editor-20261220.md`](../../agent/JOURNAL/kt873-sdk-files-editor-20261220.md) §"Số cuối cùng"; `logs/kt873-build-lto4.log` |
| `termsrv_desktop.elf`, nhánh **KT-880b** (không LTO) | **130/160** (`PT_LOAD=122`); 426.504 B; sha256 `dfe3107219230cc74ca570acacf9e9194d5cf08026c28695aad77f1d286483c9` | [`kt880b-textfield-web-20261220.md`](../../agent/JOURNAL/kt880b-textfield-web-20261220.md) §2.5 |
| Trước KT-873 (base merge KT-880+KT-872) | 129/160; 422.408 B | journal KT-880b §2.5; `agent/STATE.md` |
| **Sau merge KT-880b + KT-873 (base này)** | **chưa có số trong đợt KT-874** — chờ T2/check của lead; đừng trích 123 hay 130 làm số merge | yêu cầu lead; xem [`kt873` journal](../../agent/JOURNAL/kt873-sdk-files-editor-20261220.md) cuối |
| Cap/ratchet ELF | `MAX_INIT_PAGES` profile-gated **160** (`profile-general`: `product-general/smp/desktop`) / **96** (`product-all`); build script in `KT-888 ratchet termsrv_desktop.elf: used/cap` và **panic** nếu `used > cap`; biên: 160 boot OK, 161/160 bị từ chối `kind=Image` (fail-soft, 0 PANIC) | [`kt888-tran-trang-20261220.md`](../../agent/JOURNAL/kt888-tran-trang-20261220.md) §1–2 |
| Kernel 2 MiB headroom (ảnh `app-rig`) | no-LTO **136/160** ⇒ boot **PANIC** `mmu: guard khong o 0x8040_0000` (`.perhart` kết thúc `0x80402C00 > 0x80400000`, vượt miền kernel 11.264 B); baseline còn ~17,4 KB headroom, ảnh `app-rig` chỉ chịu ELF ≤ ~+4 trang ⇒ buộc **LTO fat** đưa ELF về **123/160** (boot OK, `desktop.sh` 21/21) | [`kt873` journal](../../agent/JOURNAL/kt873-sdk-files-editor-20261220.md) §"Phát hiện chặn: kernel 2 MiB cho ảnh `app-rig`" |
| Mục tiêu M3/M4 (ROADMAP) `[TK]` | M3 ≤ 140/160; M4 ≤ 148/160; trần 160 | `docs/ROADMAP.md` §3g (M3/M4) |

Ghi chú: ảnh `product-desktop,app-rig-kt872` (KT-872, trước LTO KT-873) đo **118/160** (377.352 B,
sha `7637e7d5…`) — [`kt872-sample-app-20261220.md`](../../agent/JOURNAL/kt872-sample-app-20261220.md) §2;
sau merge KT-873+LTO số ảnh này cần đo lại.

## 2. Heap & bộ nhớ

| Hạng mục | Số / kết luận | Nguồn |
|---|---|---|
| Heap `termsrv` (desktop) | cap **65536 B**; harness yêu cầu `used < 57344/65536`; boot/ready điển hình `12.768–28.416/65536` tùy ảnh/feature; `editor.sh` (LTO, lazy buffer) ready `20192/65536`; 10 chu kỳ mở/sửa/lưu Editor `36104/65536 -> 36104/65536` (0 B tăng) | `kt880b` journal; `kt873` journal §2 (`logs/kt873-editor-final2.out`) |
| IME native (KT-880) | preedit/commit `dseq=0 daudit=0`; heap preedit 5 chu kỳ đầu=cuối `25320/65536`; ready `12688/65536`; TextField (KT-880b) 5 chu kỳ `22608/65536` → `22640/65536` (warm-up +32 B rồi ổn định) | `kt880` journal §2.3; `kt880b` journal §2.3 |
| App mẫu (KT-872) | bump heap **96 KiB** (`rt_heap_96k`); đỉnh phiên 2 **17.856/98.304 B**; 64 KiB không đủ 2 phiên Register; 128 KiB làm termsrv boot `Obj(NotEnoughMemory)` | [`kt872-sample-app-20261220.md`](../../agent/JOURNAL/kt872-sample-app-20261220.md) §1, §3 |
| `freelist` U-mode (KT-862) | phiên 2 còn lỗi treo/alloc fail trong `Renderer::render` (chưa tái hiện host) ⇒ app dùng bump; ảnh app-rig-kt872 phải dùng stub IME ZST + bỏ self-test KT-870 + stub IME do heap 64 KiB; `editor.sh` ca 11 đã xử lý bằng cập nhật Label tại chỗ | `kt872` journal §3; `kt880`/`kt880b`; `kt873` journal |
| Ảnh gộp IME + app | **chưa vừa** heap termsrv 64 KiB (đánh đổi: stub IME ZST ở `app-rig-kt872*`, tắt self-test KT-870); ảnh thường/app-rig giữ IME thật | `kt872` journal §3; `kt880b` journal §4 |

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
- **TextField native** (cửa sổ `Text`, node `TextField "note"`): gõ dấu bằng `sendkey` thật; giá trị
  node kiểm từng byte qua giải COBS (`OK upserts=11 len=40 expected_len=40`); commit đi gateway
  `SetValue` (lease/policy/audit/Upsert); mode Off ghi ASCII trực tiếp không qua engine.
- **Web boundary (KT-880b)**: node `TextField` trong cây render `readOnly inputmode="none"
  data-ime="guest"`; `composition*`/`beforeinput` bị chặn; raw key → `Action::Input(RawKey)` +
  `preventDefault`; preedit/commit (`Preedit/PreeditClear/Commit/Replace/PassThrough`) từ guest
  gateway hiển thị và ghi node qua `SetValue`; `Alt+I` → `ToggleIme`; blur → `Blur`; **không
  double-compose**; chrome ngoài cây (`#token`) giữ compose trình duyệt. Bằng chứng: host
  `text_field.rs` 5/5, `ime.rs` 11/11, `web_app.rs` 2/2, Node harness case O.
- **Nợ IME công khai**: app TextField chưa test QEMU (ảnh kt872 dùng stub IME ZST); Web chưa gửi
  `Surrounding`/con trỏ giữa chuỗi (chèn ở cuối giá trị; Replace trên Web fallback theo giá trị
  node); Password/URL/Number **chưa có ô native** (chỉ service + host test, không thêm UI giả);
  nhánh `Replace` chỉ test bằng engine giả; chưa lưu log đỏ-trước host KT-880; QEMU WS driver bấm
  phím TextField chưa có (boundary chứng minh bằng Node case O + host test); `desktop-sync` 16/16
  sau sửa marker idle (không lưu red-before tự động).

## 4. Giới hạn cấu trúc/SDK/app/Web khác

| Hạng mục | Giá trị / ghi chú | Nguồn |
|---|---|---|
| Editor | `EDITOR_MAX = 4096` B `[TK]` (KT-873, nâng từ 512); buffer cấp trễ, tái dùng; `CLIP_MAX` 256 B (KT-842); **chưa có ca QEMU đo đúng biên 4096 B** — chỉ chu kỳ heap `36104/65536`, Editor chỉ append+backspace, tệp lớn hơn bị chặn êm | `user/uigw/src/editor.rs`; `kt873` journal; `kt842` journal |
| Tên tệp/thư mục Files | `NAME_MAX` trong `elm_desktop.rs`; đường dẫn tương đối lồng nhau ≥2 đoạn (chặn `.`/`..`/`audit.log`); `FileItem` gốc `/` | `user/uigw/src/elm_desktop.rs`; `kt873` journal |
| SDK Elm | `APP_MAX_NODES = 16`, `APP_MAX_OPS_PER_PATCH = 16`; `ELM_BLOCK_IDS = 1024` id dự trữ; host-root SDK bắt đầu node ≥ 1029 (prefix `NodeId` dịch ≥ 1029) | `lib/vifast-ui-elm/src/diff.rs`; `user/uigw/src/elm_desktop.rs`; `kt873` journal |
| App bridge | 3 cap slot 49/50/51; `Frame` 4 KiB (`[0,3072)` req/resp, `[3072,4096)` event); subtree 16 node/4096 B/30 patch mỗi 12 s/pending 8/dedupe 16; 1 app sống; heartbeat timeout 50 tick; `STACK_PAGES=6` (24 KiB); app heap 96 KiB | `kt870`/`kt872` journals; `user/programs/termsrv_qemu/app_bridge.rs` |
| WS | Tối đa **3** WS client (thứ 4 ⇒ 503); 1 listener trong guest (cổng 8080, hostfwd loopback); `MAX_SESSIONS=4`; `WS_HANDSHAKE_MAX=1024`; `WS_MAX_CLIENTS`; 4th 503 | `kt865b` journal; `guest-ws-direct.sh` |
| Mạng | netsrv tối đa **2** listener, accept queue **2**, chưa có TX-data RTO/linger close (nợ KT-868) | `agent/STATE.md` nợ; `kt868` |
| Web | `#token` chỉ bộ nhớ tab; không localStorage/cookie/URL; Tab/mũi tên trong ô Web chỉ gửi raw key + PassThrough, chưa chuyển focus cửa sổ/ô; chưa có Surrounding; `Rejected` bất kỳ bỏ draft lạc quan của ô đang focus (chưa đối chiếu `action_id`) | `kt880b` journal §4 |
| Audit | `/audit.log` chỉ tệp gốc `/`, ẩn/chặn ở fssrv; hash-chain SHA-256; head qua serial; `audit-verify` TOFU; chưa lock anchor đa tiến trình; không phát hiện cắt đuôi nếu thiếu anchor/head ngoài | `kt866b` journal; `docs/guides/security-model.md` |
| Harness/QEMU | Chưa có harness QEMU `kt873-*` (E2E Files/Editor/Notes/Processes trên SDK mới); `kt880-ime.sh`/`kt880b-textfield.sh`/`kt872-sample-app.sh` ngoài T2; 2 check trần trang cũ (`kt861` check16, `kt884` check2) đã cập nhật cap 160 ở `kt888-cap160-20261220/` | `kt873` journal; `kt865b` journal §5; `kt888` |

## 5. Nợ công khai (chốt v0.1.3)

1. Ảnh gộp IME + app chưa vừa heap termsrv 64 KiB (stub IME/self-test ở `app-rig-kt872*`).
2. `freelist` KT-862 phiên 2 (app dùng bump 96 KiB); `rt_freelist` chưa điều tra xong.
3. Chưa có harness QEMU KT-873 (E2E Files/Editor/IME Editor/Notes/Processes trên host + `editor.sh`/
   `desktop.sh` mới); `editor.sh` 15/15/`desktop.sh` 21/21 trên ảnh LTO nhánh KT-873; hồi quy khác
   chưa chạy lại trên nhánh KT-873 (T2 lead xác nhận).
4. App TextField chưa test QEMU (stub IME); Web chưa gửi `Surrounding`/cursor giữa chuỗi; thao tác
   chuyển focus trong Web ô TextField chưa hỗ trợ.
5. Password/URL/Number chưa có ô native; không lưu log đỏ-trước host KT-880; chưa lưu red-before
   ảnh base cũ KT-872.
6. Kernel 2 MiB headroom ảnh app-rig (~17,4 KB còn lại) ⇒ LTO fat bắt buộc cho tới khi có biện pháp
   khác; ELF merge sau KT-880b+KT-873 chưa đo trong đợt này.
7. Launcher `ui desktop` chưa hiển thị token Local (serial `none`) — nợ UX KT-875.
8. TLS chỉ dev preview ngoài guest; không TLS sản phẩm; anchor TOFU/không lock; SHA-256 chain không HMAC.
9. Không có harness/check mới thêm vào T2 trong đợt này (`test/boot/expected.txt` giữ nguyên 118).

## 6. Cách kiểm nhẹ (không QEMU)

```bash
bash -n tools/workflow-agent-demo.sh
python3 tools/check-doc-links.py --root .
python3 tools/verify-numbers.py            # nếu tài liệu đích nằm trong phạm vi luật (reports/k6-*)
./bin/vifast-agentctl lint                 # nếu có
```

E2E (chỉ chạy khi không có T2 khác): xem [`workflow-agent.md`](workflow-agent.md) §3 và
[`../../tools/workflow-agent-demo.sh`](../../tools/workflow-agent-demo.sh).
