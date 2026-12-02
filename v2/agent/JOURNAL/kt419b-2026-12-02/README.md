# `KT-419b` (W8i-1) — `IOSpace` + `MapIo/UnmapIo/Attach/Flush` + `IoTable` + `VM_MAX_UNTYPEDS 6` — 2026-12-02

Nhánh `task/kt419b` (slot 1) từ `27023b26`; commit `7050a3a4`; **T1 PASS 701 s** (09:01:22–09:13:03 JST);
merge `main` **`ea55e8e8`**; **T2 PASS `84/84 failed=0`** (739 s, 09:16:01–09:28:20 JST).

## Nội dung
- `spec`: `IOSpace` (14) `core` + `Flush`/`Attach`; `Frame.MapIo`/`UnmapIo` đã cài; 4 khối `[method_signature]` đúng
  `D2-274`; `CORE_OBJECTS[14]`/`RESERVED_OBJECTS[2]`/`METHOD_SIGNATURES[33]` do `vifast-gen`; `check_abi` F6 13→**17**,
  selftest **35/35**; `check_reserved` 5/5; `run_fixtures` 3/3.
- `core_io.rs` (957): `IoTable` **816 B** (`IoSpaceData` 12×4 + `IoMapping` 24×32); `Attach` 1:1 BDF (**`Busy 14`**),
  `MapIo` (căn `1<<size_bits`, chồng ⇒ `AlreadyMapped 10`, hết ⇒ `9`, space chưa Attach ⇒ `Busy 14`),
  `UnmapIo` (`NotMapped 11`/`Alignment 6`), `Flush` (0 arg toàn domain / 2 arg dải 4 KiB); **fail-closed `18`**
  qua `SyscallEnv::iommu()` **trước** mọi kiểm; hook ngoài khoá + commit core sau + rollback; 2 móc
  `cfg(mut-io-*)` sẵn cho `KT-419f`.
- `invoke_io.rs` (365): dispatch 4 method + `io_abi_code`; `invoke.rs` arm; `vm/single.rs` `retype_vm_ios`.
- **Dấu chân**: `Machine 180.112 → 181.424` (+816 +496), **`PARTS 31→32`**, `scalars=311`, `padding=1`, dư **3.408 B**
  dưới 184.832; `VmTables<64,16,6,256>`/`StaticStore::Vm 7.896 ≤ 12.288`; **tái neo pin 1 lần** 10 tệp
  (`ktest.sh`, `run-{aarch64,x86_64}.sh`, `budget-common` reject **181.423**, `footprint.rs vm_untypeds[6]`,
  `kt408`/`kt417i`/`irq419`/`irq419c`/`tls` tests).
- **6 móc teardown** trong `core_io.rs` (giữ `single_revoke.rs` **1.496** ≤ 1.500): `revoke_vm_tree` arm `IOSpace`,
  `revoke_one_with_vm`, `revoke_cap_with_vm`, `vm_free_frame` gate `io_maps==0`, `vm_reset_untyped` +
  `revoke_vm_tree` Untyped, `check_objmem` + `check_ios`; thêm đường mô hình `Machine::revoke`/`revoke_children`
  + `io_kill_orphan_cap`.
- Test: core **252 PASS** (+20 `io419b_tests`), sim 108, abi 6, plat-common 32.

## Hồi quy phát hiện ở T1 đầu (09:35) và vá
TAP 10 `ktest-exec` (ca mã 9) trả **19 `RangeError`** vì `add_vm_untyped(0x8e00_0000, 0x1000, 0x8f00_0000)` — **cả
`arena_base` và `pa_base` đều là PA** — nằm **ngoài RAM** `0x8000_0000..0x8800_0000`; trước `419b` `add_vm_untyped`
hỏng sớm vì hết 4 khe nên TAP 10 xanh **nhầm**. Vá: `arena_base=0x8620_0000`, `pa_base=0x8780_0000` (trong RAM,
sau vùng TAP 7), mốc nguyên tử chụp **sau** khi dựng cảnh ⇒ `# exec neg9: … code=9 … ok=1`,
`# exec final: … releases_clean=1 fail=0`; `ktest.sh --check-log` **PASS plan=10/10**.

## Nợ trung thực
- Hook IOMMU nền tảng (`plat-*/src/iommu.rs`) = `KT-419d`; trên 3 ảnh 4 method trả `18` đúng fail-closed.
- `CNode.Delete` cap cuối đường mô hình chưa teardown `IOSpace` (ngoài 6 móc `D2-274`, cùng hành vi Bẫy A).
- Rollback kiểm bằng móc `cfg(test)`.
