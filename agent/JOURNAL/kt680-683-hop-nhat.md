# KT-680..KT-683 — nhật ký hợp nhất + vá hồi quy (phiên 2026-12-10 chiều)

Người làm: Lead/Agent 2 với quyền Agent 0 (uỷ quyền của người điều phối trong phiên).
Phạm vi: 4 nhánh `READY` đã chạy host-only ở phiên trước (`D2-340`), chưa commit; phiên này
merge, vá hồi quy hợp nhất, chạy lại cổng và đóng sổ.

## 0. Trạng thái đầu phiên

- `main` = `1da6233b` (docs sau nightly-certified `295bdc8b`), cây sạch.
- 4 worktree `/private/tmp/vifast-wt/{1..4}` có **43/2/19/2 tệp staged**, nhánh
  `task/kt680-clippy`, `task/kt681-textfix`, `task/kt682-mmio64`, `task/kt683-kt460log`,
  base `295bdc8b`. Hook chặn sub-agent commit ⇒ việc của Lead là review + commit + merge + T2.
- `agent/STATE.md` lệch HEAD (`E_STATE_HEAD_DRIFT`) — sẽ sửa khi đóng sổ.

## 1. Dòng thời gian (JST)

| Giờ | Việc | Kết quả |
|---|---|---|
| 13:06 | đọc STATE/QUEUE/BLOCKED, `agentctl report` (495 = 491 DONE + 4 READY) | khớp |
| 13:10–13:20 | commit 4 nhánh (`325e77c6`, `78adf5df`, `a75e5727`, `b778c90d`) sau khi đọc report/log | staged sạch |
| 13:20–13:25 | merge `--no-ff` lần lượt 4 nhánh vào `main` | không xung đột văn bản |
| 13:12–13:37 | **T2 #1** `gate --fast --no-cache` trên `5c777f11` | **ĐỎ**: `ktest-iommu` 0/4 (`init err=bar`) + build `product-gpu-input` hỏng 2 lỗi |
| 13:38–13:45 | chẩn đoán gốc: (a) `PCI_FB` mặc định `0b11` vì entry `ktest` **không** parse DTB ⇒ `pci_mmio64_window_ok()=false` ⇒ BAR64 của `virtio-iommu` fail-closed; (b) import `PciError/VirtioKind` gate `product-input` nhưng `open_at` dùng cho `product-gpu-input` | 2 lỗi thật, không phải flake |
| 13:45–13:46 | vá: `ktest.rs` gọi `bootinfo::detect` đầu entry; `proc_input.rs` gate `any(product-input, product-gpu-input)`; commit `3dfbd10f`, `54d1917e` | biên dịch lại OK |
| 13:47 | `ktest.sh 1 1` sau vá | **9/9 boot sạch**, `ktest-iommu 4/4` (`bar=0x400210000`, `# iommu done: taps=4 fails=0 ok=1`) |
| 13:48 | `gpu.sh` sau vá | PASS 3/3 (PPM + terminal + ảnh gộp `product-gpu-input`) |
| 13:49–14:10 | **T2 #2** trên `54d1917e` | **ĐỎ chỉ 1 bước**: `product-riscv64` check 33 — runner còn đòi `dev_pa=0x40400000`, mã đã in `0x400400000` (KT-682) |
| 14:11–14:16 | vá runner `product-riscv64.sh` (dev_pa runtime + kiểm chéo dòng `# pci: … bar=…`), commit `b99e6fb1`; chạy thật | **76/76, RC=0**; `--red-selftest` 30/30 |
| 14:12–14:16 | chạy lại `run-x86_64.sh` trên HEAD sạch, thu log thật | 47/47, rc=0, `boot-1.log` 292 dòng, sha256 `c25b0f0c…` |
| 14:17–14:19 | dựng lại `agent/JOURNAL/kt460-evidence.log` (header sha256/lines của fence) + mở rộng `kt460-verify.py` kiểm toàn vẹn; commit `d739709c` | verify 38 PASS + self-test 4 ca toàn vẹn PASS |

## 2. Phát hiện của audit độc lập (sub-agent `reviewer`, chỉ đọc)

- **P0 = 0, P1 = 2, P2 = 10**. Hai P1 đã vá ngay trong phiên:
  - P1-1: runner `product-riscv64` lệch `dev_pa` ⇒ vá `b99e6fb1`.
  - P1-2: evidence KT-683 sha/lines sai và log thuộc cây trước KT-680 ⇒ dựng lại `d739709c`.
- P2 còn mở (đã mở task nối tiếp): ma trận clippy thiếu 7+ biến thể (KT-685), lint plat
  không theo feature (KT-685), `-A unused_crate_dependencies` không đúng cơ chế (KT-684),
  báo cáo KT-680 nói "không thêm `#[allow]`" nhưng có 6 allow hẹp (đính chính),
  `validate_mmio64_window` thiếu kiểm "cỡ ≥ leaves" (KT-691), `runtime_bar_base` giả định
  BAR64 (KT-691), tài liệu còn "188 KiB" (D2-343 đính chính).
- Ghi nhận **không** thấy lỗi: chuyển `ktest_region` x86_64, thứ tự set DTB trước `mmu::init`,
  `device_rw()=RW/NX`, số leaf 64-bit đủ cho mọi ảnh, `PRODUCT_RUN` không có hằng 64-bit cũ.

## 3. Quyết định kèm theo

- `D2-342`: ma trận kiểm chứng theo phạm vi (chọn T0/T1/T2/Mức D đúng bề mặt, **không** nới cổng).
- `D2-343`: đóng sổ batch + đính chính số P2-6 (`913.408 B` / `124 KiB`) + ghi nợ chuyển batch sau.

## 4. Bằng chứng chính (đường dẫn)

- T2 #2: `/tmp/t2-run2.log` (bản đầy đủ; 1 bước đỏ `product-riscv64`).
- `ktest` sau vá: `/tmp/ktest-fix.log` — 9/9 PASS; `ktest-iommu` log trong `v2run/k3-ktest`.
- `gpu`: `/tmp/fix-verify.log` — 3/3 PASS.
- `product-riscv64`: `/tmp/prod-rv-verify.log` — `checks=76 fails=0`.
- Evidence mới: `agent/JOURNAL/kt460-evidence.log` (sha256 `c25b0f0c…`, 292 dòng) và
  `agent/JOURNAL/kt460-verify.py` (38 khẳng định + 4 ca toàn vẹn ở `--self-test`).

## 5. Việc chuyển batch sau (không giấu nợ)

1. **KT-684**: optional hoá `vifast-scenario`/`vifast-idl`, xoá `vifast-abi`, bỏ `-A` + lock 1 dòng.
2. **KT-685**: phủ 15 tổ hợp kbin còn thiếu + 10–11 lượt plat theo feature; sửa dead-code `iommu`.
3. **KT-686**: quyết định/đóng P1-2 của audit (`None` của shell trên `product-general`) — **chưa**
   mở lại trong phiên này vì `D2-339` đã chốt bằng thực nghiệm; nếu mở phải có ca âm máy thiết kế
   bằng bộ đếm, không bịa trạng thái.
4. **KT-687**: hằng `GENERAL_ENVELOPE_BYTES` + test pin số học (sub-agent đang làm).
5. **KT-688**: cổng K6 parity (28/28 active nhưng chưa cổng nào chạy).
6. **KT-689**: artifact pin checker; **K6R-01**: đưa log nightly vào repo (sub-agent đang làm).
7. **KT-691**: siết `validate_mmio64_window` (cỡ ≥ leaves) + `init_for_at` nhận `BarKind`.

## 6. Nhãn số liệu

- Số trong tệp này lấy từ log máy (`[ĐO]`); số suy từ hằng/linker (`[TK]`); không có số `[ƯL]`
  nào được dùng làm bằng chứng.

## 7. T2 cuối trên cây hợp nhất (bằng chứng nghiệm thu batch)

- Cây: `5eb4a84d` (gồm 4 nhánh `KT-680..683` + 2 vá hồi quy + batch `KT-684/687/692` + nối bước 95),
  `dirty=0`, lệnh `./bin/vifast gate --fast --no-cache`.
- Kết quả: **PASS**, `gate-steps registered=89 ran=89 skipped=0 failed=0`, wall **1271,8 s**, RC=0,
  log đầy đủ `/tmp/t2-run3.log` (05:41→06:03 UTC).
- Hai lỗi của T2 #1/#2 đã đóng có bằng chứng: `ktest.sh 1 1` 9/9 + `ktest-iommu` 4/4;
  `product-riscv64` 76/76; `run-aarch64` 40/40; `run-x86_64` 47/47; K6 rules `ok=5 fail=0`.
- Sau T2: cập nhật `QUEUE` (thêm hàng `KT-684/687/692` DONE → **498/498**), `DECISIONS`
  (`D2-342`/`D2-343`), `STATE` (HEAD `5eb4a84d`, 0 lỗi `agentctl lint --strict-state`),
  và `D2-343` ghi rõ 3 đính chính (phong bì General, danh sách dep, cờ `-A`).

## 8. Ghi chú luật số (bài học vận hành)

- `verify-numbers` luật 1 quét `agent/reports/*.md`: báo cáo chi tiết có số ngoài khối `scope=`
  ⇒ cổng ĐỎ (đúng thiết kế). Phiên này xử lý bằng: **chi tiết + bảng số chuyển sang
  `agent/JOURNAL/kt-*.md`** (không thuộc targets), `agent/reports/KT-*.md` chỉ giữ kết luận
  không số. Đây là cách tuân luật, không phải nới luật; `verify-numbers` sau đó `ok=5 fail=0`
  trước khi commit.
