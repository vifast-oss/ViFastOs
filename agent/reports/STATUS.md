<!-- SINH TỰ ĐỘNG bởi `./bin/vifast nightly` — KHÔNG SỬA TAY (QD Q12). -->
<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->

# Trạng thái nightly — ViFastOs v2

- kết quả: PASS
- nguồn số đo: khối `scope=` bên dưới, trích nguyên văn từ log tóm tắt của chính lần chạy
  (`agent/JOURNAL/nightly/<run-id>/summary.log`); commit log cùng tệp này.

```text scope=nightly/nightly-20261221-234103-983fb4336/summary.log
# nightly run=nightly-20261221-234103-983fb4336 head=983fb4336 dirty=0
# flags=--soak (profile=mặc định (4 bước KT-348, trước KT-347b); N=1000/1000/600/600; runs=3)
# started=2026-12-21T23:41:03Z ended=2026-12-22T00:09:29Z
# step=soak rc=0 wall_ms=172000 label=Soak riscv64 ảnh sản phẩm (N=1000 × 3 luồng) log=step-1-soak.log
# step=soak rc=0 wall_ms=414000 label=Soak aarch64 ảnh sản phẩm (N=1000 × 3 luồng) log=step-2-soak.log
# step=soak rc=0 wall_ms=566000 label=Soak x86_64 ảnh sản phẩm (N=600 × 3 luồng) log=step-3-soak.log
# step=soak rc=0 wall_ms=528000 label=Soak x86_64 -cpu max ảnh sản phẩm (N=600 × 3 luồng) log=step-4-soak.log
# step=product rc=0 wall_ms=9000 label=Ảnh sản phẩm aarch64 (boot thật + ca âm) log=step-5-product.log
# step=product rc=0 wall_ms=7000 label=Ảnh sản phẩm x86_64 (boot thật + ca âm) log=step-6-product.log
# step=product rc=0 wall_ms=10000 label=pmemsave-ring (ring đã pmemsave, ca âm) log=step-7-product.log
# build: algo=kt134-v6 inputs=d83f3bda84fed44d dirty=0
# result=PASS
```
