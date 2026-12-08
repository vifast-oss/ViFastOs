# `KT-468` — đo A/B tăng tốc cổng (Giai đoạn bốn phẩy năm, `D2-320`)

**Kết luận ngắn**: Mức D đầy đủ trên bố cục phẳng (`VBREV_ALGO` `kt134-v6`) **PASS toàn bộ**
(L1-full, Miri, đột biến, soak bốn profile + ba ảnh sản phẩm). So với mốc trước `KT-462..KT-467`,
chỉ **Miri** nhanh hơn rõ rệt (khoảng bốn lần); **đột biến**, **L1**, **soak** gần như không đổi.
Tổng lượt nặng khoảng **bốn giờ hai mươi bốn phút** xuống khoảng **hai giờ ba mươi lăm phút**
(~**một phẩy bảy lần**). Ba nguyên nhân bị chặn ghi ở mục "Vì sao bị chặn" — **không nới ngưỡng nào**.

## Phương pháp

- Cùng máy đo; số lấy **nguyên văn** từ `summary.log` và log bước trong `JOURNAL/`.
- Mốc "trước": lượt nặng đã PASS trên `68067e63` (mã trước Đợt A) + soak `371992eb`.
- Mốc "sau": Mức D trên bố cục phẳng — L1 + Miri trên `a17d31ba`; đột biến trên `89479f97` sau khi
  vá dấu bố cục slot; soak trên `2967c6e3`. Cả bốn bước cùng `VBREV_ALGO` `kt134-v6`.
- Máy chạy liên tục nhiều giờ nên **L1/soak dao động theo nhiệt**: ghi đúng số đo, không hiệu chỉnh.

## Số đo

Miri — thắng lớn (hai mươi tám lệnh chọn giữ nguyên thứ tự, pool song song):

```text scope=nightly/nightly-20261207-060733-68067e63/summary.log
# step=miri rc=0 wall_ms=7375000 label=Miri (tập chọn KT-17/KT-23..KT-43, D2-47(a)) log=step-2-miri.log
```

```text scope=nightly/nightly-20261208-004255-a17d31ba/summary.log
# step=miri rc=0 wall_ms=1769000 label=Miri (tập chọn KT-17/KT-23..KT-43, D2-47(a)) log=step-2-miri.log
```

Đột biến — chạy **tuần tự** (song song bị rút, xem "Vì sao bị chặn"), toàn bộ bốn mươi mốt mục bị bắt:

```text scope=nightly/nightly-20261207-060733-68067e63/summary.log
# step=mutation rc=0 wall_ms=3526000 label=Đột biến (`v2 mutants --all`: 24 mục = selfbreak + 23 đột biến / 43 khai báo đã thay thế, §9.9) log=step-3-mutation.log
```

```text scope-red=kt468-2026-12-08/mutation-all-cold.log
# mutants: jobs=1 qemu-slots=0 host-slots=1 chạy=41 killed=41 survived=0 wrong-reason=0 stale=0 chưa-nối=0 wall=3514.1 s
```

Soak + ảnh sản phẩm (không đổi N/ngưỡng):

```text scope=nightly/nightly-20261207-092246-371992eb/summary.log
# step=soak rc=0 wall_ms=159000 label=Soak riscv64 ảnh sản phẩm (N=1000 × 3 luồng) log=step-1-soak.log
# step=soak rc=0 wall_ms=641000 label=Soak aarch64 ảnh sản phẩm (N=1000 × 3 luồng) log=step-2-soak.log
# step=soak rc=0 wall_ms=897000 label=Soak x86_64 ảnh sản phẩm (N=600 × 3 luồng) log=step-3-soak.log
# step=soak rc=0 wall_ms=902000 label=Soak x86_64 -cpu max ảnh sản phẩm (N=600 × 3 luồng) log=step-4-soak.log
```

```text scope=nightly/nightly-20261208-034027-2967c6e3/summary.log
# step=soak rc=0 wall_ms=203000 label=Soak riscv64 ảnh sản phẩm (N=1000 × 3 luồng) log=step-1-soak.log
# step=soak rc=0 wall_ms=668000 label=Soak aarch64 ảnh sản phẩm (N=1000 × 3 luồng) log=step-2-soak.log
# step=soak rc=0 wall_ms=828000 label=Soak x86_64 ảnh sản phẩm (N=600 × 3 luồng) log=step-3-soak.log
# step=soak rc=0 wall_ms=832000 label=Soak x86_64 -cpu max ảnh sản phẩm (N=600 × 3 luồng) log=step-4-soak.log
# step=product rc=0 wall_ms=15000 label=Ảnh sản phẩm aarch64 (boot thật + ca âm) log=step-5-product.log
# step=product rc=0 wall_ms=13000 label=Ảnh sản phẩm x86_64 (boot thật + ca âm) log=step-6-product.log
# step=product rc=0 wall_ms=17000 label=pmemsave-ring (ring đã pmemsave, ca âm) log=step-7-product.log
# result=PASS
```

L1-full (dao động theo máy — không dùng để kết luận tăng tốc):

```text scope=nightly/nightly-20261208-004255-a17d31ba/summary.log
# step=l1 rc=0 wall_ms=1436000 label=L1-full (hợp đồng K6: 100.000 seed × smp 1,2,4,8 = 400.000) log=step-1-l1.log
```

## Vì sao bị chặn (ghi trung thực)

- **Đột biến không song song hoá được**: mọi suite QEMU bind cứng một cổng TCP cố định (hằng số
  hai phía trong ảnh), các suite host dùng chung `V2_RUN_TMP`/khoá máy đo; chạy chồng làm suite
  thua **thoát sớm với mã thành công** ⇒ chấm "đột biến sống" oan. Thêm nữa, sau `KT-467` thư mục
  `CARGO_TARGET_DIR` ấm còn hiện vật bố cục cũ (`v2/…`) khiến `cargo` không rebuild ⇒ cùng kiểu
  false-green. Đã vá: mặc định một slot + **dấu bố cục/commit cho mỗi slot** (lệch ⇒ xoá sạch);
  muốn song song thật phải cô lập `V2_RUN_TMP`/`CARGO_TARGET_DIR` theo slot (`KT-476`).
- **T2 không giảm**: phần lớn là build ảnh và các bước QEMU tuần tự; bốn làn song song từng thử đã
  hoàn lại vì `REV-GATE` từ chối (cây bẩn do bước khác ghi) + rò QEMU + ppm GPU sai.
- **Soak chiếm phần lớn Mức D và không đổi**: bốn profile với N đầy đủ theo `KT-348`; cắt phải tách
  soak khỏi đường găng (chạy đêm riêng) — không đổi N/ngưỡng.

## Việc tiếp theo

- `KT-476` (Agent 0 mở theo `D2-322`): cô lập `V2_RUN_TMP` + `CARGO_TARGET_DIR` theo slot, bật lại
  `mutants --jobs` an toàn, thêm `nightly --core`, vá bẫy `selfbreak`/`STATUS.md`.
- `KT-469`/`KT-470` (Giai đoạn năm) chạy song song Đợt một; Mức D-Core (`nightly --core` + T2) cho
  batch lõi, Mức D đầy đủ chỉ ở ba mốc chốt (`KT-468`, `KT-475`, `KT-460`).
- Mọi số ở trên đo trên cây sạch đã commit; log đầy đủ trong `JOURNAL/nightly/*/` và
  `JOURNAL/kt468-2026-12-08/`.
