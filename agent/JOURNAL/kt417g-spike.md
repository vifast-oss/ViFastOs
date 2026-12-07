# Spike `KT-417g` (`W8e`) — hook `SyscallEnv` nhận `&mut S::Vm` + hạ `aobj::machine()`

**Trạng thái: SPIKE — đã commit trên nhánh `spike/kt417g` @ `5e8b4f1c`, CHƯA hợp nhất `main`.**
Base `c6fd9f0b` (`KT-417f`). Ngân sách 2,5 h; báo cáo này ghi **đúng** phần làm được + phần còn lại.

**Kết quả cổng (Lead chạy sau):** T1 `gate --dev` **PASS `85/69/16/0`** (765,1 s);
T2 `gate --fast` **PASS `84/84 failed=0`** (780 s) — gồm ktest riscv64 (đường invoke thật),
product G1, soak-shallow, hardening, wake dep-info, git-guard. Chi tiết
[`spike-kt417g/README.md`](spike-kt417g/README.md).

## 1. Thiết kế đã chọn cho phần 1 (hook) — và vì sao

```rust
// vifast-core/src/syscall.rs
pub trait SyscallEnv<S: KernelStore = StaticStore> {
    fn invoke(&mut self, op: InvokeOp, vm: &mut S::Vm) -> Result<InvokeOutcome, u64> { … }
    fn release_object(&mut self, key: u64, vm: &mut S::Vm) { … }
}
```

- **Tham số kiểu có giá trị mặc định** `S = StaticStore`: `impl SyscallEnv for X` (30 chỗ
  `impl … SyscallEnv` theo grep rộng, thực chất **18 impl** — 17 trong `v2/kernel`, 1 ở
  `v2/sim`) **không phải sửa một dòng**, đúng câu chữ "trait generic theo `S: KernelStore`"
  của kế hoạch mà không phình 30 impl như brief lo. Chỉ nơi **định nghĩa** `invoke`
  (`plat-riscv64/src/user/mem.rs`, `core/src/ptmap_tests.rs`, `kbin-riscv64/src/ktest_exec.rs`)
  và `release_object` (`user/mem.rs`, `ktest_exec.rs`) phải nhận thêm tham số.
- **`release_object` cũng nhận `&mut S::Vm`** (kế hoạch chỉ nói `invoke`): rollback của
  `Untyped.Retype` là đường **duy nhất** trả object về object layer; nếu nó không có bảng thì
  nó buộc phải lấy khoá lần nữa — đúng cái deadlock cần chặn.
- **Nguồn bảng:** 5 chỗ `env.invoke(op.op())` + 3 chỗ `env.release_object(key)` trong
  `invoke.rs` nay truyền `&mut m.vm` (reborrow rời rạc với `env`, `m: &mut Machine` đã mượn sẵn
  suốt lượt dispatch). Không đổi `with_machine`, không đổi khoá, không `unsafe` mới.
- **Không cần `machine_mut`/`vm()` công khai:** `Machine.vm` là `pub(crate)`, chỉ core chạm —
  plat **không** lấy được bảng ngoài đường hook. (Đây là lý do mục "(3) `core_bridge.rs` 3 arch"
  của kế hoạch **không cần sửa**: aarch64/x86_64 chưa có đường dispatch nào, riscv64 đi qua
  `abi::dispatch` → `core::dispatch` — bảng đã nằm trong `&mut Machine`.)

## 2. Bằng chứng đỏ-trước (và giới hạn của nó — đọc kỹ)

`v2/kernel/vifast-core/src/kt417g_tests.rs` được viết **trước** khi đổi chữ ký; trên mã cũ
`cargo test` đỏ **ở bước biên dịch** (log: `v2/agent/JOURNAL/kt417g-red-before.log`):

```
error[E0050]: method `invoke` has 3 parameters but the declaration … has 2
error[E0050]: method `release_object` has 3 parameters but the declaration … has 2
error[E0061]: this method takes 1 argument but 2 arguments were supplied
```

Trên mã mới, 3 ca xanh và **đo** được (không phải lời khai):

1. `invoke_nhan_dung_bang_vm_cua_store` — hook ghi lại **địa chỉ** `&mut S::Vm` nó nhận; test so
   với `&mut m.vm` của store ⇒ **cùng một ô nhớ**; hook ghi `vm.next_id` **trong lúc**
   `invoke::dispatch` đang giữ `&mut Machine`, và giá trị đọc lại được sau dispatch ⇒ hook chạm
   **bảng của store**, không cần khoá thứ hai.
2. `release_object_nhan_cung_bang_vm` — nhánh lệch loại object ⇒ rollback nhận **cùng** bảng
   (ghi `vm.next_asid`).
3. `mac_dinh_store_giu_nguyen_impl_cu` — `impl SyscallEnv for X` kiểu cũ vẫn hợp lệ; hook mặc
   định vẫn `NotSupported` 18 (D2-53 Q11).

**Giới hạn (trung thực):** không có ca **runtime deadlock** trên host vì `with_machine` dùng
`IrqMcsLock` + `sstatus.SIE` (chỉ có trên ảnh thật) — đỏ-trước ở đây là **đỏ biên dịch**: trên
mã cũ **không tồn tại** đường nào đưa bảng của store vào hook, nên hook muốn chạm bảng buộc phải
gọi lại `with_machine` (lồng khoá = deadlock, ghi ở đầu `core_bridge.rs`). Việc xác nhận "0 treo"
trên QEMU là **T1/T2 của Lead**, không chạy trong spike này.

## 3. Phần 2 — hạ `aobj::machine()`: **105 → 89**, KHÔNG về 0 được trên base này

### Đã làm (an toàn, có kiểm)

`mem_bridge.rs` 21 → **6** và `user/mem.rs` 3 → **2**: mỗi hàm chỉ lấy **một** `&mut` object
layer rồi dùng cho mọi bước. Đây đúng là **2 cặp gọi liên tiếp** mà kế hoạch chỉ đích danh
(`mem_bridge.rs:123+127`, `313+327` theo số dòng bản kế hoạch):

| Chỗ | Trước | Sau |
|---|---:|---:|
| `grant` | `retype` + `let m = aobj::machine()` + `revoke` (rollback) | 1 `obj`, rollback dùng lại |
| `resolve` | 1 | 1 |
| `release` | `frame_counts` + `revoke` | 1 `obj` |
| `budget` | 1 | 1 |
| `invoke` | **13** (2 cặp nằm liền nhau) | 1 `obj` cho toàn hàm |
| `release_key` | 1 | 1 |
| `user/mem.rs::resolve_addr` | `vspace_root_pa/asid` rồi `walk` | 1 `m` |

Không tạo cặp aliasing mới: chỉ giữ handle qua các lời gọi **không** chạm object layer
(`core_bridge::with_machine`, `restore_kernel_root`, `decode_*`, `registered_untyped`).

### Vì sao **không thể** 0 trong `KT-417g` (đây là kết luận kỹ thuật của spike)

1. 105 điểm đó gọi **động cơ** `vm::Machine<PhysmapMem>`: `retype` (24), `cap_key` (16), `map`
   (16), `check_objmem` (12), `walk` (11), `revoke`, `frame_pa`, `untyped_stats`,
   `vspace_root_pa/asid`, `add_untyped`, `check_caps`, `counts`…
2. `S::Vm` của `KT-417f` là `VmTables<…>` — **chỉ** có `untypeds/metas/mappings/flushes` + 4 bộ
   đếm. Nó **không** có `caps` (bảng cap tối thiểu của động cơ) và `heads` (`VmObjHead`, 6
   trường `live/kind/id/untyped/off/len`) — hai bảng mà `retype/revoke/cap_kind/cap_key/
   check_objmem/check_caps` đọc. `VmView` hiện chỉ có **3** method: `pending_flushes`,
   `tables`, `flush_pending`.
3. Vì vậy `aobj::machine().retype(...)` **không** thay được bằng `&mut m.vm` hay
   `with_machine(|m| …)` — phải **chuyển thân động cơ** lên `VmView`/`VmTables` và lấy `heads`
   từ `Meta` của `KernelStore` + gộp bảng cap, tức đúng phạm vi **`KT-417h`** ("xoá bảng thứ
   hai, `Retype` VM ở core, `Revoke` 4 loại"), đồng thời đụng `vm/**` — vùng mà kế hoạch ghi
   **"Không chạm"** cho `g`.
4. Thêm ràng buộc cỡ: đưa `caps` + `heads` vào `VmTables` sẽ vượt pin `VmTables ≤ 12.288 B`
   (`KT-417f`), nên không thể "nhét thêm" trong `g` mà không mở lại pin (trái luật §4).

⇒ Đề nghị Lead: hoặc (a) chấp nhận `g` **một phần** (89 điểm, các cặp gọi lồng đã vá) rồi để
`h` làm nốt; hoặc (b) đổi phạm vi `g` thành "chỉ hợp đồng hook + vá cặp lồng" và chuyển toàn bộ
105 điểm sang `h` (nơi `vm::Machine` bị xoá thì 105 điểm tự biến mất). **Không** nới ngưỡng,
không `unwrap`/`todo!`/`#[ignore]` nào được thêm.

## 4. Tệp thay đổi (+/−)

```
 v2/kernel/vifast-core/src/invoke.rs             | 16 ±
 v2/kernel/vifast-core/src/lib.rs                |  4 +
 v2/kernel/vifast-core/src/ptmap_tests.rs        |  6 ±
 v2/kernel/vifast-core/src/syscall.rs            | 29 +
 v2/kernel/vifast-kbin-riscv64/src/ktest_exec.rs | 13 ±
 v2/kernel/vifast-plat-riscv64/src/mem_bridge.rs |104 ±
 v2/kernel/vifast-plat-riscv64/src/user/mem.rs   | 20 ±
 + mới: v2/kernel/vifast-core/src/kt417g_tests.rs (3 ca), JOURNAL/kt417g-red-before.log
 0 chạm: spec/, docs/, v2/bin/**, v2/agent/{QUEUE,DECISIONS,STATE}.md, vm/**, store.rs, machine.rs
```

## 5. Kiểm đã chạy (T0 + bộ lệnh như gate; **không** QEMU)

| Bước | Kết quả |
|---|---|
| `cargo clippy -p … --workspace --all-targets -- -D warnings` (kernel, trừ 4 crate bare-metal) | xanh |
| `cargo clippy --manifest-path v2/Cargo.toml --workspace --all-targets -- -D warnings` | xanh |
| `cargo clippy --target {riscv64gc,aarch64,x86_64} -p vifast-plat-* --lib -- -D warnings` | xanh (3/3) |
| `cargo check --target riscv64gc -p vifast-plat-riscv64 --features ktest,user,exec,vblk,vcon,net,input,gpu,block` (đường có `mem_bridge`/`user/`) | xanh (3 cảnh báo `unused` **có sẵn** ở `user/load.rs`/`user.rs`, không do bản vá) |
| `cargo check --target riscv64gc -p vifast-kbin-riscv64` + **13** `suite-*` | 14/14 xanh |
| `cargo test -p vifast-core -- --test-threads=1` | **152** passed (149 cũ + 3 mới) |
| `cargo test -p vifast-ktest` (4 binary) | 0+6+10+0 passed |
| `cargo test -p vifast-plat-common` (5 binary) | 3+32+6+8+5 = 54 passed |
| `cargo test -p vifast-plat-riscv64-logic` | 14+12+8+12 = 46 passed |
| `cargo test -p vifast-plat-aarch64` / `-x86_64` | 45 / 54 passed |
| `cargo test --manifest-path v2/Cargo.toml -p vifast-sim` | 114 passed (gồm `kt62_syscall`) |
| `cargo fmt --all --check` (kernel + v2) | sạch |
| `./v2/bin/v2 t0 vifast-core` | **PASS** |
| `grep -rn "aobj::machine()" v2/kernel v2/lib v2/sim \| wc -l` | **89** (mục tiêu 0 — **chưa đạt**, xem §3) |

## 6. Rủi ro / việc Lead phải làm

1. **QEMU smoke chưa chạy** (theo đúng ranh giới của spike): cần T1/T2 để chứng minh "0 treo";
   lý thuyết thì đường dispatch chỉ **mượn** `&mut m.vm`, không thêm khoá, nhưng TAP mới là
   bằng chứng.
2. **Hợp đồng ABI không đổi** (`spec/` 0 chạm) — hook là nội bộ kernel, `invoke`/U-mode không đổi.
3. `mem_bridge::grant`/`release` giữ `&mut` object layer **qua** một `core_bridge::with_machine`
   (thứ tự khoá không đảo: object layer **không có khoá**; core là khoá lá). Nếu reviewer muốn
   tránh cả hình thức đó thì phải nhận 2 lời gọi/hàm (quay lại đúng cái cặp lồng vừa vá) — đây
   là đánh đổi có ý thức, ghi để review.
4. Các impl arch `invoke` (riscv64 `UserMemAccess`, `ptmap_tests::RecEnv`, `ktest_exec::NoEnv`)
   hiện nhận `_vm` và **chưa dùng** — đúng trạng thái trung gian: `KT-417h` mới là nơi động cơ
   đọc/ghi bảng ấy. Nếu `g` phải "dùng thật" thì đó là tín hiệu phải gộp `h` (xem §3).

## 7. Gợi ý thi công cho task thật (nếu `g` được mở lại)

1. Trước khi sửa từng tệp, **dò cặp lồng bằng máy** thay vì đọc mắt: thêm tạm (chỉ
   `#[cfg(debug_assertions)]` + feature `ktest`) một `static IN_USE: AtomicBool` + guard trong
   `obj::machine()` để ảnh ktest **panic** khi có hai handle cùng lúc, rồi chạy 13 suite — ảnh
   nào panic thì tệp đó còn cặp lồng thật. Gỡ guard sau khi hạ xong. (Không làm trong spike này
   vì phải chạy QEMU.)
2. Làm theo **từng hàm**: một `&mut`/hàm, và chỉ giữ nó qua lời gọi **không** chạm object layer.
   Danh sách hàm còn nhiều điểm nhất: `ktest_ring::ring_phase` (12), `ktest_capa` (10),
   `ktest_vfs` (7), `ktest_inv` (7), `ktest_mem`/`ktest_capx`/`ktest_vfs_rig` (6 mỗi tệp).
3. Chỉ sau khi `KT-417h` đưa `retype/map/…` lên `VmView` (heads từ `Meta`, gộp bảng cap) thì
   mới có thể thay **thân** các lời gọi bằng `&mut S::Vm`; khi đó 105 điểm **tự** biến mất cùng
   `static mut MACHINE` chứ không cần sửa 105 chỗ.
