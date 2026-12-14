# Kế hoạch tối ưu cổng — nút cổ chai thật là 45 lượt clippy kernel

Trạng thái: **ĐÃ THỰC HIỆN 2026-12-15 (`KT-798`)** — vòng kbin chia 3 nhóm song song, target dir riêng; `check` wall 305 → 179,7 s, bước clippy kernel 256 → 127,4 s, T2 #85 914,2 s (chi tiết §6 + `g1-cong.log`).

## 1. Số đo hiện có (nguyên văn từ `agent/JOURNAL/g1-cong.log`)

```text scope=agent/JOURNAL/g1-cong.log
# T2 #82 wall 1129004 ms (main 446699, nền A 47029)
# T2 #83 wall 1064702 ms (main 181296, nền A 306275)
# T2 #84 wall 1060576 ms (main 181296, nền A 306275)
# step-time workspace kernel: clippy host-testable (KT-409) 260264 ms
```

`check` wall 305,7 s (main 303,5 s; bước clippy kernel 256 s) → **~85% của `check`** và **~25–30% của T2**
là một bước duy nhất: `step_clippy_kernel` (`bin/lib/steps_check.sh`).

Vì sao một bước lại nặng thế: nó không phải **một** lệnh clippy mà là **45 lượt** chạy tuần tự:

| Nhóm | Số lượt | Ghi chú |
|---|---|---|
| Host workspace (4 crate bị loại) | 1 | đo tay với cache nóng: **4,44 s** (real) |
| 3 plat target (`--lib`) | 3 | riscv64 / aarch64 / x86_64 |
| 10 tổ hợp feature plat | 10 | `ktest`/`user`/`fs`/`net`/`exec`/`iommu`/`profile-general`… |
| 34 tổ hợp feature kbin | 34 | 26 riscv64 + 6 aarch64 + 4 x86_64 (`KT-685`/`KT-680`) |
| **Tổng** | **45** | 260–306 s ⇒ ~6–7 s/lượt |

⇒ Thời gian **không** đến từ cache nguội: 45 lượt × 6–7 s là cache nóng. Muốn giảm phải
**song song hoá chính 45 lượt đó** (hoặc giảm số tổ hợp — không được, đó là nới độ phủ `KT-685`).

## 2. Đã thử và kết quả (đừng làm lại từ đầu)

- **Chuyển bước 84 khỏi `main` sang làn nền A + target dir riêng** (`target/clippy-kernel`):
  đã cài (`D2-372`). Kết quả trung thực: `main` giảm 447→181 s nhưng làn A lên 306 s ⇒ wall T2 chỉ
  **giảm 64 s (−5,7%)**; `check` **ngang** (256 s vẫn là sàn). Lý do: pha 1 giờ do làn A chặn.
- **Đặt vào làn nền khác** cũng không giúp `check`: bất kỳ làn nào chứa bước này đều ~256–306 s ⇒ pha 1
  = 256 s; nền hiện tại dài nhất 66 s. Muốn `check` nhanh phải giảm **bản thân** 45 lượt.
- Không thể đặt vào làn **đuôi**: `lane.sh` giữ làn `sau` chạy một mình (persist/QEMU trên
  `kernel/target`); và làn đuôi chỉ chạy **sau** pha 1.

## 3. Đề xuất (theo thứ tự nên thử)

### A. Song song trong bước, N nhóm với target dir riêng
```bash
# thay vòng tuần tự trong step_clippy_kernel:
#   nhóm i = tập tổ hợp con; CARGO_TARGET_DIR=<target>/clippy-kernel-<i>
#   chạy các nhóm bằng ( … ) &  và wait; mỗi nhóm gom exit code, sai một ⇒ bước sai.
```
- Lý do cần target dir **riêng từng nhóm**: cùng `CARGO_TARGET_DIR` ⇒ cargo lock ⇒ tuần tự thật.
- **Giá phải trả**: mỗi target dir mới build lại dependency của `vifast-kbin-*` lần đầu (ước lượng
  vài phút mỗi nhóm) — lần chạy đầu **chậm hơn**, lần sau ổn. Phải đo trước bằng 1 nhóm.
- Rủi ro: đàn nhớ/đĩa (mỗi target dir vài trăm MB); CPU 12 core ⇒ 3–4 nhóm là điểm lành.
- Việc cần: giữ nguyên **tập 45 lượt** và `-D warnings` (bất biến: không nới độ phủ).

### B. Đo trước khi làm: thời gian từng nhóm
Chạy tay 4 lượt đại diện (host / 1 plat target / 1 plat feature / 1 kbin combo) với
`/usr/bin/time` để biết chi phí **mỗi** nhóm — nếu nhóm kbin chiếm gần hết thì chỉ cần song song
nhóm đó (ít target dir lặp nhất).

### C. Giảm lặp: gom tổ hợp feature cùng crate
Nhiều tổ hợp kbin chỉ khác nhau vài feature ⇒ mỗi lượt rebuild crate kbin từ đầu. Nếu gom thành
**ít lượt hơn nhưng phủ nhiều feature hơn mỗi lượt** (vd. 3 tổ hợp/lượt), số lượt giảm — nhưng **mất**
khả năng bắt warning riêng của tổ hợp thiếu feature. **Không** khuyến nghị nếu chưa chứng minh
tương đương (đó là nới theo kiểu khác).

### D. Ngoài clippy (nếu vẫn muốn nhanh hơn)
Top bước T2 #82 (ms): `selftest runner ktest 175116`, `QEMU x86_64 165669`, `QEMU product-smp 150223`,
`UEFI aarch64 100355`, `QEMU C5 double 93573`, `QEMU aarch64 83389`, `vishell 82235`,
`virtio-gpu 81969`, `L0 test 72154`, `wake dep-info --product-fs 64979`.
Sau khi làn A có 306 s, pha đuôi dài nhất là `sau2` 457→393 s: tái cân bằng đuôi chỉ lợi khi
**pha 1** xuống dưới ~200 s — tức là phụ thuộc A.

## 4. Bất biến phải giữ

- **Không giảm số tổ hợp clippy** (`KT-685`/`KT-680`) và **không** bỏ `-D warnings`.
- `bin/lib/consts.sh`: `CHECK_STEPS_EXPECTED=58`, `GATE_FAST_EXTRA_EXPECTED=45`, `T2_ONLY_STEPS_EXPECTED=26`
  — đổi số **bước** (không phải số lượt bên trong) mới phải cập nhật + selftest.
- Làn nền **chỉ đọc** — nếu nhóm con ghi target dir riêng thì vẫn thỏa (không tranh `target/` chung),
  nhưng phải ghi rõ trong chú thích như bước 84 hiện nay.
- Tối đa **3 QEMU** song song (AGENTS §7) — không liên quan clippy nhưng đừng quên khi xếp làn.

## 5. Việc đầu tiên nên làm

1. Chạy phép đo B (4 lượt đại diện, ~1 phút) — có số rồi mới quyết A/C.
2. Nếu nhóm kbin > 70% thời gian: làm A chỉ cho nhóm kbin (2–3 nhóm), giữ 45 lượt.
3. Đo lại `./bin/vifast check` + `./bin/vifast gate --fast --no-cache`; cập nhật `g1-cong.log` + BRIEFING.

## 6. Phép đo B đã làm (2026-12-15 08:05, tay, cache nóng trong `target/clippy-kernel`)

Đo bằng `time.time()` quanh từng lệnh (stderr bỏ), 4 lượt đại diện:

```text scope=đo tay 2026-12-15 08:05 (terminal, không cần cổng)
host workspace: 1.68 s
plat target --lib: 3.25 s
plat + features ktest: 0.75 s
kbin --no-deps product-shell: 6.23 s
```

**Kết luận**: nhóm **kbin** gánh ~80% (34 lượt × ~6 s ≈ 200 s); plattarget/feature và host nhẹ.
⇒ Tối ưu đáng làm = **song song hoá riêng 34 lượt kbin**, không đụng 11 lượt còn lại.

Đo **chi phí nguội** (target dir mới hoàn toàn, `rm -rf target/clippy-probe1`):

```text scope=đo tay 2026-12-15 08:06 (terminal)
NGUỘI kbin product-shell: 8.45 s
ẤM  kbin product-shell: 6.47 s
ẤM  kbin product-all: 17.65 s
```

⇒ **Giá nguội rẻ** (~+2 s so với ấm), không phải vài phút như lo ngại ⇒ dùng N target dir riêng
cho N nhóm là lợi thật. Lưu ý `product-all` **17,65 s** (gấp ~2,7 lần trung bình) — chia nhóm cần
rải đều các combo nặng.

### Ước lượng (chưa phải số đo cổng)

- Hiện: 34 × ~6,5 s ≈ 221 s tuần tự.
- N = 3 nhóm (11–12 combo/nhóm, `target/clippy-kernel-{1,2,3}`), chạy ` ( … ) & ` + `wait`, gom rc:
  mỗi nhóm ~75–85 s ⇒ ước **giảm ~140 s** cả `check` lẫn T2 (T2 #84 wall 1060,6 s ⇒ ước ~920 s).
- N = 4 nhóm: mỗi nhóm ~60 s (đàn nhớ/đĩa tăng; 12 core chịu được) — đo thật trước khi chọn N.

### Cách cài đặt gọn (khi làm)

Trong `step_clippy_kernel`, vòng kbin đang là `for spec in …; do … done`. Cách rẻ nhất:
1. Giữ **nguyên** danh sách `spec` (34 dòng) và **nguyên** lệnh clippy bên trong — tách thành
   hàm con `_clippy_kbin_one <spec>` (dùng chung, không chép lệnh).
2. Gom spec vào 3 mảng (hoặc dùng biến đếm `i % 3`) ⇒ mỗi nhóm chạy `( for …; do _clippy_kbin_one; done ) &`
   với `CARGO_TARGET_DIR=<target>/clippy-kernel-$k` **export trong subshell**; `wait` từng PID, gom rc
   (`wait $pid || rc=1`) — **không** bỏ qua rc của nhóm nào.
3. Không đổi số **bước** (bước 84 vẫn là một bước) ⇒ **không** phải sửa `consts.sh`/selftest.
4. Sau khi sửa: đo lại `./bin/vifast check` (kỳ vọng ~160–170 s) và T2; ghi `g1-cong.log`.
5. **Nhớ**: `bin/lib/steps_check.sh` thuộc `kernel-inputs` ⇒ sau khi sửa phải chạy **T2 + nightly mới**
   (~90 phút) trước khi bàn giao — đừng bắt đầu nếu còn dưới ~2 giờ.

### Đo N=4 (2026-12-15, tay, target dir mới cho cả 4 nhóm)

```text scope=đo tay 2026-12-15 (terminal)
N=4 wall: 108.82 s   (kbin 34 lượt, 4 nhóm round-robin, target dir mới)
```

So với N=3 đang dùng (bước clippy kernel **ấm** 127,4 s cả 11 lượt phi-kbin ⇒ kbin ~110 s): N=4 **không**
lợi hơn — 4 cargo song song trên 12 core đã bắt đầu cạnh tranh. **Giữ N=3.** (Nếu sau này đo lại với 4
target dir ấm và thấy < 90 s mới cân nhắc.)
