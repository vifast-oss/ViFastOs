# Lộ trình ViFastOs — Headless UI Gateway & Kernel tiến hoá theo nhu cầu

Tệp này thay thế `KE-HOACH-KIEN-TRUC.md` (đã lưu trữ tại tag `docs-archive-2026-12`).
Phân tích nền tảng: [`../agent/JOURNAL/kien-truc-headless-ui-gateway.md`](../agent/JOURNAL/kien-truc-headless-ui-gateway.md) (`D2-368`).
Kế hoạch thực thi OS cơ bản có giao diện (`D2-373`, `U1 → U3`, đã DONE): [`hien-trang/08-lich-su-u1-u3.md`](hien-trang/08-lich-su-u1-u3.md) (toàn văn ở tag `docs-archive-2026-12-18`).
Kế hoạch sản phẩm kế tiếp — **v0.1, Agent-Native OS dùng được** (`D2-387`..`D2-395`, 2026-12-19, theo mốc): xem §3g và
[`../agent/JOURNAL/v0.1-ke-hoach-20261219.md`](../agent/JOURNAL/v0.1-ke-hoach-20261219.md).

---

## 1. Nền tảng đã hoàn thành

Chương trình Đại tu Kiến trúc 5 tầng & Q-track cơ bản đã xong (`KT-01..KT-731`), sau đó là các đợt dọn tài liệu (`D2-371`) và tái cấu trúc/tối ưu vòng lặp (`D2-372`, xem `docs/hien-trang/07-lich-su-v1-v2.md`):
- **Lõi thuần (`vifast-core`, `#![no_std]`, `#![forbid(unsafe_code)]`)**: 1 cây Capability/MDB duy nhất, Lõi Kép `KernelStore` (`StaticStore` Mission + `UntypedStore` General), `CoreObserver`, MCS, IPC/Reply/Notification/WaitAddr/Exit, VSpace/IrqHandler/IOSpace.
- **0 driver trong kernel**: toàn bộ driver/dịch vụ (`pcidrv`, `virtio-u`, `netsrv`, `blksrv`, `fssrv`, `gpusrv`, `inputsrv`, `rngsrv`, `nvmesrv`, `namesrv`, `vishell`, `u1b-std`) nằm ở `user/` với `#![forbid(unsafe_code)]` + checker R5.
- **3 kiến trúc + UEFI trên QEMU**: `riscv64` (OpenSBI), `aarch64` (virt + AAVMF UEFI), `x86_64` (OVMF UEFI); SMP 8 hart S-mode, `PowerControl` (SBI SRST), RTC, `nc` TCP, `spawn(path, argv)` 0-ABI (`KT-731`).

---

## 2. Nguyên tắc giai đoạn mới (kéo từ tầng trên, không đẩy từ dưới)

1. **Tách lõi Gateway khỏi OS để lặp tính bằng giây**: `lib/vifast-ui-proto` và `lib/vifast-gateway-core` viết bằng Rust thuần `#![no_std]` + `alloc` (`#![forbid(unsafe_code)]`, 0 phụ thuộc ngoài). Cùng một crate chạy được ở chế độ **hosted** (trên máy phát triển với app giả + web UI) và làm **service U-mode** trong ViFastOs (`user/uigw`).
2. **Kernel chỉ đổi khi có Demand Ticket ([`../agent/DEMAND.md`](../agent/DEMAND.md))**: khi một lát dọc của Gateway có test đỏ chứng minh kernel/ABI/driver còn thiếu năng lực, mới mở `DM-xx` → sửa kernel tối thiểu + `.scn` đỏ-trước → T2 theo `AGENTS.md` §6.1.
3. **Tạm dừng tính năng đẩy từ phía cung**: các nhánh như `KT-732` (Q-11A hotplug PCIe) giữ ở `BLOCKED` cho tới khi có Demand Ticket thực tế.
4. **Không nới cổng**: mọi thay đổi kernel/ABI giữ nguyên luật `AGENTS.md` §4/§6.1; commit chỉ chạm gateway/UI dùng T0/T1 lúc lặp và T2 gộp khi tích hợp.

---

## 3. Lộ trình lát dọc G0 → G5

| Pha | Lát người dùng / Agent thấy được | Thành phần chính | Trạng thái |
|---|---|---|---|
| **G0** *(host-only)* | Mở browser thấy cây ngữ nghĩa, chạy lệnh terminal giả, 2 tab đồng bộ lease/reconnect, agent CLI thao tác bị audit & confirm | `lib/vifast-ui-proto` (codec + COBS + vector vàng v1), `lib/vifast-gateway-core` (store, `seq`, snapshot/delta, writer lease, idempotency, policy/confirm/audit + sim đa client tất định), `tools/vifast-uigw` (WebSocket/HTTP thuần std + web DOM thuần + agent CLI) | **DONE (`KT-736..KT-738`)** |
| **G1** *(OS adapter)* | Browser kết nối QEMU qua bridge COBS, thấy **danh sách tiến trình thật** của ViFastOs | `tools/vifast-uigw` `bridge`/`hub` (text console ↔ khung COBS ↔ WebSocket) + **shell U-mode phát khung** `Event::Snapshot`; **không** cần `user/uigw` | **ĐẠT (`KT-739..KT-739h`) — chưa cần `DM-02`** |
| **G2** *(Terminal thật)* | Từ browser gõ `ls`/`echo`/`ps` vào **shell thật** của ViFastOs | **Đường host**: text guest → nút `Terminal`, lệnh browser → chardev qua `CommandSink` (`KT-739c`), cửa sổ `Files (guest)` từ `ls` (`KT-739j`); trong guest: `termsrv` + shell client `term.vidl`, resize `KT-841b` (`DM-04`) | **ĐẠT** |
| **G3** *(Files + đa client)* | File manager trên `fssrv`; 2 tab đồng bộ; mất mạng khôi phục bằng `last_seq` | **Đường host + guest**: cửa sổ `Files (guest)` hai chiều (`KT-739j/o`), hai tab đồng bộ, nối lại bằng `last_seq` ⇒ delta, rơi khỏi cửa sổ log ⇒ Snapshot (live `--g3`, `--g3b`); Files thật qua `fs.vidl` (`KT-835`, `KT-843` generation `DM-06`), audit bền `KT-742`/`KT-847` | **ĐẠT** |
| **G4** *(Agent hạng nhất)* | Agent chạy tác vụ thật trong scope, bị chặn ngoài scope, audit ghi bền; 3–5 ca `product-*.sh` chạy song song kiểu semantic | **Đường host + guest**: policy + `GET /audit` JSONL + `GET /health` + `hub --audit-log` (`KT-739k`, `KT-747`); audit bền trên `fssrv` `KT-742` + hash-chain SHA-256 `KT-847` (`DM-11`); soak 7/7 `@65198e6e` | **ĐẠT** |
| **G5** *(Native + Mobile)* | Renderer native trên `gpusrv`/`inputsrv` dùng cùng protocol; web responsive | **Host**: `render --out ui.svg` (`KT-739s`) + **PNG** bằng font 16×16 `glyph16` (tiếng Việt đủ dấu + CJK; ASCII phóng 2× nên nét 8×8 cũ giữ nguyên), `--from-log`/`--scale`; **trong guest**: `gpusrv::render` vẽ cùng cây, xanh trong cổng qua `gpu.sh` ca UI (`KT-760`); còn renderer **thường trú** hai chiều (`DM-02`/`DM-04`). Web **đã** responsive (`tools/vifast-uigw/web/index.html`: `viewport` + `@media (max-width: 820px)` chuyển grid về một cột) | **ĐẠT (host + guest one-shot + web responsive)** |

**Định nghĩa xong MVP**: G0–G3 chạy trên QEMU; terminal + file manager dùng được qua web; 2 client đồng bộ không mất trạng thái khi reconnect; agent chạy lệnh trong scope có audit và xác nhận cho hành động phá huỷ.

---

## 3b. Đã xong: Hệ điều hành cơ bản có giao diện (`U1 → U3`, `D2-373`)

Bản chắt lọc kế hoạch, tiêu chí nghiệm thu và bài học ở [`hien-trang/08-lich-su-u1-u3.md`](hien-trang/08-lich-su-u1-u3.md); toàn văn đặc tả từng task ở tag `docs-archive-2026-12-18` (`docs/KE-HOACH-OS-CO-BAN-GIAO-DIEN.md`).
**Trạng thái**: U1/U2/U3 **DONE**, gồm `KT-820..KT-831`, `KT-742`, `KT-834`, `KT-835` (Files thật qua `fs.vidl`), `KT-847` (hash-chain audit; hợp nhất `56b26bc8`) — xem `agent/QUEUE.md` + `agent/STATE.md`.

- **Chặng 1 — U1 (`KT-820..KT-824`)**: Web Desktop tương tác trên đĩa bền (`./bin/vifast ui os --disk <path>`) — 0 dòng `kernel/`, 0 dòng `spec/`: workspace guest sạch (không trộn dữ liệu demo, Terminal lọc hex frame/poll), File Manager `cd`/`..`/xem/sửa/tạo/đổi tên/xoá bền qua reboot, bảng `System` (`uname`/`uptime`/`date`/`free`/`df`) + `Sync`/`Reboot`/`Shutdown`, `Apps`/`kill`. Lặp bằng T0/T1, gom 1 lượt T2 tại `KT-824` (`NIGHTLY=reuse-ok`).
- **Chặng 2 — U2 (`KT-740` M2/M3, `KT-825..KT-827`, `KT-741`, `KT-742`)**: Dịch vụ guest thật & OS đa tiến trình trên **`profile-general`** (giữ Mission `StaticStore` **0 đổi byte**): `termsrv.elf` + shell `term.vidl`, nâng `MAX_PROCS` 6→12 `[TK]` (`DM-02`), multi-`spawn` thu hồi tài nguyên + `ps`/`kill` thật (`DM-13`), watchdog theo tiến bộ hoạt động (`DM-14`), hoàn thiện Files & Audit bền qua `fssrv` (`DM-11`).
- **Chặng 3 — U3 (`KT-828..KT-831`)**: Native Interactive Desktop (`product-desktop` trên `profile-general`, `./bin/vifast ui desktop`): `KeyEvent` đầy đủ, Terminal 80×24 tiếng Việt 8×16 sống, renderer `gpusrv` đa panel/focus/Confirm/dirty-rect, và `user/uigw` hợp nhất 1 nguồn sự thật cho Native + Web + Agent.

## 3c. Đã xong: U4 — Desktop dùng được bằng chuột & phím (`D2-376`)

Kế hoạch kỹ thuật: [`../agent/JOURNAL/ke-hoach-u4-20261218.md`](../agent/JOURNAL/ke-hoach-u4-20261218.md). Sổ task: [`../agent/QUEUE.md`](../agent/QUEUE.md).

- **Thứ tự**: `KT-835b` (harness 2-boot xoá, READY) → `KT-841a` (Ctrl-C `0x03`, 0-spec, READY) → `KT-840` (chuột `virtio-tablet`, 0-spec, chạm cap kernel `product-desktop`, READY, **T2 bắt buộc**) → `KT-842` (Editor buffer cố định + clipboard, BLOCKED chờ `KT-840`/heap < 56 KiB) → `KT-843` (generation counter `fssrv` + append 1 method `fs.vidl` sau `APPROVED`, BLOCKED); `KT-841b` (`Resize` `term.vidl`) hoãn.
- **Nguyên tắc**: `KT-840`/`KT-841a` **0 sửa `spec/`**; không nới heap 64 KiB/`MAX_INIT_PAGES=96`/`MAX_PROCS=12`; `KT-843` chốt U4 bằng T2 + `nightly --core` + `nightly --soak`.
- **Chuyển tiếp**: `KT-841b` chuyển sang U5 (§3d); U4 còn lại đã DONE — `KT-840`, `KT-835b`, `KT-841a`, `KT-842`, `KT-843` (T2 113/113 `@1fb96a5f`, nightly core 3/3 `@82eda38a`, soak 7/7 `@03b4b7f6`).

---

## 3d. Đã xong: U5 — Mạng OS tự chủ (`D2-379`, `D2-383`)

Kế hoạch kỹ thuật: [`../agent/JOURNAL/u5-ke-hoach-20261218.md`](../agent/JOURNAL/u5-ke-hoach-20261218.md). Sổ task: [`../agent/QUEUE.md`](../agent/QUEUE.md).

- **Task DONE (7)**: `KT-841b` (`DM-04` Resize — `9194e681`), `KT-844a` (`DM-07` TCP passive-open — `178105e7`), `KT-844b` (`DM-07` `socket.vidl` `listen`/`accept` + netsrv — `2a32e84e`), `KT-845` (`DM-05` heartbeat/lease — `02b7039c`), `KT-846a` (WS codec + actor — `2af096ac`), `KT-846b` (WS `/ws` trong guest + kernel cap net 2 copy — `865829e3`), `KT-849` (T2 hardening: input/render + harness + socket — `1b911672`, `5c1072ba`, `f794143f`).
- **Cổng cuối `@f794143f`**: `T2 gate --fast` **118/118** (wall 1571482 ms; `build-inputs=8ee0838fbf7af8c6`, `kernel-inputs=badf3338e29ce8bf`, dirty=0); `nightly --core` **3/3** (`nightly-20261218-153620-f794143f`: L1 566 s, Miri 756 s, đột biến 2856 s); `nightly --soak` **7/7** (`nightly-20261218-164621-66211e00`); `check` PASS 166516 ms. Lượt T2 trước đó của `KT-849`: 115/118 → 117/118 → 118/118; nhật ký [`../agent/JOURNAL/kt849-t2-hardening-20261218.md`](../agent/JOURNAL/kt849-t2-hardening-20261218.md).
- **Đã duyệt `spec/` (`APPROVED 2026-12-18 Agent 0`)**: append-only `term.vidl` (`resize`, `get_size`) và `socket.vidl` (`listen`, `accept`) — điều kiện test đỏ-trước + `vifast-idl gen`/`--check` xanh; `get_size` không tham số (`u64`); trùng cổng listen dùng `Busy (14)`.
- **Nợ chuyển sang U5.2**: `DM-17` preemption/VSpace (`KT-850`), netsrv 1 listener + RTO (`KT-851`), `/ws` kết nối 4 chưa 503 + `kernel/vifast-kbin-riscv64/build.rs` chưa watch `generated_socket.rs` + `tools/uigw-desktop.sh` chưa retry hub + socket ngắn harness còn lại (`KT-852`), busy-poll (`DM-18`); `KT-848` giữ U6 (chờ K5′).

## 3e. Đã xong: U5.2 — Vá nợ U5 (`D2-384`)

Kế hoạch: [`../agent/JOURNAL/u5.2-ke-hoach-20261218.md`](../agent/JOURNAL/u5.2-ke-hoach-20261218.md). Sổ task: [`../agent/QUEUE.md`](../agent/QUEUE.md).

- **Task DONE (3)**: `KT-850` (`DM-17` preemption — `f62fe6c7`; gỡ workaround `D2-381`, bước 120 unpaced; unpaced 8/8, editor 15/15, sync 16/16, ws 12/12, actor 6/0, lease 5/5, product-smp 56/0, host 97/97), `KT-851` (netsrv đa listener `MAX_LISTENERS=2`, giữ `MAX_SESSIONS=4` — `016325b6`; net-listen 15/15, host 55/55), `KT-852` (4th WS 503 + WATCH `generated_socket.rs` + `uigw-desktop` retry + `hardening-max` socket — `feca3ef0`; guest-ws 12/12, netsrv host 58/58).
- **Cổng cuối `@0020f5d3` (mã `f62fe6c7`)**: `T2 gate --fast` **118/118** (wall 1594500 ms; `build-inputs=c34cd7bb474f8477`, `kernel-inputs=228c9e66b9a25540`, dirty=0; bước 120 unpaced 97980 ms); `nightly --core` **3/3** (`nightly-20261218-185835-0020f5d3`: L1 560 s, Miri 764 s, đột biến 2858 s); `nightly --soak` **7/7** (`nightly-20261218-200831-3a06f378`: 170/358/503/502 s + 8/7/8 s); `check` PASS 176179 ms (sau sổ).
- **Nợ còn (sau U5.3)**: `DM-18` busy-poll; netsrv tối đa 2 listener, accept queue 2, thiếu RTO server-side; `proc_rt.rs` 1474/1500; entry REG cũ; `DM-08`; K6 `N1`/`N3`; `KT-848` (K5′).
- **Không làm**: busy-poll/ABI timeout (`DM-18`), TLS, >2 listener, `KT-848`.

---

## 3f. Đã xong: U5.3 — Đóng nợ nhỏ (`D2-386`)

Mở trong quãng thấp điểm còn lại (20:44–20:52 UTC); nhật ký [`../agent/JOURNAL/u5.3-chot-so-20261219.md`](../agent/JOURNAL/u5.3-chot-so-20261219.md).

- **`KT-853`** (`35881251`, nhánh `task/kt-853-ws503-race`): `ServerConn.rejected` + `mark_rejected()`; `TcpServer::accept` bỏ conn đã reject 503 (FIFO conn hợp lệ, 0 heap thêm); đỏ-trước 2 ca listen, xanh netsrv 60/60, vifast-net 180/180, guest-ws 12/12, net-listen 15/15.
- **`KT-854`** (`a24876d2`, nhánh `task/kt-854-identity-watch`): `identity_watch_paths` watch đúng `kernel/vifast-kbin-<arch>` (trước thiếu `kernel/` ⇒ build script rerun mỗi lượt); test host 3 arch; trước 2 lượt đều Compiling, sau lượt 2 0 Compiling (0.03 s), touch vẫn rebuild.
- **Cổng cuối `@f8198e48` (mã `35881251`)**: `T2 gate --fast` **118/118** (wall 1505937 ms; `build-inputs=53d407b6d3d09049`, `kernel-inputs=c37ddea24202d736`, dirty=0); `nightly --core` **3/3** (`nightly-20261218-212030-f8198e48`: L1 564 s, Miri 773 s, đột biến 2898 s); `nightly --soak` **7/7** (`nightly-20261218-223116-5b797923`: 167/364/500/501 s + 9/7/8 s); `check` PASS 181080 ms.
- **Nợ còn**: `DM-18` busy-poll/ABI timeout (kế hoạch đề xuất [`../agent/JOURNAL/dm18-ke-hoach-20261219.md`](../agent/JOURNAL/dm18-ke-hoach-20261219.md)); RTO server-side; 2 listener/accept queue 2; `proc_rt.rs` 1474/1500; entry REG cũ; `DM-08`; K6 `N1`/`N3`; `KT-848` (K5′).

## 3g. Đang triển khai: v0.1 — Agent-Native OS dùng được (`D2-387`..`D2-395`; kế hoạch v0.1.3)

Kế hoạch đầy đủ: [`../agent/JOURNAL/v0.1-ke-hoach-20261219.md`](../agent/JOURNAL/v0.1-ke-hoach-20261219.md)
(bản **v0.1.3**; `D2-395`). Sổ task: [`../agent/QUEUE.md`](../agent/QUEUE.md) (**41 task v0.1**
`KT-855..KT-892`, gồm `865b/866b/880b`: 36 DONE, 2 READY (`KT-873`/`KT-880b`), 0 REVIEW, 3 BLOCKED
(`KT-874`/`KT-875`/`KT-876`); toàn sổ 134 hàng — 128 DONE, 2 READY, 0 REVIEW, 4 BLOCKED gồm `KT-732`);
nhu cầu kernel: [`../agent/DEMAND.md`](../agent/DEMAND.md) (`DM-18`/`DM-19`/`DM-20`/`DM-21b`/`DM-21`);
quyết định: [`../agent/DECISIONS.md`](../agent/DECISIONS.md). **Kế hoạch chỉ tính theo mốc, không dùng
lịch/tuần/ngày.** **Tiến độ 2026-12-20/21 (`D2-395`):** **M0 ĐẠT**; **M1 ĐẠT** (8 task
`KT-858/866/871/879/881/882/884/885`; T2 118/118 `@94808892`, nightly core 3/3 `@38b54684`, soak 7/7
`@ad1de18e`, inputs `1da7be5802df77dc`). **`KT-887` DONE — NO-GO `DM-21` nguyên trạng**;
**`D2-395` chọn A2→A1** → `KT-891`/`KT-892` DONE (stack đỉnh @160 tạm 28.312 B ≤49.152; 0 đổi
`smp.rs`/asm/linker) → **`KT-888` DONE** (`DM-21`, cap 160/96 + ratchet host-side; T2 118/118 + nightly
3/3 `@ca53c497`, inputs `9f86e4fc655b12ef`). **`KT-865` DONE** (auth core, `2df67b20`), **`KT-886`
DONE** (`DM-20`, `1d65993f`, rig app CNode riêng slot 11 + `fault_ep`; app-rig 18/18, `--fault` 19/19),
**`KT-883` DONE** (native renderer generic, N cửa sổ, TextField node; `152c2903`), **`KT-865b` DONE**
(WS `/ws` không query, Bearer + subprotocol, Web token bộ nhớ tab; `b3633922`), **`KT-866b` DONE**
(head ngoài, boot tag CSPRNG, anchor host đơn điệu, `audit-verify`; `1df6fdab`; QEMU 34/34) — T2 118/118
+ nightly core 3/3 `@8b765fb6` (inputs `d7238b2c3849d7dc`). **`KT-867` DONE** (TLS edge host dev
preview + loopback guard trước bind; guide `docs/guides/edge-tls-dev.md`; 0 byte ELF), **`KT-889`
DONE** (pin ViFastKey `71e1a68` + tag `v0.1.3-kt885-no-std-slim`; vendor `vfk-core`+`vi-syllable` +
`arrayvec` 0.7.8 path-dep; conformance 10404/10404; probe ELF 108/160, ảnh mặc định 0 delta), **`KT-870`
DONE** (appbr + `Actor::App`, subtree/quota/lifecycle/timeout 50 tick, tự gỡ subtree/focus/preedit/
session/pending, audit fail-closed; host proto 37/gateway-core 108/uigw 149/guest 56; QEMU 18/18;
ELF 119/160 +17 trang; `id_count=2×max_nodes`) — T2 118/118 `@8a0d0d4dd` + nightly core 3/3
`@7437dfcb0` (inputs `2a8782ca788ff6ac`; sửa infra `mutants.py` chép `vendor/` sau lượt fail
`mut-no-netsrv`). **`KT-880` DONE** (IME Telex/VNI native Terminal/Editor; `Alt+I` Off→Telex→VNI→Off;
preedit/commit/sửa từ; gating Password/URL/Number ở service+host; host 11/11; QEMU `kt880-ime.sh`
21/21; `desktop-sync` 16/16 sau sửa marker idle chỉ in khi không input; ELF nhánh 126/160, probe
127/160), **`KT-872` DONE** (app ngoài mẫu process riêng `app-rig-kt872*` SDK Elm + `app_bridge` 3 cap
bridge 49/50/51 + Frame 4 KiB; normal **35/35**, `--fault` **31/31**; app-rig 18/18 + fault 19/19;
policy Agent +`go`/`sleep`; `STACK_PAGES=6`; TCB app `PS_REPLY` feature-only; app heap 96 KiB; bỏ
self-test + stub IME ZST ở ảnh kt872; feature ELF 118/160) — **T2 118/118 PASS lần 2 `@db22f0849`**
(lần 1 đỏ oan L0 host `static_host` T-INFRA flake; chạy riêng 3/3 xanh; wall 1674154 ms; inputs
`adc3f46fba33a29b`, kernel-inputs `8d1e70a23d5e50a6`, dirty=0; count=760; check PASS 183718 ms).
**`termsrv_desktop.elf` 129/160** (422.408 B; sha `d99675cfcc1bce85e70e2dae5dec275336aaf8afc2c5678a038542b764ba4719`;
M3 ≤140 còn 11, M4 ≤148). **Nightly --core/soak đợt 4 hoãn về đợt release `KT-875`**. **READY**:
`KT-873` (Files/Processes/Editor/Notes trên SDK; IME Editor), `KT-880b` (native TextField + Web
boundary); `KT-874` chờ `KT-865b/866b/873/880b`; `KT-875` chờ
`KT-858/861/863/867/868/872/874/881/880b`; `KT-876` chờ `KT-875`. `KT-863`/`KT-890`/`KT-861` DONE;
B/C/D/E không phải hướng chính; nợ: ảnh gộp IME+app chưa vừa heap termsrv 64 KiB; freelist KT-862
phiên 2; Password/URL/Number chưa có ô native; 2 check trần trang cũ 96/96 đã cập nhật cap 160
(`kt888-cap160-20261220/`).
**Mục tiêu sản phẩm:** bản dùng được cho một người dùng trên QEMU — Web + Native + Agent trên cùng cây
ngữ nghĩa, **gõ tiếng Việt tối thiểu (ViFastKey Telex/VNI) trong Terminal/Editor/native TextField**,
Agent có token/scope/Confirm/audit, tái lập sau reboot, app SDK Rust + Elm-style tối thiểu, release
`v0.1.0` có tài liệu và bằng chứng. **Không** phải bản production; không mở game/canvas, hardware K5′,
multiuser/installer/OTA, audio/USB, hay ViScript runtime trong guest.

**Đánh giá nền:** lõi kernel/test là code thật; nhưng đường Web host relay/console-parse, `DemoWorkspace`/
fixture, app in-process, window hard-code, native chưa generic, IME chưa nối UI, trần trang 96/96 + stack boot 64 KiB và
nhiều giới hạn cố định là giàn giáo. Web renderer đã generic (`KT-860`); heap desktop đã free-list
(`KT-862`); Processes thật (`KT-884` DONE); checker kiến trúc (`KT-881` DONE).
v0.1 phải vừa hoàn thiện năng lực, vừa **chốt kiến trúc nền + input**, vừa **cấm đường demo trong sản phẩm**.

**Các mốc (M0–M4 cho v0.1, M5 hậu phát hành):**

1. **M0 — Chốt kiến trúc nền, input & baseline — ĐẠT (`D2-393`):** baseline đo idle/heap/latency/boot;
   chốt ảnh `product-desktop` + Local native; ADR "thật/nháp", ranh giới Web↔Native, hợp đồng IME; spike
   ViFastKey stock không lắp → hướng A (`KT-885`). Task: `KT-855`, `KT-877`, `KT-878`.
2. **M1 — Nền vận hành & Guest-direct:** `DM-18` (timeout `Recv`/`Wait`, deadline kernel, idle `wfi`, bỏ
   busy-poll); Web guest-direct, generic renderer; allocator free-list/đo leak; **Processes thật** (`KT-884`).
   Task: `KT-856..KT-862`, `KT-884`. T2 118/118 + soak 7/7 đã xanh; đóng **M1** sau **nightly core**
   trên cây merge 8 task; `KT-861` chạy ngay sau M1, xong trước M2.
3. **M2 — Tin cậy:** RNG ảnh sản phẩm (`KT-882`, DM-19); auth core + WS auth transport (`KT-865`/`KT-865b`);
   một cổng policy + audit đủ + fail-closed (`KT-866`); head/anchor/verifier (`KT-866b`); TLS edge +
   loopback (`KT-867`, **TLS ngoài ELF**); mạng RTO/retransmit (`KT-868` DONE, nợ TX-data/linger).
   **Tiền đề trang**: `KT-891` DONE → `KT-892` DONE (`DM-21b`) → `KT-888` DONE (`DM-21`); ratchet **≤ 115/160 [TK]**.
4. **M3 — App platform & Input:** app bridge user-space (`KT-869` DONE) → gateway scoped patch (`KT-870`);
   rig app CNode riêng (`KT-886`, DM-20); SDK Rust Elm-style (`KT-871`); app ngoài mẫu (`KT-872`);
   native renderer generic (`KT-883`); engine ViFastKey (`KT-885` → vendor/pin + đo ELF thật `KT-889`);
   IME Terminal/Editor (`KT-880`) + native TextField/Web boundary (`KT-880b`); cổng kiến trúc chống demo
   (`KT-881`); ratchet **≤ 140/160 [TK]**.
5. **M4 — Dùng được & phát hành (`v0.1.0`):** Files/Processes/Editor/Notes trên SDK (`KT-873`); nới giới
   hạn file theo ngân sách đo; workflow + docs Agent/App/Security/IME (`KT-874`); đóng gói, checksum, tag
   (`KT-875`); ratchet **≤ 148/160 [TK]**; KPI máy rảnh; bảng nợ công khai. Chỉ tag `v0.1.0` khi M0–M4
   xanh; nếu chưa, ghi rõ developer preview.
6. **M5 — Hậu phát hành:** ViScript Go/No-Go (`KT-876`), report-only; không chặn v0.1.

**Quyết định kiến trúc đã chốt:** Rust-first + mô hình Elm-style trong SDK; ViScript ngoài v0.1
(`D2-388`); app runtime hybrid (gateway gọn, app ngoài process riêng **CNode riêng**, subtree scoped);
app bridge **user-space** (`vifast-ui-proto::appbr`, không `.vidl`); kernel v0.1 chỉ **DM-18 + DM-19 +
DM-20 + DM-21b** (`D2-395`: A2→A1 cho biên stack boot) và **DM-21** (nâng trần trang loader `96 → 160
[TK]` sau `KT-892`, giữ `product-all`; 0 `spec/`/ABI), không thêm syscall/`spec/` nếu chưa duyệt; TLS chỉ ở edge
host cho dev preview, guest vẫn là gốc tin cậy/token/policy/audit; Local seat (native) là nơi duy nhất
duyệt pairing/Confirm. Input: `KT-879` duyệt **user-space UI protocol**, giữ `term.vidl` byte, không sửa
`spec/`; engine `vfk-core`/`vi-syllable` bản stock không lắp (`KT-878`) → `KT-885` hướng A đạt **trong
harness** (+9,4 trang, heap 0 B, 10.404/10.404; chỉ riscv64), chưa thêm dependency sản phẩm; `KT-889`
sau `KT-888` mới vendor/pin + đo ELF thật; **ViFastKey chưa tích hợp ViFastOs**. Mọi sửa `spec/` vẫn
cần `APPROVED`; mọi thay đổi kernel ngoài DM-18/19/20/21 cần Demand Ticket + test
đỏ-trước.

**Cổng:** T2 hiện 118/118 (giữ; harness mới ngoài T2 trước — bản đồ `v0.1.3` §6.4); T2 chạy độc quyền
tại đóng M1 (Đợt 0), `KT-892`, `KT-888`, `KT-886`, cổng M2/M3/M4; không nới cổng/ngưỡng; không thêm bước T2 nếu
chưa duyệt. Mỗi mốc có Go/No-Go (DM-18 ổn định, guest-direct xanh, allocator đạt, RNG/auth/audit xanh,
test tấn công xanh, IME gõ thật, app ngoài CNode riêng đo được, native generic, Processes thật, không
còn đường demo, **trang ELF trong ratchet** 115/140/148 trên 160 `[TK]`). KPI Idle chốt `≤ 10% [TK]`,
poll `≤ 15/s [TK]` từ log `KT-858`; **biên stack boot ≥25% `[TK]`** (A2 ≥16 KiB ở 64 KiB; A1 ≥32 KiB ở
128 KiB); các KPI khác đo lại trên máy rảnh (baseline KT-855 chỉ là baseline
có caveat — `D2-392`). Phát hành chỉ sau cổng cuối trên cây sạch: `check`, T2 118/118, nightly core,
soak; không có lỗi Critical/High đã biết.

## 4. Quy ước Demand Ticket (`DM-xx`)

Xem sổ đang mở tại [`../agent/DEMAND.md`](../agent/DEMAND.md). Mỗi phiếu gồm:
1. Kịch bản lát dọc bị chặn (`G1..G5`).
2. Đường dẫn test đỏ-trước chứng minh thiếu hụt.
3. Thay đổi kernel/ABI tối thiểu đề xuất (ghi rõ có chạm `spec/` hay không — chạm `spec/` bắt buộc Agent 0 duyệt).
4. Tầng kiểm bắt buộc theo `AGENTS.md` §6.1.
