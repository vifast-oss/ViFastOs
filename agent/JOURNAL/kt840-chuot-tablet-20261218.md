# KT-840 — Chuột `virtio-tablet` + desktop 3 panel 0-heap (2026-12-18)

Trạng thái: **DONE** — commit mã `c38ee33d` (nhánh `main`); T2 `gate --fast` **PASS 108/108**
(`registered=108 ran=108 skipped=0 failed=0`, 1120507 ms, `build-inputs=6849f9175532e4cd`,
`kernel-inputs=e35dbd61a59f9645`, `dirty=0`); task QUEUE `KT-840` (U4-2, `DM-15`); **0 sửa `spec/`**.

## 1. Phạm vi thực tế rộng hơn dòng QUEUE (và vì sao)

Khi bắt tay vào `KT-840`, kiểm mã phát hiện:

1. `render_desktop_full()` trong `termsrv_qemu.rs` **chưa từng được gọi** — màn hình QEMU còn
   đường terminal-only `term.render`; nếu chỉ thêm chuột thì click vào desktop không có gì để
   bấm. ⇒ `KT-840` phải làm luôn **màn hình desktop 3 panel thật**.
2. Renderer host `render_desktop` (gpusrv) cấp phát `Vec`/`String` mỗi khung (`nodes()` clone
   cả cây, `panel_item_ids`, `wrap`, `format!`) ⇒ trên bump heap 64 KiB của U-mode sẽ cạn sau
   vài chục khung. ⇒ thêm `render_desktop_static` **0 cấp phát** (stack `ClipBuf`, `NodeView`
   mượn cây `TreeStore` qua `Gateway::tree()`), test so **từng byte** với `render_desktop`.
3. Cây `uigw` lúc đó không khớp mô hình 3 panel: Terminal là con trực tiếp của Root; Window
   Files/Processes rỗng (renderer không có panel nào để vẽ Terminal). ⇒ sửa
   `DesktopBackend::init`: `Window("Terminal")` bọc Terminal; Window Files/Processes giữ.
4. `virtio-tablet-pci` trùng device id (`0x1012/0x1052`) với bàn phím ⇒ kernel `discover` luôn
   chọn bàn phím. ⇒ thêm `PciPolicy.skip`, nhận function khớp thứ `skip+1`; BAR tablet gán
   **trong cùng leaf Input + 64 KiB** (dùng lại Frame 2 MiB slot 40, không thêm leaf/mapping),
   chỉ thêm Frame DMA 4 KiB slot 44; class tablet QEMU là `09:80` (Input/Other) nên
   `find_other` so **lớp** `0x09` (bàn phím `09:00`).
5. `hit_test` dùng chung hình học với renderer (`UiHit::{Panel,Item,ConfirmAccept,ConfirmCancel}`);
   Confirm 360×112 nửa trái=OK/nửa phải=Cancel, modal nuốt click ngoài dialog.

## 2. Tệp chính

- `user/gpusrv/src/render.rs`: `render_desktop_static`, `hit_test`, `UiHit`, `NodeView`,
  `ClipBuf`, con trỏ `draw_pointer` 9×9; `DesktopState.pointer`.
- `user/gpusrv/tests/render.rs`: 4 test `kt840_*` (so từng byte static↔reference nhiều trạng
  thái + cây lớn + adapter `BTreeMap`; con trỏ; hit_test panel/item/confirm).
- `user/programs/termsrv_qemu.rs`: màn hình desktop (thay terminal-only `term.render`);
  tablet thứ hai (`find_other` → `bind_bar` với `Claimed` bàn phím, DMA ô 44); `poll_tablet`,
  `on_click`, `handle_ui_key`/`apply_ui_action` dùng chung cho phím & chuột; vẽ lại khung sau
  phím UI; `panel_counts = [0, file_count, 0]` (Processes rỗng); `desktop=1 … tablet=<0|1>`.
- `user/inputsrv/src/dev.rs`: `find_other(ecam, scan, except)` — function input kế tiếp, bỏ
  bàn phím, so lớp `0x09` (tablet `09:80`).
- `user/uigw/src/lib.rs`: cây 3 Window (Terminal trong Window Terminal); `GuestDesktop::tree()`.
- `lib/vifast-gateway-core/src/store.rs`: `TreeStore::iter()` mượn.
- `lib/vifast-virtio/src/input.rs`: `ABS_X/Y`, `BTN_LEFT`, `PointerEvent`, `PointerState`
  (`feed`, `scale_abs`, `position`) + test `kt840_pointer_*`.
- Kernel: `PciPolicy.skip` (`pci_wire.rs`); `init_input_tablet` + `TABLET_BAR_OFFSET = 0x1_0000`
  (riscv64; aarch64 `skip: 0`); `proc_input::open_tablet`; `TABLET_DMA_FRAME_PA = 0x8580_0000`
  (`proc_gpu.rs`), `TABLET_DMA_SLOT = 44` (`proc_termsrv.rs`); test `discover_skip_*`.
- Harness: `test/boot/desktop_ppm.py` (mới — bảng màu UI đóng 9 màu, 3 panel, focus, chữ,
  status, dialog; `--confirm`), `test/boot/desktop-mouse.sh` (mới — QMP `input-send-event`:
  click mục Files, Ret mở Confirm, click OK, click panel Terminal, 2 ảnh PPM + ca âm vắng
  tablet), `test/boot/lib/qmp-input.py` (mới), `test/boot/desktop.sh` (dùng `desktop_ppm.py`).
- Cổng: `gate --fast` thêm bước **68** `QEMU desktop mouse (KT-840)` (làn `sau6`, T2-only);
  `consts.sh`: `GATE_FAST_EXTRA_EXPECTED 48→49`, `T2_ONLY_STEPS_EXPECTED 29→30`, T2 **108** bước.
  (Lượt T2 đầu tiên của commit này đỏ ở `trùng id lane_step:95` vì 95 thuộc `check` — K6R-01;
  đã sửa sang id 68 và amend commit trước khi chạy T2.)

## 3. Heap (số đo từ log QEMU)

| Kịch bản | ready | steady |
|---|---|---|
| `desktop.sh` (không tablet; 2 tệp) | `15200/65536` | — |
| `desktop-mouse.sh` (có tablet) | `15200/65536` | — |
| `desktop-sync.sh` (3 tệp, 20 chu kỳ) | `15776/65536` | `50814/65536` (seq=32; ổn định seq 21..32) |

- Nền trước KT-840 (`desktop.sh` trên ảnh `63594184`): `ready heap=15184/65536` ⇒ tree/Wrapper
  chỉ thêm 16 B; renderer tĩnh **0 B** mỗi khung (test so pixel; không có `Vec/String` trên
  đường vẽ); tablet `Box` không đổi ready heap (15200 cả hai).
- **Đã bỏ 2 mục demo Processes** (`shell`/`termsrv`): thêm 2 nút ListItem làm cây ≥9 nút ⇒
  ready heap `23392` (+8192) và `desktop-sync` steady `59006` — vượt ngưỡng `< 56 KiB` mà
  KT-842 cần. Nên Window Processes rỗng như trước KT-840; ghi nợ (process list thật sau này,
  cần hạ đệm gateway trước khi thêm).
- `desktop-sync` steady `50814/65536` < `56 KiB` (`57344`) ⇒ tiêu chí dừng của `KT-842` đã có
  chỗ (đo trên cây `c38ee33d`).

## 4. Bằng chứng đỏ (K7/`D2-05`)

- Ảnh cũ `63594184` + `desktop.sh` mới: **1/15 đỏ** (`not ok 10 … desktop_ppm.py`); ảnh cũ
  terminal-only nền đen ⇒ `desktop_ppm.py` báo `not ok 2 - desktop_ppm: màu lạ: [(0, 0, 0)]`
  + 10 kiểm đỏ (log `/tmp/kt840-base-desktop/desktop-ppm.log`).
- Ảnh cũ `63594184` + `desktop-mouse.sh`: **15/15 đỏ** (`not ok 1 kernel gán BAR tablet …`;
  `# desktop-mouse.sh: 15/15 ca đỏ`).
- Kernel: tiêm lỗi `matched == policy.skip` → `matched == 0` trong `pci_wire::discover`:
  `test discover_skip_chon_thiet_bi_input_thu_hai ... FAILED` +
  `test result: FAILED. 30 passed; 1 failed` — đã khôi phục (chạy lại xanh 31/31).
- Host tests `PointerState`/`hit_test`/`render_desktop_static`: API mới (đỏ-bằng-compile trên mã
  cũ); pixel static↔reference so trong test (16/16).

## 5. Cổng / kiểm

- **T2 `./bin/vifast gate --fast` PASS** trên `c38ee33d`, cây sạch (`dirty=0 untracked=0`):
  `# gate-steps registered=108 ran=108 skipped=0 failed=0`; `# step-time-total 1120507 ms TỔNG
  gate --fast (T2)`; `v2 gate --fast: PASS (gen-check ON từ KT-05; L1 sim 1.000 seed)`;
  `# measure-key: commit=c38ee33db86b0ac1d7528a34cc5d8bd6624ad49b build-inputs=6849f9175532e4cd
  kernel-inputs=e35dbd61a59f9645 dirty=0 untracked=0 toolchain=1.100.0 seeds=1000`.
  Trong T2: `QEMU desktop termsrv (KT-829) 43404 ms`, `QEMU desktop sync (KT-831) 92787 ms`,
  `QEMU desktop mouse (KT-840) 36119 ms`, `QEMU audit persist (KT-742) 35116 ms` — đều OK.
  Embedded `v2 check: PASS (L1 chạy trong gate --fast)`.
- **T2 lượt đầu (cùng commit `c38ee33d`, cây sạch) FAIL** ở `QEMU desktop sync (KT-831)`
  (289673 ms, `not ok 1 - boot-desktop-ready`, `boot_desktop=0 ready_ok=0`). Phân loại:
  **tranh chấp ảnh `kernel/target/.../vifast-kbin-riscv64` giữa các làn của T2** — `serial.log`
  của bước này là boot của ảnh **product-general** (dòng `# product load: … shell=[0x40003096,
  0x4000a000) … segs=2` khác ảnh desktop `shell=[0x40003234,0x4000d000) … segs=3`, có
  `# product pci: probe_turns=1 probe_stop=exit`), dù `image-build.log` của bước ghi
  `Finished release profile … in 33.72s` sau `Blocking waiting for file lock on build directory`.
  Đã giữ log (`/tmp/kt840-t2-fail-sync/`); chạy lại **1 lần** đúng quy tắc D2-07 (`dirty=0`,
  không chạy gì khác song song) ⇒ PASS 108/108 như trên. Đây là nợ hạ tầng **có sẵn** (các làn
  QEMU dùng chung một đường dẫn image; nên cấp `CARGO_TARGET_DIR` riêng cho từng bước hoặc
  tuần tự hoá build+QEMU) — không phải lỗi mã KT-840.
- Host tests (đo trên `c38ee33d`, `/tmp/vifast-host` + `/tmp/vifast-khost`):
  gpusrv render **16/16**; vifast-virtio input **40/40**; gateway-core **46** test qua 8 binary
  (10+14+5+2+4+3+8+0); uigw **14/14**; inputsrv **15/15**; kernel `pci_mmio64_window` **31/31**.
- QEMU: `desktop.sh` **15/15**; `desktop-mouse.sh` **15/15**; `desktop-sync.sh` **16/16**;
  `audit-persist.sh` **10/10** (cả 4 đã chạy trong T2; `desktop-sync` heap ở trên).
- `check` (trước khi sửa id bước 95→68, chỉ tệp `bin/lib/gate.sh`): rc=0, 195536 ms; T2 chạy
  `check` trên `c38ee33d` PASS (dòng `v2 check: PASS` trong log T2).

## 6. Giới hạn / nợ

- Processes rỗng trên ảnh desktop (bỏ 2 mục demo vì heap). Muốn process list thật: giảm đệm
  gateway trước (cây ≥9 nút ⇒ `Vec` đệm 8→16 ô = +8.192 B) rồi thêm node.
- Tablet chỉ đường QEMU `virt` + `product-desktop`; chưa có chuột phải/cuộn/kéo; toạ độ tuyệt
  đối 640×480 (`PointerState::scale_abs`); con trỏ chỉ hiện từ sự kiện tablet đầu tiên.
- `render_desktop_static` vẽ cùng tập nút với `render_desktop` (test so byte khớp); thêm control
  mới phải cập nhật cả 3 (render, static, hit_test).
- `find_other` quét bus/dev/func theo `vifast_pcidrv::SCAN`; tablet ngoài dải/không lớp `09` ⇒
  fail-soft (desktop=1, tablet=0).
- T2 lượt đầu gặp race image giữa các làn (xem §5) — nợ hạ tầng cổng, không phải KT-840.
- Worktree tạm `wt-kt840base` (detached `63594184`) đã dùng cho bằng chứng đỏ; cần dọn cùng các
  worktree cũ khác khi chốt sổ.
