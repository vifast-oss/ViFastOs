<!-- SINH TỰ ĐỘNG bởi `./bin/vifast nightly` — KHÔNG SỬA TAY (QD Q12). -->
<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->

# Trạng thái nightly — ViFastOs v2

- kết quả: PASS
- nguồn số đo: khối `scope=` bên dưới, trích nguyên văn từ log tóm tắt của chính lần chạy
  (`agent/JOURNAL/nightly/<run-id>/summary.log`); commit log cùng tệp này.

```text scope=nightly/nightly-20261211-070712-0c7d2e0c/summary.log
# nightly run=nightly-20261211-070712-0c7d2e0c head=0c7d2e0c dirty=0
# flags=--all (L1-full + Miri + đột biến + soak; N=1000/1000/600/600; runs=3; profile=mặc định (4 bước KT-348, trước KT-347b))
# started=2026-12-11T07:07:12Z ended=2026-12-11T09:33:11Z
# step=l1 rc=0 wall_ms=1414000 label=L1-full (hợp đồng K6: 100.000 seed × smp 1,2,4,8 = 400.000) log=step-1-l1.log
# step=miri rc=0 wall_ms=1790000 label=Miri (tập chọn KT-17/KT-23..KT-43, D2-47(a)) log=step-2-miri.log
# step=mutation rc=0 wall_ms=3342000 label=Đột biến (`v2 mutants --all --jobs 1`: 41 mục = selfbreak + 40 đột biến / 60 khai báo đã thay thế, §9.9) log=step-3-mutation.log
# step=soak rc=0 wall_ms=163000 label=Soak riscv64 ảnh sản phẩm (N=1000 × 3 luồng) log=step-4-soak.log
# step=soak rc=0 wall_ms=386000 label=Soak aarch64 ảnh sản phẩm (N=1000 × 3 luồng) log=step-5-soak.log
# step=soak rc=0 wall_ms=804000 label=Soak x86_64 ảnh sản phẩm (N=600 × 3 luồng) log=step-6-soak.log
# step=soak rc=0 wall_ms=814000 label=Soak x86_64 -cpu max ảnh sản phẩm (N=600 × 3 luồng) log=step-7-soak.log
# step=product rc=0 wall_ms=16000 label=Ảnh sản phẩm aarch64 (boot thật + ca âm) log=step-8-product.log
# step=product rc=0 wall_ms=13000 label=Ảnh sản phẩm x86_64 (boot thật + ca âm) log=step-9-product.log
# step=product rc=0 wall_ms=17000 label=pmemsave-ring (ring đã pmemsave, ca âm) log=step-10-product.log
# build: algo=kt134-v6 inputs=b749dd93095618b1 dirty=0
# result=PASS
```
