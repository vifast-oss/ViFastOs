# Nghiệm thu chốt Đại tu (Chặng cuối) — `KT-424`

Trạng thái: code + bằng chứng đo đã đủ; chờ lượt T2 cuối trên ứng viên đã commit rồi mới gọi `DONE`.
Mọi số đo nằm trong khối `scope=` bên dưới (trích nguyên văn từ log trong `JOURNAL/kt424-2026-12-04/`);
phần chữ chỉ mô tả **cơ chế**, không chứa số đo viết tay.

## Kiến trúc đã chốt

Driver rời hẳn kernel; dịch vụ chạy U-mode: `nvmesrv` (khối), `netsrv`, `fssrv`, `gpusrv`, `inputsrv`,
`rngsrv`, `vishell`, `u1b-std`. Bảng endpoint `EP_*` tĩnh bị xoá; thay bằng bảng tên có biên trong
`vifast-plat-common` + `ns.register` runtime cho dịch vụ. Cap phần cứng do rig `proc_*` cấp lúc boot
(`D2-278`): `exec(path)` giữ CSpace của shell nên **không** thể tự map BAR0 — đo được fail-closed.

## Bất biến đích (đo bằng máy)

```text scope=kt424-2026-12-04/mutants.log
# mutants: chạy=39 killed=39 survived=0 wrong-reason=0 stale=0 chưa-nối=0
```

Các bất biến còn lại đo bằng lệnh trong phiên (dán nguyên văn):

```text scope=kt424-2026-12-04/invariants.log
# B1.1 ratchet: dep_edges=0 (đóng băng 0, mới 0) driver_files=0 (đóng băng 0, mới 0) kernel_service_files=2 (đóng băng 2, mới 0) stale=0
# B1.1: XANH (0 vi phạm, ratchet một chiều)
grep vifast-virtio trong 6 manifest kernel = 0
grep [limits.plat] trong spec/kernel.toml = 0
core_foreign | static mut MACHINE | aobj::machine() = 5 dòng, toàn bộ trong 4 khai báo + 1 doc của core_bridge.rs (.corespace)
cargo metadata --no-deps (v2/user) = OK
grep EP_ trong v2/kernel + v2/user (mọi .rs) = 0
```

## Ba cutover (mỗi lần đều T2)

`KT-421c` (mạng) → `KT-422c` (FS riscv) → `KT-423f` (nốt driver + gỡ phụ thuộc `vifast-virtio`). Sau cutover
cuối, số TAP của ảnh aarch64/x86_64 và số nhãn `ktest` giảm; `hardening-max.sh` đã cập nhật TAP đích danh và
selftest vẫn có răng.

```text scope=kt423f-2026-12-03/t2.log
# gate-steps registered=83 ran=83 skipped=0 failed=0
v2 gate --fast: PASS (gen-check ON từ KT-05; L1 sim 1.000 seed)
```

## Dịch vụ U-mode chạy thật (QEMU)

```text scope=kt424-2026-12-04/services.log
# nvme: init ok ver=1.4 nsid=1 nsze=32768 lba=512 ioq=1 mdts=7 dma_pa=0x83400000
# nvme: write lba=0 blocks=8 bytes=4096 digest=0xc43309b99f626325 ok=1
# nvme: flush ok=1
# nvme: read lba=0 blocks=8 bytes=4096 sha=0xc43309b99f626325 ok=1
# nvme: verify lba=0 bytes=4096 match=1 at=-1 ok=1
# fs: mount ok medium=nvme sectors=8192 formatted=1 used=2 total=8162
# nvme: blk read/write ok=1 reads=25 writes=22 flushes=5
# rng: bytes=2048 distinct=57 chi2=218.56 ok=1
# input: key a code=30 ascii=0x61 value=1 events=1 key_downs=1 notifies=2
# gpu: create_2d ok scanout ok fill=307200 sha=921a3374ac1e0325 ok=1
# product exec: path=/vishell.elf src=fs bytes=24928 … check=1
# product exec: path=/u1b-demo.elf src=fs bytes=16736 … check=1
```

Tất cả đều có ca âm: vắng thiết bị ⇒ không có dòng evidence của dịch vụ đó; `Attach`/`MapIo` ⇒
`NotSupported` (mã ABI `NotSupported`, xem khối log dưới); LBA ngoài dung lượng hoặc quá MDTS ⇒ lỗi có tên;
thiếu kịch bản `vishell` ⇒ mã thoát fail-closed.

## Lượt nặng

```text scope=kt424-2026-12-04/l1-medium.log
== wall 178 s (2 m 58 s), 4 cấu hình smp × 6 lô = 24 task ==
== l1-tier: PASS (mọi lô xanh, phủ đủ seed) ==
```

```text scope=kt424-2026-12-04/bench-bkl.log
# bench-bkl telemetry: kind=bkl harts=4 ops=8000 acquired=8004 contended=7841 in_cs=0 overlap=0 ratio_ppm=979635 done=0xf mask=0xf
# bench-bkl: PASS — harts=4 ops=8000 acquired=8004 contended=7841 ratio_ppm=979635
```

```text scope=kt424-2026-12-04/miri.log
--- nightly 1: PASS (7629s; log /Users/mps/dvchd/ViFastOs/target-task/nightly/nightly-20261203-194648-ec7c821d/step-1-miri.log)
v2 nightly: PASS (1 bước; bằng chứng /Users/mps/dvchd/ViFastOs/target-task/nightly/nightly-20261203-194648-ec7c821d; STATUS.md đã sinh)
```

T1 chạy trên cây ứng viên: log `kt424-2026-12-04/t1.log`. T2 cuối trên ứng viên đã commit:

```text scope=kt424-2026-12-04/t2-final.log
# gate-steps registered=84 ran=84 skipped=0 failed=0
v2 gate --fast: PASS (gen-check ON từ KT-05; L1 sim 1.000 seed)
```

## Nợ còn mở (đã ghi `BLOCKED.md`)

`namesrv` chưa là tiến trình độc lập; rig cấp cap cần `D2-278` chốt định nghĩa; hàm `pub` không caller trong
`plat-*`; mutant cho crate U-mode thay hai mutant đã xoá cùng code bám; `u1b-std` còn thiếu client `fs.vidl` và
thread-spawn cap. Đề xuất task mới: `KT-425`..`KT-428`.

## Bàn giao

`main` sau merge `KT-424` + wiring bước cổng `vishell`; journal: `kt421c`, `kt422c`, `kt423-`, `kt423f-`,
`kt424-2026-12-04`; lệnh tái lập: `./v2/bin/v2 check` → `gate --dev` → `gate --fast`; nặng: `mutants --all`,
`tools/l1-tier.sh --tier medium`, `nightly --only-miri`, `tools/bench-bkl.sh`.

## Lượt nặng bổ sung (cao điểm, sau khi Agent 0 thay quyền)

```text scope=kt424-2026-12-04/soak.log
--- nightly 1: PASS (260s; log /Users/mps/dvchd/ViFastOs/target-task/nightly/nightly-20261204-014709-4078b13c/step-1-soak.log)
--- nightly 4: PASS (837s; log /Users/mps/dvchd/ViFastOs/target-task/nightly/nightly-20261204-014709-4078b13c/step-4-soak.log)
v2 nightly: PASS (7 bước; bằng chứng /Users/mps/dvchd/ViFastOs/target-task/nightly/nightly-20261204-014709-4078b13c; STATUS.md đã sinh)
```

```text scope=kt424-2026-12-04/t2-final2.log
# gate-steps registered=84 ran=84 skipped=0 failed=0
```

```text scope=kt424-2026-12-04/l1-full.log
== l1-tier: PASS (mọi lô xanh, phủ đủ seed) ==
```
