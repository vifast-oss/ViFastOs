<!-- SINH TỰ ĐỘNG bởi `./bin/vifast nightly` — KHÔNG SỬA TAY (QD Q12). -->
<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->

# Trạng thái nightly — ViFastOs v2

- kết quả: PASS
- nguồn số đo: khối `scope=` bên dưới, trích nguyên văn từ log tóm tắt của chính lần chạy
  (`agent/JOURNAL/nightly/<run-id>/summary.log`); commit log cùng tệp này.

```text scope=nightly/nightly-20261212-072129-3dbc951d/summary.log
# nightly run=nightly-20261212-072129-3dbc951d head=3dbc951d dirty=0
# flags=--core (Mức D-Core: L1-full + Miri + đột biến --jobs 1; KHÔNG soak/ảnh sản phẩm — D2-322)
# started=2026-12-12T07:21:29Z ended=2026-12-12T09:08:09Z
# step=l1 rc=0 wall_ms=1412000 label=L1-full (hợp đồng K6: 100.000 seed × smp 1,2,4,8 = 400.000) log=step-1-l1.log
# step=miri rc=0 wall_ms=1792000 label=Miri (tập chọn KT-17/KT-23..KT-43, D2-47(a)) log=step-2-miri.log
# step=mutation rc=0 wall_ms=3196000 label=Đột biến (`v2 mutants --all --jobs 1`: 41 mục = selfbreak + 40 đột biến / 60 khai báo đã thay thế, §9.9) log=step-3-mutation.log
# build: algo=kt134-v6 inputs=7444f70e1a7e957a dirty=0
# result=PASS
```
