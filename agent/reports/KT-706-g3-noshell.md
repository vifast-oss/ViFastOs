<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-706 — G3: ca âm **"tắt shell"** (parity phải đỏ khi ảnh **không** có shell)

**Trạng thái**: `git add -A`, **chưa commit** (worktree `/private/tmp/vifast-wt/1`, nhánh
`task/kt706-g3-noshell`, base `90b5697a`). T2 **không chạy**. Nhật ký đầy đủ:
[`agent/JOURNAL/kt706-g3-noshell.md`](../JOURNAL/kt706-g3-noshell.md).

## 1. Ảnh ca âm

Ảnh dựng **mặc định** (`--no-default-features`): **không** `product-shell`/`product-pager`, nên
kernel in `# k3 halt` rồi `halt(0)` — không có đường xuống shell. Cùng **build-inputs** với ảnh
dương của KT-702, khác **feature** (vì vậy khác sha/byte; không dùng sha ảnh ca âm làm danh tính
ảnh sản phẩm). Boot smoke **một phiên** qua `qemu_guard.sh` có `# k3 halt` và **không** có
`# shell: up`. Lệnh build, đường dẫn và kích thước ở journal §1; log smoke đã stage:
`agent/JOURNAL/k6r02/noshell-boot-smoke-20261211.log`.

## 2. Kết quả ca âm — **đỏ đúng kỳ vọng**

Đo bằng đúng kịch bản của `spec/v1-parity.toml`, **cùng** đĩa seed chín mươi sáu block, cùng
cách bơm byte như lượt dương; chỉ thêm cờ đánh dấu ca âm. Lệnh đầy đủ ở journal §2 (cùng tham
số thời gian đã dùng cho lượt dương KT-702, không nới ngưỡng).

Trích nguyên văn từ log đã stage (log đầy đủ:
`agent/JOURNAL/k6r02/parity-product-noshell-20261211.log`):

```text scope-red=agent/JOURNAL/k6r02/parity-product-noshell-20261211.log
# run.sh: task=KT-77a mode=serial image=custom smp=1 negative=no-shell disk=287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73 disk_blocks=96
# parity: image_path=/tmp/kt706/target/riscv64gc-unknown-none-elf/release/vifast-kbin-riscv64 image_sha256=ca2e9c0a49a86caba881b9867317a9b69694f10962c24f61c3f89686189dae07 image_bytes=297536
# build: algo=kt134-v6 inputs=b749dd93095618b1 dirty=0
# k3 halt
not ok 1 - help: khong thay shell trong log (qemu_rc=0)
# parity: total=28 ok=0 deferred=0 active=28 spec_total=28 extra=0 (active_da_chay=28)
# parity: not_ok=28 timeout=0 khong_co_shell=28 qemu_rc=0
# parity: disk_master_sha256_before=287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73 disk_master_sha256_after=287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73 unchanged=1 boots=28 mode=copy
# parity: qemu_con_sot_total=1 qemu_cua_script=0
# parity: KET_LUAN=khong_co_shell (exit 5)
```

Đọc khối trên: **không** có `# shell: up`; mỗi mục `active` một `not ok` đúng phân loại "khong
thay shell trong log"; `timeout` bằng không (không phải ca timeout); đĩa seed **không đổi**.
Runner thoát **mã năm** — đúng hợp đồng exit "không thấy shell" của runner (mã ba dành cho "có
mục không khớp"); **không** sửa hợp đồng để ra mã ba. Không mục nào xanh: ca âm đỏ đúng kỳ vọng,
không sửa shell/kỳ vọng để xanh.

## 3. Runner, baseline, máy kiểm, tài liệu

- **Runner** `test/parity/run.sh`: thêm `--negative no-shell` (chỉ đi với `--mode serial`) —
  **chỉ đổi đường đo** + kiểm **tiền đề**: nếu log có `# shell: up` thì kết luận riêng "ca âm sai
  tiền đề" (mã lỗi cấu hình), không đọc là parity xanh. Đã tự kiểm nhánh này trên ảnh **có**
  shell (ảnh sản phẩm + một mục `help`): runner thoát mã hai với kết luận "ca âm sai tiền đề",
  không xanh. Không đổi `expect`, `serial_min_count`, `timeout_ms`; không thêm/bớt mục `active`;
  không retry.
- **Baseline** `agent/JOURNAL/k6r02/baseline.toml`: thêm bảng con `[negative_case.no-shell]`
  (`status="expected-red"`, `ok` bằng không, `not_ok` bằng `total`, `expect_ket_luan="khong_co_shell"`,
  `expect_exit` là mã năm, đĩa seed + `run_log` của ca âm). Baseline dương (ảnh sản phẩm, hai mươi tám
  mục đạt) **giữ nguyên**.
- **Máy kiểm** `tools/check-parity-baseline.py`: `check_negative_case()` kiểm độc lập bảng ca âm
  (thiếu bảng ⇒ đỏ; log phải tracked; header `mode/image/negative/disk/disk_blocks`; `ok` bằng
  không; `not_ok=total`; `khong_co_shell=not_ok`; `timeout` bằng không; `KET_LUAN`/`exit` đúng;
  không có `# shell: up`; mọi `not ok` đúng phân loại; TAP liên tục). `--selftest` giữ toàn bộ ca
  cũ và thêm ca mới, tổng **ba mươi lăm ca** PASS; `--root .` PASS.
- **Tài liệu**: `docs/guides/k6-parity.md` §2/§4/§5/§7 cập nhật (khối `scope-red=` trích log ca
  âm; log được đăng ký `[[negative_log]]` trong `test/rules/numbers-policy.toml` vì tên tệp không
  tự chứa `neg` — D2-112c).

## 4. Kiểm đã chạy

`bash -n test/parity/run.sh`; `py_compile` checker; selftest ba mươi lăm ca; `--root .`;
bộ kiểm số `verify-numbers` (luật một) — tất cả **PASS**. **Không chạy T2**. QEMU: một boot smoke + hai
mươi tám boot của runner + một boot tự kiểm tiền đề, tuần tự, chỉ PID của task; kiểm sau cùng
không còn QEMU của task. Lượt tự kiểm tiền đề có QEMU ngoài script lúc `qg_infra after` nên
`verdict=KHONG_HOP_LE` — chỉ dùng phân loại/exit, không dùng số thời gian.

## 5. Nợ / ghi nhận

- Dòng đếm cuối của runner ghi nhận **một** QEMU không thuộc script (hạ tầng trước/sau `verdict=OK`,
  `qemu_cua_script` bằng không); muốn ảnh chụp QEMU toàn máy bằng không phải đo lại lúc máy trống.
  Không nới ngưỡng, không kill PID lạ.
- **Ca âm `no-fs`** (shell có, FS tắt) vẫn chưa có cờ — nợ từ KT-702, giữ nguyên.
- **KT-84** đóng băng `artifacts/<sha>.bin` vẫn mở; danh tính bền của ảnh ca âm là dòng
  `# build:` (P20 — sha tệp phụ thuộc thư mục build).
