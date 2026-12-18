# Lộ trình ViFastOs — Headless UI Gateway & Kernel tiến hoá theo nhu cầu

Tệp này thay thế `KE-HOACH-KIEN-TRUC.md` (đã lưu trữ tại tag `docs-archive-2026-12`).
Phân tích nền tảng: [`../agent/JOURNAL/kien-truc-headless-ui-gateway.md`](../agent/JOURNAL/kien-truc-headless-ui-gateway.md) (`D2-368`).
Kế hoạch thực thi OS cơ bản có giao diện (`D2-373`, `U1 → U3`): [`KE-HOACH-OS-CO-BAN-GIAO-DIEN.md`](KE-HOACH-OS-CO-BAN-GIAO-DIEN.md).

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
| **G2** *(Terminal thật)* | Từ browser gõ `ls`/`echo`/`ps` vào **shell thật** của ViFastOs | **Đường host**: text guest → nút `Terminal`, lệnh browser → chardev qua `CommandSink` (`KT-739c`), cửa sổ `Files (guest)` từ `ls` (`KT-739j`); `user/termsrv` để lại khi cần resize/stream (`DM-04`) | **ĐẠT một phần** |
| **G3** *(Files + đa client)* | File manager trên `fssrv`; 2 tab đồng bộ; mất mạng khôi phục bằng `last_seq` | **Đường host**: cửa sổ `Files (guest)` hai chiều (`KT-739j/o`), hai tab đồng bộ, nối lại bằng `last_seq` ⇒ delta, rơi khỏi cửa sổ log ⇒ Snapshot (live `--g3`, `--g3b`); bản trong ảnh `filesrv-ui` (DM-05/DM-06) để sau | **ĐẠT một phần** |
| **G4** *(Agent hạng nhất)* | Agent chạy tác vụ thật trong scope, bị chặn ngoài scope, audit ghi bền; 3–5 ca `product-*.sh` chạy song song kiểu semantic | **Đường host**: policy + `GET /audit` JSONL + `GET /health` + `hub --audit-log` (`KT-739k`, `KT-747`); audit bền trên `fssrv` để sau (`DM-11`) | **Một phần** |
| **G5** *(Native + Mobile)* | Renderer native trên `gpusrv`/`inputsrv` dùng cùng protocol; web responsive | **Host**: `render --out ui.svg` (`KT-739s`) + **PNG** bằng font 16×16 `glyph16` (tiếng Việt đủ dấu + CJK; ASCII phóng 2× nên nét 8×8 cũ giữ nguyên), `--from-log`/`--scale`; **trong guest**: `gpusrv::render` vẽ cùng cây, xanh trong cổng qua `gpu.sh` ca UI (`KT-760`); còn renderer **thường trú** hai chiều (`DM-02`/`DM-04`). Web **đã** responsive (`tools/vifast-uigw/web/index.html`: `viewport` + `@media (max-width: 820px)` chuyển grid về một cột) | **ĐẠT (host + guest one-shot + web responsive)** |

**Định nghĩa xong MVP**: G0–G3 chạy trên QEMU; terminal + file manager dùng được qua web; 2 client đồng bộ không mất trạng thái khi reconnect; agent chạy lệnh trong scope có audit và xác nhận cho hành động phá huỷ.

---

## 3b. Đã xong: Hệ điều hành cơ bản có giao diện (`U1 → U3`, `D2-373`)

Đặc tả chi tiết từng task, ràng buộc kỹ thuật và DAG phụ thuộc xem tại [`KE-HOACH-OS-CO-BAN-GIAO-DIEN.md`](KE-HOACH-OS-CO-BAN-GIAO-DIEN.md).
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

## 3d. Đang thực hiện: U5 — Mạng OS tự chủ (`D2-379`)

Kế hoạch kỹ thuật: [`../agent/JOURNAL/u5-ke-hoach-20261218.md`](../agent/JOURNAL/u5-ke-hoach-20261218.md). Sổ task: [`../agent/QUEUE.md`](../agent/QUEUE.md). Thời hạn phiên: **10:00 JST = 01:00 UTC 2026-12-19** (quãng còn lại `10:00–01:00 UTC` là thấp điểm 0,5×).

- **Task**: `KT-841b` (`DM-04` Resize, `term.vidl` append `resize`/`get_size`; `gpusrv` giữ lưới tĩnh 80×24), `KT-845` (`DM-05` heartbeat + tự nhả lease, 0-spec), `KT-844a` (`DM-07` TCP passive-open trong `lib/vifast-net`), `KT-844b` (`DM-07` `socket.vidl` `listen`/`accept` + netsrv + `net-listen.sh`), `KT-846a` (WS codec `no_std` + tách `Remote(id)`/`Agent(id)`), `KT-846b` (WS trực tiếp trong guest — chỉ mở nếu `KT-844b` xong + T1 xanh trước 16:30 UTC).
- **Đã duyệt `spec/` (`APPROVED 2026-12-18 Agent 0`)**: append-only `term.vidl` (`resize`, `get_size`) và `socket.vidl` (`listen`, `accept`) — điều kiện test đỏ-trước + `vifast-idl gen`/`--check` xanh; không chạm kernel; `get_size` không tham số (`u64`); trùng cổng listen dùng `Busy (14)`.
- **Lịch**: cao điểm còn lại (tới 10:00 UTC) chốt sổ + worktree; thấp điểm 10:00–22:00 UTC 4 sub-agent song song (T0/T1); đóng băng code 22:00 UTC; 22:00–01:00 UTC `check` → `T2` → `nightly --core` → `nightly --soak` → sổ.
- **Không mở `KT-848`** (U6): thiếu log máy x86 K5′ trên cây — giữ BLOCKED, không bịa số đo.
- **Ghi chú** `D2-379`: spec mạng đính chính là `socket.vidl` (không phải `net.vidl`); `KT-841b` tách khỏi lưới động; `KT-844`/`KT-846` tách a/b để giữ ≤ 3 h/task; Go/No-Go `KT-846b` 16:30 UTC; worktree 4 slot.

---

## 4. Quy ước Demand Ticket (`DM-xx`)

Xem sổ đang mở tại [`../agent/DEMAND.md`](../agent/DEMAND.md). Mỗi phiếu gồm:
1. Kịch bản lát dọc bị chặn (`G1..G5`).
2. Đường dẫn test đỏ-trước chứng minh thiếu hụt.
3. Thay đổi kernel/ABI tối thiểu đề xuất (ghi rõ có chạm `spec/` hay không — chạm `spec/` bắt buộc Agent 0 duyệt).
4. Tầng kiểm bắt buộc theo `AGENTS.md` §6.1.
