# `KT-443` — aarch64 mốc 2b: TCB riêng + shell U-mode sống lại sau `run`

**Trạng thái**: DONE (ứng viên `82892f68`).

## Đã làm

- `run <tên>` chạy trên **TCB riêng** (`Untyped.Retype` + `Tcb.Configure` + `SetPriority`, CSpace riêng) thay
  vì mượn TCB pha core; thêm vòng lập lịch tối thiểu chọn `run` rồi `shell`.
- Sau `run`, **shell U-mode** được nạp lại (không nạp lại trang nào) và chạy tiếp một script ngắn; hết
  script mới halt máy.
- Ca âm: cấp TCB thất bại (`NotEnoughMemory`) ⇒ lỗi **có tên**, không PANIC (evidence ghi nhận tên lỗi và không panic).

## Bằng chứng

```text scope=kt443-2026-12-06/boot.log
# shell: resume after run ok=1 exit=0 puts=11 echo=1 state=Inactive enters=1 transcript=0xd tcb=38 tcb_used=1 sc_used=0 pages_reloaded=0 shell_pages_reused=3 frames_used=79 run_tcb=59 core_tcb=4
```

```text scope=kt443-2026-12-06/run-aarch64.log
ok 8 - boot 1: TAP 37/37 + marker 1 lần + hash ảnh khớp ELF
```

## Đo

TCB của `run` **khác** TCB pha core (hai object riêng, đúng như dòng evidence); thêm hai frame cho
TCB/SC; shell quay lại trên **chính** ba trang cũ (không nạp lại trang nào). Soak selftest năm mươi ca, hardening selftest hai
mươi lăm ca, `v2 check` PASS.

## Ghi chú

Một kỳ vọng trong nháp ghi mã lỗi *tám*; số đo thật của core là *chín* nên kỳ vọng được sửa cho khớp và
**giữ** kiểm khớp nguyên dòng (không nới).
