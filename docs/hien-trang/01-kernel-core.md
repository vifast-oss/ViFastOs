# 01. Lõi kernel (`kernel/vifast-core`)

`vifast-core` là máy trạng thái thuần của microkernel: `#![no_std]`, `#![forbid(unsafe_code)]`, 0 `cfg(target_arch)`. Mọi tương tác phần cứng đi qua trait (`ArchVmOps`, `IommuOps`), mọi quan sát kiểm thử đi qua `CoreObserver`.

## 1. Lõi Kép `Machine<S: KernelStore, O: CoreObserver>`

- **`StaticStore` (hồ sơ Mission)**: bảng cố định `Copy`, toàn bộ nằm trong `Machine` (0 global `static`), ngân sách tĩnh giữ dưới trần `[TK]` `184.832 B` (pin cứng `196.608 B`).
- **`UntypedStore` (hồ sơ General)**: cấp phát động từ `BootArena`, hỗ trợ số lượng object/TCB lớn hơn (ngân sách `[TK]` `≤ 768 KiB`, kiểm headroom qua `GENERAL_ENVELOPE_BYTES`).
- **`CoreObserver`**: `NoopObserver` (0 byte trong ảnh sản phẩm) vs `TestObserver` (cho `vifast-sim` và `vifast-ktest`).

## 2. Mô hình đối tượng & Capability

- **Một cây Capability/MDB duy nhất** trong `vifast-core`: `Untyped`, `CNode`, `Tcb`, `SchedContext`, `Endpoint`, `Notification`, `Reply`, `Frame`, `PageTable`, `VSpace`, `IrqControl`/`IrqHandler`, `IOSpace`, `PowerControl`.
- **ABI**: 16 syscall (dải `0..15`, trong đó `14 = Exit`, `15 = DebugGetInfo`) và 19 mã lỗi — nguồn sự thật duy nhất ở [`../../spec/abi.toml`](../../spec/abi.toml) và bảng sinh tự động [`../abi.md`](../abi.md).
- **Thu hồi (`Revoke` / `Delete`)**: theo cây dẫn xuất MDB; gồm cả 6 móc teardown phần cứng cho `IOSpace`/`Frame` (unmap → detach → bảng → PA) và bảo vệ W^X chéo CPU/DMA.

## 3. Lập lịch, IPC & SMP

- **MCS (Mixed-Criticality Scheduling)**: `SchedContext` mang ngân sách thời gian, tặng kèm (donation) qua `Call`/`Reply`, nạp lại qua `Refill`.
- **IPC**: `Send`/`Recv`/`Call`/`ReplyRecv`/`NBSend` đồng bộ; `Notification` bất đồng bộ; `WaitAddr` cho futex/std PAL; `Exit(code)` đưa TCB sang `BlockedOnSend` trên `fault_ep` với `FaultKind::Exit`.
- **SMP**: `PerHartState` tách khỏi bảng dùng chung; TLB shootdown fan-out bằng IPI (kiểm tới 8 hart S-mode, U-mode trần 2 hart theo thiết kế `KT-473c`).

## 4. Bất biến bắt buộc kiểm bằng máy

- `check_sched` hai chiều (chống lỗi v1 `N6`: `Ready` phải có trong runqueue).
- `check-wake-paths.py --combined` + `check-wake-depinfo.py` (chống lỗi v1 `N7`: wake hai ngữ nghĩa).
- `check-api-boundary.py` (ngăn rò rỉ nội bộ ra ngoài biên API).
- `vifast-sim` kiểm vi sai tất định `vifast-core` (L1: 1.000 seed ở T1/T2; 100.000 × 4 cấu hình ở `nightly`) + Miri trên `vifast-objmem`/`vifast-core` + mutation testing (`mutants.toml`).
