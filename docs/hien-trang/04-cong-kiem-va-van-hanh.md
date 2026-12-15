# 04. Cổng kiểm, bằng chứng & vận hành

Mọi cổng chạy **cục bộ trên máy** — không dùng GitHub Actions (`D2-241`). Gốc repo suy một chỗ ở `bin/lib/os-root.sh`.

## 1. Ba tầng kiểm & lệnh chuẩn

```bash
./bin/vifast check                  # fmt + clippy (3 workspace) + R1..R5 + NTFS + ABI/IDL/doc/evidence checkers (0 QEMU)
./bin/vifast t0                     # T0 nhanh trong lúc sửa (không phải cổng)
./bin/vifast gate --dev             # T1: check + L0 + L1 1.000 + smoke QEMU (bỏ nhóm bước chỉ-T2)
./bin/vifast gate --fast            # T2: cổng đầy đủ (bắt buộc trên ứng viên tích hợp)
./bin/vifast nightly --core         # L1-full 400k + Miri + mutants (không soak)
./bin/vifast nightly --all          # như --core + soak 3 arch (chỉ chạy ở mốc lớn)
./bin/vifast-agentctl lint --strict-state --project v2
```

Xem phạm vi chọn tầng theo loại thay đổi tại [`../guides/scope-matrix.md`](../guides/scope-matrix.md) (`D2-342`). T2 bắt buộc ngay khi chạm đồng bộ SMP, page table/revoke/allocator, boot/linker/toolchain, persist, hoặc bản sửa cho lỗi stress (`AGENTS.md` §6.1).

## 2. Tái dùng bằng chứng & dấu vân tay

- Danh tính bền của ảnh kernel là dòng `# build: algo=… inputs=… dirty=…` do `test/boot/build-rev.sh` tính từ `cargo metadata` của `kernel/`.
- Sửa chỉ tài liệu (`docs/`, `agent/`) hoặc crate không thuộc bao đóng `kernel/` (ví dụ `lib/vifast-ui-proto`, `lib/vifast-gateway-core`, `tools/vifast-uigw`) **không** đổi `inputs=` ⇒ bằng chứng `nightly --core` trên kernel vẫn còn hiệu lực (`AGENTS.md` §6.3).
- Không chạy lại `nightly` hay `soak` trên cùng fingerprint chỉ để tăng số lần PASS.

## 3. Khắc phục sự cố thường gặp

| Triệu chứng | Nguyên nhân & xử lý |
|---|---|
| `check_report.py` báo `commit '…' không tồn tại` | Kho đang là **shallow clone** (`git rev-parse --is-shallow-repository = true`). Chạy `git fetch --unshallow --tags`. |
| `T2` đỏ `git-guard R5` vì worktree | Còn worktree mở từ phiên trước; dọn bằng `bash tools/wt.sh release <slot>` trước khi chạy T2. |
| `verify-numbers.py` đỏ `E1_NUMBER_OUTSIDE` | Có số đứng ngoài khối `scope=<log>` trong `agent/reports/*.md` hoặc `docs/guides/k6-*.md`. Không viết tay số đo; trích nguyên văn log đã commit. |
| `check-selftest-wiring.py` đỏ `E_ORPHAN` | Script có `--selftest` nhưng chưa được gọi trong `bin/lib/steps_check.sh` / `steps_gate.sh`. Nối vào cổng + cập nhật `CHECK_STEPS_EXPECTED` trong `bin/lib/consts.sh`. |
| `rules` đỏ R3 thiếu SPDX / `.license` | Mọi `.rs/.py/.sh/.toml` cần `SPDX-License-Identifier` ở 5 dòng đầu; mọi `.txt/.json/.bin` trong `SCAN_DIRS` cần sidecar `<tên>.license`. |
| QEMU treo / flake tải máy | Giết **đúng PID của task** (cấm `pkill -f qemu-system` toàn cục), ghi `T-INFRA`, không retry lấy xanh (`D2-07`). |

## 4. Yêu cầu môi trường

- **Python** 3.11 trở lên có `tomllib` cho `./bin/vifast check` (`bin/lib/util.sh` dò
  `python3.12` → `python3.11` → `python3` kèm probe `tomllib`; `python3` đủ cho
  `image_digest.py`, còn `check_scn.py` cần `tomllib`).
- **Node** cho test tích hợp `tools/vifast-uigw` (harness `app.js`).
- **Rust** theo toolchain ghim trong [`../../rust-toolchain.toml`](../../rust-toolchain.toml); thêm
  target `aarch64-unknown-uefi` và `x86_64-unknown-uefi` cho T2 UEFI; Miri cho `nightly --core`
  (`rustup toolchain install nightly` + `rustup component add miri rust-src --toolchain nightly`).
- **QEMU** + OpenSBI (riscv64) + OVMF/AAVMF (UEFI aarch64/x86_64); ép firmware UEFI bằng
  `VIFAST_UEFI_CODE_FD` / `VIFAST_UEFI_VARS_FD`.
- **Băm sha256**: `shasum` (macOS) hoặc `sha256sum` (Linux), fallback `python3 hashlib`; `lsof`
  tuỳ chọn (Linux đọc `/proc/<pid>/cwd`); cần `bash`, `git`, `pgrep`, `curl`.
