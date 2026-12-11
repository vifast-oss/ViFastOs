<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-718 — C5: double-indirect đo lại trên **kernel cuối**

**Trạng thái**: đã `git add -A`, **chưa** commit; worktree `task/kt718-c5-final` (base `991fb5bf`).
**Đề xuất C5 vẫn ĐẠT** — Lead quyết.

**Số đo, sha, log**: [`agent/JOURNAL/kt718.md`](../JOURNAL/kt718.md) và thư mục
[`agent/JOURNAL/kt703-c5/`](../JOURNAL/kt703-c5/) — bản `*-final.*` là của lượt này. Báo cáo này
**không** chép số đo; mọi con số nằm trong khối `scope=` trích nguyên văn từ log đã staged.

## Vì sao đo lại

Bằng chứng C5 của KT-703 nằm trên base cũ và ảnh có nhãn `inputs` **khác**; từ đó cây đã qua
KT-715, KT-711b, KT-713. Theo AGENTS §6.3 (tái dùng bằng chứng), khóa đầu vào đổi ⇒ phải chạy lại
trên ảnh dựng từ **cây hiện tại**. Lượt này chạy lại **đúng** ba mắt lưới của KT-703 — test Rust,
CLI `vifast-fsutil`, runner QEMU — **không** sửa một dòng test, kỳ vọng hay ngưỡng nào.

## Thay đổi

Chỉ **thêm log** (không thêm/sửa mã, test, runner, kịch bản). Không chạm `kernel/`, `lib/`, `user/`,
`spec/`, `test/`; không nới ngưỡng; không retry; **một** phiên QEMU (hạn mức hai); T2 không chạy.

## Host — test Rust và CLI

```text scope=agent/JOURNAL/kt703-c5/host-cargo-test-final.log
test double_indirect_300kib_tren_dia_4mib ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.15s
```

```text scope=agent/JOURNAL/kt703-c5/host-cli-final.log
ok 2 - host: stat /big.bin size=307200 (300 KiB qua FS, không tin host)
ok 4 - host: sha256 tệp lấy từ đĩa khớp payload
ok 9 - truncate: /big.bin còn 2 block (1024 B)
ok 16 - truncate: ghi lại 300 KiB sau khi cắt đọc đúng từng byte
# kt703 tool: disk=/var/folders/jp/05hgrzxj65bgh355l2zs2zz80000gn/T//kt703-disk.TBKJL3 payload_bytes=307200 checks=16 fails=0
```

## Ảnh sản phẩm (một phiên QEMU)

Dựng `product-all` từ cây hiện tại rồi chạy `bash test/boot/c5-double.sh` **một** lần. Dòng
`# build:` do runner ghi và kernel in lại lúc boot — **cùng** một dòng, `dirty` bằng không (phạm vi `dirty`
của harness chỉ `kernel lib user`, mọi tệp lượt này thêm đều ngoài phạm vi đó ⇒ sau commit không
phải dựng lại ảnh cho C5):

```text scope=agent/JOURNAL/kt703-c5/c5-double-final.log
# build: algo=kt134-v6 inputs=c0750201a7eaf562 dirty=0
```

```text scope=agent/JOURNAL/kt703-c5/c5-double-final.tap
ok 1 - ảnh: 8058a67bbedac976ef3262463ff07a26c6b998fa9c9913eebb5ed44c79de3056 (features=product-all)
ok 4 - khách: stat /big.bin ⇒ kind=1 size=307200 (FS U-mode mount tệp double-indirect)
ok 5 - khách: cat /big.bin ⇒ 300 KiB qua UART, first=KT703C5: (bytes=307200)
ok 6 - khách: fsck sạch trên đĩa có tệp double-indirect
ok 7 - khách: không PANIC, không lỗi FS sau khi đọc 300 KiB
ok 8 - host sau boot: vifast-fsutil stat/get/cmp/fsck trên ảnh đĩa QEMU vừa dùng — xanh
1..8
```

Bằng chứng khách trong log QEMU:

```text scope=agent/JOURNAL/kt703-c5/c5-double-final.log
# fs: medium=virtio-blk sectors=8192 formatted=1 used=607 total=8162
# fs: mount ok replay=0 migrated=0 flush=1
# shell: stat path=/big.bin kind=1 size=307200 ino=2
# shell: cat ok bytes=307200 first=KT703C5:
# shell: fsck ok
```

Kiểm **nội dung thật** của dòng `cat` (không chỉ con số): dòng ngay trước `cat ok` dài đúng cỡ tệp
và sha256 của nó **bằng** sha payload tất định:

```text scope=agent/JOURNAL/kt703-c5/cat-content-final.log
# kt718-c5 cat-content: log=agent/JOURNAL/kt703-c5/c5-double-final.log content_line=155 bytes=307200 sha256=c31aea2f0d5c297f39b48558bf6f7ed3ad965a34aafcf07596f3abe625504ec2
# kt718-c5 cat-content: payload_sha256=c31aea2f0d5c297f39b48558bf6f7ed3ad965a34aafcf07596f3abe625504ec2 byte_exact=yes
```

Kiểm **độc lập phía host** trên chính ảnh đĩa QEMU vừa dùng (không tin khách):

```text scope=agent/JOURNAL/kt703-c5/post-boot-verify-final.log
ok 2 - sau-qemu: stat /big.bin size=307200 (300 KiB qua FS, không tin host)
ok 3 - sau-qemu: get /big.bin khớp **từng byte** với payload host
ok 5 - sau-qemu: fsck sạch trên đĩa chứa tệp double-indirect
```

## Kết luận

Host (test Rust đọc **inode thô** + bảng L2 + `fsck` + `truncate` giải phóng; CLI `vifast-fsutil`)
và **ảnh sản phẩm** dựng từ kernel cuối (mount đĩa seed, `stat`/`cat`/`fsck`, kiểm host hậu-boot)
**cùng một kết luận**: tệp cỡ C5 dùng single *và* double, nội dung đúng từng byte, `fsck` sạch,
không PANIC. Không phép kiểm nào đỏ; không nới ngưỡng; không chạy lại QEMU để lấy xanh.

## Chưa đo được / nợ

- Giữ nguyên giới hạn KT-703 §7: khách không đọc inode thô và không tự tạo tệp cỡ C5 (shell sản
  phẩm không có lệnh `inode`, `MAX_LINE` nhỏ, `write` ghi từ offset không) ⇒ phần **cấu trúc** chỉ
  chứng minh ở host test, cùng crate `vifast-fs` mà `fs_qemu` dùng.
- Một boot, `SMP` bằng một, không cắt điện giữa lúc đọc, không đo đồng thời/hiệu năng.
- Runner C5 **chưa** nối vào T2/`gate` (chưa được duyệt) — nợ như KT-703.
- Ảnh có `dirty` bằng không ở lúc build; nhãn `inputs` không đổi khi commit (phạm vi `dirty` chỉ
  `kernel lib user`), nên Lead không cần dựng lại ảnh cho C5.
