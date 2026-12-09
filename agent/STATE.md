# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-09 10:17 JST / 2026-12-09 01:17 UTC (Agent 0 D2-323: phê chuẩn GĐ 4.5 [7/7 DONE] + GĐ 5 Đợt 1/2/3a [KT-469/470/476/471/472/454/474/473 p1], mở Đợt 3c 3 slot 0 % chồng [KT-476b vá gốc OS_ROOT nightly ∥ KT-473a SMP U-mode per-hart ∥ KT-456 vá ktest-iommu leaf 1], mở KT-474b song song KT-475 khép 100 % Core thật) ===
> **Quy ước giờ (Lead, 2026-12-01)**: mọi mốc trong `STATE.md`/`BLOCKED.md`/`JOURNAL/**` của Lead dùng **JST (UTC+9)**.
> `QUEUE.md`/`DECISIONS.md` của Agent 0 vẫn ghi **UTC** (chủ sở hữu Agent 0) — đối chiếu **JST = UTC + 9**.
> Log máy (`.log`, `meta.txt`) và tên thư mục `nightly-YYYYMMDD-HHMMSS` giữ **UTC** nguyên bản (bằng chứng máy, không đổi).
> Khung `D2-256`: Cao điểm 1 **10:00–13:00**, khe thấp điểm trưa **13:00–15:00**, Cao điểm 2 **15:00–19:00**,
> thấp điểm chính **19:00–10:00 (+1)**, biên an toàn **09:50** & **14:50** JST.
HEAD          : **`31f18a4`** (GĐ 4.5 7/7 DONE · GĐ 5 Đợt 1/2/3a: `KT-469`/`470`/`476`/`471`/`472`/`454`/`474`/`473` p1 DONE; `v2/` = 0 tệp).
PUSH          : đồng bộ `origin/main` (tag `archive/journal-pre-kt425` đã push).
KẾ HOẠCH      : **8 TASK CUỐI TOÀN LỘ TRÌNH (`D2-323`, 100 % PRE-APPROVED, 0 GitHub Actions, 0 nới ngưỡng, uỷ quyền Lead tự chốt `DONE`)**:
                - **🎉 ĐÃ KHÉP 100 %**: Đại tu (`80/80`), Hậu-Đại-tu (`21/21`), GĐ 4 (`8/8`), **GĐ 4.5 (`7/7` — `v2/` = 0, Miri 4,1×, Mức D đầy đủ `VBREV kt134-v6` PASS)**, GĐ 5 Đợt 1 (`KT-455`/`469`/`470`/`476`), Đợt 2 (`KT-471`/`472`/`454`), Đợt 3a (`KT-474` IRQ thật + `KT-473` p1 TLB shootdown IPI `-smp 2/4`).
                - **1️⃣ GĐ 5 Đợt 3c (`3 slot READY` mở ở Khe trưa `13:00 JST`, `0 %` chồng tệp → 1 lượt Mức D-Core ở Cao điểm 2 `15:00 JST`)**:
                  · **Slot 1 — `KT-476b`** (1,5 h): xoá 4 biến `OS_ROOT`/`OS_SRC`/`V2_ROOT`/`REPO_ROOT` trong `tools/mutants.py:_child_env()` + ca đỏ-trước `--selftest` + bật lại `--jobs` song song trong `nightly --core` (**41/41 KILLED ~19–22 phút**, tổng Mức D-Core **~70 phút**, `STATUS.md` xanh `PASS`!).
                  · **Slot 2 — `KT-473a`** (2,5 h): per-hart hoá 6 static U-mode vào NOLOAD (suy `hart_id` từ trap stack `sp`), xoá `proc_rt::turn()`/`spare_tcb_turn`, runner mới `test/boot/product-smp.sh` chứng minh **`u_harts >= 2` + `switch >= 1`** (đóng luôn nợ `KT-471`!).
                  · **Slot 3 — `KT-456`** (2 h): map leaf 1 trong `mmu::map_mmio` dưới `#[cfg(feature="iommu")]` + sửa `probe_virtio` nhận cả leaf 0/1 → hợp nhất lại `0c0764f` xanh đồng thời `ktest-iommu 4/4` + `product-general --negative iommu-dma` (`iova != pa`, `canary_intact=1`) + T2 `87/87`.
                - **2️⃣ GĐ 5 Đợt 3b Chốt Core (`19:00 JST+`, 2 slot `0 %` chồng tệp → 1 lượt Mức D đầy đủ `nightly --all`)**:
                  · **`KT-475`** (`BootInfo`/DTB động + `General` cấp phát động từ RAM `-m 128M/256M/512M`, giữ `StaticStore == 181.424 B`) ∥ **`KT-474b`** (mở rộng IRQ thật `Notification::Wait` sang `blksrv`/`netsrv` + UART RX cắt > 90 % busy-poll + nối `proc_pager.rs` vào `product-general`).
                - **3️⃣ GĐ 6 Đa kiến trúc & Phần cứng (3 task cuối, nối tự động sau `KT-475` + `KT-474b`)**: **`KT-458`** (`a64` `namesrv` EL0) ∥ **`KT-461`** (UEFI 64-bit Long Mode `e_entry` OVMF) → **`KT-460`** (`x64` 2c `ipc2c.rs` + Mức D đầy đủ).
CỔNG          : **T2 `87/87 PASS @f1a67992`**; Mức D-Core Đợt 3a: L1 **1.284 s**, Miri **1.797 s**, mutants độc lập **41/41** 3.491 s; độc lập tại `31f18a4`: `B1.1 0/0/2/stale=0`, `check-boot-abi 0 EP_* / 525 tệp`, `R5 0 vi phạm / 85 tệp`, `mutants --lint 41/60/60/0`, `check-no-v2-prefix files=978 hits=0`, `verify-numbers ok=5 fail=0`, `git ls-files v2/ == 0`.
KIẾN TRÚC     : (1) **5 tầng + Lõi Kép + Bố cục gốc phẳng**: `StaticStore` `181.424 B` (Mission) + `UntypedStore` `635.088 B` (General), `v2/` = 0 tệp, **0 GitHub Actions**;
                (2) **Đích `D2-323`**: vá gốc `OS_ROOT` đưa Mức D-Core về `~70 phút` + hoàn tất 4 mảnh Core cuối (`KT-473a`, `KT-456`, `KT-475`, `KT-474b`) đạt **100 % Production Core Ready** → khép 3 task GĐ 6.
TASK          : **481 task** — **DONE (473 task)** / **3 READY (`KT-476b`, `KT-473a`, `KT-456`)** / **5 BLOCKED thuần DAG** (**0 `REVIEW`**, **0 lỗi `agentctl lint --strict-state`**).
ĐANG CHẠY    : Đang trong Cao điểm 1 Thứ 4 (`10:00–13:00 JST`, 0 LLM); đúng **`13:00 JST`** mở **3 slot song song Đợt 3c (`KT-476b` ∥ `KT-473a` ∥ `KT-456`)**, **0 % chồng tệp**!
MÁY (sim)     : `size_of::<Machine<StaticStore, TestObserver>>()` = **181.424 B** (`PARTS=32`, `scalars=311`, `padding=1`, dư **3.408 B** dưới trần KT-312 `184.832 B` / pin D2-84 `196.608 B`); `Machine<UntypedStore, NoopObserver>` = **635.088 B** ≤ `655.360 B` (`GENERAL_MAX_MAPPINGS=256`, `GENERAL_MAX_UNTYPEDS=16`, `HartSched` `1025` ô).
CHẠY NẶNG     : **Mức D-Core** tốc độ mới (`./bin/vifast nightly --core` + T2, ~70 phút sau `KT-476b`) hẹn **Cao điểm 2 Thứ 4 (`15:00–19:00 JST`)** chốt Đợt 3c (`STATUS.md` xanh `PASS`); **Mức D đầy đủ** (`--all` có Soak 4 profile) chạy ở mốc chốt Core (`KT-475`+`KT-474b`) và chốt GĐ 6 (`KT-460`).
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
