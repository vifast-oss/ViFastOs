# W9 Đợt A + `KT-420f` — 4 slot song song, **T2 PASS 84/84** — 2026-12-02 → 03

Base `36a1aa0c` → `aef21087`/`59e2c0b9` (prep dep) → `920fe090` (fix objdump). Merge: `327b4d25` (419g) …
`50605ddb` (420f); **T2 PASS `84/84 failed=0`** @`feea963d` (20 m 28 s, 00:17:40–00:38:08 JST 03/12).

| Task | T1 | Bằng chứng chính |
|---|---|---|
| `KT-420f` (slot 1) | **842 s** | a64 5 cap ô 35..39 + `# pci: mair` e2e MAIR-device (41/41 kiểm sạch, 30/30 ca âm); x64 MCFG runtime (47/47, 42/42 ca âm), BAR firmware 12 MiB |
| `KT-421` netsrv (slot 2) | **928 s** | 20 ca host (11 ca âm) qua rig `fake`; ELF 1775 lệnh 0 đặc quyền; `Attach 18 ⇒ PA` |
| `KT-422` blksrv (slot 3) | **816 s** (lần 1 `T-INFRA`) | 13 ca host; ELF 1777 lệnh 0 đặc quyền; `OutOfRange` 0 request, `S_IOERR` heal, `FLUSH` vắng ⇒ `Unsupported` |
| `KT-423` gpusrv (slot 4) | **880 s** | 16 ca host; FB 1.200 KiB trong Frame 2 MiB; `bind_bar` dịch `bar_base` khi `Retype` cấp theo watermark |

## Lỗi tooling phát hiện và vá (`920fe090`)
`objdump-no-privileged.sh` đếm `^[0-9a-f]+:` còn `llvm-objdump` 23.x **thụt lề 4 cách** ⇒ `insns=0`, báo sạch oan
(selftest cũ không bắt). Vá regex + **ca selftest thứ 3** (mẫu thụt lề); `dirty=4 clean=0 indented=2 ok=1`.

## `T-INFRA` (ghi nhận, không phải lỗi mã)
- T1 `KT-422` lần 1 (22:16–22:24): bước `QEMU x86_64` FAIL ngay sau build `wrong-marker` khi **4 slot cùng chạy**;
  dựng lại cùng lệnh `rc=0` ⇒ chạy lại lúc máy rảnh **PASS 816 s**.
- T2 lần 1 (23:55): **pre-flight TỪ CHỐI** — đĩa trống 2 GiB < 5 GiB (`D2-248`); giải phóng 4 cache `target-task/slot-*`
  (17 GiB) ⇒ 29 GiB trống, chạy lại PASS.

## Việc Lead đã nối
`step_user_workspace` chạy thêm **netsrv 20 + blksrv 13 + gpusrv 16** ca host + R5 (selftest + quét cây);
`pcidrv` 2 lượt; `virtio-u` 20 ca `--features fake`. `v2 check` PASS 110 s.

## Nợ trung thực
- `KT-420f`: `Frame.Map(device=true)` e2e a64 **vẫn `NotSupported 18`** (a64/x64 **không có `ArchVmOps`**; `vifast-core`
  mã hoá descriptor RISC-V) ⇒ bằng chứng thay thế = cấp cap thật + `# pci: caps` + e2e MAIR-device thật; nợ port
  `ArchVmOps` ~1–1,5 h. Ca âm boot `-M pc` không làm được vì `bootinfo` x86_64 fail-closed `missing-table:mcfg`
  trước `pci_caps` (đã kiểm nhánh legacy bằng đường mã + ca dương q35). IOMMU glue a64/x64 chưa có (task riêng).
- `KT-421`/`422`/`423`: đường phần cứng chỉ chạy ở cutover `421c`/`422c`/`423f` (Lead nối ảnh); `IOSpace.MapIo`
  chưa cài (IOVA=PA).
