# `KT-429` — server `fs.vidl` trong `fs_qemu` + tổng quát hoá bundle cap

**Trạng thái**: DONE. Merge `aede3b91` (sau khi giải xung đột với `KT-425`/`KT-426`).
**Ứng viên**: `4d2fa5de` (T2 `84/84`).

## Đã làm

| Hạng mục | Kết quả |
|---|---|
| `fs_qemu` phục vụ **cả** `FS_REQ` legacy **và** `fs.vidl` (`wire::handle`, buffer cap, bảng fd) | `# fs: recv` hai nhánh, `# fs: mount ok` giữ nguyên |
| Client `u1b-std` gọi `fs.vidl` **thật** (không loopback) | `# u1b: fs ipc open=ok fd=1 ep=7 write=12 read=12 match=1` |
| Ba ca âm có tên (server vắng / buffer cap sai / fd cạn) | `absent slot=63 err=InvalidCapability`, `badcap cap=20 err=InvalidCapability`, `fds open=16 err=Busy` |
| Bundle cap **mọi ảnh `exec`** (bỏ gate theo path), tái dùng object khi exec lặp | `# product exec bundle:` cho `/vishell.elf` **và** `/u1b-demo.elf` |
| Giữ ngân sách trang (không nới `MAX_MAPPINGS`) | gỡ mapping ECAM sau khi mở + stack `procsrv` 3 trang; mapping boot 1: 50→46, boot 2: 52→48 |

## Bằng chứng (trích log)

```text scope=kt429-2026-12-04/nvme-fs-merged.log
# nvme: log=boot.log elf=24928B checks=27 fails=0
```

```text scope=kt429-2026-12-04/vishell-merged.log
ok 1 - runner: dựng vishell.elf + u1b-demo.elf + kịch bản
ok 32 - ca âm: thiếu kịch bản ⇒ vishell fail-closed
```

```text scope=kt429-2026-12-04/t2.log
# gate-steps registered=84 ran=84 skipped=0 failed=0
```

## Ghi chú kỹ thuật (sai lệch so với văn bản task — đã ghi trong code)

- **Không dùng `Recv` chặn**: `Call` từ T_SHELL bị `proc_rt` coi `Blocked` là fatal **trước** khi bản vá
  `KT-425` (nhánh `KT-429` cắt từ base cũ); giữ **đúng hợp đồng dây** `fs.vidl` (label + `REPLY_BIT`,
  0 syscall mới) bằng `NBSend` + `NBRecv` **có hạn** ⇒ ca "server vắng" trả `NoService` có tên thay vì treo.
- **Ô cap bundle dời 40/41 → 50/49** (40/41 trùng ô nháp `Untyped.Retype` của `/nvmesrv.elf`); `place_cap`
  dọn cap cũ rồi cấp lại, `reuse_buf`/`reuse_spare` bỏ `Retype`/`Tcb.Configure` trùng.
- `.text` `fs_qemu` 23 → 25 trang, **bù** bằng `# blk: ecam_unmap=1` + stack `procsrv` 3 trang.

## Nợ còn lại

- Ca đỏ **không tái hiện** lần đầu `# fs: nvme write err=create` (các lần sau xanh, kể cả sau `cargo fmt`);
  đã thêm `e={:?}` vào dòng lỗi để lần sau có mã. Phân loại `T-INFRA` (runner/đĩa), không phải retry lấy xanh.
- Chuyển sang `Call` chặn + reply cap (khi `KT-425` semantics đã có) ⇒ gộp vào `KT-430`.
