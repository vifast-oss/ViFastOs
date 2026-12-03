# `KT-424b` (ViShell) + `KT-424c` (PoC PAL `std` U1b) — Đợt W10: đã merge vào `main`

## `KT-424b` — `v2/user/vishell/`
- Crate mới `#![forbid(unsafe_code)]`, 0 cấp phát trong lõi: `parse`/`parse_into`/`run`; trait `Vfs`/`Exec`/`Output`; `VsError` có `name()/line()/code()/is_parse()`.
- Lệnh ViScript: `echo`, `set`, `if/while` (`= != -eq -ne -lt -le -gt -ge`), `ls/cat/write/mkdir/rm/run`, `exit 0..255`, biến `$NAME`; trần fail-closed `MAX_STEPS=10_000`, `MAX_ITEMS=96`, `MAX_SCRIPT_BYTES=2048`.
- **38 host ca** (12 unit + 26 integration); QEMU thật trên `product-all` **28/28 TAP**: `# product exec: path=/vishell.elf … check=1` + `# vishell: up/script/…`; `exit 3` trả mã 3; lỗi `UnsetVariable` (65), `NotFound` (66); `run /hello.elf` từ trong vishell.
- Nợ: probe **không** link `vifast-rt` (con chỉ 1 trang stack + 56/64 mapping) → dùng thẳng shim `vifast-urt`; chưa dùng `.vidl`/namesrv (chờ `KT-424` nối fssrv IPC); path cố định `/vishell.vs`.

## `KT-424c` — `v2/user/u1b-std/`
- PAL `sys::pal::vifast`: `thread` (`Mutex`/`KernelFutex`/`KernelThreads`/`Coop`), `clock` (`ClockRead`), `alloc` (`Heap`+`FrameArenaPages`), `fs` (`fs.vidl` 10 method + `MockFs`), `stdout` (gom dòng 512 B, không mất byte).
- **42 host ca** (39 lib + 3 `pal_public`); QEMU rv `u1b-demo` **2 trang** (16 736 B, `privileged=0`): `# u1b: pal up boot_abi=3`, `stdout ok`, `clock ns`, `alloc vec n=16 sum=376`, `mutex kernel_lock=4`, `thread coop tasks=2 turns=2`, `# u1b: done`.
- Tích hợp workspace (phiên 2): bỏ `[workspace]` sót; `page.rs` **PAL-local** 289 dòng (0 unsafe) thay module `vifast-urt` bị gate `rt_alloc`; `wake(`→`wake_addr` (luật `E_STRICT_TEST_ONLY_WAKE`); `assert_eq!` thay `let _ = try_acquire()`. Cổng `v2 check` nay chạy host test **cả 2 crate** (`steps_check.sh`).
- Nợ: `fs.vidl` server chưa nối (ảnh chỉ có `fs_qemu` `OP_*`; `BootCapLayout v3` không có ô FS endpoint) → `NoService`; `spawn` luồng kernel cần cap `Tcb`/`VSpace`/IPC-Frame (ảnh chỉ cấp 3 cap self) → `NotSupported` fail-closed, demo dùng `Coop`.

## Cổng
- `v2 check` PASS (51 bước); **T1 PASS 793 s**; **T2 PASS 82/82 failed=0** (14 m 19 s).
