<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# K6R-05 (KT-695) — nhật ký: quét harness 23 marker trên ảnh sản phẩm riscv64

**Ngày**: 2026-12-11 (JST) · **Agent**: K6R-05 (sub-agent) · **Worktree**: `/private/tmp/vifast-wt/2`
· **Nhánh**: `task/k6r05-harness-riscv` · **Base/HEAD**: `9f1e2296` · **Stage**: `git add -A`,
**0 commit**.

**Máy đo**: macOS, 12 core · **QEMU**: `QEMU emulator version 11.1.3` · **Phiên QEMU của task**: 1
(chỉ PID của task; không `pkill` toàn cục) · **Khoá đo**: trống trước và sau lượt chạy.

**Ràng buộc đã giữ**: 0 sửa `spec/`, `kernel/`, `lib/`; 0 sửa `agent/QUEUE.md`,
`agent/DECISIONS.md`, `agent/STATE.md`, `bin/lib/steps_check.sh`; 0 tạo/xoá worktree; 0 commit.

## 1. Thay đổi (chỉ `test/boot/product-riscv64.sh`)

- **Trước**: một phép quét với **4 chuỗi hẹp** (`ktest`, `# harness`, `not ok`, `TAP_TESTS`)
  truyền tại chỗ cho `harness_scan_count` ⇒ G6 trên arch chính chỉ kiểm 4/23 tiền tố D2-08.
- **Sau**: hàm `harness_image_gate <ảnh> <nhãn>` dùng **chung** cho đường chạy thật và
  `--red-selftest`; gọi `harness_scan_count_strings` **không nêu marker** ⇒ dùng đúng
  `HARNESS_SCAN_MARKERS` (**23 tiền tố**) từ `test/boot/lib/harness-scan.sh` — một nguồn, không
  chép danh sách; cùng cách `product-aarch64.sh:245`/`product-x86_64.sh:243`.
- Giữ **3 chuỗi hẹp cũ** `ktest`, `# harness`, `TAP_TESTS` (không nằm trong bộ 23) làm lớp phụ để
  không mất khả năng bắt `ktest`/`TAP_TESTS`; `not ok` đã nằm trong bộ 23 nên không lặp. Ngưỡng
  vẫn là **0** cho cả hai lớp — không nới.
- Thêm **ca âm thật** trong `--red-selftest` (**0 build/0 QEMU** cho phần ca âm): ảnh giả sạch ⇒
  XANH; ảnh giả có `ktest`/`# harness`/`TAP_TESTS` ⇒ ĐỎ; ảnh giả có `# trap:` (chỉ có trong bộ 23,
  ngoài bộ 4 cũ) ⇒ ĐỎ — chứng minh đã quét đủ 23 và bộ đếm có răng; khẳng định
  `HARNESS_SCAN_COUNT=23`.
- **Không** đổi ảnh sản phẩm, **không** đổi ngưỡng, **không** thêm `#[ignore]`.

## 2. Chạy thật (QEMU)

Lệnh (1 lượt, không retry):

```bash
KT_LOGDIR=/private/tmp/vifast-wt/2/agent/JOURNAL/k6r05-logs \
  bash test/boot/product-riscv64.sh >agent/JOURNAL/k6r05-product-riscv64.log 2>&1
# exit = 1
```

Dòng kết luận trong log:

```
# product-riscv64: checks=75 fails=1 image=/private/tmp/vifast-wt/2/kernel/target/riscv64gc-unknown-none-elf/release/vifast-kbin-riscv64 log=/private/tmp/vifast-wt/2/agent/JOURNAL/k6r05-logs/kt343-product.log
```

- **`checks=75`, `fails=1`**; exit **1**. Phép kiểm đỏ **duy nhất** (dòng 4 của log):

```
not ok 3 - D2-08: ảnh sản phẩm riscv64 chứa 22 harness marker (22 ở 23 tiền tố D2-08 + 0 ở ktest/# harness/TAP_TESTS; cần 0)
```

- 75 dòng `ok` + 1 dòng `not ok` trên stdout. Lưu ý hành vi **có trước**: `bad()` không tăng
  `CHECKS` nên sau `not ok 3` dòng kế tiếp là `ok 3` (số hiệu lặp). Không sửa trong task này.
- Các phép kiểm còn lại xanh: feature-graph (0 crate bật `ktest`), budget
  (`data+bss=114536` ≤ `262144`), boot `# k3 image=product`, FS/exec, `# net:` + TCP server host,
  ca âm `no-netsrv`/exec/meta. Serial QEMU: `agent/JOURNAL/k6r05-logs/kt343-product.log`.
- Neo danh tính ảnh: sha256 `5e0a5cb0b7c3155127788cd1efce4dacd1e1746d0d68ded08116703a44cc5720`,
  `935872` byte, dòng `# build: algo=kt134-v6 inputs=8e8542e83795ec09 dirty=0`, HEAD
  `9f1e2296ffc2a8cc00af783d2d09504aafbd3569`.
- QEMU kết thúc, không còn tiến trình `qemu-system-riscv64` sau lượt chạy.

## 3. Kết quả quét 23 tiền tố trên ảnh riscv64 (ĐỎ)

Cùng ảnh vừa build (`--features product-all`), quét bằng chính `lib/harness-scan.sh`:

| Cách đếm | Tổng |
|---|---:|
| `harness_scan_count` (lần xuất hiện) | **25** |
| `harness_scan_count_strings` (dòng `strings`) | **22** |

Chi tiết theo tiền tố (`occurrences` / dòng-`strings`):

| Tiền tố | occ | lines | Nguồn trong ảnh (đường dẫn: dòng) |
|---|---:|---:|---|
| `TAP version 13` | 1 | 1 | `kernel/vifast-kbin-riscv64/src/main.rs:89` (smoke K3 sản phẩm) |
| `ok 1 - ` | 1 | 1 | `kernel/vifast-kbin-riscv64/src/main.rs:418` (smoke K3 sản phẩm) |
| `# smp:` | 5 | 5 | `main.rs:376`, `:393`, `:399`, `:413`; `proc_rt.rs:1318` (chẩn đoán/bằng chứng sản phẩm) |
| `# net:` | 4 | 1 | ELF `netsrv_qemu.elf` nhúng (`proc_netsrv.rs:53`; nguồn `user/programs/netsrv_qemu.rs`) |
| `# blk:` | 1 | 1 | ELF `fs_qemu.elf` nhúng (`proc_fs_srv.rs:343`; nguồn `user/programs/fs_qemu.rs`) |
| `# pci:` | 8 | 8 | ELF `pci_probe.elf` nhúng (`proc_boot.rs:156`; nguồn `user/programs/pci_probe.rs`) + `vifast-plat-riscv64/src/pci.rs:354,366` |
| `# ipi:` | 1 | 1 | `vifast-plat-riscv64/src/ipi.rs:251` |
| `# mmu:` | 2 | 2 | `main.rs:145`; `vifast-plat-riscv64/src/mmu.rs:585` |
| `# trap:` | 2 | 2 | `vifast-plat-riscv64/src/lib.rs:645,660` |

- Lớp phụ 3 chuỗi hẹp: `ktest` = 0, `# harness` = 0, `TAP_TESTS` = 0.
- Bỏ riêng hai tiền tố TAP smoke của K3 (`TAP version 13`, `ok 1 - `) thì ảnh **vẫn còn** 23 lần
  xuất hiện / 20 dòng thuộc 7 tiền tố còn lại ⇒ đỏ **không** phải chỉ vì smoke K3.
- Bản chất hit: **bằng chứng/chẩn đoán sản phẩm** dùng cùng tiền tố với bộ quét harness (K3 TAP
  smoke; `# smp:`/`# mmu:`/`# trap:`/`# ipi:`/`# pci:` của plat; `# net:`/`# blk:`/`# pci:` trong
  ELF U-mode nhúng), **không** phải mã harness: feature-graph xanh, log boot không có `not ok`
  (`ok 49 - log: không 'not ok'`), lớp hẹp 0. Nhưng theo **định nghĩa máy** đang dùng cho
  aarch64/x86_64 (23 tiền tố, ngưỡng 0) thì ảnh riscv64 **không sạch**.

## 4. Ca âm (0 build/0 QEMU cho phần ca âm)

- `bash test/boot/product-riscv64.sh --red-selftest` ⇒ **PASS 34/34**, exit 0
  (`agent/JOURNAL/k6r05-red-selftest.log`). 4 ca mới:
  - `ok 23` — ảnh giả sạch ⇒ cổng XANH;
  - `ok 24` — ảnh giả `ktest`/`# harness`/`TAP_TESTS` ⇒ cổng ĐỎ (lớp hẹp còn răng);
  - `ok 25` — ảnh giả `# trap:` (marker **chỉ có trong bộ 23**) ⇒ cổng ĐỎ;
  - `ok 26` — `HARNESS_SCAN_COUNT=23` + `HARNESS_SCAN_MARKERS` đủ 23 (một nguồn).
- `bash test/boot/lib/harness-scan.sh --selftest` ⇒ **PASS 8/8**, exit 0
  (`agent/JOURNAL/k6r05-harness-scan-selftest.log`) — bộ 23 tiền tố và ca âm của thư viện còn nguyên.

## 5. Kết luận / nợ

- **Phần máy quét của K6R-05 đã xong**: riscv64 dùng đủ 23 tiền tố D2-08 từ một nguồn, có ca âm
  thật chạy 0 build/0 QEMU; không chép danh sách, không nới ngưỡng.
- **G6 (OD-K6-2 tiêu chí 6) vẫn KHÔNG đạt** trên ảnh sản phẩm riscv64 theo đúng định nghĩa máy
  đang áp cho aarch64/x86_64: ảnh chứa 9/23 tiền tố (25 lần xuất hiện / 22 dòng). Đây là **phát
  hiện**, không phải lỗi runner.
- Theo luật task (#5), **không** sửa ảnh/kernel ở đây. Cần quyết định của Lead/Agent 0 (một trong
  các hướng): dời/đổi tên chẩn đoán sản phẩm khỏi ảnh; tách ELF bằng chứng khỏi ảnh sản phẩm;
  hoặc sửa định nghĩa tiêu chí (không được tự miễn trừ tiền tố). Sau quyết định, chạy lại
  `bash test/boot/product-riscv64.sh`.
- Nợ K6R-05 chuyển từ "máy quét thiếu 19 tiền tố" sang "ảnh/criterion vướng tiền tố sản phẩm";
  bảng `K6-EVIDENCE-CURRENT.md` §2 dòng G6 cần cập nhật bởi task có quyền (không sửa ở đây).

## 6. Tệp bằng chứng

| Tệp | Nội dung |
|---|---|
| `agent/JOURNAL/k6r05-product-riscv64.log` | stdout/stderr lượt chạy thật (có dòng `not ok` D2-08) |
| `agent/JOURNAL/k6r05-logs/kt343-product.log` | serial QEMU của lượt chạy thật |
| `agent/JOURNAL/k6r05-red-selftest.log` | `--red-selftest` (34/34) |
| `agent/JOURNAL/k6r05-harness-scan-selftest.log` | `harness-scan.sh --selftest` (8/8) |
| `agent/JOURNAL/k6r05-logs/kt342-build.log` | build ảnh (no-op, cùng `inputs`) |
| `agent/reports/K6R-05-harness-riscv64.md` | báo cáo ngắn |
