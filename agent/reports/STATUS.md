<!-- SINH TỰ ĐỘNG bởi `./bin/vifast nightly` — KHÔNG SỬA TAY (QD Q12). -->
<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->

# Trạng thái nightly — ViFastOs v2

- kết quả: PASS
- nguồn số đo: khối `scope=` bên dưới, trích nguyên văn từ log tóm tắt của chính lần chạy
  (`agent/JOURNAL/nightly/<run-id>/summary.log`); commit log cùng tệp này.

```text scope=nightly/nightly-20261210-001254-295bdc8b/summary.log
# nightly run=nightly-20261210-001254-295bdc8b head=295bdc8b dirty=0
# flags=--all (L1-full + Miri + đột biến + soak; N=1000/1000/600/600; runs=3; profile=mặc định (4 bước KT-348, trước KT-347b))
# started=2026-12-10T00:12:54Z ended=2026-12-10T02:38:29Z
# step=l1 rc=0 wall_ms=1338000 label=L1-full (hợp đồng K6: 100.000 seed × smp 1,2,4,8 = 400.000) log=step-1-l1.log
# step=miri rc=0 wall_ms=1792000 label=Miri (tập chọn KT-17/KT-23..KT-43, D2-47(a)) log=step-2-miri.log
# step=mutation rc=0 wall_ms=3429000 label=Đột biến (`v2 mutants --all --jobs 1`: 41 mục = selfbreak + 40 đột biến / 60 khai báo đã thay thế, §9.9) log=step-3-mutation.log
# step=soak rc=0 wall_ms=160000 label=Soak riscv64 ảnh sản phẩm (N=1000 × 3 luồng) log=step-4-soak.log
# step=soak rc=0 wall_ms=491000 label=Soak aarch64 ảnh sản phẩm (N=1000 × 3 luồng) log=step-5-soak.log
# step=soak rc=0 wall_ms=772000 label=Soak x86_64 ảnh sản phẩm (N=600 × 3 luồng) log=step-6-soak.log
# step=soak rc=0 wall_ms=712000 label=Soak x86_64 -cpu max ảnh sản phẩm (N=600 × 3 luồng) log=step-7-soak.log
# step=product rc=0 wall_ms=14000 label=Ảnh sản phẩm aarch64 (boot thật + ca âm) log=step-8-product.log
# step=product rc=0 wall_ms=9000 label=Ảnh sản phẩm x86_64 (boot thật + ca âm) log=step-9-product.log
# step=product rc=0 wall_ms=18000 label=pmemsave-ring (ring đã pmemsave, ca âm) log=step-10-product.log
# result=PASS
```
