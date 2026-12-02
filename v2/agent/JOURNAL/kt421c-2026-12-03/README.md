# `KT-421c` — CUTOVER #1: mạng ra U-mode, kernel sạch driver net — **T2 PASS 82/82** @`efad62ab`

## Kết quả cuối (đo trên cây đã merge)
| Hạng mục | Bằng chứng |
|---|---|
| Ảnh sản phẩm rv | `product-riscv64.sh` **checks=75 fails=0**, rev-gate **ACCEPT** (dirty=0), `EXIT=0` |
| netsrv U-mode | `# net: dhcp ip=10.0.2.15 gw=10.0.2.2 mask=/24 dns=10.0.2.3 lease_s=86400`; `ifconfig state=up`; `ping 10.0.2.2 ok rtt_ms=234`; `tcp connect … recv=13 send=15 close=0`; `serve turns=8 served=1 sessions=1 daemon=1` |
| probe PCI | `# pci: found=0 ecam=0x30000000 map=ok`; `# product exec: … check=1`; `# product halt: shell_exit=0`; `# product halt net: u-mode_exit=0 device=1 ran=1` |
| aarch64 | `run-aarch64.sh` **36/36 kiểm sạch (tests=43)**, 25/25 ca âm, `EXIT=0` |
| x86_64 | `run-x86_64.sh` **47/47 (tests=45, exc=6)**; `gpu-x86_64.sh` **0 lỗi, 46/46** (PPM `gpu_ppm.py` 23 kiểm); `hardening-max.sh` **EXIT=0** (x64 45/45 ×2, a64 43/43) |
| Kernel sạch | `EP_NAMES 17→11`; `dep_edges=0`, `driver_files=15→(sau 422c nữa)`, `stale=11→0` sau khi Lead hạ ratchet; `check-boot-abi` 11/11 + 12 bản sao + `--selftest 22/22` |
| Cổng | **T1 PASS 717 s** @`adc4aa1a`; **T2 PASS 82/82 failed=0** @`efad62ab` (13 m 0 s) |

## Lỗi thật phát hiện & vá trong cutover
1. `Obj(AlreadyMapped)` — arena PageTable trùng `0x8140_0000` với cửa sổ PA ⇒ tách `0x8130_0000`/`0x8140_0000`/`0x81C0_0000`.
2. `Obj(NotEnoughMemory)` — hàng flush VM 16 ô chỉ rút cuối `load_init_slot`, ảnh 86 KiB (23 trang) vượt trần ⇒ rút sau **mỗi** trang map.
3. `MAX_MAPPINGS=64` — netsrv 32 + shell/procsrv/ring 28 = 60/64 ⇒ netsrv chạy tới `Exit` trong khối nạp rồi `loaded.release()`.
4. `MAX_UNTYPED_SLOTS=6` — netsrv 2 untyped chen vào ⇒ khe 7; vá bằng `CNode.Copy` cap ô 36/39 từ cspace netsrv sang probe (cùng object, 0 untyped mới).
5. TCP `send` — `SocketServer::handle` trả status chứ không phải số byte ⇒ in số byte thật (15); `close_err=16` = peer FIN (đua), close cuối 0.
6. **Hậu cutover (harness)**: `objdump` (đã vá ở Đợt A), `ktest.sh` mất khối `HERE`/`V2_ROOT`/`PRODUCT_IMAGE`, `V2_T2_ONLY_STEPS` còn bước net, soak a64/x64 còn khối kiểm net + fixture 50 TAP, x64 `gpu.rs` còn so BAR với `net_bar_base=0` ⇒ `device_ok=false` ⇒ TAP 46 đỏ. Tất cả đã sửa **có bằng chứng** (self-tests + QEMU thật).
7. `product-fs` build đỏ vì khối netsrv/tasks không gate `product-net` ⇒ gate đúng feature (trước đó là lỗi biên dịch thật).

## Nợ trung thực
- Soak **thật** aarch64 vẫn còn `DNS_LOCAL_HITS`/TCP server cũ (KT-300) — soak đêm sẽ đỏ ở `DNS_BAD`; cần task dọn riêng (`KT-424`).
- `KT-423f` cần thêm `kernel_service_files = []` vào ratchet + mở rộng `check-api-boundary.py` (D2-271 Q3).
- `product-exec` **một mình** vẫn không build (thiếu `plat-riscv64::pci`) — **pre-existing** ở base `a2f096c7`, không phải hồi quy; chỉ `product-all` build được.
