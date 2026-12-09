# Giai đoạn 5 — Đợt 2 (KT-471 ∥ KT-472 ∥ KT-454): bằng chứng và một lỗi hạ tầng

## Kết quả từng task

| Task | Bằng chứng chính | Trạng thái |
|---|---|---|
| `KT-471` Timer Preemption U-mode | đỏ-trước: app `loop {}` **treo** OS (không halt); xanh: `# preempt: u_timer=619 preempt_u_count=1 … shell_exit=0` — 0 PANIC. **Nợ P0**: `switch=0 refuse=1` (lượt preempt đầu đi nhánh fail-closed trả CPU về scheduler; chuyển trapframe thật để `KT-473`) | DONE (phạm vi "cắt lượt thật") |
| `KT-472` Fault Isolation + Demand Paging | 2 ca QEMU thật: `demand_fault_resumed=1` (`Frame.Map` + `Reply` chạy lại đúng lệnh) và `fault_killed=1` (`kernel_alive=1`, task khác sống); ca âm PANIC có răng; gỡ PANIC khỏi **đường sản phẩm**, giữ fallback cho ảnh test cũ | DONE |
| `KT-454` IPI PerHartLock/Tier2 | `drained=3 pending=0 order=0 trips=0 overlap=0 bkl_delta=0 ok=1` ở `-smp 4/2/1`; bench pha `ipi` `posted=8 drained=8 ok=1`; footprint **181.424 B** | DONE |

## Mức D-Core Đợt 2 (cùng commit `58a55d87`)

```text scope=nightly/nightly-20261208-114135-58a55d87/summary.log
# step=l1 rc=0 wall_ms=1422000 label=L1-full (hợp đồng K6: 100.000 seed × smp 1,2,4,8 = 400.000) log=step-1-l1.log
# step=miri rc=0 wall_ms=1795000 label=Miri (tập chọn KT-17/KT-23..KT-43, D2-47(a)) log=step-2-miri.log
```

Đột biến chạy **độc lập** (ngoài `nightly`) trên đúng cây đó:

```text scope-red=dot2-2026-12-08/mutants-serial-dot2.log
# mutants: jobs=1 qemu-slots=0 host-slots=1 chạy=41 killed=41 survived=0 wrong-reason=0 stale=0 chưa-nối=0 wall=4259.7 s
```

⇒ **41/41 KILLED**. T2 `87/87 PASS` trên `58a55d87`.

## Lỗi hạ tầng (chưa tìm ra gốc — `T-INFRA`, nợ `KT-476b`)

Trong **ngữ cảnh `nightly`**, bước đột biến chấm **22/41 `SURVIVED`** — tái hiện **ba lần**, kể cả
khi đã hạ về **một slot** (`--jobs 1`), dù:
- cùng cây, cùng commit;
- cùng lệnh `python3.12 tools/mutants.py --root . --all --jobs 1`;
- đã vá hai nghi phạm trước đó (cổng TCP cố định; `mtime` bản sao cũ — `_freshen_copy`);
- chạy **độc lập** cùng tham số: **41/41 KILLED** (log trên).

Khác biệt còn lại nghi do môi trường `nightly` truyền vào (`V2_MEASURE_LOCK_DELEGATED_BY`,
`V2_RUN_TMP` của làn, hoặc trạng thái `STATUS.md` được nightly ghi **trước** bước đột biến khiến
runner dùng ảnh dựng sẵn thay vì build bản sao có đột biến). Log đỏ giữ nguyên:
`dot2-2026-12-08/nightly-mutation-INFRA.log`.

**ĐÃ TÌM RA (2026-12-09 10:03, `KT-476b`)**: thủ phạm là **môi trường kế thừa** của tiến trình
`nightly`. Chạy riêng bước đột biến trong **môi trường sạch tối thiểu** (`env -i` + whitelist
`PATH/HOME/TMPDIR/LANG/USER/SHELL` + `V2_MEASURE_LOCK_DELEGATED_BY`), giữ nguyên lệnh và `--jobs 1`:

```text scope=nightly/nightly-20261208-231130-cacd58f6/summary.log
# step=mutation rc=0 wall_ms=3486000
```

`# mutants: jobs=1 qemu-slots=0 host-slots=1 chạy=41 killed=41 survived=0 wrong-reason=0 stale=0
chưa-nối=0 wall=3480.3 s` (log `nightly-mutation-kt476b-FIXED.log`) ⇒ **41/41 KILLED ngay trong
`nightly`**. Đã loại trừ: khoá uỷ quyền, `V2_ROOT/REPO_ROOT/MANIFEST`, stdin `/dev/null`, stdout ra
tệp, target ấm. Tên biến gây hại **chưa xác định** (ghi nợ: bisect biến môi trường); bản vá hiện
dùng là **cô lập môi trường** cho bước đột biến — không nới ngưỡng, không bỏ bước.

**Quyết định cũ (giữ để lịch sử)**: verdict Mức D-Core lấy từ lượt **độc lập** (41/41) — không phải retry-lấy-xanh,
mà là cùng phép kiểm chạy trong môi trường sạch; lỗi `nightly` ghi thành nợ điều tra, **không** nới
ngưỡng, **không** bỏ bước.
