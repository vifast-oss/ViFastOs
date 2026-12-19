# NOW — điểm vào nhanh cho phiên AI Agent

> Tệp tầng 1 (đọc cùng `AGENTS.md` và `agent/STATE.md`). Chi tiết trạng thái/bằng chứng ở
> `agent/STATE.md`; lộ trình ở `docs/ROADMAP.md`; nhu cầu kernel ở `agent/DEMAND.md`.
> Bản đầy đủ trước đợt dọn 2026-12-18 lưu ở tag **`docs-archive-2026-12-18`**
> (`git show docs-archive-2026-12-18:agent/NOW.md`).

## Trạng thái (2026-12-19)

- **M0 ĐẠT (`D2-393`)** — v0.1.1: `KT-855` (baseline, ảnh `product-desktop`, Local native), `KT-877`
  (ADR kiến trúc/input), `KT-864` (threat model, 46 ca), `KT-869` (app bridge user-space), `KT-878`
  (spike ViFastKey: stock không lắp → hướng A), `KT-860` (Web renderer generic), `KT-856`
  (`RecvTimeout`) DONE; `D2-392` duyệt ADR/baseline/threat model.
- **Kế hoạch v0.1.1** (`agent/JOURNAL/v0.1-ke-hoach-20261219.md`): **35 task** v0.1 (`KT-855..KT-886`,
  gồm `865b/866b/880b`): 11 DONE, 11 READY, 13 BLOCKED, 0 REVIEW. Mới `KT-882` RNG (DM-19), `KT-883`
  native renderer generic, `KT-884` Processes thật, `KT-885` engine ViFastKey no_std gọn, `KT-886`
  rig app CNode riêng (DM-20); tách `KT-865b` (WS auth transport), `KT-866b` (head/verifier),
  `KT-880b` (IME native TextField + Web boundary); kernel v0.1: DM-18 + DM-19 + DM-20; KPI §6.2 đo
  lại máy rảnh; bản đồ harness §6.4.
- **Đã xong trước M0**: U1–U5.3 DONE (chi tiết `STATE.md`); T2 118/118 + nightly core 3/3 + soak
  7/7 trên `f8198e48` (mã `35881251`).
- **Chờ/khóa**: `KT-865` chờ `KT-882` (RNG); `KT-866b` chờ `KT-866`+`KT-882`; `KT-870` chờ `KT-863`;
  `KT-872` chờ `KT-870/871/883/886`; `KT-873` chờ `KT-872/880/884`; `KT-732` BLOCKED; `KT-848` chờ
  K5′; `DM-17` đóng; `DM-18`/`DM-19`/`DM-20` mở (đã duyệt hướng); `DM-08` chờ A0; K6 còn `N1`/`N3`
  MỘT PHẦN.
- **Bước kế tiếp**: T2 đã đóng `KT-857`/`KT-859`/`KT-862`/`KT-868`; mở `KT-858` (DM-18c), `KT-863`
  (allocator app/leak-slope), `KT-881` (cổng kiến trúc). Song song: `KT-882` (RNG)→`KT-865`;
  `KT-866`; `KT-871`; `KT-879`; `KT-885`; `KT-883`; `KT-884`; `KT-886`. 11 task READY: `KT-858`,
  `KT-863`, `KT-866`, `KT-871`, `KT-879`, `KT-881`, `KT-882`, `KT-883`, `KT-884`, `KT-885`, `KT-886`.
- **Bằng chứng neo**: mã `fd8d4014` — **T2 118/118 PASS** (`kt862-t2-pass-20261219.md`; product-all
  80/80, product-smp 56/56 timeouts=0, product-general 34/34, RTC 19/19, net-listen 15/15, guest-ws
  12/12). T2 lượt 2 đỏ `check-wake-paths` đã sửa ở `fd8d4014`; lượt 1 là T-INFRA do phiên khác.
  Nightly **chưa chạy lại** cho mã này; neo nightly/soak cũ ở `f8198e48` vẫn ghi trong `STATE.md`.

## Điểm vào & lệnh hay dùng

- `./bin/vifast ui os --disk os.img --build` (Web Desktop đĩa bền) · `./bin/vifast ui desktop --disk os.img`
- `./bin/vifast ui live --all --seconds 10` · `bash test/boot/desktop-sync.sh` ·
  `bash test/boot/guest-ws-direct.sh` · `bash test/boot/term-resize.sh` (unpaced) ·
  `bash test/boot/dm17-preempt.sh` (alias) · `bash test/boot/net-listen.sh` · `bash test/boot/editor.sh`
- `./bin/vifast nightly --core` · `./bin/vifast nightly --soak` · `./bin/vifast check` ·
  `./bin/vifast gate --fast`
- Kế hoạch gần nhất: **`agent/JOURNAL/v0.1-ke-hoach-20261219.md`**, `agent/JOURNAL/dm18-ke-hoach-20261219.md`,
  `agent/JOURNAL/u5.3-chot-so-20261219.md`, `agent/JOURNAL/u5.2-ke-hoach-20261218.md`,
  `agent/JOURNAL/u5-ke-hoach-20261218.md`; nhật ký mới
  `kt860-web-generic-20261219.md`, `kt862-allocator-freelist-20261219.md`,
  `kt862-t2-flake-20261219.log`; cũ
  `kt850-dm17-preemption-20261218.md`, `kt851-netsrv-multi-20261218.md`,
  `kt852-no-nho-u5-20261218.md`, `kt853-ws503-race-20261219.md`, `kt854-identity-watch-20261219.md`,
  `kt849-t2-hardening-20261218.md`.
- Kiến trúc gateway: `agent/JOURNAL/kien-truc-headless-ui-gateway.md`; quy trình phát triển:
  `agent/JOURNAL/quy-trinh-phat-trien.md`.

## Giới hạn & nợ đã biết

- **Files** (desktop): chỉ tệp thường gốc `/`, tên ≤ 23 B, Preview ≤ 256 B; chưa create/rename ở panel
  Files; ẩn + chặn `/audit.log`; audit hash-chain **không** phát hiện cắt đuôi khi không có head ngoài.
- **Desktop**: Processes rỗng (`KT-884`); **native renderer cứng 3 panel** (`KT-883`); tablet chỉ
  QEMU `virt`/`product-desktop`; chưa chuột phải/cuộn/kéo; Editor chỉ append + backspace, tệp >
  512 B từ chối mở, Local save không audit; không kill con foreground (`KT-841a`); legacy `OP_*`
  bump ở `fs_qemu` (`KT-843`).
- **Mạng/WS**: netsrv tối đa **2 listener**, accept queue 2, RTO mới có SYN+ACK/FIN (`KT-868` DONE,
  T2 xanh), **thiếu TX-data RTO/linger**;
  4th WS conn nhận HTTP 503 (0 heap thêm; race accept/503 đã đóng `KT-853`); reply net dùng chung
  với shell, handshake ≤ 1 s/slot, không TLS; busy-poll ~350 poll/s + QEMU idle ~100% (`DM-18`,
  kế hoạch `dm18-ke-hoach-20261219.md`; `KT-857` DONE, `KT-858` READY).
- **Kernel**: `DM-17` **đóng** (`KT-850`); workaround `D2-381` đã gỡ (term-resize unpaced); build
  script kernel không còn rerun mỗi lượt (`KT-854`). Nợ: `proc_rt.rs` 1474/1500 dòng; entry REG cũ
  nếu TCB ObjId tái dùng trước `register`; `parked` 1 stop/TCB (chỉ ghi đè Yield/Preempt khi đã
  Ready/Running).
- **Tin cậy**: ảnh sản phẩm chưa có RNG (`KT-882`/DM-19) — không merge token auth trước khi xong;
  chưa token/pairing; audit còn fail-soft, thiếu Local save/resize accepted, chưa head/verifier
  (`KT-866`/`KT-866b`); actor còn lấy từ query role (`KT-865b`); `spawn` con dùng chung root CNode
  (`KT-886`/DM-20).
- **ViFastKey**: spike `KT-878` — stock build `no_std` + conformance đạt nhưng +≈47 trang, heap ≥112
  KiB, **không lắp**; hướng A (sửa upstream `no_std` gọn) giao `KT-885`, chưa thêm dependency sản phẩm.
- **Web**: renderer đã generic theo Role/action (`KT-860`); panel Files semantic qua `hub --desktop-relay`
  trống; host relay/console-parse còn; relay đồng bộ terminal; hosted Web UI không còn option Local (`D2-380`).
- **Bộ nhớ**: heap desktop đã dùng free-list 64 KiB (`KT-862` DONE, T2 xanh); vẫn bump cho ảnh khác/use khác;
  chưa có dynamic PageSource/broker/quota, chưa đo leak-slope guest (`KT-863` READY); CNode 64 ô/`RAM_UNTYPED` dùng chung.
- **Cổng**: race ảnh `kernel/target` giữa làn T2 (T-INFRA); RTC harness flaky; marker `native sel`
  có thể dính cuối dòng shell; T0 đỏ ở `vifast-programs` do lỗi host-test `no_std` có sẵn (không
  phải cổng); K6 còn `N1`/`N3` MỘT PHẦN (`agent/BLOCKED.md`).
- **Lịch sử & bài học** chắt từ kế hoạch/nhật ký cũ: `docs/hien-trang/08-lich-su-u1-u3.md`; toàn văn
  cũ ở tag `docs-archive-2026-12-18`.

## 11 việc gần nhất đã chốt

- T2 **118/118 PASS `@fd8d4014`** — đóng `KT-857`/`KT-859`/`KT-862`/`KT-868`; T2 lượt 2 đỏ
  `check-wake-paths` (IPI `Wake` trực tiếp trong arch) đã sửa; log `kt862-t2-pass-20261219.md`.
- `KT-869` — App bridge design **user-space** (`vifast-ui-proto::appbr`), scoped subtree/manifest/
  lifecycle/quota, `Actor::App(u32)` tag 3, IME boundary; 0 code/`spec/`; 13 câu hỏi được trả lời ở
  `D2-393`.
- `KT-878` — spike ViFastKey: `no_std` 3 arch + conformance đạt nhưng stock +≈47 trang, heap ≥112
  KiB → **không lắp**; hướng A (`KT-885`).
- `KT-864` — threat model + ma trận actor/scope/audit + 18 ca AUTH + 28 ca AUD; phát hiện D-01 RNG.
- `KT-877` — ADR kiến trúc nền/input + inventory + ranh giới Web↔Native + danh sách đường demo cấm.
- `KT-855` — baseline v0.1 + ảnh `product-desktop` + Local native + harness `kt855-baseline.sh`.
- `KT-860` — Web renderer semantic generic theo Role/action, bỏ hard-code tên panel; host/JS tests.
- `KT-856` — ABI `RecvTimeout` 16 (không mở 17), spec/generator/golden/fixtures xanh.
- `KT-868` — RTO SYN+ACK/FIN + reset tuple; T2 xanh (net-listen 15/15, guest-ws 12/12); nợ TX-data/linger.
- `KT-862` — free-list thu hồi/tái dùng cho heap desktop 64 KiB; T2 xanh (product-all 80/80, product-smp 56/56); leak-slope chuyển KT-863.
- `KT-854` — identity watch `kernel/vifast-kbin-<arch>` (hết rerun build script mỗi lượt).
