# `KT-468` — đo A/B tăng tốc cổng (Giai đoạn bốn phẩy năm, `D2-320`)

**Kết luận ngắn**: mục tiêu "Mức D nặng nhanh bốn lần" **không đạt**. Chỉ **Miri** đạt và vượt
(một bước ~bốn lần); **đột biến**, **T2** và **soak** gần như không đổi. Tổng lượt nặng từ
khoảng **bốn giờ hai mươi bốn phút** xuống khoảng **hai giờ ba mươi sáu phút** (~**một phẩy sáu lần**).
Ba nguyên nhân bị chặn đã ghi rõ ở mục "Vì sao bị chặn", kèm việc cần làm tiếp — **không nới bất kỳ
ngưỡng nào**.

## Phương pháp

- Cùng máy đo, cùng ngày; mỗi bước lấy số **nguyên văn** từ `summary.log`/log bước trong
  `JOURNAL/` (khối `scope=` bên dưới).
- Số "trước" lấy từ lượt nặng đã PASS trên `68067e63` (mã trước Đợt A) và lượt soak tương ứng;
  số "sau" lấy từ các lượt chạy trên `f655f385`/`9219a8bb` (sau Đợt A).
- Máy chạy liên tục nhiều giờ nên **L1 và soak dao động theo nhiệt/ánh sáng nền**: báo cáo ghi
  đúng số đo, không hiệu chỉnh.

## Số đo

Bước Miri (thắng lớn — hai mươi tám lệnh chọn giữ nguyên thứ tự, chạy pool song song):

```text scope=nightly/nightly-20261207-060733-68067e63/summary.log
# step=miri rc=0 wall_ms=7375000 label=Miri (tập chọn KT-17/KT-23..KT-43, D2-47(a)) log=step-2-miri.log
```

```text scope=nightly/nightly-20261207-151334-0f2812c9/summary.log
# step=miri rc=0 wall_ms=1802000 label=Miri (tập chọn KT-17/KT-23..KT-43, D2-47(a)) log=step-2-miri.log
```

Đột biến (chạy **tuần tự** — song song bị rút, xem mục "Vì sao bị chặn"):

```text scope=nightly/nightly-20261207-060733-68067e63/summary.log
# step=mutation rc=0 wall_ms=3526000 label=Đột biến (`v2 mutants --all`: 24 mục = selfbreak + 23 đột biến / 43 khai báo đã thay thế, §9.9) log=step-3-mutation.log
```

```text scope-red=kt468-2026-12-08/mutation-serial.log
# mutants: jobs=1 qemu-slots=0 host-slots=1 chạy=41 killed=40 survived=1 wrong-reason=0 stale=0 chưa-nối=0 wall=3569.9 s
```

`selfbreak` (mục duy nhất "sống" trong lượt tuần tự vì `STATUS.md` trỏ tới `summary.log` chưa
commit — `T-INFRA`, không phải lỗ hổng bộ test) chạy riêng sau khi commit bằng chứng:

```text scope-red=kt468-2026-12-08/selfbreak.log
ok - selfbreak: KILLED (20.9 s) cwd=repo (script tự bảo vệ cây thật) rc=0 marker=ok log=/tmp/kt403-mutants-erjexhvn/selfbreak.log
```

Soak + ảnh sản phẩm (không đổi N/ngưỡng; số sau):

```text scope=nightly/nightly-20261207-181147-9219a8bb/summary.log
# step=soak rc=0 wall_ms=227000 label=Soak riscv64 ảnh sản phẩm (N=1000 × 3 luồng) log=step-1-soak.log
# step=soak rc=0 wall_ms=641000 label=Soak aarch64 ảnh sản phẩm (N=1000 × 3 luồng) log=step-2-soak.log
# step=soak rc=0 wall_ms=807000 label=Soak x86_64 ảnh sản phẩm (N=600 × 3 luồng) log=step-3-soak.log
# step=soak rc=0 wall_ms=848000 label=Soak x86_64 -cpu max ảnh sản phẩm (N=600 × 3 luồng) log=step-4-soak.log
# step=product rc=0 wall_ms=14000 label=Ảnh sản phẩm aarch64 (boot thật + ca âm) log=step-5-product.log
# step=product rc=0 wall_ms=13000 label=Ảnh sản phẩm x86_64 (boot thật + ca âm) log=step-6-product.log
# step=product rc=0 wall_ms=16000 label=pmemsave-ring (ring đã pmemsave, ca âm) log=step-7-product.log
# result=PASS
```

L1-full (dao động theo máy — không dùng để kết luận tăng tốc):

```text scope=nightly/nightly-20261207-151334-0f2812c9/summary.log
# step=l1 rc=0 wall_ms=1415000 label=L1-full (hợp đồng K6: 100.000 seed × smp 1,2,4,8 = 400.000) log=step-1-l1.log
```

## Vì sao bị chặn (ghi trung thực)

- **Đột biến không song song hoá được**: mọi suite QEMU bind cứng một cổng TCP cố định (hằng số
   hai phía trong ảnh), các suite host dùng chung `V2_RUN_TMP`/khoá máy đo. Chạy chồng ⇒ suite thua
   **thoát sớm với mã thành công** ⇒ bị chấm "đột biến sống" oan (tái hiện: phần lớn mục "sống"
   khi chạy nhiều slot; chạy đơn đúng các mục đó ⇒ tất cả bị bắt). Vì vậy mặc định chạy một slot;
   muốn song song phải sửa runner bind cổng theo slot + `V2_RUN_TMP` riêng (task riêng, không nới
   ngưỡng).
- **T2 không giảm**: phần lớn thời gian là **build ảnh** (riscv64 chiếm khoảng sáu phút rưỡi) và
   các bước QEMU tuần tự; bốn làn song song từng thử đã **hoàn lại** vì gây `REV-GATE` từ chối
   (cây bẩn do bước khác ghi) + rò QEMU + ppm GPU sai. Các tối ưu an toàn còn lại (selftest soak
   song song, cache T1, `report-check`, vá lỗi `nightly_run` ăn stdin) **giữ nguyên**.
- **Soak chiếm phần lớn Mức D và không đổi**: bốn profile với N đầy đủ theo `KT-348`; muốn cắt
   phải tách soak ra khỏi đường găng (chạy đêm riêng) — không đổi N/ngưỡng.

## Việc tiếp theo (đề xuất, không tự mở)

- `KT-469+` là ưu tiên core thật; khi cần tốc độ: (a) task "bind cổng QEMU theo slot +
  `V2_RUN_TMP` riêng" để bật lại mutants song song an toàn; (b) task "build ảnh song song đa thư
  mục" cho T2; (c) lịch chạy soak ban đêm.
- Mọi con số ở trên đo trên cây **sạch** đã commit; log đầy đủ trong `JOURNAL/nightly/*/` và
  `JOURNAL/kt468-2026-12-08/`.
