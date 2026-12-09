# KT-678 (`D2-338`, nợ audit `KT-677`) — vá rò frame `ns3.rs` + tăng độ mạnh bằng chứng `ipc2c.rs`

Ngày: 2026-12-10 (Agent 2 dòng OS, worktree `/private/tmp/vifast-wt/1`, nhánh `task/kt678-gd6`, base `fda44fe2`).
Ngân sách: 2 h. 0 `spec/`, 0 dependency, 0 `unsafe` mới, 0 `#[ignore]`, không nới ngưỡng, không tự đặt `VIFAST_ROLE`.

## Vì sao có task này

`KT-677` (audit GĐ5+6) để lại hai món nợ P2:

- **P2-3** — `kernel/vifast-kbin-aarch64/src/ns3.rs`: ba nhánh lỗi của `setup()` (vùng arena không liền,
  `build_rig` lỗi, cap/distinct sai) trả `false` mà **không** trả hai frame vừa cấp cho Untyped 8 KiB;
  `bootmem::free_boot_frame` có sẵn nhưng **0 lần dùng** trong `ns3.rs` ⇒ rò **2 frame/nhánh**.
  Không có ca âm đo `frames_before == frames_after`.
- **P2-4** — `kernel/vifast-kbin-x86_64/src/ipc2c.rs`: dòng `# ipc2c: neg cap … slot=6` in **hằng**
  `CS_EMPTY` chứ không phải ô thật từ `arg0` của `Call`; dòng `# ipc2c: switch … cr3_diff=…` tính
  `cr3_diff = root != 0` (luôn `1`) chứ không so hai giá trị `CR3` đọc từ phần cứng.

## Đã làm

### 1. `ns3.rs` — giải phóng frame trên cả ba nhánh lỗi + ca âm

- Thêm `release_rig_frames(console, low, high)`: **một** đường giải phóng duy nhất, gọi
  `bootmem::free_boot_frame` cho **cả hai** frame, in lỗi **có tên** nếu `free` hỏng.
- Ba nhánh lỗi `2 frame` gọi helper trên và in `frames_before`/`frames_after` **thật** (đọc từ bitmap
  arena): (a) `high != low + 0x1000`; (b) `build_rig` lỗi; (c) `caps && distinct` sai. Nhánh lỗi
  **1 frame** (`high` cấp hỏng) cũng trả `low` (trước đó rò 1 frame).
- Thêm **ca âm** `probe_error_release` (chạy trước khi cấp cặp frame rig, net-zero): cấp đúng **2**
  frame, đi **đúng** đường giải phóng của nhánh lỗi, đòi `frames_before == frames_after`; in
  `# ns: neg leak branches=3 frames_before=… frames_after=… frames_total=… released=… ok=…`.
  Cờ `NEG_LEAK_OK` được **tính vào TAP 39** (rò frame ⇒ TAP 39 đỏ), dòng `# ns: rig` thêm
  `released=0 neg_leak=1`, dòng `# ns: umode` thêm `neg_leak=1`.
- TAP 39 giữ nguyên; `tests=39`, tổng runner `40/40` (không đổi số ca).

### 2. `ipc2c.rs` + `user/programs/ipc2c_client.rs` — bằng chứng `ipc2c` mạnh hơn

- **`slot` thật**: `dispatch` lấy `slot = args[0]` (a0 của `SYS_CALL`), đọc lại `Machine` xác nhận
  `cap_at(client_cnode, slot)` là **rỗng** rồi in `# ipc2c: neg cap slot=<ô thật> cspace=… slot_empty=1 …`.
  Client gọi **hai** ô rỗng khác nhau (`SLOT_EMPTY=6`, `SLOT_EMPTY_B=7`), nên hai dòng log mang hai số
  **khác nhau**; nếu kernel in hằng `CS_EMPTY` thì hai số trùng và bộ kiểm đỏ. TAP 47 đòi
  `NEG_CAP_COUNT == 2`, hai ô khác nhau, trong `[0, CS_SLOTS)`, `slot_empty` cho cả hai; dòng
  `# ipc2c: done` in `neg_cap_slots=6,7`.
- **`cr3_diff` thật**: trong `switch_to`, đọc `cr3_a = read_cr3()` **trước** `mov cr3` và
  `cr3_b = read_cr3()` **sau** nó, đòi `cr3_a != cr3_b` **và** `cr3_b == root` **và**
  `cr3_a == ROOT[cur]`; cờ `CR3_SWITCH_OK` (AND qua mọi lần đổi) được tính vào TAP 47. Dòng log in
  `cr3_a=… cr3=… cr3_b=… cr3_read=… cr3_diff=…` — không còn `root != 0`. Dòng `done` in thêm
  `cr3_switch_ok=1`.

### 3. Runner — siết phép kiểm, giữ nguyên số ca

- `run-aarch64.sh` / `check_ns3`: đòi đúng một `# ns: neg leak … frames_before==frames_after … released=1 ok=1`;
  dòng `# ns: rig` phải có `released=0 neg_leak=1`; dòng `# ns: umode` phải có `neg_leak=1`.
- `run-x86_64.sh` / `check_ipc2c`: đòi **2** dòng `neg cap` với **ô khác nhau**, khớp hằng
  `SLOT_EMPTY`/`SLOT_EMPTY_B` đọc **từ nguồn** `user/programs/ipc2c_client.rs` (không hard-code),
  khớp `neg_cap_slots` trong dòng `done`; mỗi dòng `switch` phải có `cr3_a != cr3_b` và `cr3_b == cr3`.
- Mở rộng **ca âm sẵn có** (không thêm ca đếm, giữ `40/40` và `47/47`):
  - a64 `(ll)`: thêm đột biến `frames_after = frames_before + 1` (cùng ca với `grant_cli`);
  - x64 `(ss)`: thêm đột biến `slot=6 → 1`; `(tt)`: thêm đột biến `cr3_a = cr3_b`.

## Bằng chứng (log `/tmp/kt678-t0/`)

| Phép đo | Kết quả |
|---|---|
| `./bin/vifast check` | **52/52** (`gate-steps registered=52 ran=52 skipped=0 failed=0`), rc=0 — `check-final.log` |
| `cargo test -p vifast-core -p vifast-sim` | **PASS**, rc=0, 57 nhóm `test result: ok` — `cargo-test-final.log` |
| `bash test/boot/run-aarch64.sh` | **40/40**, `tests=39`, `ca âm 30/30` — `run-a64.out` / `a64/boot-1.log` |
| `bash test/boot/run-x86_64.sh` | **47/47**, `tests=47`, `exc=6`, `ca âm 44/44` — `run-x64.out` / `x64/boot-1.log` |
| `tap_parity_check` (thư viện `test/boot/lib/tap-parity.sh`) | **PASS** `soak==run==kbin (aarch64=39 x86_64=47)` — `tap-parity-final.log` |
| `bash test/boot/hardening-max.sh` | **3/3** (x64 max, x64 max,-smap, a64 max) — `run-hardening.out` |
| `bash test/boot/hardening-max.sh --selftest` | **28/28** — `hardening-selftest.log` |
| QEMU | tuần tự 1 QEMU/lúc, phối hợp với slot 2 (`kt679-harness` báo XONG trước khi chạy) |

### Số frame thật (ns3)

- Ca âm: `# ns: neg leak branches=3 frames_before=110 frames_after=110 frames_total=128 released=1 ok=1`.
- Rig thành công: `frames=110->112/128 released=0 neg_leak=1`; tổng kết `# ns: umode … neg_leak=1 frames=112/128 ok=1`.
- TAP 39 `ok 39 - ns: register lookup cap + ipc` xanh.

### `slot` / `cr3` mới (x86_64)

- `# ipc2c: neg cap slot=6 cspace=46 slot_empty=1 … ok=1`
- `# ipc2c: neg cap slot=7 cspace=46 slot_empty=1 … ok=1`
- `# ipc2c: switch i=1 from=a to=b … cr3_a=0x214000 cr3=0x21d000 cr3_b=0x21d000 cr3_read=0x21d000 cr3_diff=1 ok=1`
- `# ipc2c: done … neg_cap_slots=6,7 cr3_switch_ok=1 … frames_before=61 frames_after=61 ok=1`
- `ok 47 - umode: ipc2c 2 procs cr3 + call/recv/reply` xanh; 47 `ok`, 0 `not ok`.

### Đỏ-trước (baseline `fda44fe2`, stash toàn bộ vá rồi chạy lại hai runner)

- x64: `# ipc2c: neg cap slot=6 err=InvalidCapability …` — **một** dòng, `slot` là hằng; `switch` không có
  `cr3_a`/`cr3_b`, `cr3_diff=1` chỉ từ `root != 0`; `done` **không** có `neg_cap_slots`/`cr3_switch_ok`.
  Baseline vẫn `47/47` ⇒ phép kiểm cũ **không** phân biệt được bằng chứng yếu.
- a64: **0** dòng `# ns: neg leak`; `# ns: rig … frames=110->112/128 ok=1` không có `released`/`neg_leak`.
  Baseline vẫn `40/40` ⇒ nhánh lỗi rò frame không bị bắt.
- Log: `base-run-x64.out`, `base-x64/boot-1.log`, `base-run-a64.out`, `base-a64/boot-1.log`.
- Sau khi `git stash pop`, `sha256(final.patch) == sha256(final-restored.patch)` (`8462a3db…13fb1`).

## Khác kỳ vọng / rủi ro

- **`agent/JOURNAL/audit-gd5-gd6.md` không tồn tại** trong repo (cả `main` lẫn worktree; `git log --all`
  không có tệp này). Nội dung P2-3/P2-4 lấy từ dòng `KT-678` trong `agent/QUEUE.md` + `D2-338`
  (`agent/DECISIONS.md`). Cần Lead xác nhận báo cáo audit `KT-677` có được lưu ở nơi khác không.
- DoD ghi `bash tools/tap-parity.sh` nhưng tệp thật là **thư viện** `test/boot/lib/tap-parity.sh`
  (không có `tools/tap-parity.sh`); đã chạy bằng
  `bash -c '. test/boot/lib/tap-parity.sh; tap_parity_check'` ⇒ PASS.
- `./bin/vifast check` chạy hai lần (trước/sau khi sửa doc-comment); lần cuối trên **đúng** cây staged: 52/52.
- `ns3` ca âm cấp 2 frame rồi gọi **cùng** helper giải phóng của ba nhánh (không tiêm lỗi thật vào pha,
  vì pha đang dựng rig thật). Ba nhánh lỗi in `frames_before`/`frames_after` thật nếu xảy ra; helper là
  đường duy nhất nên không nhánh nào "quên" — đây là giới hạn của ca âm, đã ghi rõ trong mã.
- `ipc2c` ca âm thứ hai gọi thêm một `Call` trên ô 7: 0 frame, 0 object mới; nhánh lỗi của core chạy
  sớm (trước khi chuyển cap) nên không đổi luồng `Recv`/`Reply` của server.
- `cr3_a == ROOT[cur]` là điều kiện **thêm** (chặt hơn yêu cầu): đã xanh trên cả x86_64 thường lẫn
  `-cpu max` (hardening leg 1/2), nên giữ.

## Tệp đã sửa (staged)

- `kernel/vifast-kbin-aarch64/src/ns3.rs`
- `kernel/vifast-kbin-x86_64/src/ipc2c.rs`
- `user/programs/ipc2c_client.rs`
- `test/boot/run-aarch64.sh`
- `test/boot/run-x86_64.sh`
- `agent/JOURNAL/kt678-audit-frame-ipc2c.md` (tệp này)
