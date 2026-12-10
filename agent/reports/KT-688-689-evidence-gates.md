<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-688 + KT-689 — máy kiểm bằng chứng (baseline parity + danh tính build)

**Trạng thái**: đã stage, **chưa commit** (HEAD `ea406c64`, nhánh `task/kt688-689-evidence-gates`);
host-only, không QEMU; không chạm `spec/`, `docs/v1/`, `docs/v2/`, `kernel/`, `lib/`, `user/`,
`test/boot/`, `agent/{QUEUE,DECISIONS,STATE}.md`; không nới ngưỡng nào. **Chi tiết + số đo**:
[`agent/JOURNAL/kt688-689-evidence-gates.md`](../JOURNAL/kt688-689-evidence-gates.md).

## Máy kiểm + cổng

- `agent/JOURNAL/k6r02/baseline.toml`: baseline parity máy đọc được, `status=known-gap`, log TAP đã
  commit làm nguồn. Bước **chín mươi tám** của `./bin/vifast check` đối chiếu baseline ↔ log (log
  phải tracked, `ok+not_ok` phải bằng `total`, `status`/`KET_LUAN` phải khớp) và chạy tự kiểm.
- `tools/check-build-identity.py`: bước **chín mươi chín** — mọi dòng `# build:` trong bốn nhóm tệp
  bằng chứng phải đúng khuôn `algo`/`inputs`/`dirty`; tệp nhận chứng (summary `# result=PASS`,
  `STATUS.md`) **thiếu** danh tính hoặc `dirty` bằng một ⇒ ĐỎ; `inputs=unknown`/`algo=unknown` có **mã
  riêng**; allowlist **theo tên** (mười ba tệp lịch sử) thay cho pattern.
- `tools/nightly-report.py` (K6R-04): `render` phát dòng `# build: algo=… inputs=… dirty=…` lấy từ
  `test/boot/build-rev.sh` (không sửa tệp ấy, không sửa `bin/lib/nightly.sh`), chèn ngay trước
  `# result=`; không tính được ⇒ ghi `unknown`, máy kiểm ĐỎ bằng mã riêng chứ không im lặng.
- `tools/check-nightly-evidence.py`: nhận dòng mới (tuỳ chọn — summary cũ không có vẫn PASS), sai
  khuôn ⇒ `E_SUMMARY_SHAPE`.
- `CHECK_STEPS_EXPECTED` tăng thêm hai (lên năm mươi bảy); id của hai bước mới đã vào dòng cộng
  `lane_failed`.

## Kết quả [ĐO] (số cụ thể trong JOURNAL)

- Cả hai máy kiểm: tự kiểm PASS (`--selftest`), quét cây thật PASS (`--root .`).
- `check-nightly-evidence.py`: tự kiểm PASS, quét cây thật PASS — mọi lượt nightly cũ vẫn xanh.
- `check-selftest-wiring.py --root .`: PASS, không thêm miễn trừ nào.
- `nightly-report.py render` trên fixture: dòng danh tính đúng định dạng trong `summary.log` và
  trong khối `scope=` của `STATUS.md`; `verify` PASS. Không chạy nightly thật.
- `./bin/vifast check`: **PASS**, đăng ký và chạy đủ số bước, không bước nào đỏ; wall ghi trong
  JOURNAL. Một lượt trung gian đỏ ở luật máy K6 số một vì báo cáo này còn số viết tay — đã sửa
  bằng cách đưa số sang JOURNAL (đúng luật), rồi chạy lại toàn bộ.

## Allowlist

Mười ba mục **chính xác theo tên** (mười hai `summary.log` của lượt `# result=PASS` +
`agent/reports/STATUS.md`), mỗi mục kèm lý do; ký tự glob ⇒ ĐỎ `E_ALLOW_PATTERN`. Đây là bằng
chứng **lịch sử** (trước K6R-04); lượt nightly mới không có mục nào nên buộc mang danh tính thật.

## Nợ

- **K6R-04 đã xong**; còn lại là theo dõi lượt nightly thật đầu tiên: nếu nó ghi `unknown` thì bước
  chín mươi chín ĐỎ đúng mã riêng — nghĩa là môi trường nightly không tính được dấu vân tay; sửa
  môi trường, không nới luật.
- **KT-688 vẫn `known-gap`**: muốn nâng `ok` phải thêm lệnh shell U-mode theo task riêng rồi đo lại
  parity; không sửa `spec/`, không sửa baseline cho vừa ý.
- Hai bước mới kiểm **sự thật của lời khai** và **khuôn danh tính**, không chạy lại QEMU/build;
  `sha256` ảnh vẫn không phải danh tính xuyên thư mục (P20).
