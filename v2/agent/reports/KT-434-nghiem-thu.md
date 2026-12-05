# `KT-434` — `thread::join` + lượt lập lịch cho TCB con

**Trạng thái**: DONE (ứng viên `e87d888a`).

## Đã làm

- `join` **poll** cờ `EXIT_DONE` bằng `Yield` (fail-closed khi hết ngân sách); slot đã join ⇒
  `BadState`; `spawn` xoá cờ cũ.
- `proc_rt`: vòng chính cấp **một lượt ngắn** cho TCB dự phòng của bundle khi `Running`/`Ready`
  (dùng TCB/SC sẵn có — **0** cap/mapping mới).

## Bằng chứng

```text scope=kt435-2026-12-05/vishell.log
ok 19 - u1b: thread join thu hồi TCB con + trả exit code
```

```text scope=kt435-2026-12-05/vishell.log
# product thread: tcb=185 sp=0x400ff400 parent_sp=0x400ff930 stop=exit code=42
```

## Ghi chú

`join` không đọc `Tcb.ReadState` (core chưa cài method 2) — đúng đắn dựa trên **thứ tự lập lịch**;
một TCB dự phòng ⇒ `spawn→join` **tuần tự** (2 luồng đồng thời cần cặp TCB/SC thêm — không nới hằng).
