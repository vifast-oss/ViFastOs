# Bài học T2 #50 — byte `0x00` trên console làm đỏ **năm** bước không liên quan

**Số đo**: T2 #50 trên `b33804e5`: `# gate-steps registered=103 ran=103 skipped=0 failed=5`
(`selftest runner ktest (KT-54)`, `QEMU aarch64`, `QEMU x86_64`, `QEMU hardening -cpu max`,
`QEMU product-all riscv64`), `# step-time-total 1085911 ms`.

## 1. Chuỗi nhân quả

`KT-739f` bản đầu cho shell in **khung nhị phân** `0x00 ++ COBS ++ 0x00` ra console. Kênh console
được mọi harness đọc bằng `grep`. Dấu hiệu đầu tiên, đúng một dòng:

```text
test/boot/ktest.sh: line 861: [: Binary file …/kt54-norm.2cAPLs matches: integer expression expected
```

`grep -c` gặp `0x00` ⇒ in `Binary file … matches` thay vì **số**, nên `[ "$n" -ge … ]` vỡ; các
validator "log tốt phải xanh" nhận `# umode: elf load` thiếu trường, `# ipi: mailbox` thiếu
`drained=`, `cr4` thiếu bit… — **năm** bước đỏ vì **một** quyết định định dạng. Cùng lúc, dòng
bằng chứng `# shell: ps-frame …` **không khớp** `^` của `grep` vì nó nằm ngay sau byte `0x00`
(không có `\n` phân dòng).

## 2. Sửa gốc (không nới luật nào)

1. **Console luôn là text**: shell in khung dưới dạng **hex** trên **một dòng**
   `# shell: ps-frame n=<n> bytes=<m> hex=<hex>` — không byte `0x00` nào ra console.
2. **Host giải lại**: `vifast_uigw::bridge::HexFrameScanner` giữ phần đuôi chưa có `\n` giữa hai
   lần đọc (khung ~600 ký tự hex nên **sẽ** bị cắt ngang), rồi `hex_to_bytes` → `Bridge::feed`
   như khung nhị phân bình thường ⇒ vẫn đúng **một** đường giải mã.
3. Runner đòi `hex=[0-9a-f]+` trong dòng bằng chứng.

## 3. Bằng chứng chạy thật (sau khi sửa)

```text
$ ./target/debug/vifast-uigw bridge --serial file:/tmp/g1q/kt343-product.log --frames 1
# bridge: bytes=12029 text=11904 frames_ok=1 frames_bad=0 events=1
```

Log đó là **QEMU thật** (`test/boot/product-riscv64.sh`: `# product-riscv64: checks=80 fails=0`).
Dòng do guest in: `# shell: ps-frame n=3 bytes=125 hex=000301…`. `tools/uigw-demo.sh --from-log`
dựng lại cây có **cửa sổ `Processes`** với `pid=45/47/49 state=Ready` và **Terminal** giữ nguyên
toàn bộ console ⇒ G1 đạt **0 dòng `kernel/`, 0 dòng `spec/`**.

## 4. Quy tắc rút ra (đã ghi vào chỗ dùng)

- Kênh chia sẻ với harness **phải** là text in được bằng `grep`; nhị phân chỉ được đi qua kênh
  **riêng** (socket chardev, tệp nhị phân) hoặc **mã hoá hex/base64** trên dòng text.
- Mọi dòng bằng chứng mới phải bắt đầu **sau `\n`** và khớp `^…$`.
- Trước khi thêm một bước T2 chạm log harness, chạy **một** runner hẹp (`product-riscv64.sh`,
  `ktest.sh 1 1`) để thấy `grep` còn đọc được — rẻ hơn 19 phút T2.
