<!-- SINH TỰ ĐỘNG bởi `./bin/vifast nightly` — KHÔNG SỬA TAY (QD Q12). -->
<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->

# Trạng thái nightly — ViFastOs v2

- kết quả: PASS
- nguồn số đo: khối `scope=` bên dưới, trích nguyên văn từ log tóm tắt của chính lần chạy
  (`agent/JOURNAL/nightly/<run-id>/summary.log`); commit log cùng tệp này.

```text scope=nightly/nightly-20261221-072630-f8f2c9792/summary.log
# nightly run=nightly-20261221-072630-f8f2c9792 head=f8f2c9792 dirty=0
# flags=--core (Mức D-Core: L1-full + Miri + đột biến --jobs 1; KHÔNG soak/ảnh sản phẩm — D2-322)
# started=2026-12-21T07:26:30Z ended=2026-12-21T08:39:33Z
# step=l1 rc=0 wall_ms=591000 label=L1-full (hợp đồng K6: 100.000 seed × smp 1,2,4,8 = 400.000) log=step-1-l1.log
# step=miri rc=0 wall_ms=809000 label=Miri (tập chọn KT-17/KT-23..KT-43, D2-47(a)) log=step-2-miri.log
# step=mutation rc=0 wall_ms=2983000 label=Đột biến (`v2 mutants --all --jobs 1`: 41 mục = selfbreak + 40 đột biến / 60 khai báo đã thay thế, §9.9) log=step-3-mutation.log
# build: algo=kt134-v6 inputs=6031af112109cc4a dirty=0
# result=PASS
```
