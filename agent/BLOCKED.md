# BLOCKED — các mục đang chặn & nợ K6 còn mở

> Các mục đã đóng trước đợt dọn lưu tại tag `docs-archive-2026-12` và `docs-archive-2026-12-18`.

## 1. Task đang `BLOCKED`

| Mã | Trạng thái | Lý do / điều kiện mở lại |
|---|---|---|
| **KT-732** *(Q-11A hotplug PCIe)* | BLOCKED | QEMU 11.1.3 không lộ ECAM cho `device_add` và `pci_wire.rs` vượt trần R1 1.500 dòng; đã revert sạch khỏi `main` (`D2-370`), giữ nhánh `task/q11-hotplug` |

`KT-848` giữ ở U6, **chưa có trong `QUEUE`** cho tới khi có phần cứng/log máy x86 K5′. Trong backlog
**v0.1** (`D2-387`..`D2-395`, bản **v0.1.3**), **41 task** (`KT-855..KT-892`, gồm `865b/866b/880b`):
**36 DONE, 2 READY (`KT-873`/`KT-880b`), 0 REVIEW, 3 BLOCKED** (`KT-874`/`KT-875`/`KT-876`); toàn sổ
**134 hàng — 128 DONE, 2 READY, 0 REVIEW, 4 BLOCKED (gồm `KT-732`)**. `KT-732` là task BLOCKED tồn
đọng duy nhất ngoài backlog v0.1. **M1 ĐẠT**; `KT-880` DONE (IME Telex/VNI native Terminal/Editor;
`Alt+I`; host 11/11; QEMU 21/21; `desktop-sync` 16/16 sau sửa marker idle; ELF 126/160 nhánh);
`KT-872` DONE (app ngoài process riêng `app-rig-kt872*`; SDK Elm + app_bridge; normal 35/35, fault
31/31; app-rig 18/18+19/19; check 183718 ms merge; ELF merge **129/160**). **T2 118/118 PASS
`@db22f0849`** (lần 2; lần 1 đỏ oan `static_host` T-INFRA flake; inputs `adc3f46fba33a29b`,
kernel-inputs `8d1e70a23d5e50a6`, count=760). **Nightly --core/soak đợt 4 hoãn về KT-875** (release;
T2 + harness/check đã xanh). Trước đó KT-867/870/889 T2 `@8a0d0d4dd` + nightly core 3/3 `@7437dfcb0`.
**READY**: `KT-873` (Files/Processes/Editor/Notes trên SDK; thư mục con, create/rename, editor ≥4 KiB,
audit Local save, IME Editor), `KT-880b` (native TextField + Web boundary); `KT-874` chờ
`KT-865b/866b/873/880b`; `KT-875` chờ `KT-858/861/863/867/868/872/874/881/880b`; `KT-876` chờ `KT-875`.
Nợ mở: ảnh gộp IME+app chưa vừa heap termsrv 64 KiB (stub ZST + tắt self-test ở ảnh kt872);
freelist KT-862 phiên 2; app heap 96 KiB; policy Agent +`go`/`sleep`; `STACK_PAGES=6` rig app;
Password/URL/Number chỉ service+host (chưa có ô UI native); chưa lưu log đỏ-trước host KT-880;
`--fault`/harness mới ngoài T2; `dm18-idle` xác nhận qua T2 sau sửa marker idle.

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
| `DEBT-1` | `KT-884` | Processes dùng mã state `0..10` thay vì tên đọc được (để giữ 96/96) | Trả ở **`KT-873`** (sau `KT-888`) |
| `DEBT-2` | `KT-882` | Evidence RNG (χ²/histogram) tách sang `product-rng` | Cố định ở `product-rng` (ranh giới v0.1) |
| `DEBT-3` | `KT-858` | `aarch64`/`x86_64` chưa chuyển idle/wfi mới | **M5 / v0.2** (theo luật N7) |
| `DEBT-4` | `KT-858` | Mission `product-all` (`StaticStore`) chưa `wfi` | **M5** (hoặc khi có DM Mission) |
| `DEBT-5` | `KT-868` | Thiếu `TX-data` RTO / TCP `linger` (mới SYN+ACK/FIN) | **M5 / v0.2** (trừ khi KT-861/867 lộ lỗi) |
| `DEBT-6` | `KT-885` | ViFastKey chỉ đạt ngân sách `riscv64` (`aarch64` +13,6 trang) | **M5 / v0.2** (v0.1 riscv64) |
| `DEBT-7` | `KT-882/884` | `termsrv_qemu.rs` ~2.870 dòng monolith (ngoài R1) | Nội bộ qua `KT-890` / tách ELF ở **v0.2** |
| `DEBT-8` | `KT-867` | TLS edge ngoài `termsrv_desktop.elf` (caveat local dev nếu host proxy) | Ghi rõ threat model v0.1 / **v0.2** |
| `DEBT-9` | `KT-887` + T2 `attempt4` | Stack boot kernel chỉ 64 KiB (dư 9.840 B trước `DM-21`; 160 trang cần thêm 9.984 B); spawn harness flaky `caps` 203/202 | **`D2-395` chọn `A2→A1`**, `KT-891`/`KT-892`; spawn đã định vị + sửa **`KT-893`** (cap `Frame` cửa sổ nhận termsrv ngoài phạm vi spawn; `spawn_caps` + đồng bộ wait/reap; T2 pass2 118/118 + nightly core 3/3) |
| `DEBT-10` | `KT-887` | `exec_bytes_with_stack` kiểm mapping bằng `GENERAL_MAX_MAPPINGS=4096` thay vì `mappings_cap()` runtime (1024) | `KT-888`/follow-up; hiện 204/1024, chưa chạm |
| `DEBT-11` | `KT-887`/planner | Heap termsrv 64 KiB (16 trang) nằm trong `.bss` (`rt_heap_64k`); hướng C không chọn (cần DM map + vẫn 104..122/96 nếu cap 96) | **v0.2** (chỉ nếu cần thêm trang; DM riêng) |
| `DEBT-12` | `KT-861` | Web Terminal thiếu action `run` (chỉ `set_value`); modal Confirm cần render mark mới hiện | **KT-888** (guest đang đóng băng `.rodata` 89 B); harness 17/17 vẫn chứng minh phần thật đang có |
| `DEBT-13` | `KT-890` | Tách `termsrv_qemu/` dùng `--remap-path-prefix` tới path ảo (`tq/*`, `termsrv_qemu.rs`) để giữ `.rodata` 89 B; thêm panic site mới có thể tràn trang; sha ELF đổi do thứ tự module/line (size/ABI giữ) | Gỡ remap khi `KT-888` mở 160 trang; T2 sau KT-892 xác nhận; không thêm file có panic site vào termsrv trước đó |
| `DEBT-14` | `KT-893` | `procsrv wait <pid>` trả mã exit cũ khi pid tái dùng trước khi entry cũ bị xoá; `spawn.sh` đã đồng bộ `spawn #8` nhưng sản phẩm chưa xoá entry cũ lúc spawn | Nợ công khai hậu v0.1.0; mở task khi có nhu cầu/ABI; chi tiết `kt893-spawn-caps-20261221.md` §5 |
