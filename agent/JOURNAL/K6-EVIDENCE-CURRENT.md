<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# K6 — BẰNG CHỨNG TRÊN CÂY HIỆN TẠI (neo theo **bằng chứng cổng**, không theo HEAD trôi)

**Ngày**: 2026-12-15 · **Người ghi**: agent K6R-03 (tái neo bằng chứng) · **cập nhật**: Lead (đợt `KT-745..KT-805`)
**Phạm vi**: chỉ **bằng chứng**; không chạy QEMU/build, không sửa `spec/`, `kernel/`, `test/boot/`,
`agent/QUEUE.md`, `agent/DECISIONS.md`, `agent/STATE.md`, `bin/lib/steps_check.sh`.

> **KẾT LUẬN: K6 ĐẠT 19/22 dòng, 2 MỘT PHẦN, 0 KHÔNG, 1 N/A** — neo theo bằng chứng cổng gần nhất:
> **T2 @9d40191e** (107/107, 1069007 ms, `inputs=1fb10ff08cbbb0e6`, `dirty=0`) + **nightly @9d40191e** (`nightly-20261217-175219-9d40191e`, `dirty=0`, L1 560 s, Miri 772 s, đột biến 2861 s, `inputs=1fb10ff08cbbb0e6`) +
> **soak 7/7** (`nightly-20261217-190800-dc86d133`, `@dc86d133`, `inputs=1fb10ff08cbbb0e6`, `dirty=0`; 165/356/497/503 s + 8/7/7 s; lần đầu `nightly-20261217-190232-dc86d133` đỏ T-INFRA ở probe aarch64 `connect-2` khi loadavg 5.71, log probe sạch/halt, chạy lại 1 lần sau khi tải hạ theo D2-07); parity-baseline
> `28/28` (xem `agent/JOURNAL/k6r02/parity-product-final-20261212.log`). Hai dòng MỘT PHẦN: `N1`
> (phần cứng x86 K5′), `N3`
> (vế đỏ-cũ mức ảnh v1 không tái hiện). `G4` **ĐẠT** từ soak mới trên kernel cuối (§2 dòng G4). Nợ **K6R-04** (persist 7 pha / C8) **đã nối** vào T2 (bước
> `persist bảy pha`, xem `bin/lib/gate.sh`); **K6R-05 đã đóng** qua `KT-697` (`D2-348`: lớp G6 hai lớp thay bộ quét 23 tiền tố).
>
> Tài liệu này **không** thay `K6-CLOSURE.md`; nó ghi cái gì **còn** và cái gì **lịch sử** trên cây
> hiện tại. Mọi dòng đều dẫn `đường/dẫn:tệp:dòng` có thật trên cây (máy kiểm
> `tools/check-k6-evidence.py` xác nhận).

---

## 0. Chứng chỉ cũ, khoảng cách cây, và mức neo

- **Chứng chỉ cũ**: `agent/reports/K6-CLOSURE.md:6` ghi **K6 ĐẠT**, gắn ảnh `a0287e4b…`; `:35` ghi
  ảnh build từ HEAD `f4d1dd5f` với cây sạch. Muốn tái lập phải checkout đúng cây cũ; trên cây hiện
  tại dấu vân tay đã đổi (Đại tu kiến trúc + GĐ 4.5/5/6 đổi cây, bố cục `v2/`→gốc và `VBREV_ALGO`).
- **Khoảng cách**: `git rev-list --count f4d1dd5f..HEAD` = **1623** commit tại phiên này (HEAD
  `671d47fe`). Khoảng cách này là **dữ kiện của phiên**, không phải số đo trong tệp.
- **Bằng chứng K7 cũng đã cũ**: K7 từng đo lại sáu tiêu chí (D2-143/D2-156, ảnh `e7149448…` /
  `2af101d1…`, 2026-11-19) nhưng **trước Đại tu**; xem `agent/JOURNAL/kt156-k7-do-lai.md:1`. Không
  được dùng số của K7 làm số của HEAD.
- **Neo T2 dùng được**: `agent/STATE.md` ghi T2 gần nhất. `git diff --stat
  5eb4a84d..HEAD` chỉ có **13 tệp `agent/`** (STATE/QUEUE/DECISIONS/JOURNAL/STATUS), **không** tệp
  mã nào — nên theo `AGENTS.md` §6.3, kết quả T2 `@5eb4a84d` áp cho **cùng đầu vào build** của
  HEAD. Đây **không phải** lượt đo HEAD; các dòng dùng neo này ghi rõ `T2 #80 @1235eee6`.
- **Parity hiện đo**: `agent/JOURNAL/k6r02/parity-run-20261210.log:40` — `total=28 ok=4`; `:44` —
  `KET_LUAN=not_ok`. Lượt chạy trên HEAD `dfef2757` (commit bằng chứng `671d47fe`), ảnh
  `ktest-proc` (`agent/JOURNAL/k6r02/parity-run-20261210.log:2`), `negative=none`.
- **Chỉ mục cũ**: `agent/reports/K6-EVIDENCE-INDEX.md` vẫn trỏ log/ảnh của cây `f4d1dd5f` và
  các suite đã đổi/xoá; không dùng nó làm bằng chứng HEAD. Tệp này thay vai trò "tra bằng chứng
  hiện tại", **không** sửa tệp cũ (giữ lịch sử).

## 1. Cách đọc bảng

Bốn trạng thái, dùng đúng bốn nhãn:

| Nhãn | Nghĩa trên cây hiện tại |
|---|---|
| **ĐẠT** | Có runner/mã kiểm trên HEAD **và** kết quả đo đã ghi trong repo, còn áp cho mã HEAD (T2 `@5eb4a84d` với cây mã trùng HEAD, hoặc log đo HEAD). |
| **MỘT PHẦN** | Có runner/mã nhưng hụt phạm vi: chỉ tầng host, thiếu arch/tầng, hoặc phép đo cuối cũ hơn thay đổi lớn của đúng thành phần đó. |
| **KHÔNG** | Phép đo trên HEAD đỏ, hoặc runner cho tiêu chí không còn trên cây. |
| **N/A** | Ngoài phạm vi v2.0 theo quyết định có văn bản (chỉ N5: x86_64 thuộc K5′). |

Cột **Mức bằng chứng** ghi nguồn: `HEAD` (đo trên HEAD), `T2 #80 @1235eee6` (kết quả T2, mã HEAD≡), hay
`K7/2026-11-19` (lịch sử, chưa neo lại). Không dòng nào được gọi là "đo lại trên HEAD" nếu không
có log HEAD.

## 2. Sáu tiêu chí cổng OD-K6-2 (G1..G6)

Nguồn tiêu chí: `agent/reports/QUYET-DINH-A0-K6-2026-11-17.md` (OD-K6-2) và `K6-CLOSURE.md` §3.

| Mã | Tiêu chí (OD-K6-2) | Trạng thái | Bằng chứng trên cây | Mức bằng chứng / ghi chú |
|---|---|---|---|---|
| `G1` | Ảnh sản phẩm tới `shell>` ở 1, 2 và 4 hart | ĐẠT | `test/boot/product-smp.sh:78` + `bin/lib/gate.sh:180` + `bin/lib/gate.sh:190` + `agent/STATE.md` | T2 #80 @1235eee6: bước 88 `product-riscv64` (smp 1) + bước 94 `product-smp` (smp 1/2/4) |
| `G2` | Chạy kịch bản parity qua serial (gồm đọc lại sau reboot, exec, exit) | ĐẠT | `agent/JOURNAL/k6r02/parity-product-final-20261212.log:1` + `agent/JOURNAL/k6r02/baseline.toml:1` + `tools/check-parity-baseline.py:1` | `KT-717` đo lại trên **kernel cuối**: ảnh `product-all` (`# build: inputs=c0750201… dirty=0`) + đĩa seed 96 block ⇒ **28/28 ok**, `not_ok=0`, seed `unchanged=1`; baseline trỏ log mới, checker 39 ca |
| `G3` | Ca âm: tắt shell thì kịch bản parity phải đỏ | ĐẠT | `agent/JOURNAL/k6r02/parity-product-final-noshell-20261212.log:1` + `agent/JOURNAL/k6r02/parity-product-final-neg-wrong-expect-20261212.log:1` + `test/parity/run.sh:1` | `KT-717` trên kernel cuối: `no-shell` ⇒ `ok=0 not_ok=28 khong_co_shell=28` **exit 5**; `wrong-expect` ⇒ `not_ok=28` **exit 3**; ảnh no-shell `# k3 halt`, 0 `# shell: up` |
| `G4` | Ảnh sản phẩm vào ma trận + soak 1.000 kịch bản | ĐẠT | `test/boot/ktest.sh:42` + `agent/JOURNAL/nightly/nightly-20261217-190800-dc86d133/summary.log:4` + `agent/JOURNAL/nightly/nightly-20261217-190800-dc86d133/summary.log:8` | `KT-742` soak trên kernel `@dc86d133` (inputs=1fb10ff08cbbb0e6, dirty=0): **riscv64 1000/1000, aarch64 1000/1000, x86_64 600/600, x86_64-max 600/600** (`wall_ms=165000/356000/497000/503000`, lỗi=0) + 3 ảnh sản phẩm xanh (`summary.log:8`–`:10`, 8/7/7 s; bước 7 `pmemsave-ring` PASS). Ma trận sản phẩm trong T2 (`desktop.sh` 15/15, `desktop-sync.sh` 15/15, `audit-persist.sh` 10/10). Lần soak đầu `nightly-20261217-190232-dc86d133` đỏ T-INFRA ở probe aarch64 (`kbd-0.txt`: `connect-2`, loadavg 5.71; probe log sạch + halt), chạy lại 1 lần sau khi tải hạ (D2-07) ⇒ 7/7. |
| `G5` | Ba ngưỡng kích thước giữ nguyên (ảnh ≤ 262.144; `.data+.bss`; `size_of::<Machine>()`) | ĐẠT | `test/boot/budget.sh:24` + `test/boot/product-riscv64.sh:735` + `agent/STATE.md` | T2 #80 @1235eee6: budget gọi trong bước 88; số `181.424 B` / trần `196.608 B` ở STATE |
| `G6` | Ảnh sản phẩm **không** chứa harness (định nghĩa `D2-348`: lớp ktest cấm + báo cáo boot sản phẩm đúng một) | ĐẠT | `tools/check-product-image.py:1` + `test/boot/product-riscv64.sh:1` + `agent/JOURNAL/kt697-product.log:1` + `agent/reports/KT-697-g6-harness.md:1` | `KT-697`: `product-riscv64` **76/76 PASS**, `forbidden=0 plans=0 boot_tap=1 boot_k3=1 boot_image=1`; selftest 18/18 + ca âm 33/33; trace `# smp:/pci:/…` được phép theo D2-09 |

## 3. Tám hạng mục C1..C8

Nguồn tiêu chí: `agent/reports/K6-DOD.md:144` (bảng C1..C8, bản gốc KT-76).

| Mã | Tiêu chí | Trạng thái | Bằng chứng trên cây | Mức bằng chứng / ghi chú |
|---|---|---|---|---|
| `C1` | VFS journal | ĐẠT | `lib/vifast-fs/src/tests/part1.rs:486` + `lib/vifast-fs/src/tests/part3.rs:191` + `test/boot/persist-umode.sh:22` | Host test trong L0 + crash/replay QEMU là bước T2 50 (`--crash`) @5eb4a84d |
| `C2` | fsck | ĐẠT | `lib/vifast-fs/src/tests/part3.rs:356` + `test/boot/product-riscv64.sh:231` | Host test bốn loại hỏng + `# shell: fsck ok` trên ảnh sản phẩm (T2 bước 88) |
| `C3` | rename | ĐẠT | `lib/vifast-fs/src/tests/part3.rs:20` + `test/boot/product-riscv64.sh:224` | Host test rename đè + `mv` thật trên ảnh sản phẩm |
| `C4` | truncate | ĐẠT | `test/boot/persist-umode.sh:1` + `agent/JOURNAL/k6r04-persist7/b4.log:157` + `agent/JOURNAL/k6r04-persist7/b5.log:155` + `bin/lib/gate.sh:190` | `KT-696/698`: truncate chạy trong pha bốn/năm của persist bảy pha, kiểm host `fsutil get`/`fsck` sau mỗi boot; là **cổng T2** id 100 (`persist-umode.sh --phases`) |
| `C5` | double-indirect | ĐẠT | `agent/JOURNAL/kt703-c5/c5-double-final.tap:1` + `agent/JOURNAL/kt703-c5/c5-double-final.log:1` + `agent/JOURNAL/kt703-c5/host-cargo-test-final.log:1` + `bin/lib/gate.sh:190` | `KT-718` trên kernel cuối (`inputs=c0750201 dirty=0`): host test inode thô xanh, CLI **16/16**, QEMU `product-all` **8/8 TAP** đọc tệp **307200 B** byte-exact, fsck sạch; giới hạn KT-703 §7 giữ nguyên |
| `C6` | page fault cách ly (pager nhiều client) | ĐẠT | `agent/JOURNAL/kt711b/product-fault/positive.log:1` + `test/boot/product-fault.sh:1` + `agent/reports/KT-711b-pager-multi.md:1` | `KT-711b`: server pager **kernel** (D2-321) + client A demand + client B share, **cùng Frame PA**; dòng `# pager: multi clients=2 same_pa=1 backend_reads=1 hits=1 maps=2 shared_write=1 ok=1`; product-fault **20/20 PASS**; ca âm sửa log ⇒ ĐỎ; dư nợ: chưa dựng lại rig U-mode `pager_server`+4 client (K7, không chặn tiêu chí C6) |
| `C7` | exec chain | ĐẠT | `user/vishell/EVIDENCE.md:20` + `test/boot/expected.txt:114` + `test/boot/vishell.sh:431` | `frames=58->53 objects=115->109 caps=112->107 check=1`; `ktest-exec 10/10` trong T2; vishell bước 90 |
| `C8` | test-persist bảy pha (ảnh thật, qua reboot) | ĐẠT | `test/boot/persist-umode.sh:1` + `agent/JOURNAL/k6r04-persist7.md:1` + `agent/JOURNAL/k6r04-persist7/summary.txt:1` + `bin/lib/gate.sh:190` | `KT-696/698`: `--phases` **63/63 TAP**, 8 boot, 8 PID khác nhau, host get/fsck sau mỗi boot; đã thành **bước T2 id 100**, `GATE_FAST_EXTRA_EXPECTED=45`; giới hạn: SMP>1 và crash là bước riêng |

## 4. Dòng phát hiện S1

| Mã | Tiêu chí | Trạng thái | Bằng chứng trên cây | Mức bằng chứng / ghi chú |
|---|---|---|---|---|
| `S1` | Ảnh **sản phẩm** có shell tương tác như v1 | ĐẠT | `test/boot/product-riscv64.sh:210` + `bin/lib/steps_gate.sh:80` + `agent/STATE.md` | T2 #80 @1235eee6: `# shell: up` bắt buộc, `product-riscv64` **76/76**; ảnh `product-general` cũng ở T2 |

## 5. Bảy lỗi v1 N1..N7

Nguồn tiêu chí: `docs/v1/KNOWN-ISSUES.md:116` (N4; bảng N1..N7 ở cùng tệp).

| Mã | Lỗi v1 | Trạng thái | Bằng chứng trên cây | Mức bằng chứng / ghi chú |
|---|---|---|---|---|
| `N1` | T33a — x86 treo sau `shell>` (lỗi v1) | MỘT PHẦN | `sim/vifast-sim/tests/kt152_n1.rs:136` + `agent/JOURNAL/kt708-n1-n7.md:1` + `agent/JOURNAL/kt708-n1-n7/n1-kt152.log:1` | `KT-708`: **4 ca xanh** + **2 đột biến đỏ** (đồng hồ theo hart, reset kéo về 0) đã revert; phạm vi **mô hình**; 600 boot phần cứng x86 vẫn thuộc **K5′/D2-149** |
| `N2` | 50 boot `t26.sh` (lỗi v1) | ĐẠT | `test/boot/t26.sh:1` + `agent/JOURNAL/kt705-n2/summary.txt:1` + `agent/JOURNAL/kt705-n2/run.log:1` | `KT-705`: seed đĩa + `-snapshot` mỗi boot, marker `# fs: medium=virtio-blk` hiện hành; chạy thật **50/50 boot PASS**, seed sha không đổi, `inputs=b749dd93 dirty=0`; ca âm g5 |
| `N3` | T31 — pager nhận lặp (giao đúng một lần) | MỘT PHẦN | `agent/JOURNAL/kt713/product-fault-final/positive.log:1` + `agent/JOURNAL/kt713/mutation-red/red-positive.log:1` + `agent/JOURNAL/kt720/v1-r308-boot.serial.log:1` + `agent/reports/KT-720-n3-v1.md:1` | `KT-713`: ledger ảnh `product-pager` `faults=3 delivered=3 processed=3 duplicates=0 ok=1` + ca âm + đột biến replay đỏ. `KT-720`: dựng lại **ảnh v1 r308** và ảnh `ktest-pager` trước `8b81b4b7` — **cả hai xanh**, T31 race **không tái hiện** ⇒ **không có log đỏ-cũ mức ảnh**; vế (i) K7 mới đạt mức logic. Giữ **MỘT PHẦN** (không waiver) |
| `N4` | Lỗi cổng đo (T-IPC) | ĐẠT | `test/boot/selftest.sh:10` + `test/boot/selftest.sh:41` | Luật harness có ca âm (mutation `expected.txt`/log phải đỏ kèm đúng token); chạy trong T2 |
| `N5` | TLB cũ x86 + PCID | N/A | `docs/hien-trang/07-lich-su-v1-v2.md` + `agent/archive/DECISIONS-pre-D2-200.md:39` | Hoãn K5′ theo D2-10/D2-120; K7 không nhận N5 |
| `N6` | `Ready` mà không trong runqueue | ĐẠT | `kernel/vifast-core/src/core_sched.rs:853` + `sim/vifast-sim/tests/kt152_n1.rs:35` | Invariant `check_sched` hai chiều, gọi sau **mỗi** op công khai; chạy trong L0/T2 |
| `N7` | Wake hai ngữ nghĩa (lỗi v1) | ĐẠT | `tools/check-wake-paths.py:1` + `agent/JOURNAL/kt708-n1-n7.md:1` + `agent/JOURNAL/kt708-n1-n7/n7-wake-paths-strict.log:1` | `KT-708`: checker `--strict --root .` **0 lỗi**, selftest **461 ca** (gồm ca âm `E_STRICT_TRANSITION`/`E_STRICT_STALE`/`E_CONSUMER_MISSING`); `kt151_wake` 5 ca + `kt154/155/159` 20 ca xanh; vế (d) checker-trên-mã-v1 không đo lại |

## 6. Tổng hợp

| Nhóm | ĐẠT | MỘT PHẦN | KHÔNG | N/A |
|---|---:|---:|---:|---:|
| Sáu tiêu chí cổng (G1..G6) | 6 | 0 | 0 | 0 |
| Tám hạng mục (C1..C8) | 8 | 0 | 0 | 0 |
| Dòng S1 | 1 | 0 | 0 | 0 |
| Bảy lỗi v1 (N1..N7) | 4 | 2 | 0 | 1 |
| **Tổng (22 dòng)** | **19** | **2** | **0** | **1** |

**Các mã chưa ĐẠT trên HEAD**: `N1` (MỘT PHẦN — phần cứng x86 K5′), `N3` (MỘT PHẦN — vế đỏ-cũ mức ảnh v1 không tái hiện).
- Các mã `MỘT PHẦN` thiếu phép đo QEMU/arch hoặc phép đo cuối cũ hơn thay đổi lớn.

**Nợ lịch sử — đã xử lý (ghi để tra)**:

| Mã nợ | Việc | Trạng thái nay |
|---|---|---|
| **K6R-04** | Khôi phục `test-persist 7 pha` (`--phases N`, 8 boot, ghi/đọc khác tiến trình) | **Đã nối vào T2** (bước 100, `KT-696`/`KT-698`; C8 §3) |
| **K6R-05** | Quét đủ 23 marker trên ảnh sản phẩm riscv64 + ca âm `ktest` | **Đã đóng** qua `KT-697` (`D2-348`: lớp G6 hai lớp; G6 §2 `ĐẠT`) |
| **K6R-02 (KT-688)** | Parity 28/28 trên cây HEAD: hoặc thu hẹp claim có văn bản, hoặc bổ sung lệnh shell theo task nhỏ | **Đã đo lại** `KT-717`: parity **28/28** trên kernel cuối (G2 §2) |

## 7. Phụ lục — lệnh kiểm (chỉ đọc)

```bash
python3.12 tools/check-k6-evidence.py --root .
python3.12 tools/check-k6-evidence.py --selftest
git rev-list --count f4d1dd5f..HEAD          # 1623 tại phiên 2026-12-10
git diff --name-only 5eb4a84d..HEAD          # 13 tệp, tất cả dưới agent/
grep -n "total=28 ok=4\|KET_LUAN=not_ok" agent/JOURNAL/k6r02/parity-run-20261210.log
```

Máy kiểm chỉ xác nhận **mã + trạng thái + đường dẫn tồn tại**; nó **không** xác thực lại phép đo,
không chạy QEMU/build, không cấp lại chứng nhận K6.
