<!-- SINH TỰ ĐỘNG bởi `./v2/bin/v2 nightly` — KHÔNG SỬA TAY (QD Q12). -->
<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->

# Trạng thái nightly — ViFastOs v2

- kết quả: FAIL
- nguồn số đo: khối `scope=` bên dưới, trích nguyên văn từ log tóm tắt của chính lần chạy
  (`v2/agent/JOURNAL/nightly/<run-id>/summary.log`); commit log cùng tệp này.

```text scope=nightly/nightly-20261207-151334-0f2812c9/summary.log
# nightly run=nightly-20261207-151334-0f2812c9 head=0f2812c9 dirty=0
# flags=--all (L1-full + Miri + đột biến + soak; N=1000/1000/600/600; runs=3; profile=mặc định (4 bước KT-348, trước KT-347b))
# started=2026-12-07T15:13:34Z ended=2026-12-07T16:57:47Z
# step=l1 rc=0 wall_ms=1415000 label=L1-full (hợp đồng K6: 100.000 seed × smp 1,2,4,8 = 400.000) log=step-1-l1.log
# step=miri rc=0 wall_ms=1802000 label=Miri (tập chọn KT-17/KT-23..KT-43, D2-47(a)) log=step-2-miri.log
# step=mutation rc=1 wall_ms=3036000 label=Đột biến (`v2 mutants --all`: 24 mục = selfbreak + 23 đột biến / 43 khai báo đã thay thế, §9.9) log=step-3-mutation.log
# result=FAIL
```
