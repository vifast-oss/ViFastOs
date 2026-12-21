<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-896 — `Invoke open` lặp phát `Upsert` (đóng `DEBT-16`, KT-861 17/17)

**Ngày:** 2026-12-21 (JST) · **Người ghi:** Lead · **Trạng thái:** **DONE** (merge `14eefab2a`)
· **Phạm vi:** `user/uigw/src/{backend,elm_desktop}.rs` +
1 test host; **0 sửa harness/kỳ vọng**, 0 `spec/`/ABI/kernel; ELF vẫn **124/160**.

## 1. Nguyên nhân `DEBT-16`

- `KT-873` cycle5 chuyển Files/Processes/Editor/Notes sang SDK Elm keyed diff: frame chỉ phát
  `Upsert` cho node **đổi**; `open` lại tệp đã mở (preview + selected giống hệt) là no-op ⇒
  `Ack` nhưng **0 `Upsert`**.
- Harness `KT-861` check12 (`static-host-off-ws-alive`, viết từ 2026-12-19 trước cycle5) vẫn đòi
  `A open notes.txt ⇒ Ack + Upsert tới cả 2` (và check3/check11 dựa cùng hợp đồng). Trên base
  `157dc9112`/`029fb0ca` check12 đỏ ổn định (`events=4 mới`, chỉ Ack + Process Upsert) — bằng
  chứng ở [`kt895` journal](../kt895-process-states-20261221.md) và
  [`kt861-base-main-157dc9112.log`](../kt895-process-states-20261221/kt861-base-main-157dc9112.log).
  Do `KT-895` chỉ là nạn nhân phát hiện, không phải nguyên nhân.
- Hướng xử lý tuân thủ `AGENTS.md` §4.2: **không nới/sửa kỳ vọng harness**; khôi phục hợp đồng
  sản phẩm `Invoke open ⇒ Upsert` (node được chạm version/seq dù nội dung giống).

## 2. Sửa

- `user/uigw/src/elm_desktop.rs`: thêm `DesktopElm::notify_file_open(tree, index)` — lấy
  `file_node_id`, `tree.update_node(id, |_| {})` (tăng `version`, đẩy `Mutation::Upsert`), rồi
  `rt.on_tree_upsert(node)` để mirror SDK khớp cây thật.
- `user/uigw/src/backend.rs` `open_node`: so `version` của node tệp trước/sau `elm_dispatch`; nếu
  không đổi (preview + selected y hệt) ⇒ gọi `notify_file_open`; cập nhật `selected_file`. Lần mở
  đầu/preview đổi vẫn đi đường diff bình thường (1 Upsert, không nhân đôi).
- Test host mới `kt896_open_repeat_emits_upsert` (mở `hello.txt` 2 lần: `seq`/`version` phải tăng).
- **Không sửa** `test/boot/kt861*`/`kt884*`/`kt872*` hay kỳ vọng nào khác.

## 3. Đỏ-trước / xanh-sau

- **Đỏ-trước** (test mới, mã cũ): `cargo test --manifest-path user/Cargo.toml -p
  vifast-uigw-guest kt896_open_repeat_emits_upsert` → **FAILED**:
  `open lặp phải phát Upsert: seq 18 -> 18` — [`host-red.log`](kt896-open-upsert-20261221/host-red.log).
- **Xanh-sau** (cùng lệnh + toàn bộ suite): lib **44 passed** (43 + test mới), integration
  **11/7/4/2/5/5** (34) — tổng **78**, 0 fail/0 ignored — [`host-green.log`](kt896-open-upsert-20261221/host-green.log).

## 4. Bằng chứng QEMU (ảnh build từ branch KT-896)

| Harness | Kết quả | Số đo chính | Log |
|---|---|---|---|
| `kt861-web-parity.sh` | **17/17 xanh** (check12 `static-host-off-ws-alive` xanh: Ack + Upsert tới cả 2) | heap `36088/65536` < 60000, 0 alloc fail/PANIC; ELF `termsrv_desktop.elf` **116 PT_LOAD + 7 stack + 1 IPC = 124/160**, 406.024 B, `sha256_16=ea5f14f7835c3097` | [`kt861-web-parity.log`](kt896-open-upsert-20261221/kt861-web-parity.log) |
| `kt884-processes.sh` | **15/15** | heap `32136/65536`; ELF **124/160**; 0 parse ps | [`kt884-processes.log`](kt896-open-upsert-20261221/kt884-processes.log) |
| `kt872-sample-app.sh` normal | **35/35** | Processes `pid=250 state=Ready`; audit sạch | [`kt872-normal.log`](kt896-open-upsert-20261221/kt872-normal.log) |
| `kt872-sample-app.sh --fault` | **31/31** | sau fault `state=Inactive`; audit sạch | [`kt872-fault.log`](kt896-open-upsert-20261221/kt872-fault.log) |

- Bằng chứng trên build lại từ commit `9f31f26e` (`# build: algo=kt134-v6
  inputs=71d7051d74dcc4d3 dirty=0`); log qemu đầy đủ tại `/tmp/kt896-kt861-clean.log`; harness giữ
  nguyên nên 17/17 là bằng chứng hành vi sản phẩm. (Lượt trước khi commit cũng 17/17, log
  `/tmp/kt896-kt861.log`, build `dirty=3`.)
- `ELF` vẫn 124/160 (0 trang thêm); **`check`** trên cây staged branch: **PASS** (258.529 ms; log
  [`check-pass.log`](kt896-open-upsert-20261221/check-pass.log)); **`check`** trên main sau merge:
  **PASS** (194.058 ms; log [`check-pass-main.log`](kt896-open-upsert-20261221/check-pass-main.log)).
- **T1 `gate --dev`** trên main sau merge: **PASS** — `gate-steps registered=119 ran=79 skipped=40
  failed=0`, wall `640.889 ms`; **KHÔNG phải full gate** (T2); log
  [`t1-gate-dev.log`](kt896-open-upsert-20261221/t1-gate-dev.log). Theo `D2-371`, thay đổi UI
  Gateway thuần dùng T0/host + harness chuyên đề + T1; T2/nightly trên main giữ bằng chứng
  gần nhất `@f8f2c9792` (kernel inputs không đổi).

## 5. Nợ / ghi chú

- `DEBT-16` **đã trả**; `DEBT-12` (Web Terminal thiếu `run`) vẫn mở và harness giờ **17/17**.
- Thay đổi UI Gateway thuần (`user/uigw`), theo `D2-371` kiểm bằng T0/host + harness chuyên đề
  (`kt861`/`kt884`/`kt872`), không thêm bước T2 (`expected.txt` giữ 118); không đổi kernel/nightly
  inputs. Nếu đợt tích hợp sau gom T2 sẽ chạy lại.
- Không còn kỳ vọng harness nào bị nới; không mở nợ mới.
