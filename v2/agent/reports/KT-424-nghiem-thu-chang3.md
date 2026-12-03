# Nghiệm thu chốt Đại tu (Chặng 3) — `KT-424` / `D2-274`–`D2-278`

Trạng thái: **code + bằng chứng đo đã có**; chờ Lead chạy lượt T2 cuối cùng trên ứng viên sau khi
`Miri` xong (đang chạy, xem §5) rồi mới gọi `DONE`. Mọi số dưới đây **đo bằng máy**, trích nguyên văn
từ log trong `v2/agent/JOURNAL/kt423f-2026-12-03/` và các tệp `/tmp/*-424*.log` (đã chép vào journal).

## 1. Kiến trúc đã chốt (R1–R5)

| Hạng mục | Trước Đại tu | Sau (đo) |
|---|---|---|
| Driver trong kernel | 12 tệp `virtio_*` + 6 crate kernel phụ thuộc `vifast-virtio` | **0 tệp**, `grep "vifast-virtio" v2/kernel/*/Cargo.toml` = **0**, `cargo tree -e normal` 6/6 crate = 0 |
| Dịch vụ khối | `virtio-blk` kernel | `nvmesrv` U-mode (blk.vidl + ns.register), `fssrv` mount trên NVMe; `blksrv` U-mode (virtio-blk) vẫn là lựa chọn |
| Mạng / FS | kernel `netsrv`/`fs` | `netsrv`, `fssrv`, `gpusrv`, `inputsrv`, `rngsrv`, `vishell`, `u1b-std` đều U-mode |
| Endpoint | bảng `EP_*` tĩnh (12 hằng + bản sao U-mode/a64/x64) | **0 token `EP_`**; bảng tên có biên `v2/kernel/vifast-plat-common/src/ns_layout.rs` (14 dòng, `const fn lookup/must`, sai tên = lỗi biên dịch), U-mode include cùng tệp |
| Cap phần cứng | cấp trong kernel cho driver | rig `proc_net/fs_srv/nvme/rng/input/gpu` cấp 5 cap `35..39` lúc boot (`D2-278`); `exec(path)` **giữ** CSpace shell nên **không** tự map BAR0 — đo được `missing=5`, fail-closed `exit=94` |

## 2. Năm bất biến đích (đo tại `ec7c821d`)

```text
# B1.1 ratchet: dep_edges=0 (đóng băng 0, mới 0) driver_files=0 (đóng băng 0, mới 0)
#               kernel_service_files=2 (đóng băng 2, mới 0) stale=0
# B1.1: XANH (0 vi phạm, ratchet một chiều)
grep -rn "vifast-virtio" v2/kernel/*/Cargo.toml | wc -l   → 0
grep -c "[limits.plat]" spec/kernel.toml                 → 0
core_foreign | static mut MACHINE | aobj::machine()      → 5 dòng, toàn bộ trong 4 khai báo + 1 doc của
                                                            3 `plat-*/src/core_bridge.rs` (.corespace)
(cd v2/user && cargo metadata --no-deps)                 → OK (workspace thật, 13 member)
grep -rn "EP_" v2/kernel v2/user --include=*.rs          → 0
```

Bất biến bố cục giữ nguyên: `Machine = 181.424 B`, `PARTS=32`, `scalars=311`, `boot_abi=3`,
`VM_MAX_UNTYPEDS=6`, `MAX_MAPPINGS=64`, `MAX_INIT_PAGES=32` — **không nới** trong suốt Đại tu.

## 3. Ba cutover (tuần tự, mỗi lần đều T2)

| Cutover | Nội dung | T2 |
|---|---|---|
| #1 `KT-421c` | `netsrv` U-mode + xoá `virtio-net`/`tcp`/`net_svc` khỏi kernel | PASS |
| #2 `KT-422c` | `fssrv` U-mode + xoá `virtio-blk` riscv khỏi kernel | PASS |
| #3 `KT-423f` | `gpusrv`/`inputsrv`/`rngsrv` ra U-mode, xoá **nốt** 12 tệp driver + 6 dep `vifast-virtio` | **PASS 83/83** (`af3b2f1c`, `t2.log`) |

Sau #3: `aarch64` TAP 43→**34**, `x86_64` 46→**43**, `ktest` 10→**9** ảnh; `hardening-max.sh` cập nhật
TAP đích danh (x64 `ok 43 - smep/smap`, a64 `ok 34 - pan`) — chạy thật 3/3 xanh, selftest 25/25.

## 4. Dịch vụ U-mode chạy thật (bằng chứng QEMU)

```text
# nvme: init ok ver=1.4 nsid=1 nsze=32768 lba=512 ioq=1 mdts=7 dma_pa=0x83400000
# nvme: write lba=0 blocks=8 bytes=4096 digest=0xc43309b99f626325 ok=1
# nvme: flush ok=1
# nvme: read  lba=0 blocks=8 bytes=4096 sha=0xc43309b99f626325 ok=1
# nvme: verify lba=0 bytes=4096 match=1 at=-1 ok=1
# nvme: ns register name=blk ep=46 ok=1
# fs: mount ok medium=nvme sectors=8192 formatted=1 used=2 total=8162
# fs: nvme read path=/nvme.txt bytes=15 match=1
# nvme: blk read/write ok=1 reads=25 writes=22 flushes=5
# rng: bytes=2048 distinct=57 chi2=218.56 ok=1   (device=0x1005, mmio_faults=0 dma_faults=0)
# input: key a code=30 ascii=0x61 value=1 events=1 key_downs=1 notifies=2
# gpu: create_2d ok scanout ok fill=307200 sha=921a3374ac1e0325 ok=1
# ppm: ok 8..11 — 4 vùng RGB(255,0,0)/(0,255,0)/(0,0,255)/(255,255,255) tại (160,120)/(480,120)/(160,360)/(480,360)
# product exec: path=/vishell.elf src=fs bytes=24928 … check=1
# product exec: path=/u1b-demo.elf src=fs bytes=16736 … check=1
```

Tất cả đều có **ca âm**: vắng thiết bị ⇒ 0 dòng evidence của dịch vụ đó; `Attach`/`MapIo` ⇒
`NotSupported 18`; LBA ngoài `nsze`/MDTS ⇒ lỗi có tên; thiếu kịch bản `vishell` ⇒ `exit=66`.

## 5. Lượt nặng của `KT-424`

| Phép đo | Kết quả | Log |
|---|---|---|
| `v2 gate --dev` (T1) | **PASS** | `JOURNAL/kt423f-2026-12-03/t1.log` + `/tmp/t1-424.log` |
| `v2 gate --fast` (T2) | **PASS 83/83, 0 failed** @`415f63f9` | `JOURNAL/kt423f-2026-12-03/t2.log` |
| `v2 mutants --all` | **39/39 KILLED, 0 survived, 0 wrong-reason, 0 stale** (4096 s) | `/tmp/mutants-424.log` |
| `l1-tier.sh --tier medium` | **PASS** — 4 cấu hình × 6 lô = 24 task, 40.000 seed, wall 178 s | `/tmp/l1med-424.log` |
| `bench-bkl.sh` | **PASS** — harts=4 ops=8000 acquired=8004 ratio_ppm=979635 | `/tmp/bench-424.log` |
| `v2 nightly --only-miri` | đang chạy (xem `JOURNAL` khi xong) | `/tmp/miri-424.log` |

## 6. Nợ còn mở (đã ghi BLOCKED, **không** giấu)

1. **`namesrv` chưa là tiến trình độc lập**: bảng tên nằm trong `fssrv`/`nvmesrv` (`NameTable` bounded) +
   bảng `ns_layout` tĩnh cho endpoint bố cục; cần task riêng để thành server thật (chạm `MAX_PROCS`).
2. **Rig cấp cap** (`proc_*`) là chính sách nền tảng — `D2-278` đề nghị Agent 0 duyệt định nghĩa
   "0 dòng `v2/kernel/`" áp cho **logic driver** (đã đo: `exec` giữ CSpace shell ⇒ không thể tự lấy cap).
3. **51 hàm `pub` 0-caller** trong `plat-*` (chẩn đoán) — không xoá vội; đề nghị task dọn riêng.
4. **`mutants` mất 2 đột biến** (`mut-df-round-up`, `mut-net-one-caller`) vì code bám đã bị xoá ở cutover;
   muốn phủ lại phải viết mutant cho crate U-mode (`fssrv`/`netsrv`) — task riêng.
5. **`u1b-std`** mới có `pal_public` + demo; `fs.vidl` server và thread-spawn cap còn thiếu (task riêng).

## 7. Bàn giao

- `main` @ `ec7c821d` (sau `878fd75d` merge `KT-424` + wiring bước cổng 90).
- Journal: `v2/agent/JOURNAL/kt423f-2026-12-03/` (T1/T2/hardening), `kt423-2026-12-03/` (nvmesrv/rngsrv),
  `kt422c-2026-12-03/`, `kt421c-2026-12-03/`.
- Lệnh tái lập: `./v2/bin/v2 check` → `gate --dev` → `gate --fast`; nặng: `mutants --all`,
  `tools/l1-tier.sh --tier medium`, `nightly --only-miri`, `tools/bench-bkl.sh`.

