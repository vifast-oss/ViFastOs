# Q-11 — hotplug PCIe nấc A (phát hiện + lập trình cửa sổ cầu, **không** gắn driver)

**Task**: `Q-11A` / `KT-732` — nhánh `task/q11-hotplug`, base `5e5a92ae`. Thay đổi **stage, không
commit**. Phạm vi được phép: `kernel/vifast-plat-riscv64/*`, `kernel/vifast-kbin-riscv64/*`,
`test/boot/**`; `kernel/vifast-plat-common/src/pci_wire.rs` nằm trong kế hoạch recon §6 (hợp đồng
`pci_wire`, không phải `kernel/vifast-core`). **0** thay đổi `spec/`, `kernel/vifast-core`, `lib/`;
**0** nới ngưỡng.

## 1. Hiện trạng đo được (QEMU 11.1.3, `virt,aia=none,aclint=on`, OpenSBI fw_dynamic)

### 1.1 Slot của `pcie-root-port` cold-plug

- `pcie.0` bus 0, dev 1 (root port `1b36:000c`), PCIe cap tại `0x40`: `PCIE_FLAGS = 0x0142`
  (Slot Implemented, port type 4 = root port), `PCIE_SLOT_CAP = 0x0020_0c11` (HPC|HPS|PSN=1),
  `PCIE_SLOT_CTL = 0x0010` (HPIE=0, PDCE=0 ban đầu), `PCIE_SLOT_STA = 0x0040` (PDS=1 ở ca cắm
  lạnh).
- Ghi `HPIE|PDCE` (0x0018) vào `SLOT_CTL` đọc lại đúng; w1c `PDC|ABP|DLLSC` = 0x000e sạch.
- **Không** có MSI cho slot (aia=none, PLIC không nối INTx của root port) ⇒ **chỉ** poll PDS có
  trần: 10 000 ms, 1 ms/lần, `timer::timebase_hz()` (không spin vô hạn, không PANIC).

### 1.2 `device_add` bằng HMP sau mốc của khách

- Monitor `-monitor unix:<sock>,server=on,wait=off`; gửi `device_add virtio-blk-pci,drive=hd0,bus=rp1`
  sau khi log khách có `# hotplug: wait slot=1 pds=0 …` (khách đang poll).
- QEMU đặt `SLTSTA.PDS=1`, `LNKSTA.DLLLA=1`, `PDC|ABP` ⇒ khách đọc được **PDS=1, DLLLA=1** ngay
  sau `device_add` (đo trên cả `virtio-blk-pci` mặc định lẫn `disable-legacy=off`).

### 1.3 Bus sau cầu sau khi lập trình

- Ghi `PRIMARY=0`, `SECONDARY=1`, `SUBORDINATE=1`, memory 32-bit `0x4000_0000..0x401f_ffff`,
  prefetchable `0x4_0000_0000..0x4_001f_ffff`, `command |= MEMORY|BUS_MASTER`; đọc lại khớp.
- `discover(bus 0..=1)` với policy leaf 0 tìm thiết bị ở **bus 1 dev 0**, BAR 64-bit 16 KiB
  (`kind=mem64`), cấp tại leaf 0 của cửa sổ pref64 ⇒ `bar_pa = readback = 0x4_0000_0000`.

### 1.4 `magic 0x74726976` **không tồn tại** ở virtio-PCI (đo + spec)

- `0x74726976` là `MagicValue` của transport **virtio-MMIO** (spec virtio 1.2 §4.2.2.1: “The device
  MUST return 0x74726976 in MagicValue”), **không** phải thanh ghi của virtio-PCI:
  - common config hiện đại bắt đầu bằng `device_feature_select` (QEMU `VIRTIO_PCI_COMMON_DFSELECT`
    = 0 — `include/standard-headers/linux/virtio_pci.h`; `virtio_pci_common_read` **không** có case
    magic). Đo: đọc `BAR+0x0` = `0x0`.
  - BAR I/O legacy bắt đầu bằng `VIRTIO_PCI_HOST_FEATURES` = 0 (`virtio_ioport_read`), không magic.
- Vì vậy nấc A **không in magic giả**: dòng evidence ghi `magic=absent` và chứng minh “cầu + BAR +
  MMU” bằng **hai hằng số đã biết** đọc qua BAR memory sau cầu:
  - `cap = 0x800` = `capacity` (sector 512 B) của đĩa rig 1 MiB (8 byte LE ở `BAR + device.offset`);
  - `numq = 1` = `num_queues` của `virtio-blk` (16 bit ở `BAR + common.offset + 0x12`).
  Cả hai đọc **sau** khi `walk_sw` xác nhận leaf identity Device RW và cửa sổ cầu đọc lại chứa BAR.

### 1.5 **Hạn chế đo được**: QEMU không lộ config space của thiết bị vừa `device_add` qua ECAM

- Ca **cắm lạnh** (cùng thiết bị, cùng bus, cùng mã khách): đọc config bus 1 dev 0 = `0x1af4`, đi
  hết chuỗi ⇒ `ok=1`.
- Ca **cắm nóng** (`device_add` lúc chạy): QEMU **tự nó** thấy thiết bị (`info pci`:
  `Bus 1, device 0: SCSI controller 1af4:1042`; `info qtree`: `bus: rp1` → `dev: virtio-blk-pci`,
  `addr = 00.0`), nhưng khách đọc **mọi** devfn của bus 1 qua ECAM ra `0xffff` (đã quét dev 0..31),
  dù `SECONDARY=1`, `SUBORDINATE=1`, `BRIDGE_CONTROL=0x0000` và bus 0 dev 1 vẫn đọc/ghi bình thường.
  Nguyên nhân khả dĩ: `pci_find_bus_nr()` (hw/pci/pci.c, y hệt ở `v11.1.3`) không trả bus con cho
  thiết bị `hotplugged`; **không** phải do thứ tự lập trình (đã thử lập trình cầu **trước**
  `device_add` lẫn **sau**), không do bus name (`bus=rp1` = bus con của root port).
- Hệ quả: ca `hot` dừng đúng **fail-closed có tên** `reason=discover` (không PANIC, không treo —
  khách vẫn đi tới `# product halt`). Đây là **hạn chế của QEMU**, ghi ở §4 nợ; nấc A vẫn chứng
  minh **phát hiện PDS/DLLLA + lập trình cầu** (ca `hot`) và **toàn chuỗi BAR** trên cùng một mã
  (ca `cold`).

## 2. Thay đổi

| Tệp | Nội dung |
|---|---|
| `kernel/vifast-plat-common/src/pci_wire.rs` | +508 dòng: hằng số PCIe cap/slot/cầu (id 0x10, offsets, bit HPC/HPS/HPIE/PDCE/PDS/DLLLA, command MEMORY/BUS_MASTER), `PcieSlot` + `find_cap`/`read_pcie_slot`/`read_slot_status`/`enable_slot_hotplug`/`ack_slot_events`, `MmioWindow` (`OFF`, `checked_end`, `contains`, `encodable_32/64`, `from_limits`), mã hoá/giải mã word mem/pref, `BusRange`, `BridgePlan`/`BridgeState`/`BridgeError`, `read_bridge_state`/`program_bridge`/`header_is_bridge`; **vá** `conflict_with_other_bars` bỏ qua function header kiểu 1 (probe BAR làm hỏng thanh bus/cửa sổ của cầu) |
| `kernel/vifast-plat-common/tests/pci_wire.rs` | +181 dòng: fixture root port (cap 0x40, slot cap/ctl/sta), test `doc_slot_pcie_cua_root_port`, `ma_hoa_va_doc_lai_cua_so_cau`, `ke_hoach_cua_so_vo_nghia_bi_tu_choi`; **vá** `FakeCfg::write32` (mask semantics chỉ cho dải BAR 0x10..0x28) |
| `kernel/vifast-plat-riscv64/src/pci.rs` | `HOTPLUG_SCAN_BUSES=2`, `assigned_bar(kind)`, `discover_behind_bridge(kind)` (policy leaf 0 dùng `ScanRange` + `discover` + `record_assigned_bar`, không in log riêng) |
| `kernel/vifast-plat-riscv64/src/pci_hotplug.rs` | **mới** (~590 dòng): nấc A đầy đủ — tìm root port, đọc slot cap, bật `HPIE|PDCE`, w1c, marker `# hotplug: wait`, poll PDS có trần 10 s, kiểm leaf 0 + BAR đang bận + `bus_in_use`, lập trình cầu, `discover` bus >0, đọc lại cầu, gate `window_containing`, đọc 2 hằng số qua BAR (có `walk_sw` + căn), evidence một dòng, `fail_closed` có tên (`no-rootport`, `no-slot`, `not-hotplug`, `slotctl`, `no-device`, `no-window`, `window-busy`, `bridge`, `discover`, `bus`, `window`, `mmio-unmapped`, `caps`, `known`) |
| `kernel/vifast-plat-riscv64/src/lib.rs` | `pub mod pci_hotplug` (cfg `fs`/`net`/`iommu`) |
| `kernel/vifast-kbin-riscv64/src/proc_rt.rs` | gọi `pci_hotplug::probe(platform)` sau `rig.root` (cfg `product-fs`/`product-net`/`iommu`) |
| `test/boot/hotplug.sh` | **mới** (~380 dòng): 4 ca rig (cold/hot/nodev/wrongbus) + ca mutant trên **bản sao** cây nguồn + `--red-selftest` fixture; TAP `ok N -`; G1 `measure-lock.sh` (exit 3) |
| `test/boot/lib/hmp-send.py` | **mới**: gửi một lệnh HMP tới monitor, chờ dấu nhắc `(qemu)`, in phản hồi |

Không đổi `mmu` (ECAM đã map 2 MiB = bus 0..1 từ trước), không đổi `resources`, không thêm feature
`mut-*`, không đổi threshold.

## 3. Phép kiểm đã chạy

- **T0 host**: `cargo test -p vifast-plat-common --test pci_wire` 8/8 xanh;
  `--test resources` 7/7 xanh (bảng `REGIONS` không đổi).
- **Build ảnh**: `cargo build -p vifast-kbin-riscv64 --target riscv64gc-unknown-none-elf --release
  --features product-all`, TD `target-task/q11` — xanh, không warning mới.
- **`cargo fmt --check`** ba crate chạm — sạch.
- **Rig QEMU** trên **cây đã merge Q-12**: `cold` 17/17 xanh (`ok=1`, `cap=0x800`, `numq=1`),
  `hot` xanh phần `slot pds=1 dllla=1` + `bridge sec=1 sub=1` + `fail-closed reason=discover`,
  `nodev` xanh (`ok=0 reason=no-device`). Log: `agent/JOURNAL/q11/{cold,hot,nodev}.log`.
  `wrongbus`/`mutant` **chưa chạy lại sau merge** (đường chạy có sẵn trong runner; `mutant` cần
  dựng bản sao + target riêng) — nợ ghi ở §4.6.
- **`--red-selftest`**: 8/8 phép kiểm xanh trên fixture (fixture tốt phải xanh, 5 fixture hỏng phải
  ĐỎ **đúng lý do**: pds=0, ok=0, PANIC, capacity lệch, dllla=0).

## 4. Nợ / việc nấc B

1. **`R-HOTPLUG-ECAM`** (QEMU): thiết bị `device_add` không lộ config qua ECAM (mục 1.5). Nấc B phải
   hoặc (a) tìm đúng điều kiện QEMU (có thể là `bus-reserve`/`pcie-root-port` + ACPI hotplug event
   thay vì `device_add` trực tiếp), hoặc (b) ghi `T-INFRA` + dùng đường cold-plug cho phần BAR, hoặc
   (c) kiểm lại trên QEMU ≥ 11.2. **Không** hạ tiêu chí: ca `hot` hiện khẳng định **phát hiện** và
   **fail-closed có tên**, không giả `ok=1`.
2. **Magic**: virtio-PCI **không** có `0x74726976` (spec + QEMU). Nếu Lead muốn đúng chuỗi magic
   như recon thì phải chuyển sang virtio-**MMIO** (không phải hotplug được trên `virt` không có
   `virtio-mmio` cắm nóng) — đề nghị giữ `magic=absent` + hai hằng số đã biết như hiện tại.
3. **Cửa sổ memory 32-bit** (`mem32`) chưa được bài tập: thiết bị rig có BAR 64-bit. Mutant/red case
   cho `mem32` cần thêm một thiết bị BAR 32-bit (ví dụ `virtio-blk-pci` với
   `disable-legacy`/`x-pcie-...` hoặc `e1000`) — chưa làm.
4. **DLLLA**: QEMU đặt `x-pcie-lnksta-dllla` mặc định bật cho thiết bị cắm nóng; nếu tắt, evidence
   sẽ `dllla=0` và **không** được coi là bằng chứng link-up (đã ghi trong mã).
5. **MSI/INTx**: aia=none, INTx của root port không nối PLIC ⇒ chỉ poll PDS (trần 10 s). Nấc B gắn
   driver cần MSI (hoặc INTx qua PLIC) — ngoài phạm vi nấc A.
6. **Nối bước cổng**: runner riêng chưa nằm trong `product-riscv64.sh`/`gate --fast`; cần Lead quyết
   điểm nối (và ngân sách QEMU của cổng).
7. **Ca `wrongbus`/`mutant`** của runner mới chạy trên ảnh **trước** merge; phải chạy lại trên ảnh
   sau merge (`bash test/boot/hotplug.sh` đầy đủ, ~6–8 phút) — chưa làm vì hết ngân sách phiên.

## 5. Trạng thái

- Stage (không commit): 5 tệp sửa + 4 tệp mới (`pci_hotplug.rs`, `hotplug.sh`, `hmp-send.py`,
  journal + report). **Đã merge Q-12 (`213b2282`)** vào nhánh này (fast-forward, 0 xung đột văn
  bản; `proc_rt.rs` 1506 dòng = 1500 của Q-12 + 6 dòng gọi hotplug); ảnh dựng lại từ cây đã merge
  và rig chạy lại trên ảnh đó.
- Chưa chạy T1/T2 (việc của Lead). Đề nghị Lead: `./bin/vifast check` (clippy `-D warnings` trên
  `pci_wire`) rồi `gate --dev`.
