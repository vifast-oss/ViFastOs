# `KT-427` — tái neo hai đột biến U-mode (`df`, `net-one-caller`)

**Trạng thái**: DONE.

## Đã làm

- `mut-df-round-up` neo lại vào `fssrv::statfs` (làm tròn tổng block) — đường `df` nay chạy U-mode.
- `mut-net-one-caller` neo lại vào `netsrv::SocketServer::open` (giả định server chỉ một caller).
- Thêm hai suite host (`user-fssrv-host`, `user-netsrv-host`) + hai test bắt được (chỉ thêm test,
  không đổi logic sản phẩm).

## Bằng chứng

```text scope=kt427-2026-12-04/mutants.log
ok - mut-df-round-up: KILLED (6.1 s) copy=/tmp/kt403-mutants-wzajsyx_/mut-mut-df-round-up patches=1 git=HEAD rc=101 marker=ok log=/tmp/kt403-mutants-wzajsyx_/mut-df-round-up.log
ok - mut-net-one-caller: KILLED (5.9 s) copy=/tmp/kt403-mutants-wzajsyx_/mut-mut-net-one-caller patches=1 git=HEAD rc=101 marker=ok log=/tmp/kt403-mutants-wzajsyx_/mut-net-one-caller.log
# mutants: chạy=41 killed=41 survived=0 wrong-reason=0 stale=0 chưa-nối=0
```
