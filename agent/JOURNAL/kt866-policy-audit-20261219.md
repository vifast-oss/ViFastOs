# KT-866 — v0.1-11 (P0): một cổng policy + audit đủ + fail-closed (2026-12-19)

**Nguồn**: [`QUEUE.md`](../QUEUE.md) dòng `KT-866`; [`DECISIONS.md`](../DECISIONS.md) `D2-393`
(scope KT-866, tách `KT-866b`, D-06/D-08/D-10/D-14); [kế hoạch v0.1](./v0.1-ke-hoach-20261219.md)
§4.3; danh mục `AUD-01..28` và bảng rủi ro trong [kt864-threat-model-20261219.md](./kt864-threat-model-20261219.md)
(R-09 `fssrv` unlink/rename/overwrite, R-14 RAM audit không biên, R-15 fail-soft boot).

**Nhánh**: `task/kt866`, base `d95bd92c` (đã có SDK KT-871). **Đã merge `main` `6853301b`**
(+ KT-858 termsrv idle/kernel, KT-879 input protocol/IME, KT-881 tách `vifast-gateway-hosted`,
KT-871/885). Commit KT-866 trước merge: `88236bea`; merge commit local `a7231c1f`; commit bổ sung
review lead (tách R1 `policy_gate.rs` + evidence QEMU): xem `git log`.

**Không chạm**: `spec/`, `kernel/`, `golden/v1.txt`. Không `unsafe` mới. Không token auth (KT-865)
và không head/anchor/verifier (KT-866b).

## 1. Thay đổi chính

### 1.1. Lõi policy/audit (`lib/vifast-gateway-core`)

- `policy.rs`: `AuditSink` trả `Result<(), AuditSinkError>`; `AuditSinkError(&'static str).slug()`;
  `Policy::audit_read_only: Option<&'static str>`, `set_audit_read_only`, `audit_read_only`,
  `write_allowed`, `record_audit` (gọi sink bền trước; lỗi ⇒ set read-only, **không** đẩy bản
  sao RAM, trả `Err`), `record_audit_stream` (khi đã có sink: chỉ ghi sink, **không** giữ RAM —
  dùng cho `Resize` burst).
- `gateway.rs`:
  - Chặn action ghi **trước** lease/rate/policy/backend khi `!policy.write_allowed()`
    (reject code `audit_read_only`), kể cả `handle_resize` và `RequestWrite`.
  - Local save đi qua `execute_backend` chung (backend + audit bền trước Ack); audit lỗi ⇒
    `Rejected`, không Ack, policy read-only.
  - `Resize` chấp nhận: `resize_audit` tái dùng (capacity cố định), `record_audit_stream`;
    không tạo `Delivery`/`Vec` phụ trên đường nóng.
  - Audit vòng đời lease: `LeaseGranted` (trước khi cấp), `lease_release` (ReleaseWrite/Detach),
    `lease_disconnect` (disconnect/close), `lease_expire` (tick), `lease_preempt` (Local giành
    lease); preempt/release/disconnect huỷ phiếu Confirm của holder cũ (`confirm_cancelled`).
  - Confirm TTL (mặc định `DEFAULT_CONFIRM_TTL_TICKS = 3_000` tick, `set_confirm_ttl`): tick
    hết hạn ⇒ `Rejected("confirm_expired")`, không gọi backend.
  - Summary tối thiểu (`D-14`): `save` chỉ `{label≤80}, len=N` (không nội dung); `run` giữ lệnh
    cắt ≤200 B; `Key`/`SetValue` không chứa ký tự/giá trị; action khác bỏ `arg`; `Input` (KT-879)
    chỉ tên loại (`input_raw_key`, …), không ký tự/preedit.
  - Sau merge KT-879: nhánh `Action::Input(RawKey)` kiểm read-only **trước** hàng đợi/engine;
    audit `input_commit`/`input_replace` phải thành công trước khi phát event/Ack (lỗi sink ⇒
    Rejected `audit_read_only`, không phát Commit/Replace của lượt đó).
- `audit_store.rs`: nối 3 mã từ chối mới sau index 10: `confirm_expired`, `confirm_cancelled`,
  `audit_read_only` (`REJECT_CODES` dài 14; `REJECT_UNKNOWN` giữ index 10).

### 1.2. Guest/UI

- `user/uigw/src/guest.rs`: `send_local_write` (đi `Gateway::handle_envelope`, chỉ coi thành công
  khi có entry audit `Allowed` đúng `action_id`); lọc `pending_confirm`/`take_pending_node` theo
  ticket còn thật; `set_audit_read_only`/`audit_read_only`.
- `user/uigw/src/editor.rs`: `editor_save` dùng `Action::Invoke("save")` qua `send_local_write`
  (không gọi `backend.write_file` trực tiếp); read-only ⇒ trả `"read-only"`, không sửa tệp.
- `user/uigw/src/backend.rs`: `save` dùng lại `write_file` (một nguồn kiểm `audit.log`).
- `tools/vifast-uigw/src/server.rs` (sau KT-881 vẫn ở hosted tool): sink closure trả
  `AuditSinkError` cho lỗi khóa/ghi/sync.
- `user/programs/termsrv_audit.rs`: `attach_audit` đặt read-only khi không map được store hoặc
  `FssrvAuditStore::open` lỗi; sink closure map lỗi store thành `AuditSinkError(slug)`.
- `user/programs/termsrv_qemu.rs` (tối thiểu, hoà giải với KT-858): `confirm_from_gateway` +
  `sync_confirm_from_gateway` — modal Confirm mở từ gateway tự đóng khi ticket hết hạn/bị huỷ;
  phím tới modal cũ bị nuốt, không gửi approve/reject cho ticket không còn.
- `user/programs/fs_qemu.rs`: chặn ghi/truncate `/audit.log` (kể cả alias inode) và
  mkdir/unlink/rename/link trên đường shell `OP_*` legacy.

### 1.3. `fssrv` — bảo vệ `/audit.log` (AUD-20, D-10)

- `user/fssrv/src/protect.rs` (mới): luật dùng chung `is_audit_path`, `deny_unlink`, `deny_rename`,
  `deny_link`, `deny_mkdir`, `deny_write_at`, `deny_truncate`.
- `user/fssrv/src/server.rs`: slot audit (theo path hoặc inode của `/audit.log`); ghi audit chỉ
  được append ở EOF (offset==size), mọi overwrite/mid/truncate/vượt EOF ⇒ `NoAccess` (3); không
  bump generation khi append audit; unlink/rename/link/mkdir vào audit ⇒ `NoAccess` ở **cả hai
  hướng** link/rename; inode alias (hard link) cũng bị chặn.
- `user/fssrv/tests/fs.rs`: cập nhật kỳ vọng append-only (offset 0 cũ giờ bị từ chối; overwrite
  audit không còn bump generation).
- `user/fssrv/tests/kt866_audit_protect.rs` (mới): 2 ca AUD-20 (append-only, overwrite/mid/vượt
  EOF/unlink/mkdir/rename/link/alias, bảo toàn nội dung, tệp thường vẫn ghi/xoá/rename được).

## 2. AUD table

| Mã | Nội dung | Trạng thái | Bằng chứng host |
|---|---|---|---|
| AUD-01 | Mọi ghi qua một cổng policy | XANH | `kt866_policy_audit::aud09_scan_tinh_gateway_moi_backend_handle_qua_policy` (`.handle(&` = 2), `uigw::audit::aud09_scan_tinh...` (không `.write_file(`/`write_text(`/`delete_root(` ngoài cổng) |
| AUD-02 | Local save được audit (actor Local, Allowed, summary `save` + label + `len=`) | XANH | `uigw::audit::aud02_local_save_duoc_audit_va_khong_lo_noi_dung` (sink tăng + entry Allowed, backend ghi 1 lần) |
| AUD-03 | Resize chấp nhận có audit Allowed | XANH | `kt866_policy_audit::aud03_resize_duoc_chap_nhan_phai_co_audit_allowed`, `aud03_resize_co_sink_ghi_sink_khong_giu_ram`; `kt841b_resize` cập nhật kỳ vọng |
| AUD-04 | Mọi mã từ chối có entry audit đúng summary/outcome | XANH | `aud04_moi_ma_tu_choi_co_entry_audit` (đủ 10 mã: `not_attached`, `unknown_node`, `rate_limited`, `no_write_lease`, `version_mismatch`, `unknown_action`, `forbidden`, `lease_busy`, `confirm_non_local`, `app_err`) + 3 mã mới |
| AUD-05 | Không audit hoá thừa (Focus/Attach/Detach/Heartbeat/backend text/tick) | XANH | `aud05_focus_session_va_backend_text_khong_them_audit` |
| AUD-06 | Vòng đời lease có audit | XANH | `aud06_*`: grant, `lease_release`, `lease_disconnect`, `lease_expire`, `lease_preempt` + `confirm_cancelled` khi thu hồi |
| AUD-07 | Boot Tamper/không mở được audit ⇒ read-only, từ chối ghi trước backend, đọc vẫn được | XANH | `aud07_boot_read_only_tu_choi_ghi_truoc_backend_doc_van_duoc`, `aud07_audit_read_only_chan_input_raw_key_va_giu_focus`, `uigw::audit::aud07...` |
| AUD-08 | Sink lỗi runtime ⇒ fail-closed | XANH | `aud08_sink_loi_runtime_khong_ack_va_chan_ghi_ke_tiep_truoc_backend` (không Ack, read-only, lần sau chặn trước backend, không giữ entry trong RAM/sink); `uigw::audit::aud08...` |
| AUD-09 | Không còn đường ghi thẳng ngoài cổng | XANH | 2 ca scan tĩnh ở trên (gateway-core + uigw) |
| AUD-20 | `fssrv` bảo vệ `/audit.log` (unlink/rename/overwrite/link/mkdir/alias) | XANH | `fssrv::kt866_audit_protect` 2/2; `fssrv::fs` 20/20 |
| AUD-21 | Token lifecycle (cấp/thu hồi/revoke) | **BLOCKED — KT-865** | Chưa có token registry trong cây (KT-865 chưa merge). Không cài một phần để tránh nửa vời; ghi nợ chuyển KT-866b/KT-865 |
| AUD-22 | Confirm TTL/cancel (hết hạn, requester rời, holder mất lease/preempt) | XANH | `aud22_confirm_het_han_bi_huy_khong_thuc_thi`, `aud22_confirm_huy_khi_requester_disconnect`, `aud06_aud22_preempt_lease_huy_confirm_va_audit`, `uigw::audit::aud22_guest_confirm_het_ttl_khong_thuc_thi` |
| AUD-24 | Resize audit đúng; harness `term-resize` giữ 0 tăng heap | XANH (QEMU) | Host: `kt841b_resize` 7/7, `aud03_*`. QEMU `term-resize.sh` **9/9**, heap **15024 → 15024/65536** (0 tăng), 123 marker `term resize`, `stats audit=8 seq=126`; xem §4.1 |
| AUD-25 | Burst/loop không panic, heap không phình | XANH (QEMU + host) | Host: `kt841b_resize` 7/7, `aud05`, burst input KT-879. QEMU: `editor.sh` 15/15 (heap **15216 → 15216**, 0 B tăng, < 57344), `term-resize.sh` 9/9, `desktop-sync.sh` 16/16 (heap 19392/65536, 5 audit marker đúng thứ tự), `audit-persist.sh` 10/10, `desktop-delete-persist.sh` 18/18 (seq 1,2,3 → 1..4, không lệch). **Còn nợ R-14** (audit RAM `Vec` không biên cho action thường) |
| AUD-26 | Summary tối thiểu, không lộ nội dung/secret | XANH | `aud26_summary_toi_thieu_khong_noi_dung_secret` (save `len=`, run cắt ≤200/≤300, Key/SetValue không secret, ConfirmRequest/PendingConfirm không nội dung); `uigw::audit::aud26...`; `aud02...` không nội dung |

## 3. Red-first (D2-05)

Tạo `lib/vifast-gateway-core/tests/kt866_policy_audit.rs` (6 probe ban đầu) **trước** khi sửa
production. Chạy trên base `d95bd92c`:

```
cargo test -p vifast-gateway-core --test kt866_policy_audit
test result: FAILED. 0 passed; 6 failed; 0 ignored; 0 measured; 0 filtered out
```

6 ca đỏ: `aud03_resize...` (audit left 1/right 2), `aud06_release_write...` (1/2),
`aud06_disconnect_owner...`, `aud06_lease_het_tll...`, `aud22_confirm_het_han...` (thiếu
`Rejected("confirm_expired")`), `aud22_confirm_huy_khi_requester_disconnect...` (thiếu
`Rejected("confirm_cancelled")`). Log: [evidence/red-probe.log](./kt866-evidence-20261219/red-probe.log).

## 4. Lệnh kiểm + kết quả sau merge `main` (cây làm việc trước commit, đã giải xung đột)

Tất cả chạy trên worktree `wt-kt866`, sau khi giải xung đột và `cargo fmt --all` (cả 2 workspace),
trước khi tạo merge commit. Log đầy đủ ở [`kt866-evidence-20261219/`](./kt866-evidence-20261219/).

| Lệnh | Kết quả (nguyên văn từ log) |
|---|---|
| `cargo test -p vifast-gateway-core` | **70 passed; 0 failed** (9 test binary), gồm `kt866_policy_audit` 15/15, `input_ime` 11/11, `kt841b_resize` 7/7, `kt845_lease_timeout` 4/4 |
| `cargo test -p vifast-gateway-hosted` | **15 passed; 0 failed** (5 binary) |
| `cargo test -p vifast-uigw` | **137 passed; 0 failed** (17 binary), gồm 5 ca mới `tests::audit::aud*` |
| `RUSTFLAGS="--cfg rt_alloc" cargo test --manifest-path user/Cargo.toml -p vifast-fssrv -p vifast-uigw-guest` | **85 passed; 0 failed** (fssrv 47 + uigw 38), gồm `kt866_audit_protect` 2/2, `tests::audit` 5/5 |
| `cargo build -p vifast-kbin-riscv64 --target riscv64gc-unknown-none-elf --release --features product-desktop` (trong `kernel/`) | **Finished** `release` profile (31.59 s) — biên dịch lại product-desktop gồm `termsrv_desktop.elf` (`termsrv_qemu.rs`, `termsrv_audit.rs`) và `fs_qemu.elf` (theo `build.rs`); chỉ warning có sẵn của kbin |
| `cargo clippy -p vifast-gateway-core -p vifast-gateway-hosted -p vifast-uigw --all-targets -- -D warnings` | Finished, **0 warning** |
| `RUSTFLAGS="--cfg rt_alloc" cargo clippy --manifest-path user/Cargo.toml -p vifast-fssrv -p vifast-uigw-guest --all-targets -- -D warnings` | Finished, **0 warning** |
| `cargo fmt --all --check` + `cargo fmt --all --manifest-path user/Cargo.toml --check` | `FMT_OK` |

**Không chạy** T2/`gate --fast`/nightly (theo yêu cầu task).

### 4.1. Bổ sung sau review lead — R1 + QEMU (AUD-24/25)

- **R1**: `gateway.rs` `1760` dòng (đỏ) đã tách `handle_session` + `audit_lease_event`/
  `cancel_pending_for_client`/`expire_pending_confirms` sang **`lib/vifast-gateway-core/src/policy_gate.rs`**
  (`mod policy_gate;` trong lib.rs); trường/helper nội crate được `pub(crate)` để module mới dùng,
  **API công khai/hành vi không đổi**. Đo lại: `gateway.rs` **1311** dòng,
  `policy_gate.rs` **469** dòng (đều ≤ 1500). `./bin/vifast rules` ⇒ **PASS**
  (`E1 tên tệp NTFS: PASS (2327 tên tracked)`).
- Re-run sau tách (cây làm việc trước commit bổ sung): `cargo test -p vifast-gateway-core`
  **70 passed; 0 failed** (gồm `kt866_policy_audit` 15/15, `input_ime` 11/11);
  `cargo test -p vifast-gateway-hosted` **15 passed; 0 failed**; `cargo test -p vifast-uigw`
  **137 passed; 0 failed**; `user` (`vifast-fssrv` + `vifast-uigw-guest`) **85 passed; 0 failed**;
  clippy host/user **0 warning**; `cargo fmt --all --check` hai workspace **FMT_OK**;
  product-desktop build **Finished** (38.41 s).
- **QEMU** (1 QEMU/lúc, ảnh `product-desktop` build từ code đã tách; log ghi
  `HEAD=a7231c1f dirty=4`), dùng đúng ngưỡng/kỳ vọng hiện có, **không sửa harness**:
  - `test/boot/editor.sh` (KT842): **15/15** — 10 vòng mở/lưu heap **15216 → 15216/65536**
    (0 B tăng, `< 57344`); `/hello.txt` bền đúng nội dung; không PANIC. Log
    [editor-qemu.log](./kt866-evidence-20261219/editor-qemu.log).
  - `test/boot/term-resize.sh` (KT841B): **9/9** — 120 resize burst heap **15024 → 15024/65536**
    (0 tăng); 123 marker; `stats audit=8 seq=126`; QEMU sống. Log
    [term-resize-qemu.log](./kt866-evidence-20261219/term-resize-qemu.log).
  - `test/boot/desktop-sync.sh` (KT831): **16/16** — 5 audit marker đúng thứ tự, WS reconnect
    delta, heap **19392/65536** cuối, 0 PANIC. Log
    [desktop-sync-qemu.log](./kt866-evidence-20261219/desktop-sync-qemu.log).
  - `test/boot/audit-persist.sh` (KT742): **10/10** — boot1 records **2** seqs 1,2 (`size=149`);
    boot2 records **3** seqs 1,2,3 (`size=222`); `torn=0`; không lệch seq. Log
    [audit-persist-qemu.log](./kt866-evidence-20261219/audit-persist-qemu.log).
  - `test/boot/desktop-delete-persist.sh` (KT835B, chạy thêm): **18/18** — boot1 records **3**
    seqs 1,2,3; boot2 records **4** seqs 1..4 (`size=300`); `torn=0`. Log
    [desktop-delete-persist-qemu.log](./kt866-evidence-20261219/desktop-delete-persist-qemu.log).
- Bằng chứng R1: [rules-r1.log](./kt866-evidence-20261219/rules-r1.log),
  [gateway-core-r1.log](./kt866-evidence-20261219/gateway-core-r1.log),
  [gateway-hosted-r1.log](./kt866-evidence-20261219/gateway-hosted-r1.log),
  [uigw-tool-r1.log](./kt866-evidence-20261219/uigw-tool-r1.log),
  [user-tests-r1.log](./kt866-evidence-20261219/user-tests-r1.log),
  [clippy-host-r1.log](./kt866-evidence-20261219/clippy-host-r1.log),
  [build-desktop-r1.log](./kt866-evidence-20261219/build-desktop-r1.log).

## 5. Nợ / rủi ro / điểm cần lead quyết

1. **AUD-21 (token lifecycle)** — chưa có token registry (KT-865). Nợ chuyển tiếp; không tuyên bố
   đã đạt AUD-21.
2. **AUD-24/AUD-25 QEMU**: đã chạy `term-resize.sh` 9/9, `editor.sh` 15/15, `desktop-sync.sh`
   16/16, `audit-persist.sh` 10/10, `desktop-delete-persist.sh` 18/18 — heap/resize/audit seq
   đúng, **không phải sửa kỳ vọng hay nới ngưỡng**. Tiếp tục theo dõi trong T2/đợt tích hợp.
3. **R-14 (audit RAM không biên)**: `Policy.audit: Vec` vẫn tăng vô hạn cho action thường/không
   phải Resize. Chưa cài cap/drop LevelDB; nếu cần, task riêng (KT-866b hoặc nợ v0.1).
4. **Cửa sổ hiệu ứng trước audit (D-06)**: với action thường, backend chạy trước khi ghi audit bền
   (để audit lỗi ⇒ không Ack). Nếu sink lỗi runtime, hiệu ứng backend của action đó đã xảy ra
   nhưng không có Ack/entry Allowed; policy chuyển read-only vĩnh viễn tới reboot. Với Input
   Commit/Replace, engine/input state đã tiến trước khi audit; lỗi ⇒ Rejected, không phát event,
   nhưng không rollback được state nội bộ.
5. **Không có đường phục hồi read-only** ngoài khởi động lại (chủ ý D-06; ghi nợ nếu cần
   hot-recovery).
6. **`lease_preempt`** ghi `Allowed` actor Local summary `lease_preempt`; phiếu Confirm của holder
   bị preempt được audit `confirm_cancelled` (giữ summary hành động gốc). Nếu lead muốn mã
   outcome riêng `lease_preempt` thay vì `Allowed` + summary, cần thống nhất với schema AUD-04
   (hiện chỉ 3 mã mới thêm; không đổi index cũ).
7. **RawKey legacy vs mới**: `Action::Key` vẫn legacy (summary `key(node)` không ký tự);
   `Action::Input` dùng `ia.name()` (không ký tự/preedit) và audit `input_commit`/`input_replace`
   từ KT-879. Đã kiểm read-only và audit-trước-Ack cho Commit/Replace; chưa có test riêng
   "sink lỗi khi input commit" (đường này dùng chung `record_input_audit` trả bool).
8. **`free-list`/heap desktop**: thay đổi KT-866 không đụng allocator; baseline KT-862 giữ nguyên
   (QEMU editor/term-resize/desktop-sync đều 0 tăng heap trong chu kỳ đo).
9. **R1**: `gateway.rs` từ 1760 xuống 1311 dòng; `policy_gate.rs` 469 dòng. `./bin/vifast rules`
   PASS. Không nới R1; không thêm `#[allow]` để né.

## 6. Xung đột merge `main` `6853301b`

- `gateway.rs`: xung đột import `vifast_ui_proto` (giữ `FieldKind`, `ImeMode` của KT-879 + `Value`
  của KT-866); KT-879 thêm `handle_input`/`handle_focus`/`reconcile_input` auto-merge. Đã thêm
  guard read-only + audit-trước-event trong `input.rs`; `summarize_with_label` giữ arm `Action::Input`
  của KT-879 (bỏ arm trùng của KT-866).
- `lib.rs`: giữ `pub use ime/input` của KT-879, bỏ `live` (KT-881), vẫn re-export `AuditSinkError`.
- `tools/vifast-uigw/src/server.rs`: giữ `vifast_gateway_hosted::{CommandSink, DemoWorkspace,
  LiveGuestWorkspace}` (KT-881) + `AuditSinkError` và import `Delivery` (bỏ `CommandSink`/demo khỏi
  gateway-core).
- `termsrv_qemu.rs`: KT-858 tự merge; giữ nguyên tối thiểu `confirm_from_gateway` +
  `sync_confirm_from_gateway`; stress `product-desktop` build xanh (31.59 s).
- `policy.rs`: auto-merge (giữ scope KT-879 + sink/read-only KT-866).
- `user/uigw/src/{guest,backend}.rs`: auto-merge (giữ arm KT-879 + `send_local_write`/audit-read-only
  KT-866).

## 7. Kết luận ngắn

Host-level AUD-01..09, 20, 22, 26 xanh; AUD-24/25 xanh thêm bằng QEMU (term-resize, editor,
desktop-sync, audit-persist, desktop-delete-persist); AUD-21 blocked bởi KT-865; R-14 (RAM audit
không biên) còn nợ. Merge `main` giữ cả input protocol KT-879, hosted crate KT-881 và audit
KT-866; các test policy/audit/confirm/input đều xanh, `product-desktop` build xanh; R1 đã tách
`policy_gate.rs` và `./bin/vifast rules` PASS. Chưa push, chưa chạm `main`, chưa T2.
