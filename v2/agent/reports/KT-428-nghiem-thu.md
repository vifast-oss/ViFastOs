# `KT-428` — `u1b-std` p2: bundle cap cho ảnh `exec`, thread thật, `fs.vidl` client

**Trạng thái**: DONE (phần server `fs.vidl` trong `fs_qemu` tách sang `KT-429`).
**Nhánh**: `task/kt428` → merge; ứng viên chốt `b60b9ce3`.

## Đã làm

| Hạng mục | Kết quả |
|---|---|
| Bundle cap cho ảnh `exec` (`D2-283`): VSpace, IPC buffer, TCB, SC | log `exec bundle` (số ô ghi trong khối `scope=`) |
| `thread::spawn` chạy thật (`Tcb.Configure`+`Resume`), fail-closed nêu đúng cap thiếu | log `thread spawn` (không ghi số ngoài scope) |
| Client `fs.vidl` đầy đủ (`File`/`Dir`/`write_file`) | log `fs loopback` |
| `clock` đối chiếu `# shell: uptime` cùng boot | log `clock` |
| `alloc` kế toán cấp/thu hồi Frame, không rò | log `alloc ledger` |
| Runner `vishell.sh`: boot thật + ca âm (số ca ghi trong log) | log `qemu-u1b.log` |

## Bằng chứng (trích log, không viết tay)

```text scope=kt428-2026-12-04/qemu-u1b.log
# product exec bundle: path=/u1b-demo.elf vspace=35 ipc=40 buf=41 tcb=42 sc=44 buf_va=0x40080000 ok=1 err=0 step=11
# u1b: thread spawn ok tasks=1 slot=0 running=1
# u1b: fs loopback open=ok fd=1 write=12 read=12 bytes=12 match=1
# u1b: clock ns=7286294000 ns2=7286359000 delta=65000 uptime_ms=7286 mono=1
# u1b: alloc ledger pages=3 live=3 after=0 free=65536->65536 accounting=1
```

```text scope=kt428-2026-12-04/t2.log
# gate-steps registered=84 ran=84 skipped=0 failed=0
```

```text scope=kt428-2026-12-04/soak.log
v2 nightly: PASS (7 bước; bằng chứng /Users/mps/dvchd/ViFastOs/target-task/nightly/nightly-20261204-065234-b60b9ce3; STATUS.md đã sinh)
```

```text scope=kt428-2026-12-04/mutants.log
# mutants: chạy=39 killed=39 survived=0 wrong-reason=0 stale=0 chưa-nối=0
```

```text scope=kt428-2026-12-04/l1-full.log
== l1-tier: PASS (mọi lô xanh, phủ đủ seed) ==
```

## Ngân sách (không nới hằng)

```text scope=kt428-2026-12-04/qemu-u1b.log
# product exec: path=/u1b-demo.elf src=fs bytes=24928 pid=1 tcb=11 old_entry=0x40004786 new_entry=0x4000168c old_vspace=21 new_vspace=168 freed_frames=11 new_pages=10 frames=58->57 objects=118->116 caps=119->118 check=1
```

- `MAX_MAPPINGS` giữ nguyên: lúc `exec`, VM đã giữ phần lớn ô mapping, nên ảnh mới chỉ được vừa phần dư
  (số đo trong khối trên); ảnh demo chốt vừa trang ảnh + stack + IPC, `check` xanh.
- Ô cap dự phòng cho SC phải dời sang ô kế tiếp vì ô trước đã bị `proc_nvme::SHARED_FRAME_SLOT` chiếm.
- `MAX_TCBS`, `MAX_PROCS`, `MAX_OBJECTS`, `MAX_UNTYPEDS`: không đổi.
- Thu hẹp `MAX_IO` (`D2-284`): ảnh `exec` chỉ có một trang stack; nới lại khi `KT-364a` tăng stack.

## Còn lại (tách task)

- Server `fs.vidl` trong `fs_qemu` (client `Call` cần server `Recv` + reply cap + buffer cap): đo được
  nguyên nhân (`fs_qemu` chỉ `NBRecv`/`NBSend` ⇒ client `Call` ⇒ `BlockedOnSend` ⇒ kernel dừng), kế
  hoạch trang: thêm không quá một trang, bỏ loopback khỏi ảnh QEMU ⇒ đỉnh `MAX_MAPPINGS` không đổi ⇒ **`KT-429`**.
- Bundle cap hiện gated theo path `/u1b-demo.elf`; tổng quát cho mọi ảnh `exec` ⇒ **`KT-429`**.
