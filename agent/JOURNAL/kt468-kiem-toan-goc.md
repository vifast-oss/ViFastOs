# `KT-468` — kiểm toán bố cục gốc sau `KT-467` (Lead, 2026-12-08)

## Đã kiểm

| Mục | Kết quả |
|---|---|
| `git ls-files v2/` | **0** tệp (bố cục phẳng hoàn toàn) |
| `tools/no-v2-prefix-allow.txt` | **0** mục khai báo (chỉ header) — trần đã hạ về rỗng |
| `.github/workflows` | **không có** (đúng `D2-241`) |
| `bin/vifast` + wrapper `bin/v2` | chạy được (`bin/v2 --help` rc=0) |
| `docs/guides/*.md` | 41 tệp (tài liệu v2 đã chuyển từ `v2/docs/`) |
| Số tệp theo khối | kernel 423 · user 146 · lib 157 · sim 89 · boot 23 · bin 24 · test 153 · tools 54 · agent 491 |
| `spec/abi.toml`, `spec/kernel.toml` | path-only, SHA `[[legacy]]` giữ nguyên; `gen-check`/`idl-gen-check` PASS |
| Cổng | `./bin/vifast check` 52/52; **T2 87/87 PASS `@ea43a1ff`**; `verify-numbers ok=5`; `algo-strict 15/15`; ktest thật 9 suite PASS |

## Nợ ghi nhận (không chặn)

- `spec/v1-parity.toml` còn 8 tham chiếu `v2/`: **3 trường dữ liệu** (`runner`, `image_test`,
  `image_product`) và **5 chuỗi văn bản lịch sử** (`reason`/`note` trích log cũ). `test/parity/run.sh`
  chỉ đọc đường dẫn tệp TOML, không đọc các trường này; `D2-320` chỉ cho sửa `spec/abi.toml` +
  `spec/kernel.toml` ⇒ **giữ nguyên**, ghi nợ cho task sau nếu muốn sạch tuyệt đối.
- `docs/v1/**`, `docs/v2/**`, `agent/JOURNAL/**`, `agent/reports/**` còn chữ `v2/` trong văn bản
  lịch sử — **đóng băng**, không sửa.
- Comment/docstring trong mã còn nhắc `v2/` (không thực thi); checker chỉ chặn vị trí thực thi.

## Vì sao phải đo lại Mức D

`KT-467` buộc đổi `VBREV_ALGO` `kt134-v5` → `kt134-v6` (`git mv` đổi chuỗi đường dẫn đi vào dấu
vân tay) ⇒ **mọi bằng chứng ảnh/soak cũ không còn so sánh được**. Lượt Mức D (L1-full + Miri +
mutants + soak 4 profile + 3 ảnh sản phẩm) phải chạy lại trên `VBREV` mới, theo khung Cao điểm
`10:00–13:00 JST` (`D2-256`), rồi mới chốt A/B cuối trong `reports/KT-468-do-luong-cong.md`.
