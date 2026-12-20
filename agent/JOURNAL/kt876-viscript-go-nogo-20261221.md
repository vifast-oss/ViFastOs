<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-876 — ViScript Go/No-Go sau v0.1.0 (report, 0 code sản phẩm)

**Ngày:** 2026-12-21 (JST) · **Người ghi:** Lead · **Trạng thái:** **DONE — quyết định: host-only
(guest No-Go trong dòng v0.1/v0.2 gần)** · **Phạm vi:** chỉ báo cáo/quyết định; **0 dòng** `kernel/`,
`user/`, `lib/`, `spec/`, harness; không thêm T2/harness.

## 1. Câu hỏi & tiêu chí đã chốt

`D2-388` (2026-12-19) đặt ViScript **ngoài v0.1**, không phải điều kiện phát hành; sau `v0.1.0`,
`KT-876` quyết định Go/No-Go theo bốn tiêu chí: (1) API/bridge v0.1 ổn định; (2) ViScript có đường
`no_std`/WASI phù hợp; (3) lọt heap/trang sau đo; (4) qua allowlist. Nếu Go mới mở **Demand Ticket
riêng** cho guest; không tự thêm runtime/ngôn ngữ vào ảnh.

## 2. Dữ kiện đo trên bản phát hành `v0.1.0` (đã có, không đo mới)

| Tiêu chí | Dữ kiện thực trên cây | Kết luận |
|---|---|---|
| API/bridge v0.1 ổn định | WS `/ws` strict (`KT-865b`), app bridge 3 cap 49/50/51 + `Frame` 4 KiB (`KT-869/870/872`), SDK Rust + Elm-style (`KT-871/873/880b`); T2 **118/118**, nightly --core **3/3**, soak **7/7** trên cùng inputs `bc6049c82e72db3b` (`docs/releases/v0.1.0.md` §8) | **Đạt** — đủ làm điểm tựa cho client host, chưa phải cam kết ABI cho runtime khách |
| Đường `no_std`/WASI của ViScript | `VISCRIPT.md`: mã ViScript ở repo riêng `vifast-oss/ViScript` (host tools, std/WASI preview); repo này **0** crate/nguồn ViScript; chưa có bằng chứng bản `no_std` nhúng/link vào ảnh guest | **Chưa đạt** — chưa có artifact đo được để xét |
| Heap/trang sau đo | Ảnh phát hành: `termsrv` heap **64 KiB**, ready **16.976/65.536 B**, idle; app ngoài bump **96 KiB** (đỉnh phiên 2 **17.856/98.304 B**); ELF merge **124/160** (M4 ≤148, trần 160); headroom kernel 2 MiB ảnh `app-rig` ~17,4 KB ⇒ LTO fat bắt buộc (`docs/guides/limits.md` §1–§2) | **Chưa đạt cho guest** — không còn ngân sách heap/trang để thêm VM/runtime; thêm vào guest sẽ phá M4 hoặc heap |
| Allowlist/phụ thuộc | `D2-21` allowlist giấy phép; Rust-first, không VM/ngôn ngữ mới trong guest (`D2-388`, `D2-371`); không có Demand Ticket cho runtime ngôn ngữ thứ hai | **Chưa đạt** — cần Demand Ticket riêng + duyệt allowlist/dep mới trước khi thêm |
| Protocol trung lập ngôn ngữ | UI/app-bridge protocol giữ độc lập Rust (`D2-388` mục 3); client host ViScript dùng được WS/Bearer/subprotocol + token Local hiện có, **0 byte guest** | **Đạt cho host-only** |

## 3. Quyết định

- **Guest runtime: No-Go** trong v0.1 và v0.2 gần. Không thêm ViScript/VM/ngôn ngữ mới vào
  `termsrv`/kernel/ảnh; không mở Demand Ticket guest lúc này vì chưa có bằng chứng `no_std`/WASI
  nhúng, chưa có số heap/trang đạt, và chưa có duyệt allowlist.
- **Host-only: Go** — ViScript (repo riêng) có thể làm **automation/agent client phía host** nối
  tới guest qua đường sản phẩm hiện có: WS `/ws` strict, token Local đọc từ serial log, scope
  Agent/Remote, lease/audit; không cần sửa OS, không cấp thêm byte guest.
- **Điều kiện mở lại guest**: một Demand Ticket riêng kèm (a) bản ViScript `no_std`/WASI link được,
  (b) đo heap/trang cụ thể lọt trần hiện hành (M4 ≤148/160, heap 64 KiB termsrv + ngân sách app),
  (c) allowlist/dep được duyệt, (d) giữ tương thích protocol trung lập ngôn ngữ. Không có các mục
  này thì giữ host-only.

## 4. Việc đã làm / bằng chứng

- Chỉ tạo báo cáo này + cập nhật `agent/QUEUE.md` (KT-876 DONE), `agent/STATE.md`, `agent/NOW.md`,
  `docs/ROADMAP.md`, `docs/hien-trang/05-ui-gateway.md` (liên kết quyết định). **0 code sản phẩm**,
  **0 harness/T2**, **0 `spec/`**.
- Cơ sở: `VISCRIPT.md`, `agent/DECISIONS.md` `D2-388` (và `D2-371`, `D2-21`), `docs/releases/v0.1.0.md`
  §7–§8, `docs/guides/limits.md` §1–§2, `agent/STATE.md` (T2 118/118 @`83a08e1f9488`, nightly core
  3/3 @`81b293585`, soak 7/7 @`d1639fbda`, ELF 124/160, tag `v0.1.0`).
