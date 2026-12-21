<!-- SINH TỰ ĐỘNG bởi `./bin/vifast nightly` — KHÔNG SỬA TAY (QD Q12). -->
<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->

# Trạng thái nightly — ViFastOs v2

- kết quả: PASS
- nguồn số đo: khối `scope=` bên dưới, trích nguyên văn từ log tóm tắt của chính lần chạy
  (`agent/JOURNAL/nightly/<run-id>/summary.log`); commit log cùng tệp này.

```text scope=nightly/nightly-20261221-084555-44e5f76c6/summary.log
# nightly run=nightly-20261221-084555-44e5f76c6 head=44e5f76c6 dirty=0
# flags=--soak (profile=mặc định (4 bước KT-348, trước KT-347b); N=1000/1000/600/600; runs=3)
# started=2026-12-21T08:45:55Z ended=2026-12-21T09:12:00Z
# step=soak rc=0 wall_ms=164000 label=Soak riscv64 ảnh sản phẩm (N=1000 × 3 luồng) log=step-1-soak.log
# step=soak rc=0 wall_ms=372000 label=Soak aarch64 ảnh sản phẩm (N=1000 × 3 luồng) log=step-2-soak.log
# step=soak rc=0 wall_ms=501000 label=Soak x86_64 ảnh sản phẩm (N=600 × 3 luồng) log=step-3-soak.log
# step=soak rc=0 wall_ms=503000 label=Soak x86_64 -cpu max ảnh sản phẩm (N=600 × 3 luồng) log=step-4-soak.log
# step=product rc=0 wall_ms=9000 label=Ảnh sản phẩm aarch64 (boot thật + ca âm) log=step-5-product.log
# step=product rc=0 wall_ms=6000 label=Ảnh sản phẩm x86_64 (boot thật + ca âm) log=step-6-product.log
# step=product rc=0 wall_ms=10000 label=pmemsave-ring (ring đã pmemsave, ca âm) log=step-7-product.log
# build: algo=kt134-v6 inputs=6031af112109cc4a dirty=0
# result=PASS
```
