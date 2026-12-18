# NOW — điểm vào nhanh cho phiên AI Agent

> Tệp tầng 1 (đọc cùng `AGENTS.md` và `agent/STATE.md`). Chi tiết trạng thái/bằng chứng ở
> `agent/STATE.md`; lộ trình ở `docs/ROADMAP.md`; nhu cầu kernel ở `agent/DEMAND.md`.
> Bản đầy đủ trước đợt dọn 2026-12-18 lưu ở tag **`docs-archive-2026-12-18`**
> (`git show docs-archive-2026-12-18:agent/NOW.md`).

## Trạng thái (2026-12-18)

- **Đã xong**: U1/U2/U3 (`KT-819..KT-831`, `KT-740..KT-742`, `KT-834`, `KT-835`, `KT-847`); **U4**
  (`KT-835b`, `KT-841a`, `KT-840`, `KT-842`, `KT-843` — T2 113/113 `@1fb96a5f`, nightly core 3/3
  `@82eda38a`, soak 7/7 `@03b4b7f6`); **U5 đã merge đủ 6 task**: `KT-844a` (`178105e7`),
  `KT-846a` (`2af096ac`), `KT-844b` (`2a32e84e`), `KT-845` REVIEW (`02b7039c`), `KT-846b` REVIEW
  (`865829e3`, chạm kernel tối thiểu `DM-07`), `KT-841b` REVIEW (`9194e681`, Resize `term.vidl`,
  kernel chỉ `build_desktop.rs`).
- **Đang chờ**: `KT-732` BLOCKED; `KT-848` giữ U6 chờ phần cứng K5′; `DM-17` MỞ (preemption kernel,
  workaround 120 ms/action).
- **Bước kế tiếp (máy yên, đóng băng code)**: `./bin/vifast check` → `T2` (118 bước) →
  `nightly --core` → `nightly --soak` → chốt sổ `STATE/QUEUE/JOURNAL`. Hạn phiên: **01:00 UTC
  2026-12-19** (10:00 JST).
- **Bằng chứng neo**: T2 `gate --fast` PASS 113/113 `@1fb96a5f` (wall 1367228 ms,
  `build-inputs=2f2cdc30a2a45984`, `dirty=0`); nightly core 3/3 `@82eda38a`; soak 7/7 `@03b4b7f6`;
  `check` PASS 168305 ms `@4c8f250d`. Lượt T2-lại `@dc5a6caf` FAIL 3 bước QEMU là `T-INFRA` race
  ảnh `kernel/target` (không dùng làm bằng chứng); RTC harness flaky dưới tải.

## Điểm vào & lệnh hay dùng

- `./bin/vifast ui os --disk os.img --build` (Web Desktop đĩa bền) · `./bin/vifast ui desktop --disk os.img`
- `./bin/vifast ui live --all --seconds 10` · `bash test/boot/desktop-sync.sh` ·
  `bash test/boot/guest-ws-direct.sh` · `bash test/boot/term-resize.sh`
- Kế hoạch gần nhất: `agent/JOURNAL/u5-ke-hoach-20261218.md`,
  `agent/JOURNAL/ke-hoach-u4-20261218.md`; kiến trúc gateway:
  `agent/JOURNAL/kien-truc-headless-ui-gateway.md`; quy trình phát triển:
  `agent/JOURNAL/quy-trinh-phat-trien.md`.

## Giới hạn & nợ đã biết

- **Files** (desktop): chỉ tệp thường gốc `/`, tên ≤ 23 B, Preview ≤ 256 B; chưa create/rename ở panel
  Files; ẩn + chặn `/audit.log`; audit hash-chain **không** phát hiện cắt đuôi khi không có head ngoài.
- **Desktop**: Processes rỗng; tablet chỉ QEMU `virt`/`product-desktop`; chưa chuột phải/cuộn/kéo;
  Editor chỉ append + backspace, tệp > 512 B từ chối mở, Local save không audit; không kill con
  foreground (`KT-841a`); legacy `OP_*` bump ở `fs_qemu` (`KT-843`).
- **Mạng/WS**: `KT-844b` 1 listener/netsrv + thiếu RTO + `build.rs` chưa watch `generated_socket.rs`;
  `KT-846b` kết nối 4 không accept, reply net dùng chung với shell, handshake ≤ 1 s/slot, không TLS;
  `KT-845` busy-poll ~350 poll/s + QEMU idle ~100% (cần ABI/kernel timeout).
- **Web**: panel Files semantic qua `hub --desktop-relay` trống; relay đồng bộ terminal; hosted Web
  UI không còn option Local (`D2-380`).
- **Cổng**: race ảnh `kernel/target` giữa làn T2 (T-INFRA); RTC harness flaky; marker `native sel`
  có thể dính cuối dòng shell; T0 đỏ ở `vifast-programs` do lỗi host-test `no_std` có sẵn (không
  phải cổng); K6 còn `N1`/`N3` MỘT PHẦN (`agent/BLOCKED.md`).
- **Lịch sử & bài học** chắt từ kế hoạch/nhật ký cũ: `docs/hien-trang/08-lich-su-u1-u3.md`; toàn văn
  cũ ở tag `docs-archive-2026-12-18`.

## 10 việc gần nhất đã chốt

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
- `KT-840` — chuột `virtio-tablet` + renderer 0-heap (`DM-15`).
