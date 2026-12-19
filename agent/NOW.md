# NOW — điểm vào nhanh cho phiên AI Agent

> Tệp tầng 1 (đọc cùng `AGENTS.md` và `agent/STATE.md`). Chi tiết trạng thái/bằng chứng ở
> `agent/STATE.md`; lộ trình ở `docs/ROADMAP.md`; nhu cầu kernel ở `agent/DEMAND.md`.
> Bản đầy đủ trước đợt dọn 2026-12-18 lưu ở tag **`docs-archive-2026-12-18`**
> (`git show docs-archive-2026-12-18:agent/NOW.md`).

## Trạng thái (2026-12-19)

- **M0 ĐẠT (`D2-393`)** — v0.1.3: `KT-855` (baseline, ảnh `product-desktop`, Local native), `KT-877`
  (ADR kiến trúc/input), `KT-864` (threat model, 46 ca), `KT-869` (app bridge user-space), `KT-878`
  (spike ViFastKey: stock không lắp → hướng A), `KT-860` (Web renderer generic), `KT-856`
  (`RecvTimeout`) DONE; `D2-392` duyệt ADR/baseline/threat model.
- **Kế hoạch v0.1.3** (`D2-395`, `agent/JOURNAL/v0.1-ke-hoach-20261219.md`): **41 task** v0.1
  (`KT-855..KT-892`, gồm `865b/866b/880b` + `KT-891`/`KT-892` mới): **24 DONE, 0 READY, 1 REVIEW
  (`KT-892`), 16 BLOCKED**; toàn sổ **134 hàng — 116 DONE, 0 READY, 1 REVIEW, 17 BLOCKED**.
  Sau `KT-887` **NO-GO `DM-21`**, `D2-395` chọn **`A2→A1`** (gỡ 13 bản sao khỏi stack boot; A1 dự phòng
  nâng stack 64→128 KiB), giữ cap 160 profile-gated cho sau: **`KT-891` DONE (brief A2/A1) → `KT-892`
  READY (A2) → `KT-888` BLOCKED (`DM-21`)**. `KT-863` READY (tự chứng minh 0 byte
  delta; `KT-889` vendor/pin sau `KT-888`; `KT-890` worktree riêng; `KT-890`/`KT-891` không thêm T2,
  `KT-892`/`KT-888` chạy lại T2 118 + core (không thêm bước T2). Chặn `KT-865/866b/870/883/886` theo
  `KT-888`; `KT-867` TLS ngoài ELF; `.rodata`
  89 B — đóng băng `termsrv`. KPI mới: biên stack boot ≥25%.
- **M1 ĐẠT — T2 + core + soak xanh**: 8 task đã merge code: `KT-858` (idle), `KT-866`
  (policy/audit), `KT-871` (SDK Elm), `KT-879` (input protocol), `KT-881` (checker kiến trúc),
  `KT-882` (RNG), `KT-884` (Processes thật), `KT-885` (engine ViFastKey harness) ⇒ sổ ghi **REVIEW**.
  Trình tự: soát `KT-884` → `check` 59 → **T2 118/118 PASS `@94808892`** → **`nightly --soak` PASS 7/7
  `@ad1de18e`** → **`nightly --core` PASS 3/3 `@38b54684`** (L1 791 s; Miri 762 s; mutants 2849 s; cùng
  `inputs=1da7be5802df77dc`) ⇒ 8 task **DONE**, `KT-861` READY, **M1 ĐẠT**. T2 `attempt4` còn log transient `spawn`
  caps 203 vs 202; `spawn.sh` độc lập 93/93, T2 pass2 118/118.
- **Nút thắt mới — trần trang**: `termsrv_desktop.elf` = 88 PT_LOAD + 7 stack + 1 IPC = **96/96
  trang** (0 dư); RNG bản đầy đủ 97/96, Processes bản tên state 98/96 ⇒ đã làm mỏng/ICF/mã state.
  **`KT-887` DONE — NO-GO `DM-21` nguyên trạng**: CNode 27/64, object/mapping/ELF/gate không chặn;
  blocker là **stack boot 64 KiB** (đường sâu 55.696/65.536 B; +13×768 = 9.984 B > 9.840 B dư).
  `KT-888` không chạy nguyên trạng; **`D2-395` chọn `A2→A1`**: A2 gỡ 13 bản sao by-value
  `InitPages`/`LoadedInit`/`Task` + `Detached` khỏi stack boot (stack 64 KiB), A1 nâng stack 64→128 KiB
  dự phòng; B/C/D/E không phải hướng chính. `KT-891` DONE (A2 khả thi; A1 phá envelope) → `KT-892` READY (A2)
  → `KT-888` BLOCKED (`DM-21`); TLS (`KT-867`) ngoài ELF; `KT-890` worktree riêng.
- **Đã xong trước M0**: U1–U5.3 DONE (chi tiết `STATE.md`); T2 118/118 + nightly core 3/3 + soak
  7/7 trên `f8198e48` (mã `35881251`).
- **Chờ/khóa**: `KT-892` REVIEW (code merged; **T2 118/118 PASS @d60e0e3c**, chờ nightly core); `KT-863`/`KT-887`/`KT-891`/`KT-861`/`KT-890` DONE;
  `KT-888` BLOCKED chờ `KT-892`;
  `KT-865`/`KT-866b`/`KT-883`/`KT-886`/`KT-870` chờ `KT-888` (kèm phụ thuộc cũ); `KT-880` chờ
  `KT-889`; `KT-872` chờ `KT-870/871/883/886`; `KT-873` chờ `KT-872/880/884`; `KT-732` BLOCKED;
  `KT-848` chờ K5′; `DM-17` đóng; `DM-18`/`DM-19`/`DM-20`/`DM-21b` mở (đã duyệt hướng); `DM-21` NO-GO
  nguyên trạng (`KT-887`), chỉ xét lại sau `KT-892`; `DM-08` chờ A0; K6 còn `N1`/`N3` MỘT PHẦN.
- **Bước kế tiếp**: M1 đã đóng; `KT-892` (A2) code merged `3085c2b1`, **T2 118/118 PASS @d60e0e3c**, chờ **nightly --core**;
  `KT-890`/`KT-861`/`KT-863` DONE (T2 sau xác nhận); `KT-892` DONE mới `KT-888` (cap 160); sau đó `KT-886`+`KT-865`→`KT-865b`,
  `KT-866b`, `KT-867` (M2); `KT-889`→`KT-880`→`KT-880b`, `KT-883`, `KT-870`→`KT-872` (M3).
- **Bằng chứng neo**: **T2 118/118 PASS** `@94808892` (`kt862-t2-pass2-20261219.md`; product-all 80/80,
  product-smp 56/56 refuse=0, product-general 34/34, RTC 19/19, net-listen 15/15, guest-ws 12/12,
  spawn 93/93, ktest-proc 10/10). Idle sau procsrv 4.00 % median (`kt858-idle-after-procsrv-20261219.log`).
  T2 `attempt4` đỏ transient `spawn` caps (log giữ); T2 pass2 xanh. **`nightly --soak` PASS 7/7
  `@ad1de18e`** (`kt862-soak-20261219.md`, inputs `1da7be5802df77dc`, dirty=0; 18:11–18:38 JST);
  **`nightly --core` PASS 3/3 `@38b54684`** (L1 791 s; Miri 762 s; mutants 2849 s; dirty=0) — **M1 ĐẠT**;
  neo nightly/soak cũ ở `f8198e48` vẫn ghi trong `STATE.md`.
  **KT-887** DONE: `agent/JOURNAL/kt887-tran-trang-20261219.md` — NO-GO `DM-21` nguyên trạng (stack boot
  64 KiB tràn); `D2-395` chọn A2; `KT-891` DONE (A2) → `KT-892` REVIEW (code merged) → `KT-888` BLOCKED.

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
- **Desktop**: Processes đã có code (`KT-884` REVIEW, T2+soak xanh, chờ nightly core; nợ tên state → `KT-873`); **native
  renderer cứng 3 panel** (`KT-883`, chờ `KT-888`); tablet chỉ QEMU `virt`/`product-desktop`; chưa
  chuột phải/cuộn/kéo; Editor chỉ append + backspace, tệp > 512 B từ chối mở, Local save không audit;
  không kill con foreground (`KT-841a`); legacy `OP_*` bump ở `fs_qemu` (`KT-843`).
- **Mạng/WS**: netsrv tối đa **2 listener**, accept queue 2, RTO mới có SYN+ACK/FIN (`KT-868` DONE,
  T2 xanh), **thiếu TX-data RTO/linger**;
  4th WS conn nhận HTTP 503 (0 heap thêm; race accept/503 đã đóng `KT-853`); reply net dùng chung
  với shell, handshake ≤ 1 s/slot, không TLS; idle đã đo **94.94/94.54/95.46% → 4.10/4.31/4.09%**,
  poll **340→7.10/s** (`KT-858` REVIEW, T2+soak xanh, chờ nightly core); nợ `aarch64`/`x86_64` và Mission `product-all`
  chưa `wfi` (`DM-18`).
- **Kernel**: `DM-17` **đóng** (`KT-850`); workaround `D2-381` đã gỡ (term-resize unpaced); build
  script kernel không còn rerun mỗi lượt (`KT-854`). Nợ: `proc_rt.rs` 1474/1500 dòng; entry REG cũ
  nếu TCB ObjId tái dùng trước `register`; `parked` 1 stop/TCB (chỉ ghi đè Yield/Preempt khi đã
  Ready/Running).
- **Tin cậy**: RNG đã có code fail-closed (`KT-882` REVIEW, T2+soak xanh, chờ nightly core; 96/96 trang)
  — chưa merge token auth trước khi core xác nhận + `KT-888`; policy/audit đã có code (`KT-866`
  REVIEW, T2+soak xanh, chờ core); chưa
  token/pairing (`KT-865`), chưa head/verifier (`KT-866b`); actor còn lấy từ query role (`KT-865b`);
  `spawn` con dùng chung root CNode (`KT-886`/DM-20, chờ `KT-888`).
- **ViFastKey**: spike `KT-878` — stock +≈47 trang, heap ≥112 KiB, **không lắp**; hướng A `KT-885`
  đạt **trong harness** (+9,4 trang, heap 0 B, 10.404/10.404; commit `71e1a68` cục bộ); chưa vendor/pin
  (`KT-889`, sau `KT-888`), chưa nối UI, chưa thêm dependency sản phẩm.
- **Web**: renderer đã generic theo Role/action (`KT-860` DONE); checker `KT-881` (code merge, REVIEW);
  panel Files semantic qua `hub --desktop-relay` trống; host relay/console-parse còn; relay đồng bộ
  terminal; hosted Web UI không còn option Local (`D2-380`).
- **Bộ nhớ/trang**: heap desktop free-list 64 KiB (`KT-862` DONE); `KT-863` **DONE** (leak-slope 0 B, headroom 51.744 B; 0-byte delta); `KT-890` DONE (termsrv module split, 96/96, ELF size/ABI same; sha đổi do thứ tự module/line)
  (0-byte delta); **`termsrv_desktop` 96/96 trang, 0 dư, `.rodata` 89 B** — `KT-887` DONE: `DM-21`
  nguyên trạng **NO-GO** do stack boot 64 KiB; `D2-395` chọn **A2→A1**: `KT-891` → `KT-892`
  (`DM-21b`) → `KT-888` (cap 160), `KT-888` BLOCKED chờ `KT-892`; chưa dynamic PageSource/broker/quota,
  chưa đo leak-slope guest; CNode 64 ô/`RAM_UNTYPED` dùng chung.
- **Cổng**: race ảnh `kernel/target` giữa làn T2 (T-INFRA); RTC harness flaky; marker `native sel`
  có thể dính cuối dòng shell; T0 đỏ ở `vifast-programs` do lỗi host-test `no_std` có sẵn (không
  phải cổng); K6 còn `N1`/`N3` MỘT PHẦN (`agent/BLOCKED.md`).
- **Lịch sử & bài học** chắt từ kế hoạch/nhật ký cũ: `docs/hien-trang/08-lich-su-u1-u3.md`; toàn văn
  cũ ở tag `docs-archive-2026-12-18`.

## Việc gần nhất đã chốt

- T2 **118/118 PASS `@94808892`** — T2 Đợt 0 (soát `KT-884`, check 59, T2); log
  `kt862-t2-pass2-20261219.md`; `ktest-proc` 10/10, desktop-sync 16/16, idle 4.00 %; lượt `attempt4`
  log transient `spawn` caps (203 vs 202). **`nightly --soak` PASS 7/7 `@ad1de18e`**; **nightly --core
  đang chạy** (L1-full PASS 791 s; Miri PASS 762 s; mutants đang chạy) trên cây sạch `HEAD=38b54684 dirty=0`.
- **KT-887 DONE** — NO-GO `DM-21` nguyên trạng: stack boot 64 KiB là blocker; báo cáo
  `agent/JOURNAL/kt887-tran-trang-20261219.md`; `KT-888` BLOCKED chờ `KT-892` (`DM-21b`).
- **Đợt merge 8 task (T2+soak xanh, chờ nightly core)**: `KT-858` idle (~95→4%, poll 340→7.1/s), `KT-866` policy/audit
  fail-closed, `KT-871` SDK Elm (17/17), `KT-879` input protocol (host 6/6 + 11/11), `KT-881` checker
  kiến trúc (check 59, selftest 22/22), `KT-882` RNG (desktop-rng 18/18, 96/96 trang), `KT-884`
  Processes thật (host 31, QEMU 15/15, 96/96), `KT-885` ViFastKey hướng A (+9,4 trang, heap 0 B,
  10.404/10.404) — sổ ghi REVIEW, chờ nightly core.
- **`D2-395` / v0.1.3**: sau NO-GO `DM-21` vì stack boot 64 KiB; chọn **`A2→A1`** (gỡ 13 bản sao khỏi
  stack boot / dự phòng nâng stack 64→128 KiB); `KT-891` (brief A2/A1) → `KT-892` (`DM-21b`) → `KT-888`
  (cap 160); giữ `KT-889`/`KT-890`; `KT-863` tạm BLOCKED chờ 0-byte delta; đóng băng termsrv; KPI biên
  stack ≥25%.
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
