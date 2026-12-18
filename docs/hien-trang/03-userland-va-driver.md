# 03. User space, giao thức `.vidl` & driver

Toàn bộ driver và dịch vụ hệ thống nằm trong workspace [`user/Cargo.toml`](../../user/Cargo.toml). Ngoại trừ shim ABI tối giản `user/runtime/` (cho phép `unsafe` theo `D2-17`), **mọi crate khác trong `user/` phải `#![forbid(unsafe_code)]`** và qua checker R5 (`check-user-raw-bypass.py`).

## 1. Bản đồ crate trong `user/`

| Nhóm | Crate | Vai trò |
|---|---|---|
| Runtime | `runtime` (`vifast-urt`), `rt` (`vifast-rt`), `u1b-std` | Shim syscall, allocator bump/heap, `MmioRegion`/`DmaBuf`/`DmaRegion::map_from_cap`, `exec`, PoC Rust `std` PAL |
| Định danh & Tiến trình | `namesrv`, `programs` (`procsrv`, `shell`…) | Đăng ký/tra cứu endpoint qua `ns.vidl`; giám sát `Exit`/`wait`/`kill`; shell sản phẩm |
| Bus & Driver chung | `pcidrv`, `virtio-u` | Quét PCI BAR, transport VirtIO U-mode thuần `forbid(unsafe_code)` + `FakeBus` test host |
| Driver & Dịch vụ | `netsrv`, `blksrv`, `fssrv`, `gpusrv`, `inputsrv`, `rngsrv`, `nvmesrv` | Mạng (`vifast-net`), khối, FS bền (`vifast-fs`/`vfs`), 2D GPU + renderer cây Semantic UI 16×16 vào framebuffer (`render.rs`), input, RNG, NVMe (nạp qua `exec(path)`) |
| Shell mở rộng & Gateway | `vishell`, `termsrv`, `uigw` | Shell tương tác trên `vifast-rt` + `.vidl`; `termsrv` server `term.vidl` thật; `uigw` hợp nhất Native + Web + Agent trong guest |

## 2. Giao thức IPC chuẩn (`.vidl`)

Nguồn sự thật nằm ở [`../../spec/protocols/`](../../spec/protocols/), biên dịch bởi `bin/vifast-idl` ra `lib/vifast-idl` (kiểm đồng bộ bằng `idl-gen-check` trong `vifast check`):

- `ns.vidl` — đăng ký/tra cứu dịch vụ tại `namesrv`
- `proc.vidl` — quản lý tiến trình (`spawn` 0-ABI đã đóng ở `KT-731`, `DM-01`; nợ còn lại là stub `proc.vidl`)
- `fs.vidl`, `blk.vidl`, `fsstat.vidl` — hệ thống tệp và thiết bị khối (`fs.vidl` có thêm `generation` chỉ đọc, `KT-843`/`DM-06`)
- `socket.vidl` — TCP/UDP: client (`open`, `connect`, `send`, `recv`, `poll`, `close`) + **`listen`/`accept`** (`KT-844b`, `DM-07`; spec là `socket.vidl`, không phải `net.vidl`)
- `term.vidl` — `put`/`get` văn bản + **`resize`/`get_size`** (`KT-841b`, `DM-04`; authority ở `termsrv`, `gpusrv` giữ lưới tĩnh 80×24)
- `meminfo.vidl` — thông số bộ nhớ

## 3. Kỷ luật driver U-mode

- Không đọc/ghi địa chỉ vật lý thô: chỉ mint `DmaRegion::map_from_cap` sau khi cả `Frame.Map` và `Frame.GetAddress` trả `Ok`.
- Ảnh ELF của driver/chương trình U-mode được quét `objdump` để bảo đảm **0 lệnh đặc quyền**.
- Mọi driver phải có host test trên `FakeBus` chạy trong `step_user_workspace` trước khi nối QEMU.
