# W9 Đợt B (4 slot song song) — **T2 PASS 84/84** — 2026-12-03 00:45–02:26 JST

Base `6fef6748` (+ prep `33ddb79d` netsrv dep) → merge `d834f157`/`6bba1088` (421b), `291db8f5`/`272f2797` (422b),
`c5f00bf5` (423c), `8d1d98de` (423d), Lead `a2f096c7` (đăng ký member + lock + steps_check + R5). **T2 PASS `84/84
failed=0`** @`a2f096c7` (13 m 34 s, 02:12:44–02:26:18 JST).

| Task | T1 | Bằng chứng |
|---|---|---|
| `KT-421b` netsrv stack | **821 s** | `vifast-net` (DHCP/ARP/ICMP/UDP/DNS/TCP) + `SocketServer` 6 method `socket.vidl` + `NsClient` `ns_ep=28`; **18 ca e2e** (8 âm) trên rig `fake`, 43 test tổng (20 ca driver cũ vẫn xanh) |
| `KT-422b` fssrv+exec | **528 s** | `FsServer` (10 method `fs.vidl` + link/fsck/statfs) + `rt::exec(path)` qua `Tcb.Exec`; **30 ca fssrv** (17 e2e đĩa 4 MiB) + **16 ca rt**; phát hiện `vifast-fs` gọi `flush()` mỗi commit ⇒ buộc `VIRTIO_BLK_F_FLUSH` |
| `KT-423c` inputsrv | **532 s** | virtio-input 2 queue (event 16/status 8, 1 trang DMA), `term.vidl` (ASCII/escape/SGR), `ns "input"`; **13 ca host** (model input tự viết) |
| `KT-423d` rngsrv+entropy | **755 s** | virtio-rng + endpoint nội bộ 1 method `read`; **`entropy.rs` 222→504** dòng: API đóng `EntropySource`, `seed_from`, `EntropyError::abi_code = 18` tra từ `spec::ERRORS`; 18 ca rngsrv + **core 266/266** (263 cũ + 3 mới, pin `Machine` xanh) |

## Lỗi/quyết định đáng ghi
- **`Cargo.lock` là điểm chặn thật**: 3 agent cùng cần 2–3 path-dep ⇒ Lead prep `aef21087`/`59e2c0b9`/`33ddb79d` (netsrv:
  `vifast-net`, `vifast-idl`, dev `vifast-namesrv`; cả 3 crate W9: `pcidrv`/`virtio-u`/`vifast-abi`). Crate **mới**
  (`fssrv`/`inputsrv`/`rngsrv`) tự khai `[workspace]` rỗng để test độc lập, Lead xoá lúc merge.
- Crate mới **không** là member ⇒ `cargo test -p` báo "did not match any packages"; agent test bằng
  `--manifest-path`; Lead đăng ký member + lock + `steps_check` (7 crate) + `GUARD_DIRS` R5 (**9 thư mục**, 48 tệp,
  0 vi phạm) tại `a2f096c7`; `v2 check` PASS 134 s.
- `KT-422b` quyết định ghi doc: `open` = `O_CREAT` (fs.vidl thiếu `create`; `exec` coi 0 byte = `NotFound`),
  fd thuộc badge, `readdir` theo slot, **không** gắn `vifast-vfs` (chưa có đường page-fault).
- `KT-423c` chưa đọc `ABS_INFO` (scale tuyến tính 0..32767) — ghi nợ cho `KT-423f`.

## Nợ
- QEMU thật của cả 4 nằm ở cutover `421c`/`422c`/`423f` (Lead nối ảnh).
- `rt::exec` client `fs.vidl` thật (hôm nay trait `FsClient`) — `KT-422c`.
- `rngsrv`: `EndpointCall` thật (`Recv→serve_read→Send`) + đăng ký `"rng"` lúc boot — `KT-423f`.
