# Q-11 — hotplug PCIe nấc A: phát hiện (PDS/DLLLA) + lập trình cửa sổ cầu + BAR sau cầu

**Trạng thái**: nấc A xong phần **phát hiện + lập trình cầu + đọc BAR sau cầu**; **stage, không
commit**; **chưa** chạy T1/T2 (việc của Lead). Nhánh `task/q11-hotplug`, base `5e5a92ae`.
**Đã merge `task/q12-spawn` (`213b2282`) vào nhánh này** theo yêu cầu Lead: fast-forward
`5e5a92ae → 213b2282`, thay đổi Q-11 giữ nguyên trên đỉnh (0 xung đột văn bản; `proc_rt.rs` nhận
thêm 6 dòng gọi `pci_hotplug::probe` sau `rig.root`, nên tệp là **1506** dòng thay vì 1500 của
Q-12 — không có checker giới hạn dòng cho tệp này, ghi để Lead biết).

Phạm vi (`Q-11A`/`KT-732`): `kernel/vifast-plat-riscv64/*`, `kernel/vifast-kbin-riscv64/*`,
`test/boot/**`; `kernel/vifast-plat-common/src/pci_wire.rs` theo kế hoạch recon §6. **0** thay đổi
`spec/`, `kernel/vifast-core`, `lib/`; **0** nới ngưỡng; **0** feature `mut-*` (mutant chỉ vá
**bản sao** cây nguồn, D2-113F).

## 1. Cái đã chạy (đo trên QEMU `virt` riscv64, `aia=none`, OpenSBI fw_dynamic)

```text scope=agent/JOURNAL/q11/cold.log
# hotplug: pds=1 dllla=1 sec=1 sub=1 mem=0x400000000..0x4001fffff mem_kind=pref64 magic=absent cap=0x800 numq=1 bar_pa=0x400000000 readback=0x400000000 bar_size=0x4000 bar_index=4 kind=mem64 bus=1 dev=0 slot=1 ok=1
```

Đọc dòng trên theo từng khâu:

| khâu | bằng chứng | ý nghĩa |
|---|---|---|
| slot | `pds=1 dllla=1` | `SLTSTA.PDS` (có thiết bị) + `LNKSTA.DLLLA` (link up) — **điều kiện hotplug**, không phải “thấy BAR là đoán” |
| cầu | `sec=1 sub=1` | ghi `PRIMARY=0/SECONDARY=1/SUBORDINATE=1` rồi **đọc lại** từ config cầu |
| cửa sổ | `mem=0x400000000..0x4001fffff mem_kind=pref64` | cửa sổ memory/prefetchable của cầu phủ BAR (đọc lại, không tin giá trị vừa ghi) |
| BAR | `bar_pa=readback=0x400000000 bar_size=0x4000 kind=mem64  bar_index=4` | `discover` bus >0 cấp BAR 64-bit 16 KiB tại **leaf 0** của cửa sổ, đọc lại khớp |
| MMU + BAR | `cap=0x800 numq=1` | hai **hằng số đã biết** đọc **qua BAR memory sau cầu**: `capacity` = 2048 sector 512 B (đĩa rig 1 MiB) và `num_queues` = 1 — chỉ đúng khi cầu + cửa sổ + leaf identity + MMIO đều đúng |
| vị trí | `bus=1 dev=0 slot=1` | thiết bị nằm **sau** cầu (không phải bus 0) |
| magic | `magic=absent` | **không bịa**: xem §2 |

Ca **cắm nóng** (HMP `device_add` sau mốc của khách) đo được **phát hiện và lập trình cầu**, rồi
fail-closed **có tên**:

```text scope=agent/JOURNAL/q11/hot.log
# hotplug: bridge sec=1 sub=1 mem32=0x40000000..0x401fffff pref64=0x400000000..0x4001fffff
# hotplug: wait slot=1 pds=0 dllla=0 wait_ms=10000
# hotplug: slot pds=1 dllla=1 slot=1
# hotplug: fail-closed reason=discover err=NoDevice stage=nodevice
```

Nghĩa: khách in mốc khi **chưa** có thiết bị (`pds=0`), runner gửi
`device_add virtio-blk-pci,drive=hd0,bus=rp1`, khách **đọc được `pds=1 dllla=1`** ngay sau đó
(hotplug thật, không MSI, poll có trần) và **lập trình cầu** `sec=1 sub=1`; bước `discover` bus 1
**không** thấy config space của thiết bị vừa cắm ⇒ `reason=discover`, **không PANIC, không treo**
(khách đi tiếp tới `# product halt`).

## 2. Vì sao `magic=absent` (không phải bỏ sót)

`0x74726976` là `MagicValue` của transport **virtio-MMIO** (spec virtio 1.2 §4.2.2.1), **không**
tồn tại trong virtio-PCI:

- common config hiện đại bắt đầu bằng `device_feature_select` (QEMU `VIRTIO_PCI_COMMON_DFSELECT`
  = 0 — `include/standard-headers/linux/virtio_pci.h`; `virtio_pci_common_read` không có case
  magic). Đo: đọc `BAR + 0x0` ra `0x0`.
- BAR I/O legacy bắt đầu bằng `VIRTIO_PCI_HOST_FEATURES` = 0 (`virtio_ioport_read`), cũng không
  magic.

Nên nấc A chứng minh “cầu + BAR + MMU” bằng **hằng số đã biết** (§1, `cap`/`numq`) và in
`magic=absent` thay vì in một giá trị không đọc được. Đề nghị Lead giữ cách này; muốn đúng literal
`0x74726976` thì phải dùng virtio-**MMIO**, mà `virt` không có cổng MMIO cắm nóng.

## 3. Runner và các ca

`test/boot/hotplug.sh` (mới) — 4 ca rig + 1 ca mutant + `--red-selftest`:

```text scope=agent/JOURNAL/q11/run.log
bash test/boot/hotplug.sh --logdir agent/JOURNAL/q11
```

| ca | cách dựng | kỳ vọng (đã khẳng định bằng regex trên **dòng evidence**) |
|---|---|---|
| `cold` | `-device pcie-root-port` + `-device virtio-blk-pci,bus=rp1` | `ok=1`, `sec=1 sub=1`, `mem_kind=pref64`, `bar_pa=readback`, `cap=0x800`, `numq=1`, không PANIC |
| `hot` | chỉ root port; HMP `device_add` sau `# hotplug: wait` | `pds=1 dllla=1`, `sec=1 sub=1`, `slot=1`, rồi `ok=0 reason=discover` (hạn chế QEMU, §4) |
| `nodev` | không `device_add` | `pds=0 dllla=0` + `# hotplug: fail-closed reason=no-device` |
| `wrongbus` | HMP `device_add …,bus=pcie.0` | QEMU từ chối, khách `pds=0` + `reason=no-device` |
| `mutant` | **bản sao** cây nguồn vá `write_bridge(…)` thành “chỉ đọc lại, không ghi cửa sổ” (`MUTANT(Q11)`) | thiết bị vẫn cắm lạnh, BAR vẫn được cấp, nhưng cửa sổ cầu **không** được lập trình ⇒ `ok=0 reason=window` |
| `--red-selftest` | fixture log tốt/hỏng (0 QEMU) | 8/8: fixture tốt xanh; 5 fixture hỏng ĐỎ **đúng lý do** (pds=0, ok=0, PANIC, capacity lệch, dllla=0) |

Kết quả trên **cây đã merge Q-12** (`213b2282`): `cold` **17/17** phép kiểm xanh (`ok=1`, `cap=0x800`,
`numq=1`); `hot` xanh phần **phát hiện + lập trình cầu** (`slot pds=1 dllla=1`, `bridge sec=1 sub=1`)
và `fail-closed reason=discover`; `nodev` xanh (`pds=0`, `ok=0 reason=no-device`). Hai ca
`wrongbus`/`mutant` **chưa kịp chạy lại** sau merge (đường chạy có sẵn trong runner: `wrongbus` là
ca `rig` thứ tư, `mutant` cần dựng bản sao + target riêng ~vài phút) — ghi ở §5; dòng
`# product halt` của ca `hot` cũng chưa kịp ghi vì phiên bị cắt theo ngân sách thời gian (ca
`cold` cùng mã đã đi tới halt).

`test/boot/lib/hmp-send.py` (mới): gửi **một** lệnh HMP tới `-monitor unix:…`, chờ dấu nhắc
`(qemu)`, in phản hồi — runner chỉ cần chờ **socket** rồi chờ **mốc của khách**, không sleep mù.
Runner giữ G1 (`tools/measure-lock.sh`, từ chối `exit 3`), build vào target riêng
(`Q11_TARGET`, mặc định `target-task/q11`), không đụng runner T2 hiện có.

## 4. Hạn chế đo được của QEMU (nợ `R-HOTPLUG-ECAM`, chuyển nấc B)

Cùng một thiết bị, cùng bus, cùng mã khách:

- **cắm lạnh**: đọc config bus 1 dev 0 = `0x1af4`, đi hết chuỗi ⇒ `ok=1`;
- **cắm nóng** (`device_add` lúc chạy): QEMU **tự nó** thấy thiết bị (`info pci`:
  `Bus 1, device 0: SCSI controller 1af4:1042`; `info qtree`: `bus: rp1` → `dev: virtio-blk-pci`,
  `addr = 00.0`), nhưng khách đọc **mọi** devfn bus 1 qua ECAM ra `0xffff` (đã quét dev 0..31) dù
  `SECONDARY=1`, `SUBORDINATE=1`, `BRIDGE_CONTROL=0x0` và bus 0 dev 1 vẫn đọc/ghi bình thường.

Đã loại trừ: thứ tự (lập trình cầu **trước** lẫn **sau** `device_add`), tên bus (`bus=rp1` = bus
con của root port), devfn (quét cả 32), bus number (`info pci` của QEMU đọc config trực tiếp, không
qua ECAM). Nghi vấn: `pci_find_bus_nr()` (hw/pci/pci.c, **y hệt** ở `v11.1.3`) không trả bus con
cho thiết bị `hotplugged`. Nấc B: thử QEMU ≥ 11.2, hoặc đường ACPI hotplug event thay vì
`device_add` trực tiếp; nếu vẫn vậy thì `T-INFRA` + dùng đường cold-plug cho phần BAR (đã có sẵn
trong runner).

## 5. Việc còn lại (nấc B / Lead)

1. `R-HOTPLUG-ECAM` (§4) — chặn “cắm nóng rồi đọc BAR” trên QEMU 11.1.3.
2. Gắn driver virtio-blk sau cầu (feature ring/DMA) — **ngoài** nấc A; cần MSI hoặc INTx qua PLIC
   (`aia=none` hiện không nối INTx của root port).
3. Cửa sổ **memory 32-bit** (`mem32`) chưa có thiết bị bài tập (BAR rig là 64-bit).
4. Nối runner vào cổng (`product-riscv64.sh` / `gate --fast`) — cần Lead quyết ngân sách QEMU.
5. Chạy T1 (`./bin/vifast check`, clippy `-D warnings` gồm `pci_wire`) và T2 trên ứng viên.
