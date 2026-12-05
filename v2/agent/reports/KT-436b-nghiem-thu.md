# `KT-436b` — `netsrv` đăng ký `namesrv` thật

**Trạng thái**: DONE (ứng viên `08419e8b`).

## Đã làm

- `proc_namesrv::rig()` + `early()` tách khỏi `load()`: tạo `NS_EP`/`Reply` **trước** `proc_netsrv::build`
  và nạp ELF sớm; `proc_netsrv::build` copy `NS_EP` sang ô hai mươi tám của cnode netsrv.
- `netsrv` đặt receive window **trước** `register` (lỗi thật: trước đó `Call` bị `InvalidArgument`
  và không bao giờ tới namesrv); thêm `unregister` trước `Exit`.
- Đo: namesrv nạp sớm chiếm hai mươi hai ô mappings (trước đây nạp trễ sau `exec`); giảm `procsrv`
  stack ba trang còn một trang (thử `fs_qemu` hai trang **đo được tràn stack** nên giữ ba).

## Bằng chứng

```text scope=kt436b-2026-12-05/boot.log
# ns: register name=net ep=48 ok=1 cap=ok
```

```text scope=kt436b-2026-12-05/boot.log
# ns: unregister name=net ok=1
```

## Ghi chú

`nvme.sh --fs` ba mươi mốt trên ba mươi mốt; `vishell.sh` ba mươi tám dòng ok; `product` bảy mươi
lăm trên bảy mươi lăm. Ảnh không NIC thiếu arena FS là lỗi có sẵn — `KT-439`.
