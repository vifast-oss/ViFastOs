# Lưu trữ tài liệu lịch sử (nguyên gốc repo)

Ngày 2026-12-07, `KT-465` (`D2-320`, Giai đoạn 4.5 "Dọn sạch gốc repo & nén `agent/`") chuyển
**nguyên văn** 15 tệp `.md` lịch sử ở gốc repo và thư mục `review/` vào đây. Không tệp nào bị sửa
nội dung: `git diff --cached --summary -M` ghi **100 %** cho cả 19 tệp, và từng tệp khớp byte với
tag bất biến `archive/journal-pre-kt425` (commit `d04e3e12`).

## 1. Mười lăm tệp `.md` ở gốc repo đã chuyển

| Tệp | Loại |
|---|---|
| `BAN-GIAO-VS3-VA-CONG-THAI-HOC-2026-11-17.md` | bàn giao |
| `BAN-GIAO-ViScript-CHO-AGENT0.md` | bàn giao |
| `BAO-CAO-CHECKPOINT-KT242-2026-11-20.md` | báo cáo |
| `BAO-CAO-CUOI-TUAN-KT243-2026-11-22.md` | báo cáo |
| `BAO-CAO-DEM-AGENT1-CHO-AGENT0-2026-11-17.md` | báo cáo |
| `CHEAT-SHEET-ViScript.md` | tài liệu ViScript (dòng đã tách repo riêng) |
| `KE-HOACH-CHOT-23f.md` | kế hoạch đã chốt (snapshot 23f) |
| `PHIEU-GUI-AGENT0-2026-11-20-PERF.md` | phiếu |
| `PHIEU-QUYET-DINH-GUI-AGENT0-2026-11-18.md` | phiếu |
| `REVIEW-AGENT1-CHO-AGENT0-2026-11-16f.md` | thư review |
| `TRA-LOI-AGENT1-CHO-AGENT0-2026-11-16.md` | thư trả lời |
| `TRA-LOI-AGENT1-CHO-AGENT0-2026-11-16d.md` | thư trả lời |
| `TRA-LOI-AGENT1-CHO-AGENT0-2026-11-16e.md` | thư trả lời |
| `TRA-LOI-AGENT1-CHO-AGENT0-2026-11-16g.md` | thư trả lời |
| `ViFastOs-dossier.md` | dossier v1 (snapshot 2026-11-12) |

## 2. Thư mục `review/` đã chuyển

`review/GUI-AGENT0.md` + `review/agent0/{GOI-ABI-KIEN-TRUC.json,GOI-ABI-KIEN-TRUC.md,GOI-ABI-V1_1.md}`.

## 3. Khôi phục

```bash
# Một tệp gốc (trước khi chuyển)
git checkout archive/journal-pre-kt425 -- ViFastOs-dossier.md
# Cả thư mục review/
git checkout archive/journal-pre-kt425 -- review/
```

## 4. Hệ quả liên kết (đã biết, không sửa vì tài liệu đích bị đóng băng)

- `spec/abi.toml:589` và `spec/kernel.toml:19,117` vẫn ghi nguồn `review/agent0/…` (provenance);
  `./v2/bin/vifast-gen --check` vẫn PASS vì spec không kiểm tra sự tồn tại của đường dẫn nguồn.
- `docs/v1/KNOWN-ISSUES.md:4`, `docs/v2/ViFastOs-v2-thiet-ke.md:3`, `v2/agent/reports/K1C-DOD.md:43`
  nhắc tên `ViFastOs-dossier.md` theo đường dẫn gốc cũ.
- `README.md:128` còn dòng mô tả thư mục `review/` trong sơ đồ repo.
- `v2/agent/DECISIONS.md`/`QUEUE.md` còn nhắc tên các tệp cũ trong văn bản lịch sử (giữ nguyên văn).
