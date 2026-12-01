# SPIKE `KT-417i-a` — API core còn thiếu của `KT-417i` (chưa hợp nhất)

Nhánh **`spike/kt417i-a`** @ **`35f296d9`**, base `e1aecef6` (= `main`). Chạy trong lúc `KT-417i` bị
`BLOCKED` chờ Agent 0 quyết (xem [`../../BLOCKED.md`](../../BLOCKED.md) mục `KT-417i`).

## Đã làm — chỉ **THÊM** API core, 0 đụng call-site

Tệp mới `v2/kernel/vifast-core/src/vm/compat.rs` (593 dòng) + `kt417i_apply_tests.rs` (810 dòng, 8 ca):

| Nhóm | API |
|---|---|
| Retype/revoke qua **cap** | `retype_vm_cap(arch, CapId, ObjType, size_bits)`, `revoke_cap_with_vm(arch, CapId)` (không gọi/không sửa `Machine::revoke`) |
| Bảo vệ mapping | `protect(arch, vspace, va, flags)` (port `vspace.rs:563`, `saturating_*`, 0 panic) |
| Thống kê | `counts()`, `obj_stats()`, `check_objmem_stats()`; `check_objmem()` **giữ nguyên** |
| Truy vấn (10) | `cap_kind`, `cap_key`, `frame_pa`, `frame_size_bits`, `vspace_root_pa`, `vspace_asid`, `frame_counts`, `frame_device`, `untyped_stats`, `frame_budget` |
| Vật lý | `read_phys_u64(arch, pa)`, `write_phys_u64(arch, pa, v)` qua `PhysMem` (0 `unsafe`) |
| Flush | `pending_flushes()`, `flush_pending(arch)`, `drain_flushes(f)` — arch **kéo** hàng flush của `S::Vm` |

Hạ tầng additive: tách thân chung `retype_vm_from_cap` (`vm/single.rs` +16), **+3** phương thức
`VmTableOps` (`vm_untyped_holes`, `vm_pa_budget`, `vm_drain_flushes` — chỉ 1 impl trong cây), `+5` dòng
`vm/mod.rs`, `+6` `lib.rs`.

## Khác ngữ nghĩa có chủ đích (ghi để reviewer soi)

1. `cap_kind` trả `ObjType` (16 loại ABI) thay `ObjKind` (4 loại) — engine mới chỉ có `ObjType`.
2. `cap_key` trả `ObjId` (1-based, không tái dùng) thay id 32-bit của `take_id` — **0 trường/0 byte** thêm.
3. `revoke_cap_with_vm` chỉ nhận 4 loại VM, loại khác ⇒ `WrongObjectType` **trước** mọi thay đổi; quét
   thêm `vm_kill_orphan_caps()` sau thu hồi để giữ bất biến `check_caps` (khác engine cũ duy nhất về tác dụng phụ).
4. `arch` là **tham số** (hệ quả trực tiếp của nút chặn **B1** — hợp đồng `SyscallEnv` còn chờ Agent 0).
5. Không thêm mã lỗi: dùng `IllegalOperation`/`RangeError`/`NotEnoughMemory` (đủ 19 mã ABI).
6. `untyped_stats`/`frame_budget` vẫn đòi `RIGHT_WRITE` như engine cũ (parity, không luật mới).

## Bằng chứng

| Phép đo @`35f296d9` | Kết quả |
|---|---|
| **T1 `gate --dev`** (Lead) | **PASS `85/69/16/0`** — 764,4 s (21:11:41–21:24:27 JST ngày 30/11) |
| T0 host | core **164** (156 cũ + 8 mới), ktest 6+10, sim **55** suite, L0 xanh |
| T0 lint | clippy 4 bộ, `fmt --check` kernel+host+user, `v2 rules`, `wake-paths` (2 chế độ), `test-teeth`, `v2 t0` PASS |
| Pin | `Machine` **179.824 B**, `parts=30`, `Meta=48`, `VmObjMeta=20`, `Cap=32`, `vm=7.400` — **0 đổi**; 0 `unsafe` mới |
| Phạm vi | 6 tệp, **0** tệp call-site, **0** `v2/agent|v2/bin|spec|docs` |

## Chưa làm (chờ Agent 0)

`add_boot_frame`/`add_boot_vspace` (B4), mở rộng `SyscallEnv` (B1), migrate call-site + xoá
`vm::Machine<A>`/`VmObjHead`/`core_foreign.rs` (B2/B3/B7) — thuộc `KT-417i-b`/`KT-417i-c` sau khi tách task.

## Bằng chứng kèm

`t1-spike-kt417i-a-35f296d9.log`, `t1-spike-kt417i-a-meta.txt`.

## Baseline đo lại bởi Lead trên `main` @`8f43980e` (01/12 03:20 JST)

- `# kt417b cap: Cap=32 caps[512]=16384 vm=7400 Machine=179824`; `# kt405 abi: … Meta=48 … Machine=179824`;
  footprint `TOTAL 179824`, `scalars=311`, `padding=1` ⇒ pin **không đổi** sau `KT-417h`.
- Test: `footprint` **6/6**, `tls_tests` **7/7**, `kt417h_tests` **4/4**, `kt417g` **3/3** PASS.
- Đếm baseline cho `KT-417i` (khớp recon sub-agent): `aobj::machine()` **89**, `VmObjHead` **16**,
  `add_foreign_object` **46**, `core_foreign` **1**, `static mut MACHINE` **6** (trong `v2/kernel`).
