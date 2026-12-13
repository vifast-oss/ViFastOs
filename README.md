<p align="center">
  <img src="resources/brand/vifastos-lockup-cream.png" alt="ViFastOs · microkernel kiểu seL4 viết bằng Rust" width="620">
</p>

# ViFastOs

**Hệ điều hành microkernel viết bằng Rust** — 16 syscall, capability-based, lập lịch MCS, 0 driver trong kernel, và tầng **Headless UI Gateway + Semantic UI** cho web/native/mobile/AI Agent.

> **Hiện trạng:** ViFastOs v2 chạy chung lõi `vifast-core` (`#![no_std]`, `#![forbid(unsafe_code)]`) trên 3 kiến trúc (`riscv64`, `aarch64`, `x86_64`) với toàn bộ driver ở User Space (`user/`). Giai đoạn hiện tại triển khai **Headless UI Gateway** (`docs/ROADMAP.md`) theo nguyên tắc **kernel tiến hoá theo nhu cầu thực tế** (`agent/DEMAND.md`). v1 đã đóng băng ở tag `v1-archive` (`ca2eaf5`).

---

## 1. Cấu trúc repo

```
kernel/        `vifast-core` + HAL tối giản 3 arch + ảnh `product`/`ktest` (0 driver)
user/          workspace User Space (`forbid(unsafe_code)` trừ `runtime/`): driver & dịch vụ
lib/           thư viện `no_std`: ABI, IDL, FS/VFS, net, PTE, sync, `vifast-ui-proto`, `vifast-gateway-core`
sim/           mô phỏng tất định `vifast-sim` (oracle độc lập duy nhất)
boot/          UEFI stub `aarch64` / `x86_64`
spec/          nguồn sự thật ABI (`abi.toml`, `kernel.toml`, `protocols/*.vidl`)
bin/           cổng `vifast` (wrapper `v2`) + `vifast-gen` / `vifast-idl` / `vifast-agentctl`
tools/         checker cổng + `vifast-uigw` (Headless UI Gateway hosted + web UI + agent CLI)
test/          boot/parity/scn/abi/rules/conformance + runner QEMU
docs/          bản đồ 4 tầng ngữ cảnh (`docs/README.md`, `docs/ROADMAP.md`, `docs/hien-trang/`)
agent/         STATE · NOW · DEMAND · QUEUE · BLOCKED · DECISIONS · bằng chứng cổng
```

Dòng **ViScript** đã tách sang repo riêng — xem [`VISCRIPT.md`](VISCRIPT.md).

---

## 2. Chạy nhanh

### Headless UI Gateway (chế độ hosted — lặp tính bằng giây)

```bash
cargo test -p vifast-ui-proto -p vifast-gateway-core -p vifast-uigw
cargo run -p vifast-uigw -- serve --bind 127.0.0.1:8787
cargo run -p vifast-uigw -- agent --url ws://127.0.0.1:8787/ws?role=agent --cmd "ls /"
```

### Cổng kiểm toàn hệ thống (chạy cục bộ, không dùng GitHub Actions — `D2-241`)

```bash
./bin/vifast check          # fmt + clippy (3 workspace) + R1..R5 + ABI/IDL/doc/evidence checkers
./bin/vifast gate --dev     # T1: kiểm tích hợp nhanh — không phải full gate
./bin/vifast gate --fast    # T2: cổng đầy đủ trên ứng viên tích hợp
./bin/vifast nightly --core # L1-full 400k + Miri + mutants (không soak)
./bin/vifast status         # HEAD, dấu vân tay build-inputs, ảnh mới nhất
```

---

## 3. Đọc tiếp

| Mục đích | Tài liệu |
|---|---|
| Bắt đầu phiên AI Agent | [`AGENTS.md`](AGENTS.md), [`agent/STATE.md`](agent/STATE.md), [`agent/NOW.md`](agent/NOW.md) |
| Bản đồ tài liệu 4 tầng | [`docs/README.md`](docs/README.md) |
| Lộ trình Headless UI Gateway | [`docs/ROADMAP.md`](docs/ROADMAP.md) & [`agent/DEMAND.md`](agent/DEMAND.md) |
| Kiến trúc & hiện trạng từng tầng | [`docs/hien-trang/00-kien-truc-va-crate.md`](docs/hien-trang/00-kien-truc-va-crate.md) .. [`05-ui-gateway.md`](docs/hien-trang/05-ui-gateway.md) |
| Nhập môn 5 phút | [`docs/hien-trang/06-nhap-mon.md`](docs/hien-trang/06-nhap-mon.md) |
| Bảng ABI (tự sinh từ `spec/`) | [`docs/abi.md`](docs/abi.md) |
| Thiết kế v2 & quyết định gốc (đọc-only) | [`docs/v2/ViFastOs-v2-thiet-ke.md`](docs/v2/ViFastOs-v2-thiet-ke.md), [`docs/QUYET-DINH-sau-review.md`](docs/QUYET-DINH-sau-review.md) |
| Lưu trữ v1 (đọc-only, tag `v1-archive`) | [`docs/v1/README.md`](docs/v1/README.md), [`docs/v1/KNOWN-ISSUES.md`](docs/v1/KNOWN-ISSUES.md) |

---

## 4. Giấy phép

Mã nguồn: **MIT OR Apache-2.0** (xem [`THIRD-PARTY.md`](THIRD-PARTY.md)).
Lịch sử tài liệu trước đợt dọn lưu tại tag Git `docs-archive-2026-12`; v1 đóng băng tại tag `v1-archive` (`ca2eaf5`).
