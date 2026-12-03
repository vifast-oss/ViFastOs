# `KT-423f` CUTOVER #3 — kernel **0 dòng `vifast-virtio`** (T2 PASS 83/83)

## Kết quả đo (HEAD `af3b2f1c`, 2026-12-03)

| Bằng chứng | Kết quả |
|---|---|
| `cargo tree -e normal` 6 crate kernel (3 kbin + 3 plat) | **0** `vifast-virtio` |
| `grep -rn "vifast-virtio" v2/kernel/*/Cargo.toml` | **0 dòng** |
| ratchet B1.1 (`check-api-boundary --ratchet`) | `dep_edges=0` · `driver_files=0` (đóng băng 0) · `kernel_service_files=2` (`loop_svc.rs`, `mem_svc.rs`) · `stale=0` |
| 12 tệp driver kernel xoá | `virtio_{blk,gpu,input,console}` × 3 arch + 11 rig/test đi kèm = **23 tệp** |
| `ktest` ảnh | 10 → **9** nhãn (bỏ `ktest-con`); parity 9/9 |
| aarch64 TAP | 43 → **34** (`run-aarch64.sh` 31/31 kiểm sạch) |
| x86_64 TAP | 46 → **43** (`run-x86_64.sh` 47/47 kiểm sạch) |
| runner thiết bị | `gpu.sh`/`input.sh`/`gpu-x86_64.sh` viết lại trên `lib/driver-removal.sh` (guard tĩnh + ca âm), red-selftest 11/11 |

## Cổng

- **T1** `v2 gate --dev`: PASS (84 bước đăng ký, 69 chạy, 15 bỏ qua ở T1) — `t1.log`.
- **T2** `v2 gate --fast`: **PASS 83/83, 0 failed** — `t2.log` (5239 dòng).
- `hardening-max.sh`: sửa kỳ vọng TAP theo ảnh mới (x64 45→43, a64 43→34; fixture `1..43`/`1..34`, `tap-do` ca 33) —
  chạy thật 3/3 xanh + selftest **25/25** (`hardening-max.log`).

## Việc chuyển tiếp (nợ có tên)

| Nợ | Nội dung | Task |
|---|---|---|
| `KT-423j` | `rngsrv` **ĐẠT** (`# rng: bytes=2048 distinct=57 chi2=218.56 ok=1`, thiết bị `0x1005`, runner `rng.sh` 16/16 red-selftest) | xong |
| `KT-423j-b` | `inputsrv` chặn đọc config-space (`status=0x00`) trong crate U-mode; `gpusrv` chưa có `gpu_qemu.rs` + PPM | mở |
| `KT-423g` | `nvmesrv`: rig `proc_nvme` (5 cap, BAR0 tự gán qua ECAM, arena DMA 2 MiB từ `add_boot_frame`), **sửa lỗi thật DW3 completion** (wire `P[0]|SF[15:1]|CID[31:16]`), Identify Controller trả dữ liệu thật (`page0=0x1af41b36`, `nn>0`), 67 host ca | xong phần lớn |
| `KT-423g-b` | nợ I/O thật: `Timeout` ở lệnh sau Identify (nghi `SetFeatures`/`CreateIOCQ`), kiểm chéo `xp` qua `-monitor` | mở |
| `KT-423h` | nối `blk.vidl` + `namesrv` + `fssrv` trên NVMe (cần 423g-b) | chờ |
| `KT-424` | chốt đại tu (audit, mutants `--all`, L1-medium/full, soak 3 arch) | chờ |

## Ghi chú kiến trúc (D2-278 đề xuất)

`exec(path)` giữ **CSpace của shell** ⇒ 5 ô `BootCapLayout 35..39` = `InvalidCapability`; không có đường ABI
map BAR0/mint `DmaRegion` cho tiến trình do `exec` tạo. Vì vậy "driver U-mode" cần **rig kernel cấp cap lúc boot**
(`proc_net/fssrv/nvme/rng/input`), đúng tiền lệ `KT-421c`/`KT-422c`. "0 dòng `v2/kernel/`" áp cho **logic driver**;
rig cấp cap là **chính sách nền tảng**, có tên + test.
