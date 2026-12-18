# KT-843 (`DM-06`) — Generation counter `fssrv` + append `fs.vidl` method 10 (2026-12-18)

Trạng thái: merge `83622f6c` (nhánh `task/kt-843`, HEAD `33ce5795`); **T2 `113/113` `@1fb96a5f`** (bước mới id **115** `QEMU files generation watch (KT-843)` 49844 ms); **nightly core + soak PASS (chốt U4)**.
Task QUEUE: `KT-843` (U4-4, `DM-06`); **APPROVED `5f75ffc2`** cho append 1 method chỉ đọc
`method generation` (`returns u64`, id 10) cuối `spec/protocols/fs.vidl`; 0 chạm `kernel/`.

## 1. Thay đổi (15 tệp, +1338/−33)

- `spec/protocols/fs.vidl` (+7): append cuối, giữ `version 1` + 10 method id 0..9 nguyên văn:
  ```
  # client -> fssrv: đọc bộ đếm thế hệ cây tệp trong bộ nhớ của FsServer (chỉ đọc, không đột biến).
  # Tăng +1 sau mỗi đột biến thành công (open tạo tệp, write tạo/ghi, mkdir, unlink, rename, link,
  # truncate) — TRỪ ghi `/audit.log` (kênh audit nội bộ, ẩn khỏi Files). Trả `u64` trực tiếp (không
  # `status | value << 8` như 10 method cũ). Dùng để UI poll thưa (DM-06).
  method generation
    returns u64
  ```
  `./bin/vifast-idl gen` + `--check` PASS; chỉ `lib/vifast-idl/src/generated_fs.rs` đổi
  (`METHOD_GENERATION = 10`, `METHOD_COUNT = 11`, `encode/decode_generation_reply -> Option<u64>`);
  client dùng `decode_generation_reply` (arity=0 nên `decode_reply` tổng quát từ chối reply len=1).
- `user/fssrv/src/{server,wire}.rs` + `tests/fs.rs`: `FsServer::root_gen: u64` khởi tạo 1; +1 sau
  mỗi đột biến **thành công** (`open` tạo mới, `write` có byte, `mkdir` tạo mới, `unlink`,
  `rename`, `link`); **không** tăng khi ghi `/audit.log` (đánh dấu `Slot.audit` lúc `open`);
  `wire::handle` nhánh method 10 trả `root_gen`; test `kt843_generation_counter_tang_dung_dot_bien_va_tru_audit`,
  `kt843_method_generation_qua_wire_va_tang_sau_dot_bien`.
- `lib/vifast-gateway-core/src/{fs.rs,gateway.rs}`: `FsVidl::generation()` default `None`;
  `FilesService::generation()`; `Gateway` có đường backend sửa cây dưới gateway.
- `user/uigw/src/{files_fs.rs,lib.rs}`: `DesktopFs::generation()` default `None`; `ServiceDesktopFs`
  gọi method mới; `MockFs` có counter; `GuestDesktop::poll_files_generation` refresh panel Files +
  phát `Upsert/Remove` cho Web **chỉ khi gen đổi**; refresh **tái dùng bộ đệm**
  (`list_root_into`/`list_dir_into`) ⇒ gen không đổi: **0 alloc, 0 refresh**; Editor save kiểm tệp
  còn tồn tại ⇒ `status=missing`, không panic (edge (c)).
- `user/programs/{termsrv_qemu.rs,fs_qemu.rs,termsrv_audit.rs}`: poll `generation()` mỗi **5 tick
  10 Hz = 500 ms** `[TK]` (`FILES_QUIET_TICKS`), 1 IPC/lần; gen bằng ⇒ không làm gì; gen đổi ⇒
  refresh + marker `# [UIGW] files refresh gen=<n> n=<k>`; sau sự kiện bàn phím **hoãn 5 tick**
  (tránh đầy 8 đệm `virtio-input` khi HMP giữ phím ⇒ mất phím, đã gặp với `editor.sh` 8/15);
  shell product-desktop đi đường **legacy** `FS_REQ`/`OP_*` nên bump generation tại
  `fs_qemu::Svc::request` sau `OP_WRITE`/`OP_TRUNC`/`OP_RM`/`OP_MV`/`OP_LN`/`OP_MKDIR` thành công
  (trừ `/audit.log`), nâng `FS_VIDL_MAX_LABEL` 9→10.
- `user/u1b-std/src/fs.rs`: mock `Request::Generation` (trả 0 — client không dùng watcher).
- `test/boot/fs-watch.sh` (mới, 424 dòng, 10 TAP, env `KT843_*`, `qemu_guard.sh`, target
  `target-task/kt843` riêng): boot; baseline 0 refresh; shell ghi đè `/hello.txt` **cùng độ dài
  15 B**; shell tạo `/watch.txt`; kiểm marker `files refresh`; poll thưa dừng tăng; ghi `/audit.log`
  không kích refresh; heap; không PANIC.

## 2. Đỏ-trước (D2-05)

- Ảnh `1cc49322` (trước sửa), `fs-watch.sh` **4/10 đỏ**: `not ok 4` (ghi đè cùng kích thước ⇒ không
  có refresh), `not ok 6` (tạo tệp mới ⇒ không có refresh), `not ok 7` (poll thưa 0→0),
  `not ok 8` (ghi `/audit.log` không kích refresh); log `/tmp/kt843-fs-watch-red`
  (`# fs-watch.sh: 4/10 ca đỏ`).
- Host test đỏ-trước: API/`root_gen` chưa có (compile-red trước khi thêm, sau đó xanh) — ghi rõ
  trong commit `c5d644e8`/`009b0a0d`.

## 3. Xanh

- Host: `vifast-idl` **13 passed**; `vifast-gateway-core` **47 passed** (10+14+5+3+4+3+8);
  `vifast-uigw-guest` **25 passed**; `vifast-fssrv` **21+20+2 passed**; `vifast-u1b-std`
  **67+4 passed**. Clippy `-D warnings`: root `vifast-idl`+`vifast-gateway-core --all-targets`
  xanh; user `uigw`+`fssrv --all-targets` xanh; `u1b-std --lib` xanh (còn 2 lint
  `useless_conversion` **có sẵn** ở test dòng 1703/1742 — không do KT-843; gate không lint test target).
- QEMU (ảnh build từ `33ce5795`, `target-task/kt843`): `fs-watch.sh` **10/10 xanh**
  (`# [UIGW] files refresh gen=3 n=2` sau ghi đè cùng size; `gen=5 n=3` sau tạo mới; audit seq 1→2
  **không** tăng refresh; heap ready **15632** → steady **28168** → cuối **33102/65536**; 0 PANIC);
  `editor.sh` **15/15** (heap 10 lần `19816→19816`, 0 B tăng; cuối `19816/65536`);
  `desktop-sync.sh` **16/16** (`heap=54910/65536` < 57344); `desktop-delete-persist.sh` **18/18**;
  `shell-ctrlc.sh` **6/6**; `desktop-mouse.sh` **15/15**; `desktop.sh` **15/15**.
- Cổng: `step_files_watch` + `lane_step sau6 115 "QEMU files generation watch (KT-843)"`;
  `GATE_FAST_EXTRA_EXPECTED 53→54`, `T2_ONLY_STEPS_EXPECTED 34→35`, T2 = **113** bước.
- **T2 `gate --fast` PASS `113/113` `@1fb96a5f`** (wall 1367228 ms, `build-inputs=2f2cdc30a2a45984`,
  `kernel-inputs=4309218872f78066`, `dirty=0`); id 115 **49844 ms** OK; `desktop sync` 95745 ms,
  `editor` 65582 ms, `desktop mouse` 36948 ms, `delete persist` 39161 ms, `shell Ctrl-C` 36430 ms.
  Lượt T2 đầu FAIL ở bước có sẵn `QEMU RTC + date (KT-723)` (boot-b thiếu `# shell: date …` — flake;
  chạy riêng bước 103 PASS 16001 ms; chạy lại 1 lượt theo D2-07 ⇒ PASS; log `/tmp/kt84-t2.out` đỏ /
  `/tmp/kt84-t2b.out` xanh). `nightly --core` **PASS 3/3 `@82eda38a`** (`nightly-20261218-063758-82eda38a`; dirty=0, inputs=`2f2cdc30a2a45984`; L1 557 s, Miri 753 s, đột biến 2851 s) + `nightly --soak` **PASS 7/7 `@03b4b7f6`** (`nightly-20261218-074746-03b4b7f6`; dirty=0; 165/351/505/500 s + 8/7/8 s; bước 7 `pmemsave-ring` PASS) — **U4 chốt**.
- **Sửa ngoài phạm vi trong lúc làm**: `check-test-teeth` đỏ `E_LET_UNDERSCORE` ở
  `user/fssrv/tests/fs.rs` (`let _ = server.readdir(…)`) ⇒ kiểm `ok_value(...)` + `assert!(>0)`; và
  `hub --desktop-relay` bỏ query `/ws?role=local` (`a3238a03`) để Web UI kết nối được (phát hiện khi
  làm demo web).

## 4. Giới hạn / nợ

- `GuestFs::generation` dùng `decode_generation_reply` (không dùng `decode_reply` tổng quát vì
  arity=0 của method 10).
- `vifast-u1b-std` MockFs nhánh `Generation` trả 0 (client không dùng watcher).
- Bump đường shell legacy nằm ở `fs_qemu::Svc::request` (shell product-desktop đi `FS_REQ`/`OP_*`);
  thêm đường legacy mới phải bump tương ứng.
- `/audit.log` được trừ ở cả `FsServer` (`Slot.audit`) và legacy.
- Web: relay `hub --desktop-relay` chỉ đồng bộ terminal hiện có (panel Files semantic chưa có item)
  — nợ KT-831/U5, không thuộc KT-843; watcher phía Native đã chạy, phía Gateway có Upsert.
- T2/nightly core/soak: lead chạy (chốt U4).
