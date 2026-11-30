# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-11-30 09:45 JST / 2026-11-30 00:45 UTC (Agent 0 D2-265: chốt W8c DONE, duyệt trọn spike/integration KT-417f+417g+408g, tách KT-417h/i, mở KT-418d) ===
HEAD          : `4c1d452` (`origin/main` — bàn giao cuối 00:50 UTC; cây mã T2 là `d04f3c9f`) + commit `D2-265` của Agent 0.
                **T2 PASS 84/84** (`# gate-steps registered=84 ran=84 skipped=0 failed=0`, `# gate-wall 813556 ms`;
                04:10:39–04:24:15 UTC 29/11) trên `d04f3c9f` (`# measure-key: commit=d04f3c9f build-inputs=e5bcd045
                dirty=0 untracked=0 toolchain=1.100.0 seeds=1000`).
                W8c đã chốt `DONE`: `KT-417e` (`645727fb`), `KT-408f` (`565ea30b`), `KT-420b` (`66de54f4`+`47a4cc23`+`d04f3c9f`),
                Lead wiring (`b088c918`+`763d7f48`).
PUSH          : `origin/main` = đồng bộ ngay sau commit `D2-265`.
KẾ HOẠCH      : **DUY NHẤT [`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md)** (`D2-259`..`D2-265`,
                **56 task ≤ 3 h** trong dải `KT-400..KT-424`, 4 Chặng — **0 chờ duyệt**).
                Agent 0 đã **PHÊ DUYỆT TOÀN BỘ `D2-265`**: (1) chốt W8c `DONE` (3/3 + 100 % nợ audit cổng);
                (2) duyệt **`KT-417f`** (`spike/kt417f` @`c6fd9f0b` + xác nhận pin `tls_tests.rs`, trần General
                `32 KiB`/`640 KiB`, 8 B bộ đếm trong `vm_obj_meta`); (3) duyệt **`KT-417g`** (`spike/kt417g` @`5e8b4f1c`,
                `SyscallEnv<S=StaticStore>` + `invoke`/`release_object` + 2 cặp lồng `105→89`, 89 điểm còn lại sang
                `KT-417i`); (4) mở **`KT-408g`** (`READY`, đổi mã chuẩn từ `KT-424`, duyệt `spike/kt424-console3`
                @`9693e12c` + nâng cấp TAP 6 `AT S1E1R`); (5) **duyệt merge ngay `spike/integration` @`2f30e7b4`**
                trong Cao điểm 1 (`01:00–04:00 UTC`, 0 token LLM) + T2 trên `main`; (6) tách chủ động **`KT-417h`**
                (động cơ VM trên `Machine<S,O>` + `Retype` VM + `Revoke` 4 loại + F4) → **`KT-417i`** (xoá bảng thứ hai/
                `core_foreign.rs`/`static mut MACHINE` + 89 caller + 3 arch); (7) mở **`KT-418d`** (`READY`, 0 % chồng
                tệp `KT-417h`: vá deadlock `CR4.SMAP` trên `-cpu max` + `HARDENING_REQUIRE_FULL=1`); (8) cấp phép thực
                thi liên tục `W8f` (`KT-417h` ∥ `KT-418d`) → `W8g` (`KT-417i`) → `W8h..W8j` (`KT-419`/`419b`/`420c`).
CỔNG          : **T2 PASS 84/84 @`d04f3c9f`** (mới nhất, 813,6 s — gồm bước 88 `product-riscv64` XANH 34,9 s +
                `validator-fixtures` 21/9/10/8 + `hardening-max` bước 86–87). Trước: `09e69e4a` 83/83; `f5f39f6d` 81/81.
KIẾN TRÚC     : (1) 1 Cây Cap/MDB: `KT-417/417b/417d/417e` DONE → `KT-417f` (`READY`)/`KT-417g` (sẵn trên `spike/integration`)
                → `KT-417h` → `KT-417i`; (2) Lõi Kép DONE; (3) User Space `KT-420/420b` DONE (`boot_abi=2` 3 trường 6 B +
                Ratchet Sunset `EP_NAMES ≤ 17`) → `KT-420c`; (4) Hardening: `KT-418/418b/418c` DONE → **`KT-418d` (`READY`)**;
                (5) Audit cổng: **G1/G2/G5/G7/G8/G9/G10 + F7/F8/F12 + 7 mục `KT-417c` ĐÓNG 100 %**.
TASK          : **398 task** — **DONE (384 task)** / **3 READY** / **11 BLOCKED** (Đại tu: **42/56 DONE**, **0 chờ duyệt**).
                **`READY` ngay (`D2-265`)**:
                · **`KT-417f`** (P0 W8d — đã duyệt `spike/kt417f` @`c6fd9f0b`, merge qua `spike/integration` @`2f30e7b4`)
                · **`KT-408g`** (P1 W8d/e — đã duyệt `spike/kt424-console3` @`9693e12c`, merge qua `spike/integration`)
                · **`KT-418d`** (P1 W8f Slot 2 — mở lúc Thấp điểm `04:00`/`10:00 UTC` song song `KT-417h`, 0 % chồng tệp)
                **`BLOCKED` thuần theo DAG (11)**: `KT-417g` (đã duyệt, merge cùng `KT-417f`+`KT-408g` qua `spike/integration`),
                `KT-417h`, `KT-417i`, `KT-419`, `KT-419b`, `KT-420c`, `KT-421`, `KT-422`, `KT-423`, `KT-423b`, `KT-424`.
ĐANG CHẠY    : (không — **LỆNH HÀNH ĐỘNG NGAY cho Lead theo lịch `D2-256`**:
                1. **Cao điểm 1 (`01:00–04:00 UTC` Thứ 2, 0 token LLM)**: `git pull --ff-only`, kiểm nhánh panic
                   `pl011.rs` an toàn khoá, **merge `spike/integration` (`2f30e7b4`) vào `main`**, chạy **T2 `gate --fast`
                   trên `main`** (chứng nhận `KT-417f`+`KT-417g`+`KT-408g` = **45/56 = 80,4 % DONE**!), dọn worktree/nhánh
                   `spike/*`. (Cao điểm 2 `06:00–10:00 UTC`: chạy bổ sung `v2 nightly --step miri` trên `main` mới.)
                2. **Thấp điểm (`04:00–06:00` & `10:00–01:00 UTC`, `0,5×`)**: mở ngay Đợt **`W8f`** 2 slot song song
                   0 % chồng tệp (**Slot 1 `KT-417h`** ∥ **Slot 2 `KT-418d`**), sau đó đi thẳng **`W8g` (`KT-417i`)** →
                   **`W8h` (`KT-419`)** → **`W8i` (`KT-419b`)** → **`W8j` (`KT-420c`)** — đã cấp phép trước ở `D2-265`.)
MÁY (sim)     : `size_of::<Machine<StaticStore, TestObserver>>()` = **172.424** B trên `main` `3a3b6b4` (`Cap=32`,
                `caps[512]=16384`, `Meta=48`, `padding=1`, `MachineNoop=159160`, đo trực tiếp 2026-11-30 bằng
                `cargo test --manifest-path v2/kernel/Cargo.toml -p vifast-core footprint -- --nocapture`) → sau merge
                `KT-417f`: **179.824** B / trần KT-312 **184.832** (dư 5.008) / pin D2-84 **196.608** (dư 16.784) /
                General `VmTables` **29.064** ≤ **32.768**, `UntypedStore` **621.696** ≤ **655.360**.
CHẠY NẶNG     : **29/11 trên W8c (`build-inputs=e5bcd045`)**: L1-full 400k PASS (1441 s), Miri PASS (7519 s),
                mutants 36/36 KILLED (5143 s), soak-riscv64 1000/1000 (247 s), soak-x86_64 600/600 lỗi=0, 3 ảnh sản
                phẩm PASS; soak-aarch64 999/1000 → **đã vá ở `KT-408g` (`soak-aarch64 1000/1000` × 3 trên `2f30e7b4`)**;
                `soak-x86_64 -cpu max` TỪ CHỐI ĐO → **mở `KT-418d` đóng dứt điểm**.
                **Trên `spike/integration` @`2f30e7b4`**: `v2 check` rc=0, T1 PASS, T2 PASS 84/84, L1-full 400k PASS
                (1401 s), soak-aarch64 1000/1000 (903 s), soak-x86_64 600/600, mutants 36/36 KILLED (4803 s).
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
