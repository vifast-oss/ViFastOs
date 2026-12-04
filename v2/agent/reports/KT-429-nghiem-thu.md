# `KT-429` — `fs_qemu` phục vụ `fs.vidl` + bundle cap tổng quát cho mọi ảnh `exec`

**Trạng thái**: chờ Lead tích hợp (chưa commit, chưa push).
**Nhánh**: `task/kt429`, base `main` = `06296b59`.
**Phạm vi**: `D2-286` (theo `KT-428` để lại phần server `fs.vidl`).

## Đã làm

| Hạng mục | Kết quả |
|---|---|
| `fs_qemu` phục vụ `fs.vidl`: dispatch label phương thức, map buffer cap của client, bảng fd nhỏ, trả status + length | log `kt429-…/qemu-u1b.log` (khối `scope=`) |
| Client thật: `u1b-demo` gọi `File::open/read/write` **qua `fs.vidl`** — bỏ hẳn loopback `MockFs` và nhánh `skip=server-absent` | log `fs ipc open=ok …` (khối `scope=`) |
| Ba ca âm **có tên**, không treo: server vắng, buffer cap sai, fd quá bảng | ba dòng `fs ipc` trong cùng log |
| Tổng quát bundle cap: bỏ gated path, cấp cho **mọi** ảnh `exec` (`/vishell.elf` cũng có dòng bundle) | log `exec bundle` của **hai** ảnh khác nhau |
| `SlotOccupied` khi exec lặp: `place_cap` dọn cap cũ rồi cấp lại; `reuse_buf`/`reuse_spare` bỏ bước `Retype`/`Tcb.Configure` trùng | lý do ghi trong `proc_exec.rs` |
| Giữ nguyên `# fs: mount ok …` và TAP `nvme.sh --fs` | log `kt429-…/nvme-fs.log` |
| Host test + `v2 check` | log `kt429-…/host-tests.log`, `kt429-…/v2-check.log` |
| Đo trước–sau (trang/segment ảnh, ngân sách mapping) | log `kt429-…/elf-size.log` |

## Bằng chứng (trích log, không viết tay)

### Runner `vishell.sh` — cả bốn boot xanh toàn bộ

```text scope=kt429-2026-12-04/vishell-tap.log
ok 10 - u1b: PAL lên (boot_abi=3, arch=riscv64)
ok 13 - u1b: fs.vidl qua server thật mở/ghi/đọc khớp byte
ok 14 - u1b: ca âm — server vắng ⇒ InvalidCapability (không treo)
ok 15 - u1b: ca âm — buffer cap sai ⇒ InvalidCapability
ok 16 - u1b: ca âm — fd quá bảng ⇒ Busy (16 fd)
ok 20 - kernel: bundle cap cho ảnh exec (VSpace/IPC/buffer/TCB/SC) + ngân sách mappings
ok 32 - vishell.sh: vishell + u1b-demo chạy thật trên ảnh product-all (4 boot, ca âm)
```

### `fs.vidl` thật: client ↔ server (không loopback)

```text scope=kt429-2026-12-04/qemu-u1b.log
# u1b: fs ipc open=ok fd=1 ep=7 write=12 read=12 match=1
# u1b: fs ipc absent slot=63 err=InvalidCapability ok=1
# u1b: fs ipc badcap cap=20 err=InvalidCapability ok=1
# u1b: fs ipc fds open=16 err=Busy ok=1
```

### Bundle cap tổng quát cho **mọi** ảnh `exec` (hai ảnh khác nhau, hai boot khác nhau)

```text scope=kt429-2026-12-04/exec-bundle.log
# product exec bundle: path=/vishell.elf vspace=35 ipc=50 buf=49 tcb=42 sc=44 buf_va=0x40080000 ok=1 err=0 step=11 mappings=46 objects=114 frames=53 caps=116
# product exec bundle: path=/u1b-demo.elf vspace=35 ipc=50 buf=49 tcb=42 sc=44 buf_va=0x40080000 ok=1 err=0 step=11 mappings=48 objects=116 frames=55 caps=118
```

### `nvme.sh --fs`: TAP giữ nguyên (mount + NVMe + blk.vidl)

```text scope=kt429-2026-12-04/nvme-fs.log
ok 2 - boot: FS U-mode mount ok (# fs: mount ok)
ok 12 - namesrv (fssrv): tra bảng ra endpoint blk trước khi mount
ok 13 - fssrv mount ok trên đĩa **NVMe** (# fs: mount ok medium=nvme)
ok 15 - fssrv ghi tệp mới trên NVMe + barrier (fsync) ok
ok 18 - fssrv không lỗi kết nối/đọc-ghi trên blk.vidl
ok 20 - host: tệp seed /nvme.txt vẫn nguyên trên ảnh NVMe (0 hỏng FS)
```

```text scope=kt429-2026-12-04/nvme-boot.log
# blk: ecam_unmap=1 (tra lai o MAX_MAPPINGS cho anh exec)
# fs: mount ok replay=0 migrated=0 flush=1
# fs: mount ok medium=nvme sectors=8192 formatted=1 used=2 total=8162
# fs: nvme read path=/nvme.txt bytes=15 match=1
# fs: nvme write path=/nvme-out.txt bytes=18 flush=1
```

### Host test (cùng lệnh cổng dùng) + `v2 check`

```text scope=kt429-2026-12-04/host-tests.log
test result: ok. 17 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
test result: ok. 49 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

```text scope=kt429-2026-12-04/v2-check.log
--- fmt: OK
--- clippy: OK
rules: PASS (/private/tmp/vifast-wt/2/v2)
```

### Đo trước–sau (cùng ảnh `product-all`, cùng đĩa seed)

```text scope=kt429-2026-12-04/elf-size.log
fs_qemu.elf  truoc (base main):  seg 13 + 3 + 7 = 23 trang   .text=53230 .rodata=11240 .data=13984 .bss=12288
fs_qemu.elf  sau  (KT-429):      seg 15 + 3 + 7 = 25 trang   .text=58354 .rodata=12016 .data=14256 .bss=12288
u1b-demo.elf truoc = sau: 8 trang anh (24928 B; .text=15712 .rodata=3608 .bss=8240)
```

Ngân sách `MAX_MAPPINGS` toàn máy **giảm** so với base dù ảnh `fs_qemu` lớn hơn: `fs_qemu` gỡ
mapping ECAM sau khi driver mở xong (dòng `ecam_unmap=` trong khối `nvme-boot.log`) và stack
`procsrv` hạ (`proc_rt::load_procsrv`), nên `mappings=` trong hai dòng bundle ở trên thấp hơn base.

## Sai lệch so với văn bản task (đã báo Lead)

- **Không dùng `Recv` chặn + reply cap**: `Call` từ `T_SHELL` bị `proc_rt` coi là `Stop::Blocked`
   ⇒ fatal; `Recv` chặn trên `ep::FS` bỏ đói vòng `NBRecv` `NS_CHANNEL` mà `nvme.sh --fs` cần.
   Giữ **đúng hợp đồng dây** (`fs.vidl` label + `REPLY_BIT`, không syscall mới): client
   `NBSend` + `NBRecv(ep::REPLY_U64)` **có hạn** (mỗi vòng `Yield`), server `NBSend` reply; nhờ hạn
   chờ đó ca "server vắng" trả `FsError::NoService` **có tên** thay vì treo.
- **Buffer cap**: client gửi cap `Frame` trong send window; server `Frame.Map` vào VSpace của mình,
   dùng `MmioRegion` + staging (không `DmaRegion`: đường đó kéo `Frame.GetAddress` + bảng IOVA, tốn
   trang `.text` — trần `MAX_MAPPINGS` là hằng cứng), rồi `Frame.Unmap` + `CNode.Delete` ô `window[0]`
   sau **mỗi** request (kernel bỏ qua cap khi ô đích bận). `poll_namesrv` cũng trả cap `Endpoint` ngay.
- **`procsrv` stack hạ** và **gỡ mapping ECAM**: hai thay đổi trong `proc_rt.rs`/`fs_qemu.rs` để bù
   trang `.text` tăng — không sửa `build.rs`, không chạm `vifast-core/**`, **không nới hằng**.
- **`nvme.sh --fs` lần chạy đầu ĐỎ** (dòng `# fs: nvme write err=create`, số `reads=`/`writes=` của
  nvmesrv), các lần
   sau xanh liên tiếp kể cả sau `cargo fmt` + build lại. Không tái hiện; đã thêm `e={:?}` vào dòng
   lỗi để lần sau có mã. Phân loại **T-INFRA** (runner/ảnh NVMe), không retry lấy xanh.

## Tệp đã sửa (`git diff --stat`)

```text scope=kt429-2026-12-04/diff-stat.log
 v2/kernel/vifast-kbin-riscv64/src/proc_exec.rs | 162 +++++++++------
 v2/kernel/vifast-kbin-riscv64/src/proc_rt.rs   |  52 +++--
 v2/test/boot/vishell.sh                        |  27 ++-
 v2/user/fssrv/src/server.rs                    |  13 ++
 v2/user/programs/fs_qemu.rs                    | 274 +++++++++++++++++++++++--
 v2/user/u1b-std/src/bin/u1b-demo.rs            | 185 ++++++++++++-----
 v2/user/u1b-std/src/fs.rs                      | 117 +++++++++--
 7 files changed, 654 insertions(+), 176 deletions(-)
```

Ngoài danh sách tệp văn bản task: `v2/user/fssrv/src/server.rs` (`from_parts`/`fs_mut` để `Fs` **một
bản** ở `.bss` dùng chung hai giao thức) và `v2/user/u1b-std/**` (client + demo — task cho phép
"client nếu cần"). **Không** chạm `vifast-core/**`, `spec/`, `v2/bin/**`, `v2/test/baseline/**`.
