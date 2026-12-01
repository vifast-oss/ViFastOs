# `KT-417k` (W8g-3) — cắt đổi nguyên tử `aobj::machine()` 87 → 0 — 2026-12-01

Nhánh `task/kt417k` (slot 2) → merge `--no-ff` `main` `0075b973`; T1 PASS **677,4 s** (19:50:56–20:02:14 JST).

## Phạm vi đã giao (34 → 39 tệp qua 6 vòng T1)
1. **2 nút chặn core** (nợ `KT-417j`): `obj::init` dựng U0/U1 bằng `add_vm_untyped`; **một sổ byte** giữa
   `Machine::retype` (`regions[r]`) và `vm.untypeds[u]` (`alloc_untyped_block`/`vm_free_block`/`vm_reset_untyped`,
   bất biến capacity/cursor trong `check_objmem`); `UserMemAccess::arch_vm() = Some(KernelRootArchVm)`.
2. **Migrate 87 điểm**: 21 product/runtime rv + 12 (5 tệp ktest độc lập) + 54 (7 suite U-mode) = **0**.
3. **Lối (4) `D2-270`**: feature `suite-pager = ["ktest","user"]` (14 suite), giữ 2 `[[bin]]`;
   `src/ktest_pager.rs` (8 TAP pager + 1 TAP FPU, PANIC chủ đích); `ktest-user` còn 29 TAP;
   `expected.txt` (`29 29` + `9 9`), 8 mốc `ktest.sh`, `ktest.sh:608/615` **không đổi**.
4. **Vá 2 lỗi VM có sẵn** lộ khi cắt cầu: `core_bridge::init` dùng `add_untyped` ⇒ `check_objmem` `IllegalOperation`
   (nay `add_vm_untyped` 64 KiB, arena **không chồng U0**: `arena_base() + OBJ_ARENA_BYTES + 4096` + luật chồng lấn);
   lẫn `Meta.untyped` (object index) với slot bảng VM ở 5 chỗ ⇒ `vm_untyped_index`.
5. **2 lỗi P0 review**: `product-all` không biên dịch (`proc_exec` tách `poll`/`run`, bỏ `m` khỏi `with_machine`
   ⇒ 0 deadlock); arena core chồng U0 (điểm 4).
6. **Khôi phục 2 bất biến bị nới**: `check_caps` giữ luật "cap con phải trong slot" (handle chỉ hợp lệ khi là
   `A3.cap`, `live == in_slots + handles`); `resolve_ok` so **danh tính cap**; regex `key=[1-9][0-9]*`.
7. **Hồi quy `ktest-ipc`** (bisect: i/j/main xanh, k treo 0 TAP): rig IPC gọi `aobj::layer()` **trong**
   `with_machine` ⇒ deadlock khoá không tái nhập; sửa cấp cap **ngoài** vùng găng, rig bỏ toàn bộ `aobj::layer()`.
   Kết quả **11/11 TAP**.
8. **B6**: dòng 608 (`bytes=179824 parts=30`) không đổi; 616 `owner=core-vm`; 626 `key` = `ObjId` (pin `[1-9][0-9]*`)
   + `obj_cap=CapId`; 681 không đổi; `resolve=1` giữ nghĩa (so danh tính cap).

## Pin
`Machine` **179.824 B**, `parts=30`, `Meta=48`, `VmObjMeta=20`, `Cap=32`, `vm=7400`, `MAX_UNTYPEDS=4`,
`MAX_OBJECTS=256` — **không đổi**.

## Kiểm
- T0: `vifast-core` **194 PASS** (+3 ca: 2 luật `D2-269`, chồng arena, handle quên), `vifast-ktest` 6+10,
  `product-all` `cargo check` 0 error, fmt/clippy/rules sạch.
- QEMU (1 luồng, ≤1 QEMU/lần): `ktest` **74/74**, `ktest-user` **29/29**, `ktest-pager` **9/9**,
  `ktest-proc` **10/10**, `ktest-exec` **6/6**, `ktest-ipc` **11/11**.
- T1 `gate --dev` **PASS** (677,4 s) — log `t1-kt417k-run4.log`.
- T2 `gate --fast` trên `main` `0ff739ad`: **PASS `84/84 failed=0`** (769 s, 21:18:41–21:31:20 JST), gồm
  `product-riscv64: checks=71 fails=0` — log `t2-main-0ff739ad.log` ⇒ **`KT-417k` = DONE**.
