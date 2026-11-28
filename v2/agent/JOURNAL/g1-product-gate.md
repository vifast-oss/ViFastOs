# G1 — boot ảnh sản phẩm hợp nhất trong cổng (2026-11-28)

- **Audit test 2026-11-28, G1 (CAO)**: `v2/test/boot/product-{riscv64,aarch64,x86_64}.sh` và
  `pmemsave-ring.sh` không cổng nào gọi; T2 chỉ *build* ảnh sản phẩm và boot ảnh
  `product-shell,script-input` ⇒ "ảnh sản phẩm vẫn boot" là **giả thuyết**, không phải bằng chứng
  cổng. Đường thật "byte từ thiết bị → IRQ → shell" + ảnh `product-all` (FS + netsrv U-mode + exec)
  chỉ có bằng chứng tay.
- **Nhánh**: `task/g1-product-gate` @`41e48069`, merge `091a82d7`.
- **Thay đổi**: bước **88** `gate --fast` (làn `sau6`, T2-only) chạy `product-riscv64.sh` — một boot
  `product-all` + ba ca âm (đồ thị feature, thiếu netsrv, thiếu netdev) + rev-gate danh tính bản
  dựng. `GATE_FAST_EXTRA_EXPECTED` 32→33; thêm tên vào `V2_T2_ONLY_STEPS` ⇒ T1 bỏ 16 bước
  (`T2_ONLY_STEPS_EXPECTED` 15→16).

## Bằng chứng

| Phép kiểm | Kết quả |
|---|---|
| T0 (QEMU, máy rảnh) `product-riscv64.sh` | **rc=0**, `rev-gate ACCEPT inputs=b15fc2f6 head=4fc8c3c8` |
| T1 `gate --dev` @`41e48069` | **PASS** `85/69/16/0`, 650 s (22:45:05–22:55:55 UTC); bước 88 bỏ đúng (skip 16) |
| T2 `gate --fast` @`091a82d7` | **FAIL 1/84** — bước 88 dừng sau **95 ms**: `product-riscv64.sh: TỪ CHỐI ĐO — máy đo đang giữ khoá (T2/soak của Lead)`. Nguyên nhân: `gate --fast` **giữ khoá máy đo**, còn ba runner sản phẩm **từ chối** khi khoá đang bị giữ (không đọc `V2_MEASURE_LOCK_DELEGATED_BY` như soak). Bước không hề boot — đây là lỗi **hạ tầng nối cổng**, không phải đỏ sản phẩm. |

## Kết luận: **revert** bước 88 (giữ cây xanh)

Merge `091a82d7` đã được **revert** (`a8ea4caf`) để `main` trở lại cây có T2 PASS (`09e69e4a`/`4fc8c3c8`);
bước 88 **chưa** được nối. Lý do: runner sản phẩm tự từ chối khi khoá máy đo bị giữ — đúng thiết kế
"một phép đo một chủ", nhưng cổng đã là chủ. Cách đóng đúng (đề xuất, chưa làm):

1. `gate --fast`/`nightly` export `V2_MEASURE_LOCK_DELEGATED_BY=<pid>` sau khi giữ khoá (cùng khuôn
   `nightly.sh` đang làm cho soak).
2. Ba runner `product-*.sh` đọc biến này: nếu có **và** pid khớp chủ khoá ⇒ chạy tiếp (không tạo khoá
   mới); nếu không ⇒ vẫn từ chối. Thêm ca âm: env rỗng ⇒ vẫn TỪ CHỐI.
3. Khi đó mới nối bước 88 (và cân nhắc `product-aarch64/x86_64` vào nightly thay vì T2).

## Nợ G1 phần (b) — trung thực

- Chưa nối `product-aarch64.sh`, `product-x86_64.sh`, `pmemsave-ring.sh` vào cổng/nightly (ước lượng
  thêm ~2 phút QEMU mỗi lượt T2; nên đưa vào `nightly --soak` thay vì T2).
- Chưa thêm `--selftest` cho phần **validator** của ba runner sản phẩm: hiện chúng kiểm log thật
  (không phải fixture), nên `check-selftest-wiring.py` không coi là mồ côi — nhưng khi ai sửa
  validator, không có ca âm bảo vệ. Đề xuất: thêm `--red-selftest` (fixture log hỏng phải bị từ chối)
  như `hardening-max.sh` đã làm, rồi mới khai `--selftest`.
