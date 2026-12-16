<!-- SINH TỰ ĐỘNG bởi `./bin/vifast nightly` — KHÔNG SỬA TAY (QD Q12). -->
<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->

# Trạng thái nightly — ViFastOs v2

- kết quả: FAIL
- nguồn số đo: khối `scope=` bên dưới, trích nguyên văn từ log tóm tắt của chính lần chạy
  (`agent/JOURNAL/nightly/<run-id>/summary.log`); commit log cùng tệp này.

```text scope=nightly/nightly-20261216-024138-c077c0d2/summary.log
# nightly run=nightly-20261216-024138-c077c0d2 head=c077c0d2 dirty=0
# flags=--soak (profile=mặc định (4 bước KT-348, trước KT-347b); N=1000/1000/600/600; runs=3)
# started=2026-12-16T02:41:38Z ended=2026-12-16T03:07:22Z
# step=soak rc=0 wall_ms=168000 label=Soak riscv64 ảnh sản phẩm (N=1000 × 3 luồng) log=step-1-soak.log
# step=soak rc=0 wall_ms=363000 label=Soak aarch64 ảnh sản phẩm (N=1000 × 3 luồng) log=step-2-soak.log
# step=soak rc=0 wall_ms=495000 label=Soak x86_64 ảnh sản phẩm (N=600 × 3 luồng) log=step-3-soak.log
# step=soak rc=0 wall_ms=496000 label=Soak x86_64 -cpu max ảnh sản phẩm (N=600 × 3 luồng) log=step-4-soak.log
# step=product rc=0 wall_ms=8000 label=Ảnh sản phẩm aarch64 (boot thật + ca âm) log=step-5-product.log
# step=product rc=0 wall_ms=6000 label=Ảnh sản phẩm x86_64 (boot thật + ca âm) log=step-6-product.log
# step=product rc=1 wall_ms=7000 label=pmemsave-ring (ring đã pmemsave, ca âm) log=step-7-product.log
# build: algo=kt134-v6 inputs=54c3b66f88113bda dirty=0
# result=FAIL
```
