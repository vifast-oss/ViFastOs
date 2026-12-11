# `Q-4` — argv/argc cho chương trình U-mode (không đổi ABI)

**Nhánh:** `task/q4-argv`, base `c0ac9c70`. **Môi trường:** worktree `/private/tmp/vifast-wt/1`.
**Trạng thái:** REVIEW — chưa commit (`git add -A` ở bước cuối theo uỷ quyền của Lead).

## 1. Vấn đề (theo `/tmp/q1-inventory.md` §6.2)

`Tcb.Exec` chỉ có `entry_arg?` = **một** `u64` (`kernel/vifast-core/src/invoke_exec.rs`,
`spec/abi.toml` `[method_signature."Tcb.Exec"]`) và `run`/`runfs`/`exec` của shell **bỏ** phần
đối số (`cmd_run` nhận đúng token đường dẫn). Hệ quả: không chương trình thật nào nhận đối số.

## 2. Thiết kế — `a0` là **con trỏ**, không phải "số đối số"

`entry_arg` là giá trị **opaque**; arch chỉ nạp nó vào `a0` của ảnh mới. Vì vậy quy ước
"`a0` = VA của khối argv" **không** đổi một dòng nào của `spec/`, không thêm syscall, không thêm
MR vào `Tcb.Exec`, không đổi `MessageInfo` (vẫn gọn trong một thanh ghi), không thêm mapping nào vào
`MAX_MAPPINGS`.

Khối argv nằm trong **trang IPC buffer** của chính ảnh (VA cố định `0x4002_0000`), ngay **sau**
ba vùng đã có:

| dải | nội dung | trạng thái |
|---|---|---|
| `0x000..0x050` | header (magic/info/window/send-caps) | đóng băng `KT-67b` |
| `0x050..0x230` | `MR4..MR63` | đóng băng (`mr_offset`) |
| `0x230..0x260` | `extra_caps` | **đóng băng** (`KT-309`, `D2-242`) |
| `0x260..0x280` | `configure` | `[TK]` (`KT-311`/`KT-320`) |
| `0x280..` | **khối argv `Q-4`** | quy ước nội bộ ảnh, **không** thuộc `spec/` |

`ARGV_OFFSET = 0x280 = 0x230 + 0x30 + 0x20` — không đụng vùng nào ở trên. Khối:

```text
a0 ─► +0x000 : argc (u64)
      +0x008 : argv[0] … argv[argc-1]  (u64 = VA tuyệt đối của chuỗi)
      +…     : chuỗi token, mỗi token một NUL
```

Trần: `ARGV_MAX_ARGS` (bảng con trỏ `0x40` byte), `ARGV_MAX_BYTES = 0x40` (bằng `MAX_LINE` của shell),
`ARGV_BLOCK_BYTES = 0x88` ⇒ `0x280 + 0x88 < 0x1000` (kiểm bằng `const _: () = assert!(…)` trong
`proc_exec.rs` — vượt trang là **lỗi biên dịch**).

## 3. Luồng (nội bộ ảnh, không phải ABI)

- Shell tách `rest` của dòng lệnh: token đầu = đường dẫn (hợp đồng cũ), phần sau = đối số;
   chuẩn hoá thành các token cách nhau bằng `NUL`; vượt trần ⇒ in `# shell: <verb> args qua dai`
   và **không** exec (không cắt im lặng). Có đối số ⇒ in `# shell: <verb> args n=<argc>`.
- Label **nội bộ ảnh** mới `EXEC_ARGS = 0x625` (cùng khuôn `EXEC_BEGIN`/`EXEC_DATA`/`EXEC_END`
   của `KT-422c`): `MR0 = argc | n<<8`, `MR1..MR3` = tối đa `0x18` byte. Gửi ngay sau
   `EXEC_BEGIN`, trước `EXEC_DATA` đầu tiên.
- Kernel reset bộ đệm đối số ở `EXEC_BEGIN`, ghép dần ở `EXEC_ARGS`, chỉ dựng khối khi
   `EXEC_END` commit `Tcb.Exec`. Lỗi đối số ⇒ `EXEC_REPLY` mã riêng `BadArguments` (ảnh cũ nguyên).
- Sau khi `exec` commit: kernel lấy `Frame` IPC buffer **của ảnh mới** từ `cur.pages`, ghi khối
   qua **physmap** (PA của `Frame`), rồi `tf.x[REG_A0] = 0x4002_0000 + 0x280`.
   `a0` bằng không ⇔ đường `Tcb.Exec` gọi thẳng không truyền khối ⇒ ảnh coi như `argc` bằng không.

## 4. Tệp đã sửa

| tệp | thay đổi |
|---|---|
| `kernel/vifast-kbin-riscv64/src/proc_abi.rs` | label nội bộ `EXEC_ARGS` |
| `kernel/vifast-kbin-riscv64/src/proc_exec.rs` | bộ đệm đối số, arm `EXEC_ARGS`, `ERR_ARGS`, `write_argv_block`, nạp `a0`, kiểm biên tĩnh |
| `user/programs/shell.rs` | `cmd_run(verb, rest)` tách đường dẫn + đối số, in `args n=`, gửi `EXEC_ARGS` |
| `user/programs/hello.rs` | `_start(a0)` đọc khối bằng `peek_u64` (word căn lề), in `# hello: argv n=… a=… b=…` |
| `test/boot/product-riscv64.sh` | boot chính chạy `run /hello.elf a b`; kỳ vọng `args n=…` + `argv n=… a=… b=…`; nhóm âm kỳ vọng `argv n=…` với `argc` bằng không; fixture `--red-selftest` cập nhật |
| `docs/guides/k1c-exec-mapping-budget.md` | §7: bố cục khối argv, trần, luồng, bằng chứng, nợ |

**Không** sửa: `spec/`, `kernel/vifast-core`, `lib/`, `docs/v2/*`, `docs/QUYET-DINH-*`.

## 5. Kiểm (T0, không T2)

- `cargo build … --features product-all` → thành công (ảnh + `hello.elf` dựng lại).
- `cargo check` cho `product-fs`, `product-exec`, `product-shell` → thành công (ba nhánh `#[cfg]` của
  shell/proc_exec đều biên dịch).
- `cargo clippy … --features product-all -- -D warnings` → xem kết quả trong log phiên.
- `bash -n test/boot/product-riscv64.sh` → OK; `--red-selftest` → **toàn bộ ca xanh** (không mở QEMU).
- `cargo fmt --all` (chỉ tệp của `Q-4` đổi).

## 6. QEMU — **ba** phiên (PID do script của chính task tạo, kill đúng PID đó)

Kịch bản: dựng ảnh `product-all`, seed `/hello.elf` vào đĩa bằng `vifast-fsutil` (cùng đường
`seed_disk` của `product-riscv64.sh`), một boot cho mỗi kịch bản, bơm lệnh qua FIFO stdin.

Phiên thứ nhất — có đối số + ca vượt trần (chín token ⇒ shell từ chối trước khi exec):

```text scope=agent/JOURNAL/q4/qemu-argv-args.log
# shell: runfs args qua dai
# shell: runfs path=/hello.elf
# shell: runfs args n=2
# hello: argv n=2 a=a b=b
```

Phiên thứ hai — đúng lệnh mà `product-riscv64.sh` boot chính gửi (`run`, không phải bí danh):

```text scope=agent/JOURNAL/q4/qemu-argv-run.log
# shell: run path=/hello.elf
# shell: run args n=2
# hello: argv n=2 a=a b=b
```

Phiên thứ ba — không đối số:

```text scope=agent/JOURNAL/q4/qemu-argv-noargs.log
# shell: runfs path=/hello.elf
# hello: argv n=0
```

Cả hai boot kết thúc sạch, không PANIC, không `not ok`:

```text scope=agent/JOURNAL/q4/qemu-argv-args.log
# product halt exec: execs=1
```

```text scope=agent/JOURNAL/q4/qemu-argv-noargs.log
# product halt exec: execs=1
```

```text scope=agent/JOURNAL/q4/qemu-argv-run.log
# product halt exec: execs=1
```

Log đầy đủ: `agent/JOURNAL/q4/qemu-argv-args.log`,
`agent/JOURNAL/q4/qemu-argv-noargs.log`, `agent/JOURNAL/q4/qemu-argv-run.log`.

## 7. Giới hạn / nợ

- `argv[0]` **chưa** là tên chương trình (đường dẫn đi riêng trong `EXEC_BEGIN`); chưa có
  `envp`, chưa có biến môi trường.
- Chưa có `spawn(path, argv) → pid`: `run` **thay** ảnh shell (`KT-342`) ⇒ mỗi boot một lần exec.
- Đường `Tcb.Exec` gọi thẳng (ktest/rig) không có tiện ích dựng khối: caller tự map `Frame` chứa
  khối + truyền VA làm `entry_arg` (cùng quy ước §7.3 của guide).
- Muốn **đóng băng** `0x280` trong `spec/abi.toml` ⇒ cần Agent 0 duyệt (`D2-22`); `Q-4` **không**
  sửa `spec/`.
- `test/boot/shell-edge.sh` **không** có lệnh `run` và không seed đĩa ⇒ bằng chứng argv nằm ở
  `product-riscv64.sh` (đúng chỗ cổng T2 đã gọi), không nhân đôi boot.
