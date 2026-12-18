# AGENTS.md — luật làm việc trong repo ViFastOs

Cập nhật: 2026-12-15 (`D2-372`: bỏ `docs/v1|v2`, gọn tài liệu, tối ưu vòng lặp) (`D2-371`: dọn tài liệu 4 tầng ngữ cảnh + Headless UI Gateway & tiến hoá kernel theo nhu cầu).
Nguồn sự thật vòng vá: [`docs/QUYET-DINH-sau-review.md`](docs/QUYET-DINH-sau-review.md) (**QD**).
Dòng ViScript đã tách sang repo riêng — xem [`VISCRIPT.md`](VISCRIPT.md).

## 1. Thứ tự nguồn sự thật (đứng trước thắng)

1. **Code + harness** (`bin/`, `kernel/`, `user/`, `lib/`, `sim/`, `boot/`, `tools/`, `test/`).
2. **`spec/`** — `spec/abi.toml`, `spec/kernel.toml`, `spec/protocols/*.vidl`: nguồn duy nhất cho ABI/IDL; code sinh (`lib/vifast-abi`, `lib/vifast-idl`, `docs/abi.md`) không sửa tay (`D2-11`).
3. **`agent/DECISIONS.md`** — các quyết định D2 còn hiệu lực (toàn văn lịch sử ở tag `docs-archive-2026-12`).
4. **Tài liệu hiện trạng & thiết kế** — [`docs/README.md`](docs/README.md), [`docs/hien-trang/`](docs/hien-trang/00-kien-truc-va-crate.md) (QD thắng mọi tài liệu thiết kế; `docs/v1|v2` đã bỏ 2026-12-15, xem `docs/hien-trang/07-lich-su-v1-v2.md`).

Nhãn số liệu bắt buộc (QD §2.2 & §9 Q12): `[TK]` hằng số/ngân sách thiết kế (mặc định), `[GT]` giả thuyết, `[ƯL]` ước lượng cần đo, `[V1:CODE|ĐO|DOC]`. Tài liệu **không** chứa số đo viết tay — mọi số đo trích nguyên văn từ output máy (`verify-numbers.py`).

## 2. Khởi động phiên (4 tầng ngữ cảnh)

- **Tầng 1 (nạp mỗi phiên, tổng ≤ 400 dòng `[TK]`)**: `AGENTS.md`, [`agent/STATE.md`](agent/STATE.md), [`agent/NOW.md`](agent/NOW.md).
- **Tầng 2 (nạp khi task chạm)**: [`docs/ROADMAP.md`](docs/ROADMAP.md), [`agent/DEMAND.md`](agent/DEMAND.md), [`agent/QUEUE.md`](agent/QUEUE.md), [`agent/DECISIONS.md`](agent/DECISIONS.md), [`agent/BLOCKED.md`](agent/BLOCKED.md), và trang con tương ứng trong `docs/hien-trang/`.
- **Tầng 3 (bằng chứng máy)**: `agent/JOURNAL/K6-EVIDENCE-CURRENT.md`, `agent/JOURNAL/nightly/`, `agent/JOURNAL/k6r02/`.
- **Tầng 4 (lưu trữ Git ngoài cây)**: `git show docs-archive-2026-12:<path>`, `git show docs-archive-2026-12-18:<path>` (đợt dọn 2026-12-18: kế hoạch U1–U3, NOW/QUEUE cũ, nhật ký/nightly cũ) và `v1-archive` (`ca2eaf5`) — chỉ tra cứu lịch sử; `docs/v1|v2` đã bỏ khỏi cây (`D2-372`).

## 3. Chủ sở hữu tệp & quy tắc duyệt

| Tệp | Người ghi |
|---|---|
| `AGENTS.md`, `agent/QUEUE.md`, `agent/DECISIONS.md` | Agent 0 / người điều phối |
| `agent/STATE.md`, `agent/NOW.md`, `agent/DEMAND.md`, `agent/BLOCKED.md`, `agent/JOURNAL/` | Agent 2 / Lead (STATE cập nhật sau mỗi bước) |
| `spec/` | Chỉ task được Agent 0 ghi `APPROVED <YYYY-MM-DD> Agent 0` trong `QUEUE.md` (`D2-04`, `D2-22`) |

> **Agent 0 = người điều phối.** Khi dùng skill **`antigravity-planner`**, skill đó đóng vai **Agent 0** (tư vấn kiến trúc / lập kế hoạch thuần suy nghĩ, không đọc-sửa file hay chạy lệnh) — mọi quyết định phê chuẩn (`APPROVED`) và ghi `QUEUE.md`/`DECISIONS.md` vẫn thuộc Agent 0.
## 4. Cấm tuyệt đối (không có ngoại lệ "tạm thời")

1. **Sửa `spec/`** khi chưa có duyệt tường minh của Agent 0 (`D2-04`, `D2-22`).
2. Sửa `accept()` / kỳ vọng / snapshot của harness để test xanh.
3. Thêm `#[ignore]`, `#[should_panic]` để né, tắt test, hoặc bỏ ca khỏi danh sách chạy.
4. **Nới ngưỡng** (thời gian, seed, số ca đỏ, `MAX_IO`, `MAX_TCBS`, `MAX_OBJECTS`, ngân sách tĩnh `StaticStore`/`UntypedStore`).
5. **Retry** để qua cổng (`D2-07`). Flake ghi `T-INFRA` kèm log; chạy lại tối đa 1 lần chỉ để phân loại, không để lấy xanh.
6. Sửa `docs/QUYET-DINH-sau-review.md` (QD đọc-only). `docs/v1/` và `docs/v2/` **đã bỏ** khỏi cây 2026-12-15 (`D2-372`); toàn văn cũ đọc ở tag `v1-archive`/`docs-archive-2026-12`.
7. Thêm `unsafe` ngoài 5 vùng đóng (`boot/`, `kernel/vifast-plat-*`, `user/runtime/`, `lib/vifast-sync/`, `lib/vifast-objmem/` — `D2-17`); thêm `cfg(target_arch)` trong `kernel/vifast-core/` hoặc `lib/`.
8. Thêm phụ thuộc crate ngoài allowlist giấy phép [`deny.toml`](deny.toml) (`D2-21`, QD §9.3).
9. Đưa số đo viết tay vào tài liệu.
10. **Dùng GitHub Actions / CI trên GitHub** (`D2-241`): cấm tạo `.github/workflows/**`; mọi cổng chạy cục bộ trên máy đo.

## 5. Ràng buộc kỹ thuật & vòng Demand Ticket

- **Toolchain ghim Rust `1.100.0`** (`rust-toolchain.toml`, `kernel/rust-toolchain.toml`, `Cargo.toml`).
- **5 luật cấu trúc (`./bin/vifast rules`)**: R1 ≤ 1.500 dòng/tệp (`kernel/`, `lib/`, `sim/vifast-sim/src/`); R2 cấm `cfg(target_arch)` ở lõi/`lib/`; R3 header `SPDX-License-Identifier` (và sidecar `.license` cho `.json/.bin/.txt` trong `SCAN_DIRS`); R4 cấm phụ thuộc `crates/` (v1); R5 danh sách đóng `unsafe` + `check-user-raw-bypass.py`; E1 tên tệp hợp lệ NTFS (`check-filenames.py`).
- **Thay đổi kernel phải có nhu cầu thật (`D2-371`)**: trừ sửa lỗi đúng đắn/an ninh, mọi tính năng kernel mới phải dẫn tới một **Demand Ticket (`DM-xx`)** trong [`agent/DEMAND.md`](agent/DEMAND.md) có test đỏ-trước từ tầng trên (Headless UI Gateway / dịch vụ user).
- **Lõi thuần**: 0 global `static` cho trạng thái chính thức của `Machine<S, O>`; 0 driver/0 `vifast-virtio` trong `kernel/`; trace luôn bật (`D2-09`); test kernel không nằm trong ảnh sản phẩm (`D2-08`).

## 6. Cổng kiểm, L1, bằng chứng & lịch vận hành

```bash
./bin/vifast check                  # fmt + clippy (3 workspace) + R1..R5 + ABI/IDL/doc/evidence checkers
./bin/vifast t0                     # T0 nhanh trong lúc sửa (không phải cổng)
./bin/vifast gate --dev             # T1: tích hợp nhanh — bỏ nhóm selftest harness (KHÔNG phải full gate)
./bin/vifast gate --fast            # T2: cổng đầy đủ — bắt buộc trên ứng viên tích hợp / bàn giao
./bin/vifast nightly --core         # L1-full 400k + Miri + mutants (không soak; không chạy song song cổng khác)
bash tools/l1-tier.sh --tier smoke|medium|full
```

- **Ba tầng kiểm (`KT-242`, [`docs/guides/scope-matrix.md`](docs/guides/scope-matrix.md))**: T1 không được gọi là full gate; mỗi bước bỏ in rõ lý do. **T2 bắt buộc ngay** khi chạm: đồng bộ SMP/memory ordering/vòng đời đối tượng; page table/revoke/allocator; boot/linker/layout ảnh/toolchain; persist; sửa lỗi stress. Commit chỉ chạm Headless UI Gateway (`lib/vifast-ui-*`, `lib/vifast-gateway-core`, `tools/vifast-uigw`, `user/uigw`) có thể lặp bằng T0/T1 và gom T2 theo đợt tích hợp (`D2-371`).
- **Tái dùng bằng chứng (§6.3)**: danh tính bền của ảnh là `# build: algo=… inputs=… dirty=…` (nợ P20: không dùng sha256 xuyên thư mục). Sửa chỉ tài liệu hoặc crate ngoài bao đóng `kernel/` không đổi `inputs=` ⇒ giữ bằng chứng `nightly` cũ; thiếu/không chắc ⇒ chạy lại.
- **Lịch giờ DeepSeek (`D2-256`, chuẩn `UTC`, kiểm `date -u '+%u %H:%M UTC'`)**:
  - Cao điểm T2–T6 (`01:00–04:00`, `06:00–10:00 UTC`, 2×): chạy nặng cục bộ (T2 gộp, `nightly`, `l1-tier`), tối thiểu token LLM; cắt mở task mới trước 10 phút (`00:50`, `05:50 UTC`).
  - Thấp điểm T2–T6 (`04:00–06:00`, `10:00–01:00 UTC`) & Cuối tuần (T6 `10:00` → T2 `01:00 UTC`, 0,5×): phát triển, tối đa 4 slot worktree, sub-agent chạy T0/T1.

## 7. Commit, báo cáo & QEMU

- **Định dạng commit**: `[KT-##] <tóm tắt>`; chạy `cargo fmt`, giữ SPDX, lỗi logic phải có `.scn`/test đỏ trước (`D2-05`); hồi quy ⇒ **revert trước**, điều tra sau (`D2-03`). Push sau mỗi commit xanh; không tự đặt `VIFAST_ROLE=lead` hay `--no-verify` khi hook bảo vệ bật.
- **Bốn luật báo cáo Agent 0**: (1) số dán nguyên văn từ output cùng lệnh; (2) đổi phạm vi cổng ⇒ quét lại toàn bộ phạm vi; (3) "đã chứng minh" phải kèm ngay lệnh + output + loại cây (worktree sạch hay cây làm việc); (4) vế đỏ trên mã cũ (K7) chạy trên ảnh build từ commit cũ.
- **QEMU**: cấm `pkill -f qemu-system` toàn cục — chỉ giết PID do chính task tạo; tối đa 3 QEMU song song; sim dùng tối đa `core − 1`.
- **Trạng thái QUEUE**: đúng 4 giá trị `READY | BLOCKED | REVIEW | DONE`; mỗi task ≤ 3 giờ.
