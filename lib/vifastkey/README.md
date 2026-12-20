# ViFastKey — nguồn vendored cho ViFastOs (`KT-889`)

Thư mục này giữ bản **vendor** của hai crate engine ViFastKey dùng trong guest ViFastOs:

| Crate | Đường dẫn | Bản upstream |
|---|---|---|
| `vfk-core` 0.1.3 | `lib/vifastkey/vfk-core/` | `rust/crates/vfk-core/` |
| `vi-syllable` 0.1.3 | `lib/vifastkey/vi-syllable/` | `rust/crates/vi-syllable/` |

## Pin nguồn

- Repo: <https://github.com/vifast-oss/ViFastKey> (`origin` của worktree `/Users/mps/dvchd/wt-vfk-kt885`)
- Nhánh: `kt885-no-std-slim`
- Commit: `71e1a68771bbead9c97e7c5111813085b9347b2a`
  (`core: profile no_std gọn — bỏ unicode-normalization/spin/BTree`)
- Tag annotated: `v0.1.3-kt885-no-std-slim` (tag object `7efa2ed70013aa8deed8822cd247615a0ab9be03`,
  trỏ commit trên) — đã push cùng nhánh lên `origin` (xem log trong
  `agent/JOURNAL/kt889-vifastkey-vendor-20261220/`).
- Giấy phép ViFastKey/crate: **MIT OR Apache-2.0**; giữ nguyên `LICENSE-MIT`
  (sha256 `e68a2721c4873f9bebe51954b865d69a2df89ab2f38a4cf0165937820f069ead`),
  `LICENSE-APACHE` (sha256 `cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30`)
  và `THIRD_PARTY_NOTICES.md` (bảng charset `bamboo-core`, MIT) của upstream tại gốc thư mục này.
- Dependency ngoài duy nhất của graph `no_std`: `arrayvec 0.7.8` (MIT OR Apache-2.0, registry
  crates.io; nguồn vendor ở `vendor/arrayvec`, xem `.cargo/config.toml`). Không `git` dep,
  không sibling path ra ngoài repo.

## Thay đổi so với commit pin

Chỉ là sửa đổi **tuân thủ luật repo**, không đổi logic engine:

1. Thêm dòng `SPDX-License-Identifier: MIT OR Apache-2.0` đầu mỗi tệp `.rs`/`.toml` (R3) và
   sidecar `vfk-core/data/charsets.json.license`.
2. `Cargo.toml` của hai crate: viết cụ thể các trường `workspace = true`; bỏ `[dev-dependencies]`;
   `default = []` (chỉ build profile `no_std`); đường dẫn `vi-syllable` thành path nội bộ;
   `arrayvec` giữ phiên bản `0.7.8` như upstream.
3. Không vendor `tests/`, `examples/`, `benches/` (dev-only; conformance có harness riêng trong
   repo tại `lib/vifastkey/conformance/`).

Kiểm chứng conformance và số đo ELF: xem `agent/JOURNAL/kt889-vifastkey-vendor-20261220.md`.
