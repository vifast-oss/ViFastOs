<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# ABI v2 — tài liệu sinh tự động

SINH TỰ ĐỘNG bởi `tools/vifast-gen` từ `spec/abi.toml` — **đừng sửa tay** (`gen-check` sẽ bắt).
`status = 'APPROVED'` · `abi_version = 1`

## Syscall (0..16)

| # | Tên | Tham số | Trả |
|---|---|---|---|
| 0 | `Call` | cap, MessageInfo, MR*, cap* | error, value |
| 1 | `Send` | cap, MessageInfo, MR*, cap* | error, value |
| 2 | `NBSend` | cap, MessageInfo, MR*, cap* | error, value |
| 3 | `Recv` | cap, reply_cptr? | error, value, MessageInfo, MR*, cap* |
| 4 | `NBRecv` | cap | error, value, MessageInfo, MR*, cap* |
| 5 | `ReplyRecv` | reply_cap, cap, MessageInfo, MR* | error, value, MessageInfo, MR* |
| 6 | `NBSendRecv` | send_cap, recv_cap, reply_cap, MessageInfo, MR* | error, value, MessageInfo, MR* |
| 7 | `NBSendWait` | send_cap, recv_cap, MessageInfo, MR* | error, value, MessageInfo, MR* |
| 8 | `Yield` |  | error, value |
| 9 | `WaitAddr` | mrs: addr, expected | error, value |
| 10 | `WakeAddr` | mrs: addr, n | error, value |
| 11 | `ClockRead` |  | error, value(ns) |
| 12 | `DebugPutStr` | user ptr, len | error, value |
| 13 | `DebugHalt` | code | không trả |
| 14 | `Exit` | code | không trả |
| 15 | `DebugGetInfo` |  | error, abi_version, min_compat, features, num_harts |
| 16 | `RecvTimeout` | cap, reply_cptr?, timeout_ns | error, value, MessageInfo, MR*, cap* |

## Mã lỗi (1..19)

| # | Tên | Ghi chú |
|---|---|---|
| 1 | `InvalidCapability` | chỉ số tham số sai (a0/a1) hoặc cap không hợp lệ |
| 2 | `WrongObjectType` | chỉ số tham số sai hoặc loại object mong đợi |
| 3 | `InsufficientRights` | quyền còn thiếu (bit quyền) |
| 4 | `WxViolation` | địa chỉ vi phạm W^X |
| 5 | `InvalidArgument` | chỉ số tham số sai |
| 6 | `Alignment` | căn lề yêu cầu |
| 7 | `SlotOccupied` | slot đích đã có cap |
| 8 | `SlotEmpty` | slot nguồn rỗng |
| 9 | `NotEnoughMemory` | số byte còn thiếu |
| 10 | `AlreadyMapped` | địa chỉ ảo đã map |
| 11 | `NotMapped` | địa chỉ ảo chưa map |
| 12 | `MissingPageTable` | cấp bảng trang thiếu |
| 13 | `HasChildren` | số object con còn sống |
| 14 | `Busy` | tài nguyên đang bận (vd IRQ line) |
| 15 | `Cancelled` | thao tác bị huỷ do Suspend(Abort) |
| 16 | `Timeout` | hết timeout_ep |
| 17 | `IllegalOperation` | trạng thái TCB/object không cho phép |
| 18 | `NotSupported` | method/object reserved chưa cài |
| 19 | `RangeError` | chỉ số/chỉ số dải ngoài phạm vi |

## Object

| ID | Tên | Ổn định |
|---|---|---|
| 1 | `Untyped` | frozen |
| 2 | `CNode` | frozen |
| 3 | `Tcb` | frozen |
| 4 | `SchedContext` | frozen |
| 5 | `Endpoint` | frozen |
| 6 | `Notification` | frozen |
| 7 | `Reply` | frozen |
| 8 | `SchedControl` | core |
| 9 | `VSpace` | core |
| 10 | `PageTable` | core |
| 11 | `Frame` | frozen |
| 12 | `IrqControl` | core |
| 13 | `IrqHandler` | core |
| 14 | `IOSpace` | core |
| 15 | `VCpu` | reserved |
| 16 | `PowerControl` | core |

## Chữ ký method (stable-draft, D2-33)

| Method | Tham số | Trả |
|---|---|---|
| `CNode.Copy` | cnode, src, dst, rights? | — |
| `CNode.Delete` | cnode, slot | — |
| `CNode.Mint` | cnode, src, dst, rights?, badge? | — |
| `CNode.Move` | cnode, src, dst | — |
| `CNode.Mutate` | cnode, slot, rights?, badge? | — |
| `CNode.Revoke` | cnode, slot? | — |
| `CNode.Rotate` | cnode, slot_a, slot_b | — |
| `Frame.GetAddress` | frame | pa |
| `Frame.Map` | frame, vspace, va, flags | — |
| `Frame.MapIo` | frame, iospace, iova, flags | — |
| `Frame.Unmap` | frame, vspace, va | — |
| `Frame.UnmapIo` | frame, iospace, iova | — |
| `IOSpace.Attach` | iospace, bdf | domain |
| `IOSpace.Flush` | iospace, iova?, len? | — |
| `IrqControl.GetLine` | irq_control, irq | irq_handler |
| `IrqControl.GetMsi` | irq_control, msi_request, vector | irq_handler |
| `IrqHandler.Ack` | irq_handler | — |
| `IrqHandler.Clear` | irq_handler | — |
| `IrqHandler.SetAffinity` | irq_handler, hart | — |
| `IrqHandler.SetNotification` | irq_handler, notification | — |
| `PageTable.Map` | page_table, vspace, va, frame, flags | — |
| `PageTable.Unmap` | page_table, vspace, va | — |
| `SchedContext.Bind` | sched, target | — |
| `SchedControl.Configure` | sched_control, sched, budget?, period?, refills? | — |
| `Tcb.BindNotification` | tcb, notification | — |
| `Tcb.Configure` | tcb, cspace?, vspace?, entry?, ipc_buffer?, priority? | — |
| `Tcb.Exec` | tcb, elf_frame, vspace, entry_arg? | — |
| `Tcb.ReadState` | tcb | state, suspended, blocked_on_kind, exit_code |
| `Tcb.Resume` | tcb | — |
| `Tcb.SetFaultEp` | tcb, cap | — |
| `Tcb.SetTls` | tcb, tls | — |
| `Tcb.Suspend` | tcb, mode | — |
| `Tcb.UnbindNotification` | tcb | — |
| `Untyped.Retype` | cap, dst, type, size_bits, flags | slot |

## Quy ước gọi (`[calling.*]`, D2-206)

| Arch | Số hiệu | Tham số | MessageInfo | MR | Trả lỗi | Trả value | Chuyển |
|---|---|---|---|---|---|---|---|
| `aarch64` | `x8` | x0, x1 | `x2` | x3, x4, x5, x6 | `x0` | `x1` | `svc #0` |
| `riscv64` | `a7` | a0, a1 | `a2` | a3, a4, a5, a6 | `a0` | `a1` | `—` |
| `x86_64` | `rax` | rdi, rsi | `rdx` | r10, r8, r9, r12 | `rax` | `rdx` | `int 0x80` |

Arch còn `reserved = true` (chưa mở) không có mặt trong bảng này; `—` = spec không khai báo trường ấy (riscv64 đóng băng, không được thêm trường).

## `FaultKind` (D2-56a, `[method_signature.fault_kind]`)

| Biến thể | Trường |
|---|---|
| `Exit` | code: u64 |
| `Vm` | vspace: u64, va: u64, access: Read|Write|Execute, reason: NotMapped|Permission|Wx |
| `UnknownSyscall` | nr: u64 |
| `UserException` | ip: u64, kind: u64 |

## Trace (D2-40, `[trace]`)

`record_bytes = 32`, `little`; header `{'magic': 'VFT1', 'version': 1, 'count': 'u32', 'hash': 'fnv1a64'}`

| Trường | Offset | Bytes | Kiểu |
|---|---|---|---|
| `t_ns` | 0 | 8 | `u64` |
| `hart` | 8 | 2 | `u16` |
| `kind` | 10 | 2 | `u16` |
| `tcb` | 12 | 4 | `u32` |
| `a` | 16 | 8 | `u64` |
| `b` | 24 | 8 | `u64` |

## Boot caps (`[boot_caps]`, D2-264 mục 4 / KT-420e — `boot_abi = 3`)

`boot_abi = 3` · sentinel `none_cspace = 0xFFFF`

| Trường (`[boot_caps.self]`) | Slot | Offset (B) |
|---|---:|---:|
| `self_tcb` | 10 | 0 |
| `self_cspace` | 20 | 2 |
| `ns_ep` | 28 | 4 |
| `self_vspace` | 35 | 6 |
| `ram_untyped` | 36 | 8 |
| `irq_ctrl` | 37 | 10 |
| `pci_ecam` | 38 | 12 |
| `pci_mmio` | 39 | 14 |

**Một** profile `BOOT_CAPS` (**8 × `u16` = 16 B**, align 2): bố cục **độc lập ảnh** nên không có `[boot_caps.proc*]`/2 profile; ảnh không có cap nào trong 5 cap mới thì ô đó = `0xFFFF` (sentinel vắng). 17 `EP_*` đã rời bố cục boot (PA (a) Ratchet Sunset, `KT-420b`) — cần cap thứ 9 lúc boot ⇒ bump `boot_abi` 3 → 4.
