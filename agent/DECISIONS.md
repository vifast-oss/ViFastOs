# DECISIONS — Các quyết định D2 còn hiệu lực

> **Lưu trữ toàn văn**: quyết định chi tiết từ `D-01..D-08`, `D2-01..D2-370` được bảo tồn bất biến tại
> tag Git **`docs-archive-2026-12`** (`git show docs-archive-2026-12:agent/DECISIONS.md`) và
> [`archive/DECISIONS-pre-D2-200.md`](archive/DECISIONS-pre-D2-200.md) (ghim bởi `K6-EVIDENCE-CURRENT.md`).
> Tệp này chỉ giữ **luật đang có hiệu lực** để agent tra cứu nhanh, tránh nhiễu lịch sử.

---

## 1. Luật nền bất biến (D2-01..D2-95)

- **D2-03**: Hồi quy ⇒ **revert trước**, điều tra sau.
- **D2-04 / D2-22**: Mọi thay đổi `spec/` (ABI/IDL) phải qua Agent 0 duyệt bằng dòng `APPROVED` trong `QUEUE.md`.
- **D2-05**: Mọi sửa lỗi logic phải có test / `.scn` **đỏ-trước** chứng minh lỗi trước khi vá.
- **D2-07**: Cấm retry để qua cổng; flake ghi `T-INFRA` kèm log.
- **D2-08 / D2-09**: Test kernel không nằm trong ảnh sản phẩm; trace luôn bật, không có cờ tắt.
- **D2-11**: Code và `docs/abi.md` sinh từ `spec/` (`vifast-gen`, `vifast-idl`) không sửa tay.
- **D2-17**: Danh sách đóng `unsafe`: `boot/`, `kernel/vifast-plat-*`, `user/runtime/`, `lib/vifast-sync/`, `lib/vifast-objmem/`. Cấm `cfg(target_arch)` trong `vifast-core` và `lib/`.
- **D2-21**: Phụ thuộc crate phải nằm trong allowlist giấy phép [`../deny.toml`](../deny.toml) (`check-licenses.py`).

## 2. Kỷ luật cổng, bằng chứng & vận hành (D2-108..D2-354)

- **D2-108..118 (OD-K6-5 / `verify-numbers.py`)**: 5 luật máy (1, 2, 3, 7, 8) kiểm số liệu trong `agent/reports/*.md` và `docs/guides/k6-*.md` — mọi số đo phải nằm trong khối `scope=<log>` trích nguyên văn từ log đã commit.
- **D2-230 (`check-filenames.py`)**: Tên tệp/thư mục tracked phải tương thích Windows/NTFS.
- **D2-235 / D2-245**: Số bước `check` và `gate --fast` chốt cứng trong `bin/lib/consts.sh` (fail-closed).
- **D2-241**: **Cấm GitHub Actions** (`.github/workflows/**`); mọi cổng chạy cục bộ trên máy đo.
- **D2-243 / D2-248**: Khoá độc quyền cấp máy đo `tools/measure-lock.sh`; hai lớp khoá T0/T1 vs T2/nightly.
- **D2-256**: Lịch vận hành theo khung giờ DeepSeek (giờ cao điểm chạy nặng cục bộ, thấp điểm/cuối tuần phát triển).
- **D2-259..323**: Kiến trúc 5 tầng sạch đã hoàn tất — bố cục phẳng (`v2/` = 0, `check-no-v2-prefix.py`), Lõi Kép `StaticStore`/`UntypedStore` (0 global `static`), 0 driver trong kernel (ratchet B1.1), 3 `Cargo.lock` đồng bộ (`check-lockfile-sync.py`), `user/` là workspace Cargo thật với `forbid(unsafe_code)` + R5 (`check-user-raw-bypass.py`).
- **D2-342 (`scope-matrix.sh`)**: Ma trận chọn tầng kiểm T0/T1/T2/nightly theo phạm vi tệp chạm.
- **D2-343..349 (K6R)**: Bằng chứng nightly nằm trong repo (`check-nightly-evidence.py`), bảng K6 kiểm máy (`check-k6-evidence.py`), baseline parity kiểm máy (`check-parity-baseline.py`), danh tính build `# build:` kiểm máy (`check-build-identity.py`, nợ P20).

## 3. Quyết định gần nhất (D2-364..D2-371)

- **D2-364 (`KT-726`)**: `PowerControl` dùng **SBI SRST** (`0x53525354`, đọc `sbiret` ở `a1`), bỏ leaf MMIO `sifive,test` (tránh chiếm `root[0]` scratch `ktest`).
- **D2-365 (`KT-727`)**: SMP đo tới 8 hart S-mode (`product-smp.sh`); U-mode trần 2 hart theo thiết kế `KT-473c`.
- **D2-366 / D2-367 / D2-368 (`KT-728..730`)**: UEFI boot tới shell thật trên `aarch64` AAVMF và `x86_64` OVMF; shell sản phẩm không chết khi hết ngân sách `yield`; nhận tài liệu kiến trúc Headless UI Gateway (`agent/JOURNAL/kien-truc-headless-ui-gateway.md`) vào kế hoạch.
- **D2-369 (`KT-731`)**: `spawn(path, argv)` 0-ABI (`proc_spawn.rs`, `SPAWN_BEGIN`/`SPAWN_REPLY`, `argv[0]=path` chỉ spawn, `spawn.sh` nối T2 id 108).
- **D2-370 (`KT-732`)**: Revert Q-11A hotplug PCIe khỏi `main` (QEMU 11.1.3 không lộ ECAM khi `device_add` + `pci_wire.rs` vượt 1.500 dòng); giữ nhánh `task/q11-hotplug`.
- **D2-371 (2026-12-13 — Người điều phối duyệt kế hoạch dọn tài liệu 4 tầng + Headless UI Gateway & vòng tiến hoá theo nhu cầu)**:
  1. **Dọn tài liệu 4 tầng ngữ cảnh**: lưu trữ nguyên trạng trước dọn tại tag **`docs-archive-2026-12`**; xoá tài liệu lịch sử/trùng lặp/log không ghim khỏi cây làm việc; giữ toàn bộ tập khoá luật (`AGENTS.md` §4) và tập ghim cổng (`numbers-policy`, `criteria`, `counters`, `K6-EVIDENCE-CURRENT`, `k6r02`, 3 lượt nightly ghim); thay bộ `docs/` v1 bằng `docs/README.md`, `docs/ROADMAP.md`, `docs/hien-trang/00..06`; tinh gọn `AGENTS.md`/`DECISIONS.md`/`QUEUE.md`/`BLOCKED.md` + bổ sung `agent/NOW.md` và `agent/DEMAND.md`; nối checker `tools/check-doc-links.py` (link gãy + ngân sách dòng Tầng 1) vào `vifast check`.
  2. **Kiến trúc Headless UI Gateway (pha G0→G5)**: tách lõi thành crate `no_std + alloc`, `forbid(unsafe_code)`, 0 phụ thuộc ngoài (`lib/vifast-ui-proto`, `lib/vifast-gateway-core`) dùng chung giữa chế độ **hosted** (`tools/vifast-uigw` — lặp tính bằng giây với Web UI DOM thuần + Agent CLI) và service U-mode trong ViFastOs (`user/uigw`, pha G1 qua khung COBS/serial). Protocol UI thuộc user-space, **không** đưa vào `spec/abi.toml`.
  3. **Vòng phát triển kéo theo nhu cầu (Demand-Driven)**: thay đổi tính năng mới ở `kernel/` phải có phiếu `DM-xx` kèm test đỏ-trước trong `agent/DEMAND.md`; tạm dừng Track Q (như `KT-732` hotplug) khi chưa có nhu cầu. Commit chỉ chạm Headless UI Gateway lặp bằng T0/T1 và gom T2 khi tích hợp; không nới bất kỳ luật nào của `AGENTS.md` §4/§6.1.

## 4. Tái cấu trúc 2026-12-15 — bỏ v1/v2, gọn tài liệu, nhanh vòng lặp (D2-372..)

- **D2-372 (2026-12-15 — Người dùng cấp quyền Agent 0: "chưa phát hành gì nên có thể tái cấu trúc")**:
  1. **Bỏ `docs/v1/` và `docs/v2/` khỏi cây**: repo chưa phát hành — không còn hai thế hệ v1/v2.
     Hai kho này **chỉ** là lịch sử; nội dung còn giá trị đã chắt vào `docs/hien-trang/`, `docs/guides/`
     và `spec/`. Lịch sử vẫn đọc được ở tag `v1-archive` / `docs-archive-2026-12`.
  2. **Bỏ luật cấm-sửa-v1** (`AGENTS.md` §4.7) và mọi tiêu chí/thuộc tính trỏ `docs/v1|v2` trong
     `test/rules/criteria.toml`, `test/rules/selfbreak.sh`, `tools/verify-numbers.py`,
     `tools/doc-inventory.py`, `tools/mutants.py`.
  3. **`spec/v1-parity.toml` giữ nguyên tên + nội dung** (416 dòng, 28 lệnh shell là tiêu chí K6 đang
     dùng bởi `test/parity/run.sh`); chỉ **bỏ phần dẫn nguồn `docs/v1/...`** không còn tồn tại — nguồn
     thay thế là chính `spec/` + log parity.
  4. **Tài liệu cũ chắt lọc trước khi bỏ**; không bỏ tệp nào còn được **một cổng** đọc.
  5. **Tối ưu vòng lặp kiểm thử** trong khuôn §4.4: không nới ngưỡng, không bỏ ca, không retry; chỉ
     gộp bước trùng, đặt song song nơi tài nguyên cho phép, và bỏ bước đã bị bước khác chứng minh.

## 5. Kế hoạch OS cơ bản có giao diện (`D2-373`..)

- **D2-373 (2026-12-15 — Người dùng uỷ quyền tự quyết định kế hoạch thực thi hệ điều hành cơ bản có giao diện cho agent khác thực thi)**:
  1. **Phê chuẩn lộ trình 3 chặng `U1 → U2 → U3`** (`KT-819..KT-831`, đặc tả chi tiết tại [`../docs/KE-HOACH-OS-CO-BAN-GIAO-DIEN.md`](../docs/KE-HOACH-OS-CO-BAN-GIAO-DIEN.md)):
     - **U1 (`KT-820..KT-824`)**: ưu tiên làm ngay để dùng được OS cơ bản qua Web Desktop trên đĩa bền (`./bin/vifast ui os`) với **0 dòng `kernel/`, 0 dòng `spec/`** (lặp T0/T1, gom 1 T2 tại `KT-824`, `NIGHTLY=reuse-ok`).
     - **U2 (`KT-740` M2/M3, `KT-825..KT-827`, `KT-741`, `KT-742`)**: mở `DM-02`, `DM-13`, `DM-14` và khép `DM-11` trên `fssrv` để OS chạy đa tiến trình dài hạn.
     - **U3 (`KT-828..KT-831`)**: giao diện đồ hoạ native tương tác (`product-desktop`, `./bin/vifast ui desktop`) dùng chung `vifast-ui-proto` giữa màn hình QEMU + Web + Agent.
  2. **Bảo toàn tuyệt đối profile Mission (`StaticStore`)**: mọi mở rộng `MAX_PROCS` (`DM-02`), pool `spawn` (`DM-13`) và ảnh `product-desktop` chỉ áp dụng trên **`profile-general`**; 0 nới hằng Mission (`AGENTS.md` §4.4).
  3. **Giữ khoá `spec/` (`D2-04`, `D2-22`)**: gói `KT-819..KT-831` đi theo đường **0-ABI**; nếu phát sinh nhu cầu sửa `spec/protocols/term.vidl` (`DM-04`) hoặc `fs.vidl` (`DM-06`) thì chỉ mở khi có test đỏ-trước và duyệt riêng.
  4. **Kỷ luật gom cổng (`D2-342`, `D2-371`)**: cụm kernel U2 chạy kiểm hẹp khi phát triển rồi gom **1 lượt T2 `--no-cache` + 1 lượt `nightly --core`** sau khi hợp nhất (`KT-827`).

