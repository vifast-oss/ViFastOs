# `KT-448` — lập lịch tham số hoá theo `KernelStore` + kiểm biên fail-closed

**Trạng thái**: DONE (ứng viên `4a0476b9`); **bộ nặng Mức D gộp một lần** cùng `KT-450` ở cao điểm.

## Đã làm

- `HartSched<const NEXT_LEN>` và `PerHartState<NEXT_LEN>` lấy kích thước qua `KernelStore`: mô hình
  Mission giữ `257`, mô hình General dùng `1025`; phần dùng chung tách `PerHartShared` để các điểm
  truy cập cũ giữ nguyên văn.
- **Fail-closed** cho mọi trường `u8`: `Meta.untyped`, `VmObjMeta.owner`, `Mapping.vspace` — khi chỉ số
  vượt byte thì trả `NotEnoughMemory` (nguyên tử, không cấp phát dở), **không** cắt bit.
- Xả R1: `vm/single_revoke.rs` từ một nghìn bốn trăm chín mươi sáu xuống **một nghìn không trăm bảy
  mươi lăm**, tách ba tệp phụ; đối chiếu từng thân hàm với bản cũ, chỉ hai sửa có chủ đích.

## Bằng chứng

```text scope=kt448-2026-12-06/core-tests.log
test store::kt448_tests::kt448_hartsched_1025_lap_lich_objid_lon ... ok
```

## Số đo

`Machine<StaticStore>` **giữ nguyên 181.424 B** (`PARTS=32`, `scalars=311`, `padding=1`);
`Machine<UntypedStore>` **635.088 B** ≤ trần 655.360 B (thêm mười hai nghìn hai trăm tám mươi tám byte
cho bảng `next` một nghìn hai mươi lăm ô). `vifast-core` hai trăm bảy mươi ca, `vifast-sim` bốn trăm
chín mươi sáu ca, dấu chân sáu trên sáu.
