<!-- SINH TỰ ĐỘNG bởi `./v2/bin/v2 nightly` — KHÔNG SỬA TAY (QD Q12). -->
<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->

# Trạng thái nightly — ViFastOs v2

- kết quả: FAIL
- nguồn số đo: khối `scope=` bên dưới, trích nguyên văn từ log tóm tắt của chính lần chạy
  (`v2/agent/JOURNAL/nightly/<run-id>/summary.log`); commit log cùng tệp này.

```text scope=nightly/nightly-20261207-091920-68067e63/summary.log
# nightly run=nightly-20261207-091920-68067e63 head=68067e63 dirty=1
# flags=--soak (profile=mặc định (4 bước KT-348, trước KT-347b); N=1000/1000/600/600; runs=3)
# started=2026-12-07T09:19:20Z ended=2026-12-07T09:22:15Z
# step=soak rc=0 wall_ms=161000 label=Soak riscv64 ảnh sản phẩm (N=1000 × 3 luồng) log=step-1-soak.log
# step=soak rc=3 wall_ms=14000 label=Soak aarch64 ảnh sản phẩm (N=1000 × 3 luồng) log=step-2-soak.log
# result=FAIL
```
