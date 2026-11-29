# Nhánh hợp nhất 3 spike — `spike/integration` @ `2f30e7b4` (chưa vào `main`)

Hợp nhất (--no-ff, không xung đột) ba nhánh spike đã chuẩn bị, để Agent 0 duyệt một lần là có ngay
ứng viên tích hợp đã qua **T1 + T2 + soak-aarch64 1000**:

| # | Nhánh | Commit | Nội dung |
|---|---|---|---|
| 1 | `spike/kt417f` | `c6fd9f0b` | `KT-417f`: bảng VM vào `KernelStore` (`type Vm`/`VM_EMPTY`), `FOOTPRINT_PARTS` 30, pin 172.424→179.824 + 10 vị trí runner |
| 2 | `spike/kt417g` | `5e8b4f1c` | `KT-417g`: hook `SyscallEnv::invoke(&mut S::Vm)`, vá 2 cặp lồng `mem_bridge`/`user-mem`, `aobj::machine()` 105→89 |
| 3 | `spike/kt424-console3` | `9693e12c` | `KT-424`: log UART aarch64 nguyên tử (buffer dòng/hart + khoá IRQ-safe), check TAP 6 đo phần cứng `AT S1E1R`, khối U-mode 128 B |

Nhánh `spike/integration` = 3 merge commit (`8c100aa8`, `8f5b34c2`, `2f30e7b4`) trên `main` `07f81d06`.
**Không xung đột** (git merge-tree sạch; `v2 check` rc=0).

## Bằng chứng trên nhánh hợp nhất @`2f30e7b4`

| Phép đo | Kết quả |
|---|---|
| `v2 check` | **rc=0**, 0 FAIL (129 s) |
| **T1** `gate --dev` | **PASS `85/69/16/0`** (700,3 s) |
| **T2** `gate --fast` (target trong cây) | **PASS `84/84 failed=0`** (780 s) — gồm ktest riscv64, product G1 (pin `parts=30 sum=179824`), hardening, wake dep-info, git-guard |
| **soak-aarch64 1000 × 3** | **PASS `1000/1000 lỗi=0`** (903 s), `BUILD_ID=22790a207b255e84` sha256 `2e022d66…` |

### Batch nặng cuối tuần (sau T1/T2) — tất cả xanh

| Phép đo @`2f30e7b4` | Kết quả |
|---|---|
| **L1-full 400k** (`l1-tier.sh --tier full`) | **PASS** 1401 s, 24/24 task phủ đủ seed (`heavy-int-l1-full.log`) |
| **soak-x86_64 600 × 3** | **PASS `600/600 lỗi=0`** (`heavy-int-soak-x64.log`) |
| **`mutants --all`** | **PASS — 36/36 KILLED**, survived=0, wrong-reason=0, stale=0 (4803 s, `heavy-int-mutants.log`) |
| **soak-aarch64 1000 × 3** | **PASS `1000/1000 lỗi=0`** (903 s, `BUILD_ID=22790a20…`) |

Bỏ **Miri** có lý do: ba thay đổi không đụng mô hình bộ nhớ/UB (asm `AT S1E1R` không chạy dưới Miri;
không thêm `unsafe`), nên Miri không phủ thêm gì cho tập này.

⇒ Ba thay đổi **tương thích và cùng xanh** trên một cây (T1 + T2 + L1-full + 2 soak + mutants); nếu
Agent 0 duyệt cả ba, chỉ cần merge `spike/integration` vào `main` rồi chạy **T2 trên main** (bắt buộc
theo §6.1) là xong. Nếu duyệt từng phần, merge từng nhánh như cũ (đã có bằng chứng riêng từng nhánh).

## Nợ còn lại (không đổi)

- `KT-417g`: 89 điểm `aobj::machine()` còn lại thuộc `KT-417h` (hoặc phải nới pin 12.288 B — không làm).
- `KT-424`: dòng > 256 B bị chia khối (cùng lớp, xác suất thấp; không call site kernel nào ở đường
  soak kiểm in > 256 B).
- Ba điểm xác nhận của `KT-417f` (`tls_tests` pin thứ 3, 2 trần General mới, 8 B bộ đếm trong dòng
  `vm_obj_meta`) và quyết định phạm vi `KT-417g` (BLOCKED §0d/§0f) vẫn chờ Agent 0.

## Bằng chứng kèm

`t1-integration-2f30e7b4.log`, `t2-integration-2f30e7b4.log`, `soak-integration.log`,
`t1-integration-meta.txt`, `soak-integration-meta.txt` (thư mục này).
