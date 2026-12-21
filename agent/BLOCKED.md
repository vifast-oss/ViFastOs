# BLOCKED — các mục đang chặn & nợ K6 còn mở

> Các mục đã đóng trước đợt dọn lưu tại tag `docs-archive-2026-12` và `docs-archive-2026-12-18`.

## 1. Task đang `BLOCKED`

| Mã | Trạng thái | Lý do / điều kiện mở lại |
|---|---|---|
| **KT-732** *(Q-11A hotplug PCIe)* | BLOCKED | QEMU 11.1.3 không lộ ECAM cho `device_add` và `pci_wire.rs` vượt trần R1 1.500 dòng; đã revert sạch khỏi `main` (`D2-370`), giữ nhánh `task/q11-hotplug` |

`KT-848` giữ ở U6, **chưa có trong `QUEUE`** cho tới khi có phần cứng/log máy x86 K5′. Trong backlog
**v0.1** (`D2-387`..`D2-395`, bản **v0.1.3**), **41 task** (`KT-855..KT-892`, gồm `865b/866b/880b`):
**41 DONE, 0 READY, 0 REVIEW, 0 BLOCKED**; toàn sổ **142 hàng — 141 DONE, 0 READY, 0 REVIEW,
1 BLOCKED** (`KT-732`, ngoài v0.1). `KT-732` là task BLOCKED tồn đọng duy nhất ngoài backlog v0.1.
**M0–M4 ĐẠT**; **M5** báo cáo `KT-876` DONE (ViScript host-only / guest No-Go, 0 code sản phẩm).
Hậu v0.1.0 `KT-893` (spawn caps) + `KT-894` (TLB `timeouts=1`) + `KT-895` (tên state Processes,
trả `DEBT-1`) + `KT-896` (`Invoke open` lặp phát `Upsert`, trả `DEBT-16`) + `KT-897` (bỏ đỉnh heap
render Processes) + `KT-898` (host test `agent_follow`/T0 lint) + `KT-899` (Web Terminal `run`) +
`KT-900` (modal Confirm vẽ ngay, trả nốt `DEBT-12`) DONE; chi tiết bằng chứng/cổng theo
dõi ở [`STATE.md`](STATE.md) và [`QUEUE.md`](QUEUE.md). Nợ mở chính: `procsrv wait` mã cũ khi pid
tái dùng (`DEBT-14`), freelist KT-862 phiên 2, ảnh gộp IME+app chưa
vừa heap termsrv 64 KiB, chưa có harness QEMU `kt873-*`, Password/URL/Number chưa có ô native,
Web chưa gửi `Surrounding`; ảnh `app-rig-kt872` dùng stub IME ZST; drain IPI các nền khác chưa soi
sau KT-894.

## 2. Nợ K6 còn `MỘT PHẦN` (xem [`JOURNAL/K6-EVIDENCE-CURRENT.md`](JOURNAL/K6-EVIDENCE-CURRENT.md))

| Mã | Trạng thái | Việc tối thiểu để khép |
|---|---|---|
| **N1** | MỘT PHẦN | Treo x86 sau `shell>` đã chứng minh ở mức mô hình; xác nhận phần cứng vật lý thuộc **K5′**. |
| **N3** | MỘT PHẦN | Ledger giao đúng một lần đã ĐẠT trên `product-pager` (`KT-713`), nhưng vế đỏ-cũ trên ảnh v1 không tái hiện (`KT-720`). |

**Đã đóng**: **G4** — soak 7/7 `@8be1286b` (`KT-817`); neo U4 soak 7/7 `@03b4b7f6`; neo U5 soak 7/7 `@f794143f`.
`K6` còn **2** dòng `MỘT PHẦN` (`N1`, `N3`).

## 3. Nợ kỹ thuật v0.1.3 (`DEBT`)

| Mã | Nguồn | Nội dung | Mốc trả / trạng thái |
|---|---|---|---|
| `DEBT-1` | `KT-884` | Processes dùng mã state `0..10` thay vì tên đọc được (để giữ 96/96) | **Đã trả ở `KT-895` (2026-12-21)**: nhãn production dùng tên (`format_proc_label` → `proc_state_name`), test host + regex kt861/kt872/kt884 cập nhật; ELF 124/160; chi tiết `kt895-process-states-20261221.md` |
| `DEBT-2` | `KT-882` | Evidence RNG (χ²/histogram) tách sang `product-rng` | Cố định ở `product-rng` (ranh giới v0.1) |
| `DEBT-3` | `KT-858` | `aarch64`/`x86_64` chưa chuyển idle/wfi mới | **M5 / v0.2** (theo luật N7) |
| `DEBT-4` | `KT-858` | Mission `product-all` (`StaticStore`) chưa `wfi` | **M5** (hoặc khi có DM Mission) |
| `DEBT-5` | `KT-868` | Thiếu `TX-data` RTO / TCP `linger` (mới SYN+ACK/FIN) | **M5 / v0.2** (trừ khi KT-861/867 lộ lỗi) |
| `DEBT-6` | `KT-885` | ViFastKey chỉ đạt ngân sách `riscv64` (`aarch64` +13,6 trang) | **M5 / v0.2** (v0.1 riscv64) |
| `DEBT-7` | `KT-882/884` | `termsrv_qemu.rs` ~2.870 dòng monolith (ngoài R1) | Nội bộ qua `KT-890` / tách ELF ở **v0.2** |
| `DEBT-8` | `KT-867` | TLS edge ngoài `termsrv_desktop.elf` (caveat local dev nếu host proxy) | Ghi rõ threat model v0.1 / **v0.2** |
| `DEBT-9` | `KT-887` + T2 `attempt4` | Stack boot kernel chỉ 64 KiB (dư 9.840 B trước `DM-21`; 160 trang cần thêm 9.984 B); spawn harness flaky `caps` 203/202; TLB `timeouts=1` flake | **`D2-395` chọn `A2→A1`**, `KT-891`/`KT-892`; spawn đã định vị + sửa **`KT-893`** (cap `Frame` cửa sổ nhận termsrv ngoài phạm vi spawn; `spawn_caps` + đồng bộ wait/reap; T2 pass2 118/118 + nightly core 3/3); TLB đã định vị + sửa **`KT-894`** (timer S-mode chen giữa tiêu kind `TlbFlush` và `ACKED`; `IrqGuard` giữ `SIE=0` suốt `drain_hart_current`; T2 pass1 118/118 + nightly core 3/3 + soak 7/7) |
| `DEBT-10` | `KT-887` | `exec_bytes_with_stack` kiểm mapping bằng `GENERAL_MAX_MAPPINGS=4096` thay vì `mappings_cap()` runtime (1024) | `KT-888`/follow-up; hiện 204/1024, chưa chạm |
| `DEBT-11` | `KT-887`/planner | Heap termsrv 64 KiB (16 trang) nằm trong `.bss` (`rt_heap_64k`); hướng C không chọn (cần DM map + vẫn 104..122/96 nếu cap 96) | **v0.2** (chỉ nếu cần thêm trang; DM riêng) |
| `DEBT-12` | `KT-861` | Modal Confirm native cần render mark mới hiện (phần Web Terminal `run` đã trả ở `KT-899`) | **Đã trả hoàn toàn ở `KT-899` + `KT-900` (2026-12-22)**: `run` → `DesktopBackend` → `TermSrv::push_input`; `after_ws_feed` `render_now` + marker `desktop: confirm=open` khi phiếu Web mở; `kt861` check6/check7 (17/17, heap 36320/65536, ELF 124/160); T2 118/118 @`5cbb511f3`; chi tiết `kt899-web-terminal-run-20261221.md`, `kt900-confirm-modal-render-20261222.md` |
| `DEBT-13` | `KT-890` | Tách `termsrv_qemu/` dùng `--remap-path-prefix` tới path ảo (`tq/*`, `termsrv_qemu.rs`) để giữ `.rodata` 89 B; thêm panic site mới có thể tràn trang; sha ELF đổi do thứ tự module/line (size/ABI giữ) | Gỡ remap khi `KT-888` mở 160 trang; T2 sau KT-892 xác nhận; không thêm file có panic site vào termsrv trước đó |
| `DEBT-14` | `KT-893` | `procsrv wait <pid>` trả mã exit cũ khi pid tái dùng trước khi entry cũ bị xoá; `spawn.sh` đã đồng bộ `spawn #8` nhưng sản phẩm chưa xoá entry cũ lúc spawn | Nợ công khai hậu v0.1.0; mở task khi có nhu cầu/ABI; chi tiết `kt893-spawn-caps-20261221.md` §5 |
| `DEBT-15` | `KT-894` | Guard `SIE=0` trong `drain_hart_current` mới áp cho riscv64; đường drain/timer/IPI tương ứng của aarch64/x86_64 chưa được soi/đo flake TLB | Nợ công khai hậu v0.1.0; **tái diễn** `product-smp` smp8 `timeouts=1` ở T2 pass1 KT-900 (2026-12-22; T2 pass2/pass3 xanh, smp1/2/4 xanh) ⇒ cửa sổ hiếm phía riscv64 còn; cần task riêng nếu tái diễn; chi tiết `kt894-tlb-drain-20261221.md` §5 + `kt900-confirm-modal-render-20261222.md` §3 |
| `DEBT-16` | `KT-895` | `kt861-web-parity` check12 `static-host-off-ws-alive` đỏ trên base main `157dc9112` (không chứa KT-895): sau `KT-873` Elm keyed diff, mở lại `notes.txt` là no-op nên không phát `Upsert` notes; kèm 1 lượt heap OOM thoáng qua (`alloc fail size=1560 used=50064/65536`) | **Đã trả ở `KT-896` (2026-12-21)**: `Invoke open` lặp phát `Upsert` (`notify_file_open` + so version), không sửa harness; `kt861` 17/17 (check12), host 44+34, kt884 15/15, kt872 35/35+31/31; chi tiết `kt896-open-upsert-20261221.md` |
