# NOW — điểm vào nhanh cho phiên AI Agent

> Tệp tầng 1 (đọc cùng `AGENTS.md` và `agent/STATE.md`). Chi tiết dài xem `docs/ROADMAP.md` và `agent/DEMAND.md`.

## Trạng thái & kế hoạch tiếp theo (2026-12-18 15:15 UTC)

- **Đã chốt**: U1 DONE; U2 DONE (gồm `KT-742`); U3 DONE (`KT-829..KT-831`); `KT-834` DONE (`8aa24a4a`); `KT-835` DONE (`b75278b7`); `KT-847` DONE (`56b26bc8`); **U4 DONE**: `KT-840` (`c38ee33d`), `KT-835b` (`e4dc7e6b`), `KT-841a` (`2fd03aaa`), `KT-842` (`afbf0315`), `KT-843` (`83622f6c`, `DM-06`); `KT-732` BLOCKED. **U5 (`D2-379`/`D2-380`)**: `KT-844a` DONE (`178105e7`), `KT-846a` DONE (`2af096ac`), `KT-844b` DONE (`2a32e84e`), `KT-845` REVIEW (`02b7039c`), `KT-846b` REVIEW (`865829e3`; **có chạm kernel tối thiểu DM-07**), `KT-841b` REVIEW (`9194e681`; Resize, `term.vidl` append 2 method, kernel chỉ `build_desktop.rs`); **U5 đã merge đủ 6 task**; `KT-848` giữ U6 chờ K5′. **T2 lượt 1 sau U5 (`2bdadae2`) FAIL 3/118** — `editor` 8/15 (mất phím sau Ctrl+S dưới tải), `desktop-mouse` 14/15 (ca âm vắng tablet), `desktop-actor-roles` (hub serial refused); mở `KT-849` (2 sub-agent song song). **KT-849 (2 nhánh) đã merge** (`1b911672` harness, `5c1072ba` input/render); T2 lượt 2 117/118, gốc đỏ `actor-roles` là **socket monitor 107 B > 104 B** — đã sửa đường ngắn, actor-roles 6/0; chờ T2 lượt 3.
- **Bằng chứng hiện tại**: **T2 `gate --fast` PASS 113/113 `@1fb96a5f`** (`registered=113 ran=113 skipped=0 failed=0`, wall 1367228 ms, `build-inputs=2f2cdc30a2a45984`, `kernel-inputs=4309218872f78066`, `dirty=0`; bước mới 111 delete persist 39161 ms, 112 shell Ctrl-C 36430 ms, 113 selftest, 114 editor 65582 ms, 115 files generation watch 49844 ms). **nightly --core PASS 3/3 `@82eda38a`** (`nightly-20261218-063758-82eda38a`, dirty=0, L1 557 s, Miri 753 s, đột biến 2851 s) + **nightly --soak PASS 7/7 `@03b4b7f6`** (`nightly-20261218-074746-03b4b7f6`, dirty=0, 165/351/505/500 s + 8/7/8 s; inputs=`2f2cdc30a2a45984`). Lượt T2 đầu FAIL ở bước có sẵn `QEMU RTC + date (KT-723)` (boot-b thiếu dòng `# shell: date …` — flake; chạy riêng bước 103 PASS 16001 ms; chạy lại 1 lượt D2-07 ⇒ PASS) — **nợ T-INFRA**. QEMU: `fs-watch.sh` 10/10, `editor.sh` 15/15, `desktop-sync.sh` 16/16 (heap steady 50814, KT-843 54910/65536), `desktop-delete-persist.sh` 18/18, `shell-ctrlc.sh` 6/6, `desktop-mouse.sh` 15/15, `desktop.sh` 15/15. **`check` PASS 168305 ms** (59/59, `@4c8f250d`). **T2-lại `@dc5a6caf` FAIL 3 bước QEMU** (desktop sync `boot_desktop=0`, product-smp, editor 10/11; inputs y hệt `2f2cdc30a2a45984`) — **T-INFRA** race ảnh `kernel/target`/tải (log `/tmp/u4-final-t2.out`), không dùng làm bằng chứng; mã vẫn neo `@1fb96a5f` PASS. **T1 `gate --dev` PASS 79/79, 37 skip, 0 failed (11:18 UTC; wall 625853 ms, 116 đăng ký)** sau khi sửa 2 bước đỏ lượt 1 (clippy `kt845_lease_timeout` → `8e92715f`; test-teeth `relay_roles.rs` → `3fc3fc90`); **KT-846b merge `865829e3`**: lead kiểm 12:08–12:10 UTC — `guest-ws-direct.sh` **12/12**, `net-listen.sh` **10/10**, `net-nc.sh` **6/6**; **có chạm kernel** ⇒ T2 (117 bước) + nightly core + soak bắt buộc, chờ cuối đợt. **KT-841b merge `9194e681`** (nhánh `4d1c8bb8` rebased `bdba5d35`; đỏ-trước `87a14975`, nền mới 8/9 đỏ): `term-resize` **9/9** (heap 28285, 0 tăng), `guest-ws-direct` **12/12** (heap 54618), `desktop-sync` **16/16** (heap 54400), `editor` **15/15**, `fs-watch` **10/10**; `term.vidl` `--check` PASS; host xanh. **T2 118 bước + nightly core/soak chờ cuối đợt** (kernel đổi). **T2 `gate --fast` `@2bdadae2` (12:57–13:23 UTC) FAIL 3/118** (wall 1630143 ms; `editor` 8/15, `desktop-mouse` 14/15, `desktop-actor-roles` hub serial refused; `/tmp/kt-u5-final-t2.out`); các bước mới 116 lease 57982 ms, 118 net-listen 28251 ms, 119 guest-ws 47205 ms, 120 term-resize 126009 ms đều OK. **Chưa phải bằng chứng T2 xanh; chờ KT-849 + chạy lại T2.** **T2 lượt 2 `@5c1072ba` (14:36–15:06 UTC) 117/118** — chỉ `desktop-actor-roles` đỏ do `monitor.93043.sock` path 107 B > 104 B (QEMU không khởi động; 153 retry); `editor` 15/15, `mouse` 15/15, `lease`/`sync`/`term-resize`/`guest-ws-direct`/`net-listen` xanh; log `/tmp/kt-u5-final-t2b.out`; sau socket fix actor-roles 6 checks/0 fail (15:07 UTC). **Chưa có T2 xanh 118/118; chờ lượt 3.**
- **Kế hoạch U4** (`D2-376`, [`ke-hoach-u4-20261218.md`](JOURNAL/ke-hoach-u4-20261218.md)): **DONE toàn bộ phần 0-spec** — `KT-835b`, `KT-841a`, `KT-840`, `KT-842`; `KT-843` (`DM-06`) DONE (`APPROVED` `5f75ffc2`, merge `83622f6c`, T2 113/113 `@1fb96a5f`, nightly core 3/3 `@82eda38a`, soak 7/7 `@03b4b7f6`); `KT-841b` hoãn. Giới hạn KT-842: Editor append+backspace (chưa di chuyển con trỏ/selection), tệp >512 B từ chối mở, Local save không tạo audit entry; KT-841a: vế kill con foreground không làm (đổi contract `wait`), nhánh Mission không đổi; KT-843: legacy `OP_*` bump ở `fs_qemu::Svc::request`, `u1b-std` mock trả 0, `/audit.log` được trừ ở cả FsServer và legacy.
- **Kế hoạch U5** (`D2-379`, [`u5-ke-hoach-20261218.md`](JOURNAL/u5-ke-hoach-20261218.md)): `KT-841b` (`DM-04` Resize, `term.vidl` append `resize`/`get_size`, `gpusrv` giữ lưới tĩnh 80×24), `KT-845` (`DM-05` heartbeat + tự nhả lease, 0-spec), `KT-844a` (`DM-07` TCP passive-open `lib/vifast-net`), `KT-844b` (`socket.vidl` `listen`/`accept` + netsrv + `net-listen.sh`; T2), `KT-846a` (WS codec `no_std` + tách `Remote(id)`/`Agent(id)`), `KT-846b` (WS trong guest — chỉ mở nếu `KT-844b` xong + T1 xanh trước 16:30 UTC; T2+nightly+soak). **Đã duyệt `spec/`** (`D2-379`): `term.vidl` `resize`, `get_size` (không tham số, `u64`) + `socket.vidl` `listen`, `accept` (append-only; `get_size` 0 tham số; trùng cổng ⇒ `Busy 14`; đính chính `socket.vidl` không phải `net.vidl`). Tiến độ 11:18 UTC: `KT-844a` DONE, `KT-846a` DONE, `KT-844b` DONE (merge `178105e7`, `2af096ac`, `2a32e84e`); `KT-845` REVIEW (`02b7039c`); `KT-846b` REVIEW (`865829e3`): WS `/ws` trực tiếp trong guest 12/12, kernel cap net 2 copy (DM-07); `KT-841b` đang chạy.
- **Lịch D2-256**: ~15:15 UTC (thấp điểm); chạy T2 lượt 3 ngay (118 bước, ~27 phút) → `nightly --core` (~70 phút) → `nightly --soak` (~28 phút) → sổ; giờ vẫn còn tới **01:00 UTC 2026-12-19 (10:00 JST)**; không mở task mới trước khi chốt U5.
- **Giới hạn đã biết**: Files chỉ tệp thường gốc `/`, tên ≤23 B, Preview ≤256 B, chưa create/rename, ẩn + chặn `audit.log`; audit hash-chain **không** phát hiện cắt đuôi khi không có head ngoài; **desktop KT-840**: Processes rỗng, tablet chỉ QEMU `virt`/`product-desktop`, chưa chuột phải/cuộn/kéo; **KT-842**: Editor append+backspace, >512 B từ chối, Local save không audit; **KT-841a**: không kill con foreground; **KT-843**: legacy bump ở `fs_qemu`; **Web**: panel Files semantic qua `hub --desktop-relay` trống (relay hiện đồng bộ terminal; đã vá `/ws?role=` `a3238a03`); RTC harness flaky; race ảnh `kernel/target` giữa làn T2; marker `native sel` có thể dính cuối dòng shell; T0 đỏ ở `vifast-programs` do lỗi host-test no_std có sẵn (không phải cổng).
- **Còn nợ / đã dừng**: worktree `wt-kt*` đang dùng (`kt841b`, `kt846b`; worktree cũ `kt845`/`kt844a`/`kt846a`/`kt844b` còn, dọn sau khi merge hết); `KT-848` giữ U6 (chờ phần cứng K5′); T2 race ảnh `kernel/target`/tải (T-INFRA); `DM-08` chờ A0; K6 `N1`/`N3`; nợ mới: `KT-845` busy-poll ~350 poll/s + QEMU idle ~100% (ABI/kernel, cần ticket), relay vẫn 1 `remote_client` Agent(1) (check 6 SKIP; direct guest WS đã tách actor); `KT-846b`: kết nối 4 không accept, reply net dùng chung với shell (chưa test đồng thời), handshake chặn ≤1 s/slot, không TLS; `KT-841b`: resize chấp nhận không audit (cache 1 ô), `get_size` chỉ authority gọi, queue 16; **DM-17** preemption kernel (workaround 120 ms/action); `product-net` build lỗi có sẵn ở base, `KT-844b` 1 listener/netsrv + thiếu RTO + `build.rs` chưa watch `generated_socket.rs`, `KT-846a` hosted Web UI không còn Local; không còn gate/QEMU nào chạy. **T2 lượt 1 FAIL 3 bước** — đang xử lý trong `KT-849` (không xếp T-INFRA thuần); `KT-841b`/`KT-846b`/`KT-845` chưa DONE vì chưa có T2+nightly+soak xanh trên `2bdadae2`. **KT-849**: dưới 12 `yes` còn thấy `term: reply err` / `u-mode fault Execute NotMapped` (DM-17 vẫn mở) và mouse ca âm 14/15 (shell nhận 13 B chưa echo trong 60 s); `editor_save` fast path khi tệp bị xoá; socket path cố định ở các harness khác (rủi race t2); `tools/uigw-desktop.sh` chưa retry hub.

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

## Kế hoạch thực thi tiếp theo — OS cơ bản có giao diện (`D2-373`)

Đặc tả chi tiết, thiết kế từng task, test đỏ-trước và DAG phụ thuộc xem tại [`../docs/KE-HOACH-OS-CO-BAN-GIAO-DIEN.md`](../docs/KE-HOACH-OS-CO-BAN-GIAO-DIEN.md).

- **Bắt đầu ngay**: `./bin/vifast agentctl next --project v2` → **`KT-740`** M2–M3 (`termsrv.elf` server thật + shell client `term.vidl`), kế đó `KT-826`/`KT-827`/`KT-828`.
- **Chặng 2 — U2 (cụm kernel ĐÓNG 2026-12-16)**:
  - `KT-825` (`DM-02`), `KT-740` M2/M3 (`termsrv_qemu.elf` server `term.vidl` thật + `shell` client `cfg(shell_termsrv)` + termsrv giữ ring UART), `KT-827` (`DM-14`: `Watchdog` host-test + `proc_rt` `last_activity`), `KT-828` (`KeyEvent` 16 biến thể + `term_bytes`), `KT-826` (`DM-13`: pool spawn 4 ô `7..10` + `proc_spawn_pool.rs` + `proc_ev.rs`; `prime_object_slots` General-only cho trần VSpace<255; `spawn.sh` 93 checks, `product-general` 34/34, `product-smp` 56/56) — **DONE**.
  - `KT-741` **DONE toàn bộ** (`DM-16`): phần host+2-client (`FilesService` trên `fs.vidl`, `FsSink`/`FsRequest`, `uigw-live --fs-sync` 2 client + `last_seq`) + **phần guest** (`fsbridge` ô 11 qua `fs.vidl` + shell forwarder + hub `--fs-bridge`/`FsReplyParser`, ảnh riêng `product-general,fs-bridge` — vào `product-general` làm `exec` `NotEnoughMemory` nên tách khuôn `product-desktop`); `uigw-os-e2e.sh --fs-bridge` **27/27**, `product-general` giữ **34/34**, `check` PASS.
  - Cổng cụm: `check` PASS 187,6 s; **T2 #93 PASS `@d5320a7f`** (965076 ms, `inputs=1bf4b44feadb5e9d`, `kernel-inputs=4d08799d36c70605`); **nightly #23 PASS 3/3** (L1 560 s, Miri 930 s, đột biến 2991 s). **`KT-832` ĐÃ MERGE** (`1339bd45`): T2 #94 PASS (978595 ms, `inputs=54c3b66f88113bda`) + nightly #24 PASS 3/3 (L1 562 s, Miri 921 s, đột biến 2961 s); soak `@c077c0d2` 6/7 — bước 6 sạch, bước 7 `pmemsave-ring` FAIL race nối monitor (T-INFRA, chạy riêng PASS), đã vá ở `KT-833` (`9dbb15c1`, nối monitor sớm một lần); **soak lại 7/7 PASS `@9dbb15c1`** (168/370/527/800 s + 10/11/15 s, cùng `inputs=54c3b66f88113bda`). `G4` neo soak `@9dbb15c1`.
  - **Kế tiếp**: `KT-829` DONE, `KT-741` DONE (xem trên); `KT-830` **DONE** (`render_desktop` đa panel + `DesktopState` phím→Action trong `termsrv` desktop, host render 12 passed + `desktop.sh` 15/15 + `gpu.sh` 4/4, `check` PASS; stack rig desktop 8→7 trang do mốc `MAX_INIT_PAGES=32` đo được); `KT-742` + `KT-831` READY (dep đã xong).
- **Chặng 1 — U1 (`KT-820..KT-824`, 0 dòng `kernel/`, 0 dòng `spec/`) — ĐÓNG 2026-12-15 (T2 #90 + nightly #21 + soak 7/7)**:
  - `KT-820` **DONE**: `tools/uigw-os.sh` + `./bin/vifast ui os|start` (OpenSBI đa nền tảng, đĩa cũ **không** format lại, `--smoke`, `--self-check` 4/4 PASS).
  - `KT-821` **DONE**: `LiveGuestWorkspace` (hub `--serial` mặc định Live; `--demo-workspace` giữ demo), lọc `ps-frame`/poll khỏi Terminal (giữ `--log` nguyên văn), web `Local` tự `RequestWrite`.
  - `KT-822` **DONE**: File Manager guest (`cwd`/`Lên (..)`/`mkdir`/`create`/`open`→`cat` Preview/`save`→`write`+`sync`/`rename`→`mv`/`delete`→`rm`; lệnh vượt `MAX_LINE` bị từ chối fail-closed, không cắt).
  - `KT-823` **DONE**: cửa sổ `System` (`uname`/`uptime`/`date`/`free`/`df` + nút nguồn), policy thêm `reboot`/`shutdown`/`poweroff`/`mv`/`write`/`truncate` + `save`/`rename`/`create` (Agent/Remote ⇒ NeedsConfirm), `kill`/`spawn` (Ứng dụng), poll 8 s nhường lệnh người dùng.
  - `KT-824` **DONE**: `test/boot/uigw-os-e2e.sh` PASS 18/18 (2 boot cùng đĩa), `tools/uigw-live.sh --all --seconds 10` exit 0, docs `ui os`; `check` PASS 171,9 s; **T2 #90 PASS `@aada5e10`** (941468 ms, `build-inputs=25f67a98e6b956b4`, `kernel-inputs=aa3c2dae5412fa8f`); **nightly #21 PASS 3/3 `@aada5e10`** (L1 566 s, Miri 876 s, đột biến 2982 s); **soak 7/7 `@25daa10a`** (176/560/792/798 s + 13/13/14 s; `inputs=25f67a98e6b956b4`) — `G4` ĐẠT. Ghi T-INFRA: lượt soak đầu FAIL bước 6 do flake UART (`agent/JOURNAL/flake-product-x86_64-20261215.log`; chạy lại phân loại 11/11 PASS cùng inputs).
- **Vá ngoài U1 trong đêm**: `wfi` gói `cfg(target_arch="aarch64")` (`KT-811`; check 110 chạy được trên host x86_64), `boot/uefi-*/run.sh` dò cặp firmware Homebrew/AAVMF/OVMF, và `KT-819` tương thích đa nền tảng (fallback `python3`, `sha256`, `llvm-strip` theo sysroot, `lsof`→`/proc`, docs "Yêu cầu môi trường").
- **Chặng 2 — U2 (`KT-740` M2/M3, `KT-825..KT-827`, `KT-741`, `KT-742`)**:
  - **Chỉ mở rộng trên `profile-general`** (giữ Mission `StaticStore` **0 đổi byte**): `KT-825` (`DM-02`: `MAX_PROCS` 6→12 `[TK]` + rig `termsrv`), `KT-740` M2/M3 (`termsrv.elf` + shell `term.vidl`), `KT-826` (`DM-13`: multi-`spawn` + thu hồi VSpace/TCB + `ps`/`kill` con), `KT-827` (`DM-14`: watchdog theo tiến bộ `last_activity`, không nới `600 s`).
  - Gom **1 lượt T2 `--no-cache` + 1 lượt `nightly --core`** sau khi hợp nhất cụm kernel U2; nối tiếp `KT-741` (`fssrv` Files) → `KT-742` (`DM-11` audit bền trên `fssrv`).
- **Chặng 3 — U3 (`KT-828..KT-831`)**:
  - `KT-828` (`KeyEvent` đầy đủ trong `vifast-virtio`) → `KT-829` (ảnh `product-desktop`: Terminal 80×24 tiếng Việt 8×16 sống + `test/boot/desktop.sh`) → `KT-830` (renderer `gpusrv` đa panel/focus/Confirm/dirty-rect) → `KT-831` (`user/uigw` hợp nhất Native + Web + Agent + `./bin/vifast ui desktop`).
- **Bằng chứng chốt hiện tại (`@a4c483c2`, `inputs=63a84f237374a771`)**: T2 #92 (929111 ms) + nightly #22 (L1 562 s, Miri 1111 s, đột biến 2982 s) + soak 7/7 `@117132fd` (166/364/499/519 s + 13/11/13 s) — `G4` ĐẠT. U1 (`@aada5e10`, `inputs=25f67a98e6b956b4`) ĐÓNG 2026-12-15. Flake UART product-x86_64 đã ghi log (D2-07).

## Kế hoạch chi tiết KT-831 / KT-742 (D2-374, theo agy 2026-12-17)

Chi tiết đầy đủ tại [`../agent/JOURNAL/ke-hoach-kt831-kt742-20261217.md`](../agent/JOURNAL/ke-hoach-kt831-kt742-20261217.md) (conversation `856b80d6-afdd-476b-8a15-5b882062ec1d`).

- **KT-831 (U3)**: A1 commit `page.rs` (multi-page `div_ceil`) → A2 gỡ lease bypass + 3 test đỏ-trước G4 → A3 heap/event-driven Upsert + Confirm flow → A4 `test/boot/desktop-sync.sh` (15 checks) → A5 T1/T2 (+ nightly nếu `inputs=` đổi).
- **KT-742 (G4 audit bền)**: B1 codec crash-safe → B2 `test/boot/audit-persist.sh` đỏ-trước → B3 `FssrvAuditStore` trong `user/uigw` (không sửa `spec/`) → B4 T2 bắt buộc + 5 ca semantic.
- **Thứ tự**: đóng KT-831 trước; KT-742 chỉ chuẩn bị codec trong worktree sạch sau khi KT-831 đóng băng. Không code song song trên nền WIP.
- **Cập nhật 2026-12-17**: kế hoạch tinh chỉnh (A2 4 test, A3 tick/64 KiB, `KT-835` Files thật, điều tra `pmemsave`, lộ trình U4–U6) tại [`ke-hoach-kt831-tiep-theo-20261217.md`](JOURNAL/ke-hoach-kt831-tiep-theo-20261217.md).

## 8 việc gần nhất đã chốt

- `KT-826` — **pool spawn 4 ô `profile-general`** (`proc_spawn_pool.rs`, `prime_object_slots`; `spawn.sh` 93 checks, `product-general` 34/34, `product-smp` 56/56).
- `KT-832` — chẩn đoán flake x86 serial: FCR ngưỡng 14→1 byte, nhánh `task/kt832-x86-uart` (chờ cổng).
- `KT-828` — `KeyEvent` 16 biến thể (`vifast-virtio::input`), 38+15 test xanh.
- `KT-827` — watchdog theo tiến bộ (`Watchdog` host-test + `last_activity` 5 nguồn đếm), `proc_rt` 1477.
- `KT-741` (phần host) — `FilesService` trên `fs.vidl` + 2 client sync/reconnect `last_seq` (`uigw-live --fs-sync`).
- `KT-740` — **M2/M3 DONE**: `termsrv.elf` server `term.vidl` thật + `shell` client (`shell_termsrv`), termsrv giữ ring UART; `product-general.sh` 34 checks; T2 #92 + nightly #22 + soak 7/7 `@117132fd`.
- `KT-825` — **U2 mở màn (`DM-02`)**: `MAX_PROCS` 6→12 chỉ `profile-general`, `slot_index` fail-closed, rig `proc_termsrv` + `termsrv_qemu.elf` ô 6, `term-slot.sh` 14/14, `product-general.sh` 28/28; T2 #91 PASS `@55ba0925`.
- `KT-824` — **e2e U1**: `test/boot/uigw-os-e2e.sh` PASS 18/18 (2 boot cùng đĩa: mkdir/write/sync/spawn hello/System/Agent delete⇒ticket+audit/boot 2 còn nguyên) + docs `ui os`.
- `KT-823` — System + policy (`reboot`/`shutdown`/`poweroff`/`mv`/`write`/`truncate`/`save`/`rename`/`create` Confirm) + kill/spawn + poll 8 s (tests 136→153 xanh).
- `KT-822` — File Manager guest: cwd/up/mkdir/create/open→cat Preview/save/rename/delete, chặn `MAX_LINE` fail-closed.
- `KT-821` — `LiveGuestWorkspace` sạch + lọc Terminal (`--log` nguyên văn) + web Local tự `RequestWrite` (117 test xanh, `uigw-live --all` exit 0).
- `KT-820` — launcher `tools/uigw-os.sh` + `ui os|start` (đĩa bền, `--smoke`, `--self-check` 4/4; sửa `shift` kép nhánh `ui`).
- `KT-819` — tương thích đa nền tảng (python3/sha256 fallback, llvm-strip sysroot, lsof→/proc, docs môi trường) + kế hoạch 3 chặng `U1→U3` (`D2-373`).
- `KT-811` — sửa `wfi` (`boot/uefi-aarch64`) để check 110 chạy trên host x86_64 + firmware đa nền tảng ở `boot/uefi-*/run.sh`.
- `KT-817` — bằng chứng **soak 7/7 `@8be1286b`** trên kernel mới (riscv64 1000/1000, aarch64 1000/1000, x86_64 600/600, x86_64-max 600/600) ⇒ `G4` ĐẠT.
- `KT-816` — bằng chứng **nightly #20 PASS 3/3 `@47e64d1f`** (L1 563 s, Miri 779 s, đột biến 2928 s).
- `KT-814` — **M1 termsrv**: crate `user/termsrv` lõi `term.vidl` + 8 test host, nối `step_user_workspace`.
- `KT-813` — gateway host: WS hết nuốt frame đầu, hub prompt-gate trần 1,5 s, `/audit?since` + poll delta, test `parse_actor`.
- `KT-811` — nợ #6: bước check 110 `UEFI host tests` (66 ca `boot/uefi-*`), check PASS 167,8 s.
- `KT-810` — nợ #5: dời logic + 5 test IOMMU sang `vifast-plat-riscv64-logic` (chạy trong `step_l0_kernel`).
- `KT-808` — web gateway: Files đúng cây, tự nối lại, `run` bỏ `expected_version`, hàng đợi xác nhận + a11y, harness node `app.js`.

## Mục đang tạm dừng / nợ mở

- `KT-732` (Q-11A hotplug PCIe): **BLOCKED/tạm dừng** — không đẩy tiếp khi chưa có Demand Ticket.
- K6 còn **2 mã `MỘT PHẦN`**: `N1` (phần cứng x86 K5′), `N3` (vế ảnh v1) — `G4` đã ĐẠT 2026-12-15. Xem [`BLOCKED.md`](BLOCKED.md).
- Nợ test ngoài workspace: **đã đóng hết** — #4 (`KT-790`/`KT-804`: 2 ca `#[cfg(rt_alloc)]` của `dma.rs` chạy trong `vifast-urt --lib`, 60 ca; 2 ca `page.rs` trong `vifast-u1b-std`, 67 ca), #5 `KT-810`, #6 `KT-811`.
- Nợ host `x86_64` (bước check 110 `UEFI host tests`): **ĐÃ VÁ 2026-12-15** (`0a1ba42d`) — `boot/uefi-aarch64/src/semihost.rs:102` gói `wfi` bằng `#[cfg(target_arch = "aarch64")]` + nhánh host `core::hint::spin_loop()`; `cargo test --manifest-path boot/uefi-aarch64/Cargo.toml` **27 ca xanh** trên host arm64, host `x86_64` hết lỗi assemble. Đổi `boot/` ⇒ `scope` đòi T2 + nightly: gom vào lượt cổng U1 (`KT-824`).
