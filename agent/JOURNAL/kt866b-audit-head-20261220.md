# KT-866b — head/anchor/checkpoint ngoài + verifier chống cắt đuôi/cuộn (v0.1-30)

- Ngày: 2026-12-20 (JST), worktree `/Users/mps/dvchd/wt-kt866b`, nhánh `task/kt866b`, base
  `6b471238` (main sau KT-865 + KT-886 + KT-888).
- Vai: sub-agent `kt866b` (báo cáo `lead`); **không** push/merge/main, không T2/nightly/`gate --fast`,
  không sửa `spec/`/`kernel/`, không thêm phụ thuộc/`unsafe`, không `#[ignore]`/`#[should_panic]`,
  không thêm bước T2 (T2 vẫn 118).
- Bằng chứng kèm: `agent/JOURNAL/kt866b-audit-head-20261220/` (red/green logs, QEMU, check,
  ELF/ratchet, crypto/tag grep, fixture output).
- Nguồn đặc tả: `kt864-threat-model-20261219.md` §4.4 + §4.3 + AUD-10..19,23,27,28;
  `kt866-policy-audit-20261219.md`; `kt847-hash-chain-20261218.md`; `kt865-auth-core-20261220.md` §2.

## 1. Kết luận

- **Guest TCB (`termsrv_desktop`)**: boot tag 32 B CSPRNG từ RNG guest (`termsrv_rng`/KT-882,
  fail-closed khi vắng/hỏng RNG, không fallback thời gian/PID/hằng); phát marker riêng
  `# [UIGW] audit-head v=1 tag=<64 hex> seq=<u64> hash=<64 hex> len=<u64>` **sau `append` +
  `sync` bền thành công** (mỗi record; lỗi append/sync chỉ còn `audit-durable … ok=0` như cũ)
  và lúc boot **sau `recover`, trước `# [UIGW] ready`/WS listener**. Không đổi VFAU v1 /
  `audit.log` / marker cũ `audit-recover`/`audit-durable`/`audit`.
- **Host-only**: extractor pin tag boot đầu tiên (trong core, dùng chung cho CLI/tests), bỏ marker
  khác tag (AUD-18); anchor store bền theo đĩa/seat (đường dẫn do caller chọn, tệp host, không
  trên đĩa guest); CLI `vifast-uigw audit-verify` (mới, host-only, std, 0 TLS, 0 `unsafe`) kiểm
  VFAU/recover/CRC/chain/`record_seq` + so anchor cũ + so head hiện boot; status/exit code theo
  §4.4; JSON đủ trường; cập nhật anchor đơn điệu chỉ sau verify OK, fail không ghi đè.
- **Tái dùng crypto KT-865**: `audit_store::chain_hash` gọi `crate::crypto::Sha256` (cùng engine
  SHA-256 FIPS của KT-865); verifier host gọi `vifast_gateway_core::crypto::Sha256` +
  `CHAIN_DOMAIN` để kiểm hash-chain, không viết lại SHA/HMAC. HMAC **không** dùng vì §4.4 chọn
  tag pin + hash-chain (không thêm tag vào audit). Chi tiết `crypto-api.txt`.
- **Trần trang**: `termsrv_desktop.elf` **101/160** (PT_LOAD=93 stack=7 ipc=1), **không tăng**
  so với 101; ELF 307.720 B, sha256 `92d6263bffe79f42a1dbb458b75c66557f5d8687fc08451e36d70a169572fd8c`
  (`elf-ratchet.txt`, `build-desktop.log`).

## 2. Thay đổi theo tệp

### 2.1. Lõi dùng chung (`lib/vifast-gateway-core`)

- `src/audit_head.rs` (mới, 211 dòng): `AuditHead {seq,hash,len}` + `EMPTY = {0, GENESIS_HASH, 0}`,
  `HeadMarker {tag, head}`, `write_head_marker` (đúng định dạng, ≤ `HEAD_MARKER_MAX=213` B, 0 alloc),
  `parse_head_line` (strict, chỉ nhận dòng riêng, từ chối field thừa/sai), `extract_head`
  (pin tag marker hợp lệ **đầu tiên**; chỉ nhận marker cùng tag; lấy `seq` cao nhất; marker khác
  tag bị bỏ — AUD-18).
- `src/audit_store.rs`: `Recovery.valid_end` (offset cuối bản ghi hợp lệ cuối; head dùng cho torn
  tail, không gồm byte rác); `CHAIN_DOMAIN` mở `pub`; `chain_hash` dùng `crate::crypto::Sha256`.
  Không đổi header 16 B/ver=1/flags/len/record_seq/CRC32/MAX_RECORD=512/công thức chain/genesis/
  `REJECT_CODES`/outcome/actor/summary.
- `src/lib.rs`: `pub mod audit_head`, re-export `AuditHead/HeadMarker/extract_head/.../CHAIN_DOMAIN`.
- `tests/kt866b_audit_head.rs` (mới, 9 ca): marker round-trip/định dạng/trần 224/parse sai/empty;
  extractor pin tag + bỏ marker giả; `Recovery.valid_end` + torn; legacy đọc được không nối chuỗi;
  chain hash đúng công thức bằng `crypto::Sha256`.
- `tests/audit_store.rs`: cập nhật literal `Recovery` thêm `valid_end: 0` (không nới kỳ vọng).

### 2.2. Guest (`user/uigw`, `user/programs/termsrv_qemu`)

- `user/uigw/src/audit_fs.rs`: `FssrvAuditStore` thêm `head_len` (khởi tạo `recovery.valid_end`,
  cập nhật `offset` **sau** `write`+`sync` thành công); getter `tail_hash()`, `durable_len()`.
  Lỗi write/sync/append: `next_seq`/`offset`/`tail_hash`/`head_len` giữ nguyên ⇒ không có head mới.
- `user/programs/termsrv_qemu/termsrv_audit.rs`:
  - Ring `audit-durable` mở rộng giữ `(hash[32], len)` của record đã bền; `pop_marker` trả
    `DurableMarker {seq, ok, err, hash, len}`.
  - `attach_audit(gw, mapped, tag)`: đặt boot tag trong TCB (`HEAD_TAG`/`HEAD_TAG_SET` atomic),
    trả head sau `recover`; closure sink chỉ `push_marker(seq, true, 0, tail_hash, durable_len)`
    khi `store.append` **Ok**; lỗi chỉ `push_marker(next, false, err, 0, 0)` (không head).
  - `emit_head(seq, hash, len)`: chỉ phát nếu có tag; dùng `write_head_marker` (chung định dạng);
    không tag ⇒ trả `false`, không in.
- `user/programs/termsrv_qemu/desktop.rs`:
  - `Desktop::init`: sinh `audit_tag: Option<[u8;32]>` từ `rng.fill(..., FILL_TIMEOUT_NS)`, loại
    all-zero; vắng/hỏng RNG ⇒ `None`. Gọi `attach_audit(..., audit_tag)`; sau `audit-recover`
    phát boot head ngay (trước `emit_ready`/WS); không có tag ⇒ in riêng
    `# [UIGW] audit-head-absent err=no-rng` (không phải marker head; fail-closed).
  - `emit_durable_markers`: `audit-durable seq=N ok=1` rồi `emit_head(...)`; `ok=0` giữ nguyên,
    không head.
- `user/uigw/tests/kt866b_audit_head.rs` (mới, 2 ca): head chỉ tiến sau append+sync; sync/write
  lỗi giữ nguyên `next_seq/offset/durable_len/tail_hash`; torn lúc mở dùng `valid_end`; append
  sau torn nối chuỗi đúng.

### 2.3. CLI host (`tools/vifast-uigw`)

- `src/audit_verify_cli.rs` (mới, 563 dòng): subcommand `audit-verify`
  `--log <audit.log> [--serial <serial.log> | --head-file <head.txt>] [--anchor <anchor.txt>]
  [--strict] [--allow-unanchored-tail] [--init-anchor] [--no-update-anchor]`.
  - Parse VFAU/recover + đi tuần tự kiểm CRC/payload/chain (dùng `crypto::Sha256` +
    `CHAIN_DOMAIN`)/`record_seq` liên tục từ 1; legacy phát hiện qua flags bit1; torn tách riêng.
  - So anchor cũ: tìm record `(seq, chain_hash, len)` của head cũ; thiếu record mà log ngắn hơn ⇒
    `TRUNCATED` nếu head hiện boot vượt log, còn lại `ROLLBACK`; có record nhưng hash/len khác ⇒
    `TAMPER` (ghi lại chuỗi hợp lệ khác anchor).
  - So head hiện boot (tag pin): record hash/len khớp; log dài hơn ⇒ `UNANCHORED_TAIL`; ngắn
    hơn/không thấy ⇒ `TRUNCATED`; torn sau phần anchored ⇒ `TORN`; legacy ⇒ `LEGACY`; không có
    head hoặc anchor chưa có (không `--init-anchor`) ⇒ `NO_ANCHOR`.
  - Anchor store host: dòng `VIFAST-AUDIT-ANCHOR v=1 tag=<64 hex> seq=<u64> hash=<64 hex>
    len=<u64>`; ghi atomic (`.tmp` + `sync_all` + rename); chỉ ghi khi status `OK`; đơn điệu
    (`seq` tăng hoặc cùng `seq/hash/len`); fail verify không ghi đè; `--no-update-anchor` chỉ đọc;
    `--init-anchor` tạo baseline lần đầu sau khi log khớp head (TOFU do operator bật tường minh).
  - JSON một dòng: `status`, `records`, `last_seq`, `anchor_seq`, `torn_tail`, `corrupt`,
    `unanchored_tail`, `legacy`, `tag_seen`, `head_seq`, `head_len`, `anchor_updated`,
    (`error` khi exit 1). Không in tag/hash bí mật.
- `src/main.rs` (chạm tối thiểu: `mod audit_verify_cli;` dòng 10, usage dòng 70–73, nhánh
  `"audit-verify"` dòng 249). Không chạm WS/handshake/`?role=`/hosted Local/`desktop_pair.rs`.
- `tests/kt866b_audit_verify.rs` (mới, 12 ca): AUD-10 legacy/chain; AUD-11 sửa payload+CRC/xoá
  giữa/tráo/chen/seq-gap-chain-hợp-lệ ⇒ `TAMPER`; AUD-12 `TRUNCATED`; AUD-13 `ROLLBACK`;
  AUD-14 rewrite + anchor cũ ⇒ `TAMPER` (không anchor, không init ⇒ `NO_ANCHOR`); AUD-17
  `UNANCHORED_TAIL`/`--allow-unanchored-tail`/`TORN`/anchor-ahead+torn ⇒ `TRUNCATED`; AUD-18
  marker giả tag khác bị bỏ, cắt thật vẫn `TRUNCATED`; AUD-19 tag không ở JSON/audit.log;
  AUD-23 đủ 8 trạng thái + exit code + JSON + `--head-file`; AUD-23b lỗi dùng/IO exit 1; AUD-27
  hai boot anchor bền + reset/cắt ⇒ `ROLLBACK`, anchor không đổi; AUD-28 marker cũ trộn marker
  mới vẫn khớp.

### 2.4. Harness QEMU (`test/boot`)

- `test/boot/kt866b-audit-head.sh` (mới, standalone, không nối T2) + `test/boot/lib/kt866b_audit_fixture.py`
  (helper tạo fixture tamper/prefix/torn/size-prefix). 3 boot tuần tự:
  1. Boot 1 `product-desktop` có `virtio-rng-pci`, đĩa seed: boot head `seq=0` trước
     `# [UIGW] ready`; `tab` ⇒ `seq=1`, `down` ⇒ `seq=2`; mỗi `audit-durable` trước `audit-head`;
     `fsutil get /audit.log`; CLI `--init-anchor` ⇒ `OK` + anchor; chạy lại ⇒ `OK`
     (`anchor_seq=2`). Tag: 0 trong `/audit.log` (hex lẫn 32 B thô), chỉ ở dòng `audit-head` trên
     serial, 0 trong JSON/stderr CLI; 32 B tag thô 0 trong toàn serial (COBS/Event/native/log).
  2. Gỉa/cắt bản trích: sửa payload bản ghi 2 + CRC đúng ⇒ `TAMPER` (exit 2, corrupt=1); cắt còn
     bản ghi 1 ⇒ `TRUNCATED` (exit 2); thêm đuôi cụt ⇒ `TORN` (exit 3, corrupt=0); anchor không
     đổi sau fail.
  3. Boot 2 cùng đĩa sau `fsutil truncate /audit.log` về 73 B (1 bản ghi): `audit-recover records=1
     torn=0 corrupt=0`, head boot mới `seq=1`; verify với anchor cũ ⇒ `ROLLBACK` (exit 2,
     `anchor_seq=2`, anchor không bị ghi đè).
  4. Boot âm không `virtio-rng-pci`: `# rng: nodev`, `tab` ⇒ `audit-durable seq=1 ok=1`,
     `# [UIGW] audit-head-absent err=no-rng`, **0** `audit-head v=1`; verify không head/anchor ⇒
     `NO_ANCHOR` (exit 3, `tag_seen=false`); 0 PANIC.
- Kết quả: `34/34` TAP xanh (`qemu-harness.log`, log serial/JSON ở `qemu/`).

## 3. Bảng trạng thái / mã thoát CLI (`audit-verify`)

| Mã thoát | `status` | Khi nào |
|---:|---|---|
| 0 | `OK` | log khớp head hiện boot + anchor cũ (nếu có), chuỗi/CRC/`record_seq` sạch, không legacy/torn/unanchored; anchor (nếu có) đã được cập nhật (trừ `--no-update-anchor`) |
| 2 | `TAMPER` | corrupt/CRC/chain/`record_seq` đứt; record anchor/head lệch hash/len; ghi lại chuỗi hợp lệ khác anchor |
| 2 | `TRUNCATED` | head/anchor vượt quá log (log ngắn hơn head hiện boot, hoặc thiếu record anchor khi head vượt log) |
| 2 | `ROLLBACK` | log/head hiện boot lùi sau anchor (reset/rút gọn qua reboot; prefix cũ) |
| 3 | `UNANCHORED_TAIL` | log dài hơn head cuối (record hợp lệ sau head/anchor); mặc định không OK, `--allow-unanchored-tail` chỉ nới đúng ca này (không nâng anchor lên phần chưa có head) |
| 3 | `TORN` | đuôi cụt EOF sau phần anchored còn nguyên (không nhầm `TAMPER`; `corrupt=0` nếu prefix sạch) |
| 3 | `LEGACY` | có bản ghi legacy (không bit chain); vẫn đọc được, không OK |
| 3 | `NO_ANCHOR` | chưa có anchor baseline (không `--init-anchor`) hoặc không có head hiện boot; không tuyên bố phát hiện cắt đuôi |
| 1 | `ERROR` | lỗi dùng/IO (`error` = `usage`, `log-io`, `serial-io`, `head-io`, `anchor-format`, `anchor-write`, …) |

## 4. Kết quả kiểm chứng (nguyên văn từ output)

- **Đỏ-trước** (base `6b471238`):
  - `red-core.log`: `kt866b_audit_head` không biên dịch — 6 lỗi (thiếu `audit_head`, `Recovery.valid_end`).
  - `red-cli.log`: `test result: FAILED. 0 passed; 11 failed; 0 ignored` (binary chưa có `audit-verify`).
  - `red-guest-store.log`: `kt866b_audit_head` không biên dịch — 18 lỗi (thiếu `tail_hash`/`durable_len`).
- **Xanh host**:
  - `gateway-core-tests.log`: toàn crate xanh; `tests/kt866b_audit_head.rs` `9 passed; 0 failed`; các suite cũ vẫn xanh (audit_store 14, kt865_auth 9, kt866_policy_audit 15, …).
  - `cli-tests.log`: `12 passed; 0 failed` (`kt866b_audit_verify`).
  - `uigw-guest-tests.log`: unit 36, `kt865_ws_auth` 7, `kt866b_audit_head` 2, `ws_guest` 5 — tất cả xanh.
  - `clippy-host.log`: `cargo clippy --workspace --all-targets -- -D warnings` rc=0.
- **QEMU**:
  - `qemu-harness.log`: `34/34 phép kiểm xanh`, rc=0 (log 3 boot ở `qemu/`).
  - Regression (ảnh build từ nhánh này, target-task/kt866b):
    - `audit-persist.log`: `10/10 ca xanh` (rc=0); serial bản mới vẫn có marker cũ + head
      (`regression/audit-persist/`).
    - `desktop-sync.log`: `16/16 ca xanh` (rc=0).
    - `desktop-delete-persist.log`: `18/18 ca xanh` (rc=0; serial có `audit-recover records=3…`
      /4 record và head — `regression/desktop-delete-persist/`).
- **`./bin/vifast check`**: `check.log` — rc=0, `v2 check: PASS (L1 chạy trong gate --fast)`
  (fmt + clippy 3 workspace + R1..R5 + ABI/IDL/doc/evidence).
- **ELF/ratchet**: `elf-ratchet.txt` — `101/160 (PT_LOAD=93 stack=7 ipc=1)`, size 307.720 B,
  sha256 `92d6263bffe79f42a1dbb458b75c66557f5d8687fc08451e36d70a169572fd8c`.

## 5. Tệp chung đã chạm (cho lead merge)

- `lib/vifast-gateway-core/src/audit_store.rs` (+12/-2), `src/lib.rs` (+9/-0): thêm `valid_end`,
  `CHAIN_DOMAIN` pub, `chain_hash` dùng `crypto::Sha256`, module `audit_head`; không đổi format.
- `tools/vifast-uigw/src/main.rs`: 7 dòng (mod + usage + nhánh subcommand).
- `user/programs/termsrv_qemu/termsrv_audit.rs` (+118/-?): ring head, tag, `attach_audit` thêm
  tham số `tag`; `user/programs/termsrv_qemu/desktop.rs` (+44/-?): sinh tag/emit head/absent.
- `user/uigw/src/audit_fs.rs` (+20/-0): getter head store.
- **Không** chạm: `user/uigw/src/{guest.rs,ws_guest.rs,lib.rs}`, `desktop_pair.rs`,
  `user/programs/termsrv_qemu/desktop_ui.rs`, renderer/UI, WS handshake/`?role=`, `spec/`, `kernel/`,
  `bin/lib/` (không thêm T2 step). `tools/vifast-uigw/src/server.rs` không đổi.
- Cả 3 sub-agent khác cùng base: nếu conflict ở `tools/vifast-uigw/src/main.rs` thì giữ cả hai nhánh
  (audit-verify + thay đổi KT-865b); `termsrv_audit.rs`/`desktop.rs` không đụng WS pairing.

## 6. Nợ / giới hạn trung thực

- **TOFU**: lần verify đầu tiên khi chưa có anchor chỉ OK khi operator bật `--init-anchor`; anchor
  baseline ghi từ boot đầu tiên. Nếu log đã bị cắt **trước khi** có anchor đầu tiên thì không thể
  phát hiện (đúng giới hạn §4.4: không có baseline cũ thì `NO_ANCHOR`). Sau baseline, cắt/rollback
  bị bắt (QEMU boot 2).
- Serial log dùng cho extractor phải là capture **boot hiện tại** (hoặc head đã trích); nếu ghép
  nhiều boot vào một file, extractor pin tag marker đầu tiên (boot đầu) theo đúng §4.4 — operator
  tách serial theo boot (harness làm vậy). Anchor store là tệp theo đĩa/seat do caller chọn;
  không có lock đa tiến trình, ghi atomic rename.
- Anchor/head so theo `seq/hash/len`; không lưu lịch sử anchor, nên `TRUNCATED` vs `ROLLBACK` phân
  biệt bằng head hiện boot/anchor (đúng các ca AUD-12/13/15); nếu vừa cắt đuôi vừa không có head,
  status là `ROLLBACK` (vẫn exit 2, không OK).
- Chưa kiểm: kênh phụ/timing side-channel của tag; tấn công sửa đồng thời cả anchor host (ngoài
  mô hình TCB host); `--allow-unanchored-tail` cố ý nới OK cho tail chưa có head (không nâng anchor).
- `Recovery.valid_end` là trường public thêm vào struct; chỉ `recover` và test literal nội bộ
  chạm; binary cũ đọc log mới không đổi format VFAU.
- `audit_head.rs` nằm trong lõi dùng chung; `termsrv_desktop.elf` giữ 101/160 nhờ LTO bỏ phần
  parser/extractor không dùng ở guest (chỉ `write_head_marker` + hằng số được link).
- Không chạy T2/nightly (lead chạy sau merge); không push/merge.
