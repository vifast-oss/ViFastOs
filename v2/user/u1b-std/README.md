# `v2/user/u1b-std` — PoC PAL `std` cho U-mode (`KT-424c`, D2-274 R5)

Lớp **`sys::pal::vifast`** dựng theo hình dạng `std::sys`: thread/`Mutex`, clock, alloc,
fs (`fs.vidl`), stdout — **0 `unsafe`** ngoài shim đóng (`vifast_user_abi`/`vifast_rt` đã có
trong danh sách D2-17/D2-253). Crate là **member** của workspace `v2/user/Cargo.toml` từ commit
wiring của Lead (`33e91a29`); test/lint bằng `cargo … -p vifast-u1b-std` chạy từ `v2/user/`.

## API

| Module | Kiểu / hàm | Ghi chú |
|---|---|---|
| `sys::pal::vifast::thread` | `Mutex`, `KernelFutex`, `System`, `Futex`, `WaitOutcome` | `Mutex<u32>` trên `WaitAddr`(9)/`WakeAddr`(10); payload `u32` nằm trong `AtomicU32` (không `UnsafeCell`); `expected != 0` ⇒ kernel trả `InvalidArgument` (5) nên PAL coi là `WouldBlock`; chờ **bounded** `MAX_PARK_RETRIES=64` ⇒ `Deadlock` fail-closed (không có timeout kernel, D2-53 Q4). |
| | `KernelThreads`, `ThreadConfig`, `ThreadId` | `Tcb.Configure`(0) + `Tcb.Resume`(12) qua `Call`; extended params ghi vào **IPC buffer của caller** (`set_configure_params`); thiếu cap `Tcb`/`VSpace`/IPC-Frame ⇒ `NotSupported` **trước** khi gửi invocation. |
| | `Coop`, `CoopFutex`, `TaskCtx`, `CoopStep`, `CoopReport` | 2 "luồng" hợp tác trên **một** TCB: chạy thật trên ảnh hôm nay (không cần cap `Tcb`); `Coop::run` bounded `MAX_COOP_TURNS=128` ⇒ `Deadlock`. |
| `…::clock` | `ClockRead`, `Clock`, `Instant`, `Duration`, `ClockError` | `ClockRead`(11) → ns đơn điệu; `decode_reply` kiểm `err`; `Instant`/`Duration` bão hoà/có kiểm. |
| `…::alloc` | `Heap<S: PageSource>`, `HeapStats`, `AllocError`, `FrameArenaPages`, `PageArena`, `StaticPages`, `PAGE_SIZE` | `Heap` cấp khối trên `PageSource` (arena trang thật); `FrameArenaPages` nối `PageArena` ⇄ `FrameArena` (4 KiB, `check_accounting`); OOM/layout sai **nguyên tử**, đếm `ooms`. `PageSource`/`PageArena`/`StaticPages` là **bản PAL-local** của `vifast_user_abi::page` (xem mục dưới). Global allocator vẫn là `vifast_rt::BumpAlloc` (không thay). |
| `…::fs` | `Fs<I: Ipc>`, `KernelIpc`, `BufferCap`, `Ipc`, `Stat`, `FsError`, `mock::MockFs`, `wire` (stub) | 10 method `fs.vidl` (0..9) qua `vifast_idl::fs`: `encode_*`/`decode`/`decode_reply`; cap buffer trong send window (`set_send_caps`); reply `status \| value<<8`; path ≤ 24 B, `MAX_IO=4096`. `MockFs` = server loopback **trên dây thật** cho host test. |
| `…::stdout` | `print_line`, `print_raw`, `println_u1b!`, `print_u1b!`, `Console`, `ConsoleOut`, `Stdout<S>`, `Sink`, `Stats` | gom dòng có trần `LINE_CAP=512` (đầy thì xả, **không mất byte**), đếm `bytes`/`puts`. |

`use vifast_u1b_std::sys::pal::vifast as pal;` — `pal::thread::Mutex`, `pal::clock::ClockRead`, …

## Bằng chứng (T0 + QEMU)

| Hạng mục | Kết quả | Lệnh |
|---|---|---|
| Host test | **42 ca PASS** (39 lib + 3 tích hợp `tests/pal_public.rs`); build với `--cfg rt_alloc` thêm 2 ca đối chiếu shim (`hang_so_trang_khop_shim`, `hanh_vi_khop_shim_tung_buoc`) ⇒ 44 | `(cd v2/user && cargo test -p vifast-u1b-std)` |
| Clippy | 3 target bare (`riscv64gc/aarch64/x86_64-unknown-none`) **0 warning**, host tests 0 warning, bin 0 warning | `cargo clippy --manifest-path … --lib --target <t> -- -D warnings` |
| fmt / rules | `cargo fmt --check` PASS; `./v2/bin/v2 rules` PASS | — |
| ELF đặc quyền | `# objdump: … insns=2794 privileged=0` | `scripts/objdump-no-privileged.sh` |
| Chạy QEMU rv64 | **PASS** — log dưới đây | `scripts/run-demo-qemu.sh` |

Ảnh: `vifast-kbin-riscv64 --features product-all` (793 632 B) + `u1b-demo.elf` **16 736 B** (đã
`strip`, ≤ `shell::MAX_RUN_BYTES = 40 KiB`). QEMU 128 MiB, `-smp 1`, OpenSBI fw_dynamic, virtio-blk
(đĩa seed bằng `vifast-fsutil mkfs` + `put-file`), có `virtio-net` (điều kiện để ảnh cấp
`ram_untyped` 8 MiB cho FS U-mode).

```text
# u1b: pal up boot_abi=3 arch=riscv64
# u1b: caps tcb=10 cspace=20 ns=28 vspace=35 ram_untyped=36 irq_ctrl=37 ecam=38 mmio=39
# u1b: stdout write=ok bytes=22
# u1b: stdout ok bytes=32
# u1b: clock ns=3969408000
# u1b: alloc vec n=16 sum=376 string=11 heap used=254/8192
# u1b: fs wire=ok file=/u1b-demo.txt open=no_service (FsError::NoService)
# u1b: fs ipc=none (BootCapLayout v3 khong co o fs ep; fssrv chua noi IPC — Lead KT-424)
# u1b: mutex kernel_lock=4 value=4
# u1b: thread coop tasks=2 turns=2 waits=1 values=5,6 total=6
# u1b: done
```

`# product exec: path=/u1b-demo.elf src=fs bytes=16736 pid=1 tcb=11 … new_pages=8 check=1` và
`# product halt: shell_exit=0` nằm trong `/tmp/u1b-qemu/boot.log` (log đầy đủ của lần chạy).

### Ngân sách trang — vì sao bin "gầy" hơn host test

`MAX_MAPPINGS = 64`; shell + `fs_qemu` U-mode giữ **56** mapping trước `exec`; mỗi ảnh `run` cần
thêm ảnh + stack + IPC buffer ⇒ trần thực tế **6 trang ảnh**. Vì vậy `.text ≤ 2 trang` (7 842 B),
`.rodata` 1 trang, `.bss` 3 trang (arena 8 KiB + statics) = 6 trang. `format!` và `mock::MockFs`
(chỉ có nghĩa trên host) **không** vào bin; `Vec`/`String` vẫn qua global allocator thật. Vượt
trần ⇒ `# shell: run err=3` (`ERR_TOO_LARGE` là mã chung cho `ExecError::Load` — đo được, không
đoán: ảnh 7 trang in `mappings=56` rồi `err=3`; ảnh 2 trang cùng crate chạy `# u1b: min up/done`).

## Bản sao `page` trong crate (vì sao không re-export)

`v2/user/runtime/lib.rs` mở `pub mod page;` bằng `#[cfg(any(test, rt_alloc))]`; `rt_alloc` là
`--cfg` do `build.rs` của `vifast-kbin-*` truyền cho **ảnh** U-mode, không phải feature. Khi
`vifast-urt` được build làm **dependency** của crate này trong workspace `v2/user`
(`cargo test -p vifast-u1b-std` trên host, không có `RUSTFLAGS`), module đó **vắng** ⇒
`E0432: unresolved import vifast_user_abi::page`.

Thêm feature cho `vifast-urt` đã thử và **revert**: feature hợp nhất toàn workspace ⇒
`vifast-virtio-u` (`compile_error!` khi thiếu `--cfg rt_alloc`) nổ và `programs/u1a.rs` mất
`vifast_rt::BumpAlloc`/`heap_stats`.

Vì vậy `src/page.rs` giữ bản sao **tối thiểu, thuần an toàn (0 `unsafe`)** của `PageSource` +
`StaticPages` + `PageArena` + `PAGE_SIZE`, chép **nguyên logic** `new`/`alloc`/`fit`/`capacity`/
`state`/`alloc_pages` từ `v2/user/runtime/page.rs` (`KT-420`); bỏ `Frame`/`FramePages`/`restore`
(PAL không dùng). **Luật đồng bộ**: `runtime/page.rs` vẫn là nguồn sự thật cho ảnh U-mode — đổi
ngữ nghĩa các hàm được chép thì phải sửa **cả hai**. Hai ca **đối chiếu shim** (chỉ biên dịch khi
có `--cfg rt_alloc`): `hang_so_trang_khop_shim` bắt lệch `PAGE_SIZE`, `hanh_vi_khop_shim_tung_buoc`
so từng bước `(VA, page, cursor, pages, used, capacity, issued)` với module gốc trên cùng dãy
layout (cấp liền trang/sang trang/căn 4096/OOM/layout sai).

## Chưa xong / cần Lead nối

1. **`fs.vidl` server U-mode**: ảnh hôm nay chỉ có `fs_qemu` với giao thức `OP_*` legacy, không có
   endpoint FS trong `BootCapLayout v3`. Client `Fs` đã encode request thật nhưng `open` trả
   `NoService`. Cần `fssrv` nối IPC (KT-424) — **không** phải việc của crate này.
2. **Spawn luồng kernel thật**: ảnh chỉ cấp 3 cap self (`self_tcb`/`cspace`/`ns_ep`); thiếu cap
   `Tcb` cho luồng mới, `VSpace`, IPC Frame. `KernelThreads::spawn` trả `NotSupported` fail-closed
   (3 ca host). Cần ảnh cấp cap / API spawn ở kernel (KT-424) nếu muốn chạy thật.
3. **`WaitAddr` dùng shadow word của kernel**, không đọc user memory ⇒ chỉ futex kiểu doorbell
   (`expected=0`); có thể mất wake (lost wake). PAL đã bão hoà retry + fail-closed; muốn futex đúng
   nghĩa cần kernel đọc/ghi user word (D2-53 Q4).
4. **Global allocator**: vẫn `vifast_rt::BumpAlloc` (8 KiB); `Heap<PageSource>` là API PAL độc lập,
   chưa thay `#[global_allocator]` (thay cần `unsafe` — ngoài phạm vi 0-unsafe của task).
5. **Profile release của ảnh**: cargo **bỏ qua** `[profile.release]` của member (cảnh báo
   "profiles for the non root package will be ignored"), nên cấu hình `opt-level="z"`+LTO của ảnh
   PoC nằm trong `scripts/build-demo.sh` (`--config profile.release.…`), không ở `Cargo.toml`.
   Nếu Lead muốn `cargo build --release` trực tiếp cho ảnh đúng trần trang thì phải khai profile
   ở **workspace root** `v2/user/Cargo.toml` (ngoài phạm vi task này).

## Lệnh

```bash
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR=/tmp/u1b-target
cd v2/user
cargo test   -p vifast-u1b-std                    # host, KHÔNG cần RUSTFLAGS
cargo clippy -p vifast-u1b-std --all-targets -- -D warnings
bash u1b-std/scripts/build-demo.sh                # ELF + strip + objdump 0 đặc quyền
# ảnh sản phẩm (một lần, dùng target riêng của slot):
( cd v2/kernel && cargo build -p vifast-kbin-riscv64 --bin vifast-kbin-riscv64 \
    --target riscv64gc-unknown-none-elf --release --features product-all )
KERNEL_IMAGE=…/vifast-kbin-riscv64 bash v2/user/u1b-std/scripts/run-demo-qemu.sh
```

## Tệp

| Tệp | Vai trò |
|---|---|
| `Cargo.toml` | member workspace `v2/user` (**không** `[workspace]` lồng), `demo` feature kéo `vifast-rt`; profile release `opt-level=z`+LTO nằm trong `scripts/build-demo.sh` (cargo bỏ qua profile member) |
| `src/lib.rs` | gốc + `sys::pal::vifast` re-export + macro `println_u1b!`/`print_u1b!` |
| `src/thread.rs`, `src/clock.rs`, `src/alloc.rs`, `src/fs.rs`, `src/stdout.rs` | 5 module PAL + ca host |
| `src/page.rs` | **bản PAL-local** (rút gọn) của `vifast_user_abi::page`: `PageSource`/`StaticPages`/`PageArena` — vì module gốc gate `#[cfg(any(test, rt_alloc))]` (xem mục "Bản sao `page`") |
| `src/bin/u1b-demo.rs` | ứng dụng PoC chạy trên QEMU (log `# u1b:`) |
| `tests/pal_public.rs` | 3 ca tích hợp qua **đường dẫn công khai** `sys::pal::vifast` |
| `scripts/build-demo.sh` | build ELF rv64 + strip + kiểm 0 lệnh đặc quyền |
| `scripts/run-demo-qemu.sh` | seed đĩa + boot QEMU + gõ `run /u1b-demo.elf` + lọc log |
| `scripts/objdump-no-privileged.sh` | wrapper gọi probe chuẩn `v2/user/rt/tests/objdump-no-privileged.sh` |

## Giới hạn đã biết (ghi trong `lib.rs`)

- `Mutex` chỉ payload `u32` (không generic) — đủ cho PoC; mở generic cần `UnsafeCell` (unsafe).
- Không có `std::thread::spawn` thật trên ảnh (xem mục 2); `Coop` là đường chạy được.
- `fs` chỉ client + wire; server thật chưa nối (mục 1).
- `stdout` ghi qua `DebugPutStr`(12) — đồng bộ, không đệm kernel.
