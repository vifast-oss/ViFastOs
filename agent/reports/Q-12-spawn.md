# `Q-12` / `KT-731` — `spawn(path, argv)` cho shell, **không đổi ABI**

**Trạng thái:** REVIEW (Agent 2 dòng OS soạn cho Lead/Agent 0). **Nhánh:** `task/q12-spawn`, base
`5e5a92ae`. **Môi trường:** worktree `/private/tmp/vifast-wt/1`. **Đã `git add`, CHƯA commit** (theo
uỷ quyền: stage rồi Lead commit). **Tệp luật đã đọc:** `AGENTS.md` §4/§6.1/§9,
`spec/protocols/proc.vidl` (chỉ đọc), `agent/JOURNAL/recon-spawn.md`,
`kernel/vifast-kbin-riscv64/src/{proc_exec,proc_rt,proc_abi}.rs`,
`user/programs/{shell,procsrv}.rs`, `test/boot/product-riscv64.sh`.

## 1. Kết luận

- **Đạt**: shell có lệnh `spawn <path> [args…]` tạo **tiến trình mới** (VSpace + `Tcb` +
  `SchedContext` riêng), trả `pid` = **ObjId của TCB con**, `wait <pid>` nhận **mã thoát của con**;
  **ảnh shell không bị thay** (gõ tiếp được lệnh sau `spawn`).
- **Không đổi ABI**: không sửa `spec/` (không thêm syscall/method/MR), không đụng
  `kernel/vifast-core` và `lib/`; stream dùng **lại** `EXEC_DATA`/`EXEC_ARGS`/`EXEC_END` + `ARGV_BUF`
  của `Q-4`; chỉ thêm **hai nhãn nội bộ ảnh** `SPAWN_BEGIN`/`SPAWN_REPLY` trong `proc_abi.rs`.
- **`argv[0] = path` CHỈ ở `spawn`** (Lead chốt theo recon): `run`/`runfs`/`exec` giữ **nguyên**
  `argc` ⇒ hai kỳ vọng trong `product-riscv64.sh` (số đối số của `run` có và không có tham số) không
  phải sửa một dòng.
- **Không nới ngưỡng nào**: `MAX_PROCS`/`MAX_MAPPINGS`/`MAX_OBJECTS`/`MAX_TCBS`/trần `R1`… giữ
  nguyên (xem §3 về việc **mượn ô** thay vì nâng biên).

## 2. Layout `spawn` (cùng khuôn `exec`, khác **đích** của `END`)

```text
shell (U-mode)                         kernel (vòng chạy proc_rt)                  procsrv (U-mode)
────────────────────────────────────── ─────────────────────────────────────────── ────────────────
spawn /hello.elf a b
  OP_STAT (tệp có? size/kind)
  SPAWN_BEGIN(size, path)  ──────────► proc_exec::poll  (đặt STREAM_SPAWN, ghép path)
  EXEC_ARGS(argc, bytes)   ──────────► poll             (ghép vào ARGV_BUF; trần argc = MAX trừ một)
  EXEC_DATA (khối ELF)     ──────────► poll             (ghép vào ELF_BUF dùng lại)
  EXEC_END                 ──────────► poll ⇒ Poll::Spawn { bytes }
                                        └─ proc_spawn::run  (NGOÀI khoá Machine)
                                           • load_init_slot_with_stack(…, SLOT_SPAWN, một trang)
                                             ⇒ VSpace + PageTable + Frame MỚI (ảnh shell nguyên)
                                           • write_spawn_argv: argv[0] = path, rồi các đối số
                                           • retype Tcb + SchedContext
                                             (ô SPAWN_TCB_SLOT / SPAWN_SC_SLOT)
                                             configure → fault_ep → affinity/home → SC → start_tcb
                                           • tf = { sp = USER_STACK_TOP, a0 = khối argv,
                                                    sepc = e_entry, a1 bằng không (không envp) }
  SPAWN_REPLY(err, pid)    ◄────────── reply trên ep::REPLY (LUÔN trả lời, kể cả thành công)
  in "# shell: spawn path=… pid=… argv n=…"
                                        mỗi vòng: turn(Task con) ⇒ con chạy
  wait <pid>               ────────────► (không qua kernel) ─────────────────────► procsrv: tra EXIT_PID
  "# shell: wait pid=… code=…" ◄──────────────────────────────────────────────── REPLY_WAIT(code)
```

Khác `exec` **đúng ba điểm** (bảng này là hợp đồng của module):

| | `exec` (`run`/`runfs`/`exec`) | `spawn` (`Q-12`) |
|---|---|---|
| đích của `EXEC_END` | `Tcb.Exec` **thay** ảnh shell | `proc_spawn` nạp **VSpace mới** vào ô bảng dải `SLOT_SPAWN` |
| TCB/SC | giữ TCB của shell | **cặp mới** (không mượn `T_VICTIM`) |
| `argv[0]` | không có (argc = số đối số người dùng) | **= path** (kernel chèn) |
| reply | chỉ khi lỗi (`EXEC_REPLY`) | **luôn** (`SPAWN_REPLY(err, pid)`) |

## 3. Slot dùng — **mượn ô của probe PCI**, không nâng `MAX_PROCS`

`user::MAX_PROCS` là **hằng bố cục** và ảnh sản phẩm đã dùng **đủ** số ô (procsrv, shell, netsrv,
probe PCI, `fs_qemu`, `namesrv`). Nâng biên là đổi bộ nhớ `.bss`/`VSPACE_SLOTS` ⇒ cần Lead duyệt
riêng; vì vậy `Q-12` **mượn ô của probe PCI** (`proc_spawn::SLOT_SPAWN`), hợp lệ vì probe nạp
**trước** shell rồi `release()` **toàn bộ** VSpace/trang của nó (`proc_boot`, `KT-420e`). Bảng dải
của ô được `loading_ranges().reset()` xoá ở mỗi lần nạp ⇒ không còn dấu vết của probe.

Cap của cặp TCB/SC mới nằm ở **ô trống** của cnode gốc (`SPAWN_TCB_SLOT`, `SPAWN_SC_SLOT`) — đã tra
mọi `put_cap` trong crate để chắc không đè bố cục nào (ô của `BootCapLayout`, `LOOP_*`, `EXEC_*`,
`SHELL_NTFN_SLOT`, `POWER_CTRL_SLOT`, các ô `blk.vidl` đều **khác**). `MAX_TCBS` và
`MAX_SCHED_CONTEXTS` còn dư lớn nên cặp mới **không** phải mượn `T_VICTIM` — đúng phương án Lead
cho phép khi footprint cho phép (số đo ngân sách ở khối `scope=` §5).

## 4. `argv[0]` và trần đối số

- **Chỉ `spawn`** chèn `argv[0] = path` (ở **kernel**, không phải shell): `spawn /hello.elf a b` cho
  khối `argv` bắt đầu bằng đường dẫn, đúng quy ước POSIX; `run /hello.elf a b` **không** đổi (khối
  `argv` của `Q-4` giữ nguyên — bằng chứng ở khối `scope=` §5).
- Trần **một nguồn**: `proc_exec::MAX_PATH`/`ARGV_MAX_ARGS`/`ARGV_MAX_BYTES` (nay `pub(crate)` để
  `proc_spawn` dùng **cùng** số, không chép). Vì `argv[0]` chiếm **một** ô nên ở chế độ `spawn` số
  đối số **người dùng** tối đa là `ARGV_MAX_ARGS` trừ **một** (shell và kernel kiểm **cùng** hằng).
- Khối `argv` **không** đổi vùng đã đóng băng của trang IPC buffer: vẫn ở `ARGV_OFFSET`; hằng
  `ARGV_BLOCK_BYTES` được **tính lại** để bao cả `argv[0]` (thêm **một** ô bảng + `MAX_PATH` byte +
  `NUL`), và `const _: () = assert!(…)` vẫn đòi **khối + đầu trang nằm trong một trang** — đây là
  phép kiểm **chặt hơn**, không phải nới ngưỡng (không hằng cổng nào đổi).
- `a1` bằng **không** = "không envp" (chốt của recon §4): không chương trình nào đọc `a1`, và nó
  không thuộc ABI.

## 5. Bằng chứng đo được

Runner mới `test/boot/spawn.sh` (một boot `product-all`, seed `/hello.elf` lên đĩa bằng
`vifast-fsutil`, bơm lệnh qua FIFO UART, chờ **evidence của khách** giữa các lệnh):

```text scope=agent/JOURNAL/q12/spawn-run.txt
# spawn.sh: checks=20 fails=0 pid=197 image=/private/tmp/vifast-wt/1/kernel/target/riscv64gc-unknown-none-elf/release/vifast-kbin-riscv64 log=/var/folders/jp/05hgrzxj65bgh355l2zs2zz80000gn/T//q12-spawn.55174/q12-spawn.log
```

Bốn dòng **quyết định** (cùng một log khách, trích nguyên văn):

```text scope=agent/JOURNAL/q12/spawn.log
# product spawn: path=/hello.elf pid=197 tcb=197 va_slot=3 tcb_slot=15 sc_slot=19 bytes=8536 entry=0x40000138 vspace=185 argv=3 pages=4 check=1 objects=142 caps=141 mappings=58
# product spawn exit: pid=197 stop=exit code=0
# shell: spawn path=/hello.elf pid=197 argv n=3
# shell: wait pid=197 code=0
```

`argv[0] = path` (đúng dạng yêu cầu) + shell **sống tiếp** (echo sau `spawn`) + hai ca âm **có
tên**:

```text scope=agent/JOURNAL/q12/spawn.log
# hello: argv n=3 a=/hello.elf b=a c=b
# shell: echo spawn-sync
# shell: echo after
# shell: spawn err=2
# shell: spawn err=10
```

Thoát sạch, **không** dòng `PANIC`, và ảnh **có** đường `spawn` (dòng halt riêng, **không** đổi
dòng `# product halt exec:` mà `product-riscv64.sh` neo):

```text scope=agent/JOURNAL/q12/spawn.log
# product halt: shell_exit=0 fault_seen=1 events=5 ps_replies=0 ps_n=0 kill_suspend=0 proc_up=1 rx_windows=717 rx_irqs=7 rx_bytes=112 rx_late=0 ring_used=0 ring_head=8 ring_tail=8 ring_ok=1
# product halt spawn: spawns=1
```

Hai lần chạy **độc lập** cho **cùng** một kết quả: `agent/JOURNAL/q12/spawn.log` (lần thứ hai) và
`agent/JOURNAL/q12/spawn-run1.log` (lần thứ nhất) trùng **từng ký tự** ở mọi dòng evidence — `pid`,
VSpace, số object/cap/mapping **không** đổi giữa hai lần ⇒ đường nạp tất định, không flake.

### Hồi quy `product-riscv64.sh` (`Q-4` **không đổi**)

```text scope=agent/JOURNAL/q12/product-run.txt
# product-riscv64: checks=79 fails=0 image=/private/tmp/vifast-wt/1/kernel/target/riscv64gc-unknown-none-elf/release/vifast-kbin-riscv64 log=/var/folders/jp/05hgrzxj65bgh355l2zs2zz80000gn/T//kt342-product.55263/kt343-product.log
```

```text scope=agent/JOURNAL/q12/product.log
# product exec: path=/hello.elf src=fs bytes=8536 pid=1 tcb=11 old_entry=0x4000697a new_entry=0x40000138 old_vspace=14 new_vspace=197 freed_frames=13 new_pages=4 frames=59->50 objects=132->122 caps=134->125 mappings=54->44 check=1
RUN OK
# hello: argv n=2 a=a b=b
# product halt exec: execs=1
# product halt spawn: spawns=0
```

Ca **không đối số** vẫn nguyên trên ba boot khác của cùng runner (đại diện):

```text scope=agent/JOURNAL/q12/product-groups.log
# hello: argv n=0
```

### `./bin/vifast check` (T0, không QEMU)

```text scope=agent/JOURNAL/q12/check-tail.txt
# step-time-total   314793 ms  TỔNG check
CHECK_EXIT=0
```

## 6. Tệp chạm

| tệp | thay đổi |
|---|---|
| `kernel/vifast-kbin-riscv64/src/proc_spawn.rs` | **mới** — nạp ELF + cấp TCB/SC + khối `argv` + reply + hai dòng evidence + `Outcome`/`Made` |
| `kernel/vifast-kbin-riscv64/src/proc_ev.rs` | **mới** — `stop_name`/`stop_code` + `# product thread:` + bốn dòng `# preempt:`/`# smp:`/`# perhart:`/`# tlb:` (**dời nguyên văn** khỏi `proc_rt.rs`) |
| `kernel/vifast-kbin-riscv64/src/proc_rt.rs` | call-site `Poll::Spawn` + **một** lượt `turn` cho con + `# product halt spawn:`; sau khi dời sang `proc_ev.rs` thì tệp **đúng** mức trần `R1` (`rules: PASS`) — vẫn **không** vượt, nhưng hết dư địa: task sau phải dời thêm trước khi thêm dòng |
| `kernel/vifast-kbin-riscv64/src/proc_exec.rs` | `STREAM_SPAWN` (chế độ), `Poll::Spawn`, trần `argc` theo chế độ, `write_argv_block_with` (tiền tố `argv[0]`), `stream`/`with_elf`/`with_args`/`write_spawn_argv`, `MAX_PATH`/`ARGV_MAX_ARGS` → `pub(crate)` |
| `kernel/vifast-kbin-riscv64/src/proc_abi.rs` | **hai nhãn** `SPAWN_BEGIN`/`SPAWN_REPLY` (nội bộ ảnh, `spec/` **không** đụng) |
| `user/programs/shell.rs` | `cmd_spawn` (nhánh có FS + nhánh không FS), dispatch `spawn `, `help`, `CMDS`, dòng `# shell: up cmds=…` |
| `test/boot/spawn.sh` | **mới** — runner một boot (bảng kiểm fail-closed, ca âm, không `PANIC`) |

**Không thay đổi** ở `spec/`, `kernel/vifast-core`, `lib/` (ràng buộc của task).

## 7. Giới hạn và nợ (có tên, không giấu)

- **Một `spawn` mỗi boot**: ô bảng dải là tài nguyên **đơn**; `spawn` lần hai bị từ chối **có tên**
  `Busy` (`ERR_BUSY`) thay vì ghi đè (ghi đè = rò VSpace/Frame + con cũ không có lượt nào). Muốn
  nhiều con phải cấp ô động + thu hồi VSpace khi con `Exit` — **chưa** làm.
- **Không thu hồi** VSpace/trang của con sau `Exit`: TCB về `Inactive` theo `FaultKind::Exit` (đúng
  hợp đồng core), còn VSpace/Frame sống tới halt. Cùng lớp nợ với `Tcb.Exec` (bundle `KT-429` tái
  dùng object, không trả VSpace của ảnh cũ).
- `ps` **không** liệt kê con (bảng `PS_REPLY` chỉ đọc các TCB kernel dựng) và `kill` chỉ treo
  `T_VICTIM` ⇒ `kill <pid con>` **không** hứa; `wait <pid>` thì **đúng** vì `procsrv` đếm
  `FaultKind::Exit` **theo `pid`**.
- Fault U-mode của **con** trên ảnh Mission vẫn theo chính sách fatal cũ (chỉ `profile-general` bật
  pager `KT-474b`); con của runner không fault nên chưa có ca. Muốn "con chết không kéo kernel" thì
  phải bật pager cho ảnh Mission — việc của task khác.
- `spawn` **không** cấp cap cho con (cspace dùng chung như ảnh `exec`): con chỉ dùng
  `DebugPutStr`/`Exit`. Đường `procsrv` **typed** (`Spawn(path, len)` trong `spec/protocols/proc.vidl`)
  vẫn là hợp đồng **chưa cài** — `Q-12` **không** mở đường thứ hai; muốn cài phải qua Agent 0
  (`D2-04`/`D2-22`) + regen IDL.
- Mã `NotFound` cho "đường dẫn sai" do **shell** quyết định (nó `OP_STAT` trước): FS báo
  `FsError::NotFound` ⇒ shell ánh xạ về **cùng** số với `ExecError::NotFound` của kernel. Kernel
  **không** nhận stream của tệp không tồn tại, nên nhánh `NotFound` phía kernel là **không tới
  được** (không có mã chết trong `proc_spawn`).
- **Dòng `# product thread:` chưa được chạy lại**: nó dời **nguyên văn** sang `proc_ev.rs` (định
  dạng chuỗi **y nguyên**), nhưng runner phủ dòng đó là `vishell.sh` — lần này **chưa** chạy (hạn
  QEMU của task). Bốn dòng `# preempt:`/`# smp:`/`# perhart:`/`# tlb:` của cùng lần dời **đã** có
  trong log `product-riscv64.sh` (khối §5), nên chỉ còn đúng một dòng cần T1/T2 xác nhận.
- **Bằng chứng T2 chưa hiệu lực**: `product-riscv64.sh` xanh **toàn bộ** phép kiểm nhưng
  `REV-GATE: REFUSE reason=dirty` vì cây **chưa commit** ⇒ exit là mã "TỪ CHỐI ĐO" (đúng
  `D2-125.3`). Lead commit rồi chạy lại là điều kiện để log thành bằng chứng nghiệm thu.

## 8. Kiểm đã chạy (T0)

- `./bin/vifast check` → **xanh** (dòng `CHECK_EXIT` trong khối §5 bằng không) — gồm `cargo fmt`, clippy
  host-testable, luật cấu trúc `R1`…`R5`, bảng đối chiếu số ↔ khối `scope=`.
- `cargo build --release` cho **sáu** tổ hợp feature `product-shell`/`product-fs`/`product-exec`/
  `product-all`/`product-general`/`product-smp` và ảnh test `suite-user` → **không** lỗi/cảnh báo
  mới (mọi nhánh `#[cfg]` của `cmd_spawn`, `proc_spawn`, `proc_ev` đều biên dịch).
- QEMU: **ba** phiên (`spawn.sh` hai lần + `product-riscv64.sh` một lần), mỗi phiên tự `kill` đúng
  `$QPID` của nó trong `trap cleanup` — **không** `pkill -f qemu-system`; không còn FIFO/đĩa mồ côi.
- `check` chạy trên cây **chốt mã**; các lần sửa tài liệu sau đó (đồng bộ số với log) được kiểm
  lại bằng `tools/verify-numbers.py` đủ năm luật → xanh.
- **Chưa chạy** `gate --dev`/`gate --fast` (T1/T2): theo phân công, Lead chạy sau khi commit — và
  T2 là bước **bắt buộc** trước khi gọi là ứng viên nghiệm thu.
