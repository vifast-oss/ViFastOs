# `KT-430` — giữ `RIGHT_GRANT` khi chuyển cap qua IPC

**Trạng thái**: DONE (đổi **ngữ nghĩa core**, duyệt `D2-290`; kỳ vọng `ktest` cập nhật theo `D2-292`).
**Ứng viên**: `183c911a`.

## Đã làm

- Core: cap cài sang receiver = **đúng quyền cap nguồn** (nguồn có `RIGHT_GRANT` thì cap nhận cũng có);
  nguồn **thiếu** `RIGHT_GRANT` vẫn **thất bại mềm** — bất biến không nới. Sửa `core_capxfer.rs`,
  `ipc.rs`, `spec.rs` (comment), `sim/.../ipc_ops.rs`, `v1c §10` (tài liệu).
- `namesrv`: `CNode.Move` cap dịch vụ từ receive window sang ô bảng tên (window[0] trống lại cho
  request sau), `lookup` trả **chính cap đã giữ** (evidence `cap=ok`).
- `fs_qemu`: dùng cap **thật** do `lookup` trả, `CNode.Move` sang ô riêng (chừa window[0] cho buffer
  `fs.vidl`); chỉ fallback cap rig khi namesrv trả `Ok(None)` và in dòng có tên.

## Bằng chứng (ứng viên `183c911a`)

```text scope=kt430-2026-12-05/ktest.log
# KTEST: 9/9 boot sạch (smp=1, NBOOT=1, ảnh/boot=ktest ktest-guard ktest-user ktest-pager ktest-proc ktest-exec ktest-ipc ktest-irq ktest-iommu)
```

```text scope=kt430-2026-12-05/t2.log
# gate-steps registered=84 ran=84 skipped=0 failed=0
```

```text scope=kt430-2026-12-05/mutants.log
# mutants: chạy=41 killed=41 survived=0 wrong-reason=0 stale=0 chưa-nối=0
```

```text scope=kt430-2026-12-05/soak.log
v2 nightly: PASS (7 bước; bằng chứng /Users/mps/dvchd/ViFastOs/target-task/nightly/nightly-20261204-223824-183c911a)
```

```text scope=kt430-2026-12-05/l1-full.log
== l1-tier: PASS (mọi lô xanh, phủ đủ seed) ==
```

```text scope=kt430-2026-12-05/miri.log
--- nightly 1: PASS (7572s; log /Users/mps/dvchd/ViFastOs/target-task/nightly/nightly-20261204-234309-183c911a/step-1-miri.log)
```

## Kiểm khác

`vifast-core` 266 ca, `vifast-sim` 496 ca (gồm `.scn` K1c), `nvme.sh --fs` 27/27, `vishell.sh` 32/32,
`v2 check` PASS. 0 nới hằng; 0 `unsafe` mới; không thêm bit `MessageInfo`.
