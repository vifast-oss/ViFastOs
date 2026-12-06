# `KT-450` — tách khoá `PerHartLock` khỏi BKL cho đường cục bộ

**Trạng thái**: DONE (ứng viên `f85aea32`); bộ nặng Mức D gộp một lần cùng `KT-448` ở cao điểm.

## Đã làm

- Định nghĩa **ranh giới** rõ: đường cục bộ theo hart (publish, rút hộp thư `Tier2`, vòng trace, đọc
  trạng thái cục bộ) dùng khoá riêng `[IrqMcsLock<PerHartLocal>; MAX_HARTS]`; đường toàn cục vẫn BKL.
- **Luật thứ tự** `GlobalLock → PerHartLock[h]` chỉ có **một** cạnh trong một tệp; per-hart là **khoá
  lá**; mỗi hart giữ tối đa một khoá per-hart ⇒ đồ thị khoá là DAG (lập luận ghi ở đầu tệp).
- **Cưỡng chế**: nếu đang giữ khoá per-hart mà vào BKL thì đếm `order` và panic có chẩn đoán; có phép
  đối chứng `octl` chứng minh bộ phát hiện trả đúng cả hai chiều.
- `bench-bkl.sh` thêm `--mode both|bkl|perhart`; **giữ nguyên từng byte** dòng `kind=bkl` và ngưỡng cũ.

## Bằng chứng

```text scope=kt450-2026-12-06/bench-bkl.log
# bench-bkl: PASS — nhãn=both
```

```text scope=kt450-2026-12-06/product-boot.log
# core: product addr=0x8021d000 bytes=181424 pin=196608 image_cap=262144 untyped=65536 retype=1 configure=1 suspend=1 resume=1 state_ready=1 objects=5 caps=4 caps_expected=4 used=0 check_caps=1 check_bytes=1 check_all_bytes=1 check_sched=1 footprint_ok=1
```

## Kết quả A/B (bốn hart, tám nghìn vòng mỗi hart)

```text scope=kt450-2026-12-06/bench-bkl.log
# bench-bkl: perhart OK — harts=4 ops=8000 acquired=8008 contended=0 ratio_ppm=0 drain=1597 ctl=1 octl=1 order=0
```

BKL giữ mức gần một triệu phần triệu như cũ; per-hart xuống **không** phần triệu, `overlap` và `in_cs`
đều không, `done=mask`. Vòng việc là thật: `pub`, `trace`, `read` đủ tám nghìn, `drain` từ một nghìn
năm trăm chín mươi bảy tới hai nghìn lẻ hai thông điệp liên hart, không có lệch khi đọc lại.

## Ghi chú cho Lead

Điểm cần Lead biết:

- Ranh giới và khoá **đã dùng thật** bởi pha bench và đường hoà giải `Global → PerHart`; **chưa** nối vào
  đường IPI nóng của sản phẩm (hộp thư `Tier2` trước task này chưa nơi nào dùng) — đó là bước `S3` kế
  tiếp, không thuộc câu chữ phạm vi task.
- Ảnh sản phẩm **đổi byte có chủ đích** (thêm bảng khoá và bộ phát hiện vào `.data`/`.text`); trần
  `data+bss` còn rất xa; `corespace` **không đổi** và `Machine` **không tăng một byte**.
- `v2 check` lúc đo **đỏ** vì báo cáo của đợt trước vi phạm luật số — đã sửa và `verify-numbers` xanh;
  không liên quan mã của task này.
