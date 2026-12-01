# Đợt `W8f` — `KT-417h` ∥ `KT-418d` (2026-11-30, thấp điểm chính)

Hai task song song 0 % chồng tệp (D2-266 mục 3+4), merge `--no-ff` vào `main` @**`ec10c46d`**,
**T2 PASS `84/84 failed=0`** (774,9 s, 20:05:24–20:18:22 JST ngày 30/11).

| Nhánh | Merge | Nội dung | T1 (Lead) |
|---|---|---|---|
| `fix/kt418d` @`32f0e42b` | `4d03bd87` | 4 điểm đọc trang `US=1` dưới `CR4.SMAP=1` + `HARDENING_REQUIRE_FULL=1` + mở `soak-x86_64 -cpu max` | **PASS** 806 s |
| `feat/kt417h` @`ad5d27a6` | `ec10c46d` | động cơ VM trên `Machine<S,O>` (8 phép + `VmTableOps`/`VmMapping`), `revoke_with_vm` 4 loại, đóng F4 | **PASS** 765 s |

## `KT-418d` — đóng nợ `SMAP` (điểm nhấn: T2 bước hardening nay **BẮT BUỘC 50/50**)

- **Đỏ-trước** (`/tmp/kt418d-red-before.log`): `-cpu max -smp 1` và `-smp 4` treo ngay sau
  `# umode: int80 nr=12` — **13/50 `ok`**, không marker/halt; đối chứng `-cpu max,-smap` **50/50 + marker + halt**.
- **Gốc deadlock**: `X86_64Env::put_str` đọc VA user khi **đang giữ** `com::COM1.lock()` → `#PF` dưới SMAP →
  handler `#PF` lại in ra `COM1` ⇒ tự deadlock `IrqMcsLock` (cả `-smp 1`).
- **Vá**: chép khối `[u8;128]` vào stack trong `UserAccess::begin()`, `drop` (`clac`) **rồi mới** khoá `COM1`
  (một khoá/khối; `DebugPutStr` ≤128 B vẫn một khoá cho cả chuỗi — KT-316). Bọc thêm `UserAccess` tối giản
  cho `tlbshoot.rs` (`TLB_VA`/`CHAIN_VA`, `chain_read`) và `ipi.rs` `MODE_OBSERVE`. 0 tắt SMAP,
  `sec_probe.rs` 0 chạm (`smap_err=0x1`, `smep_err=0x11` giữ nguyên).
- **Runner chặt hơn**: `hardening-max.sh` mặc định `require_full=1`, **xoá** `# known-blocker:`, fail-closed
  kể cả `HARDENING_REQUIRE_FULL=0`; `--selftest` **25/25**. `soak-x86_64.sh` hợp đồng `EXPECT_EXC` nhận
  đúng **+2** `#PF` cố ý của `sec_probe` khi đo SMAP+SMEP, **bắt buộc** đúng 1 dòng `err=0x1` + 1 dòng
  `err=0x11`; `--selftest` **76/76**.
- **Xanh**: hardening 3/3 leg — `x86_64 -cpu max`: SMEP+SMAP thật + 50/50 TAP + marker + halt;
  soak `-cpu max --smoke 10 3`: `ok=10 fail=0` (rc=1 chỉ vì hợp đồng "SMOKE luôn exit 1").

## `KT-417h` — một cây Cap/MDB cho VM (0 byte tăng)

- 8 phép VM lõi trên `Machine<S,O>` + `arch: &mut impl ArchVmOps`: `add_vm_untyped`, `retype_vm`,
  `vm_map`/`vm_unmap`, `vm_pt_map`/`vm_pt_unmap`, `vm_walk`, `revoke_with_vm`.
- **Bẫy A giữ nguyên**: `Machine::retype` (`lifecycle.rs:54` vẫn `NotSupported` cho `VSpace/PageTable/Frame`)
  và `Machine::revoke` **không sửa** (`lifecycle.rs` chỉ đổi `revoke_children` → `pub(crate)`); ca
  `mut-state-before-cap` và parity L1 giữ nguyên.
- **Bẫy B**: 1 `Meta{ty=Untyped, region=Some(r)}` ↔ `vm.untypeds[u].object` — **0 trường/bảng mới**.
- **Bẫy C**: chặn `vs_idx < VS_NONE=255` fail-closed; `KError` không có `NoSlots` ⇒ dùng `NotEnoughMemory`.
- `revoke_with_vm`: teardown mọi `VSpace` trong cây → trả `PageTable`/`Frame` → `revoke_children`;
  reset `regions[r]` **và** `vm.untypeds[u]` về 0 ⇒ **F4 đóng**, 0 double-free `teardown_vspace`.
- 4 ca mới: `revoke_untyped_thu_hoi_4_loai`, `cap_song_sot_tra_invalid_capability`,
  `teardown_vspace_khong_double_free`, `bien_fail_closed_cua_dong_co`.
- Số đo giữ pin: `Machine` **179.824 B** (`parts=30`, `padding=1`), `Meta` 48, `VmObjMeta` 20,
  `vm` 7.400, trần `184.832` dư **5.008**; 0 `unsafe` mới (`#![forbid(unsafe_code)]` giữ);
  tệp < 1.500 dòng (`single.rs` 669, `single_revoke.rs` 1.148, `vm/objects.rs` 747).
- T0: `vifast-core` 156/156, sim 53 suite, ktest 4 suite; clippy host+3 target, fmt, `v2 t0` PASS.

## T2 trên `main` @`ec10c46d` — PASS `84/84 failed=0`

`# gate-steps registered=84 ran=84 skipped=0 failed=0`, `# step-time-total 774876 ms`.
Bước hardening (từng `# known-blocker:`): **`ok 1 - x86_64 -cpu max: SMEP/SMAP bật thật + 2 ca âm thật +
cross fault + preempt CPL3 + 50/50 TAP + marker + halt`**; đối chứng `-smap` 50/50; `aarch64 -cpu max` PAN 50/50.

## Kế tiếp (D2-266 mục 5)

`W8g` = **`KT-417i`** (PRE-APPROVED): 89 điểm `aobj::machine()` + `add_foreign_object` 3 arch →
`Machine::add_boot_frame`/`add_boot_vspace`, xoá `vm::Machine<A>`/`VmObjHead`/`static mut MACHINE`,
`git rm core_foreign.rs`; đích máy `grep` về **0**; khép **100 % Chặng 2**.

## Bằng chứng kèm

`t2-main-ec10c46d.log` (T2 84/84), `t1-kt417h-ad5d27a6.log`, `t1-kt418d-32f0e42b.log` + meta,
`kt418d-red-before.log`, `kt418d-green-hardening-full.log`, `kt418d-green-soak-max.log`,
`kt418d-green-hardening-selftest.log`, `kt418d-green-soak-selftest.log`.

## Làm mới bằng chứng nặng trên `main` hợp nhất (`ec10c46d` → `aba5529b`)

| Phép đo | Kết quả |
|---|---|
| **T2 `gate --fast`** trên `main` @`ec10c46d` | **PASS `84/84 failed=0`** — 774,9 s, gồm hardening `x86_64 -cpu max` **50/50 TAP + marker + halt** |
| **L1-medium 10k ×4 smp** | **PASS** 164 s (`l1-medium-ec10c46d.log`) |
| **L1-full 400k** | **PASS** 1399 s, 24/24 task đủ seed (`l1-full-ec10c46d.log`) |
| **`mutants --all`** | **PASS 36/36 KILLED**, `survived=wrong-reason=stale=0` (110 phút, `mutants-ec10c46d.log`) |
| **Miri** @`5573b8bd` (`dirty=0`) | **PASS 7493 s** (00:21:23–02:26:16 JST ngày 01/12; `JOURNAL/nightly/nightly-20261130-152123-5573b8bd/`) |
| **soak-aarch64 1000 ×3** | **PASS `1000/1000 lỗi=0`**, `BUILD_ID=fc42c8cd…` `git=5573b8bd` |
| **soak-x86_64 600 ×3** (mặc định) | **PASS `600/600 lỗi=0`**, `BUILD_ID=5936c265…` `git=aba5529b` |
| **soak-x86_64 600 ×3 `V2_X64_CPU=max`** | **PASS `600/600 lỗi=0`** — **lần đầu đo được** dưới SMEP+SMAP thật (nợ cũ "TỪ CHỐI ĐO" đóng) |

Ghi chú: giữa `ec10c46d` (cây mã) và các commit `5573b8bd`/`aba5529b` chỉ có **tài liệu/bằng chứng** thay đổi,
nên ảnh `# build: algo=kt134-v5 inputs=31b2abc6f08fcbae dirty=0` giống nhau; các soak dùng chung một ảnh,
khác QEMU cpu model theo thiết kế (`-cpu max` vs mặc định).
