# Tiền thi công `W8h–W8j` — RECON + phán quyết `D2-269` (2026-12-01)

3 brief RECON (chỉ đọc, Lead thuê 3 sub-agent song song ở khe thấp điểm trưa 13:00–15:00 JST):
`recon-kt419.md` (153 dòng), `recon-kt419b.md` (56), `recon-kt420c.md` (316).

**`D2-269` (Agent 0, 15:15 JST) đóng trọn 15/15 câu hỏi** và tách chuẩn **6 task ≤ 3 h**:

| Task | Đợt | Nội dung | Ngân sách |
|---|---|---|---|
| `KT-419` | W8h-1 | `IrqControl`/`IrqHandler` (trừ `GetMsi`) + `IrqTable` ~288 B trong `Machine` (`FOOTPRINT_PARTS` 30→31) + riscv64 PLIC + MMIO `UART0` + mutant `mut-irq-no-ack` + TAP Q5 | 2,5 h |
| `KT-419c` | W8h-2 | aarch64 GIC SPI + x86_64 IOAPIC (`comirq`→`apic`) + a64 MAIR-device + gỡ `unsupported` `GetMsi` + TAP a64/x64 | 2,5 h |
| `KT-419b` | W8i-1 | `IOSpace` + `Frame.{MapIo,UnmapIo}` + `IoTable` trong `Machine` (`MAX_IOSPACES=4`, `MAX_IO_MAPPINGS=32`) + `IommuOps` + revoke | 3 h |
| `KT-419d` | W8i-2 | `vifast-virtio/src/iommu.rs` + glue 3 arch + ca âm DMA ngoài bảng (0 `spec/`) | 3 h |
| `KT-420c` | W8j-1 | `Tcb.Exec` spec + `invoke_exec.rs` + riscv64 thật + `rt/exec.rs` | 2,5 h |
| `KT-420d` | W8j-2 | `runtime/{mmio,dma,page}.rs` + `vifast-rt` (0 `spec/`, 0 `v2/kernel/` ⇒ **song song `KT-419`** sau `KT-417l`) | 2,5 h |

Điểm chốt đáng nhớ:
- **`IrqControl` KHÔNG qua `Untyped.Retype`** (chống chiếm UART/timer) — dùng `Machine::add_kernel_object`, giữ `boot_abi=2`.
- `IrqHandler` **không** là đích `Retype`; chỉ sinh từ `GetLine`/`GetMsi`; trùng line ⇒ `Busy 14`.
- `GetMsi` giữ `unsupported` tới `KT-419c` để **`KT-423b` giữ 0 dòng `v2/kernel/`**.
- `DmaBuf` được phép `from_raw_parts` **chỉ** trong `runtime/dma.rs` với 4 rào chắn; cache non-coherent a64 ghi nợ `HW1`.
- `Tcb.Exec`: cài thật riscv64, a64/x64 trả `NotSupported 18`; `exec(path)` chuyển sang `KT-422`.
- `heap_bytes=8192` giữ nguyên, đổi nguồn sang `Frame` thật + `alloc_pages(n)` + in `src=frame frames=2`.
