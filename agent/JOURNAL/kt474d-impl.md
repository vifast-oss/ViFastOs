# KT-474d — pre-check `used->idx` trước khi arm cửa sổ ngắt (giảm deadline wakes của `netsrv`)

Base: `7d87662d` (nhánh `task/kt474d-gd5`, worktree `/private/tmp/vifast-wt/2`).
Nguồn: `D2-335`, nợ đo của `KT-474c` (`agent/JOURNAL/kt474c-impl.md`: **6/12** request mạng thức
bằng `deadline_signal`, `irq_timeouts=6 waits=12`, `# product net irq: windows=12 got=6`).
Ngân sách 1,5 h. 0 dependency, 0 `unsafe` mới, 0 nới ngưỡng, 0 `#[ignore]`.

## 1. Nguyên nhân (đo được, không phải suy đoán)

`SysClock::arm()` (KT-474c) đánh dấu "một request bắt đầu"; lần `clock.now()` **kế tiếp** của engine
chặn trên `Notification`. Nhưng engine gọi `clock.now()` để tính `deadline` **trước khi đọc
`used->idx`**:

* **TX**: virtio-net hoàn tất **đồng bộ** ngay trong lần ghi cửa notify (QEMU xử lý MMIO write
  ngay trong lượt vCPU), nên tới dòng `let deadline = clock.now()` thì `used` **đã** được đẩy —
  driver vẫn arm rồi chặn, chờ một ngắt cho request đã xong.
* **RX**: frame về trong lúc driver đang xử lý request trước; `finish_irq` của request trước đọc
  `ISR` (xoá nguồn INTx) sau khi `irq::drain` giao ngắt ⇒ ngắt của frame đó **bị xoá** trước khi
  request RX kịp arm. Driver arm, không còn ngắt nào tới ⇒ cửa sổ cạn hạn 2 s (`deadline_signal`,
  `badge = 0`). Bằng chứng phụ: `# net: ping … rtt_ms=2001234` — đúng **một** cửa sổ 2 s.

## 2. Thay đổi

| Tệp | Thay đổi |
|---|---|
| `lib/vifast-virtio/src/netdev.rs` | `send_frame`/`recv_frame_wait`: **pre-check `used->idx` trước**, `deadline` tính **lười** (`Option<u64>` + `get_or_insert`) ở lần đầu *thật sự* còn phải chờ ⇒ request đã xong **không** gọi `clock.now()` (không arm, không chặn, không mở cửa sổ ngắt). 0 đổi semantics khi còn chờ thật; `timeout == 0` (poll không chờ) vẫn trả ngay. |
| `user/netsrv/src/dev.rs` | `SysClock::prechecks` + `irq_prechecks()`: đếm lần **arm còn nguyên** khi `disarm()` (engine đã pre-check thấy request hoàn tất). Ca host `kt474d_precheck_dem_arm_chua_tieu` (có arm ⇒ +1; ảnh không bind ngắt ⇒ 0). |
| `user/programs/netsrv_qemu.rs` | dòng `# net: irq_stats …` thêm trường `precheck=N` (bằng chứng A/B trực tiếp). |
| `kernel/vifast-kbin-riscv64/src/proc_netsrv.rs` | đếm `irq_deadlines` của pha nạp, in `# product net irq: windows=… got=… deadlines=…`. |
| `test/boot/product-general.sh` | **5** phép kiểm dương mới: `precheck>0`, `# product net irq: … deadlines=0`, và 3 dòng **dữ liệu** (DHCP lease, ping `n=1 sent=1`, TCP `send=15`) — chống hồi quy "pre-check đổi đường dữ liệu". |

## 3. Bằng chứng A/B `product-general` (cùng máy, cùng runner, cùng commit cha)

### Trước vá (base `7d87662d`)
```
# net: irq_stats bound=1 irq_wakes=6 irq_timeouts=6 acks=6 isr_hits=6 ack_err=0 waits=12 last_err=0 last_mr0=0x0 last_mr1=0x0
# product net irq: windows=12 got=6 claims_delta=6 last_irq=34 state_after=2
# net: ping 10.0.2.2 ok n=1 sent=1 rtt_ms=2001234
# net: dhcp ip=10.0.2.15 gw=10.0.2.2 mask=255.255.255.0 dns=10.0.2.3 server=10.0.2.2 prefix=24 lease_s=86400 attempts=2
# net: tcp connect 10.0.2.2:45678 state=closed recv=0 send=15 close=0
# uart: rx_epoch=1 notifications=1 notify_wakes=1 notify_pending=0 notify_err=0
```

### Sau vá (nhánh `task/kt474d-gd5`)
```
# net: irq_stats bound=1 irq_wakes=5 irq_timeouts=0 acks=5 isr_hits=5 ack_err=0 waits=5 last_err=0 last_mr0=0x400000000 last_mr1=0x400000000 precheck=7
# product net irq: windows=5 got=5 deadlines=0 claims_delta=5 last_irq=34 state_after=2
# net: ping 10.0.2.2 ok n=1 sent=1 rtt_ms=201
# net: dhcp ip=10.0.2.15 gw=10.0.2.2 mask=255.255.255.0 dns=10.0.2.3 server=10.0.2.2 prefix=24 lease_s=86400 attempts=2
# net: tcp connect 10.0.2.2:45678 state=closed recv=0 send=15 close=0
# uart: rx_epoch=1 notifications=1 notify_wakes=1 notify_pending=0 notify_err=0
```

| Số đo | Trước | Sau | Kết luận |
|---|---:|---:|---|
| `deadlines` pha nạp (kernel) | 6 | **0** | nợ `KT-474c` trả hết trên đường đo |
| `windows` pha nạp | 12 | 5 | chỉ mở cửa sổ khi còn chờ thật |
| `irq_timeouts` (driver) | 6 | **0** | 0 request thức bằng deadline |
| `waits` (driver) | 12 | 5 | 7 request không còn chờ |
| `precheck` (driver) | 0 | **7** | pre-check `used->idx` chạy đúng |
| `irq_wakes` | 6 | 5 | **> 0** giữ nguyên |
| `acks` / `isr_hits` | 6 / 6 | 5 / 5 | khớp (không nuốt ngắt) |
| ping `rtt_ms` | 2001234 | 201 | mất trọn một cửa sổ 2 s |
| DHCP / TCP | lease như cũ, `send=15` | **y nguyên** | 0 mất dữ liệu |

`# irq drivers: windows=5254 irq_wakes=5254 deadlines=0 handlers=2 line=33 …` (handler FS, không
đổi) — dòng đo của vòng chạy chính giữ nguyên `deadlines=0` như trước.

**Lần đo lặp lại** (sau khi thêm 3 phép kiểm dữ liệu, cùng ảnh/cùng máy): chia `precheck`/`waits`
dịch theo **đua** giữa lúc request hoàn tất và lúc arm (`6/6` thay vì `7/5`) — bất biến của DoD
giữ nguyên: `irq_timeouts=0`, `# product net irq: windows=6 got=6 deadlines=0`, `rtt_ms=71`:

```
# net: irq_stats bound=1 irq_wakes=6 irq_timeouts=0 acks=6 isr_hits=6 ack_err=0 waits=6 last_err=0 last_mr0=0x400000000 last_mr1=0x400000000 precheck=6
# product net irq: windows=6 got=6 deadlines=0 claims_delta=6 last_irq=34 state_after=2
# net: ping 10.0.2.2 ok n=1 sent=1 rtt_ms=71
```

## 4. Vì sao 0 mất dữ liệu / 0 treo

- Pre-check chỉ **bỏ arm**; đường hoàn tất (`used_elem`, `arm_rx`, `tx_last_used`) **giữ nguyên**.
- Request còn chờ thật vẫn đi đúng đường cũ: `clock.now()` chặn, kernel mở cửa sổ, `deadline_signal`
  vẫn là lưới an toàn (`badge = 0`) — không bỏ nhánh fail-closed nào.
- Ảnh `net-no-irq` (không cấp cap `Notification`): `arm()` là no-op (`wait = None`) ⇒ pre-check
  không đổi hành vi, `precheck=0`, vẫn in fail-closed và chạy DHCP/ping/TCP bằng poll.
- Ngắt "thừa" (của TX đã xong) còn pending ở PLIC sẽ được lần chờ kế tiếp tiêu (đếm `irq_wakes`),
  `finish_irq` đọc `ISR` + `Ack` đúng thứ tự: không có line bị mask vĩnh viễn.

## 5. Cổng

- T0: `cargo test -p vifast-core -p vifast-sim -p vifast-virtio` + `cargo test -p vifast-netsrv`
  (host, `--cfg rt_alloc`) + `./bin/vifast check` — xem §6.
- `product-general`: dương 20/20; ca âm `iommu-dma`/`pager`/`blk-no-irq` + `net-no-irq` fail-closed
  (log `/tmp/kt474d-t0/gates/`).
- `vishell` 56/56; `nvme` 21/21; `product-smp` 36/36 — §6.

## 6. Kết quả cổng

| Cổng | Lệnh | Kết quả | Log |
|---|---|---|---|
| T0 host | `cargo test -p vifast-core -p vifast-sim -p vifast-virtio` | PASS (vifast-virtio 18 ca, có ca `kt474d_precheck_dem_arm_chua_tieu`) | `/tmp/kt474d-t0/final/t0.log` |
| T0 host | `cargo test --manifest-path user/Cargo.toml -p vifast-netsrv` (`--cfg rt_alloc`) | PASS (19 + 17 ca) | `/tmp/kt474d-t0/final/t0.log` |
| T0 | `./bin/vifast check` | **52/52** `gate-steps … failed=0` | `/tmp/kt474d-t0/final/t0.log` |
| product-general dương | `product-general.sh` (5 phép kiểm mới) | **23/23** | `/tmp/kt474d-t0/gates/positive.log` |
| product-general âm | `--negative iommu-dma` / `pager` / `blk-no-irq` | **4/4**, **5/5**, **6/6** | `/tmp/kt474d-t0/gates/{iommu-dma,pager,blknoirq}.log` |
| product-general âm | `--negative net-no-irq` (fail-closed) | **8/8** | `/tmp/kt474d-t0/gates/netnoirq.log` |
| vishell | `test/boot/vishell.sh` | **56/56**, 0 `not ok` | `/tmp/kt474d-t0/vishell/run.log` |
| nvme | `test/boot/nvme.sh --no-build` | **21/21** `fails=0` | `/tmp/kt474d-t0/nvme/run.log` |
| product-smp | `test/boot/product-smp.sh` | **36/36** `fails=0` (ca âm `single-hart` đỏ đúng) | `/tmp/kt474d-t0/smp/run.log` |

Ca âm `net-no-irq` (bằng chứng fail-closed **giữ nguyên**, pre-check không đổi đường poll):

```
# net: irq none stage=set_notification code=8 mode=poll bound=0
# net: irq_stats bound=0 irq_wakes=0 irq_timeouts=0 acks=0 isr_hits=0 ack_err=0 waits=0 last_err=0 last_mr0=0x0 last_mr1=0x0 precheck=0
# product net irq: windows=0 got=0 deadlines=0 claims_delta=0 last_irq=10 state_after=0
# net: dhcp ip=10.0.2.15 … attempts=2
# net: ping 10.0.2.2 ok n=1 sent=1 rtt_ms=136
# net: tcp connect 10.0.2.2:45678 state=closed recv=0 send=15 close=0
```

## 7. Rủi ro / nợ

- `deadline` giờ tính từ lần đọc đồng hồ **đầu tiên sau pre-check** (thay vì trước khi đọc ring):
  khi request còn chờ, sai lệch chỉ bằng thời gian đọc `used` (vài chục ns). Nếu một cửa sổ ngắt
  cạn hạn (mất ngắt thật), driver poll thêm tối đa `timeout` **sau** khi thức — không nới ngưỡng
  nào, chỉ đổi mốc tính; nhánh fail-closed vẫn là `Timeout` hữu hạn.
- `precheck` đếm cả nhánh thoát sớm trước lần đọc đồng hồ đầu (`BadFrame`/`NotReady`): trên đường
  I/O bình thường `errors=0` nên số này = đúng số request hoàn tất trước khi arm.
- Ảnh `product-general` chỉ giữ `netsrv` sống; `blksrv` (`KT-474b`) có cùng khuôn arm/deadline
  nhưng đo được `deadlines=0` từ trước (nghỉ đúng lúc) — **không** chạm trong task này.
