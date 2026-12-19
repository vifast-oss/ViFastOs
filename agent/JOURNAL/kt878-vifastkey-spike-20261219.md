# KT-878 — Spike ViFastKey `vfk-core`/`vi-syllable` `no_std` cho guest (2026-12-19)

Trạng thái: **SPIKE XONG — build `no_std` và conformance đạt, NHƯNG bản stock không lắp vào guest
hiện tại được: code+rodata+bss/eh_frame tăng ≈47 trang/ảnh 4K trên riscv64 (termsrv_desktop đã ở
85/96 trang theo KT-846b), heap lazy của `vi-syllable` cần ≥112 KiB trên bộ cấp phát free-list
64 KiB của desktop (đã OOM ngay lần gọi đầu).** Chưa tích hợp UI, chưa thêm dependency sản phẩm,
chưa sửa upstream, chưa commit/push.

Nhãn: **[V1:ĐO]** = đo trong spike này (lệnh + log trong `agent/JOURNAL/kt878-spike/evidence/`);
**[TK]** = hằng số/ngân sách thiết kế; **[V1:CODE]** = trích code. Worktree `wt-kt878`, nhánh
`task/kt878`, base `40b6417b`; upstream ViFastKey chỉ đọc (`git status` sạch trước/sau).

## 1. Tóm tắt kết quả

- **Nguồn/giấy phép**: ViFastKey local HEAD `35d03246d99a794ac5272fd56f690675bac784e5` (nhánh
  `main`, `v0.1.2-26-g35d0324`, workspace version `0.1.3`); `vfk-core` + `vi-syllable` là
  `MIT OR Apache-2.0`. Chưa có trên crates.io (cả hai trả 404), git dependency bị `deny.toml`
  cấm (`allow-git = []`) ⇒ muốn dùng phải **vendor/path có pin** hoặc upstream publish.
  Local HEAD đang **đi trước remote HEAD 4 commit** (`d6a95c2…`), cần chốt pin và push/tag trước
  khi vendor.
- **Build `no_std`**: `default-features = false` cho cả hai crate, Rust `1.100.0`, xanh
  `-D warnings` cho cả 3 target guest (`riscv64gc-unknown-none-elf`, `aarch64-unknown-none`,
  `x86_64-unknown-none`). Graph no_std chỉ còn `vfk-core`, `vi-syllable`, `arrayvec`,
  `unicode-normalization`, `tinyvec`, `spin` — không std/serde/charset/emoji/FFI/macro/candidate.
  Vẫn cần `alloc` + `GlobalAlloc` và atomics (`spin::Once`).
- **Conformance**: 10.404/10.404 vector Telex+VNI của `conformance/core.jsonl` đạt qua cả
  `transform_str` và `Composer` (host, engine build `no_std`) **[V1:ĐO]**; test upstream
  `--no-default-features` xanh (vfk-core 2+1+8+2 test; vi-syllable 4+6 test).
- **Code size (riscv64, rlib `opt-level=z` + ELF cuối `opt-level=1`, `panic=abort`)**: ELF có
  engine so với baseline cùng harness: `.text` +58.662 B, `.rodata` +131.892 B, `.eh_frame`
  +1.880 B, `.bss` +240 B — **tổng ≈192.674 B ≈ 47,0 trang 4K** **[V1:ĐO]**. `unicode-normalization`
  một mình giữ 152.929 B `.rodata` + 2.930 B `.text` trong rlib. Không thể thêm vào
  `termsrv_desktop.elf` đang ở 77 trang PT_LOAD + 7 stack + 1 IPC = 85/96 **[TK]**.
- **Heap**: lần gọi engine đầu tiên (không phải kết quả trả về) dựng bảng `Once<Tables>` của
  `vi-syllable` bằng `BTreeSet`/`BTreeMap<String>`: **32.124 B live** (yêu cầu; 4.008 lần cấp phát,
  306.916 B cấp trong lần đầu) và **không bao giờ giải phóng** (static `Once`) **[V1:ĐO]**. Chạy
  trên allocator free-list thật của desktop (`user/runtime/freelist.rs`, 64 KiB): riêng lần gọi
  đầu đã `used=52.664` B, **20 lần cấp phát thất bại** (harness spill 5.600 B), `largest_free=288`
  B; hết workload 53 lần thất bại. 64 KiB không đủ; 112 KiB là dung lượng nhỏ nhất đã thử cho 0
  lần thất bại; 96 KiB vẫn đỏ ở `Composer` 24 phím **[V1:ĐO]**.
- **Stack**: `.stack_sizes` riscv64 lớn nhất một khung 4.144 B (sort trong lúc dựng bảng lazy init);
  stack painting host aarch64: cold ~7.328 B, warm ~2.2–2.5 KiB **[V1:ĐO]**. termsrv stack 7
  trang = 28.672 B **[TK]**; có thể chứa nhưng phải đo trên guest (chưa phải blocker chính).
- **Kết luận/khuyến nghị**: **không tích hợp bản stock vào `termsrv_desktop`** (hoặc process
  nào dùng heap 64 KiB / ảnh gần trần 96 trang). Cần quyết định hướng trước khi mở KT-880:
  (A) sửa upstream để có profile `no_std` gọn (bỏ/feature-gate `unicode-normalization`, bỏ bảng
  BTree lazy 32 KiB, giảm `WordState`/`Composer`), rồi đo lại; (B) tách IME service/process riêng
  với heap lớn + code host riêng (cần ngân sách trang/proc/DM); (C) engine tối giản trong cây
  kèm conformance từ ViFastKey (fork — cần duyệt rõ). KT-879 (protocol) có thể tiếp tục độc lập
  với lựa chọn engine.

## 2. Nguồn, commit, giấy phép

| Mục | Giá trị |
|---|---|
| Repo nguồn | `/Users/mps/dvchd/ViFastKey` (remote `https://github.com/vifast-oss/ViFastKey.git`) |
| Nhánh/HEAD local | `main` / `35d03246d99a794ac5272fd56f690675bac784e5` |
| Mô tả | `git describe` = `v0.1.2-26-g35d0324`; tags local `v0.1.0`, `v0.1.2`; `Cargo.toml` workspace version `0.1.3` |
| Remote HEAD lúc đo | `d6a95c2d1d13c72e83c6091e1e4baeee92083f02` — local **ahead 4 commit** (4 commit web/macOS 0.1.3 chưa đẩy) |
| License | `MIT OR Apache-2.0` (`rust/Cargo.toml`), `LICENSE-MIT` + `LICENSE-APACHE` ở gốc repo; copyright "ViFastKey contributors" |
| Rust version crates | `rust-version = 1.89`; edition 2021 |
| Crate đo | `vfk-core 0.1.3` (`crates/vfk-core`), `vi-syllable 0.1.3` (`crates/vi-syllable`) |
| crates.io | `vfk-core`: HTTP 404; `vi-syllable`: HTTP 404 (bằng chứng `evidence/crates-io.txt`) |
| Upstream status | 0 file thay đổi trước/sau build/test (chỉ đọc; `CARGO_TARGET_DIR` ra `/tmp`) |

Dependency của subset `no_std` (từ `cargo tree -p kt878-guest`, xem `evidence/environment.txt`):

```
kt878-guest v0.0.0
├── vfk-core v0.1.3 (path)
│   ├── arrayvec v0.7.8
│   ├── unicode-normalization v0.1.26
│   │   └── tinyvec v1.13.3
│   └── vi-syllable v0.1.3 (path)
│       ├── spin v0.12.3
│       └── unicode-normalization v0.1.26 (*)
└── vi-syllable v0.1.3 (path)
```

License các dependency (cargo metadata, `evidence/environment.txt`):

| Crate | License | Trong allowlist `deny.toml`? |
|---|---|---|
| `vfk-core`, `vi-syllable` | `MIT OR Apache-2.0` | Có |
| `arrayvec 0.7.8` | `MIT OR Apache-2.0` | Có |
| `unicode-normalization 0.1.26` | `(MIT OR Apache-2.0) AND Unicode-3.0` | Có (cả 3 nhánh đều trong allowlist) |
| `tinyvec 1.13.3` | `Zlib OR Apache-2.0 OR MIT` | Có |
| `spin 0.12.3` | `MIT` | Có |

- `vfk-core` bật `default = ["std","charset","emoji"]`; `vi-syllable` bật `default = ["std"]`.
  Spike dùng `default-features = false`: không `serde_json`, không `charset`/`emoji`, không
  `serde`, không `std`. Các crate `vfk-engine`, `vfk-ffi`, `vfk-config`, adapter, charset/emoji,
  macro/gợi ý/candidate **không** nằm trong graph.
- Cả hai crate có `#![cfg_attr(not(feature = "std"), no_std)]` và `extern crate alloc`; cần
  allocator toàn cục và target có atomics (`spin::Once` dùng `once`). Guest `riscv64gc` có A
  extension; cả 3 target guest biên dịch được.
- Ghi chú giấy phép khi vendor: phải kèm `LICENSE-MIT`/`LICENSE-APACHE` của ViFastKey và license
  của 4 crate trên; `THIRD_PARTY_NOTICES.md` của ViFastKey ghi `bamboo-core` (MIT) cho bảng mã
  charset — charset tắt nên không dùng, nhưng vẫn nên chép notice nếu vendor cả file.
- **Nguồn/allowlist**: `deny.toml` của ViFastOs cấm git dependency (`allow-git = []`), và hai
  crate chưa có trên crates.io ⇒ đường hợp lệ là **vendor/path có pin** (hoặc upstream publish
  lên crates.io rồi chờ allowlist/registry). Lưu ý `user/Cargo.lock` hiện có 0 dependency registry;
  `tools/check-licenses.py`/`THIRD-PARTY.md` chỉ đọc `cargo metadata` của workspace gốc, nên crate
  ngoài thêm vào `user/` hoặc vendor dưới `agent/` sẽ **không** tự được kiểm license/ghi
  THIRD-PARTY — cần quyết định bổ sung check hoặc đưa vào workspace gốc.

## 3. Toolchain guest và cấu hình build

- Toolchain ghim của repo: Rust `1.100.0` (**[V1:CODE]** `rust-toolchain.toml`, `kernel/rust-toolchain.toml`,
  `Cargo.toml`); các target `x86_64-unknown-none`, `aarch64-unknown-none`,
  `riscv64gc-unknown-none-elf` đều đã cài trong toolchain `1.100.0`.
- Môi trường đo: macOS arm64, `rustc 1.100.0 (0ef1bc386 2026-11-09)`, `cargo 1.100.0
  (3acc79c0c 2026-11-05)` (`evidence/environment.txt`).
- Ảnh U-mode của ViFastOs không build qua Cargo: `kernel/vifast-kbuild/src/compile.rs` gọi `$RUSTC`
  trực tiếp cho từng rlib (`--crate-type rlib`, `-C panic=abort`, `-C opt-level=1`, `-D warnings`
  với `compile_rlib`; build desktop dùng rlib `opt-level=z`, `codegen-units=1`, `embed-bitcode=yes`
  và ELF cuối `opt-level=1`, `strip=symbols`, `--gc-sections`). Vì vậy nếu tích hợp upstream phải
  thêm chuỗi rlib cho `vfk-core`, `vi-syllable` và các dependency vào chuỗi rlib của các
  `build.rs` (và `build_desktop.rs` cho `termsrv_desktop`) — không chỉ thêm path dependency Cargo —
  hoặc vendor thành một crate/cây nguồn tự chứa.
- Không thấy `-C lto` trong `compile_user_elf`; phép đo size dưới đây dùng đúng tinh thần đó
  (rlib `opt-level=z`, ELF cuối `opt-level=1`, `panic=abort`, không LTO).

Kiểm build `no_std` (lệnh trong `evidence/warnings-check.log`):

```
$ RUSTFLAGS='-D warnings' ... cargo +1.100.0 check --locked --offline \
    -p vfk-core --no-default-features --lib --target <riscv64gc-unknown-none-elf|aarch64-unknown-none|x86_64-unknown-none>
    Finished `dev` profile [unoptimized + debuginfo] target(s) ...   (cả 3 target xanh)
```

Build/link thử harness `no_std` cho guest: `kt878-guest` (dùng `Composer` + `transform_str` + `diff`
với `TELEX`/`VNI`) link thành công cho cả `riscv64gc-unknown-none-elf`, `aarch64-unknown-none`,
`x86_64-unknown-none` (xem README của spike; đo size chi tiết ở §5.3). Đây là build static, chưa
chạy trên QEMU.

## 4. Mã spike và cách tái lập

Mã nằm trong [`agent/JOURNAL/kt878-spike/`](kt878-spike/README.md) (workspace Cargo **riêng**,
path dependency tương đối tới `../../../../ViFastKey/rust/crates/...`; không phải thành viên
workspace sản phẩm, không đụng `Cargo.toml` sản phẩm). Gồm:

- `host` — binary std chạy trên host, engine build `no_std`; counting allocator + conformance
  (`transform_str` và `Composer`) + stack painting + các mode `--tables-only`, `--no-spell`, `--stack`.
- `guest` / `baseline` — binary `#![no_std]` cho guest target, gọi API tối thiểu; `baseline` cùng
  harness nhưng không gọi engine; khác biệt ELF = chi phí engine.
- `allocsim` — chạy engine trên **`user/runtime/freelist.rs` thật** của worktree, arena mô phỏng
  (mặc định 64 KiB; `KT878_HEAP_CAP` đặt 4 KiB..256 KiB), in `used/high_water/blocks/FAILS`; khi
  hết arena harness spill ra `System` và đếm `FAILS` (guest thật thì fail-closed `Exit(95)`).
- `evidence/` — log tái lập các số dưới đây: `environment.txt`, `upstream-tests.log`,
  `warnings-check.log`, `host-run.log`, `host-extra.log`, `allocsim-sweep.log`,
  `allocsim-64k-full.log`, `allocsim-sims.log`, `size.txt`, `stack-sizes-engine.txt`, `crates-io.txt`.
- Không chạy T2/QEMU; không sửa `agent/QUEUE.md`/`DECISIONS.md`/`STATE.md` (việc của lead/Agent 0).

## 5. Kết quả

### 5.1. Conformance và test upstream

Test upstream với Rust `1.100.0`, `CARGO_TARGET_DIR` ngoài repo (upstream `git status` vẫn 0 file;
`evidence/upstream-tests.log`):

```
$ cargo +1.100.0 test --locked --offline -p vfk-core --no-default-features
test result: ok. 2 passed ...   (unittests src/lib.rs)
test result: ok. 1 passed ...   (tests/conformance.rs)
test result: ok. 8 passed ...   (tests/golden.rs)
test result: ok. 2 passed ...   (tests/viqr.rs)
$ cargo +1.100.0 test --locked --offline -p vi-syllable --no-default-features
test result: ok. 4 passed ...   (unittests src/lib.rs)
test result: ok. 6 passed ...   (tests/syllable.rs)
```

(cũng đã chạy bản default-features của hai crate: xanh, `vfk-core` 7+1+8+2, `vi-syllable` 4+6 —
cùng log.)

Harness host (crate engine build `no_std`, binary harness dùng std; `evidence/host-run.log`):

```
$ target/aarch64-apple-darwin/release/kt878-host ../../../../ViFastKey/rust/conformance/core.jsonl
engine crates: vfk-core + vi-syllable (default-features = false, Rust 1.100.0)
...
vectors=10404 max_keys_chars=13 max_result_chars=13
transform_str: pass=10404 fail=0
Composer     : pass=10404 fail=0
peak heap delta over table_base (both paths, engine allocations only): 5780 bytes
elapsed=314.456375ms
```

- 10.404 vector là phần `telex` (5.252) + `vni` (5.152) của `conformance/core.jsonl`; tổng file
  gồm 13.345 dòng, phần còn lại là `simple_telex` (1.471) + `viqr` (1.470) — ngoài phạm vi v0.1.
- Vector dài nhất 13 ký tự; chế độ `final=false` (1.708) và `final=true` (8.696) đều có. Mọi tổ hợp
  option trong `core.jsonl` (tone_style, spell_check, w_as_u, bracket_keys, quick_telex,
  allow_coda_k) đều được chạy.
- Đây là kiểm **chức năng** trên host cho cấu hình `no_std`; chưa phải đo trên QEMU/guest.

### 5.2. API tối thiểu cần dùng cho IME

Từ mã guest harness và UEFI editor của ViFastKey (chỉ đọc), subset cần cho Telex/VNI tối thiểu:

- `vfk_core::{TELEX, VNI, InputMethodSpec, TransformOptions, ToneStyle, TransformResult, Status}`.
- `Composer::new(&'static InputMethodSpec, TransformOptions)`; `push(char)`; `pop()` (xoá phím thô
  cuối); `raw() -> &[char]`; `result(is_final: bool) -> TransformResult`; `with_raw(...)`.
- `transform_str(keys, im, opts, is_final)` (một lần, tiện cho test/snapshot).
- `diff(old, new) -> Edit { delete_before: usize, insert: String }` để sinh replace/preedit.
- `TransformResult { text: String, restored: bool, status: Status, rendered: String }`:
  `result(false)` = preedit; `result(true)` = chốt từ (khôi phục từ dở dang theo chính tả);
  `restored=true` khi trả lại phím thô; `rendered` cho ca gõ đôi phím thanh liền kề (ViFFa).
- **Đơn vị là Unicode scalar (`char`), không phải byte**: `delete_before` và mọi chỉ số đều tính
  theo `char`; giao thức IME (KT-879) phải thống nhất đơn vị này.
- `MAX_RAW = 24`; `result()` khi raw > 24 trả raw nguyên trạng (status Invalid). `Composer::push`
  vẫn đẩy `raw` vượt 24 (Vec<char> tăng mãi), chỉ `states` ngừng sau 24 → **IME phải chặn/commit
  ở biên từ**; harness 100 phím cho `raw_len=100, result_len=100` (`evidence/host-run.log`, edge cases).
- `spell_check=false` **không** tránh được khởi tạo bảng: cold call với `spell_check=false` vẫn
  `live_delta=32.132` (gồm kết quả 8 B) và bảng 32.124 B **[V1:ĐO]** (`host-extra.log`).
- Kích thước cấu trúc (host aarch64): `Composer=64 B`, `WordState=312 B`, `Letter=8 B`,
  `TransformResult=56 B`, `TransformOptions=6 B`; `Composer::new` cấp 412 B (2 lần cấp phát) và
  mỗi `push` clone thêm một `WordState` (capacity `Vec` tăng gấp đôi; tới 32 trạng thái cho 24
  phím) **[V1:ĐO]**.

### 5.3. Code size

Đo trên ELF guest riscv64 build như mục 3; `llvm-size -A` từng rlib (`evidence/size.txt`):

```
vfk-core:            text=18270  rodata=3313
vi-syllable:         text=31414  rodata=5279  bss=176
unicode-normalization: text=2930 rodata=152929
arrayvec:            text=22     rodata=47
spin:                text=18
tinyvec:             (rỗng)
```

Từng rlib trước khi linker GC: engine + dependency = 21.583 + 36.869 + 155.859 + 69 + 18 =
214.398 B; riêng `unicode-normalization` chiếm 155.859 B (72,7%) và chủ yếu là `.rodata` bảng
Unicode. Trong các dependency: `spin` chỉ 18 B text, `tinyvec`/`arrayvec` gần như chỉ inline.

ELF hoàn chỉnh so với baseline cùng harness (cùng `allocator` 64 KiB trong `.bss`, `strip` sau
khi đo file):

```
kt878-guest    {'bss': 65792, 'eh_frame': 2456, 'other': 270, 'rodata': 132372, 'text': 61306}
kt878-baseline {'bss': 65552, 'eh_frame': 576,  'other': 270, 'rodata': 480,    'text': 2644}
engine.strip 197168 B; baseline.strip 4728 B
```

Suy ra phần engine + dependency thêm vào ảnh riscv64: `.text` +58.662 B, `.rodata` +131.892 B,
`.eh_frame` +1.880 B, `.bss` +240 B → **192.674 B ≈ 47,0 trang 4K** (file stripped +192.440 B).
Các target khác (cùng profile): aarch64 `.text` +72.436, `.rodata` +131.524, `.eh_frame` +17.832,
`.eh_frame_hdr` +5.528, `.bss` +240 → tổng 227.560 B (~55,6 trang); x86_64 `.text` +70.528,
`.rodata` +125.780, `.bss` +240 → 196.548 B (~48,0 trang).

Đối chiếu trần ảnh: **[V1:CODE]** `kernel/vifast-plat-riscv64/src/init_pages.rs` đặt
`MAX_INIT_PAGES = 96` (96 trang cho **một chương trình U-mode**); nhật ký
`agent/JOURNAL/kt846b-guest-ws-20261218.md` ghi `termsrv_desktop.elf` 246.112 B, **77 trang 4K
theo PT_LOAD** + stack 7 trang + IPC 1 trang = **85/96**. KT-862 sau đó đổi allocator runtime
(không có số trang mới trong nhật ký); dù dùng mốc thấp hơn 77+8 trang, cộng ~47 trang vẫn vượt
96. **Không nới `MAX_INIT_PAGES`** là hướng đã chốt trong các nhật ký U4; muốn nới phải có
quyết định riêng. Ngay cả nếu tách IME thành chương trình riêng, code ~47 trang + heap ≥112 KiB
(28 trang) + stack + IPC đã ~80 trang, rất gần trần 96 (chưa kể runtime/static khác; phải đo lại
khi có ELF thật) — xem §7.

### 5.4. Heap

#### 5.4.1. Counting allocator host (byte yêu cầu, engine build `no_std`)

Từ `evidence/host-run.log` và `host-extra.log`:

```
== cold start: first engine call (spell_check=default=true) ==
  transform_str("a") -> len=1 allocs=4005 bytes=305063 live_after_delta=32124 peak_delta=32732
  -> persistent live bytes after first call ...: 32124

$ .../kt878-host --tables-only
vi_syllable::check("a",0) -> Valid; allocs=4008 bytes=306916 live_delta=32124 peak_delta=32700

$ .../kt878-host --no-spell
cold transform_str("tieengs", spell_check=false) -> "tiếng"; allocs=4071 bytes=306244 live_delta=32132 peak_delta=32748
```

- Bảng lazy của `vi-syllable` (`static T: Once<Tables>`, `BTreeSet`/`BTreeMap<String>`) chiếm
  **32.124 B live** và được dựng ở lần gọi engine đầu tiên (kể cả `spell_check=false`), rồi giữ
  vĩnh viễn trong process; 4.008 lần cấp phát / 306.916 B cấp trong lần dựng.
- `Composer::new`: `allocs=2 bytes=412 live_delta=+412 peak_delta=+412`; mỗi phím (`push` +
  `result(false)`) từ 8 đến 51 lần cấp phát, ~107–5.760 B/op; `WordState` 312 B được clone mỗi phím
  và `Vec` states tăng gấp đôi.
- Đỉnh theo từng từ (bảng đã khởi tạo): `tieengs→tiếng` 2.713 B; `thuowng→thương` 2.988 B;
  `nguowif→người` 2.988 B; `Vieejt→Việt` 2.685 B; `Vie65t→Việt` 2.685 B; `tie61ng→tiếng` 2.713 B.
- Đỉnh trong 10.404 vector (mọi option, kể cả trường hợp xấu 13 phím): **5.780 B** trên bảng đã
  khởi tạo (max của cả hai đường `transform_str` và `Composer`).
- `Composer` active khi từ dài: edge case 100 phím trong `host-run.log` cho `raw_len=100`,
  `result_len=100`, `live_after=10172` B (states dừng sau `MAX_RAW`, raw Vec vẫn tăng). Từ 24 phím
  đã đủ để `states` chạm capacity 32 (~10 KiB tính cả raw); cộng 32.124 B bảng = ~42 KiB byte yêu
  cầu, chưa kể allocator overhead/fragmentation.
- Không có chu trình nào của engine giải phóng bảng; `drop(Composer)` trả lại phần Composer
  (`drop(Composer) live_delta=-2596` cho từ 7 phím).

#### 5.4.2. Allocator free-list thật của guest (`user/runtime/freelist.rs`), host simulation

`kt878-allocsim` include trực tiếp `user/runtime/freelist.rs` và dùng `Heap::new(base, cap)` +
`Heap::alloc/dealloc` như `user/runtime/lib.rs` (`rt_freelist`); khi `Heap::alloc` trả `None`,
harness ghi `FAILS` và spill sang `System` để tiếp tục — **trong guest thật `heap::alloc` in
`alloc fail` rồi `Exit(95)`**. Harness khởi đầu dùng ~1,9–2,0 KiB (7 block) cho runtime std của
chính nó (1.984 B ở `allocsim-64k-full.log`; 1.952 B ở bản build `/tmp` của `allocsim-sweep.log`).
Dung lượng arena 65.536 B, chạy cold `transform_str("a")`, các cụm từ, Composer 12/24 phím active,
Composer 100 phím (`evidence/allocsim-sweep.log`):

```
=== KT878_HEAP_CAP=65536 ===
after cold transform_str(a)        used=52664  high_water=53072  blocks=726   free_blocks=136   allocs=3993   deallocs=3267   splits=3180  coalesces=2319  largest_free=288   FAILS=20 spill_allocs=20 spill_bytes=5600
after word sessions (composer live) used=52664  high_water=53440  blocks=726   free_blocks=136   allocs=5124   deallocs=4398 ...
active Composer 24 keys            used=53616  high_water=53896  blocks=751   free_blocks=137 ... largest_free=288   FAILS=47 spill_allocs=47 spill_bytes=58016
end                                used=52664  high_water=53896  blocks=726   free_blocks=136 ... largest_free=288   FAILS=53 spill_allocs=53 spill_bytes=77448
FINAL FAILS=53 spill_allocs=53 spill_bytes=77448
```

Quét dung lượng arena (cùng workload; `FAILS` cuối = tổng số lần cấp phát thất bại, cold và các
bước sau):

| `KT878_HEAP_CAP` | FAILS sau cold | FAILS cuối | Ghi chú |
|---:|---:|---:|---|
| 65.536 (64 KiB) | 20 | 53 | `used=52.664`, `largest_free=288` sau cold |
| 73.728 (72 KiB) | 0 | 23 | cold đủ chỗ; word/Composer vẫn OOM (`largest_free=560`) |
| 81.920 (80 KiB) | 0 | 23 | `largest_free=752` |
| 90.112 (88 KiB) | 0 | 5 | sau 12 phím 1 lỗi; sau 24 phím 3 lỗi |
| 98.304 (96 KiB) | 0 | 2 | sau 24 phím 1 lỗi; 100 phím +1 |
| 114.688 (112 KiB) | 0 | 0 | `high_water=68.552` |
| 131.072 (128 KiB) | 0 | 0 | `high_water=68.552` |

Mô phỏng thêm phần heap termsrv đang giữ bằng filler (trong 64 KiB, `evidence/allocsim-sims.log`):

| Filler | used sau filler | FAILS sau cold | FAILS cuối | `high_water` cuối |
|---:|---:|---:|---:|---:|
| 15.184 B | 17.216 | 118 | 151 | 57.040 |
| 46.718 B | 48.752 | 1.661 | 2.768 | 65.536 |

Kết luận heap:

- 64 KiB **không đủ** ngay cả với process gần như rỗng: lần gọi đầu đã ép `used` lên
  52.664–52.696 B (= +50.712 B so với baseline harness ~1,9–2,0 KiB, cho 32.124 B yêu cầu — overhead
  block/header/back/min-32B/đuôi hấp thụ và ~4.000 block nhỏ), 20 lần cấp phát thất bại; phần rảnh
  bị phân mảnh còn `largest_free=288` B nên `Composer::new` (412 B) cũng không cấp được nếu không spill.
- Worker termsrv hiện tại đã dùng tới ~46.7–52.2 KiB ở một số đường test (nền KT-831/KT-846b;
  heap 64 KiB bump trước đây, KT-862 đổi sang free-list nhưng cùng 64 KiB) ⇒ càng không thể.
- Ngay bản stock chạy trên allocator guest còn **phân mảnh**; không chỉ là “thiếu vài KiB”.
- Nếu chọn hướng process IME riêng: từ dữ liệu này cần **≥112 KiB** heap cho workload đã thử
  (chưa tính headroom và phần state khác của service); 96 KiB còn đỏ. Đây là `[V1:ĐO]`, không phải
  khuyến nghị tăng heap ngay.
- Với guest thật, bất kỳ `FAILS>0` nào ở trên tương ứng `Exit(95)` và mất termsrv/IME; test
  `desktop.sh`, `editor.sh`, `desktop-sync.sh` sẽ đỏ.

### 5.5. Stack

`.stack_sizes` của ELF guest riscv64 (emit bằng `-Z emit-stack-sizes`, đọc bằng
`llvm-readobj --stack-sizes`; `evidence/stack-sizes-engine.txt`):

```
4144  ...driftsort_main...  (3 bản: unicode-normalization decompose, alloc sort String, vi-syllable sort Vec<Mark>)
 800  ...driftsort...sort...
 784  ...driftsort...sort... (vi-syllable)
 656  ...vfk_core::transform::Composer::push
 640  ...vfk_core::transform::step
 384  ...vfk_core::transform::transform
 384  ...vi_syllable::compose_char
 288  ...vfk_core::transform::result
 192  ...vi_syllable::check_with
```

- Khung tĩnh lớn nhất 4.144 B nằm trong sort của lúc dựng bảng lazy (không phải đường gõ phím
  thường); các khung API nóng 192–656 B.
- Stack painting host aarch64 (thread 512 KiB, opt-level=z; số có cộng biên 512 B;
  `evidence/host-extra.log`): cold `transform_str("a")` ~7.328 B; warm ~2.256 B; Composer 7 phím
  ~2.432 B; 12 phím ~2.544 B; 24 phím ~2.288 B. Host khác kiến trúc với guest nên chỉ là tham
  chiếu; `.stack_sizes` riscv64 ở trên là số chính cho guest.
- termsrv stack hiện tại 7 trang = 28.672 B **[TK]** (`kernel/vifast-kbin-riscv64/src/proc_termsrv.rs`
  `STACK_PAGES`); cold init ~7,3 KiB host và khung 4,1 KiB riscv64 **có thể** vừa nhưng cần đo trên
  guest trước khi dùng (đặc biệt nếu gọi engine từ trong đường đã dùng nhiều stack).

## 6. Rủi ro và blocker

1. **Code size — blocker cứng cho ảnh hiện tại**: +192.674 B ≈ 47 trang 4K (riscv64) cho engine +
   dependency; `termsrv_desktop.elf` đã ở 85/96 trang (KT-846b), còn ~11 trang. `unicode-normalization`
   chiếm 152.929 B `.rodata` + 2.930 B `.text`; phần này không dùng nếu v0.1 Telex/VNI tối thiểu
   thay được NFC/NFD, nhưng phải sửa upstream (không được fork lệch theo kế hoạch §4.4).
2. **Heap — blocker cứng**: bảng lazy `Once<Tables>` 32.124 B byte yêu cầu → ~50.7 KiB block thực
   trên free-list, phân mảnh tới `largest_free=288` B; 64 KiB OOM 20 lần ngay lần gọi đầu (process
   rỗng) và termsrv còn giữ ~46–52 KiB; thử tối thiểu 112 KiB mới 0 lỗi; termsrv heap 64 KiB
   (`rt_heap_64k`). Không thể “chỉ thêm crate” vào `termsrv_desktop`.
3. **Mỗi process dùng engine phải trả 32 KiB bảng + ~4.000 block**: nếu tách process IME cũng phải
   tính heap riêng và rủi ro phân mảnh; `Composer` tăng theo độ dài từ tới 24 phím (states 312 B ×
   capacity 32 ≈ 10 KiB yêu cầu).
4. **Stack**: chưa phải blocker chính nhưng cold init 7,3 KiB (host) + khung sort 4,1 KiB
   (riscv64) cần đo trên guest; termsrv stack 28 KiB.
5. **API/semantics**: `MAX_RAW=24` không chặn `raw`; IME phải tự chốt/commit và ràng buộc độ dài
   từ; mọi chỉ số là `char`; `result(true)` khôi phục từ dở dang theo chính tả; `restored`/`rendered`
   cần được hợp đồng preedit/commit xử lý; `spell_check=false` không tiết kiệm heap.
6. **Nguồn/giấy phép**: chưa có crates.io; git dependency bị cấm; local HEAD chưa push (4 commit
   ahead remote) ⇒ pin `35d0324` chưa tái lập được từ public remote; cần vendor + ghi THIRD-PARTY
   hoặc upstream publish. `check-licenses.py` chỉ phủ workspace gốc, chưa phủ `user/`/vendor.
7. **Upstream license/attribution**: nếu vendor phải chép license của ViFastKey và 4 dependency
   (nhất là `unicode-normalization` `(MIT OR Apache-2.0) AND Unicode-3.0`, `tinyvec` Zlib); nếu giữ
   charset/emoji còn thêm `bamboo-core` MIT; không giữ thì có thể bỏ nhưng vẫn nên giữ notice.
8. **Chưa kiểm trên guest/QEMU**: conformance và heap đo trên host; build guest target mới chỉ
   compile/link. Chưa có test QEMU cho phím thật, chưa đo latency/cold init trên QEMU; chưa chạy
   T1/T2 (không cần cho spike này).
9. **Phụ thuộc ngầm vào atomics/spin**: `spin::Once` cần target có atomics (riscv64gc/aarch64/
   x86_64 guest đều có); nếu sau này có target không A phải tính lại. `spin` + `unicode-normalization`
   là 2 crate ngoài allowlist hiện tại của guest (user workspace đang 0 registry crate).
10. **Phạm vi v0.1**: mới Telex/VNI; `viqr`/`simple_telex` (2.941 vector còn lại), macro, gợi ý,
    charset legacy, candidate, mobile đều ngoài phạm vi và không có trong build này.

## 7. Khuyến nghị cho KT-879 / KT-880

**KT-879 (input protocol) — làm độc lập với lựa chọn engine:**

- Chốt raw key (keycode + modifier + focus + field kind), preedit/commit/replace, surrounding/cursor;
  đơn vị `char` cho `delete_before`/insert (khớp `diff`); field kind password/URL/number **không**
  compose; chốt ai sở hữu composition cho Web (browser IME) vs Native/Terminal/Editor.
- Hợp đồng IME nên gọi engine theo `result(false)` cho preedit, `result(true)` khi kết thúc từ
  (dấu cách/Enter/punctuation), giới hạn raw ≤24 hoặc tự commit; `raw()`/`pop()` cho Backspace;
  `diff` cho replace. Không đưa API engine nội bộ vào protocol; protocol trung lập ngôn ngữ.

**KT-880 (IME Telex/VNI) — chưa thể dùng bản stock như hiện tại. Khuyến nghị theo thứ tự:**

- **A (đề xuất trước): sửa upstream ViFastKey** cho một profile `no_std` gọn — sửa ở repo nguồn
  rồi đồng bộ (đúng kế hoạch “sửa upstream rồi đồng bộ”, không fork lệch):
  1. Loại/feature-gate `unicode-normalization` khỏi đường Telex/VNI tối thiểu (chỉ còn
     `compose_char`/`decompose_char` dùng NFC/NFD; thay bằng bảng nhỏ hoặc xử lý ký tự precomposed),
     mục tiêu cắt phần lớn 152.929 B `.rodata` + 2.930 B `.text`.
  2. Thay `static Once<Tables>` dựng `BTreeSet/BTreeMap<String>` bằng bảng tĩnh/const hoặc cấu trúc
     nhỏ hơn, không cấp phát 4.000 block lúc chạy (hiện 32.124 B yêu cầu → ~50,7 KiB block và
     phân mảnh). Đây là điều kiện cần để vừa heap 64 KiB.
  3. Cân nhắc giảm `WordState` (312 B) / tránh clone+mọc `Vec<WordState>` theo từng phím (đỉnh
     Composer 24 phím ~10 KiB), hoặc API trạng thái cố định/không cấp phát theo phím.
  4. Giữ `default-features=false`, không std/serde/charset/emoji; thêm feature rõ ràng cho phần
     tối thiểu; pin tag/commit mới và cập nhật conformance.
  Sau khi sửa: chạy lại spike này (harness + allocsim + size) với **tiêu chí cứng**: ELF delta phải
  vừa phần còn lại của 96 trang (hiện ~11 trang) **và** engine chạy 0 OOM trên free-list 64 KiB với
  filler mô phỏng ít nhất phần heap termsrv đang dùng (~46–52 KiB), có conformance đủ Telex/VNI.
  Ngưỡng/budget cụ thể để lead/Agent 0 chốt sau khi có số mới; không nới ngưỡng test cũ.
- **B (phương án nếu A không khả thi): tách IME service/process riêng** với heap đủ lớn (đã thử
  ≥112 KiB cho workload này; cộng headroom) + stack riêng; code ~47 trang + heap 28 trang + stack +
  IPC đã ~80 trang, rất gần trần 96 (chưa kể runtime/static khác) nên phải tính lại toàn bộ
  trang/object/process slot và rất có thể cần quyết định/Demand Ticket cho tiến trình mới. Chưa nên
  bắt đầu trước khi A được đánh giá.
- **C (dự phòng cuối, cần duyệt): engine tối giản trong cây ViFastOs** (kiểu “bản trích tương đương”
  mà kế hoạch §4.4 cho phép) cho Telex/VNI, kèm bộ conformance lấy từ ViFastKey (pin commit). Rủi
  ro lệch engine/khó đồng bộ; chỉ làm nếu A/B bị chặn và lead/Agent 0 đồng ý; vẫn phải qua license
  và test conformance.

**Nguồn/giấy phép trước khi tích hợp (bất kể A/B/C):**

- Chốt pin ViFastKey: đẩy 4 commit local lên remote + tag `v0.1.3` (hoặc chốt commit và vendor),
  ghi commit + ngày vào tài liệu quyết định; cập nhật `Cargo.lock`/`THIRD-PARTY.md` hoặc cơ chế
  vendor; không dùng git dependency (`deny.toml`).
- Nếu vendor: chép `LICENSE-MIT`/`LICENSE-APACHE` (và license 4 dependency nếu còn) vào thư mục
  vendor; bổ sung license checker/THIRD-PARTY cho `user/` hoặc đưa crate vào workspace gốc.
- Không thêm dependency vào workspace sản phẩm trong spike này; không sửa upstream.
- KT-880 cũng cần test conformance + QEMU phím thật; hiện chưa chạy QEMU/T2 (đúng phạm vi spike).

## 8. Câu hỏi mở cho lead / Agent 0

1. Pin nguồn: chấp nhận local `35d0324` (ahead public remote 4 commit) hay chờ upstream push/tag
   `v0.1.3`? Nếu vendor ngay thì pin commit nào và ai giữ đồng bộ?
2. Chọn hướng nào cho KT-880: **A** sửa upstream slim (ưu tiên), **B** IME process riêng với heap
   lớn hơn + DM/spec, hay **C** engine trong cây có duyệt? Có cần mở task/Demand Ticket riêng cho
   thay đổi upstream/DM không?
3. Ai làm thay đổi upstream ViFastKey (repo riêng) và tiêu chí nghiệm thu (code delta tối đa theo
   trang ảnh, heap 0 OOM trên free-list 64 KiB với baseline termsrv ~46–52 KiB, stack đo guest)?
   Có được phép nới 64 KiB/96 trang không, hay tuyệt đối không (hiện kế hoạch nói không nới)?
4. License bookkeeping: có đồng ý bổ sung `check-licenses.py`/THIRD-PARTY cho crate vendor/user
   workspace, hay phải đưa vendor vào workspace gốc để được kiểm?
5. KT-877 ADR/input có chốt IME nằm trong `termsrv` hay process riêng không? Nếu process riêng,
   cần chốt trước KT-880 vì ảnh/heap/proc/task bị ảnh hưởng lớn.
6. Có chấp nhận chạy lại spike sau khi upstream sửa, và dùng chính `agent/JOURNAL/kt878-spike/`
   làm bộ đo hồi quy không? (Harness hiện viết cho host + allocator guest mô phỏng; không phải test
   sản phẩm.)

## 9. Tệp đã tạo trong worktree (chưa commit)

- `agent/JOURNAL/kt878-vifastkey-spike-20261219.md` — báo cáo này.
- `agent/JOURNAL/kt878-spike/` — mã tái lập + `README.md` + `evidence/` (log/harness output);
  xem README để biết lệnh. Workspace Cargo riêng, không đụng `Cargo.toml` sản phẩm.
- Không thay đổi file nào khác trong worktree; upstream ViFastKey sạch 0 file; không commit/push.

## Phụ lục — lệnh chính đã chạy (rút gọn)

```bash
# 1) build + test upstream (chỉ đọc; target dir ngoài repo)
cd /Users/mps/dvchd/ViFastKey/rust
CARGO_TARGET_DIR=/tmp/kt878-upstream-target-nostd cargo +1.100.0 test --locked --offline \
    -p vfk-core --no-default-features
CARGO_TARGET_DIR=/tmp/kt878-upstream-target-nostd cargo +1.100.0 test --locked --offline \
    -p vi-syllable --no-default-features
for t in riscv64gc-unknown-none-elf aarch64-unknown-none x86_64-unknown-none; do
  RUSTFLAGS="-D warnings" CARGO_TARGET_DIR=/tmp/kt878-upstream-check-$t \
    cargo +1.100.0 check --locked --offline -p vfk-core --no-default-features --lib --target $t
done

# 2) host harness (heap/conformance/stack) — trong agent/JOURNAL/kt878-spike
CARGO_TARGET_DIR=/tmp/kt878-spike-target cargo +1.100.0 build --release --offline \
    --target aarch64-apple-darwin -p kt878-host
/tmp/kt878-spike-target/aarch64-apple-darwin/release/kt878-host
/tmp/kt878-spike-target/aarch64-apple-darwin/release/kt878-host --tables-only
/tmp/kt878-spike-target/aarch64-apple-darwin/release/kt878-host --no-spell
/tmp/kt878-spike-target/aarch64-apple-darwin/release/kt878-host --stack

# 3) guest target size
CARGO_TARGET_DIR=/tmp/kt878-spike-target cargo +1.100.0 build --release --offline \
    --target riscv64gc-unknown-none-elf -p kt878-guest -p kt878-baseline
LLVM="$HOME/.rustup/toolchains/1.100.0-aarch64-apple-darwin/lib/rustlib/aarch64-apple-darwin/bin"
"$LLVM/llvm-size" -A /tmp/kt878-spike-target/riscv64gc-unknown-none-elf/release/kt878-guest
"$LLVM/llvm-size" -A /tmp/kt878-spike-target/riscv64gc-unknown-none-elf/release/kt878-baseline

# 4) stack sizes tĩnh
RUSTC_BOOTSTRAP=1 RUSTFLAGS="-Z emit-stack-sizes" CARGO_TARGET_DIR=/tmp/kt878-stack-target \
    cargo +1.100.0 build --release --offline --target riscv64gc-unknown-none-elf -p kt878-guest
"$LLVM/llvm-readobj" --stack-sizes /tmp/kt878-stack-target/riscv64gc-unknown-none-elf/release/kt878-guest

# 5) engine trên allocator free-list thật của guest
RUSTFLAGS="--cfg rt_freelist" CARGO_TARGET_DIR=/tmp/kt878-spike-target-alloc \
    cargo +1.100.0 build --release --offline -p kt878-allocsim
for cap in 65536 73728 81920 90112 98304 114688 131072; do
  KT878_HEAP_CAP=$cap /tmp/kt878-spike-target-alloc/release/kt878-allocsim
done
KT878_HEAP_CAP=65536 /tmp/kt878-spike-target-alloc/release/kt878-allocsim --sim 15184
KT878_HEAP_CAP=65536 /tmp/kt878-spike-target-alloc/release/kt878-allocsim --sim 46718
```

Log đầy đủ tương ứng: `agent/JOURNAL/kt878-spike/evidence/`.
