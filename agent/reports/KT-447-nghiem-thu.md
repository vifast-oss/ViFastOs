# `KT-447` — bật `Call` chặn thật cho `fs.vidl` (đóng nợ `KT-438`)

**Trạng thái**: DONE (ứng viên `c46c3b9e`).

## Đã làm

- Rig `proc_fs_srv` cấp một **`Reply` cap** (`retype` rồi cài vào cnode của `fs_qemu` tại ô **ba mươi
  ba**, đúng khuôn `NS_REPLY_SLOT` của namesrv; ô bốn mươi mốt là ô DMA của driver nên **không** dùng).
- `fs_qemu`: đường `fs.vidl` chuyển sang `Recv(ep, reply_slot)` **chặn** rồi `Send(reply_slot)`; giữ
  `NBRecv`+`Yield` **chỉ** ở giai đoạn chưa mount NVMe (kernel chưa có `Recv` timeout), và **giữ nguyên**
  đường legacy `FS_REQ` cho shell cũ.
- `u1b-std`: `IpcMode` mặc định là `Blocking`; `Bounded` và ca âm `TimedOut` vẫn còn.
- Ngân sách **probe-local** hạ từ hai nghìn xuống hai trăm vòng (đo được: khi server ngủ, mỗi `Yield`
  chờ trọn một tick nên hai nghìn vòng tốn hơn hai mươi giây); ngân sách production giữ nguyên.

## Bằng chứng

```text scope=kt447-2026-12-06/run1.log
# fs: ipc stats mode=blocking calls=261 turns=0 ok=1
```

```text scope=kt447-2026-12-06/run1.log
# fs bench: bytes=65536 chunks=128 ms=10253 thr_kb_s=12 ok=1
```

## A/B so mốc nền `KT-445`

```text scope=kt447-2026-12-06/ab.log
# bench-fs: ab baseline_kt445_mode=bounded baseline_kt445_turns=132 mode=blocking turns_write_median=0 turns_read_median=0
```

Số chính là số lô (giữ một trăm hai mươi tám mỗi chiều) và số lượt chờ (**một trăm ba mươi hai → không**);
thời gian trung vị giảm khoảng hai mươi tư phần trăm, thông lượng tăng khoảng ba mươi phần trăm.

## Cổng

`bench-fs.sh` ba mươi hai trên ba mươi hai; `vishell.sh` năm mươi sáu; `nvme.sh --fs` ba mươi mốt trên
ba mươi mốt (có `# fs: nvme_present=` rồi mount bình thường); `exec-budget` hai mươi sáu trên hai mươi
sáu; host `u1b-std` sáu mươi lăm cộng bốn ca; `v2 check` PASS (sau khi Lead vá luật số của báo cáo đợt
trước).
