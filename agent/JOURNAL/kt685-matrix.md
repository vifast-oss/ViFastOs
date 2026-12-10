<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-685 — ma trận `step_clippy_kernel`: nhật ký số đo

- Worktree `/private/tmp/vifast-wt/1`, nhánh `task/kt685-clippy-matrix`, base `671d47fe`.
- `CARGO_TARGET_DIR=/Users/mps/dvchd/ViFastOs/target-task/slot-1` (slot của task này).
- Không commit (stage `git add -A` chờ Lead); **không** chạy `gate --fast`/nightly/QEMU (Lead chạy T2).
- Máy đo: 12 nhân; 2 agent khác chạy nhẹ trong lúc đo (theo dặn của Lead).

Tệp log kèm: `step-clippy-kernel.log` (lượt chạy xanh nguyên văn, 49 lời gọi `cargo`),
`counts.log` (bản tóm tắt để report trích `scope=`).

## 1. Recon — runner THẬT build những tổ hợp nào

Lệnh đã dùng (không đoán từ tài liệu):

```bash
grep -rn -- "--features" test/boot/*.sh test/boot/lib/*.sh tools/*.sh bin/lib/*.sh
grep -n "build_suite\|SUITE=\|SOAK_FEATURES=\|KTEST_FEATURES=" test/boot/*.sh
sed -n '1,140p' kernel/vifast-kbin-riscv64/Cargo.toml      # đồ thị feature của crate ảnh
sed -n '10,60p'  kernel/vifast-plat-riscv64/Cargo.toml      # 7 nhãn feature của plat
sed -n '1,60p'   kernel/vifast-plat-aarch64/Cargo.toml      # core, ktest
sed -n '1,60p'   kernel/vifast-plat-x86_64/Cargo.toml       # core
```

| Nguồn build thật | Crate / target | `--features` |
|---|---|---|
| `ktest.sh` (`build_suite`, 9 dòng) | kbin-riscv64 / `riscv64gc-unknown-none-elf` | `ktest,suite-{base,guard,user,pager,proc,exec,ipc,irq,iommu}` |
| `iommu-user.sh` | kbin-riscv64 | `ktest,suite-iommu-user` |
| `product-riscv64.sh`, `vishell.sh`, `nvme.sh`, `persist-umode.sh`, `exec-budget.sh`, `bench-fs.sh` | kbin-riscv64 | `product-all` (+ `general-lookup` cho ELF U-mode, không phải feature của kbin) |
| `product-general.sh` | kbin-riscv64 | `product-general`, `product-general,blk-no-irq`, `product-general,net-no-irq` |
| `product-smp.sh` | kbin-riscv64 | `product-smp`, `product-smp,smp-single-hart` (ca âm, dòng 303) |
| `product-fault.sh` | kbin-riscv64 | `product-pager` |
| `rng.sh` / `input.sh` / `gpu.sh` | kbin-riscv64 | `product-rng` / `product-input` / `product-gpu` + `product-gpu-input` |
| `tools/bench-bkl.sh` | kbin-riscv64 | `bench-bkl` |
| `run.sh`, `soak.sh` (mặc định) | kbin-riscv64 | *(không feature)* |
| `product-riscv64.sh` (soak đĩa) / `nightly --soak --profile virtio-blk` | kbin-riscv64 | `product-shell,product-fs` |
| `run-aarch64.sh`, `product-aarch64.sh`, `soak-aarch64.sh`, `hardening-max.sh` | kbin-aarch64 / `aarch64-unknown-none` | *(không feature)*, `ktest`, `product-shell`, `product-shell,script-input` |
| `run-x86_64.sh`, `product-x86_64.sh`, `soak-x86_64.sh`, `gpu-x86_64.sh`, `hardening-max.sh` | kbin-x86_64 / `x86_64-unknown-none` | *(không feature)*, `ktest`, `product-shell`, `product-shell,script-input`, `uefi-entry` |

Ba điểm recon quyết định nội dung ma trận:

1. `ktest.sh` build **9** suite, `iommu-user.sh` build suite thứ **10** ⇒ KT-680 chỉ phủ
   `suite-base` là bỏ 9 biến thể (mỗi suite bật module ca riêng của nó).
2. `rng.sh`/`input.sh`/`gpu.sh` build **4** ảnh sản phẩm riêng (`product-{rng,input,gpu,gpu-input}`)
   — chúng **không** nằm trong `product-all` (mỗi ảnh đốt 6/6 khe `Untyped`), nên không thể thay
   bằng một lượt `product-all`.
3. `gpu-x86_64.sh` build `--features "ktest,$SUITE"` với `SUITE=shell` — nhưng `ktest` của
   kbin-x86_64 **đã** bật `shell` trong định nghĩa feature ⇒ trùng đúng tập feature, **không**
   phải tổ hợp thứ sáu (đo bằng `cargo metadata`/đồ thị feature, không suy đoán).

## 2. Ma trận sau KT-685

`step_clippy_kernel` (`bin/lib/steps_check.sh`) — **một** bước cổng, `CHECK_STEPS_EXPECTED` giữ
nguyên **53**; không `-A`, không `--release`, không `#[allow]` mới:

- **1** lượt host `--workspace --all-targets` (giữ nguyên từ KT-409), trừ 3 crate ảnh + plat-riscv64.
- **13** lượt `--lib` trên target thật: 3 lượt feature **mặc định** (riscv64/aarch64/x86_64) +
  **10** lượt theo nhãn: plat-riscv64 `ktest`, `user`, `fs`, `net`, `exec`, `iommu`,
  `profile-general`; plat-aarch64 `core`, `ktest`; plat-x86_64 `core`.
  `ktest` **không** đứng chung `profile-general` (`plat-riscv64/src/lib.rs:106` có
  `compile_error!` cho tổ hợp đó — `KT-449`).
- **35** lượt kbin `--no-deps` trên target thật: riscv64 **26** (11 cũ + 15 mới), aarch64 **4**,
  x86_64 **5**.

15 tổ hợp riscv64 thêm trong task này (đúng danh sách Lead giao, đã đối chiếu mục 1):
`ktest,suite-guard`, `ktest,suite-user`, `ktest,suite-pager`, `ktest,suite-proc`, `ktest,suite-exec`,
`ktest,suite-ipc`, `ktest,suite-irq`, `ktest,suite-iommu`, `ktest,suite-iommu-user`, `product-rng`,
`product-input`, `product-gpu`, `product-gpu-input`, `bench-bkl`, `product-smp,smp-single-hart`.

## 3. Lỗi `-D warnings` đo được **trước** khi vá

Probe từng tổ hợp mới (log tạm `/tmp/kt685/logs/`, `grep -c '^error'` — gồm cả dòng tổng kết
"could not compile"; số **item** = số dòng đó trừ 1 với mỗi log đỏ):

| Tổ hợp | `^error` | Nội dung |
|---|---:|---|
| `plat-riscv64 --features iommu` | 5 | `IOMMU_BAR_BASE`, `RNG_BAR_BASE`, `bar_in_mapped_leaf` (`dead_code` do chỉ test dùng) + `clippy::needless_match` (`iommu_bar.rs:32`) + dòng tổng kết |
| `plat-riscv64 --features user` | 15 | `PteFacts` thừa; `ranges_save`/`ranges_restore`/`snapshot_into` (chỉ `exec` gọi); `enter_loaded` (0 nơi gọi); `USER_KERNEL_CTX` (khai báo trùng); `CoreVm` (0 nơi đọc); 2 `redundant closure`; 3 `declare_interior_mutable_const`; 2 `needless_range_loop` |
| `plat-riscv64 --features exec` | 12 | như trên, trừ các item mà nhãn `exec` dùng thật (`ranges_*`, `snapshot_into`) |
| `plat-aarch64 --features ktest` | 5 | `k5cap::{FNV_OFFSET,FNV_PRIME,fnv,observe_hash}` — chỉ `syscall_env` (gate `core`) gọi |
| `kbin ktest,suite-exec` | 4 | `unused_mut` (`tf`), `useless_conversion` (`u64::from(u64)`), `needless mut ref` (`read_u64`) |
| `kbin ktest,suite-ipc` | 11 | 2 `unused imports`, 1 `unused const`, 2 `unused_variables`, 6 dòng `doc list item without indentation` |
| `kbin product-input` | 7 | 2 `unused import`, `run_device_srv` không còn nơi gọi, 3 helper `proc_irq` chỉ `product-net`/`product-fs` dùng |
| `kbin product-rng` | 2 | `unused import: crate::proc_abi::ep` |
| `kbin product-gpu-input` | 2 | `unused import: crate::proc_rt::run_device_srv` (ảnh gộp gọi qua `proc_gpu.rs`) |
| `kbin bench-bkl` | 2 | `let_and_return` (`bench_bkl.rs:285`) |
| 15 tổ hợp còn lại | 0 | — |

## 4. Vá (không đổi hành vi, không thêm `allow`)

- `kernel/vifast-plat-riscv64/src/iommu.rs` — `IOMMU_BAR_BASE`, `RNG_BAR_BASE`,
  `bar_in_mapped_leaf` **gate `#[cfg(test)]`** đúng như giao (đường thật đi qua
  `iommu_bar::select_bar_base` với cửa sổ runtime từ DTB — `KT-682`); `import
  PCI_MMIO_WINDOW_BASE` cũng `#[cfg(test)]` vì chỉ test còn dùng.
- `kernel/vifast-plat-riscv64/src/iommu_bar.rs` — `needless_match` ⇒ `base.checked_add(offset)`;
  cập nhật doc không còn liên kết intra-doc tới hằng `cfg(test)`.
- `kernel/vifast-plat-riscv64/src/user.rs` — `PteFacts` gate `#[cfg(feature = "ktest")]`;
  `ranges_save`/`ranges_restore` gate `#[cfg(feature = "exec")]`; **xoá** wrapper `enter_loaded`
  (0 nơi gọi ở mọi biến thể — `enter_loaded_with_root` là cửa duy nhất); **xoá** khai báo
  `extern static USER_KERNEL_CTX` trùng (`user_tls.rs` có khai báo riêng và là nơi duy nhất đọc;
  symbol vẫn do `global_asm!` định nghĩa).
- `kernel/vifast-plat-riscv64/src/user_ranges.rs` — `snapshot_into` gate `#[cfg(feature = "exec")]`.
- `kernel/vifast-plat-riscv64/src/user/mem.rs` — **xoá** alias `CoreVm` (0 nơi đọc).
- `kernel/vifast-plat-riscv64/src/user/preempt.rs` — `Reg::EMPTY` ⇒ `const fn empty()` (hết
  `declare_interior_mutable_const`, giữ nguyên giá trị khởi tạo); `init_perhart` duyệt theo
  phần tử thay vì chấm `REG[hart][slot]` (hết `needless_range_loop`).
- `kernel/vifast-plat-riscv64/src/user_run.rs` — `VspaceArm::EMPTY`, `VspaceApplied::EMPTY` ⇒
  `const fn empty()` cùng lý do.
- `kernel/vifast-plat-riscv64/src/init_pages.rs` — 2 `map_err(|e| LoadError::Obj(e))` ⇒
  `map_err(LoadError::Obj)`.
- `kernel/vifast-plat-riscv64/src/iommu.rs` — **R1**: bản đầu của task thêm `#[cfg(test)]` + chú thích
  làm tệp 1512 dòng > 1500 ⇒ bước `luật cấu trúc` của `check` **ĐỎ** (đúng luật, không nới). Đã nén
  doc của hai hằng test-only (giữ đủ ý "leaf 1"/"vì sao không leaf 0"/`KT-456b`) và chuyển
  `PCI_MMIO_WINDOW_BASE` thành `use` trong `mod tests` ⇒ tệp **1494** dòng (biên 6 dòng). Không
  item nào bị bỏ: 3 `#[cfg(test)]` + 3 test cũ vẫn chạy khi `cargo test` trên máy có ECAM.
- `kernel/vifast-plat-aarch64/src/lib.rs` — `mod k5cap` gate `all(feature = "ktest",
  feature = "core")`: `observe_hash` chỉ được `syscall_env` (gate `core`) gọi, nên lượt lint
  `--lib --features ktest` một mình thấy cả module là `dead_code`. Biến thể thật của runner
  (`vifast-kbin-aarch64/ktest`) luôn bật cả hai ⇒ mã sinh ra **không đổi**.
- `kernel/vifast-kbin-riscv64/src/bench_bkl.rs` — `measure_mask` trả biểu thức cuối, bỏ
  `let mask = …; mask`.
- `kernel/vifast-kbin-riscv64/src/ktest_exec.rs` — bỏ `u64::from(u64::from_le_bytes(…))`; `&mem`
  thay `&mut mem` cho `read_u64`; `let tf` (không `mut`) — `tf2` giữ `mut` vì có `&mut tf2`.
- `kernel/vifast-kbin-riscv64/src/ktest_ipc.rs` — bỏ `Rig`/`set_running` khỏi `use rig::…`;
  **xoá** `CS_SRV_DST_BUSY` (0 tham chiếu; ca âm "ô bận" chạy bằng `CS_EP`); bỏ binding
  `stop8`/`state_c8` (0 nơi đọc) nhưng **giữ** lời gọi `run_turn` (side effect đẩy client qua
  lượt U-mode); thụt 6 dòng doc của mục `10.` thêm một dấu cách (clippy `doc_lazy_continuation`).
- `kernel/vifast-kbin-riscv64/src/proc_input.rs`, `proc_rng.rs` — bỏ `use crate::proc_abi::ep;`
  (call site dùng đường đầy đủ `crate::proc_abi::ep::CTL`).
- `kernel/vifast-kbin-riscv64/src/proc_boot.rs` — import `run_device_srv` gate
  `any(product-rng, product-gpu)` (ảnh `product-input` chạy `run_device_srv_irq`; ảnh
  `product-gpu-input` gọi qua `proc_gpu.rs`).
- `kernel/vifast-kbin-riscv64/src/proc_rt.rs` — `run_device_srv` gate
  `any(product-rng, product-gpu, product-gpu-input)` (bỏ `product-input`: ảnh đó không có nơi gọi).
- `kernel/vifast-kbin-riscv64/src/proc_irq.rs` — `any_window`/`notification_of`/`deadline_signal`
  gate `any(product-fs, product-net)`: hai nơi gọi là `wait_device_irq` (cùng tệp, gate
  `any(fs,net)`) và `proc_netsrv`. Lượt thử đầu chỉ gate `product-net` ⇒ **ĐỎ ngay** ở tổ hợp cũ
  `product-shell,product-fs` (chỉ đóng `fs`); đây là lý do bắt buộc phải chạy lại **toàn bộ**
  ma trận chứ không chỉ 25 tổ hợp mới — ghi lại để người sau không lặp.

## 5. Thời gian đo

Lượt chạy lại (mọi tổ hợp đã có artefact, nhưng build script của crate ảnh rerun mỗi lần feature
đổi nên **không** có cache xuyên tổ hợp — đo 2 lần liên tiếp cho cùng một kết quả):

| Nhóm | Số lượt | Tổng giây cargo in ra |
|---|---:|---:|
| host `--workspace` | 1 | 0.09 |
| plat `--lib` (3 mặc định + 10 nhãn) | 13 | 24.34 |
| kbin riscv64 | 26 | 418.16 |
| kbin aarch64 | 4 | 22.70 |
| kbin x86_64 | 5 | 19.63 |
| **tổng** | **49** | **484.92** (wall 493.86 s ≈ 8 phút 14 giây) |

Ước lượng đóng góp: 20 tổ hợp **cũ** cộng lại 306.78 s; 25 tổ hợp **mới** 161.78 s ⇒ ma trận mới
nặng thêm ≈ 162 s. Nguồn chi phí là `build.rs` của crate ảnh (biên dịch lại toàn bộ ELF U-mode cho
mỗi tập feature; đổi feature ⇒ `CARGO_FEATURE_*` đổi ⇒ build script rerun, cargo không tái dùng
được giữa hai tổ hợp). Đo cô lập: cùng một tổ hợp chạy lặp = 1,5 s; đổi sang tổ hợp khác rồi quay
lại = 1,5 s (fingerprint còn), nhưng **chuỗi** 26 tổ hợp khác nhau thì mỗi lượt đều 1–35 s.

## 6. `./bin/vifast check` (T1)

- **Lượt 1** (cây trước khi sửa R1): **ĐỎ đúng 1 bước** — `luật cấu trúc`: `iommu.rs: 1512 dòng >
  1500`; mọi bước khác xanh (fmt, clippy host, workspace user, 84 bước còn lại), wall **483.8 s**,
  `TỔNG check` **482990 ms**. Đây là luật bắt đúng (không nới) — xem mục 4, gạch đầu dòng
  `iommu.rs` cho cách sửa bằng nén doc.
- **Lượt 2** (cây cuối, sau khi nén doc + stage): **PASS** — `v2 check: PASS`, 53 bước đăng ký
  khớp `CHECK_STEPS_EXPECTED`, wall **422.70 s** (≈ 7 phút 03 giây), `TỔNG check` **422333 ms**,
  trong đó `step_clippy_kernel` **376729 ms** (≈ 6 phút 17 giây). Log: `/tmp/kt685/check2.log`
  (không đưa vào repo — chỉ số liệu tổng hợp ở `counts.log`).
- Sau lượt 2 chỉ sửa **tài liệu** (journal + `counts.log` + một dòng trích trong report) và đã
  chạy lại hai cổng có thể thấy tệp `.md`/`.log`: `bash bin/vifast rules` PASS,
  `python3.12 tools/verify-numbers.py --law 1 --only agent/reports/KT-685-clippy-matrix.md` PASS,
  `bash -n bin/lib/steps_check.sh` OK. Mã nguồn **không** đổi sau lượt 2.

## 7. Nợ còn lại

- **Không lint `--release`** (runner build release). Tập lint không phụ thuộc profile; đo nhanh
  cho thấy cùng lỗi ở debug. Nếu cần chứng minh trên artefact phát hành thì chạy một lượt
  `cargo clippy --release` riêng cho vài tổ hợp đại diện (ngoài T1/T2) — đã ghi ở comment bước.
- **`product-fs` / `product-net` đơn lẻ** của kbin-riscv64 không phải build nào của runner (grep
  mục 1) nên không có lượt riêng; chúng vào cổng qua `product-all`/`product-general`, và helper
  `proc_irq` được gate `any(fs,net)` theo đúng hai nơi gọi.
- **`mut-*`** vẫn do `test/mutants.toml` phủ (đột biến trên bản sao cây), không phải ma trận này.
- **Chi phí cổng**: bước này là phần lớn thời gian `check`; nếu cần giảm, hướng đúng là chạy
  song song nhiều `CARGO_TARGET_DIR` con (như `step_user_workspace` đã làm) — chưa làm vì tăng
  dung lượng đĩa và dễ tranh CPU với các làn nền của `check`.
- `agent/reports/KT-685-clippy-matrix.md` chỉ trích số từ `counts.log` (luật `verify-numbers`);
  mọi số khác nằm trong nhật ký này.
