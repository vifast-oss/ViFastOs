# KT-684 — gỡ dep thừa + optional hoá dep theo suite (`task/kt684-deps` @ `d739709c`, worktree slot 1)

Host-only (không QEMU/gate/nightly). Staged, **chưa commit** (Lead commit). Báo cáo đầy đủ:
[`../reports/KT-684-dep-optional.md`](../reports/KT-684-dep-optional.md).

## Làm gì

1. `kernel/vifast-kbin-riscv64/Cargo.toml`: xoá dep `vifast-abi` (0 tham chiếu trong `src/`; U-mode
   vẫn link qua `Rlib` riêng của `build.rs:272`); `vifast-scenario` → `optional = true` +
   `"dep:vifast-scenario"` vào `suite-base`; `vifast-idl` → `optional = true` +
   `"dep:vifast-idl"` vào `suite-user`; `vifast-ring` **giữ** (dùng thật).
2. `kernel/Cargo.lock`: xoá **1** dòng `"vifast-abi",` (block `vifast-kbin-riscv64`) —
   `git diff --numstat` = `0	1`; không đổi version/source.
3. `bin/lib/steps_check.sh`: bỏ ` -A unused_crate_dependencies` ở **hai** lệnh clippy kbin; viết lại
   comment thành đính chính P2-3 (audit KT-677): cờ rustc đó **không** tắt được lint Cargo
   `cargo::unused_dependencies`.

## Đo được (exit 0 hết)

`cargo metadata --locked --offline` **0**; `cargo check -p vifast-kbin-riscv64` với `suite-base`,
`suite-user`, `product-shell`, `product-general`, `product-gpu-input` **0/0/0/0/0**; `bash -n
steps_check.sh` **0**; `cargo clippy … --features product-general -- -D warnings` **0** + **0** dòng
`unused dependency` (cũng 0 với `suite-base`/`suite-user`). `cargo tree` + `cargo check -v`
(`--extern vifast_scenario` / `--extern vifast_idl`) chứng minh optional dep bật đúng suite và
**không** vào `product-general`.

## Đính chính / cảnh báo

- **KT-680 §4 sai ở dòng x86_64 `:248` `vifast-ring`**: được dùng ở `comirq.rs:46`,
  `sched2b.rs:502,543`, `shellpath.rs:321,341` (gated `product-shell`/`ktest`/`shell`). Xoá ⇒ gãy
  3 đường. Riêng dòng riscv64 `:245` thì §4 viết đúng.
- **`-A unused_crate_dependencies` là no-op**: đo trên base, vẫn in 2 cảnh báo; Cargo tự truyền
  `--force-warn=unused_crate_dependencies` sau cờ người dùng.
- **`input-no-irq` không mồ côi**: `src/proc_input.rs:176` `#[cfg(not(feature = "input-no-irq"))]`
  gác mã thật (ca âm `KT-474`) nhưng **0** build path bật ⇒ feature tiềm ẩn; điều kiện "0 hit" của
  task không thoả ⇒ **giữ**, đề xuất Lead quyết (nối runner hoặc xoá feature + khối `cfg` cùng lúc).
- **Không "0 byte"**: `kernel/*/Cargo.toml` + `kernel/Cargo.lock` nằm trong build-inputs
  (`test/boot/build-rev.sh:58,77`), dấu vân tay đo được `inputs=fdbf356216bc3c8c dirty=1
  rev=d739709c898f` (641 tệp) ⇒ sau commit `inputs=` đổi ⇒ dòng `# build:` và sha256 ảnh đổi; không
  tái dùng bằng chứng KT-683 (sha `c25b0f0c…`).

## Tồn dư + bước Lead

x86_64 **mặc định** vẫn in `unused dependency vifast-ring` (exit 0, trước KT-684 cũng vậy) — nợ đồ
thị, task riêng. Lead: `check` → `gate --dev` → `gate --fast` (T2 bắt buộc), build lại ảnh + ghi
`# build:` mới; quyết 2 tồn dư ở trên.
