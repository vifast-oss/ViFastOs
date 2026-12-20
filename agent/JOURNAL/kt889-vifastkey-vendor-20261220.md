# KT-889 — vendor engine ViFastKey (pin 71e1a68) + rig `vfk-probe`

Ngày: 2026-12-20 (JST). Worktree `wt-kt889`, nhánh `task/kt889`, base
`eac98dcc` (sau KT-883/865b/866b, ELF desktop `102/160`). Quy ước số: `[V1:ĐO]`
= trích raw output trong `agent/JOURNAL/kt889-vifastkey-vendor-20261220/`.

## Kết quả

| Mục | Kết quả |
|---|---|
| Upstream ViFastKey push/tag | branch `kt885-no-std-slim` @ `71e1a68771bbead9c97e7c5111813085b9347b2a`; tag `v0.1.3-kt885-no-std-slim` object `7efa2ed70013aa8deed8822cd247615a0ab9be03` (verify `ls-remote` trong `upstream-pin.log`) |
| Engine vendored | `lib/vifastkey/{vfk-core,vi-syllable}` + conformance harness + fixture `13345` dòng; nội dung nguồn trùng byte upstream sau dòng SPDX (trừ fixture/charsets trùng byte tuyệt đối) |
| Conformance | test PASS: `vectors=10404 telex=5252 vni=5152 transform_str=10404/10404 composer=10404/10404 elapsed=175.1515ms` (`conformance.log`) |
| `arrayvec` | vendor `vendor/arrayvec` 0.7.8, nguồn crates.io crate sha256 `d3fb67a6…`, license MIT OR Apache-2.0; **path-dep** (xem quyết định bên dưới) |
| ELF probe | `termsrv_desktop.elf` sha `3fada7a2f4478ec43697ccee9cdcff0b44133deaeaf27d5cd3cd47be2d421db2`, `336392 B`, ratchet `108/160` (`PT_LOAD=100 stack=7 ipc=1`) |
| ELF default | sha `c37ef18fec5113daa7e587b527925f280c59faa69c26977f1686a3fc67cd847f` (trùng base), `311816 B`, `102/160` |
| QEMU | `test/boot/desktop.sh` 21/21 PASS trên ảnh `product-desktop,app-rig,vfk-probe` (2 boot: dương+âm; đúng 3 QEMU ngân sách chưa dùng thêm); marker guest `vfk: probe pin=71e1a68 vectors=6/6 composer=1 heap=0/65536 delta=0`; không chạy lại desktop sau khi vendor arrayvec được khôi phục vì ELF probe vẫn đúng byte `3fada7a2…` |
| `./bin/vifast rules` | PASS (`/tmp`→`rules.log`; R1..R5 + E1 `3008 tên tracked`) |
| `./bin/vifast check` | `CHECK_RC=0`, `gate-steps registered=59 ran=59 skipped=0 failed=0`, tổng `182314 ms` (`check.log`) |
| `spec/`, logic kernel, ABI, ngưỡng | 0 sửa; 0 `#[ignore]`/`#[should_panic]` mới; T2 không chạy |

## 1. Upstream ViFastKey (push/tag ngoại lệ được phép)

Từ `/Users/mps/dvchd/wt-vfk-kt885` nhánh `kt885-no-std-slim`:

- `git push origin kt885-no-std-slim` → `* [new branch]` rc=0.
- `git tag -a v0.1.3-kt885-no-std-slim 71e1a68771bbead9c97e7c5111813085b9347b2a -m "KT-885/889: ViFastKey engine no_std gọn cho ViFastOs (vfk-core + vi-syllable, 10.404/10.404, 0 B heap lazy)"` rc=0.
- `git push origin refs/tags/v0.1.3-kt885-no-std-slim` → `* [new tag]` rc=0.
- `git ls-remote origin` xác nhận branch `71e1a687…`, tag object `7efa2ed7…` trỏ đúng commit (`upstream-pin.log`). Không push `main`; worktree upstream sạch.

## 2. Vendor engine (`lib/vifastkey/`)

- `lib/vifastkey/vfk-core/`: `Cargo.toml`, `src/{lib,rules,transform,charset,emoji}.rs`, `data/charsets.json` (+ `.license`).
- `lib/vifastkey/vi-syllable/`: `Cargo.toml`, `src/lib.rs`.
- `LICENSE-MIT`, `LICENSE-APACHE`, `THIRD_PARTY_NOTICES.md` (bảng charset bamboo-core MIT vì giữ `charsets.json`), `README.md` (pin/tag/URL/license/thay đổi), `rustfmt.toml` (`max_width=110`, `use_small_heuristics="Max"`).
- Mọi `.rs` thêm dòng đầu `// SPDX-License-Identifier: MIT OR Apache-2.0`; `tail -n +2` trùng byte upstream (`vendor-provenance.txt`). `charsets.json` trùng byte (sha256 `1355db09…`).
- Manifest viết lại standalone: bỏ `workspace=true`, dev-deps, không vendor `tests/examples/benches`; `default=[]`; bỏ optional dep std-only (`serde_json`, `unicode-normalization`, `serde`); feature tên rỗng `std/charset/emoji/serde=[]` để `check-cfg` không báo; `vi-syllable` path dep nội bộ; `arrayvec` path dep `vendor/arrayvec`.
- Root workspace thêm 3 member `lib/vifastkey/{vfk-core,vi-syllable,conformance}`; `Cargo.toml` `exclude = ["kernel", "vendor/arrayvec"]` (crate vendor có `[workspace]` riêng).
- Harness `lib/vifastkey/conformance/{Cargo.toml,src/lib.rs,tests/conformance.rs}` (dev-dep `vfk-core`, parser JSON tối giản std, không serde_json); fixture `test/fixtures/vifastkey-conformance-core.jsonl` nguyên văn upstream (sha256 `fc6c504e…`, 13.345 dòng, 2,77 MB) + `.license`. Test release offline PASS với `vectors=10404 telex=5252 vni=5152 transform_str=10404/10404 composer=10404/10404` (`conformance.log`).

## 3. `arrayvec 0.7.8` — quyết định vendor path (khác dự kiến registry)

**Cần lead biết:** `arrayvec` phải là **path-dependency `vendor/arrayvec`**, không phải registry dep như KT-885, vì hai cổng hiện có:

1. `check-wake-depinfo` yêu cầu **mọi tệp rustc nạp** nằm trong crate thuộc `cargo metadata` của workspace nội bộ/closure path-dep. Để registry dep (dù vendor source-replacement trong repo) → `E_DEPINFO_SCOPE` (test thật: 7 lỗi `vendor/arrayvec/src/*.rs`); để ngoài repo (`~/.cargo`) → `E_DEPINFO_OUTSIDE`. Vì vậy arrayvec phải là path-dep/crate trong closure metadata (`bảo vệ: arrayvec (vendor/arrayvec)` trong `wake-depinfo.log`).
2. R5 cấm `unsafe` trong `SCAN_DIRS` ngoài 5 vùng; `arrayvec` có `unsafe`. Đã thử đặt dưới `lib/vifast-objmem/vendor` (vùng R5 hợp lệ) thì `check-test-teeth` báo oan `user/fssrv/src/disk.rs:549` vì bản đồ kiểu trả về toàn cây gộp tên phương thức `into_inner` của `ArrayVec` (`Result<[T; CAP], Self>`) với `SectorDisk::into_inner` (trả `D`). Vì vậy đặt ở `vendor/` ngoài `SCAN_DIRS` theo đúng chuẩn chỗ vendor, như lead đã lưu ý trước và cần báo lại.

Hệ quả:
- `Cargo.lock` root: `arrayvec 0.7.8` **không source/checksum**; `user/Cargo.lock` giữ nguyên base (đã bỏ dep `vfk-core` khỏi `user/programs/Cargo.toml` để không cảnh báo `unused dependency`; probe được raw-rustc link trực tiếp qua `build_desktop.rs`).
- `THIRD-PARTY.md`: 27 gói, **27 nội bộ/path**, **0 registry/git** (`arrayvec` hàng `path (nội bộ)`, license `MIT OR Apache-2.0`); `check-licenses --check` PASS (`27 gói: 27 nội bộ + 0 registry/git`). `deny.toml` không đổi.
- Nguồn: `vendor/arrayvec/src/*.rs` (trừ `lib.rs`), `README.md`, `LICENSE-*` **trùng byte** crates.io; `src/lib.rs` giữ nguyên thân nhưng bị `cargo fmt` định dạng + thêm `#[rustfmt::skip]` trước 6 `mod` (vì `cargo fmt --all --check` format cả path-dependency; nếu không skip, 6 module bị rustfmt sửa → ELF đổi byte `6bb6379d…`; sau khi skip + khôi phục module upstream, ELF trở lại **đúng byte `3fada7a2…`** đã chạy QEMU).
- Manifest vendor rút gọn: bỏ `[[test]]/[[bench]]`, dev-deps, optional deps; thêm `[workspace]`; giữ `default=["std"]`/`std=[]` + feature rỗng `serde/borsh/zeroize` (không bật). `PROVENANCE.md` ghi sha crate `d3fb67a6e08acf24fdeccbac2cb6ac4305825bd1f117462e0e6f2f193345ad56`.
- `.cargo/config.toml` đã khôi phục nguyên trạng (không còn source replacement).
- Nếu lead muốn giữ `arrayvec` ở dạng registry như kế hoạch ban đầu, cần nới `check-wake-depinfo`/`check-test-teeth` có phê duyệt (không thuộc phạm vi task này); hiện tại mọi cổng xanh với path-dep.

## 4. Rig `vfk-probe` trong ảnh ELF

- `kernel/vifast-kbin-riscv64/Cargo.toml`: feature `vfk-probe = ["product-desktop"]` (không default).
- `build.rs`: `rerun_if_changed(build_desktop::VFK_PROBE_WATCH)` (nguồn engine + `vendor/arrayvec/src/*` + `vfk_probe.rs`) và `"VFK_PROBE"` trong `rerun_if_features`.
- `build_desktop.rs`: khi `cargo::feature("VFK_PROBE")` — biên dịch rlib `arrayvec`, `vi_syllable`, `vfk_core` (flags `empty_small` + remap `lib/vifastkey=vk`, `vendor/arrayvec=av`), đẩy 3 cặp vào `set`; thêm `--cfg vfk_probe`, `--check-cfg=cfg(vfk_probe)`, remap `.../vfk_probe.rs=tq/vfk_probe.rs`. Khi tắt feature danh sách rlib/set/cờ y hệt trước (0 byte đổi; xác nhận ELF default trùng sha base).
- `user/programs/termsrv_qemu/vfk_probe.rs` (SPDX): gọi `transform_str` 6 vector Telex/VNI + `Composer` "tieengs", đo `heap_stats()` trước/sau, in marker `vfk: probe pin=71e1a68 vectors={}/6 composer={} heap={}/{} delta={}`, lỗi ⇒ exit 98. `main.rs`: `#[cfg(vfk_probe)] vfk_probe::run();` sau `# put(b"# term: up ok=1\n")` + `#[cfg(vfk_probe)] mod vfk_probe;`. `user/programs/Cargo.toml`: thêm `cfg(vfk_probe)` vào `unexpected_cfgs` (không còn dep `vfk-core`).
- Đo ELF (`elf-info.txt`): base default `c37ef18f…` `311816 B` `102/160`; probe+app-rig `3fada7a2…` `336392 B` `108/160 (PT_LOAD=100 stack=7 ipc=1)`; `+24576 B = +6 trang`; ratchet `108/160` (còn 52 trang). Không lẫn path tuyệt đối vào `.rodata` cho engine/vendor (remap `vk/…`, `av/…`).
- Ảnh kernel default khi build từ cây bẩn đổi sha `6c476e78…` → `6c0e9139…` **chỉ do chuỗi build-identity `dirty=0`→`dirty=1`** (`KT-89 build identity … inputs=d7238b2c3849d7dc dirty=1 rev=eac98dcc8c43`); ELF user `termsrv_desktop.elf` trùng byte. Sau commit sạch (`dirty=0`) ảnh dự kiến trùng lại baseline (inputs không đổi).
- Không có test mới trong `test/`/`bin/`; dùng lại `test/boot/desktop.sh` (2 boot) trên ảnh probe; tổng QEMU đã dùng = 2 (≤3).

## 5. Bằng chứng QEMU (`desktop/`, `desktop.sh.out`, `probe-markers.txt`)

`test/boot/desktop.sh` với `CARGO_TARGET_DIR=.../target-task/kt889 KT829_SKIP_BUILD=1 KT829_LOGDIR=.../desktop`:
- TAP 21/21 PASS (`1..21`, `# desktop.sh: 21/21 ca xanh`).
- Dương `desktop/positive.log`: `# term: vfk: probe pin=71e1a68 vectors=6/6 composer=1 heap=0/65536 delta=0`; `# [UIGW] ready heap=12048/65536` (đường desktop cũ không đổi).
- Âm `desktop/negative.log`: cùng marker `vfk: probe pin=71e1a68 vectors=6/6 composer=1 heap=0/65536 delta=0` (serial-only vẫn chạy probe, `desktop=0`).
- `desktop.ppm` + `disk.*.img` đã xoá khỏi thư mục bằng chứng (~912 KB/8 MB); kết quả kiểm `desktop_ppm.py` nằm trong TAP câu 15 và `desktop/desktop-ppm.log`, `desktop-shot.json`.

## 6. Cổng kiểm (log trong thư mục bằng chứng)

- `./bin/vifast rules` → `rules: PASS (/Users/mps/dvchd/wt-kt889)`, E1 `3008 tên tracked` (`rules.log`).
- `./bin/vifast check` → `CHECK_RC=0`, `gate-steps registered=59 ran=59 skipped=0 failed=0`, tổng `182314 ms` (`check.log`). Các dòng xanh chính:
  - `--- fmt: OK` (`cargo fmt --all --check` cả 3 workspace).
  - `check-wake-depinfo: errors=0 warnings=0`, `bảo vệ: arrayvec (vendor/arrayvec)` (`wake-depinfo.log`).
  - `check-test-teeth: errors=0 warnings=0` (`test-teeth.log`).
  - `check-product-path: closure=144 launchers=2 allowlist=1 hits=0 ok=1` (`product-path.log`).
  - `check-licenses: PASS (27 gói: 27 nội bộ + 0 registry/git …; THIRD-PARTY.md: khớp)`.
  - `check-lockfile-sync: OK` (`Cargo.lock=27, kernel/Cargo.lock=21, user/Cargo.lock=26 gói`; dùng chung 11/9/4).
  - `conformance`: `10404/10404` (mục 2).
- Cảnh báo còn lại không do KT-889: `vifast-programs` bin `shell` test unused import `IPC_BUFFER_VA` (pre-existing), `vifast-kbin-x86_64` unused dependency `vifast-ring` (pre-existing, `[V1:ĐO]` trong `check.log`).

## 7. Tệp thay đổi (đã `git add`, chưa commit — hook sub-agent)

`git diff --cached --stat`: 41 tệp, `+19235/-5` (gồm vendor arrayvec + engine + fixture; không có spec/).

- Sửa: `Cargo.toml`, `Cargo.lock`, `THIRD-PARTY.md`, `kernel/vifast-kbin-riscv64/{Cargo.toml,build.rs,build_desktop.rs}`, `user/programs/Cargo.toml`, `user/programs/termsrv_qemu/main.rs`.
- Mới: `user/programs/termsrv_qemu/vfk_probe.rs`; `lib/vifastkey/**` (engine + conformance + licenses + README + rustfmt.toml); `vendor/arrayvec/**` (nguồn crates.io + manifest rút gọn + PROVENANCE); `test/fixtures/vifastkey-conformance-core.jsonl{,.license}`.
- Không đổi: `.cargo/config.toml`, `user/Cargo.lock`, `kernel/Cargo.lock`, `spec/`, `tools/`, `deny.toml`.

## 8. Nợ / việc tiếp

- Chưa nối engine vào UI/termsrv (KT-880); hiện chỉ chứng minh vendor + probe đo trong ảnh.
- Feature engine `std/charset/emoji` giữ tên rỗng, không dùng; `serde/borsh/zeroize` của arrayvec rỗng, không bật.
- Chưa đo aarch64/x86_64; ELF/ratchet mới đo riscv64 `product-desktop,vfk-probe`.
- `P20`: build-identity dùng `dirty`/sha theo cây, chưa ổn định xuyên thư mục; ảnh kernel default sẽ trùng lại khi commit sạch (dự kiến; chưa đo lại sau commit).
- `arrayvec` là path-dep (xem §3) — lead quyết định giữ hay xin nới checker để về registry.
- Chưa commit/push `task/kt889` (chờ lead commit giúp do hook `vifast-guard` chặn sub-agent).
