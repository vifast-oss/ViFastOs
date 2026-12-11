<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Ngân sách mapping của `Tcb.Exec` — `KT-433` (`D2-294`)

**Trạng thái:** REVIEW (Agent 2 dòng OS soạn cho Agent 0/reviewer độc lập). **Không phải ABI.**
Nguồn sự thật của ABI vẫn là `spec/abi.toml` (D2-11); tệp này chỉ ghi **đại số ngân sách** của
đường nạp ảnh `exec` trên ảnh sản phẩm riscv64 và **cách đo** nó. Số đo **không** nằm trong tệp
này (QD §9 Q12 / `AGENTS.md` §4.10): chúng do runner `v2/test/boot/exec-budget.sh` sinh ra ở mỗi
lần chạy, đọc từ dòng evidence của kernel.

## 1. Vì sao `MAX_MAPPINGS` là ngân sách **của cả ảnh**

`vm::MAX_MAPPINGS` là **một** bảng `Mapping` trong `Machine` (`VmTables::mappings`), không phải
một bảng cho mỗi `VSpace`. Vì vậy **mọi** VSpace sống cùng lúc — kernel/rig, `procsrv`,
`fs_qemu` U-mode, `shell`, `namesrv` (nạp lazy sau `exec` đầu tiên), và ảnh `exec` hiện tại —
cùng chia sẻ một trần. Hệ quả: "ảnh `exec` được bao nhiêu trang" **không** phải hằng của loader,
mà là **hiệu** giữa trần và số mapping đang sống của cả ảnh tại đúng thời điểm `run`.

## 2. Đại số ngân sách (một nguồn: mã)

Một ảnh `exec` chiếm **một ô cho mỗi trang** (không có mapping gộp: `Frame` 4 KiB, mỗi ô là một
`(VSpace, VA, Frame)`), cộng hai trang do loader cấp thêm:

```
need_pages(elf, stack_pages) = Σ page_count(PT_LOAD)      // (vifast-elf::LoadSegment::page_count)
                             + stack_pages.clamp(1, USER_STACK_BYTES/4096)
                             + 1                          // trang IPC buffer (KT-67b)

available                   = MAX_MAPPINGS − live_mappings + pages(ảnh cũ đã gỡ mapping)
```

`page_count` tính cả phần **đầu trang** của `p_vaddr` (segment lệch trang) — đúng số PTE loader
map, không phải `ceil(p_memsz / 4 KiB)`.

## 3. Thứ tự cấp phát — chỗ lãng phí

**Trước `KT-433`**, `exec` nạp ảnh mới **trong khi** ảnh cũ còn giữ nguyên mapping (để giữ hợp
đồng "lỗi ⇒ ảnh cũ nguyên vẹn" của `KT-74`), rồi mới giải phóng ảnh cũ:

```
live ──► nạp ảnh mới (+need)  ──► giải phóng ảnh cũ (−pages_cũ)
         ▲ đỉnh cấp phát = live + need  ⇒ ảnh cũ chiếm chỗ đúng lúc cần nhất
```

**Từ `KT-433`** (`vifast-plat-riscv64/src/exec.rs`), thứ tự là:

```
(1) hoạch định  : parse + đếm trang          — không cấp phát gì
(2) kiểm ngân sách: need > available ⇒ NotEnoughMemory (ảnh cũ CHƯA bị chạm)
(3) gỡ mapping ảnh cũ (Frame + VSpace SỐNG)  — nhả pages_cũ ô
(4) nạp ảnh mới
(5) lỗi ⇒ map LẠI ảnh cũ (cờ quyền đọc từ PTE thật trước khi gỡ) rồi mới trả Err
(6) thành công ⇒ revoke Frame + VSpace ảnh cũ
```

Đỉnh cấp phát vì thế **không còn** là tổng hai ảnh. Hợp đồng nguyên tử của `KT-74` **giữ
nguyên**: mọi đường lỗi trả lại đúng ảnh cũ (VA + quyền), và (2) chặn trước trường hợp phổ biến
nhất nên đường rollback chỉ dùng cho lỗi **giữa** đường nạp.

## 4. Trần còn lại sau `KT-433`

Ngân sách mapping **không còn** là nút thắt đầu tiên với ảnh thật; hai trần độc lập còn lại là:

| Trần | Nơi khai | Ghi chú |
|---|---|---|
| `MAX_ELF_BYTES` = 40 KiB (buffer scratch `.bss` của kernel) | `vifast-kbin-riscv64/src/proc_exec.rs` | chặn **kích thước tệp** ở `EXEC_BEGIN`; nới = đổi ngân sách `.bss` ảnh ⇒ **cần Lead duyệt** |
| `MAX_RUN_BYTES` = 40 KiB | `v2/user/programs/shell.rs` | shell từ chối trước khi stream (`run err=7`), cùng con số |
| `MAX_MAPPINGS` = 64 | `vifast-core/src/vm/mod.rs` | trần cứng; **không** nới trong `KT-433` |

## 5. Cách đo (một lệnh, số do máy sinh)

```bash
bash v2/test/boot/exec-budget.sh          # build ảnh product-all + 4 boot QEMU
```

Runner dựng ảnh `exec` lớn dần từ **`hello.elf` thật** bằng `lib/exec-elf-grow.py` (thêm một
`PT_LOAD` `R+W`: `payload` byte file-backed + `zero_pages` trang zero-fill), rồi đo bốn mức:

| ca | ảnh | kỳ vọng |
|---|---|---|
| 1 | 20 trang zero-fill (lớn hơn hẳn trần cũ) | nạp + chạy `RUN OK`, `check=1` |
| 2 | 30 trang | `# product exec: err=9 name=NotEnoughMemory`, không PANIC, shell còn trả lời `uptime` |
| 3 | ảnh chạm cửa sổ guard stack (hỏng **giữa** đường nạp) | lỗi có mã + **rollback**: shell còn trả lời `uptime` |
| 4 | 20 KiB payload **thật** + 8 trang `.bss` | nạp + chạy (trần mapping không còn là nút thắt) |

Bảng trước/sau đọc từ dòng evidence kernel (`# product exec: … mappings=<a>-><b> … new_pages=`);
**không** chép số vào tài liệu.

## 6. Mã lỗi `EXEC_REPLY` (bổ sung `KT-433`)

| mã | tên (`err_name`) | nghĩa |
|---:|---|---|
| 2 | `NotFound` | đường dẫn không có trong bảng ảnh |
| 3 | `TooLarge` | loader từ chối (ELF hỏng/W^X/physmap/…) hoặc tệp > `MAX_ELF_BYTES` |
| 4 | `NoFs` | FS chưa sẵn sàng |
| 6 | `ReadError` | stream `EXEC_DATA` sai/thiếu byte |
| 7 | `EmptyImage` | `EXEC_BEGIN` khai 0 byte |
| 8 | `BadPath` | đường dẫn sai dạng (hoặc policy `/namesrv.elf`, `KT-425`) |
| **9** | **`NotEnoughMemory`** | **hết ô `MAX_MAPPINGS` / bảng trang / Frame — "vượt trần thật"** |
| **10** | **`BadArguments`** | **`Q-4`**: `EXEC_ARGS` sai dạng/vượt trần `ARGV_MAX_ARGS`/`ARGV_MAX_BYTES` — **không** exec, ảnh cũ nguyên vẹn |

## 7. `Q-4` — argv/argc **không** đổi ABI: khối argv trong trang IPC buffer

**Trạng thái:** đề xuất của agent `Q-4` (REVIEW). Tệp này **không phải ABI**; `spec/abi.toml` giữ
nguyên từng dòng. Đây là **quy ước nội bộ ảnh** giữa shell U-mode, kernel `proc_exec` và chương
trình đích — cùng khuôn ba label `EXEC_BEGIN`/`EXEC_DATA`/`EXEC_END` của `KT-422c`.

### 7.1 Cơ chế có sẵn được dùng lại (không thêm gì vào ABI)

`Tcb.Exec` đã có tham số `entry_arg?` = **một** `u64` (MR2) và arch nạp nó vào `a0` của ảnh mới
(`invoke_exec.rs`, `mem_bridge::set_pending_entry_arg`). `entry_arg` là **giá trị opaque**, nên
quy ước "`a0` = **con trỏ** tới khối argv" **không** đổi chữ ký, **không** đổi `MessageInfo`,
**không** thêm syscall, **không** thêm mapping:

```
a0  =  USER_IPC_BUFFER_VA + ARGV_OFFSET      // = 0x4002_0000 + 0x280
```

Đường shell (`run`/`runfs`/`exec`) không gọi `Tcb.Exec` trực tiếp mà stream ảnh qua `ep::EXEC`
(`proc_exec`); kernel nạp `a0` của trapframe mới bằng **cùng** quy ước. Đường `run` có thêm một
label **nội bộ ảnh** `EXEC_ARGS` (`0x625`) để chở đối số; nó không phải wire ABI của kernel↔user.

### 7.2 Bố cục trang IPC buffer (4 KiB, `0x1000`) — khối argv nằm **sau** vùng đã đóng băng

| dải byte | nội dung | trạng thái |
|---|---|---|
| `0x000..0x050` | header 10 word (magic, info, window, send-caps) | đóng băng (`KT-67b`) |
| `0x050..0x230` | `MR4..MR63` (60 word) | đóng băng (`spec/abi.toml` `mr_offset`) |
| `0x230..0x260` | `extra_caps`: 1 word đếm + 4 CPTR + 1 badge | **đóng băng** (`KT-309`, `D2-242`) |
| `0x260..0x280` | `configure` (params `SchedControl.Configure`) | `[TK]` (`KT-311`/`KT-320`) |
| **`0x280..`** | **khối argv `Q-4`** | **quy ước nội bộ ảnh**, không thuộc `spec/` |

`ARGV_OFFSET = 0x280 = extra_caps_offset (0x230) + extra_caps (6 word = 0x30) + configure
(4 word = 0x20)` — **không** đụng một byte nào của ba vùng trên. Kiểm biên **tĩnh** trong
`proc_exec.rs` (`const _: () = assert!(ARGV_OFFSET + ARGV_BLOCK_BYTES <= 0x1000);`) ⇒ vượt trang
là **lỗi biên dịch**, không phải lỗi lúc chạy.

### 7.3 Khối argv

```
a0 ─► +0x000 : argc            (u64, số đối số người dùng; 0 = không đối số)
      +0x008 : argv[0]         (u64 = VA tuyệt đối của chuỗi 0)
      +…     : argv[argc-1]
      +…     : chuỗi token, mỗi token một NUL
```

Trần (một nguồn: hằng trong `proc_exec.rs` + `shell.rs`):

| hằng | giá trị | nghĩa |
|---|---|---|
| `ARGV_MAX_ARGS` | 8 | số đối số tối đa (bảng con trỏ 8 word) |
| `ARGV_MAX_BYTES` | 0x40 | tổng byte chuỗi kể cả NUL — bằng `MAX_LINE` của shell |
| `ARGV_BLOCK_BYTES` | 0x88 | `8 + 8·8 + 0x40` ⇒ `0x280 + 0x88 < 0x1000` |

`argc` **không** tính đường dẫn chương trình: đường dẫn đi riêng trong `EXEC_BEGIN` (evidence
`# product exec: path=…`) và **chưa** phải `argv[0]`. Đây là quy ước đang dùng, không phải ABI —
đổi sang "argv[0] = tên chương trình" là sửa shell/kernel/ảnh, **không** sửa `spec/`.

### 7.4 Luồng (một chiều, không cấp phát)

1. Shell tách `rest` của dòng lệnh thành **đường dẫn** (token đầu) + **đối số**; chuẩn hoá đối số
   thành các token cách nhau bằng `NUL`; vượt trần ⇒ in `# shell: <verb> args qua dai` và **không**
   exec (fail-closed, không cắt im lặng). Có đối số ⇒ in `# shell: <verb> args n=<argc>`.
2. `EXEC_BEGIN` ⇒ shell gửi **0..n** message `EXEC_ARGS` (`MR0 = argc | n<<8`, `MR1..MR3` = tối đa
   `0x18` byte) ⇒ `EXEC_DATA`* ⇒ `EXEC_END`. Kernel reset bộ đệm đối số ở `EXEC_BEGIN`, ghép dần ở
   `EXEC_ARGS`, và chỉ dựng khối khi `EXEC_END` commit `Tcb.Exec`.
3. Sau khi `exec` commit, kernel tìm `Frame` IPC buffer **của ảnh mới** trong `cur.pages`, ghi khối
   qua **physmap** (PA của `Frame`), rồi nạp `tf.x[a0] = ARGV_OFFSET + USER_IPC_BUFFER_VA`.
4. Ảnh đọc `a0`; `a0 = 0` ⇔ kernel không dựng khối (đường `Tcb.Exec` gọi thẳng với `entry_arg = 0`)
   ⇒ ảnh coi như `argc = 0`.

Lỗi đối số có mã riêng `EXEC_REPLY = 10` (`BadArguments`, bảng §6) — ảnh **cũ** nguyên vẹn, shell
in `err=10`, không exec nửa vời.

### 7.5 Bằng chứng (do runner sinh, không chép số vào tài liệu)

`bash test/boot/product-riscv64.sh` — boot chính chạy `run /hello.elf a b`:

```text
# shell: run path=/hello.elf
# shell: run args n=2
RUN OK
# hello: run ok
# hello: argv n=2 a=a b=b
```

và ca "shell còn sống" (nhóm âm) chạy `run /hello.elf` **không** đối số ⇒ `# hello: argv n=0`.
Ảnh `hello.elf` đọc khối bằng `peek_u64` (safe API của shim, đọc **word căn lề** rồi dịch bit —
RISC-V không cho load `u64` lệch địa chỉ).

### 7.6 Giới hạn / nợ

- Chưa có `argv[0]` = tên chương trình, chưa có biến môi trường, chưa có `envp`.
- Chưa có `spawn(path, argv) → pid`: `run` **thay** ảnh shell (hợp đồng `KT-342`), nên mỗi boot
  chỉ một lần `exec` có đối số.
- Đường `Tcb.Exec` gọi thẳng (ktest/rig) **không** có tiện ích dựng khối: caller phải tự map một
  `Frame` chứa khối và truyền VA làm `entry_arg` — cùng quy ước §7.3.
- Nếu sau này muốn **đóng băng** vùng `0x280` trong `spec/abi.toml`: cần Agent 0 duyệt (`D2-22`);
  `Q-4` **không** sửa `spec/`.
