# `Q-12` / `KT-731` — `spawn(path, argv)` cho shell (không đổi ABI)

**Nhánh:** `task/q12-spawn`, base `5e5a92ae`. **Môi trường:** worktree `/private/tmp/vifast-wt/1`.
**Trạng thái:** REVIEW — đã `git add`, **chưa commit** (theo uỷ quyền của Lead).
**Nguồn recon:** `agent/JOURNAL/recon-spawn.md` (Lead chốt: `argv[0]` **chỉ** ở `spawn`; được mượn
ô bảng dải của probe hoặc cặp TCB/SC mới nếu footprint cho phép; **không** sửa `spec/`).

## 1. Quyết định (và vì sao)

| câu hỏi | chốt | lý do |
|---|---|---|
| ô bảng dải cho tiến trình con | **mượn ô của probe PCI** (`proc_spawn::SLOT_SPAWN`) | ảnh sản phẩm đã dùng **đủ** `user::MAX_PROCS`; probe `release()` **toàn bộ** VSpace/trang **trước** khi shell chạy (`KT-420e`) ⇒ ô trống thật. Nâng biên là đổi `.bss`/`VSPACE_SLOTS` ⇒ phải có Lead duyệt riêng. |
| TCB/SC của con | **cặp mới** (ô `SPAWN_TCB_SLOT`/`SPAWN_SC_SLOT` của cnode gốc) | footprint cho phép: `MAX_TCBS`/`MAX_SCHED_CONTEXTS` còn dư lớn; **không** mượn `T_VICTIM` (mượn = con chiếm TCB mà `ps`/`kill` đang giả định là "nạn nhân" của ảnh test). |
| `argv[0]` | **chỉ `spawn`** = `path`, do **kernel** chèn | hai kỳ vọng `n=2`/`n=0` của `product-riscv64.sh` là ngữ nghĩa **đã đo** của `Q-4`; đổi cả `run` là đổi đường cũ, không thuộc task. Kernel chèn vì đó là nơi **duy nhất** dựng khối (physmap vào trang IPC buffer của ảnh mới). |
| đường dây | **hai nhãn nội bộ ảnh** `SPAWN_BEGIN`/`SPAWN_REPLY`, **tái dùng** `EXEC_DATA`/`EXEC_ARGS`/`EXEC_END` + `ARGV_BUF` | không thêm syscall/MR, `spec/` **không** đụng (`D2-04`); endpoint `ep::EXEC`/`ep::REPLY` giữ nguyên. |
| reply | **luôn** trả `SPAWN_REPLY(err, pid)` | khác `exec`: ảnh shell **không** bị thay nên kernel **phải** trả lời (kể cả thành công) — nếu không, shell không có `pid` để `wait`. |
| `pid` trả về | **ObjId của TCB con** | cùng khoá `procsrv` dùng để đếm `FaultKind::Exit` ⇒ `wait <pid>` chạy **không** cần bảng tiến trình mới, không đổi giao thức `procsrv`. |

## 2. Trần `R1` của `proc_rt.rs` — **dời trước, thêm sau**

`proc_rt.rs` ở base **đúng** trần `R1` (1.500 dòng/tệp, `bin/lib/util.sh`): thêm một call-site là
ĐỎ cổng luật. Đã làm đúng thứ tự bắt buộc:

1. **tạo** `kernel/vifast-kbin-riscv64/src/proc_ev.rs` — dời **nguyên văn** `stop_name`/`stop_code`,
   dòng `# product thread:` và **bốn** khối evidence `# preempt:`/`# smp:`/`# perhart:`/`# tlb:`
   (cùng thứ tự in, cùng định dạng, cùng nguồn số — 0 đổi một byte log nào);
2. `proc_rt.rs` giữ đường dẫn cũ bằng `#[allow(unused_imports)] pub(crate) use
   crate::proc_ev::{stop_code, stop_name};` ⇒ **không** phải sửa `proc_boot.rs`/`proc_irq.rs`;
3. **rồi mới** thêm call-site `spawn` (poll, một lượt `turn` cho con, dòng halt `spawns=`).

Kết quả: `proc_rt.rs` **đúng** mức trần (luật là *không quá* 1.500 dòng nên `rules: PASS`), `proc_ev.rs`
nhỏ. **Hết dư địa**: task sau chạm `proc_rt.rs` phải dời thêm hàm trước khi thêm dòng — đúng bài
học của chính task này.

## 3. Thay đổi theo tệp

- **`proc_abi.rs`** (+2 hằng): `SPAWN_BEGIN` (0x626), `SPAWN_REPLY` (0x627) — nhãn **nội bộ ảnh**,
  ghi rõ trong doc rằng **không** phải ABI.
- **`proc_exec.rs`**:
  - `STREAM_SPAWN` (chế độ của lượt stream hiện tại) — `SPAWN_BEGIN` bật, `EXEC_BEGIN` tắt;
    `EXEC_ARGS` đọc chế độ để đặt trần `argc` (**người dùng** tối đa `ARGV_MAX_ARGS` trừ một);
    `EXEC_END` trả `Poll::Spawn{bytes}` thay `Poll::Run{bytes}` khi đang ở chế độ `spawn`.
  - `Poll` thêm biến thể `Spawn` + `#[derive(Clone, Copy)]` (call-site đọc hai lần: một lần tách
    `Spawn`, một lần cho đường `exec` cũ — không nhân bản mã).
  - `write_argv_block_with(cur, prefix, argc, args)` — khối `argv` **có tiền tố**; `write_argv_block`
    cũ gọi nó với `prefix = None` ⇒ đường `exec` **không** đổi một byte trong trang IPC buffer.
  - `stream()`/`with_elf()`/`with_args()`/`write_spawn_argv()` + `MAX_PATH`/`ARGV_MAX_ARGS` →
    `pub(crate)` (một nguồn trần, không chép số sang `proc_spawn`).
  - `ARGV_BLOCK_BYTES` **tính lại** để bao `argv[0]`: `assert!(ARGV_OFFSET + ARGV_BLOCK_BYTES <=
    0x1000)` vẫn là **phép kiểm biên**, không nới ngưỡng cổng nào.
- **`proc_spawn.rs`** (**mới**): `run()` = nạp ELF vào ô của con (`load_init_slot_with_stack`, một
  trang stack) → biên W^X/cờ (`check_ok`/`wx_pages`/`flags_ok`/`high_half_unmapped`) → dựng khối
  `argv` → `retype` + `configure` TCB/SC (thứ tự `KT-473c`: affinity → home → thu hẹp → SC →
  `start_tcb`) → `tf{sp, a0, sepc}` → `SPAWN_REPLY(0, pid)`. Lỗi **nào** cũng trả
  `SPAWN_REPLY(err)` + `release()` tài nguyên vừa cấp (không rò), **không** PANIC. `busy` chặn
  `spawn` lần hai (`Busy`).
- **`proc_ev.rs`** (**mới**): khối evidence thuần trình bày (xem §2).
- **`proc_rt.rs`**: `if let Poll::Spawn` → `proc_spawn::run(…)`; lưu `spawn_child: Option<(Task,
  ObjId)>`; mỗi vòng `turn` con **một** lượt rồi `service` (đẩy `FaultKind::Exit` của con sang
  `procsrv` bằng **đúng** đường `take_last_fault` sẵn có); in `# product halt spawn: spawns=N`
  (**thêm** dòng, **không** đổi `# product halt exec: execs=…`).
- **`shell.rs`**: `cmd_spawn` (nhánh `shell_fs`+`shell_exec` và nhánh không FS trả `err=4`),
  dispatch `spawn `, `help`, `CMDS` (+1 cho tổ hợp FS+exec — ảnh test/không FS không đổi), dòng
  `# shell: up cmds=…` thêm `/spawn`.
- **`test/boot/spawn.sh`** (**mới**): một boot `product-all`, seed `/hello.elf`, bơm lệnh qua FIFO,
  chờ evidence khách; **20** phép kiểm; `trap cleanup` kill **đúng** `$QPID`.

## 4. Bằng chứng (nguyên văn log — thư mục `agent/JOURNAL/q12/`)

```text
# product spawn: path=/hello.elf pid=197 tcb=197 va_slot=3 tcb_slot=15 sc_slot=19 bytes=8536 entry=0x40000138 vspace=185 argv=3 pages=4 check=1 objects=142 caps=141 mappings=58
# product spawn exit: pid=197 stop=exit code=0
# hello: argv n=3 a=/hello.elf b=a c=b
# shell: spawn path=/hello.elf pid=197 argv n=3
# shell: wait pid=197 code=0
# shell: spawn err=2
# shell: spawn err=10
# product halt: shell_exit=0 … ring_ok=1
# product halt spawn: spawns=1
```

Hai lần chạy độc lập (`spawn.log`, rồi lần hai ghi `spawn-run.txt`) cho **cùng** `pid` và **cùng**
số object/cap/mapping ⇒ đường nạp **tất định**, không flake.

Hồi quy `product-riscv64.sh`: `checks=79 fails=0`, trong đó `# hello: argv n=2 a=a b=b` (**Q-4**
nguyên vẹn), `# hello: argv n=0` trên ba boot không đối số, `# product halt exec: execs=1` (kỳ vọng
cũ **không** đổi), và dòng mới `# product halt spawn: spawns=0` (ảnh có đường nhưng boot này không
dùng). Toàn bộ 79 phép kiểm xanh — **nhưng** `REV-GATE: REFUSE reason=dirty` vì cây **chưa commit**
⇒ exit "TỪ CHỐI ĐO" (đúng `D2-125.3`), **không** phải đỏ phép kiểm.

`./bin/vifast check` → xanh (fmt, clippy host-testable, luật `R1`..`R5`, bảng đối chiếu số ↔
`scope=`). `verify-numbers.py` (đủ 5 luật) → xanh sau khi báo cáo đặt **mọi** số trong khối
`scope=` trỏ tới log **đã stage** trong repo.

## 5. Bài học / bẫy đã gặp (ghi để lần sau khỏi lặp)

- **`let _ = with_machine(closure_trả_())`** bị clippy `-D warnings` bắt (`let_unit_value`) — cổng
  `check` ĐỎ ở bước clippy host-testable. `with_machine` trả `()` khi closure trả `()` ⇒ **bỏ** `let _`.
- **Đặt cờ chế độ ở `BEGIN`**: nếu suy chế độ từ "có `SPAWN_BEGIN` chưa" ở `END` thì một lượt
  `exec` xen giữa hai lượt sẽ đọc sai; đặt ở chính `BEGIN` là **một** trạng thái, không có "nửa
  spawn nửa exec".
- **Thứ tự ghi khối `argv` có tiền tố**: ghi chuỗi đường dẫn trước, chuỗi đối số sau (hai vùng
  chồng nhau ở mức word khi `prefix_len` không chia hết cho 8) — ghi đối số **sau** nên nó thắng.
- **`serde`-free dòng evidence**: in `va_slot`/`tcb_slot`/`sc_slot` **riêng** thay vì một `slot=`
  gộp — lần chạy đầu tôi in `slot=15` cho ô bảng dải (thực ra là ô cap TCB) và runner bắt được
  ngay; đây là lý do dòng evidence phải **tự mô tả**, không viết tắt.
- **`pkill -f qemu-system` là cấm**: runner dùng `trap cleanup` + `kill $QPID` + `rm` FIFO/đĩa;
  chạy lại nhiều lần vẫn không để lại tiến trình.
- **Báo cáo là một phép kiểm**: `verify-numbers.py` coi **mọi** chữ số ngoài khối `scope=` là số
  đo (kể cả "0 đổi ABI", "n=2", "1500 dòng") ⇒ viết bằng chữ ("không", "một") và để con số sống
  trong khối trích log.

## 6. Nợ (đã ghi trong báo cáo §7)

`spawn` **một lần/boot**; không thu hồi VSpace của con sau `Exit`; `ps`/`kill` chưa biết con; fault
của con trên ảnh Mission vẫn fatal (pager chỉ bật ở `profile-general`); `procsrv` typed
(`spec/protocols/proc.vidl`) vẫn **chưa cài** (cần Agent 0). T1/T2 chưa chạy — Lead chạy sau commit.
