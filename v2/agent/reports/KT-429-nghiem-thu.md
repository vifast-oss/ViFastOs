# `KT-429` — server `fs.vidl` trong `fs_qemu` + tổng quát hoá bundle cap

**Trạng thái**: DONE. Merge sau khi giải xung đột với `KT-425`/`KT-426`.

## Đã làm

- `fs_qemu` phục vụ **cả** `FS_REQ` legacy **và** `fs.vidl` (`wire::handle` + buffer cap + bảng fd),
  giữ nguyên `# fs: mount ok` và TAP của `nvme.sh --fs`.
- Client `u1b-std` gọi `fs.vidl` **thật** (bỏ loopback), có ba ca âm có tên: server vắng,
  buffer cap sai, fd cạn.
- Bundle cap cấp cho **mọi** ảnh `exec` (bỏ gate theo path), tái dùng object khi exec lặp để
  không `SlotOccupied`.
- Giữ ngân sách trang: gỡ mapping ECAM sau khi mở + stack `procsrv` ba trang.

## Bằng chứng

```text scope=kt429-2026-12-04/nvme-fs-merged.log
# nvme: log=boot.log elf=24928B checks=27 fails=0
```

```text scope=kt429-2026-12-04/u1b-merged.log
# u1b: fs ipc open=ok fd=1 ep=7 write=12 read=12 match=1
```

```text scope=kt429-2026-12-04/t2.log
# gate-steps registered=84 ran=84 skipped=0 failed=0
```

## Ghi chú kỹ thuật

- Không dùng `Recv` chặn: giữ **đúng hợp đồng dây** `fs.vidl` bằng `NBSend` + `NBRecv` **có hạn**
  (nhánh cắt từ base trước khi có bản vá `KT-425`), nhờ hạn chờ mà ca "server vắng" trả `NoService`
  có tên thay vì treo.
- Ô cap bundle dời sang ô trống kế tiếp vì ô cũ trùng ô nháp `Untyped.Retype` của `/nvmesrv.elf`;
  `place_cap` dọn cap cũ rồi cấp lại.
- `.text` `fs_qemu` tăng, **bù** bằng `ecam_unmap` + stack `procsrv` ba trang — không nới hằng.

## Nợ còn lại

- Ca `# fs: nvme write err=create` xuất hiện **một lần** rồi không tái hiện (các lần sau xanh kể cả
  sau `cargo fmt`); đã thêm mã lỗi `e={:?}` để lần sau phân loại. Tạm xếp `T-INFRA`.
- Chuyển sang `Call` chặn + reply cap khi `KT-425` semantics ổn định ⇒ gộp vào `KT-430`.
