# Merge `D2-265` — `spike/integration` → `main` + T2 trên `main` (Cao điểm 1, 2026-11-30)

Thực thi mục 5 của `D2-265` (Agent 0, 00:55 UTC): kiểm đường panic `pl011.rs`, merge `--no-ff`
`spike/integration` @`2f30e7b4`, chạy **T2 bắt buộc trên `main`**, chứng nhận 3 task.

## Kết quả

| Bước | Kết quả |
|---|---|
| `git pull --ff-only` | `4c1d4524` → **`af435ad3`** (D2-265), sạch |
| Merge `--no-ff` `spike/integration` (`2f30e7b4`) | **`f55cbef4`**, 24 tệp, +1217/−129, **0 xung đột** |
| **T2 `gate --fast` trên `main`** @`f55cbef4` | **PASS `84/84`, failed=0** — `# gate-wall 811413 ms` (811,4 s), 01:18:05→01:31:39 UTC |
| Push | `af435ad3..f55cbef4` → `origin/main` |

T2 xanh trên `main` ⇒ theo `D2-265` mục 5 / mục 8: **`KT-417f` + `KT-417g` + `KT-408g` = `DONE`**
(Agent 0 lật `QUEUE`; tiến độ thực **45/56 = 80,4 %**).

## Kiểm đường `PANIC`/`halt` của `pl011.rs` (yêu cầu `D2-265` mục 4)

Đã đọc mã nhánh hợp nhất (`pl011.rs`, `highentry.rs`, `syscall_env.rs`, `kbin-aarch64/src/main.rs`):

- `#[panic_handler]` chỉ dựng `Console` → `writeln!("PANIC: …")` → `debug_halt(1)`; **không** giữ khoá
  nào trước khi in.
- Mọi vùng giữ khoá của `pl011::write_str` (khoá `TX[hart]`), `absorb` và `flush_bytes` (khoá
  `UART_FLUSH`) **không có** đường panic *trong ảnh sản phẩm* (release): `absorb` chỉ có
  `debug_assert!(self.len < LINE_BUF_BYTES)` — assertion này **bất biến đúng** (`len` được reset về 0
  ngay khi bằng `LINE_BUF_BYTES`), nên **không** thể nổ kể cả build debug; `flush_bytes` chỉ gọi
  `write_byte` (ghi MMIO, vòng lặp biên) — không `unwrap`/`panic!`/`assert`.
- Chỉ số `TX[hart]` nằm **trước** khi lấy khoá; `current_hart()` trả `Option<usize>` với `unwrap_or(0)`,
  `hart_index` do bootinfo chặn `< MAX_HARTS = 8` (đã có test).
- ⇒ **Không** có khả năng tự khoá `TX`/`UART_FLUSH` khi panic ⇒ không cần `try_lock`/nhả khoá khi panic.
  Giới hạn đã biết (giữ nguyên, không nới): dòng > 256 B bị **chia khối** (cùng lớp, xác suất thấp;
  không call site kernel nào ở đường soak kiểm in > 256 B).

## Việc kế theo `D2-265`

- **Cao điểm 2 (06:00–10:00 UTC)**: `./v2/bin/v2 nightly --step miri` trên `main` mới — bắt buộc vì
  `KT-417f/g` chạm `vifast-core`, đổi `build-inputs`; L1-full 400k / mutants 36/36 / soak-aarch64
  1000/1000 / soak-x86_64 600/600 tại `2f30e7b4` **tái dùng hợp lệ §6.3** (cây mã `main` trùng khớp).
- **Thấp điểm (sau `04:00`/`10:00 UTC`)**: mở `W8f` 2 slot song song **`KT-417h` ∥ `KT-418d`** (0 %
  chồng tệp) → `W8g` (`KT-417i`) → `W8h` (`KT-419`) → `W8i` (`KT-419b`) → `W8j` (`KT-420c`).
- Dọn nhánh/worktree `spike/*` sau T2: `spike/integration`, `spike/kt417f`, `spike/kt417g`,
  `spike/kt424-console*` (đã hợp nhất; giữ lại mốc bằng chứng trong `JOURNAL/`).

## Bằng chứng kèm

`t2-main-f55cbef4.log` (336 KB), `t2-main-f55cbef4-meta.txt`.
