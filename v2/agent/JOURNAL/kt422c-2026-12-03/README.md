# `KT-422c` — CUTOVER #2: FS U-mode (blksrv+fssrv) thay `virtio-blk`/`proc_fs` — **T2 PASS 82/82**

## Kết quả đo trên cây đã merge (`main`)
| Hạng mục | Bằng chứng |
|---|---|
| FS U-mode (rv `product-all`) | `# fs: medium=virtio-blk sectors=8192 formatted=1 used=53 total=8162`; `# fs: mount ok replay=0 migrated=0 flush=1`; `# fs: recv ok label=0x612 len=1` / `# fs: reply ok label=0x613 len=4` |
| Lệnh shell qua FS U-mode | `# shell: ls n=2 path=/`, `write … sync=ok`, `cat ok bytes=5 first=hello`, `mkdir/stat/rm/mv/ln/df 53/8162/fsck ok` |
| `exec(path)` | `# product exec: path=/hello.elf src=fs bytes=8496 pid=1 … check=1` → `RUN OK`; `/u1a.elf` → `# u1a: rt up heap_bytes=8192`; `# product halt exec: execs=1` |
| `test-persist` | boot A `write /persist.txt hello` + host `vifast-fsutil get`/`fsck`; boot B (QEMU mới, cùng đĩa) `cat ok bytes=5 first=hello` + `# fs: mount ok replay=…`; runner `persist-umode.sh` **9/9** |
| Cắt điện | `persist-umode.sh --crash` **15/15**: cắt đúng lúc commit journal (`VC01`), replay ra **24 B tiền tố** khớp host, fsck sạch, không PANIC |
| Kernel sạch (rv) | xoá `proc_fs`/`ktest_fs`/`ktest_vblk`/`ktest_persist`/`ktest_vfs{,_once,_rig}`/`plat-riscv64/virtio_blk.rs`; gỡ `vifast-fs`/`vifast-vfs`; `EP_FS`+`FS_*` khỏi `proc_abi` ⇒ **`EP_NAMES 11→10`**; `proc_exec` streaming `EXEC_BEGIN/DATA/END` |
| Checkers | `check-boot-abi` **10/10 + 22/22**; ratchet **`driver_files=14` (đóng băng 14) `stale=0`**; ca âm `B1.1-DRIVER` đo được |
| Cổng | **T1 PASS 793 s**; **T2 PASS 82/82 failed=0** (14 m 19 s) @`T2` |

## Lỗi thật đã tìm & vá (không nới ngưỡng)
1. **`Fs::mount` tràn stack ~50 KiB** (fault `scause=0xf`, loader cho 48 KiB): `Fs` **một bản** trong `.bss` qua `StaticSlot` (shim, `D2-17`) + `Fs::empty` **const fn** + `initialize()` **tại chỗ**; stack fs 12 KiB; **revert** mọi thay đổi loader (`MAX_INIT_PAGES=32`).
2. **`NB_Recv` trả 5 (`InvalidArgument`)**: `set_recv_window([FS_EP_REQ;4])` **trùng ô** ⇒ `set_recv_window_for` từ chối **trước** `nb_recv`; sửa `[FS_EP_REQ(7), FS_EP_REPLY(4), 11, 12]` (đối chiếu `netsrv_qemu`).
3. **`exec` `Load(NotEnoughMemory)`**: `MAX_MAPPINGS=64` cạn sau fs U-mode ⇒ nạp con bằng **Untyped 8 MiB của fs** (`fs_ram_cap` hoist), shell 8→5 trang, con 1 trang qua `exec::exec_bytes_with_stack` (mặc định giữ `USER_STACK_PAGES`).
4. **`--crash` đỏ trong T2**: runner dùng ảnh `ktest` còn sót trong `kernel/target` ⇒ boot A không tới `shell>`; sửa: **tự build** `--features product-all` trước khi boot (trừ khi `KT422C_PERSIST_IMAGE`).
5. Hậu cutover: `ktest` base dồn TAP 76→**71** (bỏ 5 TAP FS), `ktest-pager` 9→**1** TAP (chỉ FPU), evidence `# fs:` ×9 bỏ, `expected.txt` theo, `persist.sh` cũ xoá + fixture `f7` chuyển `persist-umode.sh`.

## Nợ trung thực (KHÔNG nhận DONE trọn)
- **DoD #3 `driver_files=10/stale=5` KHÔNG đạt**: thực tế **14/1→14/0**; 4 tệp `virtio_blk` còn lại phục vụ ảnh ktest **aarch64/x86_64** (TAP 19/20/21 a64, 24/25 x64); xoá kéo theo renumber ~20 TAP + 2 runner ⇒ đề xuất **`KT-422d`**.
- `product-exec` **một mình** không build (thiếu `plat-riscv64::pci`) — **pre-existing** từ base `a2f096c7`.
- Soak **thật** aarch64 vẫn còn TCP/DNS server cũ (`KT-300`) ⇒ soak đêm sẽ đỏ `DNS_BAD`; dọn ở `KT-424`.
