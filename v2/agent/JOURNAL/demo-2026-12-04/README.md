# Demo QEMU — nhìn tận mắt (2026-12-04)

Ảnh chụp phiên làm việc thật trên QEMU `riscv64` với ảnh sản phẩm `product-all` (kernel 0 driver, dịch vụ U-mode).

| Tệp | Nội dung |
|---|---|
| `shellA.png` / `shellA.txt` | Phiên shell U-mode: `help` (31 lệnh), `uname`, `ps`, `df`, `ls /`, `cat`, `stat`, `free`, `uptime`, `mkdir`, `write`+`cat` (FS thật qua `fssrv`), `fsck` |
| `vishell.png` / `vishell.txt` | `run /vishell.elf` — trình thông dịch ViScript chạy kịch bản (`set`/`while`/`echo`/`ls`/`cat`/`exit`) |
| `u1b.png` / `u1b.txt` | `run /u1b-demo.elf` — PAL Rust `std` (`stdout`/`clock`/`alloc`/`mutex`/`thread`) |
| `gpu-framebuffer.png` | **Ảnh framebuffer thật** (`screendump`) của ảnh `product-gpu`: `gpusrv` U-mode vẽ 4 vùng màu qua virtio-gpu |

Cách tái lập: xem `v2/test/boot/vishell.sh`, `gpu.sh`, `product-riscv64.sh`; nhật ký phiên gốc `/tmp/demo/*.log` (bản cắt trong các tệp `.txt`).
