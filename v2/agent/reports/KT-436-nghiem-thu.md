# `KT-436` — `namesrv` cho `net`/`gpu`/`input`/`rng` (phần user-space)

**Trạng thái**: DONE phần user-space (`D2-299`); phần kernel sang `KT-436b`, gpu/input/rng sang `KT-436c`.

## Đã làm

- `netsrv` gọi **một** `ns.register(name="net")` qua `Call` thật (tên dịch vụ chốt `net` theo `D2-279`).
- `gpu`/`input`/`rng`: ghi **lý do đo được** không đăng ký (không có `Endpoint`, rig thiếu `NS_EP`,
  ảnh không có `namesrv`) — không thêm mã chết.

## Bằng chứng

```text scope=kt436-2026-12-05/nvme-boot.log
# ns: register name=net ep=9 ok=0 err=InvalidCapability(1) cap=none
```

```text scope=kt436-2026-12-05/nvme-boot.log
# ns: register name=blk ep=48 ok=1 cap=ok
```

## Vì sao `cap=ok` bất khả thi hôm nay

Rig `netsrv` **không** cấp `NS_EP` (ô hai mươi tám) và `namesrv` nạp **sau** `exec` đầu tiên; `netsrv`
lại `Exit` trước `exec` ⇒ gọi `Call(28)` trả `InvalidCapability(1)`. Hai phép kiểm mới **neo đúng**
dòng này để `KT-436b` buộc phải đổi kỳ vọng khi cấp cap.
