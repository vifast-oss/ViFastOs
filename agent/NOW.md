# NOW — điểm vào nhanh cho phiên AI Agent

> Tệp tầng 1 (đọc cùng `AGENTS.md` và `agent/STATE.md`). Chi tiết trạng thái/bằng chứng ở
> `agent/STATE.md`; lộ trình ở `docs/ROADMAP.md`; nhu cầu kernel ở `agent/DEMAND.md`.
> Bản đầy đủ trước đợt dọn 2026-12-18 lưu ở tag **`docs-archive-2026-12-18`**
> (`git show docs-archive-2026-12-18:agent/NOW.md`).

## Trạng thái (2026-12-18/19)

- **Đã xong**: U1/U2/U3 (`KT-819..KT-831`, `KT-740..KT-742`, `KT-834`, `KT-835`, `KT-847`); **U4**
  (`KT-835b`, `KT-841a`, `KT-840`, `KT-842`, `KT-843` — T2 113/113 `@1fb96a5f`, nightly core 3/3
  `@82eda38a`, soak 7/7 `@03b4b7f6`); **U5** (`KT-841b` `9194e681`, `KT-844a` `178105e7`, `KT-844b`
  `2a32e84e`, `KT-845` `02b7039c`, `KT-846a` `2af096ac`, `KT-846b` `865829e3`) + **`KT-849`**
  (T2 hardening: `1b911672` harness, `5c1072ba` input/render, socket `f794143f`) — **T2 118/118 +
  nightly core/soak `@f794143f`**.
- **U5.2 — đã merge đủ 3 task (`D2-383`)**: `KT-850` (`DM-17` preemption — `f62fe6c7`), `KT-851`
  (netsrv đa listener — `016325b6`), `KT-852` (4th WS 503 + WATCH + retry/đường socket — `feca3ef0`).
  Lead đang chạy cổng cuối U5.2 trên `f62fe6c7`: `check` → T2 118 bước → nightly core → soak → sổ;
  kế hoạch `agent/JOURNAL/u5.2-ke-hoach-20261218.md`.
- **Chờ/khóa**: `KT-732` BLOCKED; `KT-848` giữ U6 (chờ phần cứng K5′); `DM-17` MỞ (đang `KT-850`);
  `DM-18` MỞ (busy-poll ~350 `poll_gateway`/s + QEMU idle ~100%, phiên sau).
- **Bước kế tiếp**: 20:15 UTC merge (chỉ task đã xanh) → `./bin/vifast check` → `T2` 118 bước →
  `nightly --core` → `nightly --soak` → sổ U5.2; hạn phiên **01:00 UTC 2026-12-19** (10:00 JST).
- **Bằng chứng neo**: T2 PASS 118/118 `@f794143f` (wall 1571482 ms, `build-inputs=8ee0838fbf7af8c6`,
  `kernel-inputs=badf3338e29ce8bf`, dirty=0); nightly core `nightly-20261218-153620-f794143f` (L1 566 s,
  Miri 756 s, đột biến 2856 s); soak 7/7 `nightly-20261218-164621-66211e00`; `check` PASS 166516 ms (sau
  merge docs + sổ). `KT-849`: T2 lượt 1 115/118 (`editor` 8/15, `mouse` 14/15, `actor-roles` hub
  refused) → lượt 2 117/118 (`monitor.93043.sock` 107 B > giới hạn 104 B) → lượt 3 118/118;
  nhật ký `agent/JOURNAL/kt849-t2-hardening-20261218.md`.

## Điểm vào & lệnh hay dùng

- `./bin/vifast ui os --disk os.img --build` (Web Desktop đĩa bền) · `./bin/vifast ui desktop --disk os.img`
- `./bin/vifast ui live --all --seconds 10` · `bash test/boot/desktop-sync.sh` ·
  `bash test/boot/guest-ws-direct.sh` · `bash test/boot/term-resize.sh` · `bash test/boot/editor.sh`
- Kế hoạch gần nhất: `agent/JOURNAL/u5.2-ke-hoach-20261218.md`, `agent/JOURNAL/u5-ke-hoach-20261218.md`,
  `agent/JOURNAL/kt849-t2-hardening-20261218.md`; kiến trúc gateway:
  `agent/JOURNAL/kien-truc-headless-ui-gateway.md`; quy trình phát triển:
  `agent/JOURNAL/quy-trinh-phat-trien.md`.

## Giới hạn & nợ đã biết

- **Files** (desktop): chỉ tệp thường gốc `/`, tên ≤ 23 B, Preview ≤ 256 B; chưa create/rename ở panel
  Files; ẩn + chặn `/audit.log`; audit hash-chain **không** phát hiện cắt đuôi khi không có head ngoài.
- **Desktop**: Processes rỗng; tablet chỉ QEMU `virt`/`product-desktop`; chưa chuột phải/cuộn/kéo;
  Editor chỉ append + backspace, tệp > 512 B từ chối mở, Local save không audit; không kill con
  foreground (`KT-841a`); legacy `OP_*` bump ở `fs_qemu` (`KT-843`).
- **Mạng/WS**: `KT-844b` 1 listener/netsrv + thiếu RTO + `kernel/vifast-kbin-riscv64/build.rs` chưa watch
  `generated_socket.rs`; `KT-846b` kết nối 4 chưa 503, reply net dùng chung với shell, handshake ≤ 1 s/slot,
  không TLS; `KT-845` busy-poll ~350 poll/s + QEMU idle ~100% (cần ABI/kernel timeout — `DM-18`).
- **Kernel**: `DM-17` preemption/VSpace (fault `Execute scause=0xc sepc=0x400049d4`, biến thể
  `term: reply err errors=1` treo) — workaround `term-resize` 120 ms/action (`D2-381`), đang sửa `KT-850`.
- **Web**: panel Files semantic qua `hub --desktop-relay` trống; relay đồng bộ terminal; hosted Web
  UI không còn option Local (`D2-380`).
- **Cổng**: race ảnh `kernel/target` giữa làn T2 (T-INFRA); RTC harness flaky; marker `native sel`
  có thể dính cuối dòng shell; T0 đỏ ở `vifast-programs` do lỗi host-test `no_std` có sẵn (không
  phải cổng); K6 còn `N1`/`N3` MỘT PHẦN (`agent/BLOCKED.md`).
- **Lịch sử & bài học** chắt từ kế hoạch/nhật ký cũ: `docs/hien-trang/08-lich-su-u1-u3.md`; toàn văn
  cũ ở tag `docs-archive-2026-12-18`.

## 10 việc gần nhất đã chốt

- `KT-849` — T2 hardening: sửa mất phím Editor dưới tải (gộp vẽ + vét phím quanh IPC + 16 đệm
  virtio-input U-mode + Alt/Ctrl one-shot + editor_save fast path), retry hub 15 s, mouse no-tablet
  chờ readiness, đường socket ngắn cho 7 harness — T2 118/118.
- `KT-841b` — Resize terminal: `term.vidl` append `resize`/`get_size`, gateway/UI/termsrv,
  `term-resize.sh` 9/9.
- `KT-846b` — WS `/ws` trực tiếp trong guest, 3 slot + role gate, `guest-ws-direct.sh` 12/12; kernel
  cap net 2 copy (`DM-07`).
- `KT-846a` — WS codec `no_std` 0-alloc + tách `Remote(id)`/`Agent(id)` + role gate relay.
- `KT-844b` — `socket.vidl` `listen`/`accept` + netsrv + `net-listen.sh` 10/10.
- `KT-844a` — TCP passive-open trong `lib/vifast-net` + 16 test host.
- `KT-845` — heartbeat + tự nhả writer lease (`desktop-lease-timeout.sh` 5/5); nợ busy-poll.
- `KT-843` — generation counter `fssrv` + `fs.vidl` method 10 (`DM-06`).
- `KT-842` — Editor 512 B + clipboard 256 B, heap 0 B tăng.
- `KT-841a` — Ctrl-C `0x03` huỷ dòng lệnh (`shell-ctrlc.sh` 6/6).
