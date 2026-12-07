# RECON W9 (`KT-421`/`KT-422`/`KT-423`/`KT-423b`) — 2026-12-01 17:53 JST

Đo trên `main @d5597551` (khi `KT-417k` đang BLOCKED). Chỉ đọc, 0 tệp repo sửa.

## Số đo hiện trạng
| Đại lượng | Giá trị | Nơi khai báo / máy kiểm |
|---|---|---|
| `dep_edges` | **3** (đóng băng 3, mới 0) | `v2/test/baseline/b1.1-ratchet.toml:20-24`; `check-api-boundary.py:1104-1141` |
| `driver_files` | **23** (đóng băng 23) | `b1.1-ratchet.toml:26-50`; quét `check-api-boundary.py:1143-1162` (`virtio_*`/`*tcp*`/`*_svc`) |
| `stale` | **0** | `check-api-boundary.py:1196-1197` |
| `kernel_service_files` | **chưa tồn tại** | phải thêm khoá vào `RATCHET_KEYS`/`load_ratchet`/baseline/`MINI_BASELINE_HEAD` |
| `EP_NAMES` | **17** (trần 17) | `check-boot-abi.py:102,107-125`; nguồn `proc_abi.rs:48-214` |

`# B1.1 ratchet: dep_edges=3 … driver_files=23 … stale=0` → XANH.

## Ước lượng từng task (đều **vượt trần 3 h**)
| Task | Bề mặt | Ước |
|---|---|---|
| `KT-421` (net) | 8 mục ratchet = 2.412 LOC + ngoài ratchet ≈ 5.162 LOC + mới 1.700–2.500 | **14–20 h** |
| `KT-422` (blk/fs) | 5 mục = 1.212 LOC + ngoài ≈ 6.267 LOC + mới 1.450–2.200 | **12–17 h** |
| `KT-423` (gpu/input/rng) | 8 mục = 2.704 LOC + ngoài ≈ 3.338 LOC + mới 1.500–2.500 | **13–18 h** |
| `KT-423b` (NVMe) | 0 dòng kernel nhưng mới 2.000–2.800 LOC | **9–13 h** |

## Chặn kiến trúc lớn nhất: **driver U-mode không có đường nhận thiết bị**
- `boot_caps` chỉ 3 trường (`spec/abi.toml:511-521`), **không** `Untyped`/`Frame`; `IOSpace.Attach(bdf)` chỉ *nhận* BDF, **không phát hiện** BDF.
- Ba phương án: (a) `boot_abi 3` thêm `dev_ecam` + untyped cho driver (task riêng `KT-420e`, 2,5 h, trước W9); (b) kernel mint `Frame(ECAM)`+`Frame(BAR)` lúc `Tcb.Exec` (phá đích 0 dòng của `KT-423b`); (c) bỏ đích "0 dòng kernel".
- **Đề xuất recon**: (a).

## Hai lỗi số học trong DoD
- DoD `KT-421` ghi `stale=8`, nhưng `stale` đếm **gộp dep+file**: trên nhánh sẽ là **11** nếu baseline chưa hạ. Tương tự `KT-423` = **11**. Chỉ `KT-422` (`stale=5`) đúng nếu baseline đã hạ ở `KT-421`.

## Thứ tự
**Buộc tuần tự** (chồng `Cargo.toml` 3 plat, `proc_abi.rs`, `expected.txt`, `product-riscv64.sh`, `check-boot-abi.py`; 421+423 chồng `check-api-boundary.py`):
`KT-421` → `KT-422` → `KT-423` → `KT-423b`, mỗi task merge + hạ baseline do **Lead** làm.

## Đề xuất tách 12 task ≤ 3 h (~32–42 h)
`KT-421`(+421b/421c), `KT-422`(+422b/422c), `KT-423`(+423c/423d/423e/423f), `KT-423b`(+423g/423h) — kèm 5 câu hỏi cho Agent 0 trong BLOCKED.
