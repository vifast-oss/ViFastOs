# KT-681 — sửa số headroom `store.rs` + dải TAP bất khả `run-aarch64.sh`

**Trạng thái**: DONE (Lead/Agent 0 chốt cùng `D2-343`, sau T2 trên cây hợp nhất).
**Phạm vi**: chỉ chú thích/thông điệp — **0 đổi logic**, 0 `spec/`, 0 ngưỡng, 0 dependency.
**Commit**: `78adf5df` (nhánh), merge `f95f47e0`.

## 1. `store.rs` — số đúng là 913.408 B / 124 KiB (không phải 978.944 / 126 KiB)

Vế cũ: `768 KiB ≤ 978.944 B − 126 KiB headroom` **sai phép trừ** (978.944 − 126 KiB = 849.920 B ≠
786.432 B) và **thiếu một hạng tử**. Code là nguồn sự thật (`AGENTS.md` §1.1):

| Hạng tử | Nguồn | Byte |
|---|---|---:|
| Cửa sổ NOLOAD 2 MiB sau image | `mmu.rs::Layout::detect` (`guard_start + 2 MiB`) | 2.097.152 |
| − `HART_AREA_BYTES` | `plat-common/src/smp.rs` (`0xE8000`) | 950.272 |
| − `ARENA_BYTES` (page table arena) | `mmu.rs` | 65.536 |
| − `OBJ_ARENA_BYTES` (object layer) | `plat-riscv64/src/obj.rs` | 98.304 |
| − `OBJ_ARENA_GAP` | `plat-riscv64/src/core_bridge.rs` | 4.096 |
| − `CORE_ARENA_BYTES` (arena nhãn core) | `plat-riscv64/src/core_bridge.rs` | 65.536 |
| = **cửa sổ cho `Machine<UntypedStore>`** | `mmu.rs::general_machine_range()` | **913.408 (`0xDF000`)** |
| − `GENERAL_MODEL_BUDGET` | `vifast-core/src/store.rs` (768 KiB) | 786.432 |
| = **headroom** | | **126.976 B = 124 KiB** |

Vì sao "188 KiB" (978.944 − 768 KiB) sai: `978.944` là cửa sổ tính **từ đáy core arena**
(`0x8060_0000 − 0x8051_1000`), tức còn **bao gồm** 64 KiB core arena — hạng tử mà
`general_machine_range()` trừ ra trước khi đặt `Machine`. Cộng/trừ đúng theo hàm thật cho
`913.408` và `124 KiB`. Bản vá chỉ đổi chú thích; hằng `GENERAL_MODEL_BUDGET` giữ nguyên
786.432 B (không nới ngưỡng).

## 2. `run-aarch64.sh` — xoá dải TAP bất khả

- Bỏ các dải `TAP 36..44`, `42..44`, `47..49` (đánh số cũ, **bất khả** với ảnh hiện tại: tổng TAP
  là **39**, không thể có dải liên tục tới 44/49). Ghi danh sách đúng **1..39** kèm nguồn
  (`TAP_TESTS` trong `main.rs`, assert `TAP_TESTS == 39` ở `coretest.rs`), `EXPECT_TESTS` mặc định
  39, **30 ca âm**.
- Diff phi-comment chỉ còn 4 chuỗi thông điệp `TAP 41/42/43/44` → `25/26/27/28` (số hiệu đúng
  trong danh sách 1..39). `EXPECT_TESTS` đã là 39 từ trước; **không** đổi kỳ vọng máy kiểm.

## 3. Bằng chứng

- `bash -n test/boot/run-aarch64.sh` OK.
- `./bin/vifast check` trên cây nhánh: xanh (log `agent/JOURNAL/kt680-logs/check-final.log`
  của bước check chung; runner aarch64 chạy ở T2).
- T2 trên cây hợp nhất: `run-aarch64` **40/40** (tests=39), `tap-parity` PASS.
- `verify-numbers ok=5 fail=0` (bước check).

## 4. Ghi chú

- Tài liệu `D2-340`/`QUEUE` (dòng KT-681) từng ghi kỳ vọng "188 KiB" — **đính chính** tại
  `D2-343`: kỳ vọng đó dựa trên công thức thiếu `CORE_ARENA_BYTES`; số đúng là 913.408 B / 124 KiB.
