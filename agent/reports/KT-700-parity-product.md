<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-700 — parity trên **ảnh sản phẩm thật** (G2/G3)

**Trạng thái**: staged `git add -A`, **chưa commit**; T2 **không chạy** (theo yêu cầu task).
Toàn bộ số đo, lệnh chạy và phân tích: [`agent/JOURNAL/kt700-parity.md`](../JOURNAL/kt700-parity.md).

## Kết quả

- **G2 đo lại đúng ảnh**: dựng ảnh **sản phẩm hợp nhất** `product-all` bằng
  `cargo build -p vifast-kbin-riscv64 --features product-all`; băm danh tính bền theo
  dòng danh tính `# build:` của ảnh (P20). Đo bằng **`--mode serial`**
  (byte bơm từ ngoài vào stdin QEMU), **không** dùng ảnh `ktest-proc`/`proc_demo`. Boot in
  `# shell: up cmds=...` (đủ lệnh) và `# k3 image=product` trong mọi lượt boot.
- **Số máy** — trích nguyên văn từ log mới:

```text scope=agent/JOURNAL/k6r02/parity-product-20261211.log
# build: algo=kt134-v6 inputs=b749dd93095618b1 dirty=0
# parity: total=28 ok=16 deferred=0 active=28 spec_total=28 extra=0 (active_da_chay=28)
# parity: not_ok=12 timeout=12 khong_co_shell=0 qemu_rc=124
# parity: KET_LUAN=timeout (exit 4)
```

- **Đạt** (mười sáu mục): `help`, `echo`, `ps`, `kill`, `pwd`, `time`, `free`, `uptime`, `uname`,
  `run`, `runfs`, `exec`, `jobs`, `loop`, `history`, `!!`.
- **Không đạt** (mười hai mục): `cd`, `ls`, `cat`, `mkdir`, `rm`, `mv`, `ln`, `stat`, `sync`,
  `truncate`, `fsck`, `df` — **đúng nhóm cần FS**, không phải thiếu lệnh.
- **Nguyên nhân fail**: runner parity **chưa có `--disk`** ⇒ QEMU không có `-drive`; sau KT-422c
  FS U-mode (`fs_qemu`) không còn volume RAM ⇒ `# fs: no device`, shell in
  `# shell: fs khong san sang ...`. `user/programs/shell.rs:173` đăng ký đủ lệnh của spec khi ảnh
  bật `product-all`; `run`/`runfs`/`exec` đạt **yếu** vì in dòng neo trước khi kiểm FS.
- **G3 ca âm**: `--negative wrong-expect` trên **cùng ảnh** kết luận `not_ok` (runner đếm được
  dấu hiệu byte đã vào shell `# shell: ?`), log ca âm ở
  `agent/JOURNAL/k6r02/parity-product-neg-wrong-expect-20261211.log`:

```text scope-red=agent/JOURNAL/k6r02/parity-product-neg-wrong-expect-20261211.log
not ok 1 - help: byte da vao shell (co 9 dong 'shell: ?') nhung expect khong khop sau 2000 ms (^# shell: echo KHONG-BAO-GIO$)
# parity: total=28 ok=0 deferred=0 active=28 spec_total=28 extra=0 (active_da_chay=28)
# parity: not_ok=28 timeout=0 khong_co_shell=0 qemu_rc=124
# parity: KET_LUAN=not_ok (exit 3)
```

## Đã sửa

- `agent/JOURNAL/k6r02/baseline.toml`: số mới + `run_log` mới + ba trường danh tính phép đo
  (`mode`/`image`/`negative`); `note` nói rõ ảnh **product-all**, không phải `ktest-proc`.
- `tools/check-parity-baseline.py`: so **dòng `# run.sh:`** của log với baseline (chặn tái diễn
  "đo sai ảnh"); bỏ đúng dòng TAP boot của kernel (`ok N - k3 boot`) khi đếm thân TAP; `--selftest`
  giữ **toàn bộ** ca cũ và thêm ca danh tính + ca dương TAP boot.
- `agent/JOURNAL/k6r02/README.md`: đính chính hai câu sai ảnh (README cũ nói "ảnh product-shell
  chỉ chạy bảy lệnh"; baseline cũ nói "khoảng trống năng lực ảnh demo") — log cũ là
  `--mode transcript --image ktest-proc`, `proc_demo` chỉ có trong ảnh test.
- `docs/guides/k6-parity.md`: **một nguồn số** trỏ log mới, khối `scope=` trích nguyên văn; lịch
  sử KT-77a chỉ còn định tính.

## Nợ và đề xuất task tối thiểu

- **`--disk` + seed cho runner parity** (chính): thêm `--disk` (kèm `-snapshot`/copy đĩa mỗi
   boot để các boot không làm bẩn nhau), thêm `--blocks` cho `vifast-fsutil mkfs`, seed đúng số
   block dữ liệu mà `df` ghim ⇒ kỳ vọng **toàn bộ** mục `active` đạt. **Không** sửa `spec/`; nếu
   seed lệch thì xin Agent 0 một dòng quyết định, không "làm tròn".
- **Ca âm `no-fs`**: runner chưa có cờ (nợ; không tuyên bố đã đóng).
- **SMP nhiều hart**; **KT-84** đóng băng `artifacts/<sha>.bin`.

## Kiểm đã chạy

`check-parity-baseline.py --selftest` và `--root .` **PASS**; `verify-numbers.py` (luật số một) **PASS**;
`py_compile` checker OK. Task không sửa tệp `.sh` nào nên không có `bash -n` cho tệp sửa.
