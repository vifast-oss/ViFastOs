# Nhật ký ngày 2026-12-15 (đêm 15→16/12, giờ JST)

- **U1 ĐÓNG** (`KT-820..KT-824`): Web Desktop đĩa bền `./bin/vifast ui os --disk os.img`; e2e 2 boot cùng đĩa 18/18; bằng chứng T2 #90 + nightly #21 + soak `@25daa10a` (chi tiết `agent/STATE.md`, `agent/JOURNAL/K6-EVIDENCE-CURRENT.md`).
- **U2 — cụm kernel (subagent song song)**:
  - `KT-825` (`DM-02`): `MAX_PROCS` 6→12 chỉ `profile-general`; `slot_index`/`set_load_slot` fail-closed (`LoadError::SlotRange`); rig `proc_termsrv` (feature `term-srv` chỉ `product-general`) nạp `termsrv_qemu.elf` ô 6 + cap Endpoint shell ô 53; `term-slot.sh` 14/14.
  - `KT-740` M2/M3: `termsrv_qemu.elf` = server `term.vidl` thật (`Recv` ep 9/Reply 29, `Frame.Map/Unmap` + `CNode.Delete(window 13)`, `TermSrv::handle`, luôn reply, `put`→`DebugPutStr`, `get`→buffer client); `termsrv` giữ ring UART; `shell` client `cfg(shell_termsrv)` (`TEXT_MAX=384`, `END`→Notification); `product-general.sh` 34 checks + ca âm no-net 5/5.
  - `KT-826` (`DM-13`): pool 4 ô con `profile-general` (`proc_spawn_pool.rs`: VA `7..10`, TCB/SC/arena riêng; `prime_object_slots` xử lý trần `VSpace < 255` của core), multi-`spawn`/`ps`/`kill`/`wait`/`reap` sạch; `Svc/service` dời sang `proc_ev.rs` (`proc_rt` 1419); `spawn.sh` 93 checks, `product-general` 34/34, `product-smp` 56/56.
  - `KT-827` (`DM-14`): `Watchdog` host-test (`vifast-plat-riscv64-logic`, 5 ca) + `proc_rt.rs` đo tiến bộ (`last_activity`), `WATCHDOG_SECS=600` giữ nguyên.
  - `KT-828`: `KeyEvent` 16 biến thể + `feed_event`/`term_bytes`/modifier (`vifast-virtio::input`), 38 test input (8 mới) + 15 inputsrv; `input.sh`/`gpu.sh` xanh.
  - `KT-741` phần host+2-client: `FilesService` trên `fs.vidl` 10 method + `FsSink`/`FsRequest` (không sink ⇒ giữ đường shell KT-822), `uigw-live --fs-sync` 2 client + `reconnect last_seq`; 161 + 41 test; e2e 18/18. Còn nối guest (`FsSink` trong ảnh QEMU).
- **Cổng cụm kernel**: `check` PASS; **T2 #93 PASS `@d5320a7f`**; **nightly #23 PASS 3/3** (`@d5320a7f`). **Soak trên inputs mới chưa sạch** — 2 flake T-INFRA đã ghi log (`agent/JOURNAL/flake-product-x86_64-20261216.log`, `agent/JOURNAL/flake-pmemsave-ring-20261216.log`); `G4` vẫn neo soak 7/7 `@117132fd`.
- **Điều tra flake x86 UART** (nhánh `task/kt832-x86-uart`, commit `71c5cc22`, worktree `/Users/mps/dvchd/wt-x86-uart`, `KT-832` READY): gốc là FCR 16550 ngưỡng FIFO 14 byte (`0xC7`) — RDI chỉ bật qua timeout ký tự khi QEMU_CLOCK_VIRTUAL không chạy; sửa `0x07` (ngưỡng 1 byte): harness tái hiện 5/250 đỏ → 63/63 PASS; `--red-selftest` 10/10; chờ T2+nightly+soak phiên sau.
- **Sổ**: `QUEUE` 65 DONE; `KT-829` (`product-desktop`) READY; `KT-741` READY (phần guest); `KT-832` READY; `DEMAND` `DM-13`/`DM-14` DONE.
- **Dọn**: xoá 17 worktree đã hợp nhất (giữ `wt-x86-uart`); không còn QEMU/tiến trình nền.
