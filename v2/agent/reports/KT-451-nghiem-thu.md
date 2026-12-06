# `KT-451` — hook IOMMU chạy ngoài BKL theo năm pha

**Trạng thái**: DONE (ứng viên `663edc63`); đóng nợ `F4` PA (a) `D2-275`.

## Đã làm

- Toàn bộ hook `IommuOps` (bốn syscall `IOSpace.*`/`Frame.*Io` và sáu móc revoke) chuyển sang đúng năm
  pha: **prepare** (giữ khoá ngắn, chỉ đọc và lập kế hoạch) → **unlock** → **hook** (gọi driver khi
  **không** giữ khoá) → **lock** (kiểm lại kế hoạch) → **commit**; lỗi hoặc đối tượng đã đổi thì rollback.
- Trong pha hook phải chuyển `satp` về gốc kernel vì gốc user cắt cửa sổ MMIO của PCI.
- Sáu móc revoke dùng sink hoãn: trong khoá chỉ ghi nhận, sau khi rơi guard mới chạy thật; lỗi hoặc tràn
  thì dừng fail-closed.
- Gỡ `compile_error!` cho tổ hợp `user + iommu`; `vifast-core` **không** đổi dòng nào.

## Bằng chứng

```text scope=kt451-2026-12-06/boot.log
# iommu u done: taps=4 fails=0 ok=1 canary_intact=1 domain=0 bdf=0x10
```

```text scope=kt451-2026-12-06/boot.log
# iommu u dma: ring=1 init=1 fill=ok faults=4 reason=UNMAPPED abi=11 canary_intact=1 frame_pa=0x81800000 iova=0x10001000
```

```text scope=kt451-2026-12-06/runner.log
ok 1 - iommu-user.sh: U-mode that goi IOSpace.Attach + Frame.MapIo + IOSpace.Flush + Frame.UnmapIo (Ok 0) + ca am DMA (canary_intact=1) + doi chung duong
```

## Cổng

`ktest-iommu` bốn trên bốn TAP không hồi quy (kèm bảy bằng chứng); `product-riscv64.sh` bảy mươi lăm
trên bảy mươi lăm; `v2 check` PASS; `data+bss` của ảnh mới vẫn **dưới trần** (số đo trong `scope=` ở trên); bước
`.corespace gate` xác nhận `StaticStore` giữ nguyên.

## Ghi chú cho Lead

- Hai giới hạn đã ghi trong doc tệp: cửa sổ vài chục lệnh giữa unlock và drain (đóng hẳn cần API
  `Machine::revoke` nhận `arch`), và façade `record_return` là `pub(crate)` nên bốn lời gọi IO không ghi
  façade (vòng trace và `# sys:` thì có).
- Phát hiện khi thi công: `Untyped.Retype` từ U-mode **chỉ** cho `Frame/PageTable/VSpace`, nên rig kernel
  tạo `IOSpace` rồi cấp cap; bốn syscall nghiệm thu vẫn do **chính U-mode** gọi.
- Runner `v2/test/boot/iommu-user.sh` **chưa** nối vào `v2/bin` (vùng cấm) — đề nghị thêm vào bước cổng
  Mức C ở vòng sau.
