# KT-424b — bằng chứng đo (QEMU thật + T0)

> Tệp này chép **nguyên văn** các dòng evidence do chương trình/runner in ra. Số đo không viết
> tay: mọi dòng dưới đây lấy từ log của `scripts/qemu-vishell.sh` và `scripts/t0.sh` chạy trên
> máy đo cục bộ (macOS, QEMU `virt`), nhánh `task/kt424b`, base `02b5615b`.

## 1. QEMU — 28/28 TAP xanh, 5 kịch bản, ảnh `product-all`

Lệnh:

```bash
export CARGO_TARGET_DIR=/Users/mps/dvchd/ViFastOs/target-task/slot-2
bash v2/user/vishell/scripts/qemu-vishell.sh
# → # qemu-vishell: checks=28 fails=0 logdir=/tmp/vs-final
```

Bằng chứng "ảnh thật, ELF từ FS, không nhúng kernel":

```text
# product exec: path=/vishell.elf src=fs bytes=24928 pid=1 tcb=11 old_entry=0x40004786 new_entry=0x40001d86 old_vspace=21 new_vspace=161 freed_frames=13 new_pages=8 frames=58->53 objects=115->109 caps=112->107 check=1
# vishell: up impl=probe
# vishell: script path=/vishell.vs bytes=191
```

`main` — chạy đủ `echo`/`set`/`while`/`if` + 5 thao tác FS qua FS U-mode rồi thoát 0:

```text
# vishell: mkdir ok /vsdir
# vishell: write /vsdir/a.txt bytes=8
# vishell: cat ok bytes=8
# vishell: ls n=1 path=/vsdir
# vishell: rm ok /vsdir/a.txt
# vishell: ls n=0 path=/vsdir
# vishell: exit code=0
# product halt: shell_exit=0 fault_seen=1 events=2 ps_replies=0 ps_n=0 kill_suspend=0 proc_up=1 ...
```

`exit3` — `exit 3` trả đúng mã, lệnh sau `exit` không chạy:

```text
# vishell: exit code=3
# product halt: shell_exit=3 ...
```

`error` — biến chưa đặt: lỗi **có tên** + dòng, mã thoát 65:

```text
# vishell: loi UnsetVariable line=2
# product halt: shell_exit=65 ...
```

`runfail` — `run /khong.elf`: `NotFound` có tên + dòng, mã thoát 66:

```text
# vishell: loi NotFound line=1
# product halt: shell_exit=66 ...
```

`runok` — `run /hello.elf` **từ trong vishell** (exec lồng, ảnh thật trên FS):

```text
RUN OK
# hello: run ok
# product halt: shell_exit=0 ...
```

## 2. Ngân sách đo được (lý do probe không link `vifast-rt`)

* ELF probe: **24.928 B**, **6 trang segment** (text 4 + rodata 1 + bss 1) ⇒ `new_pages=8` khi
  `Tcb.Exec` (6 segment + 1 stack + 1 IPC).
* Lúc shell ở prompt, máy đã dùng **56/64** slot mapping (shell + procsrv + `fs_qemu`) ⇒ con chỉ
  còn **8**; stack ảnh con do `proc_exec::run` cấp là **1 trang (4 KiB)**.
* Vì vậy script + AST nằm trong `.bss` (`StaticSlot`), probe dùng thẳng shim `vifast-urt`; biến
  thể link `vifast-rt` (33 KiB, arena 8 KiB + panic `core::fmt`) đã đo **không nạp được**:
  `# product exec: … err=3` / `# shell: run err=3` (`Load(NotEnoughMemory)`).

## 3. T0 — 17/17 xanh

```text
# t0: checks=17 fails=0
```

Gồm: host test **38 ca** (12 unit + 26 integration mock FS/exec), `cargo fmt --check`, clippy
`-D warnings` host + 3 target bare-metal (`--features probe`), `v2 rules --root v2` PASS,
build probe + `objdump-no-privileged.sh` (`insns=4630 privileged=0`), 0 `unsafe`/raw-bypass
trong `src/**`, 0 `unwrap`/`expect`/`panic!` ngoài test, 0 macro cấp phát trong mã lõi, mọi tệp
`.rs` < 1.500 dòng, header SPDX, `check-user-raw-bypass.py --selftest` 17/17 + quét chính crate
(với `vishell` thêm vào `GUARD_DIRS` **trong RAM**) 0 vi phạm.
