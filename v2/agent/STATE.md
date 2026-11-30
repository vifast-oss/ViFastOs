# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-11-30 10:40 JST / 2026-11-30 01:40 UTC (Lead: ĐÃ merge `spike/integration` + T2 PASS 84/84 trên `main` @f55cbef4; 3 task đạt DONE; chờ Agent 0 lật QUEUE) ===
HEAD          : **`6d8cc199`** (`origin/main` lúc ghi; **cây mã đo của T2 là `f55cbef4`**) — merge `--no-ff`
                `spike/integration` (`2f30e7b4`) vào `main` (`af435ad3`), 0 xung đột, 24 tệp +1217/−129. **T2 PASS 84/84 failed=0 trên `main`**:
                `# gate-steps registered=84 ran=84 skipped=0 failed=0`, `# gate-wall 811413 ms`
                (01:18:05–01:31:39 UTC 30/11) ⇒ `KT-417f` + `KT-417g` + `KT-408g` **đạt DONE** (chờ Agent 0 lật
                `QUEUE`; tiến độ **45/56 = 80,4 %**). Trước: `d04f3c9f` T2 813,6 s (W8c), `09e69e4a` 83/83.
PUSH          : `origin/main` = **`f55cbef4`** (đã push ngay sau T2 PASS); cây sạch, 0 tiến trình.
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
CỔNG          : **T2 PASS 84/84 @`f55cbef4` trên `main`** (mới nhất, 811,4 s — merge `spike/integration`:
                bảng VM + hook `invoke(&mut S::Vm)` + log UART aarch64 nguyên tử). Trước: `d04f3c9f` 813,6 s (W8c),
                `09e69e4a` 83/83; `f5f39f6d` 81/81.
KIẾN TRÚC     : (1) 1 Cây Cap/MDB: `KT-417/417b/417d/417e` DONE → `KT-417f` (`READY`)/`KT-417g` (sẵn trên `spike/integration`)
                → `KT-417h` → `KT-417i`; (2) Lõi Kép DONE; (3) User Space `KT-420/420b` DONE (`boot_abi=2` 3 trường 6 B +
                Ratchet Sunset `EP_NAMES ≤ 17`) → `KT-420c`; (4) Hardening: `KT-418/418b/418c` DONE → **`KT-418d` (`READY`)**;
                (5) Audit cổng: **G1/G2/G5/G7/G8/G9/G10 + F7/F8/F12 + 7 mục `KT-417c` ĐÓNG 100 %**.
TASK          : **398 task** — **DONE (384 task)** / **3 READY** / **11 BLOCKED** (Đại tu: **42/56 DONE**;
                sau T2 `main` @`f55cbef4`, 3 task `KT-417f`/`KT-417g`/`KT-408g` **đạt điều kiện DONE**, chờ Agent 0
                lật `QUEUE` ⇒ **45/56 = 80,4 %**).
                **`READY`**: **`KT-418d`** (P1 W8f Slot 2 — mở ở Thấp điểm, song song `KT-417h`, 0 % chồng tệp).
                **`BLOCKED` thuần theo DAG (11)**: `KT-417h` (W8f Slot 1, PRE-APPROVED), `KT-417i` (W8g), `KT-419`,
                `KT-419b`, `KT-420c`, `KT-421`, `KT-422`, `KT-423`, `KT-423b`, `KT-424` (+`KT-417g` chờ lật DONE).
ĐANG CHẠY    : (không). **Cao điểm 1 — còn 1 việc theo `D2-265`**: chờ tới **Cao điểm 2 (`06:00–10:00 UTC`)**
                chạy `./v2/bin/v2 nightly --step miri` trên `main` mới `f55cbef4` (bắt buộc vì `KT-417f/g` chạm
                `vifast-core`, đổi `build-inputs`); L1-full 400k / mutants 36/36 / soak-aarch64 1000/1000 /
                soak-x86_64 600/600 tại `2f30e7b4` **tái dùng hợp lệ §6.3** (cây mã `main` trùng khớp).
                **Thấp điểm kế (`04:00–06:00`, rồi `10:00–01:00 UTC`)**: mở ngay **`W8f`** 2 slot song song
                (**`KT-417h`** ∥ **`KT-418d`**) → **`W8g` (`KT-417i`)** → **`W8h` (`KT-419`)** → **`W8i` (`KT-419b`)** →
                **`W8j` (`KT-420c`)**; chỉ dừng hỏi Agent 0 nếu vướng Quy tắc 2.5 hoặc đổi hợp đồng/ngân sách.
                Nhánh/worktree `spike/*` đã dọn sau T2 (`spike/integration`, `kt417f`, `kt417g`, `kt424-console*`);
                bằng chứng giữ trong `JOURNAL/`.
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
