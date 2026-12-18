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
  (4th WS 503 + WATCH + retry/đường socket — `feca3ef0`). T2 118/118 + nightly core 3/3 + soak 7/7
  + `check` PASS trên `0020f5d3` (mã `f62fe6c7`). Nhánh dọn tài liệu `docs/don-tai-lieu-2026-12-18`
  đã hợp nhất (`2689efa8`); tag `docs-archive-2026-12-18` → `2bdadae2`.
- **Chờ/khóa**: `KT-732` BLOCKED; `KT-848` giữ U6 (chờ phần cứng K5′); `DM-17` **đóng**; `DM-18` MỞ
  (busy-poll ~350 `poll_gateway`/s + QEMU idle ~100%, phiên sau); `DM-08` chờ A0; K6 còn `N1`/`N3`
  MỘT PHẦN.
- **Bước kế tiếp**: không còn task READY/cổng chờ. Phiên sau mở `DM-18` (ABI timeout cho `Recv`/`Wait`
  + `wfi` khi idle), U6/`KT-848` khi có K5′; giữ `main` xanh, không cần QEMU.
- **Bằng chứng neo**: T2 PASS 118/118 `@0020f5d3` (mã `f62fe6c7`; wall 1594500 ms,
  `build-inputs=c34cd7bb474f8477`, `kernel-inputs=228c9e66b9a25540`, dirty=0; bước 120 unpaced
  97980 ms); nightly core `nightly-20261218-185835-0020f5d3` (L1 560 s, Miri 764 s, đột biến 2858 s);
  soak 7/7 `nightly-20261218-200831-3a06f378` (170/358/503/502 s + 8/7/8 s); `check` PASS
  176179 ms (sau sổ). U5 `@f794143f`: T2 118/118, nightly core 3/3, soak 7/7, `check` 166516 ms.

## Điểm vào & lệnh hay dùng

- `./bin/vifast ui os --disk os.img --build` (Web Desktop đĩa bền) · `./bin/vifast ui desktop --disk os.img`
- `./bin/vifast ui live --all --seconds 10` · `bash test/boot/desktop-sync.sh` ·
  `bash test/boot/guest-ws-direct.sh` · `bash test/boot/term-resize.sh` (unpaced) ·
  `bash test/boot/dm17-preempt.sh` (alias) · `bash test/boot/net-listen.sh` · `bash test/boot/editor.sh`
- `./bin/vifast nightly --core` · `./bin/vifast nightly --soak` · `./bin/vifast check` ·
  `./bin/vifast gate --fast`
- Kế hoạch gần nhất: `agent/JOURNAL/u5.2-ke-hoach-20261218.md`, `agent/JOURNAL/u5-ke-hoach-20261218.md`,
  nhật ký `kt850-dm17-preemption-20261218.md`, `kt851-netsrv-multi-20261218.md`,
  `kt852-no-nho-u5-20261218.md`, `kt849-t2-hardening-20261218.md`, `u5.2-chot-so-20261219.md`.
- Kiến trúc gateway: `agent/JOURNAL/kien-truc-headless-ui-gateway.md`; quy trình phát triển:
  `agent/JOURNAL/quy-trinh-phat-trien.md`.

## Giới hạn & nợ đã biết

- **Files** (desktop): chỉ tệp thường gốc `/`, tên ≤ 23 B, Preview ≤ 256 B; chưa create/rename ở panel
  Files; ẩn + chặn `/audit.log`; audit hash-chain **không** phát hiện cắt đuôi khi không có head ngoài.
- **Desktop**: Processes rỗng; tablet chỉ QEMU `virt`/`product-desktop`; chưa chuột phải/cuộn/kéo;
  Editor chỉ append + backspace, tệp > 512 B từ chối mở, Local save không audit; không kill con
  foreground (`KT-841a`); legacy `OP_*` bump ở `fs_qemu` (`KT-843`).
- **Mạng/WS**: netsrv tối đa **2 listener**, accept queue 2, server-side **thiếu RTO/retransmit**;
  4th WS conn nhận HTTP 503 (0 heap thêm) nhưng còn **race hẹp** khi một client rời đúng lúc; reply
  net dùng chung với shell, handshake ≤ 1 s/slot, không TLS; busy-poll ~350 poll/s + QEMU idle ~100%
  (`DM-18`); `kernel/vifast-kbuild/src/identity.rs` watch đường thiếu tiền tố `kernel/` nên
  `build.rs` chạy lại mỗi lượt (nợ sẵn).
- **Kernel**: `DM-17` **đóng** (`KT-850`); workaround `D2-381` đã gỡ (term-resize unpaced). Nợ:
  `proc_rt.rs` 1474/1500 dòng; entry REG cũ nếu TCB ObjId tái dùng trước `register`; `parked` 1
  stop/TCB (chỉ ghi đè Yield/Preempt khi đã Ready/Running).
- **Web**: panel Files semantic qua `hub --desktop-relay` trống; relay đồng bộ terminal; hosted Web
  UI không còn option Local (`D2-380`).
- **Cổng**: race ảnh `kernel/target` giữa làn T2 (T-INFRA); RTC harness flaky; marker `native sel`
  có thể dính cuối dòng shell; T0 đỏ ở `vifast-programs` do lỗi host-test `no_std` có sẵn (không
  phải cổng); K6 còn `N1`/`N3` MỘT PHẦN (`agent/BLOCKED.md`).
- **Lịch sử & bài học** chắt từ kế hoạch/nhật ký cũ: `docs/hien-trang/08-lich-su-u1-u3.md`; toàn văn
  cũ ở tag `docs-archive-2026-12-18`.

## 10 việc gần nhất đã chốt

- `KT-850` — `DM-17`: timer cắt lượt chủ rồi `switch_to` chạy trong `run_task` của chủ; park stop+frame
  của tác vụ kế (`OWNER`, `parked`), `switch_to` áp `apply_ipc_return`, khe preempt không trùng; gỡ
  workaround `D2-381` — unpaced 8/8 (z1–z3 ảnh sạch), term-resize 9/9, T2 bước 120 unpaced 97980 ms.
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
- `KT-844a` — TCP passive-open trong `lib/vifast-net` + 16 test host.
- `KT-845` — heartbeat + tự nhả writer lease (`desktop-lease-timeout.sh` 5/5); nợ busy-poll (`DM-18`).
