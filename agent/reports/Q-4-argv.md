# `Q-4` — argv/argc cho chương trình U-mode, **không** đổi ABI

**Trạng thái:** REVIEW (Agent 2 dòng OS soạn cho Lead/Agent 0). **Nhánh:** `task/q4-argv`, base
`c0ac9c70`. **Tệp luật đã đọc:** `/tmp/q1-inventory.md` §6.2, `spec/abi.toml` `[ipc_buffer]` +
`[method_signature."Tcb.Exec"]` (chỉ đọc), `kernel/vifast-core/src/invoke_exec.rs`,
`user/programs/shell.rs`, `docs/guides/k1c-exec-mapping-budget.md`.

## 1. Kết luận

- **Đạt** mục tiêu P0 "dùng được như thật": chương trình U-mode nhận được đối số, chứng minh
  end-to-end trên QEMU ảnh `product-all`.
- **Không** sửa `spec/`, **không** thêm syscall/method/MR, **không** nới ngưỡng nào. `entry_arg`
  của `Tcb.Exec` vẫn là **một** `u64` — nay được quy ước là **con trỏ** tới khối argv trong trang
  IPC buffer của chính ảnh.
- Vùng `0x280` của trang IPC buffer **chưa** thuộc `spec/`: đây là quy ước nội bộ ảnh (shell ↔
  kernel `proc_exec` ↔ chương trình đích), cùng khuôn ba label `EXEC_BEGIN`/`EXEC_DATA`/
  `EXEC_END` của `KT-422c`. Muốn **đóng băng** vùng này trong `spec/abi.toml` thì cần Agent 0
  duyệt (`D2-22`) — `Q-4` **không** tự sửa, xem §6.

## 2. Layout khối argv (một nguồn: `docs/guides/k1c-exec-mapping-budget.md` §7)

Trang IPC buffer `0x1000` B tại VA cố định `0x4002_0000` (`kernel/vifast-plat-riscv64/src/ipc_buffer.rs`):

| dải byte | nội dung | trạng thái |
|---|---|---|
| `0x000..0x050` | header (số word của `IPC_HEADER_WORDS`) | đóng băng (`KT-67b`) |
| `0x050..0x230` | `MR4..MR63` | đóng băng (`mr_offset`) |
| `0x230..0x260` | `extra_caps` (đếm + CPTR + badge) | **đóng băng** (`KT-309`, `D2-242`) |
| `0x260..0x280` | `configure` | `[TK]` (`KT-311`/`KT-320`) |
| **`0x280..`** | **khối argv** | quy ước nội bộ ảnh, không thuộc `spec/` |

`ARGV_OFFSET = 0x280` (ngay sau word cuối của vùng `configure`) nên **không** đụng một ô nào của
`extra_caps`/`configure` và **không** đổi ngưỡng nào. Khối:

```text
a0 ─► +0x000 : argc (u64; số đối số người dùng)
      +0x008 : argv[0] … argv[argc-1]  (u64 = VA tuyệt đối của chuỗi)
      +…     : chuỗi token, mỗi token một NUL
```

Trần (hằng trong `proc_exec.rs` + `shell.rs`, kiểm biên **tĩnh** bằng `const _: () = assert!(…)`):

| hằng | giá trị | ghi chú |
|---|---|---|
| `ARGV_MAX_ARGS` | `0x8` | bảng con trỏ `0x40` byte |
| `ARGV_MAX_BYTES` | `0x40` | bằng `MAX_LINE` của shell |
| `ARGV_BLOCK_BYTES` | `0x88` | `0x280 + 0x88 < 0x1000` |

`a0` **bằng không** ⇔ kernel không dựng khối (đường `Tcb.Exec` gọi thẳng với `entry_arg` rỗng)
⇒ ảnh phải coi như `argc` bằng không (hello làm đúng như vậy).

## 3. Thay đổi phía shell và `hello.elf`

- `user/programs/shell.rs`
  - `cmd_run(verb, rest)` (trước: `path`): token đầu là đường dẫn (giữ hợp đồng cũ), phần sau là
    đối số; chuẩn hoá bỏ khoảng trắng thừa, mỗi token một `NUL`.
  - Vượt trần ⇒ in `# shell: <verb> args qua dai` và **không** exec (fail-closed, không cắt im
    lặng). Có đối số ⇒ in `# shell: <verb> args n=<argc>` (bằng chứng phía gửi).
  - Gửi **0..n** message `EXEC_ARGS` (`0x625`, nội bộ ảnh: `MR0 = argc | n<<8`, `MR1..MR3` tối đa
    `0x18` byte) ngay sau `EXEC_BEGIN`, trước `EXEC_DATA`. `run`/`runfs`/`exec` **không** đối số
    giữ nguyên hành vi trước `Q-4` (không gửi message nào).
  - `help`: `run <path> [args] | runfs <path> [args] | exec <path> [args]` (đúng như help cũ vẫn
    hứa `[args]`).
- `user/programs/hello.rs`
  - `_start(a0)`: đọc khối argv bằng `peek_u64` (API **an toàn** của shim; đọc word căn lề rồi
    dịch bit vì RISC-V không cho load `u64` lệch địa chỉ) — **không** `unsafe`, **không** `asm!`.
  - In `RUN OK`, `# hello: run ok` (giữ nguyên kỳ vọng cũ của `KT-342`/`exec-budget.sh`) rồi
    `# hello: argv n=<argc> a=<argv[0]> b=<argv[1]> …`.
- `kernel/vifast-kbin-riscv64/src/proc_exec.rs` + `proc_abi.rs`: bộ đệm đối số, arm `EXEC_ARGS`,
  mã lỗi riêng `BadArguments` (`EXEC_REPLY`), `write_argv_block` ghi khối qua **physmap** (PA của
  `Frame` IPC buffer ảnh mới, **không** thêm mapping), nạp `tf.x[a0]`.
- `test/boot/product-riscv64.sh`: boot chính chạy `run /hello.elf a b` và đòi **cả** dòng của
  shell (`args n=…`) **lẫn** dòng của ảnh đích (`argv n=… a=… b=…`); nhóm âm (`run` không đối số)
  đòi `argv n=…` với `argc` bằng không; fixture `--red-selftest` cập nhật theo.

## 4. Bằng chứng QEMU ảnh `product-all` (ba phiên, mỗi phiên một boot)

Lệnh bơm vào serial: phiên có đối số bơm trước một dòng vượt trần (chín token) để chứng minh
shell **từ chối có tên** rồi mới chạy lệnh thật; phiên thứ hai chạy **đúng** lệnh mà
`test/boot/product-riscv64.sh` boot chính gửi (`run /hello.elf a b`); phiên thứ ba chạy **không**
đối số.

```text scope=agent/JOURNAL/q4/qemu-argv-args.log
# shell: runfs args qua dai
# shell: runfs path=/hello.elf
# shell: runfs args n=2
# hello: argv n=2 a=a b=b
```

```text scope=agent/JOURNAL/q4/qemu-argv-run.log
# shell: run path=/hello.elf
# shell: run args n=2
# hello: argv n=2 a=a b=b
```

```text scope=agent/JOURNAL/q4/qemu-argv-noargs.log
# shell: runfs path=/hello.elf
# hello: argv n=0
```

Hai boot kết thúc sạch, không PANIC, không `not ok`:

```text scope=agent/JOURNAL/q4/qemu-argv-args.log
# product halt exec: execs=1
```

```text scope=agent/JOURNAL/q4/qemu-argv-noargs.log
# product halt exec: execs=1
```

Log đầy đủ nằm trong repo: `agent/JOURNAL/q4/qemu-argv-args.log`,
`agent/JOURNAL/q4/qemu-argv-run.log`, `agent/JOURNAL/q4/qemu-argv-noargs.log` (dòng
`# product exec: path=/hello.elf …` của kernel vẫn nguyên dạng cũ — `Q-4` **không** đổi evidence
của `KT-422c`).

## 5. Kiểm đã chạy (T0, không T2)

- `cargo build … --features product-all` → thành công (dựng lại ảnh + `hello.elf`).
- `cargo check` cho `product-fs`, `product-exec`, `product-shell` → thành công (ba nhánh `#[cfg]`
  của shell/`proc_exec` đều biên dịch).
- `cargo clippy … --features product-all -- -D warnings` → thành công (không cảnh báo).
- `cargo fmt --all` → chỉ tệp của `Q-4` đổi.
- `bash -n test/boot/product-riscv64.sh` → OK; `--red-selftest` (không mở QEMU) → **toàn bộ ca
  xanh**.
- QEMU: **đúng ba** phiên (trần cho phép), PID do script của chính task tạo và kill đúng PID đó
  (không `pkill -f qemu-system`).

## 6. Giới hạn và nợ

- **`spec/`:** không cần sửa để đạt mục tiêu ⇒ **không dừng** task. Nếu sau này muốn **đóng băng**
  vùng `0x280` (và cấm dùng cho việc khác) trong `spec/abi.toml` thì **cần Agent 0 duyệt**
  (`D2-22`); đề xuất: thêm mục `[ipc_buffer]` `argv_offset = 0x280`, `argv_max_args`,
  `argv_max_bytes` + ghi chú "chỉ có nghĩa với ảnh vừa `exec`".
- `argv[0]` **chưa** là tên chương trình: đường dẫn đi riêng trong `EXEC_BEGIN`; chưa có `envp`.
- Chưa có `spawn(path, argv) → pid`: `run` **thay** ảnh shell (`KT-342`) ⇒ mỗi boot chỉ một lần
  `exec` có đối số.
- Đường `Tcb.Exec` gọi thẳng (ktest/rig) không có tiện ích dựng khối: caller tự map `Frame` chứa
  khối và truyền VA làm `entry_arg` — cùng quy ước §2.
- `test/boot/shell-edge.sh` không có lệnh `exec` và không seed đĩa, nên bằng chứng argv đặt ở
  `test/boot/product-riscv64.sh` (đúng runner T2 đang gọi), không nhân đôi boot.
- Nợ `D2-348`/`D2-08` không đổi: ảnh sản phẩm vẫn không có TAP/harness; mọi bằng chứng là trace
  `# …` do khách in.
