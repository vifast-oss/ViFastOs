<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# K6R-05 (KT-695) — quét harness 23 marker trên ảnh sản phẩm riscv64

**Trạng thái: ĐỎ (phát hiện).** Nhánh `task/k6r05-harness-riscv` @ `9f1e2296`; đã stage,
**0 commit**. Số đo nằm ở `agent/JOURNAL/k6r05-harness.md`.

## Thay đổi

`test/boot/product-riscv64.sh` nay quét **23 tiền tố D2-08** từ **một** nguồn
`test/boot/lib/harness-scan.sh` (gọi không nêu danh sách — không chép lại; cùng bộ
aarch64/x86_64), thay cho 4 chuỗi hẹp. Giữ 3 chuỗi hẹp cũ (`ktest`, `# harness`, `TAP_TESTS`)
làm lớp phụ. Thêm **ca âm thật** trong `--red-selftest` (0 build/0 QEMU cho phần ca âm): ảnh giả
có marker ⇒ cổng ĐỎ, gồm `# trap:` chỉ có trong bộ 23. Không đổi ảnh, không đổi ngưỡng, không
thêm `#[ignore]`.

## Kết quả

- Chạy thật `bash test/boot/product-riscv64.sh`: **ĐỎ** — phép kiểm duy nhất đỏ là D2-08; các phép
  kiểm còn lại xanh. `checks=`/`fails=` và bảng hit ở journal §2–§3.
- Quét 23 tiền tố trên ảnh riscv64: **có hit** ở nhiều tiền tố; kể cả bỏ hai tiền tố TAP smoke
  của K3, ảnh vẫn còn hit. Hit đến từ **bằng chứng/chẩn đoán sản phẩm** (K3 TAP smoke; `# smp:`/
  `# mmu:`/`# trap:`/`# ipi:`/`# pci:` của plat; `# net:`/`# blk:`/`# pci:` trong ELF U-mode
  nhúng), không phải mã harness: feature-graph xanh, log boot không `not ok`, lớp hẹp 0 hit.
  Nhưng theo đúng định nghĩa máy đang dùng cho aarch64/x86_64 thì ảnh riscv64 **không sạch**.
- Ca âm: `--red-selftest` **PASS**; `harness-scan.sh --selftest` **PASS** (số ca ở journal §4).

## Bằng chứng

- `agent/JOURNAL/k6r05-product-riscv64.log` — log chạy thật, có dòng `not ok` của D2-08
- `agent/JOURNAL/k6r05-logs/kt343-product.log` — serial QEMU
- `agent/JOURNAL/k6r05-red-selftest.log`, `agent/JOURNAL/k6r05-harness-scan-selftest.log`
- `agent/JOURNAL/k6r05-harness.md` — số đo, nguồn từng tiền tố, neo ảnh/HEAD

## Phát hiện và nợ

- Phần **máy quét** của K6R-05 đã xong: riscv64 dùng đủ 23 tiền tố, một nguồn, có ca âm.
- **G6 (OD-K6-2 tiêu chí 6) vẫn không đạt** trên ảnh riscv64: tiền tố harness trùng với bằng
  chứng/chẩn đoán sản phẩm. Theo luật task, **không** sửa ảnh/kernel ở đây.
- Cần quyết định của Lead/Agent 0: dời/đổi tên chẩn đoán khỏi ảnh, tách ELF bằng chứng, hoặc sửa
  định nghĩa tiêu chí (không tự miễn trừ tiền tố); rồi chạy lại runner. Nợ K6R-05 chuyển từ
  "máy quét thiếu" sang "ảnh/criterion vướng tiền tố sản phẩm"; dòng G6 trong
  `agent/JOURNAL/K6-EVIDENCE-CURRENT.md` cần task có quyền cập nhật.
