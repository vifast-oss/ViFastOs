# Bản đồ tài liệu ViFastOs

Tài liệu trong repo tổ chức thành **4 tầng ngữ cảnh** để AI agent chỉ nạp đúng thứ cần cho task hiện tại.
Bản gốc đầy đủ trước đợt dọn lưu bất biến ở tag Git **`docs-archive-2026-12`** (`git show docs-archive-2026-12:<đường-dẫn>`).

---

## Tầng 1 — Hợp đồng (nạp mỗi phiên)

| Tệp | Vai trò |
|---|---|
| [`../AGENTS.md`](../AGENTS.md) | Luật làm việc, nguồn sự thật, lệnh cổng, danh mục cấm |
| [`../agent/STATE.md`](../agent/STATE.md) | Khối trạng thái hiện tại duy nhất (HEAD, cổng, K6, số task) |
| [`../agent/NOW.md`](../agent/NOW.md) | Việc đang mở, ưu tiên hiện tại, 10 việc gần nhất |

## Tầng 2 — Tra cứu theo chủ đề (nạp khi task chạm)

| Tệp | Nội dung |
|---|---|
| [`ROADMAP.md`](ROADMAP.md) | Lộ trình hiện tại: **Headless UI Gateway** + tiến hoá kernel theo nhu cầu; **kế hoạch v0.1** ở §3g |
| [`../agent/DEMAND.md`](../agent/DEMAND.md) | Sổ **Demand Ticket (`DM-xx`)** — mọi thay đổi kernel mới phải đi từ nhu cầu thật |
| [`../agent/DECISIONS.md`](../agent/DECISIONS.md) | Các quyết định D2 **còn hiệu lực** (toàn văn lịch sử ở `docs-archive-2026-12`) |
| [`../agent/QUEUE.md`](../agent/QUEUE.md) | Sổ task đang hoạt động + đợt vừa chốt (máy đọc bởi `vifast-agentctl`) |
| [`../agent/BLOCKED.md`](../agent/BLOCKED.md) | Mục đang bị chặn và câu hỏi chờ duyệt |
| [`abi.md`](abi.md) | Bảng ABI **tự sinh** từ [`../spec/abi.toml`](../spec/abi.toml) bởi `bin/vifast-gen` — không sửa tay |
| [`hien-trang/00-kien-truc-va-crate.md`](hien-trang/00-kien-truc-va-crate.md) | Kiến trúc 5 tầng & bản đồ 3 workspace Cargo thật |
| [`hien-trang/01-kernel-core.md`](hien-trang/01-kernel-core.md) | Lõi `vifast-core`: Lõi Kép `KernelStore`, Cap/MDB, MCS, IPC, VSpace, IRQ/IOMMU |
| [`hien-trang/02-hal-va-boot.md`](hien-trang/02-hal-va-boot.md) | HAL 3 kiến trúc (`riscv64`/`aarch64`/`x86_64`), UEFI, `BootCapLayout`, `exec`/`spawn` |
| [`hien-trang/03-userland-va-driver.md`](hien-trang/03-userland-va-driver.md) | Workspace `user/`, giao thức `.vidl`, driver `forbid(unsafe_code)` |
| [`hien-trang/04-cong-kiem-va-van-hanh.md`](hien-trang/04-cong-kiem-va-van-hanh.md) | Cổng `bin/vifast` (T0/T1/T2/nightly), L1, tái dùng bằng chứng, xử lý sự cố |
| [`hien-trang/05-ui-gateway.md`](hien-trang/05-ui-gateway.md) | Kiến trúc Headless UI Gateway, protocol v1, bảo mật, vòng Demand Ticket và hướng v0.1 |
| [`hien-trang/06-nhap-mon.md`](hien-trang/06-nhap-mon.md) | Giải thích nhập môn ViFastOs (1 trang gọn) |
| [`hien-trang/07-lich-su-v1-v2.md`](hien-trang/07-lich-su-v1-v2.md) | Lịch sử v1 → v2 (đã bỏ khỏi cây, `D2-372`) |
| [`hien-trang/08-lich-su-u1-u3.md`](hien-trang/08-lich-su-u1-u3.md) | Chắt lọc kế hoạch `D2-373` (U1 → U3) & bài học vận hành; toàn văn ở tag `docs-archive-2026-12-18` |
| [`guides/scope-matrix.md`](guides/scope-matrix.md) | Ma trận chọn tầng kiểm theo phạm vi thay đổi (`D2-342`) |
| [`guides/edge-tls-dev.md`](guides/edge-tls-dev.md) | `KT-867` — TLS edge host **dev preview** (`tools/uigw-edge.py`), loopback guard, cảnh báo mô hình tin cậy (TLS ngoài ELF) |
| [`guides/quickstart.md`](guides/quickstart.md) | `KT-874/875` — quickstart v0.1: `./bin/vifast ui desktop`, đĩa mẫu, pairing Local `Alt+P/O/T/R`, token đọc từ `$LOGDIR/serial.desktop.log`, IME, audit, reboot |
| [`guides/workflow-agent.md`](guides/workflow-agent.md) | `KT-874/875` — workflow Agent: token/WSS strict `/ws`, lease/Confirm/audit, policy mặc định, trạng thái script `tools/workflow-agent-demo.sh` |
| [`guides/app-sdk.md`](guides/app-sdk.md) | `KT-874/875` — App SDK `vifast-ui-elm`, app ngoài process riêng (`KT-872`), Files/Processes/Editor/Notes trên SDK (`KT-873` + sửa cycle5) |
| [`guides/security-model.md`](guides/security-model.md) | `KT-874/875` — mô hình tin cậy: Local-seat, token/pairing + serial log, WS strict, loopback guard, audit head/anchor, app capability |
| [`guides/limits.md`](guides/limits.md) | `KT-874/875` — giới hạn đo được (ELF/heap/Editor/IME/Web/app) + nợ công khai; **số cổng cuối đã điền** (T2 118/118, nightly 3/3, soak 7/7, ELF merge 124/160) |
| [`releases/v0.1.0.md`](releases/v0.1.0.md) | `KT-875` — release notes v0.1.0 đã phát hành: môi trường, M0–M4, một lệnh + token qua serial log, IME, audit, giới hạn, **bằng chứng cổng cuối** (T2/nightly/soak/check/ELF/artifact/checksum/tag) |
| [`guides/k6-git-guard.md`](guides/k6-git-guard.md) | Quy ước hook `git-guard` và bảo vệ nhánh |
| [`guides/k6-machine-rules.md`](guides/k6-machine-rules.md) | Luật máy về số liệu (`verify-numbers.py`) |
| [`guides/scn-format.md`](guides/scn-format.md) | Định dạng kịch bản `.scn` cho L1/sim |

## Tầng 3 — Nguồn thiết kế khoá luật & bằng chứng máy

- **Khoá luật (`AGENTS.md` §4 — không sửa):**
  - [`QUYET-DINH-sau-review.md`](QUYET-DINH-sau-review.md) — quyết định gốc vòng vá
  - [`hien-trang/07-lich-su-v1-v2.md`](hien-trang/07-lich-su-v1-v2.md) — lịch sử v1 → v2 (đã bỏ khỏi cây, `D2-372`)
  - [`../spec/abi.toml`](../spec/abi.toml), [`../spec/kernel.toml`](../spec/kernel.toml), [`../spec/protocols/`](../spec/protocols/)
- **Bằng chứng máy ghim bởi cổng:**
  - [`../agent/JOURNAL/K6-EVIDENCE-CURRENT.md`](../agent/JOURNAL/K6-EVIDENCE-CURRENT.md) — bảng 22 mã K6 (`check-k6-evidence.py`)
  - [`../agent/JOURNAL/k6r02/baseline.toml`](../agent/JOURNAL/k6r02/baseline.toml) — baseline parity (`check-parity-baseline.py`)
  - `agent/JOURNAL/nightly/` — lượt nightly gần nhất & lượt K6 trích dẫn (`check-nightly-evidence.py`)
  - `agent/reports/` (các báo cáo lịch sử) — ghim SHA256 trong `test/rules/numbers-policy.toml`; sau `D2-372` **không còn** tệp `docs/guides/k6-*.md` nào bị ghim (các báo cáo KT cũ đã bỏ khỏi cây)

## Tầng 4 — Lưu trữ Git (ngoài cây làm việc)

- **`docs-archive-2026-12-18`**: đợt dọn 2026-12-18 — toàn văn `docs/KE-HOACH-OS-CO-BAN-GIAO-DIEN.md`, `agent/NOW.md` cũ, `agent/QUEUE.md` cũ, `agent/reports/BRIEFING-Agent0-G1G5.md`, nhật ký/kế hoạch/log cũ của `agent/JOURNAL/` và 27 lượt nightly cũ (giữ các lượt được ghim bằng chứng).
- **`docs-archive-2026-12`**: toàn bộ nhật ký `agent/JOURNAL/`, `agent/reports/`, `agent/archive/`, `docs/{00..11,reviews,audits,design}`, `KE-HOACH-KIEN-TRUC.md`, `review/` trước đợt dọn.
- **`v1-archive`** (`ca2eaf5`): mã nguồn v1 đầy đủ.
- **`docs-bundles-archive`**, **`archive/journal-pre-kt425`**: các đợt lưu trữ cũ hơn.
