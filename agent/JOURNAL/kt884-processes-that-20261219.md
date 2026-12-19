# KT-884 — Processes **thật**: nguồn `PS_REPLY` + refresh panel (Native/Web), trần trang 96/96

Ngày: 2026-12-19. Nhánh `task/kt884`, worktree `/Users/mps/dvchd/wt-kt884`.
Commits: `fd45213c` (nguồn + host-test), `b14e8f22` (merge main 540c58bf), `96400381`
(merge main f4aa52ad — R1 `build.rs` 1410 dòng), `ce3cf5ef` (phương án A: ICF + trần 96/96 +
harness + bằng chứng) + commit bằng chứng cây sạch (QEMU 15/15, `dirty=0`, rev `ce3cf5ef`).

## 1. Kết quả

- Panel **Processes** của desktop lấy dữ liệu **thật** từ kernel: `Machine::tcb_state` → `PS_REPLY`
  4 word × 2 ô 16-bit (8 ô) qua endpoint `ep::PS`; termsrv gửi nhãn nội bộ ảnh `PS_REQ_TERM`
  (`0x60A`) và nhận `PS_REPLY` trên **endpoint reply riêng** (termsrv cnode ô 34; bản sao cnode
  gốc ô **60**). **Không** parse console/`ps`, **không** sửa `spec/`, **không** thêm syscall/ABI,
  **không** nới `MAX_PROCS`/hằng nào.
- Người dùng thấy cùng cây Gateway ở **Native** (GPU) và **Web** (WS guest-direct):
  Window `Processes` có các `ListItem` `pid=<pid> state=<mã 0..=10>`; refresh định kỳ 1 s
  (`PROC_POLL_TICKS=10`), chỉ sinh mutation khi bản `PS_REPLY` đổi.
- **Trần trang**: main f4aa52ad (KT-882 RNG) đã chạm **88 PT_LOAD + 7 stack + 1 IPC = 96/96**
  (0 dự phòng). KT-884 bản đầy đủ (nhãn tên state) = **90 PT_LOAD + 7 + 1 = 98/96** ⇒ loader
  `# product term: load that bai kind=Image`. Đã chốt **phương án A** (lead): giữ **96/96**, không
  nới hằng, không cắt marker WS của KT-846; thêm `--icf=all` (chỉ `termsrv_desktop`) + code
  panic-free + **nhãn state dạng mã 0..=10**, bỏ marker serial riêng ⇒ **88 PT_LOAD + 7 + 1 = 96/96**.

## 2. Nguồn dữ liệu (không parse `ps`)

```
kernel proc_ev::service  ──(PS_REQ_TERM 0x60A trên ep::PS, cap copy ở termsrv cnode ô 33)
   → Machine::tcb_state → proc_spawn_pool::ps_words([procsrv, shell, victim] + spawn pids)
   → PS_REPLY (nhãn 0x603, 4 word, endpoint reply riêng termsrv: cnode ô 34 / gốc ô 60)
   → termsrv poll_processes() mỗi 1 s (NBSend/NBRecv không chặn, fail-soft)
   → GuestDesktop::refresh_processes(ProcEntry[]) → DesktopBackend::refresh_processes
   → TreeStore: Window Processes (cây Gateway) → WS Snapshot/Upsert + Native GPU
```

- Kernel: `proc_termsrv.rs` cấp thêm **1 Endpoint** + copy `ep::PS` (chỉ `product-desktop`, fail-soft;
  `# product term: proc ps ep=33 reply=34 caps=1`), `PS_REPLY_ROOT_SLOT=60` (58 = fsbridge,
  54..57 = arena spawn pool — **không** đụng). `proc_ev.rs`: nhánh `PS_REQ_TERM` trả `PS_REPLY`
  bằng `ps_words` (cùng nguồn shell `ps`), không đổi nhánh `PS_REQ` của shell.
- Termsrv: `poll_processes` gửi `PS_REQ_TERM` mỗi `PROC_POLL_TICKS=10`, `NBRecv` ở lượt kế;
  reply 4 word ⇒ `decode_ps_reply` ⇒ `refresh_processes` (chỉ ghi cây khi `proc_cache` đổi);
  `mark_render_dirty()` cho Native; deliveries (`Upsert`/`Remove`) đi qua WS.
- **`suspended`** vẫn được giải mã trong `ProcEntry` nhưng **không** in vào nhãn (tiết kiệm trang).
- Không có `# [UIGW] proc refresh/item` trên serial: refresh chứng minh bằng **WS `PROCCHANGE`**
  (Upsert ListItem Processes) + đối chiếu shell `ps` + `screendump`. Đây là trade-off của phương án A.

## 3. Bảng ánh xạ mã state (nhãn `state=<mã>`)

| mã | Tên (`proc_state_name` / shell `ps`) |
|---:|---|
| 0 | Inactive |
| 1 | Ready |
| 2 | Running |
| 3 | BlockedOnSend |
| 4 | BlockedOnRecv |
| 5 | BlockedOnReply |
| 6 | BlockedOnNotification |
| 7 | BlockedOnAddress |
| 8 | Sleeping |
| 9 | Stopping |
| 10 | Dead |

`PS_REPLY` mang index `TcbState` (4 bit, `(raw >> 1) & 0x0F`); kernel chỉ sinh 0..=10. Bảng tên
đầy đủ `proc_state_name` (cùng `TCB_STATES`/`shell::state_name`) vẫn nằm ở host-test/đối chiếu,
**không link** vào `termsrv_desktop.elf` (bảng tên ~248 B rodata — xem §4).

## 4. Trần trang — đo thật & phương án A

| Bản | ELF | PT_LOAD | +7 stack +1 IPC | Kết quả |
|---|---:|---|---:|---|
| main f4aa52ad (KT-882 RNG) | 287.240 B | 54 text (0x35b04) + 15 rodata (0xef97) + 19 data = 88 | 96/96 | boot được, 0 dư |
| KT-884 đầy đủ (tên state) sau merge | 295.432 B | 55 (0x36498) + 16 (0xf1ff) + 19 = 90 | 98/96 | `kind=Image`, desktop không lên |
| **KT-884 phương án A** | **287.240 B** | **54 (0x350f8) + 15 (0xefa7) + 19 = 88** | **96/96** | boot OK (harness 15/15) |

Phương án A (đã chốt với lead):
1. `-C link-arg=--icf=all` **chỉ** cho `termsrv_desktop` (`build_desktop.rs`) — gộp code trùng sau LTO,
   không đổi ABI/hành vi; text từ 90→88 trang (text 55→54, còn `rodata` 16).
2. Code KT-884 panic-free (`get`/`get_mut`/`while let … first()`; không indexing) ⇒ bỏ ~98 B path
   `proc_panel.rs` + panic machinery.
3. Nhãn dùng **mã state 0..=10** thay tên (bỏ ~248 B rodata), bỏ `suspended` khỏi nhãn, bỏ marker
   serial `# [UIGW] proc refresh/item` (~21 B + code) — bằng chứng refresh ở WS/ppm/shell ps.

**Không** cắt 5 marker WS (`ws accept/close/hello/reject/full`) của KT-846 dù không thấy test nào
tham chiếu (đã chốt với lead: không đụng KT-846). **Không** nới `MAX_INIT_PAGES`/`STACK_PAGES`/
`MAX_PROCS`/bất kỳ hằng nào.

## 5. Thay đổi mã (so với main)

- `kernel/vifast-kbin-riscv64/src/proc_termsrv.rs`: `PS_EP_SLOT=33`, `PS_REPLY_SLOT=34`,
  `PS_REPLY_ROOT_SLOT=60`, `PS_REQ_TERM=0x60A`; copy `ep::PS`, retype Endpoint, copy cnode gốc 60;
  `proc_ps` + boot line.
- `kernel/vifast-kbin-riscv64/src/proc_ev.rs`: nhánh `PS_REQ_TERM` (chỉ `product-desktop`) trả
  `PS_REPLY` bằng `ps_words` tới cnode gốc ô 60.
- `kernel/vifast-kbin-riscv64/build_desktop.rs`: watch `user/uigw/src/proc_panel.rs`; thêm
  `-C link-arg=--icf=all` cho `termsrv_desktop`.
- `user/uigw/src/proc_panel.rs` (mới): `PS_PANEL_MAX=8`, `PROC_LABEL_BUF=48`,
  `ProcEntry{pid,state,suspended}`, `proc_state_name`, `decode_ps_reply`, `format_proc_label`
  (`pid=<pid> state=<mã>`), `DesktopBackend::refresh_processes` (cache `PS_REPLY`, rebuild ≤8
  ListItem khi đổi), `GuestDesktop::{process_count,refresh_processes}`.
- `user/uigw/src/backend.rs`: `processes_window`, `proc_cache`/`proc_count` (pub(crate)),
  `processes_window_id()`.
- `user/uigw/src/lib.rs`: `mod proc_panel` + re-export.
- `user/programs/termsrv_qemu.rs`: `PROC_EP_SLOT=33`, `PROC_REPLY_SLOT=34`, `PS_REQ_TERM=0x60A`,
  `PS_REPLY=0x603`, `PROC_POLL_TICKS=10`, `poll_processes`, fields `proc_next_tick`/`proc_pending`,
  gọi trong `poll_gateway`, `panel_counts` dùng `process_count()`.
- `test/boot/desktop_ppm.py`: cờ `--processes` (mực chữ ListItem trong panel 2).
- `test/boot/kt884-processes.sh` + `test/boot/lib/kt884_proc_snapshot.js`: harness TAP 15 check,
  WS snapshot + `--watch-ms` (PROCCHANGE), screendump, heap, 0 parse ps, trần trang, halt.
- Host-test: `user/uigw/src/tests/proc_panel.rs` (2 test), `tests.rs` khai báo.

## 6. Test host đỏ-trước → xanh

- Đỏ-trước (base `6853301b`): `agent/JOURNAL/kt884-processes-20261219/red-host-test.log` —
  `cargo test -p vifast-uigw-guest` đỏ E0432 unresolved imports (5 API chưa tồn tại), exit 101.
- Xanh (sau cài đặt, cây đã merge main): `agent/JOURNAL/kt884-processes-20261219/host-test-green.log`:
  ```
  running 35 tests
  test result: ok. 35 passed; 0 failed; ...
  running 5 tests
  test result: ok. 5 passed; 0 failed; ...
  ```
  (35 gồm 2 test KT-884 + test main/merge.)

## 7. QEMU evidence (1 boot `product-desktop`, 0 relay)

Lệnh (cây sạch rev `ce3cf5ef`, sau `cargo fmt` + commit; ảnh build `# build: algo=kt134-v6
inputs=5104d9cca8b51fe3 dirty=0`):
`KT884_SKIP_BUILD=1 KT884_LOGDIR=/tmp/kt884-clean bash test/boot/kt884-processes.sh`
→ `15/15 ca xanh` (`qemu-tap.txt`). Log: `qemu-serial.log`, `qemu-watch.txt`, `qemu-snap1.txt`,
`qemu-snap2.txt`, `qemu-desktop-ppm.log`, `build-desktop-clean.log`. (Trước đó chạy cây làm việc
dirty=1 cũng 15/15 — `/tmp/kt884-final`.)

Trích output (nguyên văn):
```
ok 1 - boot: kernel cấp ep::PS (ô 33) + reply riêng (ô 34) cho termsrv (không dùng chung ep::REPLY)
ok 2 - trần trang: termsrv_desktop.elf 88 PT_LOAD + 7 stack + 1 IPC = 96/96 (≤ 96, không nới hằng)
ok 4 - Web (WS guest-direct): Snapshot Window Processes có đúng 3 ListItem pid/state
ok 7 - pid panel Processes (Web) = pid shell ps thật (49 51 53 )
ok 8 - refresh thật: WS nhận 24 PROCCHANGE (Upsert ListItem Processes) khi state TCB đổi; pid giữ 49 51 53
ok 9 - refresh đổi state thật: 4 nhãn pid=… state=… khác nhau được ghi nhận (không phải fixture)
ok 11 - Native: screendump đạt desktop_ppm.py --processes (panel Processes có mực chữ hàng mục)
ok 12 - heap desktop: 18824/65536 (< 60000, cap 65536 không nới)
ok 14 - 0 parse ps: nguồn termsrv/uigw + ELF termsrv_desktop không chứa 'ps n='/'# shell: ps'
ok 15 - halt: shell_exit=0 (thoát sạch sau refresh Processes)
```
- Build identity trên serial: `# build: algo=kt134-v6 inputs=5104d9cca8b51fe3 dirty=0` (rev `ce3cf5ef`).
- Nguồn thật: boot `# product term: proc ps ep=33 reply=34 caps=1`; `shell: ps n=3` (pid 49/51/53)
  trùng tập pid panel; state thực tế: 49=4 (`BlockedOnRecv`), 51=1↔5 (`Ready`↔`BlockedOnReply`),
  53=0 (`Inactive`). WS `PROCCHANGE` 24 lần (8 lượt đổi state × 3 item được dựng lại), seq tới 117;
  Snapshot sau refresh vẫn 3 mục. **Refresh từ state TCB thật**, không fixture.
- `screendump` OK (`screendump ok … 640×480`), `desktop_ppm.py --processes`: 23 kiểm, 0 đỏ;
  heap `18824/65536`, 0 `alloc fail`/`PANIC`.
- Vì sao không dùng `spawn`/`kill`: trên ảnh desktop, `spawn` chạm trần `mappings=200/200`
  (`# product spawn: err=9 NotEnoughMemory`, `objects=303 caps=302 mappings=200`) — giới hạn có sẵn
  của ảnh desktop (không phải KT-884; `spawn` không nằm trong DoD KT-884). Refresh chứng minh bằng
  thay đổi state TCB thật (trên) thay vì sinh/diệt process.

## 8. Rules / kiểm cục bộ

- `./bin/vifast rules` → `rules: PASS`; log `rules.log`.
- `./bin/vifast check`: **EXIT=0** — `TỔNG check 260122 ms`, 0 làn đỏ; log `agent/JOURNAL/kt884-processes-20261219/check.log`.
- `cargo clippy --manifest-path user/Cargo.toml -p vifast-uigw-guest --all-targets -- -D warnings`: exit 0.
- Không chạy T2/gate --fast/nightly (theo phân công; lead chạy T2 cuối).

## 9. Nợ / điểm cần lead–Agent 0 quyết

1. **Tên state**: panel hiển thị mã 0..=10 (bảng §3). Muốn tên đầy đủ (`BlockedOnRecv`…) cần thêm
   ~248 B rodata ⇒ cần cấu trúc giải phóng trang cho `termsrv_desktop` (tách service/ELF RNG hoặc
   WS, rà soát chiến lược trang) — đề xuất ghi nợ/DM nếu muốn tên. Đã chốt A, không cắt marker
   KT-846.
2. **Không còn marker serial `proc refresh/item`**: bằng chứng refresh nằm ở WS (`PROCCHANGE`)/cây
   Gateway/ppm; nếu T2/tương lai cần marker serial thì phải đổi trang.
3. **`refresh_processes` dựng lại toàn bộ ListItem khi `PS_REPLY` đổi** (NodeId đổi; Web nhận
   Remove+Upsert cho cả 3 mục/lượt). Đủ đúng và ≤8 node (free-list thu hồi), nhưng nếu cần tối ưu
   frame/NodeId ổn định thì cần thêm code (trần trang) — ghi nợ.
4. **1 Endpoint mới** (termsrv cnode ô 34, gốc ô 60) + copy `ep::PS` (ô 33) tiêu 1 object/cap;
   `PS_REPLY_ROOT_SLOT=60` là hằng nội bộ ảnh (58 fsbridge, 54..57 arena spawn). 0 đổi ABI/spec.
5. **`spawn` trên `product-desktop`** vẫn chạm `mappings=200/200` (có sẵn; KT-826 pool chỉ chạy
   profile-general ảnh khác). Không thuộc KT-884; nếu KT-861/873 cần spawn trên desktop phải xử lý
   riêng (không nới hằng).
6. `--icf=all` chỉ áp cho `termsrv_desktop`; T2 cần xác nhận desktop/desktop-rng/guest-ws/editor
   vẫn xanh (không đổi ABI/hành vi).
7. Harness KT-884 chưa nối vào danh sách T2 (để lead quyết định); `desktop_ppm.py --processes` là cờ
   tuỳ chọn, không đổi hành vi mặc định.

## 10. Tái lập

```bash
# host test (2 test KT-884 trong 35)
cargo test --manifest-path user/Cargo.toml -p vifast-uigw-guest
# build ảnh + QEMU 1 boot (tự build; hoặc KT884_SKIP_BUILD=1 nếu ảnh đã build)
bash test/boot/kt884-processes.sh
# rules
./bin/vifast rules
```
