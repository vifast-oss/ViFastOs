# RECON W9 — 3 driver U-mode song song (`KT-421` net / `KT-422` blk / `KT-423` gpu) + hạ tầng virtqueue U-mode

**Chỉ đọc.** HEAD `d4038ded`, `main`, cây sạch. 0 build, 0 QEMU, 0 sửa repo.
Nhãn: `[V1:CODE]` = đọc trực tiếp mã; `[TK]` = thiết kế đề xuất; `[ƯL]` = ước lượng cần đo.

---

## 0. Kết luận trước (5 dòng)

1. **KHÔNG dựng `v2/lib/vifast-virtio-u`.** `vifast-virtio` **đã** là crate U-mode hợp lệ và **đã**
   được một crate U-mode phụ thuộc: `v2/user/programs/Cargo.toml:22` khai
   `vifast-virtio = { path = "../../lib/vifast-virtio" }`, và `step_user_workspace`
   (`v2/bin/lib/steps_check.sh`) lint nó cho **3 target bare-metal** `[V1:CODE]`. Crate thuần
   (`#![no_std]`, `#![forbid(unsafe_code)]`, 0 dependency, 0 `alloc`, 0 `static mut`, 0 `cfg(target_arch)`)
   ⇒ `queue.rs`/`pci.rs`/`pcibus.rs`/`features.rs`/`mmio.rs`/`dma.rs`/`netdev.rs`/`blkdev.rs`/`gpudev.rs`
   **dùng lại nguyên trạng, 0 copy-rewrite**.
2. Cái **thiếu** chỉ là **adapter 2 trait**: `impl MmioBus` trên `MmioRegion` + `impl DmaPool` trên
   `DmaBuf`. ~300 LOC, `#![forbid(unsafe_code)]`, phải ở **crate U-mode riêng** (không `v2/lib/`:
   kéo `vifast-urt` có `unsafe` vào đồ thị kernel).
3. **Chặn cứng chưa ai làm**: `DmaRegion::from_mapped` đang `#[cfg(test)]`
   (`v2/user/runtime/dma.rs:86-95`) ⇒ **hôm nay driver W9 KHÔNG có đường mint token** ⇒ `DmaBuf`
   không dùng được. Đây là P0 của `KT-420e` mà **danh sách tệp trong QUEUE không nhắc**
   (`v2/user/runtime/dma.rs` vắng mặt).
4. Trên ảnh sản phẩm `rv`, **IOMMU vắng mặt** (`user/mem.rs:56` bọc `#[cfg(feature = "iommu")]`, chỉ
   ảnh `ktest-iommu` bật) ⇒ `IOSpace.Attach` = `NotSupported 18` ⇒ DMA phải đi **PA** lấy từ
   `Frame.GetAddress`. QUEUE `KT-421`/`KT-422` ghi "`IOSpace` + `IrqHandler`" như **bắt buộc** — sai
   với ảnh thật.
5. **3 cặp tệp 0 % chồng** khả thi, nhưng chỉ khi có **1 commit prep của Lead** (đăng ký 3 member +
   `Cargo.lock`) và **1 task hạ tầng** (adapter) chạy trước Đợt A. Nếu không: cả 3 task cùng ghi
   `v2/user/Cargo.lock` ⇒ xung đột merge 3 chiều.

---

## 1. Thiết kế chung: `v2/user/virtio-u/` (package `vifast-virtio-u`)

### 1.1 Vì sao **không** `v2/lib/vifast-virtio-u`

| | `v2/lib/*` | `v2/user/*` |
|---|---|---|
| workspace | `v2/Cargo.toml` (host + kernel) `[V1:CODE]` | `v2/user/Cargo.toml` (U-mode) |
| ai build | `cargo check` kernel + 3 arch | `step_user_workspace` 3 target bare-metal |
| deps | không được kéo `vifast-urt` (có `unsafe`) | đã có `vifast-urt` |
| B1.1 ratchet | `sources = [vifast-core, vifast-plat-*]`, quét `v2/kernel/*/Cargo.toml` | **ngoài phạm vi** (xem §3.3) |

Adapter **buộc** phải gọi `MmioRegion`/`DmaBuf` (nằm ở `vifast-urt`) ⇒ đặt ở `v2/lib/` sẽ kéo
`vifast-urt` vào đồ thị kernel ⇒ vi phạm tinh thần "kernel không link shim U-mode". **Kết luận:
`v2/user/virtio-u/`.**

### 1.2 Nội dung (5 tệp, ~900 LOC kèm test `[ƯL]`)

```text
v2/user/virtio-u/
├── Cargo.toml          # no_std; deps: vifast-virtio, vifast-rt, vifast-urt  (~25)
├── src/lib.rs          # #![forbid(unsafe_code)], tái xuất, doc        (~90)
├── src/bus.rs          # impl MmioBus cho BarWindow<'_>                 (~150)
├── src/pool.rs         # impl DmaPool cho DmaArena trên 1 DmaBuf         (~190)
├── src/open.rs         # PciReport -> Transport + BarWindow + Pool       (~90)
└── src/fake.rs         # #[cfg(feature="fake")] thiết bị virtio-pci giả  (~330)
```

### 1.3 `src/bus.rs` — `MmioBus` trên `MmioRegion`

```rust
pub struct BarWindow<'a> {
    bar: &'a MmioRegion,      // cửa sổ BAR, đã kiểm biên/căn lề bởi MmioRegion::new
    faults: Cell<u32>,        // đếm truy cập bị từ chối (Cell là core, không unsafe)
}
```
- `read8/16/32` = `self.bar.read_u*(off as usize)` với `off = addr - bar_base`, `Err` ⇒ `faults += 1`,
  trả `0`. **Vì sao không panic**: `MmioBus` là trait thuần không `Result` (`mmio.rs:24-57`), đổi chữ
  ký là đổi `vifast-virtio` (không được). Fail-closed bằng **bộ đếm `faults`** mà driver đọc lại
  trong evidence (`# netsrv: mmio_faults=0`) ⇒ sai địa chỉ **không im lặng**.
- `write64` = 2 × `write_u32` **không** dùng (BAR virtio không cần `write64`, nhưng trait bắt buộc):
  cài bằng 2 lần `write_u32` little-endian.
- `fence()` = `atomic::fence(SeqCst)` (giữ đúng hợp đồng §2.7.13; `MmioBus::fence` mặc định no-op).
- `notify(addr, q)` = `write_u16` (mặc định của trait đã đúng layout §4.1.4.5) — **không** override.

**Tái dùng 100 %**: `Transport::from_report(&PciReport)` (`blkdev.rs:118`) tính sẵn `common/notify/
device_cfg/isr` = `bar_base + caps.*.offset` ⇒ `BarWindow` chỉ cần `MmioRegion` của **cả BAR**, không
cần map từng capability.

### 1.4 `src/pool.rs` — `DmaPool` trên `DmaBuf`

```rust
pub struct DmaArena {
    buf: DmaBuf,             // token đã tiêu thụ: 1 vùng liên tục từ ram_untyped
    inner: dma::DmaArena,    // bump allocator thuần của vifast-virtio (tái dùng!)
    base_pa: u64,            // = Frame.GetAddress của Frame gốc
}
```
- `alloc(len, align)` → `inner.alloc(base_pa, len, align)` (tái dùng `vifast_virtio::dma::DmaArena`,
  **0 viết lại**) trả `vifast_virtio::dma::DmaBuf { off, len, pa }` — `pa` = **iova** (IOVA nếu có
  IOMMU, **PA** nếu không).
- `bytes()` → `self.buf.as_mut_slice()` (lát trên toàn arena; `DmaBuf` không `Copy` ⇒ chủ duy nhất).
- `read_u16(off)` / `read_u8(off)` → **cần volatile thật**; hiện `DmaBuf` chỉ có `as_slice()`
  (đọc thường ⇒ compiler được phép cache/hoist khỏi vòng poll). Thêm vào
  `v2/user/runtime/dma.rs` (tệp **duy nhất** được `unsafe`, `D2-17`):
  ```rust
  pub fn read_u8_at(&self, off: usize) -> Result<u8, DmaError>   // ~8 LOC
  pub fn read_u16_at(&self, off: usize) -> Result<u16, DmaError> // ~8 LOC
  pub fn write_at(&mut self, off: usize, bytes: &[u8]) -> Result<(), DmaError> // ~10 LOC
  ```
  rồi `vifast-rt` tái xuất ⇒ `pool.rs` vẫn `#![forbid(unsafe_code)]`.
- `sync_for_device/cpu` → `DmaBuf::sync_for_device/cpu` (`SeqCst`; nợ `HW1` a64 giữ nguyên).

### 1.5 Cái **KHÔNG** cần viết (và vì sao)

| Thành phần | Kết luận | Bằng chứng |
|---|---|---|
| `Virtqueue::{new,add_*,kick,pop_used}` tự viết | **BỎ** — `netdev`/`blkdev`/`gpudev` đã làm đủ trên `queue::SplitQueue` + `DmaPool` | `netdev.rs:326-703`, `blkdev.rs:362-617`, `gpudev.rs:312-802` |
| `queue.rs` copy-rewrite | **BỎ** — 233 dòng thuần, chỉ đọc/ghi byte trên `&mut [u8]`, **0 PA, 0 unsafe** | `queue.rs:129-232` |
| `pci.rs`/`pcibus.rs` copy | **BỎ** — `pcibus::discover`/`probe_assigned` chỉ cần `PciBus`/`PciCfg` do `pcidrv` cài | `pcibus.rs:157-172,357-568` |
| `features.rs` copy | **BỎ** — hằng + `status_sequence_ok` | `features.rs:1-53` |
| Ring/descriptor layout tự dựng lại | **BỎ** — `VqLayout::new` suy offset từ `queue_size` | `queue.rs:84-127` |

> **Số dòng tiết kiệm**: ~1.100 LOC (nếu copy cả `queue`+`pci`+`pcibus`+ring logic) và ~300 LOC nếu
> tự viết `Virtqueue` mới. Đây là kết luận **quan trọng nhất** của RECON: hạ tầng virtqueue U-mode
> **đã có sẵn** dưới dạng trait; chỉ thiếu lớp keo 2 trait.

### 1.6 Hợp đồng token `DmaRegion` (`KT-420d`) — chỗ cần mở

Hiện `DmaRegion` chỉ mint được trong `cfg(test)`:
```rust
#[cfg(test)] pub(crate) const fn from_mapped(va, bytes) -> Option<Self>   // dma.rs:86
```
W9 cần đường **production** (chữ ký an toàn, **không** nhận VA thô):
```rust
// v2/user/runtime/dma.rs — mint công khai, chỉ nhận Frame do runtime đã map
pub fn from_frame(frame: &page::Frame, va_of_frame: usize) -> Option<DmaRegion>
```
`va` = VA runtime đã `Frame.Map` (không phải driver tự khai), `bytes` = `frame.bytes()`.
**1 token ↔ 1 arena** (arena chính là Frame 2 MiB / 4 KiB đã map) ⇒ 4 rào chắn của `KT-420d`
(`token !Copy`, biên, `SAFETY`, objdump) **giữ nguyên**, không nới.

---

## 2. Hợp đồng từng task

### 2.1 Bảng chung

| | `KT-421` net | `KT-422` blk | `KT-423` gpu |
|---|---|---|---|
| crate | `v2/user/netsrv/` (`vifast-netsrv`) | `v2/user/blksrv/` (`vifast-blksrv`) | `v2/user/gpusrv/` (`vifast-gpusrv`) |
| device id (vendor `0x1af4`) | `0x1000` / `0x1041` | `0x1001` / `0x1042` | `0x1050` / `0x1010` |
| class | `02:00:00` | `01:00:00` | `03:00:00` |
| `VirtioKind` | `Net` | `Blk` | `Gpu` |
| số queue | **2** (rx=0, tx=1) | **1** (req=0) | **2** (ctrl=0, cursor=1) |
| `QUEUE_SIZE` | 16 | 8 | 16 |
| BAR | **BAR4 64-bit (16 KiB)** chứa 4 capability; `caps.bar == common.bar` | như net | như net |
| feature đàm phán | `VERSION_1`(32) + `MAC`(5) nếu có | `VERSION_1` + `FLUSH`(9) nếu có | `VERSION_1`; **không** `VIRGL`/`EDID`/`RESOURCE_BLOB` |
| `ram_untyped` cần | **4 KiB** (`Retype(Frame,12)`) | **4 KiB** (`12`) | **2 MiB** (`Retype(Frame,21)`) vì FB 1.200 KiB phải **liên tục vật lý** |
| IOVA | `PA` nếu `Attach`=`NotSupported` | như net | như net |
| ngắt | **poll** `used->idx` (không IRQ, không MSI) | poll | poll |
| BDF | **không hardcode** — `pcibus::discover`/`probe_assigned` | như net | như net |
| nối ảnh QEMU | `KT-421c` | `KT-422c` | `KT-423f` |

### 2.2 Vì sao **không** hardcode BDF
`pcibus::discover` quét `(bus,dev,func)` và so `(vendor,device)` (`pcibus.rs:357-378`) — đúng thứ
`pcidrv` phải bọc. QEMU `riscv64` gán slot theo thứ tự `-device`, đổi thứ tự dòng lệnh là đổi BDF ⇒
hardcode = flaky. `KT-423b/g` (`nvmesrv`) thì **buộc** tìm theo **class** `01:08:02` (không có device
id virtio) — `pcidrv` phải hỗ trợ cả hai khoá tìm.

### 2.3 Chuỗi bring-up U-mode (đúng đường `KT-419e` đã chứng minh)

```text
boot caps (boot_abi=3, KT-420e): 35 self_vspace | 36 ram_untyped | 37 irq_ctrl | 38 pci_ecam | 39 pci_mmio
  │
  ├─ 38 pci_ecam (Frame 2 MiB, add_boot_frame)  → Frame.Map(RW) → MmioRegion(2 MiB) → PciCfg (ECAM)
  │     → pcibus::discover(kind) → PciReport { bar_base, caps, bar_size, … }
  ├─ 39 pci_mmio (Device Untyped) → Untyped.Retype(Frame,12|21) → Frame.Map(device=true,RW)
  │     → MmioRegion(bar_size) đặt tại VA = win_va + (bar_base - PCI_MMIO_WINDOW_BASE)
  ├─ 36 ram_untyped (RAM Untyped) → Untyped.Retype(Frame,12|21) → Frame.Map(RW)
  │     → Frame.GetAddress → pa → DmaRegion::from_frame → DmaArena{pal}
  ├─ 37 irq_ctrl → (poll nên CHƯA dùng)
  └─ 35 self_vspace → cap đích của mọi Frame.Map
```

Bằng chứng sống cho mắt xích khó nhất (`Device Untyped → Retype → Map(device) → MmioRegion`):
`KT-419e` đã có (`v2/user/programs/irq_mmio.rs`, `ktest-irq`, `expected.txt` đã ghi `ktest-irq 2 2`)
`[V1:CODE]` — W9 **không** phải mở lại.

### 2.4 "0 chạm kernel" bằng cách nào

| Task | Cách | Kiểm bằng máy |
|---|---|---|
| `KT-421`/`422`/`423` | crate **lib** trong `v2/user/<srv>/`; **không** `[[bin]]` chạy được, chỉ `src/bin/elf-probe.rs` để có ELF cho `objdump` | `git diff --name-only <base>..HEAD -- v2/kernel/ v2/test/boot/ spec/` = 0 |
| `KT-421c`/`422c`/`423f` | nối ảnh: `kbin-riscv64/build.rs` (`Program::new` + `compile::export_user_elf`) + `v2/test/boot/{expected.txt,ktest.sh}` | TAP thật trên QEMU |
| `KT-423g`/`423h` (`nvmesrv`) | **không** `build.rs`: đóng `nvmesrv.elf` vào **đĩa** (`vifast-fsutil mkfs` + seed) rồi `exec(path)`/`Tcb.Exec` — đúng khuôn `product-riscv64.sh:582-600` đang seed `/u1a.elf` `[V1:CODE]` | `git diff … -- v2/kernel/` = 0 **kể cả** `build.rs` |

---

## 3. Chồng tệp thật

### 3.1 Tệp từng task sẽ **tạo** (không cái nào trùng)

```
KT-421  v2/user/netsrv/Cargo.toml
        v2/user/netsrv/src/lib.rs
        v2/user/netsrv/src/dev.rs        (adapter: pcidrv→Transport→BarWindow→DmaArena→Net)
        v2/user/netsrv/src/bin/elf-probe.rs
        v2/user/netsrv/tests/net.rs
KT-422  v2/user/blksrv/{Cargo.toml, src/lib.rs, src/dev.rs, src/bin/elf-probe.rs, tests/blk.rs}
KT-423  v2/user/gpusrv/{Cargo.toml, src/lib.rs, src/dev.rs, src/bin/elf-probe.rs, tests/gpu.rs}
```

**Cặp 0 %**: `(421,422)`, `(421,423)`, `(422,423)` — **0 tệp chung**. 3 slot chạy được đồng thời.

### 3.2 Chỗ **buộc chung** (không né được)

| Tệp | Chủ | Vì sao |
|---|---|---|
| `v2/user/Cargo.toml` (members + `[workspace.dependencies]`) | **Lead** (D2-271 Q4) | thêm 3 member; nếu mỗi task tự thêm ⇒ 3-way conflict |
| `v2/user/Cargo.lock` | **Lead** | mọi `cargo test/build` ghi lại; 3 task song song ⇒ conflict **chắc chắn** |
| `v2/bin/lib/steps_check.sh` | **Lead** lúc merge (tiền lệ `KT-420e`: "Lead nối `cargo test -p vifast-pcidrv`") | nối `cargo test -p vifast-{netsrv,blksrv,gpusrv}` |
| `v2/test/baseline/b1.1-ratchet.toml` | **Lead** | **không** task nào chạm (3 task này 0 ảnh hưởng ratchet) |
| `v2/user/runtime/dma.rs` + `v2/user/rt/lib.rs` | **task hạ tầng** (§1.6) | 3 task đều cần `read_u16_at` + mint; nếu mỗi task tự sửa ⇒ conflict |
| `v2/user/virtio-u/**` | **task hạ tầng** | adapter dùng chung |
| `v2/test/boot/*` | **CẤM** với 421/422/423 (R2); chỉ 421c/422c/423f/423g | |
| `v2/user/programs/*` | **CẤM** với 421/422/423 — trừ khi `KT-421c` xoá `EP_NET*` bản sao (R4) | |
| `spec/` | **CẤM** toàn bộ W9 | |

### 3.3 Xác nhận B1.1 **không** bị ảnh hưởng (đọc mã, không suy đoán)
- `scan_driver_files` chỉ `os.walk(v2/kernel)` (`check-api-boundary.py:1148-1151`) ⇒ tệp mới trong
  `v2/user/**` **không** khớp `virtio_*`/`*_svc` ⇒ **0 ĐỎ**.
- `scan_dep_edges` chỉ đọc `v2/kernel/*/Cargo.toml` (`:1113`) ⇒ dep `vifast-virtio` của crate U-mode
  **không** sinh cạnh.
- Hệ quả: `driver_files` chỉ đổi ở `KT-421c`(−8)/`422c`(−5)/`423f`(−8), đúng số học `D2-271` mục 2.

---

## 4. Host test (QEMU chỉ 1 làn, `ktest.sh` cấm chạm)

### 4.1 Vì sao host test **khả thi thật** (không phải hình thức)
`netdev`/`blkdev`/`gpudev` **generic trên trait** `MmioBus` + `DmaPool` + `Clock`
(`netdev.rs:326`, `blkdev.rs:362`, `gpudev.rs:312`). Trên host, cài 3 trait bằng **mảng byte**:

| Trait | Impl host | Dùng |
|---|---|---|
| `MmioBus` | `FakeBus { regs: Vec<u8>, model: DeviceModel }` | mô hình common config (status/feature/queue_select/size/desc/driver/device/notify/enable) |
| `DmaPool` | `FakeDma { mem: Vec<u8>, base_pa: 0x8000_0000 }` + chính `dma::DmaArena` | RAM giả |
| `Clock` | `Tick` tất định (tăng 1 mỗi vòng) | hết spin ngay |

`DeviceModel` **viết 1 lần** trong `vifast-virtio-u/src/fake.rs` (~330 LOC) và **3 driver dùng lại**:
- khi driver ghi `notify` → model đọc `avail`, ghi `used` (id/len), tăng `used->idx`;
- hook theo thiết bị: `net` bơm 1 khung Ethernet vào RX buffer; `blk` trả sector từ `Vec<u8>` 4 MiB;
  `gpu` trả `ctrl_hdr` + `display_info`/`resp_ok_nodata`.

**Đây là điểm mạnh lớn**: 3 task kiểm được **toàn bộ logic giao thức + ring + feature + ca âm** trên
host, **0 cap, 0 VM, 0 QEMU**, đúng `D2-05` (đỏ trước).

### 4.2 Hai tầng test (đề xuất)

| Tầng | Nội dung | Lệnh | Ai chạy |
|---|---|---|---|
| **L1 — driver logic** | `Net::init`/`send_frame`/`recv_frame` trên `FakeBus`+`FakeDma`; ca âm: `version1` thiếu, `queue_size` sai, timeout, `used->id` lệch, DMA bounds | `cargo test -p vifast-netsrv` | task, T0 |
| **L2 — adapter** | `BarWindow`+`DmaArena` thật trên bộ đệm host, chạy **cùng** `FakeBus` mô hình ⇒ kiểm luôn `read_u16_at`/`mint`/`faults` | `cargo test -p vifast-virtio-u` | task hạ tầng, T0 |
| **ELF** | `objdump-no-privileged.sh <elf>` **0 lệnh đặc quyền** (`D2-101`) | `bash v2/user/rt/tests/objdump-no-privileged.sh target/…/elf-probe` | task, T0 |
| **QEMU** | TAP thật | `ktest.sh` (chỉ 421c/422c/423f) | Lead |

> **Bắt buộc có `src/bin/elf-probe.rs`** (~30 LOC): QUEUE đòi "`objdump-no-privileged.sh` 0 lệnh đặc
> quyền" nhưng crate **lib** không sinh ELF ⇒ không có artefact để quét. `elf-probe` =
> `vifast_rt::entry(|| {})` **không** `--cfg rt_alloc` (tránh `#[global_allocator]`), chỉ để có ELF.

### 4.3 Tên suite + marker

```
suite  vifast-virtio-u   marker host: test result: ok. N passed
suite  vifast-netsrv     marker host: test result: ok. N passed
suite  vifast-blksrv     marker host: test result: ok. N passed
suite  vifast-gpusrv     marker host: test result: ok. N passed
QEMU (cutover)           # netsrv: mac=.. link=1 dhcp=ok ping=.. tx=.. rx=.. mmio_faults=0
                         # blk: cap=.. rd=1 wr=1 flush=1 mmio_faults=0
                         # gpu: 2d=1 scanout=.. fb_pages=300 mmio_faults=0
```
`mmio_faults=0` là **marker mới** do `BarWindow` sinh — nó là bằng chứng "không truy cập ngoài BAR"
mà 3 driver hiện chưa có.

### 4.4 Ca âm tối thiểu (mỗi task ≥ 6)

| net | blk | gpu |
|---|---|---|
| không có thiết bị (`NoDevice`) | như net | như net |
| `device_features` thiếu `VERSION_1` | như net | như net |
| `queue_size` thiết bị < yêu cầu | như net | như net |
| `used->id` ≠ head đã publish | `status != 0` (IO error) | `resp` = `ERR_UNSPEC` |
| timeout (`Clock` hết hạn) | sector ngoài `capacity` | `resource_id` rác (`probe_bogus_scanout`) |
| `MmioRegion` từ chối offset ngoài BAR (`faults>0`) | DMA `alloc` fail (`Bounds`) | `attach_backing` > 19 mảnh |

---

## 5. Thứ tự, LOC, thời gian, cắt

### 5.1 Thứ tự (đường găng W9)

```
[Lead prep 0,5 h]  v2/user/Cargo.toml: +3 member rỗng + vifast-virtio/vifast-rt/vifast-urt path-dep
                   → cargo check (sinh Cargo.lock) → merge trước khi mở slot
        │
[KT-420g 2 h]      v2/user/virtio-u/ + runtime/dma.rs mint & volatile  ← 1 slot
        │
        ├── KT-421 (2,2 h) ─┐
        ├── KT-422 (2,1 h) ─┼─ 3 slot song song, 0 % chồng
        └── KT-423 (2,4 h) ─┘
                │
        (tuần tự) 421c → 422c → 423f → 423g → 423h
```

Nếu **không** mở được `KT-420g`: phương án B = `KT-421` làm adapter **trước** (nó là task "net", gần
`vifast-virtio` nhất), 422/423 chờ ⇒ mất 2 h song song, đường găng W9 +2 h. Phương án C = mỗi crate
tự viết adapter (~180 LOC × 3, 0 chồng tệp, +0,6 h/task, vi phạm "một chỗ quyết định" D2-110A) —
**không khuyến nghị**.

### 5.2 LOC `[ƯL]`

| Task | Tệp | LOC |
|---|---|---|
| `KT-420g` | `lib.rs` 90 + `bus.rs` 150 + `pool.rs` 190 + `open.rs` 90 + `fake.rs` 330 + `runtime/dma.rs` +30 + `rt/lib.rs` +6 | **~890** |
| `KT-421` | `Cargo.toml` 25 + `lib.rs` 250 + `dev.rs` 180 + `elf-probe` 30 + `tests` 300 | **~785** |
| `KT-422` | 25 + 200 + 150 + 30 + 300 | **~705** |
| `KT-423` | 25 + 280 + 190 + 30 + 290 | **~815** |

Thời gian: 421 ≈ **2,2 h**, 422 ≈ **2,0 h**, 423 ≈ **2,4 h**, 420g ≈ **2,2 h** — đều ≤ 2,5 h.

### 5.3 Cắt khi vượt (theo thứ tự, không nới tiêu chí)

1. **Bỏ `src/dev.rs` riêng** — gộp vào `lib.rs` (−1 tệp, −0 h).
2. **`KT-423`**: **không** viết lại `gpudev`; nếu vượt, **bỏ phần FB pixel** khỏi task (dồn `423f`) —
   giữ `control queue + get_display_info + create_2d + set_scanout` + test hình học `flush_rect`
   thuần. PPM 23/23 **không** kiểm được trên host (xem §5.4) nên nó **không** thuộc DoD của `KT-423`.
3. **`KT-421`**: bỏ `recv_frame_wait` (chỉ `recv_frame` non-blocking) — DHCP/ARP vẫn đủ.
4. **`KT-422`**: bỏ `read_sector_force` (đường chẩn đoán của kernel, W9 không cần).
5. **`fake.rs`**: cắt còn 1 mô hình generic + 3 hook 20 dòng (−150 LOC) nếu 420g vượt.

### 5.4 Rủi ro lớn nhất (xếp hạng)

| # | Rủi ro | Ảnh hưởng | Giảm |
|---|---|---|---|
| **R1** | **`ram_untyped` không đủ liên tục** cho FB 1.200 KiB (`gpudev::FB_BYTES`, `attach_backing` đòi mỗi mảnh ≤ 64 KiB **liên tục PA**) | `KT-423` fail ở 423f, không phải ở host test | cần `Retype(Frame, 21)` = 2 MiB (`single.rs:56` + `vifast-pte/src/lib.rs:68`: chỉ `{12,21,30}`) + `ram_untyped` ≥ 2 MiB. **Hỏi Agent 0 (Q5)** |
| **R2** | **`DmaRegion` chưa mint được** ⇒ cả 3 task bị chặn ngay dòng đầu | W9 dừng | `KT-420e` phải sửa `runtime/dma.rs`; nếu không, `KT-420g` làm |
| **R3** | **IOMMU vắng** ⇒ `IOSpace.Attach` = `NotSupported 18`; queued text yêu cầu `IOSpace` | 3 task cùng sai mô hình | hợp đồng "IOVA = PA, `Attach` optional" + ca âm khẳng định `18` |
| **R4** | **`Cargo.lock` 3 chiều** | conflict merge, mất 0,5–1 h | prep commit của Lead (§5.1) |
| **R5** | `poke_u64`/`atomic_*` trong shim là hàm **an toàn** ⇒ driver `forbid(unsafe)` vẫn chạm VA bất kỳ, phá mô hình `KT-420d` | bằng chứng "an toàn" mất giá trị | checker `check-user-raw-bypass.py` (Q5) |
| **R6** | `riscv64imac-unknown-none-elf` **không** nằm trong `targets` của `v2/rust-toolchain.toml` (chỉ `riscv64gc`, `aarch64`, `x86_64`) | `cargo check` đỏ vì thiếu target, không phải vì mã | đổi sang `riscv64gc-unknown-none-elf` (Q5) |

---

## 6. 5 câu hỏi Agent 0 (kèm phương án)

### Q1 — Ai đăng ký 3 member `v2/user/Cargo.toml`, và `Cargo.lock` xử lý sao?
**Đề nghị: Lead "prep commit" trước Đợt A** (khuôn `kernel_service_files = []` của `KT-422c`):
tạo `v2/user/{netsrv,blksrv,gpusrv}/` với `Cargo.toml` + `src/lib.rs` rỗng, thêm `members`, thêm
`[workspace.dependencies] vifast-virtio = { path = "../../lib/vifast-virtio" }`, chạy `cargo check`
sinh `Cargo.lock`, merge. Sau đó 3 task chỉ ghi `src/**` + `tests/**` (0 chạm 3 tệp Lead) và
`Cargo.lock` **không đổi** (dep đã có).
*Phương án B*: mỗi task tự khai `[package]` của mình + Lead sửa 1 lần lúc merge → 3 nhánh đều có
`Cargo.lock` dirty ⇒ **không khuyến nghị**.
*Cần chốt*: prep commit này có được coi là "hạ tầng sạch" như `KT-422c` prep không (nó chạm 3 tệp
Lead, nên phải là Lead/Agent 0 làm, không phải sub-agent).

### Q2 — `vifast-virtio` có được là dep của crate U-mode? (license / no_std / ratchet)
**Trả lời bằng mã: ĐÃ được, không cần hỏi lại.** `v2/user/programs/Cargo.toml:22` đã path-depend
`../../lib/vifast-virtio`; `v2/user/Cargo.lock` đã ghim `vifast-virtio 0.1.0`; crate
`#![no_std] #![forbid(unsafe_code)]`, 0 dep, `license.workspace = true` = `MIT OR Apache-2.0` (đúng
`D2-21`/QD §9.3); `step_user_workspace` lint nó cho 3 target bare-metal ⇒ **biên dịch U-mode đã được
chứng minh hằng ngày**. Ratchet B1.1 **không** quét `v2/user/**` (§3.3).
*Câu cần chốt thay vào đó*: có cho phép **thêm** `vifast-virtio-u` (crate mới) + 3 crate mới vào
`v2/user/` **trong W9** không, và có cần ghi `D2-275` (mở member) hay chỉ coi là "Lead đăng ký lúc
merge" theo `D2-271` Q4?

### Q3 — `net` cần `namesrv`/`net.vidl` sinh từ đâu?
**`net.vidl` KHÔNG tồn tại.** Bộ 6 `.vidl` chuẩn là `spec/protocols/{ns,proc,fs,blk,socket,term}.vidl`
+ `meminfo`/`fsstat` (`v2/lib/vifast-idl/src/` có `generated_{ns,proc,fs,blk,socket,term,meminfo,fsstat}.rs`)
`[V1:CODE]`. Giao diện mạng là **`socket.vidl`** (6 method `OPEN/CONNECT/SEND/RECV/POLL/CLOSE`), stub
`vifast_idl::socket` đã sinh + đã có test (`lib.rs:331-341`). `namesrv` = `vifast-namesrv` (package đã
tồn tại, `no_std`, 0 unsafe, `vifast_idl::ns`) và **đã** là member workspace.
*Cần chốt*: (a) `KT-421b` phục vụ `socket.vidl` (không mở `.vidl` mới) — đúng?; (b) đăng ký tên
dịch vụ qua `vifast_idl::ns` ở **User Space** (`KT-421b`) hay chờ kernel `NS_EP` (`KT-420b` đã có
`ns_ep = 28` trong `boot_abi = 2`)? (c) `KT-423` (gpu) có phải đăng ký `namesrv` không, hay chỉ
`term.vidl`?

### Q4 — Ai sở hữu **adapter dùng chung** + đường mint `DmaRegion`?
**Đề nghị: tách `KT-420g` (2 h, `READY` ngay sau `KT-420e`, 0 `spec/`, 0 `v2/kernel/`, 0
`v2/test/boot/`)** giao `v2/user/virtio-u/**` + `v2/user/runtime/dma.rs` (mint + 3 hàm volatile) +
`v2/user/rt/lib.rs` (tái xuất) + 6 ca host L2. Lý do: *cả 3 task đều cần*, mà `runtime/dma.rs` là
tệp **duy nhất** được `unsafe` (`D2-17`) ⇒ không thể để 3 nhánh cùng sửa.
*Phương án B*: gộp vào `KT-420e` (+1 h ⇒ 3,5 h, **vượt** ngân sách 2,5 h) — chỉ nếu Agent 0 chấp
nhận nới `KT-420e` hoặc cắt bớt `pcidrv` 6 ca host.
*Phương án C*: `KT-421` làm trước, 422/423 chờ (+2 h đường găng). **Không khuyến nghị.**
*Cần chốt*: tên/nội dung `KT-420g` có hợp regex `^KT-[0-9]+[a-z]?$` (`g` hợp lệ) và có phải
`APPROVED` riêng không.

### Q5 — 3 điểm hợp đồng phần cứng (chốt bằng số, không bằng lời)
1. **`ram_untyped` (khe 6) cấp cỡ bao nhiêu?** Đề nghị: **4 KiB** cho `netsrv`/`blksrv`,
   **2 MiB** cho `gpusrv` (FB 1.200 KiB liên tục, `Retype(Frame,21)` — `single.rs:56` chỉ nhận
   `PAGE_SIZE_BITS = {12,21,30}`) — hoặc 1 profile chung **2 MiB** cho cả 3 (đơn giản, tốn 2 MiB ×
   3 tiến trình). Cần Agent 0 chốt vì nó nằm trong `KT-420e` (`add_vm_untyped`).
2. **IOMMU vắng trên ảnh sản phẩm `rv`** (`user/mem.rs:56` chỉ bật `#[cfg(feature="iommu")]` cho
   `ktest-iommu`) ⇒ `IOSpace.Attach`/`Frame.MapIo` = `NotSupported 18`. Đề nghị: **amends** text
   `KT-421`/`KT-422` (bỏ "`IOSpace` bắt buộc" → "`IOSpace` tuỳ chọn; `iova = PA` từ
   `Frame.GetAddress`; ca âm khẳng định `18`"), và `KT-423g` (nvme) vẫn giữ `GetMsi`/`IOSpace` **nếu**
   ảnh `-device nvme` có IOMMU — cần xác nhận ảnh đó có `iommu_platform=on` không.
3. **Sửa 2 ghim kỹ thuật trong QUEUE/R2**: (a) target phải là **`riscv64gc-unknown-none-elf`** (target
   `riscv64imac` không có trong `v2/rust-toolchain.toml [toolchain].targets` ⇒ `cargo check` đỏ vì
   thiếu target, không phải vì mã); (b) thêm 1 luật máy: `check-user-raw-bypass.py` ĐỎ nếu
   `v2/user/{netsrv,blksrv,gpusrv,nvmesrv,pcidrv,virtio-u}/**` gọi
   `peek_u64|poke_u64|atomic_load_*|atomic_store_*` (chúng là hàm **an toàn** trong
   `v2/user/runtime/lib.rs:908-963` ⇒ phá mô hình `KT-420d` mà `forbid(unsafe_code)` không bắt được).

---

## 7. Đính chính so với văn bản QUEUE (bằng chứng)

| Nội dung QUEUE | Thực tế mã | Đề nghị |
|---|---|---|
| `KT-421/422/423`: "`cargo check --target riscv64imac-unknown-none-elf`" | `v2/rust-toolchain.toml` chỉ cài `x86_64-unknown-none`, `aarch64-unknown-none`, `riscv64gc-unknown-none-elf` | đổi sang `riscv64gc` |
| `KT-421/422`: "trên `pcidrv` + `vifast-rt::{…}` + **`IOSpace`** + **`IrqHandler`**" | ảnh `rv` không có IOMMU; driver kernel hiện **poll** (`virtio_net.rs:155`, `Clock`+`deadline`), 0 IRQ | `IOSpace`/`IrqHandler` = tuỳ chọn; mặc định poll + PA |
| `KT-423`: "giữ đủ **23/23 ảnh chuẩn PPM golden host tests**" | **không có** tệp `.ppm` nào trong repo; `gpu.sh` chụp `screendump` **sống** rồi `gpu_ppm.py` so màu tại toạ độ | PPM chỉ kiểm được trên QEMU ⇒ thuộc `KT-423f`; `KT-423` giữ "hình học `flush_rect` + mã hoá 6 lệnh 2D" trên host |
| (ngầm) `vifast-virtio` phải "port" sang U-mode | đã là dep của `vifast-programs` từ KT-404 | **0 port**, chỉ adapter |
| `KT-420e` liệt kê tệp: `spec/abi.toml` + `vifast-core` + `plat-riscv64` + `pci_probe.rs` + `pcidrv/` | **thiếu** `v2/user/runtime/dma.rs` (mint `DmaRegion`) | bổ sung vào `KT-420e` hoặc `KT-420g` |
| "`net.vidl`" (giả định của RECON) | là `spec/protocols/socket.vidl` | dùng `socket.vidl` |

---

## 8. Phụ lục — bằng chứng đọc mã (đường dẫn + dòng)

```
v2/lib/vifast-virtio/src/lib.rs:25-26            #![no_std] #![forbid(unsafe_code)]
v2/lib/vifast-virtio/src/queue.rs:129-232        SplitQueue thuần trên &mut [u8], 0 PA/0 unsafe
v2/lib/vifast-virtio/src/queue.rs:84-127         VqLayout::new suy offset từ queue_size
v2/lib/vifast-virtio/src/pci.rs:80-98            trait PciCfg (read8/16/32, write32, write16 default)
v2/lib/vifast-virtio/src/pcibus.rs:157-172       trait PciBus { cfg(); evidence() }
v2/lib/vifast-virtio/src/pcibus.rs:357-568       discover() / probe_assigned()
v2/lib/vifast-virtio/src/mmio.rs:24-57           trait MmioBus (read/write/fence/notify)
v2/lib/vifast-virtio/src/dma.rs:48-84,91-148     trait DmaPool + DmaArena (tái dùng nguyên)
v2/lib/vifast-virtio/src/blkdev.rs:86-136        Transport::from_report(PciReport)
v2/lib/vifast-virtio/src/blkdev.rs:236-247       trait Clock { now, deadline, spin_limit }
v2/lib/vifast-virtio/src/netdev.rs:326-703       Net::init/send_frame/recv_frame (2 queue, size 16)
v2/lib/vifast-virtio/src/blkdev.rs:362-617       Blk::init/read/write/flush (1 queue, size 8)
v2/lib/vifast-virtio/src/gpudev.rs:81-94         FB 640x480x4, FB_PAGES, ATTACH_CHUNK 64 KiB, 19 mảnh
v2/lib/vifast-virtio/src/gpudev.rs:672-697       attach_backing dùng fb_pa + offset 64 KiB
v2/lib/vifast-virtio/src/gpu.rs:37-70            0x1050/0x1010, Q_CONTROL=0, Q_CURSOR=1, size 16
v2/lib/vifast-virtio/src/pci.rs:14-16,172-196    0x1001/0x1042 (blk), VirtioKind::matches
v2/lib/vifast-virtio/src/net.rs:25-38,52-57      0x1000/0x1041, Q_RX=0/Q_TX=1, QUEUE_SIZE=16
v2/user/programs/Cargo.toml:22                   vifast-virtio LÀ dep của crate U-mode  ← Q2
v2/user/Cargo.lock                               đã ghim vifast-virtio 0.1.0
v2/user/Cargo.toml:23                            members = [runtime, rt, programs, namesrv]
v2/bin/lib/steps_check.sh:44-95                  step_user_workspace: clippy 3 target + rustc --test
v2/user/rust-toolchain? → v2/rust-toolchain.toml targets = [x86_64-none, aarch64-none, riscv64gc]
v2/user/runtime/dma.rs:86-95                     DmaRegion::from_mapped CHỈ #[cfg(test)]  ← R2
v2/user/runtime/dma.rs:188-224                   DmaBuf::{as_slice,as_mut_slice,sync_*}
v2/user/runtime/mmio.rs:88-139                   MmioRegion::new/checked_va (biên + căn lề)
v2/user/runtime/lib.rs:908-963                   peek_u64/poke_u64/atomic_* LÀ hàm an toàn  ← R5
v2/user/runtime/lib.rs:417-420                   SYS_CLOCK_READ = 11 (đồng hồ cho Clock)
v2/user/rt/exec.rs:35-57                         exec_at(tcb, elf_frame, vspace, entry_arg)
v2/user/programs/irq_mmio.rs:78-109              khuôn Device Untyped → Retype → Map(device)
v2/kernel/vifast-plat-riscv64/src/user/mem.rs:56 iommu() CHỈ #[cfg(feature="iommu")]  ← R3
v2/kernel/vifast-plat-riscv64/src/virtio_net.rs:155,174,256  poll used->idx + Clock Tick
v2/kernel/vifast-core/src/vm/single.rs:56-57     frame_level chỉ nhận 3 cỡ của PAGE_SIZE_BITS  ← R1
v2/lib/vifast-pte/src/lib.rs:68                  PAGE_SIZE_BITS = [12, 21, 30] (4 KiB/2 MiB/1 GiB)
v2/test/boot/expected.txt (tail)                 ktest-irq 2 2 / ktest-iommu 4 4 (KT-419e/419d đã có)
v2/test/boot/product-riscv64.sh:582-600          vifast-fsutil mkfs + seed ELF vào đĩa (khuôn 423g)
v2/test/boot/gpu.sh:29,384-385                   screendump SỐNG + gpu_ppm.py ⇒ không có golden .ppm
v2/tools/check-api-boundary.py:1113,1148-1151    ratchet chỉ quét v2/kernel  ← §3.3
v2/test/baseline/b1.1-ratchet.toml               3 dep_edges + 23 driver_files
v2/lib/vifast-idl/src/lib.rs:38-41,80-82         socket/blk stub đã sinh
v2/lib/vifast-idl/src/generated_{ns,fs,blk,socket,term}.rs
spec/protocols/{blk,fs,ns,socket,term}.vidl      6 giao diện chuẩn (KHÔNG có net.vidl)
spec/abi.toml:564-573                            boot_abi = 2, 3 ô (10/20/28) — KT-420e nâng lên 3/8 ô
```

---

**Kết thúc RECON.** 0 tệp repo bị sửa; 0 build; 0 QEMU.
