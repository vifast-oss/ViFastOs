# STATE — ViFastOs v2

Người ghi: **Agent 2** dòng OS. Cập nhật **sau mỗi bước** (để nén ngữ cảnh bất cứ lúc nào).
Khởi tạo: 2026-11-12 bởi người điều phối (vòng vá sau review). Cập nhật lần đầu: 2026-11-12 bởi Agent 2.
**Lịch sử KT-01..KT-329** (vòng 1 → vòng 25) đã tách sang [`archive/STATE-chu-ky-1.md`](archive/STATE-chu-ky-1.md) — **đọc-only**, giữ nguyên văn.

Khối dưới là **nguồn trạng thái hiện tại duy nhất**: lead và sub-agent đọc/ghi **trong** khối.
Cập nhật bằng cách thay nội dung giữa hai dòng mốc; **không** đổi định dạng hai dòng mốc.

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-01 22:30 JST / 13:30 UTC (Agent 0 D2-272: 🎉 KHÉP 100 % CHẶNG 2 [28/28 DONE — KT-417k & KT-417l DONE] & MỞ KHOÁ CHẶNG 3 W8h-1: KT-419 ∥ KT-420d READY!) ===
> **Quy ước giờ (Lead, 2026-12-01)**: mọi mốc trong `STATE.md`/`BLOCKED.md`/`JOURNAL/**` của Lead dùng **JST (UTC+9)**.
> `QUEUE.md`/`DECISIONS.md` của Agent 0 vẫn ghi **UTC** (chủ sở hữu Agent 0) — đối chiếu **JST = UTC + 9**.
> Log máy (`.log`, `meta.txt`) và tên thư mục `nightly-YYYYMMDD-HHMMSS` giữ **UTC** nguyên bản (bằng chứng máy, không đổi).
> Khung `D2-256`: Cao điểm 1 **10:00–13:00**, khe thấp điểm trưa **13:00–15:00**, Cao điểm 2 **15:00–19:00**,
> thấp điểm chính **19:00–10:00 (+1)**, biên an toàn **09:50** & **14:50** JST.
HEAD          : **`cf6c24ed`** (`origin/main` + **`D2-272`**; **`KT-417k`** [`0ff739ad`, T2 PASS `84/84` `769 s`, `product` `71/71`,
                `aobj::machine()` `87→0`, tách `ktest-pager` 9 TAP] & **`KT-417l`** [`0f5acc9f`, T2 PASS `84/84` `780 s`,
                **7/7 đích B7 = 0**, `core_foreign.rs`/`vm/{check,vspace}.rs` đã xoá, **28/28 ca `plat-common`** di trú,
                **`vifast-core` 197/197 PASS**, `check_abi.py --selftest` **30/30**, F1 `vm_abi_code()`] đều đã **CHỐT `DONE`**!).
PUSH          : `origin/main` = đồng bộ ngay sau commit `D2-272`.
KẾ HOẠCH      : **DUY NHẤT [`KE-HOACH-KIEN-TRUC.md`](../../KE-HOACH-KIEN-TRUC.md)** (`D2-259`..`D2-272`,
                **72 task ≤ 3 h** trong dải `KT-400..KT-424`, 4 Chặng — **0 chờ duyệt**).
                - **🎉 CHẶNG 2 ĐÓNG 100 % (28/28 `DONE`)**: 1 Cây Cap/MDB duy nhất hoàn chỉnh (0 động cơ thứ 2, 0 `core_foreign`,
                  0 `aobj::machine()`), pin **`179.824 B`** bất biến!
                - **MỞ KHOÁ CHẶNG 3 (`D2-272`)**: mở ngay Đợt **`W8h-1`** (**2 slot song song 0 % chồng tệp**: **`KT-419`** ∥ **`KT-420d`**).
CỔNG          : **T2 PASS 84/84 failed=0 @`0f5acc9f` trên `main`** (mới nhất, 780 s — **`KT-417l`**, kiểm độc lập `vifast-core` **197/197 PASS**,
                `check_abi.py --selftest` **30/30**, `B1.1 ratchet` `3/23/stale=0`).
                Trước: `0ff739ad` 84/84 (769 s, `KT-417k`), `64fa4286` 84/84 (782 s, `KT-417j`), `37c1e40e` 84/84 (764,3 s, `KT-417i`).
KIẾN TRÚC     : (1) **1 Cây Cap/MDB (`KT-417..417l`): DONE 100 %** (7/7 B7 = 0, 1 cây duy nhất, −1.993 LOC mã chết!);
                (2) **Lõi Kép: DONE 100 %** (`StaticStore` 179.824 B + `UntypedStore` 621.696 B);
                (3) **Hardening & Audit cổng (`KT-418..418d`, `KT-408c..g`): DONE 100 %** (`soak-x86_64 -cpu max 600/600`!);
                (4) **Chặng 3 — Driver/Dịch vụ User Space (`B1.2`)**: **ĐANG MỞ `W8h-1`** (`KT-419` ∥ `KT-420d`) → `419c` → `419b` → **`(419d ∥ 420c)` [−2,5 h đường găng!]** → `420e` → W9 → `424`.
TASK          : **414 task** — **DONE (393 task)** / **3 READY** / **18 BLOCKED** (Đại tu: **51/72 = 70,8 % DONE**, **Chặng 2: 28/28 = 100 % DONE**, **0 chờ duyệt**).
                **`READY` đúng DAG (3 task — mở `W8h-1` NGAY sau khi heavy `KT-417l` xong; GIỮ KHOÁ LOẠI TRỪ `spec/abi.toml`!)**:
                · **Slot 1 (`W8h-1`) — `KT-419`** (2,5 h, chủ `spec/abi.toml` duy nhất: `IrqControl`/`IrqHandler` [giữ `GetMsi` `unsupported, install_at="KT-419c"`] + `IrqTable` ~288 B + `add_kernel_object` + `rv` PLIC + MMIO `UART0` + `mut-irq-no-ack` + Q5 TAP)
                · **Slot 2 (`W8h-1`) — `KT-420d`** (2,5 h, 0 `spec/`, 0 `v2/kernel/`: `v2/user/runtime/{mmio,dma}.rs` [`DmaBuf` không `Copy`/`Clone`, 4 rào chắn, `llvm-objdump` 0 lệnh đặc quyền] + `PageSource` `Frame` thật [`heap_bytes=8192`, `src=frame frames=2`] + `vifast-rt`)
                · **Ghép `W8i-2` — `KT-420c`** (2,5 h, chủ `spec/abi.toml` `Tcb.Exec` + `invoke_exec.rs` + `rv` thật + `rt::exec_at` — **KHÔNG chạy song song `KT-419`/`419c`/`419b`** vì cùng chạm `spec/abi.toml`; ghép song song **`KT-419d`** [0 `spec/`] ở `W8i-2` cắt trọn **2,5 h đường găng** trước `KT-420e`!)
                **`BLOCKED` thuần theo DAG (18)**: `KT-419c` (W8h-2), `KT-419b` (W8i-1), `KT-419d` (W8i-2),
                `KT-420e` (W8j-3, trước W9!), `KT-421`/`421b`/`421c`, `KT-422`/`422b`/`422c`,
                `KT-423`/`423c`/`423d`/`423f`, `KT-423b`/`423g`/`423h`, `KT-424`.
ĐANG CHẠY    : **`KT-420c` (W8j-1) đang thi công** — slot 2, nhánh `task/kt420c` từ `cf6c24ed`;
                `Tcb.Exec` (method 16) → `core`, `invoke_exec.rs`, riscv64 cài thật (đọc ELF từ PA `elf_frame`
                dưới `with_kernel_root`, kiểm W^X/guard/stack, trả `a1=entry`), a64/x64 `NotSupported 18`,
                `ktest_exec` TAP dương/âm, `vifast_rt::exec::exec_at` (`exec(path)` để `KT-422`).
                **W8h-1 ĐÃ CHỐT T2**: `main` `cf6c24ed`, `gate --fast` **84/84 failed=0** (816 s, 04:33:15–04:46:50 JST)
                sau khi vá toàn bộ 5 phát hiện review:
                - `KT-419` (`a43c2685`, T1 685 s): GetLine biên 0/1024 → `RangeError`; hook **nguyên tử**
                  (hook trước, commit sau, rollback); Q5 in `ObjId` thật; `Delete/Revoke` **finalise handler**;
                  pin `scalars=311 padding=1`. Mutant `mut-irq-no-ack` KILLED 14,6 s (có log).
                - `KT-420d` (`cf6c24ed`, T1 792 s): **F1 soundness** — xoá `MmioAccess`/`VolatileBus` pub,
                  backend `pub(crate)`, `DmaBuf::new` đòi token `DmaRegion` (!Copy/!Clone), 43 test.
                - Lead nối cổng: `cargo test -p vifast-urt`, `pv_need heap src=frame`, **quét ELF thật** (2.783 lệnh,
                  0 đặc quyền), `red-selftest` 21/21.
                **Nợ còn lại**: `KT-419` chưa chốt DONE vì gạch DoD *Device Untyped MMIO `UART0` + U-mode `LSR`*
                — đã đề xuất tách **`KT-419e`** (~1–1,5 h), chờ Agent 0. `KT-420d` cũng chờ Agent 0 chốt DONE.
MÁY (sim)     : `size_of::<Machine<StaticStore, TestObserver>>()` = **179.824** B trên `main` `0f5acc9f`/`3a6dbb8` (đo trực tiếp 2026-12-01: `vifast-core` **197/197 PASS**, `footprint` **6/6 PASS**)
                (`parts=30`, `Cap=32`, `caps[512]=16384`, `Meta=48`, `vm=7400` [`mappings=1024`, `flushes=256`,
                `untypeds=992`, `obj_meta=5128`], `scalars=311`, `padding=1`, `MachineNoop=166560`, `TestObserver=13264`)
                / trần KT-312 **184.832** (dư **5.008** cho `IrqTable` ~288 B + `IoTable` ~816 B) / pin D2-84 **196.608** (dư **16.784**) / General `VmTables`
                **29.064** ≤ **32.768**, `UntypedStore` **621.696** ≤ **655.360**.
CHẠY NẶNG     : **Trên `KT-417l` (`0f5acc9f`)**: T2 `main` PASS **84/84** (780 s); đang chạy `L1-medium` 40k → `mutants --all` → `Miri` (để `L1-full` 400k cho Cao điểm 1 mai `10:00–13:00 JST`, KHÔNG chạy thừa soak 3 arch). **Trên `KT-417k` (`0ff739ad`)**: T2 `main` PASS **84/84** (769 s, product 71/71).
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
