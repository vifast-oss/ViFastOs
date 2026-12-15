# NOW — điểm vào nhanh cho phiên AI Agent

> Tệp tầng 1 (đọc cùng `AGENTS.md` và `agent/STATE.md`). Chi tiết dài xem `docs/ROADMAP.md` và `agent/DEMAND.md`.

## Trọng tâm hiện tại

- **Tái cấu trúc `D2-372` (2026-12-15, `KT-787..KT-793`)**:
   - **Bỏ `docs/v1/` + `docs/v2/`** (chưa phát hành ⇒ không giữ hai thế hệ tài liệu); chắt vào
     `docs/hien-trang/07-lich-su-v1-v2.md`. Bỏ các tệp `docs/guides/k6-*.md` cũ; giữ nhóm tệp vận hành
     + hai toml ABI + `k1b-tcb-transition.md` (test Rust đọc). **`spec/v1-parity.toml` giữ** (danh sách
     lệnh shell là tiêu chí K6 đang chạy).
   - **Cổng**: nút cổ chai là **các lượt clippy bare-metal**, chiếm phần lớn `check`. Đã tối ưu: bước
     clippy kernel có target dir riêng + làn nền A, rồi chia **ba nhóm song song** cho vòng kbin
     (`KT-798`) ⇒ `check` nhanh hơn khoảng bốn phần mười, T2 #85 `914.2 s` (số đo ở
     `agent/JOURNAL/g1-cong.log`; kế hoạch/đo ở `agent/JOURNAL/ke-hoach-toi-uu-cong.md`).
   - **Thêm độ phủ thật**: `vifast-rt` lần đầu vào cổng; `--cfg rt_alloc` cho `u1b-std`/`urt`; ba chỗ
     **fail-open python3** → fail-closed; `t0 --selftest` từ FAIL lên PASS.
   - Nightly #18 (`@8cb690d3`, `inputs=fac03fc3d3831d53`) PASS 3/3, cây sạch.

0. **Quy trình mượt hơn (`KT-740..KT-742`, `agent/JOURNAL/quy-trinh-phat-trien.md`)**:
   - Đo được: T2 #47 wall **1715347 ms** nhưng làn `sau6` gánh **1192 s**/1888 s thời gian bước ⇒ cổng chậm vì
     **mất cân làn**, không vì thiếu CPU. Sau khi chia làn theo **tài nguyên** (không chia đều): T2 #49 wall
     **1134172 ms**, xanh, 0 flake.
   - `product-smp` (nhạy tải) về làn `sau` độc quyền; `./bin/vifast scope` in `closure-diff` để biết có được
     **tái dùng** bằng chứng `nightly` cũ (§6.3) thay vì chạy lại ~2 h; phiếu `DM-08`/`DM-09` cho phần
     còn lại (định danh 2 hash, gốc kernel `tlb timeouts`).
   - **Lặp một bước (`KT-744`/`DM-10`, đã cài)**: `./bin/vifast gate --fast --no-cache --only 41` chạy đúng
     bước đã nêu, in `PARTIAL` (không bao giờ `PASS`, không phải bằng chứng) — sửa bước nào biết ngay bước đó,
     không chờ trọn 103 bước. Chi tiết §7c trong `agent/JOURNAL/quy-trinh-phat-trien.md`.

1. **G1 ĐẠT (`KT-739..KT-739i`) — tầng trên, 0 dòng kernel/spec**:
   - `tools/vifast-uigw bridge`/`hub`: tách text console vs khung COBS, nuôi `Gateway`, `--ps-cmd` dựng
     `Snapshot` từ bảng `ps` **thật**; terminal **hai chiều**; `--ps-every-ms`; `agent --follow`.
   - Shell U-mode phát **khung `Snapshot`** dạng **hex text** (`# shell: ps-frame … hex=…`) ngay trên
     console — dữ liệu có cấu trúc từ ảnh thật, **không** mở tiến trình mới (`DM-02` chưa cần).
   - Bằng chứng thật: `bridge --serial file:<log QEMU> --frames 1` → `frames_ok=1 events=1`;
     `tools/uigw-demo.sh --from-log <log>` dựng cây có `Processes` `pid=45/47/49 state=Ready`.
   - **G2-hosted**: cửa sổ `Files (guest)` từ `ls` thật (`hub --ls-every-ms`, entry đứng trước dòng tổng kết);
     log QEMU thật cho `f hello.elf`, `f u1a.elf`.
   - **G4-hosted**: `GET /audit` (JSONL) + `hub --audit-log` ghi nối ra tệp; `GET /health` chẩn đoán sống
     (một dòng JSON: `seq`/`nodes`/`audit`/`dedupe_keys`/`clients`, không cần WS); demo in bản ghi thật
     `{"actor":"agent:1",…,"outcome":"allowed"}`.
   - **G3-hosted**: 2 tab thấy cùng cập nhật; nối lại `last_seq` ⇒ delta liền mạch, rơi khỏi `MAX_EVENT_LOG`
     ⇒ tự Snapshot (`KT-739l`).
   - **Web**: bảng *Cây ngữ nghĩa* (mọi cửa sổ, kể cả do guest đẩy lên) + *Kiểm toán* poll `/audit` (`KT-739m`).
   - **Chạy sống một lệnh**: `bash tools/uigw-live.sh --build` — QEMU thật + `hub` + `agent --tree`, in
     `# live: OK — shell thật trả về danh sách tiến trình…` (`KT-739n`); thêm `--two-tabs` để kiểm G3
     (hai tab cùng thấy lệnh vừa gõ trên guest + `GET /audit` ghi `allowed`); `--fs` để guest mount đĩa
     thật và `ls` trả `f hello.elf` ⇒ cửa sổ `Files (guest)`; mục tệp có `open`/`delete` ⇒ `cat`/`rm`
     trên shell thật (đã chứng minh `rm path=/hello.elf ok`, sau đó `ls n=0`).
   - **G4 sống**: `--g4` ⇒ agent gửi dồn bị chặn `# spam: sent=35 ok=30 rejected=5 first_reason=RateLimited`
     và audit ghi `rejected`.
   - **G3 sống**: `--g3` ⇒ tab mất mạng nối lại bằng `last_seq` nhận **delta** (`nodes=5 snapshot=0
     text_ok=1`), không nhận Snapshot.
   - **Toàn bộ bằng chứng một lần boot**: `./bin/vifast ui live --all --seconds 10` (transcript mẫu
     `agent/JOURNAL/g1-live-all.log`) — fs, hai tab, resume delta, phá huỷ, scope, overflow, hạn mức, render.
   - **G3 Snapshot**: `--g3b` ⇒ tab vắng 300 sự kiện (log 256) ⇒ nối lại nhận **Snapshot**
     (`snapshot_seen=1 overflow=300 text_ok=1`), không phải delta.
   - **G4 scope**: `--g4c` ⇒ `remote lease=rejected:Forbidden outcome=no-lease`, `local lease=ok outcome=ok`
     (đã xoá `notes.txt`); hai probe trả lease ngay nên chạy chuỗi `--g4b --g4c` được.
   - **G4 phá huỷ**: `--g4b` ⇒ agent xin vé (`ticket=1 reason=needs-confirmation`), `local` duyệt ⇒
     `README.txt` bị xoá, audit `confirmed=1`.
   - **Một lệnh**: `./bin/vifast ui` (demo host) · `./bin/vifast ui live [--fs --render F]` (QEMU thật) ·
     `./bin/vifast ui build`; web có panel `Tiến trình trên guest` + `Tệp trên guest` (nút Mở/Xoá chạy thật).
   - **G5 lát đầu**: `vifast-uigw render --out ui.svg` + `tools/uigw-live.sh --render /tmp/g5-ui.svg`
     — cùng cây Semantic UI nhưng vẽ SVG (3 cột Terminal/Files/Processes), không cần browser.
   - **G5 raster**: `... --render /tmp/g5-ui.png` vẽ **PNG** bằng font 16×16 (`glyph16`)
     (tự đóng gói PNG, không crate ảnh; 10/10 test render); `--from-log <log>` phát lại log KHÔNG cần
     QEMU, `--scale 2` cho ảnh 1920×1280.
   - Bài học T2 #50 (byte `0x00` làm `grep` coi log là binary): `agent/JOURNAL/t2-50-binary-console-bai-hoc.md`.

2. **Dọn tài liệu 4 tầng ngữ cảnh (`KT-733..KT-735`)**:
   - Đã tạo tag lưu trữ **`docs-archive-2026-12`** trên `5accaa45`, xoá 1.477 tệp lịch sử/log dư, giữ đủ tập ghim cổng (`verify-numbers`, `k6-evidence`, `nightly-evidence`, `scope-table`, `parity-baseline`, `build-identity`, `check_report`).
   - Thay bộ `docs/` v1 lỗi thời bằng [`docs/README.md`](../docs/README.md), [`docs/ROADMAP.md`](../docs/ROADMAP.md) và `docs/hien-trang/00..06`.
   - Thêm checker `tools/check-doc-links.py` (chặn link gãy + giữ ngân sách dòng Tầng 1) nối vào `vifast check`.
2. **Headless UI Gateway — pha G0 chạy thật trên host (`KT-736..KT-738`)**:
   - `lib/vifast-ui-proto` (`no_std + alloc`, `forbid(unsafe_code)`, 0 dep): schema Semantic UI v1, codec LEB128, khung COBS, vector vàng `golden/v1.txt`.
   - `lib/vifast-gateway-core` (`no_std + alloc`, `forbid(unsafe_code)`, 0 dep): State Store, Event Log có `seq`, snapshot/delta reconnect, Writer Lease + timeout, idempotency `action_id`, optimistic `expected_version`, Policy + Confirmation + Audit, sim đa client tất định.
   - `tools/vifast-uigw` (thuần `std`, `forbid(unsafe_code)`, 0 dep): server HTTP + WebSocket RFC 6455, app terminal + file manager mẫu, Web UI DOM thuần, Agent CLI.

## Bước kế tiếp (đêm 2026-12-15 → 10:00 JST 16/12)

- **Renderer trong guest — ĐÃ ĐẠT mức QEMU** (`KT-754`/`KT-757`/`KT-760`): cây Semantic UI vẽ trong
  guest bằng font 16×16, **tiếng Việt đủ dấu** đọc được trên ảnh chụp thật. Khối **CJK tắt trong ảnh guest**
  vì trần `MAX_INIT_PAGES` = 32 trang (`gpu_qemu.elf` sau LTO còn khoảng hai mươi trang trên ngân sách
  ba mươi hai — `agent/reports/BRIEFING-Agent0-G1G5.md` §3c); muốn CJK trong guest ⇒ cần DM xin ngân sách
  trang hoặc nạp font từ đĩa (`DM-02`/`DM-04`). Host PNG vẫn vẽ đủ CJK.
- **HEAD đã chốt bằng chứng (cập nhật 2026-12-15 15:45 JST)**: **T2 #89 PASS 103/103 `@47e64d1f`**
  (wall 918138 ms, `build-inputs=ae6aae5f8b590458`, `kernel-inputs=aa3c2dae5412fa8f`) + **nightly #20 PASS 3/3 `@47e64d1f`**
  (L1 563 s, Miri 779 s, đột biến 2928 s; `inputs=ae6aae5f8b590458`, `dirty=0`) + **soak 7/7 `@8be1286b`**
  (riscv64 1000/1000, aarch64 1000/1000, x86_64 600/600, x86_64-max 600/600 + 3 ảnh sản phẩm) — **`G4` K6 ĐẠT** trên kernel mới.
- **Nợ 1–3 đã đóng (`KT-800..KT-803`)**: áp 2 patch sẵn (`check-test-teeth`, `selftest.sh` `# SKIP`);
  `run-x86_64.sh` cộng `SELFTEST_CASES` đếm thật (`# 53/53 kiểm sạch`, bỏ hằng `39`); `check_log` khai
  `local n` (phạm vi động đè số ca ⇒ hết `ok 1` trùng, dãy `9..53`); fmt kernel gộp `assert_eq!`.
- **Nợ #5 + #6 đã đóng (2026-12-15)**: `KT-810` dời logic + 5 test IOMMU sang `vifast-plat-riscv64-logic`
  (chạy trong `step_l0_kernel`, 5 ca xanh; `iommu.rs` 1494→1317 dòng); `KT-811` bước check **110** `UEFI host tests`
  66 ca (`boot/uefi-aarch64` 27 + `boot/uefi-x86_64` 24+15, `CHECK_STEPS_EXPECTED` 59). **K6R-05** đã đóng qua `KT-697` (`D2-348`).
- **Gateway host đã vá**: policy chặn lệnh ghép phá huỷ (`KT-807`); web Files đúng cây / tự nối lại `Attach{last_seq}` /
  `run` bỏ `expected_version` / hàng đợi xác nhận / a11y + harness node `app.js` (`KT-808`); WS hết nuốt frame đầu /
  hub prompt-gate trần 1,5 s / `/audit?since` (`KT-813`); renderer underflow + wrap biên (`KT-809`).
- **`KT-740` (G2)**: `KT-814` xong **M1** — crate `user/termsrv` lõi theo `term.vidl` (put/get, hàng đợi tách biệt,
  fail-closed, 8 ca host). **M2/M3** (kernel rig `product-term` + shell làm client `term.vidl`) là việc kế tiếp — khảo sát ghi:
  *không* dùng `spawn` hiện tại (1 con/boot, stack 1 trang, cần cspace riêng), *không* thêm tiến trình thứ 7 vào `product-all`
  khi chưa mở `DM-02`; đổi chủ ring UART phải có DM + T2.
- **Việc nặng kế tiếp**: chỉ chạy lại khi HEAD đổi bao đóng kernel — kiểm `./bin/vifast scope --since 47e64d1f`.
- **`DM-08`** (định danh 2 hash) chờ duyệt; **`DM-09`/`DM-10`/`DM-12` đã đóng**; **`DM-11`** còn lát `fssrv`
  chờ trigger; **`DM-02`/`DM-04`** mở khi có test đỏ từ tầng trên.

## 8 việc gần nhất đã chốt

- `KT-817` — bằng chứng **soak 7/7 `@8be1286b`** trên kernel mới (riscv64 1000/1000, aarch64 1000/1000, x86_64 600/600, x86_64-max 600/600) ⇒ `G4` ĐẠT.
- `KT-816` — bằng chứng **nightly #20 PASS 3/3 `@47e64d1f`** (L1 563 s, Miri 779 s, đột biến 2928 s).
- `KT-814` — **M1 termsrv**: crate `user/termsrv` lõi `term.vidl` + 8 test host, nối `step_user_workspace`.
- `KT-813` — gateway host: WS hết nuốt frame đầu, hub prompt-gate trần 1,5 s, `/audit?since` + poll delta, test `parse_actor`.
- `KT-811` — nợ #6: bước check 110 `UEFI host tests` (66 ca `boot/uefi-*`), check PASS 167,8 s.
- `KT-810` — nợ #5: dời logic + 5 test IOMMU sang `vifast-plat-riscv64-logic` (chạy trong `step_l0_kernel`).
- `KT-808` — web gateway: Files đúng cây, tự nối lại, `run` bỏ `expected_version`, hàng đợi xác nhận + a11y, harness node `app.js`.
- `KT-807` — G4: policy chặn lệnh ghép phá huỷ (verb bất kỳ + ký tự điều khiển shell) + dọn rò map `guest_files`.

## Mục đang tạm dừng / nợ mở

- `KT-732` (Q-11A hotplug PCIe): **BLOCKED/tạm dừng** — không đẩy tiếp khi chưa có Demand Ticket.
- K6 còn **2 mã `MỘT PHẦN`**: `N1` (phần cứng x86 K5′), `N3` (vế ảnh v1) — `G4` đã ĐẠT 2026-12-15. Xem [`BLOCKED.md`](BLOCKED.md).
- Nợ test ngoài workspace: **đã đóng hết** — #4 (`KT-790`/`KT-804`: 2 ca `#[cfg(rt_alloc)]` của `dma.rs` chạy trong `vifast-urt --lib`, 60 ca; 2 ca `page.rs` trong `vifast-u1b-std`, 67 ca), #5 `KT-810`, #6 `KT-811`.
