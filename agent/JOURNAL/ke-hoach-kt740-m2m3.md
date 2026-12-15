# KT-740 M2/M3 — Kế hoạch thực thi & quyết định Lead (Chặng U2, `D2-373`)

**Chốt Lead 2026-12-15 (đêm)** — báo cáo khảo sát chỉ-đọc `u2-740-plan` (nguồn: code + `spec/protocols/{term,ns,proc}.vidl`; mọi `tệp:dòng` ở dưới là **tại thời điểm khảo sát** `@f1809aee`):

1. **Feature gate**: `MAX_PROCS` 6→12 chỉ dưới `profile-general` (KT-825); rig `proc_termsrv` + shell client gate bằng feature **riêng `term-srv`** (chỉ `product-general = [..., "term-srv"]`), KHÔNG kéo `product-smp`.
2. **R1 `proc_rt.rs` = 1500/1500 dòng**: ai chạm `proc_rt.rs` trước thì **dời khối `# product halt`/`# general:` (~1340-1500) sang tệp mới** (`proc_halt.rs`/`proc_ev.rs`) trước khi thêm dòng; ưu tiên KT-825 làm khi dựng rig.
3. **Endpoint cho shell**: khuôn **A1** — kernel copy cap `Endpoint` term sang root shell ô **53** (như `NET_EP_SLOT=45`, `proc_boot.rs:79-87`); shell `Call(53, …)`; termsrv vẫn tự đăng ký `"term"` với namesrv (`ns.vidl`).
4. **Quy ước reply**: termsrv **luôn `Send` reply** cho mọi request đã `Recv` (kể cả `put` lỗi ⇒ `encode_put_reply()` + log `# term: err=…`) để `Call` không deadlock; mỗi request phải `Frame.Unmap` + `CNode.Delete(window 13)`.
5. **Runner**: nối vào **`test/boot/product-general.sh`** (thêm neo `# term: up`, `# ns: register name=term`, `# term: put n=`, `# term: get status=0`, `# shell: echo term-ok` + thứ tự) — **không** tạo bước gate mới/không đổi `bin/lib/consts.sh`.
6. **`DM-04`**: giữ theo dõi, **không mở** cho M2/M3 (không resize/signal/stream blocking; `term.vidl` chỉ `put`/`get`; không sửa `spec/`).
7. **Biên slot**: KT-825 phải sửa `slot_index()` (hiện fallback 0 khi `slot ≥ MAX_PROCS`, `user.rs:194-200`) + loader từ chối biên trước khi M2 dùng slot 6.
8. **Không đổi**: `ns_layout::ROWS` thực tế `[Row; 14]` (`ns_layout.rs:63`, không phải 15), `tools/check-boot-abi.py`, `spec/*`, `user/termsrv` lõi M1; Mission `product-all` 0 đổi byte.

---

# KT-740 M2/M3 — Kế hoạch thực thi chi tiết (D2-373, Chặng U2)

Ngày lập: 2026-12-15 (giờ JST) — agent **chỉ-đọc** `u2-740-plan`. Không sửa tệp repo, không chạy cổng/QEMU/cargo build.
Nguồn sự thật: code + `spec/protocols/{term,ns,proc}.vidl`; trích dẫn theo `tệp:dòng` bên dưới.

## 0. Tóm tắt điều hành

| Mốc | Kết quả phải có | Phụ thuộc cứng | ƯL |
|---|---|---|---|
| **M2** | `termsrv.elf` U-mode nạp được trên `product-general`, đăng ký tên `"term"` với `namesrv` (`ns.vidl`), chạy `Recv/Send` trên Endpoint riêng, `Frame.Map` buffer cap của client vào VSpace mình, gọi 100% `vifast-termsrv` `TermSrv::handle`; runner thấy `# term: up …` + `# ns: register name=term …` | `KT-825` (slot 6 + `MAX_PROCS` profile-general) + sửa R1 `proc_rt.rs` | ~1,5 h |
| **M3** | `shell.elf` bản `profile-general` là client `term.vidl` (`put` cho output, `get` cho input); termsrv là **chủ ring UART** (`VA_CON_RING`) đọc input và drain output qua `DebugPutStr`; runner gõ `echo term-ok` qua serial → `# term:` evidence → `# shell: echo term-ok`; Mission `product-all` 0 đổi byte | M2 | ~1,25 h |
| Tổng | 3 h ngân sách `KT-740` (không tính `KT-825`) | | ~2,75–3 h |

Nguyên tắc: **không** sửa `spec/` (`term.vidl` chỉ `put`/`get`), **không** thêm syscall/ABI, **không** nới hằng Mission (`MAX_MAPPINGS=64`, `MAX_OBJECTS=256`, `MAX_PROCS=6`).

---

## 1. Đặc tả dây thực tế (chốt từ code/spec, không bịa)

### 1.1 `term.vidl` — chỉ 2 method
`spec/protocols/term.vidl:18-28`:
- `put`: `param len u32`, `cap text buffer`, `returns unit`.
- `get`: `param len u32`, `cap text buffer`, `returns u32 = status | (value << 8)`.
- `status` (KT-77c): `0 OK`, `1 END` (chưa có byte), `2 ERR` + mã lỗi ABI ở byte 1.
- Stub sinh `lib/vifast-idl/src/generated_term.rs`:
  - method id: `METHOD_PUT=0`, `METHOD_GET=1` (dòng 25-29); reply bit `0x8_0000` (dòng 20); `LABEL_MASK=0xF_FFFF`; `INFO_CAPS_SHIFT=20`; `INFO_LENGTH_SHIFT=28`.
  - `encode_put(len)`: `MR0=len`, `encode_info(METHOD_PUT, caps=1, length=1)` (dòng 88-93).
  - `encode_get(len)`: `MR0=len`, `encode_info(METHOD_GET, caps=1, length=1)` (dòng 95-100).
  - `decode(label,length,mr)`: từ chối `label & REPLY_BIT != 0`, `length != 1`, `MR0 > u32::MAX` (dòng 154-175).
  - reply `put`: `encode_info(METHOD_PUT|REPLY_BIT, 0, 0)`, MR = 0 (dòng 180-183); reply `get`: `encode_info(METHOD_GET|REPLY_BIT, 0, 1)`, `MR0 = value` (dòng 193-196).
- Lõi `user/termsrv/src/lib.rs`:
  - `INPUT_BYTES=256` (dòng 81), `OUTPUT_BYTES=1024` (dòng 84); `TermSrv::push_input` (303), `put` (311), `drain_output` (317), `get` (324), `handle(label, length, mr, Option<&mut [u8]>) -> Result<Reply, TermError>` (346); `Reply::encode()` (167); `status_ok/end/err` (dòng ~100-125).
  - `handle` fail-closed: decode hỏng ⇒ `Err(TermError::BadRequest)`; `put` `len==0`/`len>buf`/thiếu cap ⇒ `Err(InvalidArgument)`; `get` cùng điều kiện ⇒ `Ok(Reply::Get(status_err(5)))` (`0x0502`), không tiêu thụ input (lib.rs:346-390; `checked_buffer` ~393-408).
  - Hàng đợi tràn: `put`/`push_input` nhận phần còn trống, tăng `output_dropped`/`input_dropped`, **không panic** (lib.rs:185-250, 311-322).

### 1.2 `ns.vidl` — đăng ký `"term"`
`spec/protocols/ns.vidl:23-35` + `generated_ns.rs:96-110`:
- `register`: `bytes16` name (2 word LE) + `len` (MR2) ⇒ `length=3`, `caps=1`; **mang cap `Endpoint`** trong send window (`set_send_caps`), trả `u32 status`.
- `lookup`: `length=3`, `caps=0`; reply `caps=1`, `length=1`, `MR0=status`, **cap Endpoint cài vào receive window người gọi** (`reply_cap_count=1`).
- `unregister`: `length=3`, `caps=0`, `length=1` reply.
- Mã trả: `0 OK`, `1 InvalidCapability`, `5 InvalidArgument`, `7 SlotOccupied`, `8 SlotEmpty`, `14 Busy` (ns.vidl:15-18; namesrv_qemu.rs:485-500).
- Tên hợp lệ `[a-z0-9_-]{1,16}`, bảng tối đa `MAX_ENTRIES=8` (`user/namesrv/lib.rs:48`).
- Trình tự message termsrv cần:
  1. `Call(NS_EP=28, encode_register(field("term"), 4))` + `set_send_caps(&[term_ep_slot])` (hoặc `Recv`+`Send` nếu dùng endpoint riêng; namesrv phục vụ `Call` chặn, xem `user/fssrv/src/ns.rs:189-240`, `user/programs/fs_qemu.rs:740-795`).
  2. namesrv trả `MessageInfo` label `0|REPLY_BIT`, length 1, MR0 = status (namesrv_qemu.rs `reply()` dòng 220-250).
  3. Evidence namesrv in sẵn: `# ns: register name=term ep=<cptr> ok=1 cap=ok` (namesrv_qemu.rs:388) — runner neo dòng này.

---

## 2. M2 — `termsrv.elf` U-mode

### 2.1 Đặt bin ở đâu
- **Chọn `user/programs/termsrv_qemu.rs`** (không `user/termsrv/src/bin/`).
  Lý do: `kernel/vifast-kbin-riscv64/build.rs` biên dịch chương trình U-mode trực tiếp bằng `$RUSTC` từ `user/programs/` (`spec()` dùng `programs_dir`, build.rs:265-295, 342-365); mọi chương trình dịch vụ đều ở đó (`namesrv_qemu.rs`, `fs_qemu.rs`, `netsrv_qemu.rs`). Thư viện lõi `user/termsrv/src/lib.rs` được dựng thành `rlib` trong `build.rs` (khuôn `vifast_namesrv` tại build.rs:780-808).
- `user/termsrv/Cargo.toml` giữ nguyên `[lib]`; không thêm `[[bin]]` (tránh đăng ký `vifast-programs` và tránh clippy host trên code U-mode). `user/programs/Cargo.toml` chỉ thêm `cfg(shell_termsrv)` vào `check-cfg` (dòng 112-131) cho M3.

### 2.2 Khuôn gần nhất
`kernel/vifast-kbin-riscv64/src/proc_namesrv.rs` (462 dòng) là khuôn **gần nhất**:
- `rig()` tạo `Endpoint` + `Reply` (dòng 126-133); `build()` dựng CNode 64 ô, `SLOT_CSPACE=20`, `TCB_SLOT_SELF=10`, `SELF_VSPACE=35`, `NS_REPLY_SLOT=29`, `SC=30`, `IPC frame=45`, TCB/SC + `tcb_configure_with_ipc_buffer` + `sched_control_configure` + priority 7 (dòng 276-345); `load()` nạp ELF từ arena, tìm trang IPC buffer theo `USER_IPC_BUFFER_VA`, kiểm `check_ok/wx_pages/high_half_unmapped`, copy NS_EP, fail-closed có tên (dòng 348-453); `serve()` một lượt `turn` (dòng 234-245); `halt()` line (dòng 247-256).
- Chương trình U-mode U-mode template: `user/programs/namesrv_qemu.rs` (522 dòng): `#![no_std] #![no_main]`, `#![deny(unsafe_code)]` + `#[allow(unsafe_code)] #[no_mangle] _start` (dòng 50-56, 505-510), `init_ipc_buffer()`, `set_recv_window(WINDOW)` (dòng 92, 312), `Recv` chặn `syscall7(SYS_RECV, EP, REPLY_SLOT, …)` (dòng 327-340), `note_received(r[2])`, `read_received_caps()`, `info_label/info_length`, `SYS_SEND` reply (dòng 220-250).
- Cặp `Frame.Map`/`Frame.Unmap` + `CNode.Delete` cho buffer cap client: `user/programs/fs_qemu.rs:181-199, 1835-1905` (`CLIENT_BUF_VA=0x6060_0000`, `SLOT_CSPACE=20`, `SLOT_WINDOW_NVME0=13`, `Frame.Map` method 0, `Frame.Unmap` method 1, `CNode.Delete` method 4; flags `R|W|U`; dọn window cap **mỗi request** vì kernel bỏ qua cap khi ô đích bận — comment fs_qemu.rs:168-175).

### 2.3 Bố cục CSpace của `termsrv` (cnode riêng 64 ô)
| ô | cap | nguồn |
|---:|---|---|
| 10 | TCB self | retype `us` (như namesrv) |
| 20 | CNode self | `root_cap(cnode)` |
| 28 | `NS_EP` (copy từ cnode gốc) | chỉ khi namesrv đã up; `proc_namesrv::share_ns_ep`-khuôn (m.copy) |
| 29 | `Reply` | retype `ObjType::Reply` (như namesrv) |
| 30 | SchedContext | retype |
| 35 | VSpace của chính termsrv | loader `loaded.vspace` |
| 45 | Frame IPC buffer | loader `loaded.pages` tại `USER_IPC_BUFFER_VA` |
| 48 | `Endpoint` **term** (cap của chính dịch vụ) | rig tạo `ObjType::Endpoint` |
| 13..16 | receive window | `WINDOW=[13,14,15,16]` |
| 53 | (kernel copy) cap term endpoint trong **root cspace** cho shell | `proc_boot.rs` khuôn `NET_EP_SLOT=45` (proc_boot.rs:79-87) |

- **Không** đụng `ns_layout::ROWS` (`[Row; 14]`, ns_layout.rs:63) cho endpoint `term`: `net`/`fs`/`blk` cũng không có hàng trong bảng (chúng đăng ký runtime qua `ns.vidl`); `ns_layout` chỉ chứa endpoint do kernel cấp ô cố định. Slot 48 của termsrv và slot 53 root là hằng nội bộ ảnh (khuôn `NET_EP_SLOT`, `NET_REPLY_SLOT`, `SHELL_BUF_SLOT` — proc_boot.rs:79-87) → **không** cần sửa `tools/check-boot-abi.py`.
- Giá trị `[Row; 15]` trong câu hỏi Lead **không đúng với cây hiện tại**: `kernel/vifast-plat-common/src/ns_layout.rs:63` là `pub const ROWS: [Row; 14]`; `check-boot-abi.py` fixture `_K_ROWS` cũng 14 hàng (check-boot-abi.py:~520). Thêm hàng sẽ phải sửa cả selftest fixture — tránh.

### 2.4 `termsrv_qemu.rs` — vòng chạy
1. `init_ipc_buffer(); set_recv_window([13,14,15,16]);`
2. `let mut srv = TermSrv::new();` trên stack (bền qua các trap/Recv vì cùng user stack; `Task` chỉ lưu `TrapFrame`).
3. Nếu có `NS_EP` (rig cấp): đăng ký tên `"term"` bằng `Call(NS_EP, ns::encode_register(field("term"), 4))` + `set_send_caps(&[TERM_EP_SLOT])`; đọc reply `decode_register_reply`; nếu lỗi ⇒ in `# term: register err=<status> failclosed=1` (không panic). Nếu **không** có `NS_EP` (ảnh không NIC — namesrv nạp trễ): in `# term: ns=absent (khong dang ky)` và **vẫn phục vụ** `term.vidl`. (Quan trọng cho ca âm `product-general.sh --negative no-net`.)
4. In `# term: up ep=48 reply=29 window=13,14,15,16 ns=28 term=…`.
5. Vòng lặp có trần `MAX_TURNS` (khuôn namesrv `MAX_TURNS = 8_000_000`, namesrv_qemu.rs:102):
   a. **Đọc ring UART** (nếu rig map ring vào VSpace termsrv — xem §3): `Ring::new(Shm{base: VA_CON_RING})`; `ring.recv(&mut words)`; `conchan::unpack(&words, &mut slot)`; `srv.push_input(&slot[..count])` (crate `vifast_ring` + `vifast_virtio` rlib). Nếu ring chưa map/vắng: bỏ qua (fail-soft, evidence `input=none`).
   b. `syscall7(SYS_RECV, TERM_EP_SLOT, REPLY_SLOT, 0,0,0,0)`; `r[0]!=0` ⇒ `continue`/đếm lỗi (khuôn namesrv).
   c. `note_received(r[2])`; `let caps = read_received_caps();` `label=info_label(r[2]); length=info_length(r[2]); mr=[r[3..6]]`.
   d. Nếu `caps.count > 0`: map cap client `Frame` (window[0]=13) vào VSpace của chính termsrv: `syscall7(SYS_CALL, 13, info(FRAME_MAP=0, 0, false, 3), SELF_VSPACE=35, CLIENT_BUF_VA=0x6060_0000, R|W|U, 0)`; nếu map hỏng ⇒ `CNode.Delete(13)` và trả lỗi có tên.
   e. Chép tối đa `STAGE` byte (đề xuất 1024; xem rủi ro §6) từ `CLIENT_BUF_VA + TEXT_OFF(128)` vào `stage: [u8; STAGE]` bằng `peek_u64`/`poke_u64` (module shim `vifast_user_abi`; nếu build với `--cfg rt_alloc` có `MmioRegion` như fs_qemu, hoặc tự ghép word 8 B — **không unsafe**). Gọi `srv.handle(label, length, &mr, Some(&mut stage[..]))` — `len` do client gửi (MR0) được `checked_buffer` kiểm ≤ `stage.len()`; nếu client gửi `len > STAGE` ⇒ lỗi InvalidArgument fail-closed (xem §6).
   f. `Ok(Reply)` ⇒ `let (info,mr)=reply.encode();`; nếu `Get` và có buffer ⇒ chép `mr[0]` (status word) trả trong MR; chép `value_of(word)` byte kết quả từ `stage` ra `CLIENT_BUF_VA+TEXT_OFF` trước khi unmap.
   g. `Err(e)` (chỉ `put`/decode): in evidence `# term: err=<name> abi=<code> errors=<n>`; **vẫn gửi reply `encode_put_reply()`** nếu method là `put` (spec: `put returns unit`, server "nuốt lỗi và ghi log evidence" — termsrv/src/lib.rs:12-15, 40-42) để client `Call` không bị treo; với `get` lib đã trả `Reply::Get(ERR|5)`.
   h. `drain_output(&mut out)`: `let n = srv.drain_output(&mut out);` rồi in ra console bằng `vifast_user_abi::put(&out[..n])` (`DebugPutStr` 12 — xem §3 vì `put` này với shell sẽ thành vòng lặp: shell `put`→termsrv→`DebugPutStr`, không phải termsrv gọi term.vidl).
   i. Unmap (`Frame.Unmap` method 1, `SELF_VSPACE`, `CLIENT_BUF_VA`) và `CNode.Delete(13)` sau **mỗi** request; gửi reply `SYS_SEND` trên `REPLY_SLOT` với `info`/`mr` từ `Reply::encode()` (khuôn namesrv `reply()`).
   j. In evidence định kỳ / lần đầu: `# term: put n=<bytes> total=<n>` / `# term: get n=<bytes> status=<s>` / `# term: serve puts=… gets=… errors=… dropped=…` (đủ để runner neo; không in mỗi byte).
6. `#[panic_handler]` ⇒ in `# term: panic`, `exit(97)` (khuôn namesrv_qemu.rs:512-520).

### 2.5 Nối kernel / ảnh / builder
- **Feature**: thêm feature ảnh riêng, đề xuất `term-srv = []` (hoặc `product-term`) trong `kernel/vifast-kbin-riscv64/Cargo.toml`, và `product-general = ["product-all", "profile-general", "iommu", "term-srv"]` (Cargo.toml:104). Lý do: `product-all`/`product-fs`/`product-smp` giữ **0 đổi byte**; `product-smp` cũng dùng `profile-general` nên gate `profile-general` trần sẽ đội `termsrv` vào `product-smp` (ngoài DoD). Nếu Lead muốn đúng kế hoạch KT-825 (`#[cfg(feature = "profile-general")]`, KE-HOACH:136), cần chấp nhận `product-smp` thay đổi; **đề xuất `term-srv`**, và KT-825 dùng `product-general`/`profile-general,term-srv` cho ca 7 tác vụ.
- **`proc_termsrv.rs` mới** (~280-350 dòng, khuôn `proc_namesrv.rs` + `proc_fs_srv.rs`):
  - `pub static TERM_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/termsrv_qemu.elf"));`
  - `pub const SLOT_TERMSRV: usize = 6;` (chỉ hợp lệ khi `user::MAX_PROCS` profile-general ≥ 7; đặt trong module này như `proc_fs_srv::SLOT_FS=4` dòng 339, `proc_namesrv::SLOT=5` dòng 76 — không thêm hằng vào `proc_abi.rs` để tránh churn checker).
  - `rig()`: tạo `Endpoint` (term) + `Reply` (khuôn proc_namesrv.rs:126-133); đặt cap term endpoint vào root cspace ô `TERM_EP_SLOT=53` để shell `Call` (chỉ khi feature bật) và giữ cap để đưa vào cnode termsrv ô 48.
  - `build(...)`: cnode 64 ô; đặt self cspace 20, TCB 10, SC 30, self VSpace 35, IPC frame 45, Reply 29, term ep 48; copy `NS_EP` (28) nếu `ns_up`; `tcb_configure_with_ipc_buffer`; `sched_control_configure`; `tcb_set_priority(7,10)`; `start_tcb` (khuôn proc_namesrv.rs:276-345).
  - `load(...)`: `load_init_slot_with_stack(TERM_ELF, arena, SLOT_TERMSRV, 2_or_3)`; tìm IPC frame; `uart_console::attach(loaded.vspace)` (kernel map ring Frame vào VSpace termsrv, khuôn proc_boot.rs:288 gọi attach cho shell; `kernel/vifast-plat-riscv64/src/uart_console.rs:265-283`); build; copy NS_EP sang cnode termsrv nếu namesrv sống; in `# product term: rig=1 slot=6 tcb=… mappings=… ns=… ring=…`; `None` fail-closed có tên.
  - `pub struct Termsrv { task: Option<Task>, tcb: Option<ObjId>, exit: Option<u64> }`, `serve()` (khuôn `Namesrv::serve` proc_namesrv.rs:234-245), `halt()` line `# product halt term: u-mode_exit=… ran=…`.
- **`proc_boot.rs`** (923 dòng, còn ~577 dòng): thêm field `#[cfg(feature="term-srv")] pub(crate) termsrv: proc_termsrv::Termsrv` vào `Boot` (khuôn `ns` ở dòng 222); sau khối fs (`fs_ram_cap` dòng 778-795) và sau khi namesrv up (`ns_up` dòng 553-557), gọi `proc_termsrv::load(platform, rig.root, fs_ram_cap, ns_up)`; nếu fail ⇒ in dòng fail-closed, **không PANIC** (để ca âm no-net vẫn chạy; shell có fallback — xem §3). Thứ tự nạp: procsrv (0), shell (1), namesrv early (5), netsrv (2), probe (3), fs (4), termsrv (6) — termsrv nên nạp **sau fs** để dùng `fs_ram_cap` arena; không đốt `Untyped` mới (giữ `MAX_UNTYPEDS=6` Mission/`counts.untypeds` không đổi; `product-general` `GENERAL_MAX_UNTYPEDS=16`).
- **`proc_rt.rs`** (hiện **đúng 1500 dòng** — R1 `≤1500` `bin/lib/util.sh:145`): thêm `#[cfg(feature="term-srv")]` `let mut termsrv = boot.termsrv;` + `termsrv.serve()` sau `ns.serve()` dòng 1325 + dòng `termsrv.halt()` trong khối halt. **Bắt buộc** giải phóng ≥ ~5 dòng: dời khối in `# product halt`/`# general: …` (khoảng dòng 1340-1500, ~160 dòng) sang `proc_ev.rs` (130 dòng, khuôn hiện có `preempt_line`/`smp_line`…) hoặc file mới `proc_halt.rs`; hoặc gộp vào việc KT-825 đang phải sửa `proc_rt.rs` (KT-825 dự kiến chạm `proc_rt.rs`). **Đây là ràng buộc R1 phải xử lý ngay trong M2**, không thể thêm dòng nào vào `proc_rt.rs` trước khi dời.
- **`proc_abi.rs`**: không cần đổi (slot termsrv đặt trong `proc_termsrv.rs`; slot root 53 đặt `TERM_EP_SLOT` nội bộ trong `proc_boot.rs` cạnh `NET_EP_SLOT=45`, `SHELL_BUF_SLOT=51` dòng 79-87; shell copy hằng `53` như `netcmd` copy `REQ=45`). Nếu muốn một nguồn kernel↔userland cho 53, đặt trong `proc_abi.rs` và kiểm `check-boot-abi.py` (chỉ so các tên trong `_K_SLOT`/`SLOT_LOOP_NAMES`; hằng mới lạ không bị bắt — nhưng không cần).
- **`build.rs`** (1412 dòng):
  - Thêm khối dựng `termsrv_qemu.elf` (khuôn namesrv build.rs:774-821): rlib `vifast_user_abi` (libs[0]), `vifast_idl` (libs[4]), `vifast_termsrv` (`../../user/termsrv/src/lib.rs`, dep `vifast_idl`), `vifast_ring` (libs[3]), `vifast_virtio` (libs[5]); cờ `opt-level=z codegen-units=1 panic=abort`; `Program::new("termsrv_qemu.rs", "termsrv_qemu.elf", 0)`; `user::build(&spec(dir, &init_ld, &programs_dir, &term_sets, &term, &[]))`. Nếu dùng `init_namesrv.ld` để tiết kiệm trang: cân nhắc (product-general cap mapping 1024 không gấp; dùng `init_ld` mặc định an toàn hơn).
  - Thêm `WATCH` (build.rs:47-205): `../../user/programs/termsrv_qemu.rs`, `../../user/termsrv/src/lib.rs`, `../../lib/vifast-idl/src/generated_term.rs`, `../../lib/vifast-idl/src/generated_ns.rs` (hiện `WATCH` thiếu hai tệp `generated_term.rs`/`generated_ns.rs` — nợ sẵn, thêm luôn khi chạm), giữ `../../user/programs/shell.rs` đã có? (kiểm — `WATCH` hiện có `shell_cmds.rs`/`shell_fs.rs` nhưng **không** thấy `shell.rs`; cần thêm `../../user/programs/shell.rs` nếu sửa shell M3!).
  - `cargo::rerun_if_features(&["PROFILE_GENERAL", "TERM_SRV"])` (build.rs:255) — nếu thêm feature mới phải thêm tên vào đây (KT-76).
  - **Shell cfgs** (build.rs:350-365): chỉ thêm `("shell_termsrv", Some(true))` khi `cargo::feature("TERM_SRV")`; khi tắt, **không** thêm gì để dòng lệnh rustc của Mission shell **y hệt** hiện tại (0 đổi byte). `sets` (build.rs:330) thêm set thứ 7 `SET_SHELL_TERM=6` gồm user_abi + ring + virtio + **vifast_idl** (libs[4]) cho shell client dùng stub `term::encode_put/encode_get/decode_get_reply` + `ns::*` (nếu shell tự lookup) — Mission vẫn dùng `SET_SHELL=3` như cũ. `Program::new("shell.rs", "shell.elf", if TERM_SRV {6} else {3}).with(&shell_args)`.
- **Runner**:
  - **Đề xuất nối vào `test/boot/product-general.sh`** (không thêm bước cổng ⇒ không đổi `bin/lib/consts.sh`):
    - `boot()` (product-general.sh:279-334) hiện chỉ gửi `run /vishell.elf\n` sau `shell>` (dòng 303-318). Sửa để gửi thêm trước đó: `echo term-ok\n`; chờ `shell>`/`^# shell: echo term-ok$` (hoặc `# term:` put); sau đó mới gửi `run /vishell.elf\n` (vì `run` thay ảnh shell). Chú ý `# general:` vẫn tới sau `run`.
    - `check_positive()` (product-general.sh:337-420) thêm neo: `^# term: up `, `^# ns: register name=term .* ok=1`, `^# term: put n=[0-9]+`, `^# term: get status=0 ` (hoặc `# term: serve .* puts=[1-9]`), và thứ tự `# shell: echo term-ok` **sau** `# term: up`.
    - Ca âm `--negative no-net` (product-general.sh `negative_no_net` 493-560): must remain green; termsrv in `# term: ns=absent` line and shell fallback evidence (see §3.4).
  - Nếu muốn runner riêng `test/boot/termsrv.sh`: thêm `step_termsrv` `bin/lib/steps_gate.sh` + `lane_step` `bin/lib/gate.sh` + tăng `GATE_FAST_EXTRA_EXPECTED` 45→46 (`bin/lib/consts.sh:23`); nếu T2-only: thêm chuỗi vào `V2_T2_ONLY_STEPS` và tăng `T2_ONLY_STEPS_EXPECTED` 26→27 (`consts.sh:24`, kiểm `bin/lib/gate.sh:35-36`). **Không đề xuất** cho M2/M3 vì tăng thời gian T2 và chạm hằng cổng; nối product-general rẻ hơn và đúng DoD (`product-general`).
- **Không đổi** `bin/lib/steps_check.sh` (đã có test host `vifast-termsrv` dòng 123-126); `tools/check-boot-abi.py` không đổi (nếu không thêm hàng `ns_layout`).

---

## 3. M3 — `shell` làm client `term.vidl`

### 3.1 Hiện trạng shell (điểm đọc/ghi UART)
- `user/programs/shell.rs:175-175`: `const VA_CON_RING: u64 = 0x4300_0000;`; `Shm` adapter đọc/ghi bộ nhớ (dòng 222-241).
- `put` được import từ shim: `use vifast_user_abi::{… put, syscall7, SYS_NB_RECV, SYS_NB_SEND, SYS_YIELD}`, dòng 49-51; `put()` shim = syscall 12 `DebugPutStr` (`user/runtime/lib.rs:886-899`). Mọi output của shell đi qua `put`.
- Vòng chính: dòng 1757-1842: `ring.open()` (1759-1764), `match ring.recv(&mut words)` (1783), `conchan::unpack` (1785), ghép dòng `\n` → `run_line` (1795), `ERR_EMPTY` ⇒ nếu `cfg(shell_uart_ntfn)` `recv(NTFN_SLOT=44, REPLY_NONE)` (1830-1836) else `yield_cpu()`.
- `set_recv_window([1,2,3,5])` chỉ bật `cfg(all(shell_fs, shell_exec))` (dòng 1758; product-general có).
- `CMDS` (shell.rs:224-227) giữ nguyên nếu không thêm lệnh mới; kỳ vọng `# shell: help cmds=` không đổi (ktest/product-general không check cmds nhưng giữ an toàn).
- Shell có sẵn **cap `Frame` trang IPC buffer** tại ô **51** (`proc_boot.rs:342-360`, chỉ `all(product-fs, product-exec)` — product-general có), payload dùng offset **128** (`shell.rs:1371` `BUF_OFF=128`, `netcmd` 1356-1520) — dùng làm buffer `text` cho `term.vidl` (không cần cap mới, không tốn mapping mới).

### 3.2 Phương án A/B cho đường dữ liệu
- **Phương án A (đề xuất): termsrv là chủ ring UART; shell là client 2 chiều.**
  - **Output**: mọi `put(bytes)` của shell (bọc trong `#[cfg(shell_termsrv)] fn put`) copy `bytes` vào buffer `text` (trang IPC buffer shell offset 128) rồi `Call(term_ep, encode_put(len))` kèm cap 51; termsrv map → `TermSrv::handle` → `drain_output` → `DebugPutStr` ra UART. Client chờ reply unit (`put`) trước khi trả về để bảo đảm thứ tự.
  - **Input**: kernel map ring vào **cả** VSpace shell (`uart_console::attach(shell.vspace)` — proc_boot.rs:288) và VSpace termsrv (`attach(termsrv.vspace)` trong `proc_termsrv::load`). **Chỉ termsrv** gọi `Ring::recv` (shell `#[cfg(shell_termsrv)]` bỏ hẳn nhánh đọc ring, không `ring.open()`); termsrv `push_input(slot bytes)` rồi shell `Call(term_ep, encode_get(len))` kèm cap 51 nhận `status|value<<8`; `OK` ⇒ đọc `value` byte từ buffer offset 128. `END` ⇒ shell `yield_cpu()` (hoặc chờ notification sau 1 lượt yield — xem race §6). Không echo trừ khi shell tự in prompt `shell>`.
  - **Chủ ring**: ring vẫn do kernel sản xuất (`uart_console::rx` → `Ring::send`); trong U-mode **termsrv** là consumer duy nhất. Không cần chuyển device cap/không mở syscall mới; kernel chỉ cần thêm một lời `uart_console::attach(termsrv.vspace)` (mapping thêm 1 ô `MAX_MAPPINGS` — trên `product-general` cap 1024, không ảnh hưởng Mission vì gated).
- **Phương án B (không khả thi nếu không sửa spec): shell vẫn đọc ring UART, đẩy input cho termsrv.**
  `term.vidl` **không có method `push_input`** (chỉ `put`/`get` — spec). Không có cách trao byte shell→termsrv theo 0-ABI. Muốn B phải: (i) thêm method/IOCTL vào `term.vidl` ⇒ mở `DM-04` + duyệt A0 (`agent/DEMAND.md:14`, `D2-04`/`D2-22`), hoặc (ii) kernel gọi `push_input` — kernel không chạy `TermSrv` (lõi ở U-mode, "logic dịch vụ không ở kernel"). ⇒ **loại B cho M2/M3; A là đường duy nhất khớp spec hiện có.** Ghi chú cho U3 (`KT-829`): `inputsrv` sẽ là nguồn input (virtio-keyboard) đẩy vào termsrv; khi đó cần một đường U-mode→U-mode (hiện `inputsrv::TermIn` chỉ phục vụ `term.get` cho client — `user/inputsrv/src/term.rs:1-45`), sẽ là task riêng/DM-04.

### 3.3 Endpoint `term` cho shell: PA A1 vs A2
- **A1 (đề xuất, ít bộ phận chuyển động)**: kernel copy cap `Endpoint` term từ cnode termsrv (ô 48) sang **root cspace ô 53** (hằng nội bộ ảnh `TERM_EP_SLOT=53`, khuôn `NET_EP_SLOT=45`/`NET_REPLY_SLOT=48` ở proc_boot.rs:79-87 và netcmd shell.rs:1364-1371 dùng `REQ=45`, `NET_REPLY=48`). Shell gọi thẳng `Call(53, …)`; termsrv vẫn **tự đăng ký** `"term"` với `namesrv` qua `ns.vidl` (đủ DoD "đăng ký tên qua ns.vidl") — có thể thêm 1 lượt `lookup("term")` từ chính termsrv hoặc một client nhỏ để in evidence `# ns: lookup name=term ok=1` (không bắt buộc cho DoD; `namesrv` đã in `# ns: register name=term … ok=1`).
- **A2 (thuần `ns.vidl` hơn, nhiều việc hơn)**: shell tự `Call(NS_EP=28, ns::encode_lookup("term"))` (cần `vifast_idl` trong set shell, hoặc tự viết wire), đặt receive window sang **ô trống** e.g. `[53,54,55,56]` (vì `set_recv_window([1,2,3,5])` hiện toàn ô **đã có cap** — kernel `plan_cap_transfer` bỏ qua cap khi ô đích bận: `kernel/vifast-core/src/ipc.rs:491-512`, `core_capxfer.rs:54-61`), rồi `CNode.Move` reply cap khỏi window[0] sang ô riêng (khuôn `fs_qemu.rs:811-858` `move_blk_cap`) hoặc dùng luôn window[0] rồi lần lookup sau window bận. Rủi ro: đụng receive window của shell (`[1,2,3,5]`) và cspace root; thêm `vifast_idl`/wire vào shell.
- **Đề xuất**: M2/M3 dùng **A1**; A2/danh sách lookup để sau (hoặc làm ngay nếu Lead muốn shell tự lookup; khi đó phải thêm `vifast_idl` vào set shell và sửa `set_recv_window` chỉ nhánh `shell_termsrv` — 0 ảnh hưởng Mission vì cfg).

### 3.4 Shell client `termcmd` (trong `shell.rs` hoặc `mod termcmd` như `netcmd`)
- `#[cfg(shell_termsrv)] mod termcmd { … }`:
  - hằng: `TERM_EP=53`, `BUF_CAP=51`, `BUF_OFF=128`, `TEXT_MAX` (đề xuất 1024), `REPLY_BIT=0x8_0000`, `LABEL_MASK=0xF_FFFF`, `INFO_LEN_SHIFT=28`.
  - `put_txt(bytes)`: copy vào `IPC_BUFFER_VA + BUF_OFF` (dùng word `poke_u64`, ghép byte — 0 unsafe); `set_send_caps(&[BUF_CAP])`; `Call(TERM_EP, vifast_idl::term::encode_put(len))`; chờ reply? `Call` chặn trả thẳng `(err, info, mr)` — kiểm `err==0 && label==(0|REPLY_BIT)`; lỗi ⇒ `put` fallback `DebugPutStr` + đếm.
  - `get_txt(out, max)`: copy `max` byte? `get` chỉ cần ghi `len` (≤ max) vào buffer rồi `Call(TERM_EP, term::encode_get(len))`; đọc reply `MR0`; `status_of/ value_of`; nếu `status==OK` và `value>0` copy từ buffer offset 128 về `out`; trả `status`.
  - **Fallback khi termsrv vắng** (ô 53 rỗng ⇒ `Call` trả `InvalidCapability=1` ngay, không chặn): `put` in bằng `DebugPutStr`; evidence `# shell: term absent fallback=debug` (chỉ khi `shell_termsrv`). Điều này giữ ca âm `no-net`/rig hỏng không treo shell; ca dương vẫn phải đi đường term (runner kiểm `# term: put`).
- **Thay `put`**: ở đầu `shell.rs`, thay import `put` bằng `#[cfg(not(shell_termsrv))] use vifast_user_abi::put;` và `#[cfg(shell_termsrv)]` định nghĩa `fn put(bytes: &[u8])` gọi `termcmd::put_txt(bytes)` (các module con `shell_cmds.rs`/`shell_fs.rs` đang `use super::put` — shell_cmds.rs:14, shell_fs.rs:11 — nên wrapper root tự áp dụng cho cả lệnh FS). `put_hex`/`put_u64` vẫn nội bộ shell, không đổi.
- **Thay vòng input** (`_start` shell.rs:1757-1842): `#[cfg(shell_termsrv)]`:
  - bỏ `let ring = Ring::new(Shm…)`/`ring.open()`/`ring.recv` (hoặc giữ biến `_ring` câm? tránh unused warning: cfg hẳn).
  - `let mut inbuf = [0u8; MAX_LINE]; loop { match termcmd::get_txt(&mut inbuf, MAX_LINE) { OK(n) => { for b in &inbuf[..n] { …ghi `line`/`\n` → `run_line`… (cùng logic dòng hiện có, tách helper `feed` để không chép lần hai) } }, END => { yield_cpu(); }, ERR => { put(b"# shell: term get ERR\n"); yield_cpu(); } } }`
  - `NTFN_SLOT=44` vẫn do kernel phát khi UART RX (`proc_rt.rs:968` `signal_shell_uart`; `signal_shell_uart(tasks[T_SHELL].exited, &mut uart_notify)`), nhưng shell_termsrv **không** cần chặn trên notification: `yield_cpu()` sau `END` cho termsrv lượt kế tiếp; nếu muốn tiết kiệm, gọi `get` lại một lần sau `yield` rồi mới `recv(NTFN)` — tránh race mất input (§6.4).
- **Không** thêm lệnh shell mới; `CMDS` giữ nguyên; output `# shell: …` vẫn đúng văn bản (dấu vết đổi đường dây, không đổi kịch bản). Shell `_start` in `# shell: up…`/`shell>` qua `put` → qua termsrv; vì termsrv đã sẵn sàng trong vòng kernel (load trong `proc_boot::boot` trước vòng chính), `Call` đầu tiên chặn 1–2 lượt rồi được trả lời (kernel vòng chính `turn` shell → Blocked, sau đó `termsrv.serve()` → Reply; `Stop::Blocked` của shell được phép trên `profile-general`, proc_rt.rs:1049-1056).

---

## 4. Test đỏ-trước & thứ tự + ước lượng

### 4.1 Host test (T0)
- Đã có 8 test `user/termsrv/tests/term_v0.rs` (`grep -c '#\[test\]'` = 8); `bin/lib/steps_check.sh:123-126` chạy `cargo test -p vifast-termsrv`. M2/M3 **không** thêm host test bắt buộc cho U-mode glue (không chạy host được); có thể thêm 1 host test cho `status`/wire đã có — tránh sửa test vô ích. (Không nới test, không `#[ignore]`.)
- Nếu muốn "đỏ trước" ở tầng host cho phần logic thuần: thêm hàm/struct thuần (ví dụ bộ giải `term.vidl` request/đáp của client) vào crate `vifast-termsrv` + test host (thêm file test, không xóa test cũ) — tùy chọn, không bắt buộc.

### 4.2 QEMU/runner evidence (đỏ → xanh)
- **M2 đỏ-trước**: thêm vào `product-general.sh` `check_positive` neo `^# term: up ` + `^# ns: register name=term .* ok=1` + `^# term: put n=` (và in termsrv line trong `Boot`/`halt`). Chạy trên ảnh **cũ** (`git` hiện tại) ⇒ **ĐỎ** vì thiếu các dòng này (đúng D2-05: test đỏ trước; không commit test xanh giả). Sau M2: ảnh product-general chạy `termsrv.elf` in `# term: up …`, namesrv in `# ns: register name=term ep=… ok=1 cap=ok`; shell chưa client (vẫn `DebugPutStr`/ring) ⇒ `# term: put n=` **chưa** có ⇒ có thể tách 2 bậc: red M2 = thiếu `# term: up`; red M3 = thiếu `# term: put`/`# term: get`.
- **M3 đỏ-trước**: runner gửi `echo term-ok\n` trước `run /vishell.elf`, neo: `^# term: up `, `^# ns: register name=term `, `^# term: put n=[0-9]+`, `^# term: get status=0 .*`, `^# shell: echo term-ok$`, và kiểm thứ tự `# term: up` < `# term: put` < `# shell: echo term-ok`; ca dương cũ `# general:`/`# general ok=1`/`mappings_peak>64` giữ (đỉnh mappings tăng là chấp nhận được; đọc số thật từ log, không viết tay). Trên ảnh M2 (chưa shell client) ⇒ `# shell: echo term-ok` vẫn có (shell cũ in DebugPutStr) nhưng **không** có `# term: put`/`# term: get` ⇒ ĐỎ đúng chỗ.
- Gợi ý evidence dòng termsrv (đặt định dạng ổn định, không đo tay):
  - `# term: up ep=48 reply=29 window=13,14,15,16 ns=28 term=…`
  - `# term: put n=<bytes> total=<n> dropped=<n>` (lần đầu hoặc mỗi lần; put từ shell)
  - `# term: get status=<0|1|2> n=<bytes>` (khi shell get được byte; `status=0`)
  - `# term: serve puts=<n> gets=<n> bytes=<n> errors=<n> input_bytes=<n> ring=<0|1>` (khi halt hoặc mỗi 256 lượt)
  - `# term: err=<name> abi=<code> errors=<n>` (fail-closed)
- **Ước lượng giờ**:
  - M2: `proc_termsrv.rs` 250-350 dòng + rig/build + `termsrv_qemu.rs` 250-350 dòng + build.rs rlib/Program/WATCH + `proc_rt.rs` dời khối R1 + runner neo: **1,5-2 h** (rủi ro chính: R1 `proc_rt`, thứ tự nạp, `Frame.Map`/window cleanup).
  - M3: `termcmd` + `put` wrapper + vòng input + shell set + runner input script + kiểm chứng: **1-1,25 h** (rủi ro: race notification/ring, `Call` deadlock khi put lỗi, `# shell: up` trước khi termsrv Ready).
  - Tổng **2,5-3,25 h** (ngân sách `KT-740` 3 h) — cần chạy song song cẩn thận với `KT-825` (cả hai chạm `proc_rt`/`proc_boot`/build.rs/`user::MAX_PROCS`; đề xuất KT-825 làm trước phần `MAX_PROCS` 6→12 profile-general + sửa R1, KT-740 M2 dùng nền đó).

### 4.3 Thứ tự thực hiện đề xuất (mỗi bước ≤ 30-45 phút)
1. (KT-825 giao diện) `user::MAX_PROCS` profile-general 6→12 + `slot_index`/loader kiểm biên + sửa R1 `proc_rt.rs` + test đỏ-trước (xem §6.2).
2. M2a: `build.rs` thêm rlib `vifast_termsrv`, Program `termsrv_qemu.elf`, WATCH, feature `term-srv`; `termsrv_qemu.rs` v1 (chỉ in `# term: up`, Recv/Send trả unit, chưa ring) → `cargo`/T0 build; thấy ELF.
3. M2b: `proc_termsrv.rs` + `proc_boot.rs` + `proc_rt.rs` gọi serve + `attach(termsrv.vspace)`; runner hiện `# term: up`/`# ns: register name=term` (đỏ trước trên ảnh cũ, xanh sau).
4. M2c: `Frame.Map`/staging/`TermSrv::handle`/drain output + `CNode.Delete` window; test `put` từ một client tối giản (test trong termsrv? hoặc shell tạm) — QEMU evidence `# term: put n=`.
5. M3a: `termcmd` + `put` wrapper + buffer cap 51; `echo` qua serial; termsrv drain output.
6. M3b: termsrv đọc ring (`Ring`/`conchan`/`push_input`) + shell `get` loop; `echo term-ok` đi trọn `UART → termsrv → shell → termsrv → UART`; runner neo + thứ tự.
7. Chạy `./bin/vifast check` (T0/T1 theo lịch), rồi **T2 `--no-cache` gom cụm** sau khi KT-825/740/826/827 hợp nhất + 1 lượt `nightly --core`; không chạy nightly lẻ.

---

## 5. Mâu thuẫn / điểm mù / rủi ro (cần chốt)

| # | Điểm | Bằng chứng | Đề xuất |
|---|---|---|---|
| 1 | **`proc_rt.rs` đã đúng 1500/1500 dòng** — thêm 1 dòng là R1 đỏ | `wc -l kernel/vifast-kbin-riscv64/src/proc_rt.rs` = 1500; `bin/lib/util.sh:145` R1 ≤1500 | Dời khối `# product halt`/`# general:` (~1340-1500) sang `proc_ev.rs`/`proc_halt.rs` trong M2 (hoặc để KT-825 làm cùng); hạ `proc_rt.rs` xuống ≤~1350 rồi mới thêm call termsrv |
| 2 | **KT-825 "trần 6 từ chối tác vụ thứ 7" không đúng code**: `slot_index()` **âm thầm fallback 0** khi `slot ≥ MAX_PROCS`, loader không từ chối | `kernel/vifast-plat-riscv64/src/user.rs:194-200`; `load.rs:66-72` gọi `set_load_slot(slot)` không kiểm biên | KT-825 phải thêm kiểm biên/fail-closed ở `load_init_slot_with_stack`/`set_load_slot` (hoặc `LoadError` mới) + test đỏ-trước đúng "slot 6 bị từ chối"; nếu không, termsrv slot 6 sẽ **đè bảng dải của slot 0** (procsrv) → `DebugPutStr` sai VSpace, hỏng cả ảnh |
| 3 | **`MAX_PROCS = 6` + product-general dùng kín 6/6 ô**: procsrv 0, shell 1, netsrv 2, PCI probe 3, fs 4, namesrv 5 | `user.rs:118`; `proc_abi.rs:35,37,223`; `proc_boot.rs:108` (`SLOT_PCI=3`); `proc_fs_srv.rs:339` (`SLOT_FS=4`); `proc_namesrv.rs:76` (`SLOT=5`) | M2 **không bắt đầu** nếu KT-825 chưa nâng `MAX_PROCS`/bảng (`RANGE_SLOTS` 131, `CAP_LEN` 229, `CAP_BUF` 231, `VSPACE_SLOTS` user_run.rs:183) trên `profile-general`; dùng slot 6 |
| 4 | **`ns_layout::ROWS` là `[Row; 14]`** (không phải 15) và không cần hàng `term` | `ns_layout.rs:63`; `check-boot-abi.py` fixture `_K_ROWS` 14 hàng | Không sửa `ns_layout`/`check-boot-abi.py`; dùng hằng nội bộ ảnh cho endpoint root 53 (khuôn `NET_EP_SLOT=45`, `SHELL_BUF_SLOT=51` — proc_boot.rs:79-87) |
| 5 | **`term.vidl` chỉ có `put`/`get`**; không có `push_input`, không echo, không resize/signal/stream; `put` không có trường lỗi | `spec/protocols/term.vidl:18-28`; `user/termsrv/src/lib.rs:26-55`; `agent/DEMAND.md:12-14` | Giữ 0-ABI, **không sửa spec**; `DM-04` giữ trạng thái theo dõi — không mở trong M2/M3; mọi nhu cầu resize/Ctrl-C/stream blocking ⇒ task mới + test đỏ + A0 duyệt |
| 6 | **Không có đường shell→termsrv cho input** ⇒ chỉ PA A (termsrv đọc ring) khả thi nếu không sửa spec | `term.vidl`; DM-04 | Chọn A; kernel map ring cho termsrv (`uart_console::attach(termsrv.vspace)` — uart_console.rs:265-283) và **shell ngừng** `Ring::recv` (chỉ termsrv consumer); nếu giữ shell đọc ring song song ⇒ mất slot/mất byte |
| 7 | **Race notification vs termsrv đọc ring**: kernel `rx_window` → `signal_shell_uart` ở mỗi vòng; shell và termsrv chạy tuần tự; shell `get` END trước khi termsrv `push_input` → nếu shell chặn `recv(NTFN)` sẽ **mất input** (không có signal mới) | `proc_rt.rs:968` (signal shell); shell.rs:1830-1836; vòng turn `proc_rt.rs:1049-1056,1325-1335` | Trong `shell_termsrv`: sau `END` gọi `yield_cpu()` (không chặn notification trần); hoặc `yield` 1 lượt rồi `get` lại trước khi `recv(NTFN)`. Không sửa kernel cho việc này ở M3 |
| 8 | **`Call` chặn + server không reply ⇒ treo tới watchdog 600 s**: `put` lỗi decode (`handle` trả `Err`) spec không có trường lỗi; nếu termsrv im lặng, shell Blocked vĩnh viễn | `termsrv/src/lib.rs:12-15,40-55`; `proc_rt.rs` watchdog 1496-1499 | Quy ước termsrv: **mọi** request đã `Recv` (kể cả `put` lỗi) đều `Send` reply — `put` lỗi vẫn gửi `encode_put_reply()` (unit) + log `# term: err=…` (đúng "nuốt lỗi + evidence" của spec); decode lạ (BadRequest) cũng nên reply unit/ERR để không deadlock, hoặc client dùng NBSend+bounded NBRecv (khuôn `netcmd`/`u1b-std Bounded`) — đề xuất quy ước reply-luôn cho M2, client `Call` |
| 9 | **`Frame.Map` cap client + receive window**: kernel bỏ qua cap khi ô window đích đang bận; nếu không `CNode.Delete(13)` sau mỗi request ⇒ request thứ 2 mất cap **im lặng** | `fs_qemu.rs:168-175,1842-1905`; `kernel/vifast-core/src/ipc.rs:491-512`; `core_capxfer.rs:54-61` | Bắt buộc: map → stage → handle → unmap → `CNode.Delete(13)` **mỗi request**; nếu map hỏng vẫn `CNode.Delete(13)` |
| 10 | **`STAGE` nhỏ hơn buffer thật**: `term.vidl` nói buffer cap của client (trang 4 KiB), `len` có thể tới ~3.968; lõi `TermSrv` nhận `Option<&mut [u8]>` | `term.vidl:18-28`; `termsrv/src/lib.rs:346-390` | Đề xuất `STAGE=1024` (bằng `OUTPUT_BYTES`) hoặc 4096 nếu đo stack; ghi rõ trần trong evidence; `len > STAGE` ⇒ `InvalidArgument` fail-closed (client shell chỉ gửi `MAX_LINE=64`, output line ngắn nên 1024 dư); không nới gì |
| 11 | **Arena nạp termsrv**: `product-general` dùng `Untyped` 8 MiB (`fs_ram_cap`) cho fs/exec/namesrv; `MAX_UNTYPEDS=6` Mission/`GENERAL_MAX_UNTYPEDS=16` general; không đốt khe mới | `proc_boot.rs:778-795,861-880`; `kernel/vifast-core/src/vm/mod.rs:105`; `product-general.sh` check `# general: untypeds=…` | Nạp `termsrv_qemu.elf` từ `fs_ram_cap` (như exec/fs) — **không** gọi `add_untyped` mới; stack 2-3 trang; kiểm `# general: untypeds` không tăng |
| 12 | **Rủi ro `.corespace`/mapping**: thêm Task/state + mapping (text pages + stack + IPC + ring + PageTable) trên product-general; trần mapping là `mappings_cap=1024` (RAM 128M) nhưng runner `product-general.sh` còn check `mappings_peak > 64` và budget; thêm termsrv có thể làm tăng đỉnh (chấp nhận) nhưng không vượt cap | `product-general.sh:337-420` (reads `mappings_peak`, `endpoints_cap=32 mappings_cap=1024`, `untypeds`); `kernel/vifast-core/src/store.rs:452-459`; `vm/mod.rs:99,105,107`; `machine.rs:50,57,61` | Đo `mappings_peak`/`untypeds` sau M2/M3 từ log (không viết tay); nếu vượt/vượt gần cap ⇒ dùng linker `init_namesrv.ld`/giảm stack trước khi nghĩ tới nới (nới cap là việc KT-825, chỉ profile-general) |
| 13 | **Ca âm `no-net`**: namesrv **không up lúc boot** (nạp trễ sau `exec` — `proc_namesrv::early` trả `(state,false)` khi `net_ram_early=None`) | `proc_boot.rs:546-557`; `proc_namesrv.rs:348-380,455-472`; product-general.sh `negative_no_net` | `proc_termsrv::rig/build` phải chịu được `NS_EP` vắng: không copy NS_EP, termsrv vẫn serve `term.vidl`, in `# term: ns=absent (khong dang ky)`; shell fallback `DebugPutStr` khi ô 53 rỗng (Call trả `InvalidCapability` ngay) — 0 PANIC, 0 treo; `--negative no-net` vẫn xanh |
| 14 | **Build.rs `WATCH` thiếu tệp**: không thấy `generated_term.rs`, `generated_ns.rs`, `shell.rs` trong `WATCH`; `rerun_if_features` chỉ `PROFILE_GENERAL` | `build.rs:47-205,255`; grep cho thấy `WATCH` chỉ có `generated.rs`/`generated_pager.rs` | Thêm `WATCH`: `user/programs/termsrv_qemu.rs`, `user/termsrv/src/lib.rs`, `lib/vifast-idl/src/generated_term.rs`, `lib/vifast-idl/src/generated_ns.rs`, `user/programs/shell.rs`; thêm feature mới vào `rerun_if_features` (nếu dùng `term-srv`) |
| 15 | **Shell Mission 0 đổi byte**: thêm cfg/args/set cho shell có nguy cơ đổi ELF Mission | `build.rs:350-365`; `steps_check.sh:44-50` lint flags | Chỉ thêm `shell_termsrv`/`vifast_idl`/set mới khi `TERM_SRV` bật; khi tắt danh sách `shell_args`/set y hệt; thêm `cfg(shell_termsrv)` vào `user/programs/Cargo.toml` `check-cfg` (lint-only, không đổi ELF); xác nhận `product-all` build/so sánh trước-sau (nếu repo có pin, chạy `repro-build.sh`/so sha) |
| 16 | **Feature gate**: KT-825 viết `proc_termsrv` `#[cfg(feature="profile-general")]`, nhưng `product-smp` cũng bật profile-general ⇒ termsrv sẽ lọt vào `product-smp` (ngoài DoD, đổi ảnh đang xanh) | `kernel/.../Cargo.toml:104,112`; KE-HOACH:136 | Đề xuất feature `term-srv` riêng, `product-general = [..., "term-srv"]`; KT-825 dùng `product-general` cho ca ≥7 tác vụ. Nếu Lead muốn theo đúng chữ kế hoạch (`profile-general`), chấp nhận ảnh hưởng `product-smp` và chạy lại runner đó |
| 17 | **`inputsrv` đã có `term.vidl` riêng** (`TermIn` trả byte cho `get`, tên `"input"`) — không dùng `vifast-termsrv`; U3 sẽ cần hợp nhất | `user/inputsrv/src/term.rs:1-45,197-310`; `user/gpusrv/src/term.rs:8-46` | M2/M3 chỉ tên `"term"`; `namesrv` `MAX_ENTRIES=8` hiện `fs`,`blk`,`net` (và `input` chỉ ảnh product-input) — `term` còn chỗ; không đụng `inputsrv`; ghi chú KT-829 |
| 18 | **`shell.rs` 1850 dòng / Run R1 chỉ kernel/lib/sim** — không bị R1 nhưng cần giữ gọn | `bin/lib/util.sh:79` `R1_DIRS="kernel lib sim/vifast-sim/src"`; `wc -l shell.rs` 1850 | Đặt client vào `mod termcmd` (khuôn `mod netcmd`/`shell_cmds`), tránh phình shell; nếu tách `termcmd.rs` phải thêm vào `WATCH`/`user/programs/Cargo.toml` không cần (module private) và build.rs không cần (cùng crate bin) |
| 19 | **Test red-first không được sửa `accept()`/kỳ vọng harness để xanh**; runner product-general đang có nhiều neo, dễ vỡ thứ tự | AGENTS §4.2–4.5; product-general.sh `check_positive` ordering lines 344-360 | Chỉ **thêm** neo mới; không nới/đổi neo cũ; giữ thứ tự `# ns: lookup name=net ok=1` sau vishell/bigfile; lệnh `echo term-ok` gửi trước `run /vishell.elf` |

---

## 6. Câu hỏi cho Lead (chốt trước khi code)

1. **Feature gate**: chọn `term-srv` (chỉ `product-general`) hay đúng kế hoạch KT-825 `profile-general` (kéo `product-smp`)? Đề xuất `term-srv`; ai sở hữu `proc_rt.rs`/`proc_boot.rs` khi KT-825 và KT-740 sửa song song (R1 buộc dời khối halt)?
2. **Ai làm R1**: dời khối `# product halt`/`# general:` khỏi `proc_rt.rs` nằm trong KT-740 M2 hay KT-825? Nếu là KT-825, cần commit trước khi M2 chạm `proc_rt.rs`.
3. **Slot shell nhận term**: A1 kernel copy endpoint sang root ô **53** (nhanh, khuôn `NET_EP_SLOT`) hay A2 shell tự `ns.lookup("term")` + receive window `[53..56]` + `CNode.Move`? Đề xuất A1; nếu A2 thì thêm `vifast_idl` vào set shell (Mission vẫn 0 đổi).
4. **`put` lỗi/`Call`**: chấp thuận quy ước "mọi request `Recv` đều `Send` reply" (put lỗi vẫn gửi unit + log) để không deadlock, hay muốn client dùng `NBSend`+bounded `NBRecv` như `netcmd`/u1b-std Bounded?
5. **Runner**: nối vào `test/boot/product-general.sh` (không đổi `consts.sh`) hay tạo `test/boot/termsrv.sh` và tăng `GATE_FAST_EXTRA_EXPECTED` 45→46 (và T2-only nếu cần)? Đề xuất nối product-general.
6. **`DM-04`**: xác nhận M2/M3 **không** mở `DM-04` (không resize/signal/stream blocking; chỉ `put`/`get` có sẵn) — mọi nhu cầu đó tách task sau.
7. **KT-825 `slot` biên**: xác nhận `load_init_slot_with_stack` phải từ chối slot ≥ `MAX_PROCS` (hiện `slot_index` fallback 0 — §5#2) và test đỏ-trước của KT-825 nhắm đúng điểm này, trước khi M2 dùng slot 6.

---

## 7. Danh sách tệp/hàm:dòng cần chạm (tóm tắt)

| Tệp | Vị trí hiện tại | Việc |
|---|---|---|
| `user/programs/termsrv_qemu.rs` | mới (khuôn `user/programs/namesrv_qemu.rs`) | chương trình U-mode `termsrv`: `init_ipc_buffer`, `set_recv_window([13,14,15,16])`, `ns.register("term")` (nếu có `NS_EP`), `Recv`/`Send`, map buffer cap, `TermSrv::handle`, drain→`DebugPutStr`, ring→`push_input`, evidence `# term:` |
| `user/programs/shell.rs` | import `put` 49-51; `VA_CON_RING` 175; `Shm` 222-241; vòng chính 1757-1842; `set_recv_window` 1758; `netcmd` 1356-1520 | `#[cfg(shell_termsrv)]` `mod termcmd` (TERM_EP=53, BUF_CAP=51, BUF_OFF=128, `put`/`get` qua `Call`), `fn put` wrapper, vòng input `get`+yield, fallback evidence |
| `user/programs/Cargo.toml` | `check-cfg` 112-131 | thêm `"cfg(shell_termsrv)"` |
| `user/termsrv/src/lib.rs` | 346 `handle`, 303 `push_input`, 317 `drain_output`, 167 `encode`, 81/84 | **không sửa** (M1); chỉ dùng |
| `kernel/vifast-kbin-riscv64/Cargo.toml` | 104 `product-general = [...]` | thêm feature `term-srv = []`; `product-general += "term-srv"` |
| `kernel/vifast-kbin-riscv64/src/proc_termsrv.rs` | mới (~280-350 dòng; khuôn `proc_namesrv.rs:126,276,348,234`) | `TERM_ELF`, `SLOT_TERMSRV=6`, `rig/build/load/serve/halt`, `attach(termsrv.vspace)`, copy `NS_EP` nếu `ns_up`, endpoint root 53 |
| `kernel/vifast-kbin-riscv64/src/proc_boot.rs` | `Boot` 198-232 (thêm field), `fs_ram_cap` 778-795, `ns_up` 553-557, `Boot{…}` 890-923 | nạp `termsrv` sau fs/namesrv; fail-closed có tên |
| `kernel/vifast-kbin-riscv64/src/proc_rt.rs` | 1500 dòng; `ns.serve()` 1325; khối halt ~1340-1500 | dời khối halt/general sang `proc_ev.rs`/`proc_halt.rs` (R1); thêm `termsrv.serve()` + `termsrv.halt()` |
| `kernel/vifast-kbin-riscv64/build.rs` | `WATCH` 47-205; `rerun_if_features` 255; `sets` 330; `shell_args` 350-365; build namesrv 774-821 | thêm rlib `vifast_termsrv`, Program `termsrv_qemu.elf`, WATCH 5 tệp, feature `TERM_SRV`, set shell mới + `("shell_termsrv", Some(true))` chỉ khi bật |
| `kernel/vifast-kbin-riscv64/src/main.rs` | `mod proc_namesrv` 546 (vùng mod cuối 507-591) | thêm `#[cfg(feature="term-srv")] mod proc_termsrv;` (giữ thứ tự/panic location) |
| `kernel/vifast-plat-riscv64/src/user.rs` | `MAX_PROCS=6` 118; `slot_index` 194-200; `RANGE_SLOTS` 131; `CAP_LEN` 229; `CAP_BUF` 231 | (KT-825) nâng profile-general 12 + kiểm biên thay fallback 0; M2 phụ thuộc |
| `kernel/vifast-plat-riscv64/src/user_run.rs` | `VSPACE_SLOTS = MAX_PROCS + 2` 183 | tự giãn khi MAX_PROCS đổi (KT-825 kiểm) |
| `kernel/vifast-plat-riscv64/src/uart_console.rs` | `attach(vspace)` 265-283 | dùng từ `proc_termsrv::load` (không sửa) |
| `kernel/vifast-plat-common/src/ns_layout.rs` | `ROWS [Row; 14]` 63 | **không đổi** |
| `kernel/vifast-kbin-riscv64/src/proc_abi.rs` | `NS_EP=28` 73; `SLOT_NETSRV=2` 223; `SLOT_PROCSRV/SHELL/CHILD` 35-39 | **không cần đổi** (slot 53/48/6 đặt nội bộ module/ảnh) |
| `test/boot/product-general.sh` | `write_script` 211; `boot()` 279-334; `check_positive` 337-420; `negative_no_net` 493-560 | gửi `echo term-ok` trước `run /vishell.elf`; thêm neo `# term: up`, `# ns: register name=term`, `# term: put n=`, `# term: get status=0`, `# shell: echo term-ok` + thứ tự; giữ ca âm no-net |
| `bin/lib/consts.sh` | `GATE_FAST_EXTRA_EXPECTED=45` 23; `T2_ONLY_STEPS_EXPECTED=26` 24 | chỉ đổi nếu tạo bước runner mới (đề xuất **không** đổi) |
| `tools/check-boot-abi.py` | `_K_SLOT`/`_K_ROWS` ~492-530; `SLOT_LOOP_NAMES` 81-90 | **không đổi** (không thêm hằng bố cục/ns_layout) |
| `bin/lib/steps_check.sh` | `step_user_workspace` 44-50; test `vifast-termsrv` 123-126 | (tùy chọn) thêm `--cfg shell_termsrv` vào flags lint? đề xuất giữ nguyên; đã có test host |
| `user/termsrv/tests/term_v0.rs` | 8 test (`grep -c '#\[test\]'`=8) | **không sửa/xóa**; nếu thêm test mới chỉ thêm ca |

---

## 8. Chữ ký/hằng chính xác dùng khi code (trích mã)

```rust
// lib/vifast-idl/src/generated_term.rs
METHOD_PUT = 0; METHOD_GET = 1; REPLY_BIT = 0x8_0000; LABEL_MASK = 0xF_FFFF;
encode_put(len) => (encode_info(0, 1, 1), [len, 0, 0, 0])
encode_get(len) => (encode_info(1, 1, 1), [len, 0, 0, 0])
encode_put_reply() => (encode_info(0x8_0000, 0, 0), [0;4])
encode_get_reply(v) => (encode_info(0x8_0001, 0, 1), [v, 0, 0, 0])
// status word: 0 OK | bytes<<8 ; 1 END ; 2 | abi_code<<8 (abi_code 5 = InvalidArgument)

// lib/vifast-idl/src/generated_ns.rs
encode_register(name[16], len) => (encode_info(0, 1, 3), [w0,w1,len,0])
encode_lookup(name[16], len)   => (encode_info(1, 0, 3), [w0,w1,len,0])
encode_register_reply(st) => (encode_info(0x8_0000, 0, 1), [st,0,0,0])
encode_lookup_reply(st)   => (encode_info(0x8_0001, 1, 1), [st,0,0,0]) + cap window[0]

// Frame.Map/Unmap (spec/abi.toml object Frame)
FRAME_MAP_METHOD = 0 (MR0=vspace, MR1=va, MR2=flags R|W|U, MR3=0; length=3, caps=0)
FRAME_UNMAP_METHOD = 1 (MR0=vspace, MR1=va; length=2)
CNODE_DELETE_METHOD = 4 (MR0=slot; length=1)
// termsrv cnode: 10 TCB, 20 CNode self, 28 NS_EP, 29 Reply, 30 SC, 35 VSpace, 45 IPC frame, 48 term Endpoint, 13..16 window
// shell/root: TERM_EP_SLOT = 53 (copy), BUF_CAP = 51 (Frame IPC buffer của shell), TEXT_OFF = 128
```

Kết thúc báo cáo. Không tệp nào trong repo bị sửa (agent chỉ-đọc).
