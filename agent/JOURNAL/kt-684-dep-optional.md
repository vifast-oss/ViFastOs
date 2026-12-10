<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-684 — gỡ dep thừa (`vifast-abi`) + optional hoá dep theo suite (`vifast-scenario`, `vifast-idl`), bỏ cờ `-A unused_crate_dependencies`

> Trạng thái: **HOST-ONLY** (không QEMU, không `./bin/vifast check|gate|nightly` — chỉ `cargo`).
> Worktree `/private/tmp/vifast-wt/1`, nhánh `task/kt684-deps`, base **`d739709c`**, toolchain
> **1.100.0** (`cargo 1.100.0 (3acc79c0c)`), `CARGO_TARGET_DIR=/Users/mps/dvchd/ViFastOs/target-task/slot-1`.
> Đã `git add -A`, **chưa commit** (hook `vifast-guard` chặn sub-agent — Lead commit).
> Mọi số dưới đây **đo thật** trên cây này; log đầy đủ ở `/tmp/kt684-*.log` (trích nguyên văn bên dưới).

## 1. Đã sửa (3 tệp mã; `git diff --stat -- kernel bin` = 3 files, +29 −15)

| Tệp | Dòng | Thay đổi |
|---|---|---|
| `kernel/vifast-kbin-riscv64/Cargo.toml` | `:240` | `vifast-scenario = { path = …, optional = true }` (trước: không optional) |
| " | `:30` | `suite-base = ["ktest", "dep:vifast-scenario"]` |
| " | `:252` | `vifast-idl = { path = …, optional = true }` |
| " | `:33` | `suite-user = ["ktest", "user", "dep:vifast-idl"]` |
| " | `:255` | `vifast-ring` **giữ nguyên** (không optional, không xoá) + comment đính chính |
| " | (cũ `:246`) | **xoá** dòng `vifast-abi = { path = "../../lib/vifast-abi" }`, để lại comment lý do |
| `kernel/Cargo.lock` | (cũ `:49`) | xoá **đúng 1** dòng `"vifast-abi",` trong block `name = "vifast-kbin-riscv64"` |
| `bin/lib/steps_check.sh` | `:177-187` | comment mới: đính chính cơ chế `-A unused_crate_dependencies` (P2-3 của audit KT-677) |
| " | `:218`, `:222` | **bỏ** ` -A unused_crate_dependencies` ở **cả hai** lệnh clippy kbin (nhánh `--features` + nhánh mặc định) ⇒ giờ `-- -D warnings` thuần |

Không thêm dep, không đổi version/source nào trong lock, không nới ngưỡng, không sửa `spec/`,
`docs/v1/`, `docs/QUYET-DINH-sau-review.md`, `agent/QUEUE.md`, `agent/DECISIONS.md`.

## 2. Grep tự kiểm (trước khi sửa, trên base)

| Dep | Bằng chứng | Kết luận |
|---|---|---|
| `vifast-abi` | `grep -rn vifast_abi kernel/vifast-kbin-riscv64/src/` ⇒ **0 dòng** | 0 tham chiếu ⇒ xoá; U-mode vẫn link qua `Rlib::new("vifast_abi", …)` của `build.rs:272` (không qua manifest) |
| `vifast-scenario` | chỉ `src/ktest_conf.rs:52,274,276`; module `#[cfg(feature = "suite-base")]` (`src/ktest.rs:28-30`) | optional + `suite-base` |
| `vifast-idl` | chỉ `src/ktest_ring.rs:6,577-582`; module `#[cfg(feature = "suite-user")]` (`src/ktest.rs:86-88`) | optional + `suite-user` |
| `vifast-ring` (riscv64) | `src/ktest_ring.rs:31,472,704,716,717` — dùng **thật** | **giữ** |
| `vifast-ring` (x86_64) | `comirq.rs:46`, `shellpath.rs:321,341`, `sched2b.rs:502,543` — dùng **thật** | **không chạm** (đính chính KT-680 §4, xem §5) |

## 3. Bằng chứng lệnh (exit code thật)

| # | Lệnh | Exit | Ghi chú |
|---|---|---:|---|
| 1 | `cargo metadata --manifest-path kernel/Cargo.toml --locked --offline` | **0** | lock khớp manifest sau khi sửa tay 1 dòng |
| 2 | `cargo check -p vifast-kbin-riscv64 --target riscv64gc-unknown-none-elf --features suite-base` | **0** | 1,59 s (trùng cache lượt trước) |
| 3 | … `--features suite-user` | **0** | 14,83 s |
| 4 | … `--features product-shell` | **0** | 13,22 s |
| 5 | … `--features product-general` | **0** | 27,04 s |
| 6 | … `--features product-gpu-input` | **0** | 17,56 s |
| 7 | `bash -n bin/lib/steps_check.sh` | **0** | |
| 8 | `cargo clippy … --features product-general -- -D warnings` (không còn `-A`) | **0** | 33,49 s; **0** dòng `unused dependency` |
| 9 | `cargo clippy … --features suite-base -- -D warnings` | **0** | 0 dòng `unused dependency` |
| 10 | `cargo clippy … --features suite-user -- -D warnings` | **0** | 0 dòng `unused dependency` |
| 11 | `git diff --numstat -- kernel/Cargo.lock` | — | `0	1` ⇒ **đúng 1 dòng bị xoá**, 0 dòng thêm |

Cả 5 lượt `check` ở #2–#6 đều **0** dòng `unused dep` trong log (`grep -ci`).

### 3.1 Optional dep bật/tắt đúng feature (`cargo tree`, `--edges normal`)

```
== suite-base  ==  ├── vifast-scenario v0.1.0 (…/lib/vifast-scenario)
== suite-user  ==  ├── vifast-idl v0.1.0 (…/lib/vifast-idl)
== product-general ==  (không có vifast-scenario, không có vifast-idl)
```
(`vifast-abi` vẫn xuất hiện dạng **transitive** `│   ├── vifast-abi …` ở cả 3 — tức gói vẫn ở
trong lock qua crate khác, đúng như dự kiến.)

### 3.2 `--extern` thật mà Cargo truyền cho rustc (`cargo check -v`)

```
suite-base  ⇒ bin vifast_kbin_ktest có --extern vifast_scenario=…   (module ktest_conf biên dịch thật)
suite-user  ⇒ --extern vifast_idl=…
product-general ⇒ --extern vifast_core --extern vifast_plat_common --extern vifast_plat_riscv64
                  --extern vifast_pte --extern vifast_ring --extern vifast_sync --extern vifast_traceformat
                  (KHÔNG có vifast_idl / vifast_scenario)
```
Đây là bằng chứng mạnh hơn `cargo tree`: `-v` cho thấy dòng rustc của **bin ktest**
(`--crate-name vifast_kbin_ktest`) và `--extern vifast_scenario`, nên "xanh" ở #2 không phải
kiểu xanh do bỏ qua target.

### 3.3 Baseline (chứng minh cờ `-A` là no-op) — đo **trước** khi sửa, cùng cây base

Lệnh đúng như vòng kbin của cổng trước KT-684, gồm cả cờ `-A`:

```
cargo clippy --manifest-path kernel/Cargo.toml -p vifast-kbin-riscv64 \
  --target riscv64gc-unknown-none-elf --no-deps --features product-general \
  -- -D warnings -A unused_crate_dependencies
→ warning: unused dependency `vifast-idl`       (Cargo.toml:244)
  warning: unused dependency `vifast-scenario`  (Cargo.toml:234)
  = note: `cargo::unused_dependencies` is set to `warn` by default
  warning: `vifast-kbin-riscv64` (manifest) generated 2 warnings
  EXIT=0
```
⇒ **cờ `-A unused_crate_dependencies` không tắt được cảnh báo**, đúng như đính chính P2-3 của
audit KT-677. Cơ chế: Cargo hiện thực lint `cargo::unused_dependencies` bằng cách tự truyền
`--force-warn=unused_crate_dependencies` cho rustc **sau** cờ của người dùng (thấy nguyên văn
trong `cargo check -v`: `… --force-warn=unused_crate_dependencies -C link-arg=…`), nên `-A` bị
ghi đè. Cách đúng là **xoá dep / optional hoá** (task này), không phải cờ.
Sau khi sửa (#8–#10): **0** dòng `unused dependency`.

## 4. Thay đổi này KHÔNG "0 byte" — cảnh báo về sha ảnh và tái dùng bằng chứng

`kernel/vifast-kbin-riscv64/Cargo.toml` và `kernel/Cargo.lock` **nằm trong chuỗi băm build-inputs**:
`test/boot/build-rev.sh:58` (`VBREV_INPUT_ROOTS="kernel lib user"`), `:77`
(`VBREV_INPUT_FILES="Cargo.toml Cargo.lock rust-toolchain.toml tools/repro-build.sh tools/rustc-canon.rs"`),
`:211-253`, ghép với `kernel/vifast-kbuild/src/identity.rs:238-249` (danh sách đầu vào của ảnh) và
in ra dòng `# build:` ở `identity.rs:159`.

- Dấu vân tay đo được trên cây này: `algo=kt134-v6 inputs=fdbf356216bc3c8c dirty=1 rev=d739709c898f`
  (641 tệp). `inputs=` tính trên **cây HEAD** (`git ls-tree HEAD`), `dirty` phản ánh cây bẩn.
- ⇒ **Sau khi Lead commit**, `inputs=` **đổi** ⇒ dòng `# build: algo=… inputs=…` trong chính ảnh
  đổi ⇒ **sha256 ảnh đổi**, dù `.text` có thể giống. Vì vậy:
  - **Không được tuyên bố "0 byte"** / "ảnh không đổi byte" cho thay đổi này.
  - **Không tái dùng** bằng chứng KT-683 (sha256 `c25b0f0c…`, `run-x86_64 47/47`) hay bất kỳ khoá
    đo cũ: khoá đầu vào (§6.3 AGENTS) đã đổi. Phải build lại ảnh + đo lại, và ghi lại `# build:`
    mới. Đây là **đổi danh tính ảnh**, không phải thay đổi "chỉ metadata".
  - Hiện `dirty=1` ⇒ *không* dùng dấu vân tay đo được ở trên như khoá đo; nó chỉ là bằng chứng
    rằng manifest/lock nằm trong chuỗi băm.

## 5. Đính chính báo cáo KT-680 §4 (và hai điểm của recon KT-684)

**(a) `KT-680` §4 liệt kê `kernel/vifast-kbin-x86_64/Cargo.toml:248` (`vifast-ring`) là "dep thừa"
và đề nghị "xoá ba dòng" — dòng đó SAI.** `vifast-ring` được dùng thật trên x86_64:
`src/comirq.rs:46` (`use vifast_ring::{Mem, Ring}`; module `main.rs:138` gated
`product-shell ∧ ¬ktest`), `src/sched2b.rs:502,543` (module `main.rs:182` gated `ktest`),
`src/shellpath.rs:321,341` (module `main.rs:188` gated `shell`). Xoá dòng này sẽ **gãy** cả ba
đường feature đó. Cargo chỉ báo "unused" cho **đơn vị biên dịch của tổ hợp feature đang build**
(mặc định `-` không bật `shell`/`ktest`/`product-shell`), không phải "không dùng ở mọi feature" —
báo cáo KT-680 suy diễn vượt quá phép đo của nó ở chỗ này. (Với `kernel/vifast-kbin-riscv64:245`
thì §4 viết đúng: "**được** dùng" — recon của task này gọi chung là "§4 sai" là hơi rộng; cái sai
đúng là dòng x86_64 + gợi ý xoá.)

**(b) `KT-680` §4 khẳng định cờ `-A unused_crate_dependencies` "chỉ hạ cảnh báo manifest xuống im
lặng" — SAI (đo ở §3.3).** Cờ đó là cờ **rustc**, còn cảnh báo là lint **Cargo manifest**
`cargo::unused_dependencies` mà Cargo tự `--force-warn`; cờ người dùng bị ghi đè ⇒ cờ là **no-op**.
Đã bỏ cờ (task này) và thay bằng sửa gốc (xoá dep / optional hoá). Đây chính là đính chính **P2-3**
của audit `KT-677`.

**(c) `input-no-irq = []` (`Cargo.toml:157`) KHÔNG mồ côi — giữ nguyên.** Grep toàn repo:
`src/proc_input.rs:176` có `#[cfg(not(feature = "input-no-irq"))]` bọc việc cấp cap `Notification`
(ca âm `KT-474`, comment `:175`), tức feature **đang gác mã thật**. Nó chỉ **không được build path
nào bật** (`grep -rn input-no-irq test/ bin/` ⇒ 0 hit) ⇒ là feature **tiềm ẩn**, không phải feature
chết. Xoá nó sẽ đổi ngữ nghĩa `cfg` của `proc_input` và làm rơi một ca âm đã ghi trong `QUEUE`
(`KT-474`). Điều kiện "0 hit thì xoá" của task **không thoả** ⇒ không xoá. Đề xuất Lead: hoặc
nối một runner ca âm dùng nó, hoặc xoá **feature + khối `cfg`** trong cùng một task (không xoá lẻ).

## 6. Tồn dư (đo được, chưa xử lý — trung thực)

`cargo check -p vifast-kbin-x86_64 --target x86_64-unknown-none` (mặc định, không feature) sau khi
bỏ cờ vẫn in `warning: unused dependency \`vifast-ring\`` — **exit 0**, và **trước** KT-684 cũng in
y hệt (cờ `-A` vốn no-op). Đây là cảnh báo Cargo-lint cho tổ hợp mặc định, **không phải lỗi** và
không chặn cổng. Không xử lý được nếu không đổi đồ thị (optional hoá `vifast-ring` theo
`shell`/`ktest`/`product-shell`) — ngoài phạm vi task, đề xuất task riêng nếu muốn log sạch 100 %.
Tương tự: 9 suite `suite-*` còn lại của riscv64 vẫn chưa vào cổng (nợ đã ghi ở KT-680, `KT-703`).

## 7. Chưa chạy (theo ràng buộc) + bước Lead

Không QEMU, không `./bin/vifast` (`check`/`gate`/`nightly`), không tạo/xoá worktree, không commit.
Đề xuất Lead:
1. `./bin/vifast check` (bước clippy kbin giờ **không** còn cờ `-A`; kỳ vọng xanh),
   rồi `gate --dev` (T1) và `gate --fast` (T2) trên ứng viên hợp nhất — thay đổi chạm đồ thị build
   của ảnh kernel ⇒ T2 bắt buộc theo `AGENTS` §6.1.
2. **Không** tái dùng bằng chứng ảnh cũ (KT-683) — build lại + ghi `# build:` mới (§4).
3. Quyết định 2 tồn dư: `input-no-irq` (§5c) và dòng warning `vifast-ring` x86_64 mặc định (§6).
