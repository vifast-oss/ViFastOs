# Recon Q-12 — `spawn(path, argv)`, `argv[0]`, `envp` (0 đổi ABI)

Nhánh `task/recon-spawn` (base `0d26ba09`, worktree `/private/tmp/vifast-wt/2`). **CHỈ ĐỌC** — không sửa mã/commit, không chạy cargo/QEMU (`nightly --core`).

## 1. Hiện trạng — API tạo tiến trình

- **Không có spawn.** Shell chỉ có `run`/`runfs`/`exec` (`shell.rs:735,937`, dispatch `:1273-1284`): kernel-mediated **Exec thay ảnh shell** qua `ep::EXEC` (slot 18), label `EXEC_BEGIN/DATA/ARGS/END` (`proc_exec.rs:411-519`); không trả pid, không tạo tiến trình.
- `Tcb.Exec` (ABI method 16, `spec/abi.toml:230`, `invoke_exec.rs:5-15`): nạp ELF từ cap `Frame` + `VSpace` + `entry_arg?`; **không** path/argv, chỉ thay ảnh TCB đã có.
- Loader kernel `user::load_init_slot_with_stack` (`user/load.rs:66`) tạo **VSpace + bảng dải VA mới** cho một slot: dùng ở boot (`proc_boot.rs:250,267,701`) và trong `exec` (`exec.rs:384`).
- `thread::spawn` (u1b-std) chỉ tạo **luồng** trên TCB dự phòng bundle (`Tcb.Configure`+`Resume`, cùng VSpace) — không phải tiến trình; `LoopSvc` retype/configure/start/Delete TCB+SC nhưng **không nạp ảnh**.
- **procsrv** U-mode `user/programs/procsrv.rs` chỉ có `WAIT_REQ=0x604`/`KILL_REQ=0x605`/`FAULT_EXIT` (`:33-34,127-160`); **không** spawn. Không tồn tại `kernel/.../proc_procsrv*.rs` — phía kernel là `proc_rt.rs` (turn+service) và `proc_boot.rs` (nạp).
- `spec/protocols/proc.vidl:23` **có khai** `spawn path bytes24 / len u32 -> u32` (method 0) + stub `lib/vifast-idl/src/generated_proc.rs:34`, nhưng **chưa cài** (procsrv hardcode label, **không dùng** stub `vifast_idl::proc`; không server nào decode `Spawn`) ⇒ "có trên giấy", **không có argv**.
- Shell **chưa có lệnh `spawn`**; `CMDS = 31 + 3*shell_exec + nc` (`shell.rs:206`), help in `run/runfs/exec` (`shell.rs:1290-1300`).

## 2. Thiết kế tối thiểu 0 đổi ABI (khuyến nghị: kernel-mediated, tái dùng `ep::EXEC`)

- **Protocol nội bộ ảnh** (không thuộc `spec/`): thêm 2 label cạnh Q-4 trong `proc_abi.rs` — `SPAWN_BEGIN=0x626`, `SPAWN_REPLY=0x627`; **tái dùng** `EXEC_DATA` (0x623), `EXEC_ARGS` (0x625), `EXEC_END` (0x624) và cùng `ELF_BUF`/`ARGV_BUF` (`proc_exec.rs:364-390`). `SPAWN_BEGIN` cùng dạng `EXEC_BEGIN` (`MR0=size`, `MR1/MR2=path`); shell gửi args → data → END; kernel trả `SPAWN_REPLY` (`MR0=err`, `MR1=pid`) trên `ep::REPLY` (slot 4), shell lọc label như exec.
- **Kernel `proc_spawn`** (module mới): khi `SPAWN_END`, gọi `load_init_slot_with_stack(&ELF_BUF[..bytes], untyped, SLOT_SPAWN, 1)` để có VSpace+bảng dải+pages **mới**; dựng khối argv qua physmap (tái dùng `write_argv_block`, `proc_exec.rs:543`, cần `pub(crate)`); đặt `tf={sp=USER_STACK_TOP, a0=argv_va, sepc=loaded.entry}`; cấp/khởi động **một** TCB+SC dự phòng (hoặc mượn `T_VICTIM`); trả pid = **TCB ObjId** (cùng khoá procsrv dùng cho fault `Exit`).
- **Slot:** `MAX_PROCS=6` (`user.rs:118`), ảnh sản phẩm đã dùng **6/6** (procsrv 0, shell 1, netsrv 2 `proc_abi.rs:209`, PCI probe 3 `proc_boot.rs:108`, fs 4 `proc_fs_srv.rs:339`, namesrv 5 `proc_namesrv.rs:76`). **Đề xuất dùng lại slot 3** — probe đã `release()` trước shell (`proc_boot.rs:746`). Phương án khác: nâng `MAX_PROCS` 6→7 (đổi `.bss`/preempt/VSPACE_SLOTS, cần Lead duyệt) — không làm ở MVP.
- **0 đổi ABI:** không sửa `spec/`, không syscall mới, `MessageInfo`/IPC page/Q-4 `0x280` giữ nguyên, `Tcb.Exec` không đổi chữ ký. Muốn procsrv có `Spawn(path, argv)` typed thì **phải sửa `spec/protocols/proc.vidl` ⇒ cần Agent 0 duyệt** (AGENTS §4.1; D2-04/D2-22) + regen IDL + cài procsrv — **không** thuộc MVP.

## 3. `argv[0]`

- Đặt ở **kernel** (`write_argv_block` bản spawn), không ở shell: path đã nằm trong `STREAM_PATH` (≤ `MAX_PATH=16`) và đây là nơi **duy nhất** dựng khối (physmap vào IPC buffer ảnh mới).
- **Chỉ chế độ spawn** chèn `argv[0]=path` (`spawn /hello.elf a b` ⇒ argc=3, hello in `a=/hello.elf b=a c=b`). `run` giữ argc = args người dùng để `product-riscv64.sh:337-338,423` (`n=2 a=a b=b`, `n=0`) vẫn xanh. Đổi cả `run` ⇒ phải sửa các kỳ vọng đó + docs §7.5 (thay đổi có chủ đích, không phải "sửa test cho xanh").
- Chặn **argc tổng ≤ 8** (hello clamp `ARGV_MAX_ARGS`) ⇒ spawn tối đa 7 args người dùng; khối argv lớn nhất `8+8*8+0x40+0x11=0x99` ⇒ `0x280+0x99=0x319<0x1000`; nâng `ARGV_BLOCK_BYTES` 0x88→0xA0 (giữ const assert).

## 4. `envp`

- **Không cần cho MVP**: không chương trình nào đọc, chưa có syscall/khối env; mọi ảnh hiện tại chỉ dùng `a0`. `a1` đang **0** và **không** thuộc ABI ⇒ chốt `a1=0` = "không env" (0 đổi ABI).
- Dự phòng: `ENVP_OFFSET=0x320` (sau khối argv tối đa `0x319`), dạng `{envc u64, ptr[]}` + `KEY=VAL\0`; kernel đặt `a1=ENVP_VA`. Không đụng 3 vùng đã đóng băng; chỉ ghi docs, không sửa `spec/`.

## 5. Test QEMU tối thiểu + tiêu chí

- Runner mới `test/boot/spawn.sh` (1 boot `product-all`/`product-general`; seed `/hello.elf` như `product-riscv64.sh:844-850`; FIFO UART như nhóm interactive `:885-940`):
  1. `spawn /hello.elf a b` → `# shell: spawn path=/hello.elf` + `args n=2`; kernel `# product spawn: pid=N ... check=1`.
  2. `RUN OK`, `# hello: run ok`, `# hello: argv n=3 a=/hello.elf b=a c=b`.
  3. Shell **sống**: runner parse `pid` rồi `wait <pid>` → `# shell: wait pid=N code=0`; `echo after`; `exit` → `exit code=0` + `shell_exit=0`.
  4. Âm: `spawn /khong.elf` → `err=2`, shell sống; 8 args người dùng → `err=10` (BadArguments), không nạp; 0 `PANIC`/`not ok`.
  5. Hồi quy: `product-riscv64.sh` xanh (hai kỳ vọng `n=2`/`n=0` giữ nguyên).
- Không chạy được trong recon (máy đang `nightly --core`) — chỉ ghi lệnh/tiêu chí.

## 6. Tệp chạm, ước lượng, rủi ro

- **~7 tệp, +450..550 dòng, 2,5-3 h:** `proc_spawn.rs` mới (~200); `proc_exec.rs` (+70: mode, `pub(crate) write_argv_block`, argv0); `proc_abi.rs` (+2 label); `proc_rt.rs` (net **0**, xem dưới); `shell.rs` (~+20: dispatch/help/CMDS + `cmd_run` nhận mode); `test/boot/spawn.sh` (~90); `docs/guides/k1c-exec-mapping-budget.md` §8 (~20).
- **R1 (`util.sh:139-146`): `proc_rt.rs` đang đúng 1500 dòng** ⇒ thêm 1 dòng là `check` ĐỎ. Phải dời trước ≥15-20 dòng (vd `stop_name`/`stop_code` `proc_rt.rs:429-455` hoặc khối evidence `# product thread:` `:1236-1258`) sang module mới rồi mới thêm call-site/turn.
- Rủi ro: (1) slot 3 là bất biến **ngầm** (probe đổi thứ tự/thời điểm); (2) mapping 64 + Untyped 8 MiB chia sẻ với fs (`proc_boot.rs:862`) ⇒ spawn trước `run` có thể làm exec sau trả `err=9`; nên test spawn là **boot riêng**; (3) fault/Exit của con phải cách ly (không `fail()` kernel), `fault_ep` trỏ ep slot 1 để procsrv thấy pid cho `wait`; (4) rò VSpace/Frame/TCB nếu không `release`/Delete sau Exit (`check_objmem`); (5) `ps` chỉ liệt kê 3 TCB (`proc_rt.rs:386-410`) và `kill` chỉ suspend `T_VICTIM` (EV_KILL) ⇒ `kill` con **không** hứa; (6) spawn lặp chưa hỗ trợ (1 lần/boot) — nợ; (7) `Spawn` trong `proc.vidl` vẫn là hợp đồng chưa cài — đừng để hai đường trôi.
- **Kết luận:** 0 đổi ABI khả thi bằng 2 label nội bộ + tái dùng Q-4/`ep::EXEC`; Lead cần chốt: (a) slot 3 vs nâng `MAX_PROCS`, (b) mượn `T_VICTIM` (1 lần) vs cặp TCB/SC mới, (c) argv0 chỉ cho spawn (khuyến nghị) hay đổi cả `run`.
