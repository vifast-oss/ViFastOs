# Recon G1 (`KT-739`) — adapter OS `user/uigw` + `bridge` COBS/WebSocket
**Chế độ**: chỉ đọc trên cây chính khi `gate --fast` (T2) đang chạy — 0 dòng sửa mã, 0
`cargo`/QEMU/`bin/vifast`, 0 commit. `[V1:CODE]` = đọc trực tiếp từ mã; `[ƯL]` = phải đo (recon này
**không** đo).
## 0. Chốt
1. `MAX_PROCS = 6` **kín 6/6**: 0 `procsrv` · 1 `shell` · 2 `netsrv` · 3 probe PCI (`release()` trước
   shell, `spawn` mượn) · 4 `fs_qemu` · 5 `namesrv` `[V1:CODE]` ⇒ uigw là tiến trình thật ⇒
   **`DM-02` phải kích hoạt**; không còn ô trống nào khác.
2. `user/uigw` = crate **mới** (`vifast-uigwsrv`) theo khuôn `namesrv`/`fssrv`; ELF vào ảnh bằng
   `user/programs/uigw_qemu.rs` do `kernel/vifast-kbin-riscv64/build.rs` dựng.
3. Kênh serial = **console U-mode sẵn có** (TX `DebugPutStr`, RX ring 0x4300_0000) + khung COBS
   `vifast-ui-proto::frame`. **0 endpoint `spec/` mới, 0 chạm `spec/`.**
4. `tools/vifast-uigw bridge` = tap full-duplex chardev QEMU → tách khung `0x00` → nuôi `Gateway`
   **ở host** (không đặt `Gateway` trong guest — §5 #2 có số).
5. DoD "chạy trên QEMU `product-riscv64`" **không** đạt trọn trong 3 h 1 task (`product-all` kín ô +
   trần mapping) ⇒ tách **G1-a** (host, trong 4 đường dẫn miễn T2) và **G1-b** (`DM-02` + T2).
## 1. Điểm nối
**1.1 Crate** — lõi dịch vụ tách khỏi ELF (khuôn `vifast-namesrv`/`vifast-fssrv`; ELF chỉ là lớp mỏng
`user/programs/{namesrv,fs}_qemu.rs`):
* `user/uigw/{Cargo.toml,src/lib.rs}` — `vifast-uigwsrv`, `no_std`, `#![forbid(unsafe_code)]`, host
  test được; dep `vifast-urt` + `lib/vifast-ui-proto` + `lib/vifast-gateway-core` (hai crate sau
  `no_std + alloc`, 0 dep ngoài `[V1:CODE]`). `vifast-rt` **chỉ** sau feature (tránh `E0152`
  `duplicate panic_impl` — bài học `u1b-std` feature `demo`).
* `user/programs/uigw_qemu.rs` — `[[bin]] name = "uigw"`; `#[path]`-include
  `kernel/vifast-plat-common/src/ns_layout.rs` để dùng `ep::PS_U64`/`ep::REPLY_U64`, **không** hardcode
  ô (`check-boot-abi.py`) — y `shell.rs:38`, `fs_qemu.rs:88` `[V1:CODE]`.
* Chưa là member: thêm `[workspace]` rỗng như `fssrv`/`vishell`; Lead đăng ký member +
  `user/Cargo.lock` lúc merge (`D2-275` Q1 — agent **không** sửa 2 tệp đó).
* `R1` **không** áp `user/`/`tools/`; `user/` **thuộc** `SCAN_DIRS` ⇒ `.rs`/`.toml` mới cần SPDX 5
  dòng đầu `[V1:CODE]`.
**1.2 Slot + boot-init** — chọn **`MAX_PROCS 6→7`**, uigw ở **ô 6** (đuôi dải): không giành ô 3 của
`spawn` (`proc_spawn.rs:54`), `VSPACE_SLOTS`/`SLOTS` tự suy ra (`MAX_PROCS+2`). Hệ quả: `TCB_SLOTS`/
`SC_SLOTS` (`proc_abi.rs:55,57`) 5→7; 3 bảng `[_; MAX_PROCS]` của `user.rs`; nạp trong `proc_boot.rs`
**sau** `namesrv` (923 dòng, còn chỗ) kiểu `fs_task`/`net_task` (không đụng `[Task; 2]`); +1 KiB `.bss`
do `CAP_BUF` 1024 B/ô `[V1:CODE]`.
**1.3 Kênh serial ↔ uigw** (không cần driver/UART service mới):
* TX `put(&[u8])` = syscall 12 — kernel ghi **nguyên byte** (không kiểm UTF-8), trần **4096 B/lần**
  (`MAX_DEBUG_PUT`) `[V1:CODE]`.
* RX ring console 1P/1C `VA_CON_RING = 0x4300_0000`, 32 × 24 B = **768 B** (`conchan`), kernel map +
  `uart_console::attach(vspace)` — hiện chỉ `attach(shell.vspace)` ⇒ **một** người đọc.
* Khung **bắt buộc** `0x00 ++ frame::encode(payload)`: `encode` chỉ thêm `0x00` ở **cuối**, nên text
  chen giữa 2 khung bị dán vào đầu khung kế ⇒ `Corrupt` ⇒ **mất khung** (đúng ca
  `deframer_resyncs_after_garbage`); rác trước `0x00` tự bị loại.
* `ps`: `NBSend(ep::PS, PS_REQ)` → `Recv(ep::REPLY)` label `PS_REPLY` (0x603), 2 × u64 = 2 × 2 entry
  16 bit `(id<<5)|(state<<1)|suspended`, giải mã theo `shell.rs:488` `[V1:CODE]`.
## 2. Bridge host (`tools/vifast-uigw`)
* Nhánh `bridge` ở `src/main.rs` (124 dòng) + `src/bridge.rs` mới; `tools/` ngoài R1.
* **0 dep mới, 0 `unsafe`**: `std::net::TcpStream` (chardev socket) hoặc `std::fs::File`/stdin
  (pty/FIFO) + `Deframer`/`decode_event` sẵn có — không cần termios.
* QEMU (runner mới; runner cũ **không** đổi): `-display none` +
  `-chardev socket,id=uigw,host=127.0.0.1,port=N,server=on,wait=off -serial chardev:uigw`. Byte đi hai
  chiều trong **một** ống ⇒ bridge tee text console ra `--log` (cho `grep -a` của harness), đẩy khung
  vào `Gateway`, bơm byte vào guest (`--feed`).
* API nhỏ phải mở (đều trong đường dẫn miễn T2): `HostedServer` giữ `Hub` private ⇒ thêm
  `start_with(bind, ttl, backend)`/`backend_mut()`; `DemoWorkspace::ps` **hardcode** (`demo.rs:113`) ⇒
  thay bằng `ps_source`, **mặc định = chuỗi demo cũ** để 24 test G0 không đổi.
* Đường lui 0-kernel: `--ps-cmd` bơm `ps\n` rồi parse `^# shell: ps n=` + `^  pid=[0-9]+ state=` (mẫu
  thật `product-aarch64.sh:136`) ⇒ browser thấy danh sách **thật** của `product-riscv64` ngay hôm nay.
## 3. Lát dọc tối thiểu G1
Guest: `PS_REQ` → `PS_REPLY` → `Event::Snapshot` (root `Role::Root` + mỗi tiến trình một
`Role::ListItem` label `pid=N state=…`) → `put(0x00 ++ frame::encode(&encode_event(&ev)))`. Bridge
`decode_event` → `ClientMirror` → browser thấy `ps` thật. **`spec/`: 0 chạm** (`PS_REQ`/`PS_REPLY` + 2
endpoint là **nội bộ ảnh**, đúng khuôn `SPAWN_REPLY` của `KT-731`) ⇒ **không** cần DM ticket `spec/`;
chỉ `DM-02` cho slot.
Kernel tối thiểu: (a) `MAX_PROCS` + 2 bảng như §1.2; (b) `proc_uigw.rs` **mới** (cnode riêng 64 ô như
`proc_fs_srv`, copy `ep::PS`/`ep::REPLY`, TCB/SC ô 30, `Task`); (c) **2 endpoint riêng** cho uigw ở ô
cnode gốc **53/54** (bố cục dùng tới 52) — `ep::REPLY` dùng chung thì `wait_reply` của shell **vứt**
message lệch label (`shell.rs:444`) ⇒ mất reply, mà `MessageInfo` không mang sender nên không route
theo requester được; (d) `build.rs` +1 `Program` + 1 nhóm `--extern` (1364 dòng, còn ~136); (e)
`Cargo.toml` +1 feature `product-uigw`, `main.rs` +1 nhánh (591 dòng).
## 4. Test
* **Host (T0/T1, 0 QEMU)**: (i) `frame` encode/decode + `Deframer` với text chen giữa; (ii) giải mã
  `PS_REPLY` 2×u64 → entry + ca âm entry=0/state lạ; (iii) lõi uigw với `FakeKernel` sinh
  `Event::Snapshot` → `decode_event` → `ClientMirror` có node đúng `pid=`; (iv) bridge trên socketpair:
  text + khung lẫn nhau ⇒ **không** mất khung, log text đủ; (v) ca âm khung hỏng/thiếu `0x00` đầu ⇒
  bridge không panic, in `# bridge: drop frame=…`, client nhận `ps` rỗng.
* **E2E QEMU (G1-b, T2)**: runner mới `test/boot/uigw.sh` khuôn `iommu-user.sh` (boot **1 ảnh**, chấm
  dòng evidence, `--check-log` chấm lại không QEMU): `^# uigw: up ps=n=[1-9] …$`; bridge nhận ≥1 khung
  `Snapshot seq=… nodes=…`; client WS (`GatewayClient` sẵn có) thấy `pid=`. Ca âm: không bridge ⇒ uigw
  vẫn in `# uigw: …` không panic; mất chardev ⇒ `# uigw: no link` + `Exit` mã có tên.
* Ảnh sản phẩm **không** chứa harness (`D2-08`; `check-product-image.py` cấm `# TAP `/`not ok`) ⇒ chấm
  bằng **dòng evidence**, **không** đụng `expected.txt` (chỉ `ktest.sh` đọc).
* Thêm bước T2 ⇒ sửa `bin/lib/{gate,steps_gate}.sh` + `GATE_FAST_EXTRA_EXPECTED=45` (`bin/lib/consts.sh:23`),
  thêm `vifast-uigwsrv` vào vòng `cargo test -p` của `step_user_workspace` (`bin/lib/steps_check.sh:44`).
## 5. Rủi ro / điểm nghẽn
| # | Rủi ro | Cơ sở | Giảm |
|---|---|---|---|
| 1 | `MAX_PROCS` kín ⇒ đổi bố cục `.bss`/`VSPACE_SLOTS` | `user.rs:118` | `DM-02`; **T2 bắt buộc** (boot/layout) |
| 2 | `Gateway` trong guest **không vừa** heap U-mode | `MAX_EVENT_LOG=256`, `MAX_DEDUPE_PER_ACTOR=128` clone `Node`/`Event`; `HEAP_BYTES=8192` **bị ghim** bởi `product-riscv64.sh:387` | `Gateway` **ở host**, guest chỉ phát `Snapshot` |
| 3 | Ring console **một** người đọc, 768 B | `uart_console::attach(shell.vspace)` | G1 **chỉ TX**; browser→guest = `DM-03`/G2 |
| 4 | Trần `put` 4096 B; `MAX_FRAME` 256 KiB chỉ là trần decoder | `syscall.rs:109`, `frame.rs:10` | 6 tiến trình ≪ 4096 B ⇒ 1 `put`/khung; chưa chia mảnh |
| 5 | Text lai COBS ⇒ **mất khung** nếu thiếu `0x00` đầu | `frame.rs:21` | luật "`0x00` trước khung" + test (i)/(v) |
| 6 | `proc_rt.rs` = **1500 dòng = đúng trần R1** ⇒ 0 headroom | `wc -l` | dòng mới ở `proc_uigw.rs`; rút ≥ số dòng thêm khỏi `proc_rt.rs` (tiền lệ `KT-446`) |
| 7 | Reply dùng chung ⇒ nuốt reply của shell | `shell.rs:444` | 2 endpoint riêng (§3c) |
| 8 | `build-inputs` đổi, 24 test G0/T2 đỏ dây chuyền | `agent/STATE.md` | giữ **mặc định** `DemoWorkspace::ps` = chuỗi cũ |

**Đề nghị**: `KT-739` = **G1-a** (host: lõi `user/uigw` + `bridge` + 5 nhóm test; 4 đường dẫn miễn ⇒
T0/T1, không T2) rồi **KT-739b** (kernel: `DM-02`, `proc_uigw.rs`, `product-uigw`, `uigw.sh`, T2).
G1-a xong là browser đã thấy danh sách tiến trình **thật** qua `--ps-cmd`.
