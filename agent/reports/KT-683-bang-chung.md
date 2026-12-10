<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-683 — bằng chứng boot `ipc2c` x86_64 + bộ kiểm độc lập

**Trạng thái**: DONE (Lead/Agent 0, `D2-343`). **Commit**: `b778c90d`, dựng lại bằng chứng
`d739709c`. **Chi tiết + số đo**: [`agent/JOURNAL/kt-683-bang-chung.md`](../JOURNAL/kt-683-bang-chung.md).

- Bằng chứng là log boot **đo lại** trên cây sạch sau hợp nhất; header ghi `sha256=`/`lines=`
  của chính khối fence, không chép số cũ.
- `agent/JOURNAL/kt460-verify.py` khẳng định các tính chất `ipc2c` chỉ từ log (CR3 khác nhau,
  PA khác nhau, frame không rò, cap chuyển thật, TAP cuối đúng nguyên văn) **và** kiểm toàn vẹn
  sha256/lines của fence; `--self-test` có ca đột biến cho cả ba lớp.
- Giới hạn: script chứng minh tính nhất quán nội tại + toàn vẹn tệp, không ký số nguồn;
  đối chiếu `# conf image:` với ELF là nợ riêng (ghi trong journal).
