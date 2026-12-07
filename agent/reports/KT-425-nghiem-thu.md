# `KT-425` — `namesrv` thành tiến trình U-mode độc lập

**Trạng thái**: DONE. Nhánh `task/kt425` (code) + `task/kt425b` (vá đường đánh thức IPC) → merge.
**Ứng viên**: sau merge (chờ T2 toàn cục cuối đợt).

## Đã làm

| Hạng mục | Kết quả |
|---|---|
| `namesrv` là **tiến trình U-mode** thật (`Recv` trên `NS_EP`, reply cap riêng, cửa sổ cap) | log `ns: up` |
| Bỏ `NameTable` bounded trong `fssrv`; tra cứu qua `ns.vidl` thật | log `fs: ns lookup` |
| `nvmesrv` đăng ký `blk` qua `Call(NS_EP)` | log `nvme: ns register` |
| Bốn ca âm (tên vắng/trùng tên/sai định dạng/bảng đầy) fail-closed có tên | các mã trong log |
| Vá PANIC "tác vụ dừng ngoài ý muốn": `turn()` kiểm trạng thái TCB trước, `Blocked*` = chờ core đánh thức | log `boot: không PANIC` |
| `nvme.sh --fs` và `vishell.sh` | log bên dưới |

## Bằng chứng (trích log)

```text scope=kt425-2026-12-04/nvme-fs.log
ok 11 - ns.vidl: nvmesrv đăng ký tên blk (kèm cap Endpoint) ok=1
ok 12 - namesrv (fssrv): tra bảng ra endpoint blk trước khi mount
ok 20 - fssrv mount ok trên đĩa **NVMe** (# fs: mount ok medium=nvme)
# nvme: log=boot.log elf=24928B checks=27 fails=0
```

```text scope=kt425-2026-12-04/vishell.log
ok 30 - vishell.sh: vishell + u1b-demo chạy thật trên ảnh product-all (4 boot, ca âm)
```

## Ngân sách (không nới hằng)

```text scope=kt425-2026-12-04/nvme-fs.log
ok 13 - KT-425: namesrv là tiến trình U-mode độc lập (rig + lazy sau exec)
```

- `MAX_MAPPINGS` đỉnh đo sau khi nạp namesrv: xem `# product exec` trong `nvme-fs.log`; **không nới**.
- `proc_rt.rs` giữ dưới trần R1 nhờ tách loader sang `proc_namesrv.rs`.
- `MAX_PROCS`, `MAX_TCBS`, `MAX_OBJECTS`, `MAX_UNTYPEDS`: không đổi.

## Nợ kỹ thuật (đã tách task)

- **Cap qua IPC mất `RIGHT_GRANT`** (`docs/k1c-ipc-semantics.md` §10) ⇒ namesrv **không thể** chuyển
  tiếp cap dịch vụ trong reply `lookup`; bản vá dùng cap do **rig** cấp cho chính process (cùng object
  Endpoint với cap mà `nvmesrv` đăng ký), `lookup` strict vẫn `BadReply` (hợp đồng không nới).
- Mở đường "grant-from-initial-CSpace" (rig đặt cap grantable vào cspace namesrv) hoặc nới luật chuyển
  cap ⇒ **`KT-430`** (mở `READY`, chờ Lead duyệt).
