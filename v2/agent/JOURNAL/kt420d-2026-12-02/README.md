# `KT-420d` (W8h-1) — `MmioRegion`/`DmaBuf` an toàn + `PageSource` từ `Frame` thật — 2026-12-02

Nhánh `task/kt420d` (slot 2) từ `c54a7fb9`; commit `1ea2f784` (+ Merge `main` `3155c478`); **T1 PASS 874 s**
(02:14:58–02:29:30 JST); merge `--no-ff` `main` **`4cbe520f`**.

## Nội dung
- `v2/user/runtime/mmio.rs` (453): `MmioRegion` `#![forbid(unsafe_code)]`, kiểm biên/căn lề (`Alignment`/
  `InvalidArgument`), `checked_va`, backend `VolatileBus`.
- `v2/user/runtime/dma.rs` (464): `DmaBuf` **không `Copy`/`Clone`**; `from_raw_parts(_mut)` **chỉ trong tệp**
  (allowlist `D2-17`) với **4 rào chắn**: (a) `len ≤ cap`, (b) chống tràn `va+len`/`iova+len` **trước** `unsafe`,
  (c) `// SAFETY:` từng lời gọi (8 primitive volatile), (d) test `objdump` **0 lệnh đặc quyền** (`D2-101`;
  `insns=2783 privileged=0`); `sync_for_*` fence `SeqCst`; nợ `HW1` cache non-coherent `a64` (comment, không `cfg`).
- `v2/user/runtime/page.rs` (+493): `PageSource.alloc_pages(n)` required, `Frame`/`FramePages<N>` (liền trong
  một khung, `restore`), `source_tag`/`frames_total`; `runtime/lib.rs` arena `align(4096)` + `FramePages<2>`,
  **`HEAP_BYTES=8192` giữ nguyên**; `rt/lib.rs` `entry()` in `# u1a: heap src=frame frames=2`.
- Bằng chứng: `hello.elf` (không `rt_alloc`) **byte-identical** baseline (`sha a8329a08…`); `u1a.elf` đổi có chủ đích;
  script `v2/user/rt/tests/objdump-no-privileged.sh` + `--selftest` (`dirty=4 clean=0`).
- Test: `vifast-urt` **40 PASS** (page 23 = 14+9, mmio 9, dma 6, heap 2); `rustc --test` độc lập 3 tệp PASS;
  3 target build + clippy `-D warnings` EXIT=0; fmt/rules/check-test-teeth PASS.

## Lead nối cổng (commit `7d226848`)
`v2/bin/lib/steps_check.sh`: chạy `rustc --test` `mmio.rs`/`dma.rs` + `objdump-no-privileged.sh --selftest`
(vá `check-selftest-wiring` KT-134). Khi merge: thêm `pv_need` cho `^# u1a: heap src=frame frames=2$` trong
`product-riscv64.sh` — **chưa làm** (chờ commit harness của `KT-419` để tránh xung đột).
