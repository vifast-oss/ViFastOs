# `KT-440` — đòi lại bốn ô mapping

**Trạng thái**: DONE (ứng viên `437aa0bb`).

## Đã làm

- Đo phân rã: nền trước `exec` giảm bốn ô (năm mươi tư xuống năm mươi); trần ảnh mới tăng bốn ô
  (hai mươi lên hai mươi tư).
- Hai thay đổi **chỉ-kích-thước** (duyệt `D2-306`): LTO fat cho `fs_qemu` (ảnh hai mươi sáu còn hai mươi ba trang) và script linker riêng cho `namesrv` gộp `.text`+`.rodata` thành một segment `R-X`
  (bốn còn ba trang, W^X giữ nguyên).
- Nâng lại `BIG_PAGES` cho khớp trần mới.

## Bằng chứng

```text scope=kt440-2026-12-06/exec-budget.log
ok 17 - exec-budget.sh: ảnh exec lớn hơn trần cũ chạy, vượt trần báo NotEnoughMemory, rollback giữ ảnh cũ
```

## Không giảm thêm được

Stack `namesrv` đã một trang từ `KT-436b`; **không** bỏ được IPC buffer (`register` nhận cap
`Endpoint` vào receive window, thiếu buffer trả `Alignment`); stack `fs_qemu` hai trang **đo được
tràn** (`scause=0xf`) nên giữ ba.
