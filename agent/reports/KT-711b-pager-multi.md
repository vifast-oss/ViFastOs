<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-711b — C6: pager nhiều client trên ảnh `product-pager`

**Trạng thái**: đã `git add -A`, **chưa** commit. Nhánh `task/kt711b-pager-multi`, worktree
`/private/tmp/vifast-wt/2`, base `66bdb061`. Không chạm `spec/`, `kernel/vifast-core`, `lib/`,
`agent/{QUEUE,DECISIONS,STATE}.md`; không nới ngưỡng; không chạy T2. Nhật ký đầy đủ:
[`kt711b.md`](../JOURNAL/kt711b.md).

## Kết luận

**Đề nghị Agent 0 chuyển `C6` = ĐẠT** với bằng chứng trên ảnh sản phẩm `product-pager`: hai client
U-mode demand-fault **cùng** Frame PA (cùng `pa=0x86000000`, `same_pa` bằng một), pager cấp **một**
Frame, đọc backend **một** lần cho lượt miss và **không** đọc lại cho lượt hit; client B đọc đúng
toàn bộ trang **và** marker do client A ghi, còn kernel đọc PA thật thấy marker của **cả hai**.
Điểm phải nói rõ: “server” là **pager của kernel** (`proc_pager`, đúng `D2-321`), không phải
`pager_server.elf` U-mode của suite `KT-70` đã xoá — xem §Hạn chế.

## 1. Thay đổi

| Tệp | Nội dung |
|---|---|
| `kernel/vifast-kbin-riscv64/src/proc_pager.rs` | Page cache một trang (Cap Frame + PA + VA): A **miss** ⇒ cấp một Frame + đọc backend một lần; B **hit** ⇒ map lại đúng Frame/PA, không đọc backend. Thêm TCB/SC thứ năm, bộ đếm backend/hit/frame, dòng `multi`, kiểm PA thật sau khi hai client thoát. |
| `kernel/vifast-kbin-riscv64/init/pager_page_common.rs` (mới) | Một nguồn VA/mẫu/marker/hàm `word(i)`/`expected_after_a(i)` cho kernel và hai client. |
| `kernel/vifast-kbin-riscv64/init/pager_demand_user.rs` | Client A kiểm **toàn bộ** trang, ghi marker A, giữ nguyên khuôn dòng evidence cũ. |
| `kernel/vifast-kbin-riscv64/init/pager_share_user.rs` (mới) | Client B demand-fault cùng VA, kiểm toàn trang với word A là marker A, ghi marker B; sai lệch ⇒ `Exit` khác không. |
| `kernel/vifast-kbin-riscv64/build.rs` | Nhúng `pager_share.elf` + theo dõi hai tệp nguồn mới. |
| `test/boot/product-fault.sh` | Regex dòng `multi`, summary mới, và ca âm không QEMU: `backend_reads` tăng hoặc `same_pa` khác ⇒ checker phải ĐỎ đúng phép kiểm `multi:`. |
| `test/boot/expected.txt` | Ghi regex dòng chứng minh của `product-pager` (ảnh này không nằm trong bảng TAP). |
| `test/boot/kt711-fault-audit.sh` | Cập nhật audit từ hai lên ba fault (A miss + B hit + kill NULL), summary có `backend_reads`/`hits`; ca âm `sepc` đột biến theo mẫu thay vì địa chỉ cứng. |

## 2. Bằng chứng cuối (phiên QEMU thứ ba)

```text scope=agent/JOURNAL/kt711b/product-fault/positive.log
# build: algo=kt134-v6 inputs=a56be22d0e1a4231 dirty=1
# pager: demand map name=demand va=0x60000000 pa=0x86000000 flags=rw_user sepc_fault=0x4000012a sepc_resume=0x4000012a same=1 reply=ok
# pager: share map name=share va=0x60000000 pa=0x86000000 flags=rw_user hit=1 backend_reads=1 sepc_fault=0x4000016c sepc_resume=0x4000016c same=1 reply=ok
# pager: multi clients=2 same_pa=1 pa=0x86000000 backend_reads=1 hits=1 frames=1 maps=2 read_ok=1 shared_write=1 ok=1
# pager: summary faults=3 demand_mapped=2 backend_reads=1 hits=1 killed=1 live_exit=0 objects=19 caps=20
# pager: ok=1
# pager halt: ok=1
```

Dòng quyết định là `multi`: hai client, **một** Frame PA, **một** lần đọc backend, **một** hit,
`read_ok`/`shared_write` đều đạt. `pa` của lượt miss và lượt hit giống nhau từng chữ số; marker A
và marker B đọc lại từ **PA thật**; `maps` bằng hai trên **cùng** một Cap Frame.

## 3. Runner (cùng log trên, phép kiểm đầy đủ)

```text scope=agent/JOURNAL/kt711b/product-fault/runner.out
ok 1 - boot: dòng danh tính bản dựng (# build:)
ok 2 - boot: 'ok 1 - k3 boot'
ok 3 - handoff: runtime product-pager
ok 4 - chính sách: fault U-mode đi core (armed)
ok 5 - demand: Frame.Map + Reply, sepc giữ nguyên (same=1)
ok 6 - demand_fault_resumed=1 (maps=1, exit=0)
ok 7 - share: client B hit page cache (backend_reads=1)
ok 8 - share: client B đọc đúng 512 word + marker của A
ok 9 - share: client B Exit(0) sau lượt hit
ok 10 - multi: clients=2 same_pa=1 backend_reads=1 hits=1 ok=1
ok 11 - kill: tác vụ NULL read bị kết liễu (state=Inactive)
ok 12 - fault_killed=1 (killed=1)
ok 13 - OS sống: tác vụ live Exit(0) sau ca kill
ok 14 - summary: faults=3 demand_mapped=2 backend_reads=1 hits=1 killed=1 live_exit=0
ok 15 - kết: '# pager: ok=1'
ok 16 - halt: ảnh kết thúc sạch
ok 17 - 0 PANIC (không dòng PANIC nào trong log)
ok 18 - 0 pager fail nội bộ
ok 19 - âm backend_reads: 2 lần đọc ⇒ checker ĐỎ đúng phép kiểm multi
ok 20 - âm same_pa: hai PA khác ⇒ checker ĐỎ đúng phép kiểm multi
# product-fault: log=agent/JOURNAL/kt711b/product-fault/positive.log checks=20 fails=0
```

## 4. Ca âm (không QEMU)

Hai đột biến trên **bản sao** log dương: tăng `backend_reads` lên hai và đổi `same_pa` thành
không. Trong cả hai lượt, `check_positive` in `not ok … - multi:` — tức phép kiểm C6 **có răng**,
không phải grep suông. Log đột biến: `product-fault/neg-backend-reads.log` và
`product-fault/neg-same-pa.log`; biên bản: `product-fault/negative-multi.out`.

## 5. Audit KT-711 cập nhật

```text scope=agent/JOURNAL/kt711b/fault-audit/check-log.out
# kt711-audit: coverage fault_types=read:3 write:0 exec:0
# kt711-fault-audit: check-log=agent/JOURNAL/kt711b/fault-audit/audit.log checks=25 fails=0
```

Năm ca âm của audit (chèn `PANIC`, đổi `state`, lật `fault_killed`, đổi `sepc`, đổi số summary)
đều đỏ đúng tag. Không có QEMU thêm cho audit: phần dương chấm trên `audit.log` của phiên QEMU
thứ hai, phần âm chạy trên bản sao.

## 6. Hạn chế và phần chưa làm

- **Không** dựng lại suite `pager_server.elf` + `pager_client_a..d`; các ELF này vẫn nằm trong
  `build.rs` mà không được nhúng. Bằng chứng C6 dùng pager kernel — đúng kiến trúc của ảnh
  `product-pager` (`D2-321`) nhưng **khác** hình thức bằng chứng lịch sử của `KT-70` (pager
  U-mode). Nếu Agent 0 yêu cầu đúng hình thức U-mode thì cần task dựng lại rig `ktest_vfs`, và
  phần đó **chưa** đóng.
- Client A ghi marker rồi `Exit`; client B đọc marker đó. Chiều ngược lại (A đọc ghi của B) không
  có vì A đã thoát — bằng chứng “cùng PA” dựa trên B đọc ghi của A + kernel đọc PA thật thấy ghi
  của B, không dựa trên một vòng đồng bộ hai chiều.
- Không chạy T2 (theo yêu cầu task); `cargo check` chỉ ở feature `product-pager`.

## 7. Đề xuất

Chuyển `C6` = **ĐẠT** với trích dẫn dòng `multi` ở §2 (ảnh `product-pager`, nhánh này), kèm ghi
chú hình thức “pager kernel” ở §6. Nếu Agent 0 giữ yêu cầu bằng chứng U-mode pager server thì giữ
`C6` = **MỘT PHẦN** và mở task riêng cho rig `ktest_vfs`.
