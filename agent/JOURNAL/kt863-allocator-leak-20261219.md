# KT-863 — allocator app lâu dài + stress/leak-slope/headroom (phần còn lại) (2026-12-19/20)

## Bối cảnh

- Worktree `wt-kt863-app`, nhánh `task/kt863-app`, base `750a9f5b` (M1 ĐẠT; `KT-862` free-list
  `rt_freelist` cho `termsrv_desktop.elf` đã merge; tách module `user/uigw` đã merge).
- Phần còn lại của KT-863: stress xanh, đo **heap headroom + leak-slope** của app desktop
  dài hạn, giữ `heap_reset` cho use-per-request, R1/unsafe zones xanh, **0 byte delta**
  `termsrv_desktop.elf`, không đổi hành vi.
- Ràng buộc đóng băng `termsrv`/`user/runtime`: không sửa `user/runtime`, `user/rt`,
  `user/programs/termsrv_qemu`, `kernel/`, `spec/`, `Cargo*`; không thêm byte/chuỗi vào ELF.
- Không sửa `spec/`, không thêm dependency, không nới ngưỡng, không sửa accept/`#[ignore]`/
  `should_panic`; 0 `unsafe` mới ngoài 5 vùng; R1 ≤ 1.500 dòng/tệp.

## Thay đổi (chỉ test/harness — không vào ELF)

| Tệp | Nội dung |
|---|---|
| `test/boot/kt863-heap-leak.sh` | Harness QEMU `product-desktop` (1 QEMU, ngoài T2): boot, ghi bytes/sha/pages `termsrv_desktop.elf`, chạy driver, TAP 5 phep kiểm (boot/ready heap, stress, leak-slope, headroom, activity). |
| `test/boot/lib/kt863_heap_leak.py` | Driver QMP: gõ `echo h01..h40` từng phím (có gap), chờ marker shell + `# [UIGW] stats … heap=<used>/<cap>` sau marker, in mẫu + dòng `SUMMARY`. Chấp nhận marker shell bị COBS chen giữa (chỉ còn chuỗi `echo <tag>`). |
| `user/uigw/src/tests/long_lived.rs` | Host stress 300 chu kỳ `sync_terminal_text` (cfg(test)): mỗi chu kỳ 1 `Upsert`, `seq` +1, `drain_out` rỗng, số node/audit không đổi, text cuối còn. |
| `user/uigw/src/tests.rs` | Thêm `mod long_lived;` (file test, không nằm trong watch ELF). |

- `user/uigw/src/tests.rs` và `src/tests/long_lived.rs` chỉ biên dịch `cfg(test)` (uigw rlib
  desktop không thấy); không thêm `pub`/API mới, 0 `unsafe`, 0 đổi hành vi.
- `heap_reset` cho use-per-request (`fsbridge_qemu.rs`) giữ nguyên; `user/uigw` không có lời
  gọi `heap_reset`.

## Bằng chứng

### ELF `termsrv_desktop.elf` — 0 byte delta (build lại từng cây, cùng cờ)

- Build canonical (remap đường dẫn worktree dài về đường dẫn canonical, tương đương build ở
  `/Users/mps/dvchd/ViFastOs`, RUSTFLAGS `--remap-path-prefix=/Users/mps/dvchd/wt-kt863-app=/Users/mps/dvchd/ViFastOs`):
  - trước (base `750a9f5b`): bytes **287240**, PT_LOAD **88** trang, sha256
    `80e5378b153262e1b87e527a934ac3baed40c2989681651f4db6533c09bd02b2`;
  - sau (diff KT-863): bytes **287240**, PT_LOAD **88** trang, sha256 **giống hệt**.
- Build native trong worktree (`wt-kt863-app`, không remap):
  - trước: bytes **291336**, PT_LOAD **89** trang, sha256 `403e7e205454abfac8d7fa396205cb2e23b6731a11b39dee22825c175e531724`;
  - sau: bytes **291336**, PT_LOAD **89** trang, sha256 **giống hệt**.
- **Ghi chú đường dẫn (P20)**: tên worktree `wt-kt863-app` dài hơn `/Users/mps/dvchd/ViFastOs`
  4 ký tự; 28 chuỗi `Location` tuyệt đối trong `.rodata` vì vậy dài +112 B ⇒ 89 trang trong
  worktree này, đã có **từ base** (không phải do diff này; build canonical vẫn 88 trang/96/96).
  Harness mới ghi lại bytes/sha/pages và QEMU dùng ảnh build canonical 88 trang.

### Stress/leak-slope/headroom guest (1 QEMU `product-desktop`)

Lệnh (cây làm việc chưa commit; ảnh build canonical 88 trang):

```text
CARGO_TARGET_DIR=$PWD/target-task/kt863 KT863_SKIP_BUILD=1 \
  KT863_CYCLES=40 KT863_WARMUP=3 KT863_LOGDIR=/tmp/kt863-heap-leak-full \
  bash test/boot/kt863-heap-leak.sh
```

Log đầy đủ: [`kt863-heap-leak-20261219.log`](kt863-heap-leak-20261219.log). Kết quả:

- `ok 1 boot: desktop gpu+input mở, shell sẵn sàng, ready heap=11824/65536 < 57344/65536`
- `ok 2 stress: 40 chu kỳ echo (warm-up 3), QEMU sống=1, 0 alloc fail/panic`
- `ok 3 leak-slope: 40 chu kỳ, heap 13792 -> 13792, delta=0 B, slope=0.00 B/chu kỳ`
- `ok 4 headroom: peak 13792/65536 B, headroom=51744 B (78.96%) ≥ 8192 B`
- `ok 5 activity: seq tăng 14 -> 79 (mỗi chu kỳ có Upsert thật)`
- `TAP 5/5 xanh`; 0 `# u1a: alloc fail`, 0 `# term: panic`; QEMU sống tới khi harness tự tắt
  (`qg_kill_group`), 1 QEMU, thời gian thực ~76,6 s.
- Số đo chi tiết: `ready_used=11824 cap=65536 warmup=3 cycles=40 first=13792 last=13792
  min=13792 max=13792 delta=0 slope_b_per_cycle=0.00 peak_all=13792 headroom=51744
  headroom_pct=78.96 seq_first=14 seq_last=79 audit_first=0 audit_last=0`.

### Host tests + cổng check

- `cargo test --manifest-path user/Cargo.toml -p vifast-uigw-guest`:
  **36 passed; 0 failed** (unit, gồm ca mới `tests::long_lived::kt863_long_lived_terminal_sync_cycles_stay_bounded`)
  + **5 passed; 0 failed** (`tests/ws_guest.rs`).
- `./bin/vifast check` (cây làm việc **chưa commit**, `HEAD 750a9f5b`,
  `CARGO_TARGET_DIR=$PWD/target-task/kt863-check`): **rc=0**; log đầy đủ ở
  `/tmp/kt863-check2.log` (không commit); dòng cuối `# step-time-total   242327 ms  TỔNG check`.
  Trong log: `rules: PASS`, `E1 tên tệp NTFS: PASS (2436 tên tracked)`,
  `# check-user-raw-bypass: … 0 vi phạm (R5 xanh)`, `check-product-path: … hits=0 ok=1`,
  `test result: ok. 36 passed; 0 failed` (uigw unit, gồm ca long-lived mới) + `5 passed`
  (`ws_guest`). Không có bước FAIL.
- `editor.sh` (harness cũ, cùng ảnh canonical 88 trang, `KT842_SKIP_BUILD=1`): **15/15 xanh**;
  `10 lần mở/sửa/lưu: heap 15760/65536 -> 15760/65536 (0 B tăng)`, heap cuối 15760/65536,
  `/hello.txt` bền đúng, `/notes.txt` không đụng, 0 PANIC. Thời gian ~34,5 s.
- `desktop-sync.sh` (harness cũ, WS/relay, cùng ảnh canonical, `KT831_SKIP_BUILD=1`): **16/16
  xanh**; check 15 `20 chu kỳ echo h01..h20 … stats audit=12 seq=55 heap=22992/65536`;
  check 16 disk ground-truth đúng. Thời gian ~54,2 s. ⇒ heap dưới đường WS/relay còn
  **22992/65536** (headroom **42544 B**, ~64,9%) sau 20 chu kỳ.

- Không chạy T2/nightly (lead chạy T2 sau `KT-892`); harness mới **ngoài T2**, không thêm bước T2.

## Nợ / ghi chú

- **Leak-slope ở đường terminal echo** (40 chu kỳ, 0 tăng byte). Headroom khi WS/relay mở không
  đo lại ở harness này (cần `desktop-sync.sh`/hub); `desktop-sync` check 15 vẫn là bằng chứng
  heap dưới WS. Không chạy lại `desktop-sync.sh` trong phiên này (không bắt buộc; diff không
  chạm guest).
- Không đo `heap_stats_detailed()` (free_blocks/splits/coalesces) trong guest vì đóng băng
  không cho thêm code/chuỗi in vào ELF; chỉ dùng marker `heap=used/cap` sẵn có. Muốn chi tiết
  cần mở ELF ở `KT-888` hoặc instrumentation ngoài ảnh.
- ELF sha không portable theo đường dẫn (nợ P20); build/đo trong worktree tên dài làm tăng 1
  trang PT_LOAD so với canonical. Không nới `MAX_INIT_PAGES`; harness ghi nhận pages.
- App ngoài/bridge (`KT-872`) vẫn chờ `KT-870`/`KT-886`/`KT-888`; heap headroom sau app bridge
  đo ở `KT-872`.
