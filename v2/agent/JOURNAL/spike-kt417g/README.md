# Spike `KT-417g` (W8e) — trạng thái, bằng chứng, và **một quyết định phạm vi cho Agent 0**

Nhánh **`spike/kt417g`** @ **`5e8b4f1c`**, base `c6fd9f0b` (`KT-417f`). Chưa hợp nhất `main`
(task còn `BLOCKED`). Ngân sách 2,5 h; đây là kết quả **đúng** phần làm được.

## Đã làm

1. **Hook (phần 1 — xong)**: `SyscallEnv<S: KernelStore = StaticStore>`; `invoke`/`release_object`
   nhận `&mut S::Vm`; 5 chỗ `env.invoke` + 3 chỗ `env.release_object` trong `invoke.rs` truyền
   `&mut m.vm` (không lấy lại `with_machine`). Nhờ giá trị mặc định `S = StaticStore`, **18 impl
   thật không phải sửa**; chỉ 3 nơi định nghĩa `invoke` + 2 nơi `release_object` thêm tham số.
   `release_object` nhận bảng là **cần thiết**: rollback `Untyped.Retype` là đường duy nhất trả
   object về object layer, thiếu bảng thì nó phải lấy khoá lần nữa — đúng deadlock cần chặn.
2. **Vá gọi lồng (phần 2 một phần)**: `mem_bridge.rs` **21 → 6**, `user/mem.rs` **3 → 2** — mỗi hàm
   **một** `&mut` object layer; đúng 2 cặp liền kề kế hoạch nêu (`grant`: `retype`+`revoke` rollback;
   `release`: `frame_counts`+`revoke`; `invoke` 13 chỗ; `resolve_addr`: `vspace_*`+`walk`).
3. **Test mới** `kt417g_tests` (3 ca): (a) địa chỉ `&mut S::Vm` hook nhận **trùng** `&mut m.vm` và hook
   ghi `vm.next_id` **trong lúc** dispatch giữ `&mut Machine` (chứng minh cùng bảng, không khoá thứ
   hai); (b) rollback nhận cùng bảng; (c) `impl SyscallEnv for X` kiểu cũ vẫn hợp lệ, hook mặc định
   `NotSupported` 18. Đỏ-trước là **đỏ biên dịch** trên chữ ký cũ (`kt417g-red-before.log`).

## Bằng chứng

| Phép đo @`5e8b4f1c` | Kết quả |
|---|---|
| T0 host | 152 test `vifast-core` (149+3), `ktest` 16, `plat-common` 54, `plat-riscv64-logic` 46, `plat-aarch64` 45, `plat-x86_64` 54, `sim` 114; clippy host + 3 target; fmt; `v2 t0` PASS |
| **T1** `gate --dev` | **PASS `85/69/16/0`** (765,1 s) — QEMU aarch64/x86_64 xanh |
| **T2** `gate --fast` (target trong cây) | **PASS `84/84`, failed=0** (780 s) — gồm **ktest riscv64** (đường invoke thật), product G1, soak-shallow, hardening, wake dep-info, git-guard |

⇒ Không deadlock ở mọi bước cổng có chạy QEMU (T1+T2). Giới hạn trung thực: không có ca
runtime-deadlock trên host vì `with_machine` dùng `IrqMcsLock`+`sstatus.SIE` chỉ có trên ảnh thật.

## Vì sao **chưa** đạt `grep "aobj::machine()" == 0` (còn **89** điểm)

Các điểm còn lại gọi **động cơ** `vm::Machine<PhysmapMem>` (`retype` 24, `cap_key` 16, `map` 16,
`check_objmem` 12, `walk` 11, `revoke`/`frame_pa`/`untyped_stats`/`vspace_*`…). `S::Vm` (`VmTables`)
chỉ có `untypeds/metas/mappings/flushes` + 4 bộ đếm — **không** có `caps` và `heads`
(`VmObjHead`), đúng hai bảng các method đó đọc. Muốn hạ tiếp phải **một trong hai**:

- chuyển thân động cơ lên `VmView`, lấy `heads` từ `Meta`, gộp bảng cap ⇒ **đúng phạm vi `KT-417h`**;
- hoặc nhét `caps`+`heads` vào `VmTables` ⇒ **vỡ pin `VmTables ≤ 12.288 B` của `KT-417f`** (trái luật).

**Đề nghị Agent 0 chọn** (ghi ở BLOCKED §0f):
- **(a)** giữ `g` = hook + vá cặp lồng (89 điểm còn lại), `h` làm nốt + xoá `static MACHINE` (khi đó
  89 điểm tự biến mất); hoặc
- **(b)** đổi phạm vi `g` thành "hợp đồng hook + vá cặp lồng" và chuyển toàn bộ 105 điểm sang `h`.

## Điểm cần reviewer để ý

- `mem_bridge::grant/release` giữ `&mut` object layer **qua** một `with_machine` (object layer không có
  khoá ⇒ không đảo thứ tự khoá). Đánh đổi có ý thức; nếu reviewer không muốn hình thức đó thì phải
  quay lại 2 lời gọi/hàm — đúng cặp lồng vừa vá.
- Các `invoke` impl hiện nhận `_vm` **chưa dùng** — trạng thái trung gian đúng; `h` mới là nơi động cơ
  đọc/ghi bảng. Nếu `g` buộc "dùng thật" ⇒ tín hiệu phải gộp `h`.
- Gợi ý thi công thật: dò cặp lồng bằng `debug_assert` re-entrancy trong `obj::machine()` rồi chạy 13
  suite (thay vì đọc mắt) — ghi trong `JOURNAL/kt417g-spike.md` §7.

## Bằng chứng kèm

`t1-5e8b4f1c.log`, `t2-5e8b4f1c.log`, `t1-kt417g-meta.txt`, `t2-kt417g-meta.txt` (thư mục này);
phân tích chi tiết trong [`../kt417g-spike.md`](../kt417g-spike.md) + `kt417g-red-before.log`.
