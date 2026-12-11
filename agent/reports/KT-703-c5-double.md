<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-703 — C5: double-indirect đo trên cây hiện tại (không đại tu)

**Trạng thái**: mã + test + đo host + **một** phiên QEMU xong; đã `git add -A`, **chưa** commit.
Worktree `task/kt703-c5-c8`, base `20175a96`. **Đề xuất C5 ĐẠT** — Lead quyết.

**Số đo, sha, thời gian, log**: [`agent/JOURNAL/kt703-c5.md`](../JOURNAL/kt703-c5.md) và thư mục
[`agent/JOURNAL/kt703-c5/`](../JOURNAL/kt703-c5/) (log host, log QEMU, TAP, log kiểm hậu-boot).
Báo cáo này **không** chép số đo; mọi con số nằm trong JOURNAL.

## Thay đổi

- **Host test** [`lib/vifast-fs/tests/kt703_double_indirect.rs`](../../lib/vifast-fs/tests/kt703_double_indirect.rs):
  đĩa bốn MiB thật (tệp trong `TMPDIR`), ghi tệp cỡ C5, đọc **inode thô** + **bảng L2** từ thiết bị,
  `fsck`, mount lại, `truncate` giải phóng. Chỉ API công khai của crate.
- **CLI host** [`tools/kt703-double-indirect.sh`](../../tools/kt703-double-indirect.sh): dùng chính
  `vifast-fsutil` (`mkfs`/`put-file`/`stat`/`get`/`fsck`/`truncate`) trên ảnh bốn MiB; có
  `--make`/`--verify` để runner QEMU seed và kiểm hậu-boot.
- **Runner QEMU** [`test/boot/c5-double.sh`](../../test/boot/c5-double.sh): seed đĩa, boot ảnh
  `product-all`, gửi `stat`/`cat`/`fsck`, rồi kiểm **độc lập phía host** trên chính ảnh đĩa.
- Không sửa `kernel/`, `lib/`, `user/`, `spec/`, `agent/{QUEUE,DECISIONS,STATE}.md`; không đổi
  `test/boot/persist-umode.sh`; không đụng C8; không nới ngưỡng; không retry QEMU.

## Chứng minh được

- **Cấu trúc (host)**: với tệp cỡ C5 trên đĩa bốn MiB, inode có **single** *và* **double** khác
  không; khối root double trỏ **bảng các bảng L2**; số ô L2 trỏ data đúng bằng số khối vượt vùng
  một cấp, không trùng khối, ô thừa bằng không; đọc lại **toàn bộ** tệp khớp từng byte; `fsck`
  sạch trước và sau khi mount lại; `truncate` làm **double về không** rồi **single về không**, `usage` giảm,
  `fsck` vẫn sạch.
- **Đường công cụ (host)**: `put-file` tạo tệp cỡ C5 trên ảnh bốn MiB; `stat` đúng cỡ; `get` khớp
  từng byte + sha; `fsck` sạch; `truncate` về vùng single rồi vùng direct vẫn sạch; ghi lại đủ cỡ
  sau khi trả block.
- **Ảnh sản phẩm (QEMU)**: ảnh `product-all` mount đĩa seed (`# fs: mount ok`, `formatted`), shell
  in `stat /big.bin` với kind là tệp và cỡ đúng, `cat` đọc **đúng từng byte** (nội dung trong log dài đúng cỡ
  tệp, sha bằng payload host), `fsck ok`, halt sạch; sau boot host `fsutil get` + `cmp` + sha +
  `fsck` trên **cùng** ảnh đĩa đều xanh.

## Chưa đo được / giới hạn

- Khách **không** đọc được inode thô (shell không có lệnh `inode`; thêm lệnh là sửa `user/`) ⇒
  `V4_DOUBLE_INDIRECT_INDEX` + bảng L2 chỉ chứng minh ở host test (cùng crate mà `fs_qemu` dùng).
- Ảnh chỉ **đọc** tệp đã seed; khách **không tự ghi** tệp cỡ C5 (shell `MAX_LINE` nhỏ, `write` ghi
  từ offset không) ⇒ không đo "khách tự tạo double-indirect".
- Một boot, `SMP` bằng một, không cắt điện giữa lúc đọc, không đo đồng thời/hiệu năng.
- Chưa nối vào T2/`gate` (chưa được duyệt).
- Lượt QEMU duy nhất có **một dòng TAP** in sha rỗng do bug CLI xoá payload sau seed; đã sửa CLI
  và **không** chạy lại QEMU (giới hạn một phiên). Danh tính payload của lượt đó vẫn xác lập độc
  lập bằng công thức tất định + `get`/`cmp` + sha nội dung `cat` trong log — chi tiết ở JOURNAL §6.
- Hình học thật của bảng một cấp nhỏ hơn con số recon §3.1 nêu (recon giả định số ô mỗi bảng
  khác hằng số crate). Cỡ tệp C5 vẫn vượt ngưỡng hai cấp; số đo ở JOURNAL §2.

## Đề xuất trạng thái C5

**ĐẠT.** C5 đòi bằng chứng double-indirect trên cây hiện tại; nay có hai đường độc lập cùng một
kết luận — host (inode thô + L2 + `fsck` + giải phóng) và ảnh sản phẩm (mount/đọc tệp cỡ C5 đúng
từng byte + `fsck` + kiểm host hậu-boot). Các giới hạn nêu trên không nằm trong tiêu chí C5 như
recon §3.1 mô tả. Đề xuất **không** đụng C8 (đã có bằng chứng; Lead cập nhật bảng).
