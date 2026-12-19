# KT-885 — ViFastKey engine `no_std` gọn (hướng A) cho guest (2026-12-19)

Trạng thái: **HƯỚNG A ĐẠT NGÂN SÁCH ĐO TRONG HARNESS KT-878** — engine `vfk-core` +
`vi-syllable` (`default-features = false`, không `unicode-normalization`/`spin`/`tinyvec`/BTree)
tăng **38.450 B = 9,4 trang 4K** trên riscv64 (trần còn ~11 trang), heap lazy **0 B** (trước
32.124 B), 10.404/10.404 vector Telex+VNI đạt ở cả `transform_str` và `Composer`. Đã sửa upstream
trong worktree riêng + commit cục bộ (chưa push); **chưa thêm dependency/path nào vào sản phẩm
ViFastOs**, chưa tích hợp UI, chưa chạy QEMU/T2/nightly.

Nhãn: **[V1:ĐO]** = đo trong đợt này, log trong `agent/JOURNAL/kt885-spike/evidence/`;
**[V1:CODE]** = trích code; **[TK]** = ngân sách thiết kế. ViFastOs worktree `wt-kt885`, nhánh
`task/kt885`, base `2baeebeb`. Upstream worktree `/Users/mps/dvchd/wt-vfk-kt885`, nhánh
`kt885-no-std-slim`, base `35d03246d99a794ac5272fd56f690675bac784e5`, commit cục bộ
`71e1a68771bbead9c97e7c5111813085b9347b2a` (chưa push; working tree chính `ViFastKey` sạch, vẫn
`main` `35d0324`).

## 1. Tóm tắt kết quả

| Mục | Stock KT-878 (nói lại từ journal đó) | KT-885 hướng A (**[V1:ĐO]**) |
|---|---|---|
| Code thêm vào ảnh riscv64 (section ELF guest − baseline) | +192.674 B ≈ 47,0 trang | **+38.450 B ≈ 9,4 trang** |
| rlib engine (`opt-level=z`) | vfk-core 18.270/3.313; vi-syllable 31.414/5.279; unicode-normalization 2.930/152.929 (text/rodata) | vfk-core **13.526/2.970**; vi-syllable **7.130/3.516**; arrayvec 22/47; **không còn** unicode-normalization, spin, tinyvec |
| Heap lazy/persistent sau lần gọi đầu | 32.124 B (bảng `Once<Tables>` `BTree*`), không bao giờ trả | **0 B**; cold: 9 allocs / 77 B cấp (peak 56 B) |
| Heap free-list thật 64 KiB (desktop) | 20 lần fail ngay cold, 53 lần fail cả workload; cần ≥112 KiB mới 0 fail | **0 fail** cả workload; `high_water=2.736 B` (arena rỗng) |
| Heap khi termsrv đã giữ 46.718 B | — (stock fail rất nhiều) | **0 fail**; `high_water=49.536 B` |
| Peak heap trong 10.404 vector | 5.780 B | **788 B** |
| Conformance 10.404 Telex+VNI | 10.404/10.404 (2 đường) | **10.404/10.404** (2 đường) |
| Conformance upstream (cả 13.345 dòng) | xanh | **xanh** (`--no-default-features` và default) |
| Stack khung lớn nhất riscv64 | 4.144 B (sort lúc dựng bảng) | **672 B** (`step`, `Composer::pop`) |
| Dependency engine guest | vfk-core, vi-syllable, arrayvec, unicode-normalization, tinyvec, spin | **vfk-core, vi-syllable, arrayvec** |

**Kết luận:** hướng A đạt ngân sách desktop đang dùng (~11 trang 4K/64 KiB heap) **theo phép đo
harness**, còn ~1,6 trang biên code và heap 64 KiB không còn OOM kể cả kịch bản filler 46.718 B.
Chưa phải phép đo ảnh `termsrv_desktop.elf` thật (xem §6): cần Agent 0 duyệt pin và đo lại khi
tích hợp.

## 2. Nguồn, pin, giấy phép, dependency

| Mục | Giá trị |
|---|---|
| Repo nguồn | `/Users/mps/dvchd/ViFastKey` (remote `https://github.com/vifast-oss/ViFastKey.git`) |
| Nhánh base | `main` `35d03246d99a794ac5272fd56f690675bac784e5` (`v0.1.2-26-g35d0324`), hơn `origin/main` 4 commit |
| Worktree KT-885 | `/Users/mps/dvchd/wt-vfk-kt885`, nhánh `kt885-no-std-slim` |
| Pin commit upstream (cục bộ) | **`71e1a68771bbead9c97e7c5111813085b9347b2a`** — 5 tệp, không push |
| Working tree chính upstream | sạch, `main` vẫn `35d03246...` (kiểm trước/sau) |
| License engine | `vfk-core`, `vi-syllable`: **MIT OR Apache-2.0**; `arrayvec 0.7.8`: MIT OR Apache-2.0 |
| License files | `LICENSE-MIT` sha256 `e68a2721c4873f9bebe51954b865d69a2df89ab2f38a4cf0165937820f069ead`; `LICENSE-APACHE` sha256 `cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30` |
| Crate engine còn lại (guest) | `vfk-core 0.1.3` → `arrayvec 0.7.8` + `vi-syllable 0.1.3` (không dep nào khác); `vi-syllable` không dep |
| `unicode-normalization` | Chỉ còn là optional dep: `vi-syllable` bật khi `std`, `vfk-core` bật khi `charset`; **không** vào graph `no_std` |
| `spin`, `tinyvec` | Đã bỏ khỏi graph (không còn trong `Cargo.toml`/`Cargo.lock` của vi-syllable/vfk-core; lock workspace xoá `spin`) |

Log nguồn: `evidence/environment.txt` (kèm `cargo tree` guest và `cargo metadata` license).
`vfk-core`/`vi-syllable` vẫn chưa có trên crates.io; `git` dependency vẫn bị `deny.toml`
(`allow-git = []`) cấm ⇒ đường dùng vẫn là vendor/path có pin hoặc upstream publish, cần Agent 0
chốt (xem §7).

## 3. Thay đổi upstream (commit `71e1a68`, 5 tệp)

1. **`rust/crates/vi-syllable/Cargo.toml`**
   - Bỏ `spin` (không còn `Once`).
   - `unicode-normalization` thành optional, chỉ bật bởi feature `std`; `default` vẫn `["std"]`.
2. **`rust/crates/vi-syllable/src/lib.rs`**
   - Bỏ `Tables`/`Once`/`BTreeSet`/`BTreeMap`/`relax`/`prefixes`; thay bằng quét trực tiếp các
     mảng tĩnh nhỏ (`ONSETS`, `OPEN_CLUSTERS`, `CLOSED_CLUSTERS`, `CH_NH_CLUSTERS`, `CODAS*`) qua
     `onset_prefix`, `relax_prefix`, `relax_exact`, `relaxable_any`, `coda_ok`.
   - `compose_char`/`decompose_char`: bản `std` giữ nguyên NFC/NFD của `unicode-normalization`;
     bản `no_std` dùng bảng tĩnh `VOWEL_TABLE` (12 hình × 6 thanh) — không còn kéo dữ liệu Unicode.
   - `lower`/`upper`: bản `std` giữ `char::to_lowercase/to_uppercase`; bản `no_std` dùng bảng
     `CASE_PAIRS` (73 cặp chữ Việt) + ASCII. `place_tone` bản `no_std` cũng dùng bảng này.
   - Thêm test so bảng tĩnh với Unicode (chỉ khi `std`) và cập nhật test nội bộ `relax_uo` theo
     helper mới; test conformance/golden/roundtrip giữ nguyên.
3. **`rust/crates/vfk-core/Cargo.toml`**
   - `std = ["vi-syllable/std"]` (không còn kéo `unicode-normalization/std`).
   - `charset = ["std", "dep:serde_json", "dep:unicode-normalization", "unicode-normalization/std"]`;
     `unicode-normalization` optional. `default` vẫn `["std","charset","emoji"]` nên bản std/charset
     giữ nguyên hành vi.
4. **`rust/crates/vfk-core/src/transform.rs`**
   - `Composer`: bỏ lịch sử `states: Vec<WordState>`, giữ **một** `state: WordState`; `push` sửa
     trực tiếp state; `pop` tính lại state từ `raw` (raw ≤ 24) — bỏ ~10 KiB heap khi từ dài.
   - `candidates`: thay `sort_by_key(Reverse(...))` (kéo sort ổn định của core) bằng insertion sort
     ổn định trên danh sách ngắn.
   - `result()`: nhánh `no_std` không dùng `raw_s.to_lowercase()`/`format!` (dùng `vs::lower` +
     `repeated_key` đếm run); nhánh `std` giữ nguyên code cũ.
   - `to_raw`: `mk.is_alphabetic()` → `mk.is_ascii_alphabetic()` (phím dấu của các kiểu gõ hiện có
     đều ASCII), tránh kéo bảng chữ cái Unicode nếu `to_raw`/`rebuild` được link.
5. **`rust/Cargo.lock`** — xoá `spin`; `vi-syllable` không còn dep `spin`.

**Giới hạn hành vi cần duyệt:** ở bản `no_std`, `compose_char`/`decompose_char`/`lower`/`upper`
chỉ chính xác cho chữ Việt + ASCII (không NFC/NFD/case-map cho ký tự ngoại lai); bản `std` giữ
hành vi Unicode cũ. Telex/VNI/VIQR, golden, conformance và test vfk-engine đều xanh. `Composer` đổi
cách lưu state (kết quả không đổi; `sizeof(Composer)` host tăng 64 → 352 B do state nằm trong
struct thay vì heap; stack painting vẫn ~1,7–2,5 KiB).

## 4. Bằng chứng máy

### 4.1. Build `no_std` 3 target + test upstream (`evidence/warnings-check.log`, `evidence/upstream-tests.log`)

```
=== vfk-core --no-default-features --target riscv64gc-unknown-none-elf ===
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 1.38s
=== vi-syllable --no-default-features --target riscv64gc-unknown-none-elf ===
    Finished `dev` profile ... in 0.23s
=== vfk-core --no-default-features --target aarch64-unknown-none ===
    Finished `dev` profile ... in 0.65s
=== vi-syllable --no-default-features --target aarch64-unknown-none ===
    Finished `dev` profile ... in 0.30s
=== vfk-core --no-default-features --target x86_64-unknown-none ===
    Finished `dev` profile ... in 0.99s
=== vi-syllable --no-default-features --target x86_64-unknown-none ===
    Finished `dev` profile ... in 0.34s
```
(lệnh `RUSTFLAGS='-D warnings' cargo +1.100.0 check --locked --offline -p <crate> --no-default-features --lib --target <t>`)

Test upstream (Rust 1.100.0, `--locked --offline`; log có đủ các dòng `test result`):
- `vi-syllable --no-default-features`: 4 unit + 6 integration + 0 doc, **0 failed**.
- `vfk-core --no-default-features`: 2 unit + **1 conformance** + 8 golden + 2 viqr, **0 failed**.
- `vi-syllable` (default/std): 6 unit + 6 integration, **0 failed**.
- `vfk-core` (default/std): 7 unit + 1 conformance + 8 golden + 2 viqr, **0 failed**.
- `vfk-engine`: 0 + 2 + 1 + **74** test, **0 failed**. `vfk-config`: 10 + 20, **0 failed**.
- `cargo +1.100.0 fmt --all -- --check`: xanh; clippy `-p vi-syllable -p vfk-core --all-targets`
  cả default và `--no-default-features` với `-D warnings`: xanh.

### 4.2. Conformance/harness host (`evidence/host-run.log`, `evidence/host-extra.log`)

```
engine crates: vfk-core + vi-syllable (default-features = false, Rust 1.100.0)
sizeof: Composer=352 WordState=312 Letter=8 TransformResult=56 TransformOptions=6
== cold start: first engine call (spell_check=default=true) ==
  transform_str("a") -> len=1 allocs=9 bytes=77 live_after_delta=0 peak_delta=56
  -> persistent live bytes after first call (engine state + first result strings dropped): 0
...
== words: peak heap per word (after first call) ==
  telex tieengs  -> tiếng    ok=true peak_live_delta=373 bytes
  telex thuowng  -> thương   ok=true peak_live_delta=492 bytes
  telex nguowif  -> người    ok=true peak_live_delta=492 bytes
  telex Vieejt   -> Việt     ok=true peak_live_delta=373 bytes
  vni  Vie65t   -> Việt     ok=true peak_live_delta=373 bytes
  vni  tie61ng   -> tiếng    ok=true peak_live_delta=373 bytes
  live after words vs base=0
...
  transform_str(24 x 'a'): len=23 status=Invalid allocs=56 bytes=2499 live_delta=23 peak_delta=427
  transform_str(25 x 'a'): len=25 status=Invalid restored=false live_delta=25 peak_delta=137
  Composer 100 x push('a'): raw_len=100 result_len=100 live_after=416 peak_delta_vs_start=416 (raw Vec not capped)
...
== conformance/core.jsonl (telex+vni subset), no_std-configured engine ==
  vectors=10404 max_keys_chars=13 max_result_chars=13
  transform_str: pass=10404 fail=0
  Composer     : pass=10404 fail=0
  peak heap delta over table_base (both paths, engine allocations only): 788 bytes
  elapsed=580.725833ms
DONE
```

`--tables-only` / `--no-spell` / `--stack` (`host-extra.log`):

```
vi_syllable::check("a",0) -> Valid; allocs=12 bytes=1945 live_delta=0 peak_delta=24
cold transform_str("tieengs", spell_check=false) -> "tiếng"; allocs=75 bytes=1258 live_delta=8 peak_delta=272
  cold transform_str("a"): stack_used≈1744 B  text="a"
  warm transform_str("tieengs"): stack_used≈2480 B  text="tiếng"
  warm Composer push+result x7: stack_used≈1904 B  text="tiếng"
  warm Composer "nguyennguyn" x12: stack_used≈2048 B  text="nguyennguyen"
  warm Composer 24 keys (MAX_RAW): stack_used≈1824 B  text_len=23
```
(host aarch64; stack guest riscv64 ở §4.4)

### 4.3. Allocator free-list thật desktop (`evidence/allocsim-64k-full.log`, `allocsim-sweep.log`, `allocsim-sims.log`)

`KT885_HEAP_CAP=65536 /tmp/kt885-spike-target-alloc/release/kt885-allocsim`:

```
start (harness runtime)            used=1976   high_water=1976   ... FAILS=0 spill_allocs=0 spill_bytes=0
after cold transform_str(a)        used=1976   high_water=2136   ... FAILS=0
after word sessions (composer live) used=1976  high_water=2736   ... FAILS=0
active Composer 24 keys            used=2248   high_water=2736   ... FAILS=0
100-key runaway Composer (live)    used=2544   high_water=2736   ... FAILS=0
FINAL FAILS=0 spill_allocs=0 spill_bytes=0
```

Quét 64/72/80/88/96/112/128 KiB: **mọi mức `FINAL FAILS=0`** (`allocsim-sweep.log`).
Mô phỏng termsrv giữ heap (`--sim`, trong 64 KiB, `allocsim-sims.log`):
- filler 15.184 B: `after filler used=17240`, `high_water=18000`, **FINAL FAILS=0**.
- filler 46.718 B: `after filler used=48776`, `active Composer 24 keys ... high_water=49536`,
  **FINAL FAILS=0** (các lần fail của bản stock ở cùng filler là 151 và 2.768, theo KT-878).

### 4.4. Code size + stack (`evidence/size.txt`, `evidence/stack-sizes-engine.txt`)

rlib riscv64 (`opt-level=z`, một hash mỗi crate):

```
vfk-core: {'text': 13526, 'rodata': 2970, 'other': 162}
vi-syllable: {'text': 7130, 'rodata': 3516, 'other': 162}
arrayvec: {'text': 22, 'rodata': 47, 'other': 162}
unicode-normalization: (absent from graph)
spin: (absent from graph)
tinyvec: (absent from graph)
```

ELF guest so với baseline cùng harness (`llvm-size -A`, section delta rồi chia 4.096, đúng cách
KT-878):

```
kt885-guest    riscv64gc-unknown-none-elf: {'rodata': 11900, 'eh_frame': 1656, 'text': 28530, 'bss': 65616, 'other': 270}
kt885-baseline riscv64gc-unknown-none-elf: {'rodata': 480, 'eh_frame': 576, 'text': 2644, 'bss': 65552, 'other': 270}
  delta: {'bss': 64, 'eh_frame': 1080, 'rodata': 11420, 'text': 25886}  total=38450 B = 9.4 trang 4K

kt885-guest    aarch64-unknown-none: {'rodata': 11532, 'eh_frame_hdr': 2292, 'eh_frame': 7804, 'text': 40780, 'bss': 65616, 'other': 154}
kt885-baseline aarch64-unknown-none: {'rodata': 472, 'eh_frame_hdr': 156, 'eh_frame': 720, 'text': 5232, 'bss': 65552, 'other': 154}
  delta: {'bss': 64, 'eh_frame': 7084, 'eh_frame_hdr': 2136, 'rodata': 11060, 'text': 35548}  total=55892 B = 13.6 trang 4K

kt885-guest    x86_64-unknown-none: {'rodata': 7204, 'eh_frame_hdr': 28, 'eh_frame': 68, 'text': 33695, 'data': 4368, 'bss': 65616, 'other': 154}
kt885-baseline x86_64-unknown-none: {'rodata': 428, 'eh_frame_hdr': 28, 'eh_frame': 68, 'text': 3311, 'data': 48, 'bss': 65552, 'other': 154}
  delta: {'bss': 64, 'data': 4320, 'rodata': 6776, 'text': 30384}  total=41544 B = 10.1 trang 4K
```

Stack tĩnh riscv64 (`.stack_sizes`, `-Z emit-stack-sizes`; 20 khung lớn nhất):

```
  672  _RNvNtCs4b7qvKZ9Zil_8vfk_core9transform4step
  672  _RNvMs1_NtCs4b7qvKZ9Zil_8vfk_core9transformNtB5_8Composer3pop
  640  _RNvCs3Re8NaxyzX0_11kt885_guest8exercise
  384  _RNvNtCs4b7qvKZ9Zil_8vfk_core9transform9transform
  304  _RNvCs2uctSKftPsY_11vi_syllable10check_with
  ...
```
(khung lớn nhất stock là 4.144 B trong sort lúc dựng bảng lazy; đã hết)

### 4.5. Đối chiếu ngân sách

- **Code**: +38.450 B ≈ 9,4 trang 4K (riscv64) ≤ ~11 trang còn lại của desktop (77 PT_LOAD + 7 stack
  + 1 IPC = 85/96 **[TK]**, KT-846b). Còn biên ~1,6 trang.
- **Heap**: lazy 0 B; free-list 64 KiB **0 fail** cả khi termsrv giữ 46.718 B; peak conformance
  788 B; từ điển 373–492 B/từ. Không cần nâng heap/112 KiB nữa.
- **Heap phụ thuộc**: khi thêm chức năng ngoài harness (ví dụ link thêm `to_raw`/`rebuild`) size có
  thể tăng; đã hạ `is_alphabetic`→`is_ascii_alphabetic` để tránh kéo bảng Unicode, nhưng chưa đo
  biến thể harness đó. Nên đo lại trên `termsrv_desktop.elf` thật khi tích hợp.

## 5. Đề xuất hướng B/C (chỉ nếu hướng A bị từ chối hoặc ảnh thật vượt trần)

Theo `D2-392`, không tự đổi sang full engine/std. Nếu phép đo ảnh `termsrv_desktop.elf` thật
vượt ~11 trang (do căn trang PT_LOAD, API bổ sung) hoặc heap vượt 64 KiB:
- **B**: tách IME service/process riêng, heap lớn hơn + code/stack riêng; cần DM trang/proc và
  duyệt ngân sách (không nới trần hiện hành).
- **C**: engine tối giản trong cây ViFastOs kèm conformance ViFastKey (fork/copy có duyệt rõ), nếu
  upstream không nhận các thay đổi hướng A hoặc pin không khả thi.
Hiện **chưa cần** B/C vì số đo harness đạt; đề xuất giữ A.

## 6. Điểm Agent 0 cần duyệt / việc còn lại

1. **Duyệt pin nguồn**: upstream `kt885-no-std-slim` `71e1a68771bbead9c97e7c5111813085b9347b2a`
   (local, chưa push; nền `35d03246…`, remote `origin/main` local ref `d6a95c2d…`). Cần quyết định
   push/tag upstream hay vendor snapshot có pin; chưa có crates.io cho `vfk-core`/`vi-syllable` và
   `allow-git = []`.
2. **Duyệt thay đổi upstream**: 5 tệp ở `71e1a68`, nhất là giới hạn hành vi bản `no_std` (chỉ chữ
   Việt + ASCII cho compose/decompose/case) và việc `Composer` đổi kho lưu state (pop tính lại).
3. **Duyệt license/THIRD-PARTY**: engine `MIT OR Apache-2.0`, còn `arrayvec` (MIT OR Apache-2.0,
   allowlist); `unicode-normalization` chỉ vào nếu bật `std`/`charset` (không dùng trong guest
   `no_std`). Nếu vendor phải kèm `LICENSE-MIT`/`LICENSE-APACHE` + notice; `check-licenses.py`
   hiện chỉ phủ workspace gốc, chưa phủ `user/`/vendor.
4. **Tích hợp sản phẩm**: chưa thêm dependency/path nào vào `Cargo.toml` ViFastOs; mở tích hợp sau
   `KT-879`/`KT-863` theo `D2-393`, rồi đo lại ảnh `termsrv_desktop.elf` thật (trang PT_LOAD, heap
   QEMU, latency). Nếu vượt trần ⇒ trình B/C kèm số thiếu.
5. **Bằng chứng harness**: `agent/JOURNAL/kt885-spike/` (không phải thành viên workspace, không
   dependency sản phẩm). Không sửa `spec/`/kernel, không nới ngưỡng/test, không `#[ignore]`.
   Chưa chạy T2/nightly (đúng phạm vi task); vfk-engine/vfk-config chỉ test host.

## 7. Tệp / lệnh tái lập

- Journal này + harness tại [`agent/JOURNAL/kt885-spike/`](kt885-spike/README.md) (README có đủ lệnh).
- Log: `kt885-spike/evidence/{environment,host-run,host-extra,size,allocsim-64k-full,allocsim-sweep,allocsim-sims,stack-sizes-engine,warnings-check,upstream-tests}.*`
- Nguồn engine đã sửa: `/Users/mps/dvchd/wt-vfk-kt885` nhánh `kt885-no-std-slim` commit
  `71e1a68`; working tree chính `ViFastKey` không đổi.
- ViFastOs: nhánh `task/kt885` (worktree `wt-kt885`), commit cục bộ chứa journal/harness; không
  push/merge/không sửa `main`.
