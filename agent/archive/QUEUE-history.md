# QUEUE-history — nhật ký cũ của `v2/agent/QUEUE.md` (trước `D2-314`)

Tách **nguyên văn** từ `v2/agent/QUEUE.md` ngày 2026-12-07 (`KT-465`, `D2-320`): các mục
`APPROVED`/`CẬP NHẬT` cũ (2026-11-17..2026-12-05). Bảng task đầy đủ và các mục `APPROVED`
gần đây (`D2-314`..`D2-321`) vẫn ở [`../QUEUE.md`](../QUEUE.md). Phục hồi bản đầy đủ từ tag
`archive/journal-pre-kt425` nếu cần.

---

**APPROVED 2026-12-04 (thay quyền Agent 0 — Lead ghi theo chỉ đạo "không có Agent 0, bạn hãy đưa ra quyết định thay Agent 0")**:
Chốt `DONE` 8 task (xem `D2-280`): `KT-423b`, `KT-423f`, `KT-423g`, `KT-423h`, `KT-424b`, `KT-424c`, `KT-424`
(+ `KT-423j`/`KT-423j-b` ghi nhận trong `JOURNAL/kt424-2026-12-04/` vì là task con của `KT-423f`), mở `READY`
`KT-425`..`KT-428` (`D2-280`), xác nhận `D2-276`..`D2-279`. Tổng chương trình Đại tu: **80 task ≤ 3 h — 65/80
`DONE` = 81,3 %** (Chặng 0 `9/9`, Chặng 1 `12/12`, Chặng 2 `28/28`, Chặng 3 `16/31 DONE` + `4 READY` + `11
BLOCKED` theo phụ thuộc ngoài Đại tu). Bằng chứng chốt: `reports/KT-424-nghiem-thu-chang3.md`
(T2 `84/84`, `mutants 39/39`, `L1-medium 40k`, `Miri 7629 s`, `bench-bkl`, 5 bất biến).

**APPROVED 2026-12-04 (thay quyền Agent 0) — ĐỒNG BỘ TRẠNG THÁI `QUEUE` SAU KHI T2 PHỦ (`D2-281`)**:
`KT-419d`, `KT-419f`, `KT-419g`, `KT-420e`, `KT-420g`, `KT-420f`, `KT-421`, `KT-421b`, `KT-421c`, `KT-422`,
`KT-422b`, `KT-422c`, `KT-423`, `KT-423c`, `KT-423d`, `KT-423i` đã merge + nằm trong các lượt T2 PASS
(`82/82`→`84/84`) nhưng còn ghi `BLOCKED` do Agent 0 chưa cập nhật ⇒ **chốt `DONE`** (bằng chứng merge đã dán
trong từng dòng; `JOURNAL/kt4*` tương ứng). **Đại tu Chặng 0–3: 80/80 task `DONE` = 100 %** (Chặng 0 `9/9`,
Chặng 1 `12/12`, Chặng 2 `28/28`, Chặng 3 `31/31` — chưa tính `KT-424b`/`424c` đã gộp vào Chặng 3 và 4 task
nối tiếp `KT-425`..`KT-428` đang `READY`). Tổng kho: **424 task = 418 `DONE` + 6 `READY` + 0 `BLOCKED`**.
**CẬP NHẬT 2026-12-04 15:10 JST (Lead, thay quyền Agent 0) — `KT-425` chuyển `REVIEW`:**
nhánh `task/kt425` (`965ac973`) có **code xong**: namesrv là tiến trình U-mode độc lập (ep 28, reply 29,
cửa sổ 13..16, cap 48..56, nạp **sau** `exec`), `fssrv` bỏ `NameTable`, `nvmesrv` đăng ký qua `Call(NS_EP)`,
7 check runner mới, host test `vifast-namesrv` 10 + `fssrv` 37 + `nvmesrv` 34 xanh, `v2 check` PASS,
`objdump` 0 lệnh đặc quyền. **QEMU đỏ**: `PANIC: product shell: tac vu dung ngoai y muon` ngay sau
`# nvme: attach` — nguyên nhân đo được: `nvmesrv` gọi `Call(NS_EP)` **chặn** nhưng `turn()` chưa có
đường đánh thức cho cặp `BlockedOnSend`→`Recv` **khi tiến trình nhận được nạp trễ sau `exec`**
(`# ns: up` in sau `# product exec`). Bằng chứng: `/tmp/vifast-kt423g-nvme-20261204-150420-76830/boot.log`
(`ok 1..8`, `not ok 9` PANIC, thiếu `# fs: mount ok medium=nvme`). **Việc còn lại (khung 19:00, 1 slot):**
(1) sửa `Task.blocked`/`apply_ipc_return`/`turn()` cho trường hợp tiến trình nhận nạp trễ; (2) chạy lại
`bash v2/test/boot/nvme.sh --fs` **không** `--no-build` ⇒ kỳ vọng `ok 1..27`; (3) merge + T2. Không nới
hằng nào; `MAX_MAPPINGS=64` đã đo đỉnh 64 khi namesrv nạp sớm ⇒ giữ nạp trễ.
**CẬP NHẬT 2026-12-04 18:15 JST (Lead, thay quyền Agent 0) — `KT-428` DONE:** merge `28bed4af`
(bundle cap `D2-283`, thread spawn thật, `fs.vidl` client, clock/alloc); bằng chứng ứng viên `b60b9ce3`:
T2 `84/84`, soak 7/7, mutants `39/39 KILLED`, L1-full 400k PASS, runner `vishell.sh` 4 boot 30/30 TAP,
host `vifast-u1b-std` **53 ca**. Báo cáo `reports/KT-428-nghiem-thu.md`. Phần server `fs.vidl` trong
`fs_qemu` + tổng quát hoá bundle cap ⇒ **`KT-429`** (mở `READY`, khung 19:00).
**APPROVED 2026-12-04 (thay quyền Agent 0) — `KT-429` mở `READY` (`D2-286`)**, khung phát triển
`19:00 JST` cùng `KT-425` (vá PANIC), `KT-426`, `KT-427`. Không đổi 80 task Đại tu (đã `80/80 DONE`);
`KT-429` là **nối tiếp**, đóng nốt `D2-283` #2 + tổng quát hoá bundle cap.
**CẬP NHẬT 2026-12-04 19:35 JST (Lead, thay quyền Agent 0) — `KT-425` DONE, mở `KT-430`:**
merge `d946e367`; `nvme.sh --fs` **27/27**, `vishell.sh` **30/30**, host test 3 crate **123 ca**,
`v2 check` PASS; `MAX_MAPPINGS` không nới (đỉnh đo trong log). Nợ `RIGHT_GRANT` ⇒ `KT-430` (`READY`,
`D2-287`): chạm `vifast-core` **phải có duyệt riêng của Lead**.
**CẬP NHẬT 2026-12-04 19:45 JST (Lead, thay quyền Agent 0) — `KT-426` DONE:** merge `0c7f8d7d`.
Ghi chú trung thực: audit `KT-423f` báo "51 hàm" nhưng **script gốc không còn trong repo** ⇒ agent đo lại
theo định nghĩa "0 caller ngoài crate" và ra **509**; đã xử lý: **xoá 105** (104 def + cascade), **hạ
`pub(crate)` 101**, **giữ `pub` 303 có lý do từng nhóm** (re-export, asm primitive, test dùng, API 2 arch).
`cargo check` 3 kbin EXIT=0 (ma trận 12 cấu hình, 0 cảnh báo mới), host test **612 passed**, `v2 check` PASS.
Không chạm `vifast-core`/`user`/`spec`. Danh sách tên đã xoá/hạ nằm trong báo cáo agent (dùng để soát xung
đột khi merge các nhánh còn lại).
**CẬP NHẬT 2026-12-04 21:10 JST (Lead, thay quyền Agent 0) — `KT-429` + `KT-427` DONE:**
- `KT-429` (`aede3b91`, giải xung đột theo hướng **namesrv thật** của `KT-425`): `fs.vidl` server thật
  trong `fs_qemu` (NBSend/NBRecv **có hạn**, đúng hợp đồng dây), bundle cap **mọi** ảnh `exec` (ô 50/49,
  tái dùng object), bù trang bằng `ecam_unmap` + `procsrv` 3 trang ⇒ **không nới `MAX_MAPPINGS`**.
  Sau merge: `nvme.sh --fs` **27/27**, `vishell.sh` **32/32**, `v2 check` PASS.
- `KT-427` (`4d2fa5de`): tái neo `mut-df-round-up` (fssrv::statfs) + `mut-net-one-caller`
  (netsrv::open), 2 suite host mới; `mutants --all` **41/41 KILLED**, `lint covered=60 declarations=60`.
- `KT-426` (`0c7f8d7d`) + `KT-427` + `KT-429` đã merge; **T2 `84/84` @`4d2fa5de`**.
- Còn **`KT-430`** (grant cap qua IPC) `READY` — chạm `vifast-core`, cần Lead duyệt riêng trước khi mở.
**CẬP NHẬT 2026-12-05 11:20 JST (Lead, thay quyền Agent 0) — `KT-430` DONE + mở `KT-432`..`KT-435`:**
`KT-430` chốt trên `183c911a` với đủ bộ nặng (ktest 9/9, T2 84/84, mutants 41/41, soak 7/7, L1-full 400k,
Miri 7572 s — `D2-293`). `repro-check --arch` **3/3 PASS** (byte-reproducible) + ca âm `--negative` đỏ đúng;
log `JOURNAL/kt430-2026-12-05/repro-{arch,negative}.log`. Mở 4 task nối tiếp `D2-294`: `KT-432` (parity
a64/x64), `KT-433` (user pager + mapping), `KT-434` (thread join, khung 13:00), `KT-435` (terminal GPU).
**CẬP NHẬT 2026-12-05 11:25 JST (Agent 0, thay quyền) — TÁCH `KT-432` thành 3 mốc (`D2-296`):**
khảo sát cho thấy `aarch64`/`x86_64` **chưa có** `exec`/nạp ELF user (chỉ có trang EL0 test cố định
`umode.rs`/`k5user.rs`) ⇒ "parity" không thể gói trong 2,5 h. Tách: `KT-432a` (a64 ELF+EL0+3 syscall),
`KT-432b` (x64 như trên), `KT-432c` (một dịch vụ U-mode thật mỗi arch, `BLOCKED` chờ 2 mốc 1). Cuối tuần
= toàn bộ là khung thấp điểm (`D2-256`) ⇒ mở 3 slot song song ngay (`KT-434`, `KT-432a`, `KT-435`), giữ
slot 4 cho Lead chạy cổng.
