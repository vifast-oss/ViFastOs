<!-- SINH TỰ ĐỘNG bởi `./bin/vifast nightly` — KHÔNG SỬA TAY (QD Q12). -->
<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->

# Trạng thái nightly — ViFastOs v2

- kết quả: FAIL
- nguồn số đo: khối `scope=` bên dưới, trích nguyên văn từ log tóm tắt của chính lần chạy
  (`agent/JOURNAL/nightly/<run-id>/summary.log`); commit log cùng tệp này.

```text scope=nightly/nightly-20261210-211227-b7e6d0f9/summary.log
# nightly run=nightly-20261210-211227-b7e6d0f9 head=b7e6d0f9 dirty=0
# flags=--soak (profile=mặc định (4 bước KT-348, trước KT-347b); N=1000/1000/600/600; runs=3)
# started=2026-12-10T21:12:27Z ended=2026-12-10T21:15:24Z
# step=soak rc=0 wall_ms=163000 label=Soak riscv64 ảnh sản phẩm (N=1000 × 3 luồng) log=step-1-soak.log
# step=soak rc=3 wall_ms=14000 label=Soak aarch64 ảnh sản phẩm (N=1000 × 3 luồng) log=step-2-soak.log
# build: algo=kt134-v6 inputs=8e8542e83795ec09 dirty=0
# result=FAIL
```
