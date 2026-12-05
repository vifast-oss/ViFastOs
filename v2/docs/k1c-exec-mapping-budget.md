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
