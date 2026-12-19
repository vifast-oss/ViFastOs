# NOW — điểm vào nhanh cho phiên AI Agent

> Tệp tầng 1 (đọc cùng `AGENTS.md` và `agent/STATE.md`). Chi tiết trạng thái/bằng chứng ở
> `agent/STATE.md`; lộ trình ở `docs/ROADMAP.md`; nhu cầu kernel ở `agent/DEMAND.md`.
> Bản đầy đủ trước đợt dọn 2026-12-18 lưu ở tag **`docs-archive-2026-12-18`**
> (`git show docs-archive-2026-12-18:agent/NOW.md`).

## Trạng thái (2026-12-19)

- **Đã xong**: U1/U2/U3 (`KT-819..KT-831`, `KT-740..KT-742`, `KT-834`, `KT-835`, `KT-847`); **U4**
  (`KT-835b`, `KT-841a`, `KT-840`, `KT-842`, `KT-843` — T2 113/113 `@1fb96a5f`, nightly core 3/3
  `@82eda38a`, soak 7/7 `@03b4b7f6`); **U5** (`KT-841b` `9194e681`, `KT-844a` `178105e7`, `KT-844b`
  `2a32e84e`, `KT-845` `02b7039c`, `KT-846a` `2af096ac`, `KT-846b` `865829e3`) + **`KT-849`**
  (`1b911672` harness, `5c1072ba` input/render, socket `f794143f`); **U5.2 DONE** (`D2-384`):
  `KT-850` (`DM-17` preemption — `f62fe6c7`), `KT-851` (netsrv đa listener — `016325b6`), `KT-852`
  (4th WS 503 + WATCH + retry/đường socket — `feca3ef0`); **U5.3 DONE** (`D2-386`): `KT-853` (race
  503 — `35881251`), `KT-854` (identity watch — `a24876d2`). T2 118/118 + nightly core 3/3 + soak 7/7
  + `check` PASS trên `f8198e48` (mã `35881251`). Nhánh dọn tài liệu `docs/don-tai-lieu-2026-12-18`
  đã hợp nhất (`2689efa8`); tag `docs-archive-2026-12-18` → `2bdadae2`.
- **Kế hoạch v0.1 đã chốt** (`D2-387`/`D2-388`/`D2-389`/`D2-390`): **Agent-Native OS dùng được** — chỉ
  theo **mốc M0–M4** (v0.1) + M5 hậu phát hành, không lịch/tuần; xem
  `agent/JOURNAL/v0.1-ke-hoach-20261219.md` và `docs/ROADMAP.md` §3g. **27 task mới `KT-855` đến
  `KT-881`**: **8 READY** (KT-855 baseline, KT-856 DM-18 ABI, KT-860 generic Web, KT-862 allocator
  spike, KT-864 threat model, KT-868 network hardening, **KT-877 kiến trúc nền/input**, **KT-878
  spike ViFastKey no_std**), 19 BLOCKED mới theo phụ thuộc. Bổ sung **cổng chống đường demo**
  (`KT-881`) và **input tiếng Việt tối thiểu ViFastKey Telex/VNI** (`KT-879`/`KT-880`) vào v0.1;
  Rust-first + Elm-style; **ViScript ngoài v0.1**; kernel chỉ DM-18. `v0.1.0` chỉ tag khi M0–M4 xanh.
- **Chờ/khóa**: `KT-732` BLOCKED; `KT-848` giữ U6 (chờ phần cứng K5′); `DM-17` **đóng**; `DM-18` **đã
  duyệt hướng** (`D2-389`: syscall 16/17, Timeout 16, deadline 10 ms, idle wfi; `KT-856` READY);
  `DM-08` chờ A0; K6 còn `N1`/`N3` MỘT PHẦN.
- **Bước kế tiếp**: đọc kế hoạch v0.1, lead điều phối 8 task READY — ưu tiên M0: `KT-855` (baseline/
  ảnh/Local seat), `KT-877` (ADR kiến trúc nền/input + danh sách đường demo cấm), `KT-878` (spike
  ViFastKey no_std); song song `KT-856` (DM-18 ABI), `KT-860` (generic Web), `KT-862` (allocator
  spike), `KT-864` (threat model), `KT-868` (network). `KT-869` chuyển BLOCKED chờ `KT-877`;
  `KT-857`/`KT-858` chờ `KT-856`/`KT-857`; giữ `main` xanh, không cần QEMU ngoài baseline/cổng.
- **Bằng chứng neo**: T2 PASS 118/118 `@f8198e48` (mã `35881251`; wall 1505937 ms,
  `build-inputs=53d407b6d3d09049`, `kernel-inputs=c37ddea24202d736`, dirty=0; `term-resize` 98638,
  `editor` 62594, `lease` 50958, `sync` 50922, `guest-ws` 41515, `mouse` 38257, `actor` 35399,
  `net-listen` 28577); nightly core `nightly-20261218-212030-f8198e48` (L1 564 s, Miri 773 s, đột
  biến 2898 s); soak 7/7 `nightly-20261218-223116-5b797923` (167/364/500/501 s + 9/7/8 s);
  `check` PASS 181080 ms (sau sổ). U5.2 `@0020f5d3` / U5 `@f794143f` giữ nguyên bằng chứng.

## Điểm vào & lệnh hay dùng

- `./bin/vifast ui os --disk os.img --build` (Web Desktop đĩa bền) · `./bin/vifast ui desktop --disk os.img`
- `./bin/vifast ui live --all --seconds 10` · `bash test/boot/desktop-sync.sh` ·
  `bash test/boot/guest-ws-direct.sh` · `bash test/boot/term-resize.sh` (unpaced) ·
  `bash test/boot/dm17-preempt.sh` (alias) · `bash test/boot/net-listen.sh` · `bash test/boot/editor.sh`
- `./bin/vifast nightly --core` · `./bin/vifast nightly --soak` · `./bin/vifast check` ·
  `./bin/vifast gate --fast`
- Kế hoạch gần nhất: **`agent/JOURNAL/v0.1-ke-hoach-20261219.md`**, `agent/JOURNAL/dm18-ke-hoach-20261219.md`,
  `agent/JOURNAL/u5.3-chot-so-20261219.md`, `agent/JOURNAL/u5.2-ke-hoach-20261218.md`,
  `agent/JOURNAL/u5-ke-hoach-20261218.md`; nhật ký
  `kt850-dm17-preemption-20261218.md`, `kt851-netsrv-multi-20261218.md`,
  `kt852-no-nho-u5-20261218.md`, `kt853-ws503-race-20261219.md`, `kt854-identity-watch-20261219.md`,
  `kt849-t2-hardening-20261218.md`.
- Kiến trúc gateway: `agent/JOURNAL/kien-truc-headless-ui-gateway.md`; quy trình phát triển:
  `agent/JOURNAL/quy-trinh-phat-trien.md`.

## Giới hạn & nợ đã biết

- **Files** (desktop): chỉ tệp thường gốc `/`, tên ≤ 23 B, Preview ≤ 256 B; chưa create/rename ở panel
  Files; ẩn + chặn `/audit.log`; audit hash-chain **không** phát hiện cắt đuôi khi không có head ngoài.
- **Desktop**: Processes rỗng; tablet chỉ QEMU `virt`/`product-desktop`; chưa chuột phải/cuộn/kéo;
  Editor chỉ append + backspace, tệp > 512 B từ chối mở, Local save không audit; không kill con
  foreground (`KT-841a`); legacy `OP_*` bump ở `fs_qemu` (`KT-843`).
- **Mạng/WS**: netsrv tối đa **2 listener**, accept queue 2, server-side **thiếu RTO/retransmit**;
  4th WS conn nhận HTTP 503 (0 heap thêm; race accept/503 đã đóng `KT-853`); reply net dùng chung
  với shell, handshake ≤ 1 s/slot, không TLS; busy-poll ~350 poll/s + QEMU idle ~100% (`DM-18`,
  kế hoạch `dm18-ke-hoach-20261219.md`).
- **Kernel**: `DM-17` **đóng** (`KT-850`); workaround `D2-381` đã gỡ (term-resize unpaced); build
  script kernel không còn rerun mỗi lượt (`KT-854`). Nợ: `proc_rt.rs` 1474/1500 dòng; entry REG cũ
  nếu TCB ObjId tái dùng trước `register`; `parked` 1 stop/TCB (chỉ ghi đè Yield/Preempt khi đã
  Ready/Running).
- **Web**: panel Files semantic qua `hub --desktop-relay` trống; relay đồng bộ terminal; hosted Web
  UI không còn option Local (`D2-380`).
- **Cổng**: race ảnh `kernel/target` giữa làn T2 (T-INFRA); RTC harness flaky; marker `native sel`
  có thể dính cuối dòng shell; T0 đỏ ở `vifast-programs` do lỗi host-test `no_std` có sẵn (không
  phải cổng); K6 còn `N1`/`N3` MỘT PHẦN (`agent/BLOCKED.md`).
- **Lịch sử & bài học** chắt từ kế hoạch/nhật ký cũ: `docs/hien-trang/08-lich-su-u1-u3.md`; toàn văn
  cũ ở tag `docs-archive-2026-12-18`.

## 10 việc gần nhất đã chốt

- `KT-853` — race 503: `ServerConn.rejected`/`mark_rejected`; `TcpServer::accept` bỏ conn đã bị từ
  chối (FIFO conn hợp lệ, 0 heap); netsrv 60/60, vifast-net 180/180, guest-ws 12/12, net-listen 15/15.
- `KT-854` — `identity_watch_paths` watch `kernel/vifast-kbin-<arch>` (hết rerun build script mỗi
  lượt); test host 3 arch; trước 2 lượt đều Compiling, sau lượt 2 0 Compiling, touch vẫn rebuild.
- `KT-850` — `DM-17`: chủ lượt `OWNER` giữ `Task.tf`; park stop+frame của tác vụ `switch_to`;
  `switch_to` áp `apply_ipc_return`; khe preempt không trùng; gỡ workaround `D2-381` — unpaced 8/8,
  term-resize 9/9, T2 bước 120 unpaced 98638 ms.
- `KT-851` — netsrv đa listener: `MAX_LISTENERS=2` + `TcpStore` 2 ô lớn/2 dự phòng, giữ
  `MAX_SESSIONS=4`; shell `listen [port2]`; `net-listen.sh` 15/15; host 55/55.
- `KT-852` — 4th WS conn trả `HTTP/1.1 503` + FIN (giữ `MAX_SESSIONS=4`, 0 heap thêm); WATCH
  `generated_socket.rs`; `uigw-desktop` retry hub; `hardening-max` socket ngắn; guest-ws 12/12.
- `KT-849` — T2 hardening: gộp vẽ + vét phím quanh IPC, 16 đệm virtio-input U-mode, Alt/Ctrl
  one-shot, editor_save fast path, retry relay hub 15 s, mouse no-tablet readiness, socket monitor
  ngắn — T2 118/118.
- `KT-841b` — Resize terminal: `term.vidl` append `resize`/`get_size`, gateway/UI/termsrv,
  `term-resize.sh` 9/9.
- `KT-846b` — WS `/ws` trực tiếp trong guest, 3 slot + role gate, `guest-ws-direct.sh` 12/12; kernel
  cap net 2 copy (`DM-07`).
- `KT-846a` — WS codec `no_std` 0-alloc + tách `Remote(id)`/`Agent(id)` + role gate relay.
- `KT-844b` — `socket.vidl` `listen`/`accept` + netsrv + `net-listen.sh` 10/10.
