# KT-683 — bằng chứng ipc2c x86_64 + bộ kiểm độc lập

**Trạng thái**: DONE (Lead/Agent 0 chốt cùng `D2-343`).
**Commit**: `b778c90d` (nhánh), merge `5c777f11`; **dựng lại bằng chứng** `d739709c` sau audit P1-2.

## 1. Vì sao dựng lại

Audit độc lập phát hiện bản đầu **không tự nhất quán**: header khai `sha256 a8accbf1…`, 292 dòng,
nhưng khối fence thực tế 293 dòng và sha256 khác; log lại thu trên cây `295bdc8b` (trước KT-680),
nên `# build:`/`# conf image:` không tái lập trên cây hợp nhất. Đây là lỗi bằng chứng thật ⇒
**không** sửa header cho khớp số cũ, mà **đo lại** trên cây sạch và ghi đúng số mới.

## 2. Bằng chứng mới (nguồn: máy kiểm)

- Lệnh: `KT257_LOGDIR=/tmp/kt683-log bash test/boot/run-x86_64.sh` trên HEAD `b99e6fb1`, `dirty=0`.
- Kết quả runner: **47/47**, rc=0, 14:12:43 → 14:16:29 +0900.
- `boot-1.log`: **292 dòng**, 20.031 byte, sha256 `c25b0f0cfbf9a85f61628330bc61f6351bb7d8327b84c3d735bae02bba72b548`.
- `# build: algo=kt134-v6 inputs=fdbf356216bc3c8c dirty=0`; `# conf image: build=9642498efc03fe3b text=266240`.
- `agent/JOURNAL/kt460-evidence.log` chứa header `head=/sha256=/lines=` + log **nguyên byte**
  trong fence; sha256/lines ở header là **của chính khối fence**.

## 3. Bộ kiểm độc lập `agent/JOURNAL/kt460-verify.py`

- Đọc log, khẳng định 38 điều kiện chỉ từ log: `cr3_a != cr3_b`, `pa_diff=1`, `frames_before == frames_after`,
  `cap_xfer=1`, 2 dòng `neg cap` có `slot_empty=1`, 3 dòng `switch` khớp `switches`, `ok 47` đúng
  nguyên văn, không `not ok`, không `cr3 fail`.
- **Mới (vá P1-2/P2-10)**: kiểm **toàn vẹn** — `sha256=`/`lines=` ở header phải khớp khối fence
  (đọc **byte**, không qua text-mode để giữ `\r`); `--self-test` thêm 4 ca: intact, sửa sha header,
  sửa lines header, sửa 1 byte trong fence — cả 4 cho kết quả đúng (3 ca đỏ đúng lý do).
- Chạy thật: `python3.12 agent/JOURNAL/kt460-verify.py agent/JOURNAL/kt460-evidence.log` →
  **38 PASS, rc=0**; `--self-test` → **PASS**.

## 4. Giới hạn (trung thực)

- Script chứng minh **tính nhất quán nội tại + toàn vẹn tệp**, không chứng minh log do QEMU sinh
  (không có chữ ký máy). Việc log khớp `# build:`/`# conf image:` của cây là do lệnh chạy ghi lại;
  muốn xác thực sâu hơn cần đối chiếu `# conf image:` với ELF bằng `test/conformance/image_digest.py`
  — ghi nợ, không tuyên bố quá mức.
- Thứ tự TAP trong log không tăng dần (43 trước 12) là hành vi **có sẵn từ trước**, runner chỉ đếm
  đủ 47 + plan 1..47; audit ghi nhận, không phải hồi quy của task này.
