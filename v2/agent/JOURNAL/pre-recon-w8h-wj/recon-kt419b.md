# RECON KT-419b (W8i) — IOSpace + Frame.{MapIo,UnmapIo} qua virtio-iommu-pci
Read-only. HEAD 057927d7 (main). Ngày đo: 2026-12-01 JST. Không chạy cargo/QEMU (chỉ `strings` trên binary QEMU để kiểm thiết bị).

## 1. HIỆN TRẠNG
- spec/abi.toml:247 `IOSpace = { id=14, stability="reserved", install_at="D3", unsupported=true, method={0=Flush(unsupported),1=Attach(unsupported)} }`
- spec/abi.toml:242 `Frame` 11: method 3 `MapIo`, 4 `UnmapIo` (+2 `GetAddress`) `unsupported=true, install_at="Chu-ky-3"`.
- KHÔNG có `[method_signature."IOSpace.*"]` / `"Frame.MapIo"` / `"Frame.UnmapIo"` (khối chữ ký dừng ở PageTable.Unmap, spec/abi.toml:417-427).
- Hằng sinh sẵn: generated.rs:151-158 IOSPACE_METHODS/FLUSH/ATTACH; :130-147 FRAME_METHODS/MAPIO/UNMAPIO; :101 RESERVED_OBJECTS (IOSpace 14); :87 CORE_OBJECTS[11].
- Core: ObjType::IOSpace chỉ là tên/id (error.rs:62,87,109,124 is_core=false); retype_target chỉ nhận Frame/PageTable/VSpace (invoke.rs:186-196); retype_supported (invoke.rs:1355-1358); dispatch KHÔNG có nhánh IOSpace/MapIo — rơi vào `_ =>` NotSupported 18 + đếm DENIED (invoke.rs:456-460); is_whitelisted (invoke.rs:1331-1352).
- 0 stub: grep `MapIo|UnmapIo|iova|iommu` trong v2/kernel = 0 hit.
- virtio-iommu CHƯA có trong harness: chỉ nhắc trong design (ViFastOs-v2-thiet-ke.md:378,613,901) và 1 chỗ mã nói RÕ là không đàm phán: v2/lib/vifast-virtio/src/features.rs:22 (`VIRTIO_F_ACCESS_PLATFORM` bit 33, "không có IOMMU: DMA dùng PA thật").
- QEMU 11.1.3 ở cả 3 binary /opt/homebrew/bin/qemu-system-{riscv64,aarch64,x86_64} chứa `virtio-iommu-pci` ⇒ thiết bị có sẵn, chỉ chưa nối.
- Điểm nối QEMU: riscv64 run.sh:107 KHÔNG có `-device` nào; ktest.sh:1180 + per-family `qextra` (:1214 blk, :1231 serial, :1238 net) = khuôn để thêm iommu; aarch64 run-aarch64.sh:1125-1128 (net/blk/gpu/keyboard) + negative boots :1892-2014; x86_64 run-x86_64.sh:194 QEMU_NET, :319 QEMU_DISK, -M q35 :180.

## 2. KẾ HOẠCH TỐI THIỂU
(a) spec (cửa sổ duy nhất, đúng Q4-F6):
 - IOSpace: stability "reserved"→"core", bỏ `unsupported=true` cấp object + 2 method, bỏ install_at.
 - Frame: bỏ unsupported+install_at cho method 3/4 (GIỮ GetAddress unsupported "Chu-ky-3").
 - Thêm 4 khối: `[method_signature."Frame.MapIo"] params=["frame","iospace","iova","rights"]`, `"Frame.UnmapIo" params=["frame","iospace","iova"]`, `"IOSpace.Attach" params=["iospace","device"]`, `"IOSpace.Flush" params=["iospace","iova?"]` — mỗi khối `errors=[...]` tường minh (Frame.MapIo ~ [1,2,3,5,6,10,18]).
 - Gen lại: `./v2/bin/vifast-gen gen` (generated.rs + docs/abi.md); cổng `step_gen` = `vifast-gen --check` (steps_check.sh:205).
 - Sửa máy kiểm: check_reserved.py:10,24-30,32-33,166-202 + 4 ca selftest :83-106 (ca :95-100 đột biến `IOSpace.Attach` PHẢI trỏ lại object còn reserved, vd VCpu); check_abi.py:983-1002 (bỏ MapIo/UnmapIo khỏi danh sách canh Frame) + :845-880 F6 pin 13→17 (assert :856) + :975 + ca âm :549-573; vifast-abi/src/lib.rs:116-139 (`RESERVED_OBJECTS.len()==5` → 4).
(b) IommuOps: trait ở `vifast-core` (no_std, cạnh ArchVmOps vm/mod.rs:412-421), impl phần cứng ở `v2/lib/vifast-virtio/src/iommu.rs` (NGOÀI vùng quét ratchet) + glue `plat-*/src/iommu.rs` + `plat-*/src/pci.rs` (đã có ECAM 3 arch: a64 319 dòng, rv 238, x64 821) + `VirtioKind` pci.rs:138-151 thêm biến thể `Iommu` (vendor 0x1af4, device 0x1057 = 0x1040+23).
(c) IOSpace sống trong cây Cap/MDB như mọi object core: tạo bằng `Untyped.Retype` lúc chạy (KHÔNG phải cap boot — spec/abi.toml:507-510, D2-264 mục 4). Cần: retype_target+retype_supported thêm IOSpace, nhánh dispatch `(ObjType::IOSpace, IOSPACE_ATTACH|FLUSH)`, metadata trong VmObjMeta 20 B (objects.rs:46-67) hoặc bảng riêng; `is_core()` error.rs:118-128 = true (nếu không, machine/lifecycle.rs:57 chặn dựng).
(d) Đường revoke/unmap: thêm `io_maps` vào gate nhả Frame (single_revoke.rs:362 `ObjType::Frame if maps==0`) + hàm teardown kiểu `vm_teardown_vspace` (:373-410) cho IOSpace, gọi trước khi `vm_free_frame`; flush IOTLB qua đường flush hiện có (vm/mod.rs:376-393 FlushRequest + ArchVmOps::flush :418; arch impl plat-riscv64/src/arch_vm.rs:37 + 3 host fake).

## 3. CA ÂM #2
- Đo trên QEMU thật: `-device virtio-iommu-pci` + thiết bị sau nó `-device virtio-blk-pci,drive=d0,iommu_platform=on` (hoặc net), boot ktest.
- Kịch bản: kernel ATTACH thiết bị → MAP ring/đệm ở IOVA → cố tình nạp descriptor bằng địa chỉ KHÔNG có trong bảng (hoặc PA trần) → thiết bị DMA → vIOMMU báo fault queue (reason UNMAPPED/PERM/BAD_ADDR/ACCESS) → kernel in `# iommu: fault reason=UNMAPPED bdf=… iova=…` + TAP `ok`.
- ĐỎ nếu: không có dòng fault (treo/không map) · canary vùng kernel bị ghi (DMA lọt = thảm hoạ) · fault không có tên reason · boot thiếu thiết bị mà vẫn PASS (phải fail-closed kiểu `net: no device`, net.sh:36,561-567).
- Vị trí: `qextra` mới trong v2/test/boot/ktest.sh (riscv64) + 1 negative boot trong run-aarch64.sh / run-x86_64.sh (khuôn :1892-2014) ⇒ 3 arch.

## 4. RỦI RO
| Mức | Rủi ro |
|---|---|
| P0 | B1.1 ratchet: mọi tệp `virtio_*` trong v2/kernel = ĐỎ B1.1-DRIVER (b1.1-ratchet.toml:19 patterns; scan chỉ v2/kernel, check-api-boundary.py:1143-1160; báo :1195) ⇒ driver PHẢI ở v2/lib/vifast-virtio/. |
| P0 | Trần footprint: `size_of::<Machine>() <= 184_832` (footprint.rs:230,315; pin 196_608 :363), headroom ≈ 5 008 B sau KT-417f ⇒ bảng IOVA phải ≤ ~1,5 KiB hoặc nằm ngoài Machine; thêm dòng ⇒ FOOTPRINT_PARTS 30→31 + 2 mảng tên (:174-177,:338-341) + `sum+scalars+padding==total` (:332); sim pin `scalars==311` (kt60_core_parity) dễ vỡ. |
| P0 | TAP SSOT 3 nơi (tap-parity.sh): kbin-*/main.rs TAP_TESTS=50 (:417 a64, :193 x64), run-*.sh EXPECT_TESTS=50 (:242/:176), soak-*.sh TAP_TESTS=50 (:189/:154); riscv64 `expected.txt:55 ktest 74 74` ⇒ thêm TAP là sửa ≥5 tệp, lệch ±1 là T2 ĐỎ (D2-263). |
| P1 | iova ảo ↔ pa thật: DmaBuf{off,len,pa} (dma.rs:30-40) đang đưa PA vào descriptor; nếu chỉ đổi ring mà quên đệm/status ⇒ thiết bị DMA vào PA (không qua IOMMU) = lọt, không bị chặn. |
| P1 | Flush batching: virtio-iommu không có "flush toàn cục" rẻ; MAP/UNMAP là request-vòng, mỗi unmap phải đồng bộ với fault queue; gộp flush sai ⇒ IOTLB cũ cho DMA vào frame đã thu hồi (use-after-free DMA). |
| P1 | SMP/tương tranh: attach/flush/fault queue dùng chung 1 thiết bị PCI cho nhiều IOSpace ⇒ cần khoá quanh virtqueue; `IrqMcsLock`/perhart hiện có; đừng gọi trong ngữ cảnh giữ khoá Machine (self-deadlock, tiền lệ D2-268 #3). |
| P1 | T2 hardening: đường mới chạm DMA/cách ly ⇒ bắt buộc T2 + `HARDENING_REQUIRE_FULL=1`; ca âm phải đỏ-trước. |
| P2 | Đường `Frame.Map` (device MMIO CPU-side) do KT-419 làm — không được sửa/nhân bản logic `mapped_device` (objects.rs:60, single_revoke.rs:401). |
| P2 | `GetAddress` vẫn unsupported ⇒ đừng vô tình gỡ; check_abi:983-1002 vẫn canh nó. |
Ranh giới: KHÔNG đụng Irq (spec 245-246, plat irq.rs/plic.rs/gic.rs/apic.rs/idt.rs, core_sync.rs 176/208, Q5 TAP) — của KT-419; KHÔNG đụng Tcb.Exec (invoke.rs:160, spec 363-367, lifecycle/exec/userload, v2/user/runtime MmioRegion/DmaBuf) — của KT-420c.

## 5. SỐ LIỆU CẦN ĐO
- TAP: +1..3 TAP ảnh ktest (riscv64 74→75..77) hoặc ảnh riêng; TAP iommu riêng cho ca âm (2-3 TAP: fault có tên, canary nguyên, không-thiết-bị fail-closed) ⇒ tổng +3..6.
- Mapping: 1 IOSpace + ≥2 mapping IOVA (ring 4 KiB + đệm 4 KiB), ca âm 1 descriptor ngoài bảng; trần đề xuất 32 entry.
- LOC [ƯL]: spec+checkers+abi 90-140; core (trait+engine+dispatch+retype+footprint) 350-500; lib driver iommu.rs 400-600 (+test 150-250); plat glue 3×120-200; harness 40-120 (hoặc 500-700 nếu tách iommu.sh) ⇒ ~1 500-2 300 dòng / 18-25 tệp. Quá 3 h nếu làm iommu.sh riêng.

## CÂU HỎI CHO AGENT 0
1. Bảng IOVA ở đâu: thêm bảng vào VmTables (footprint 30→31 dòng, ~5 008 B headroom) hay để bảng trong driver plat/lib (ngoài Machine, 0 đổi footprint)?
2. `errors` chính xác của 4 chữ ký mới — chốt danh sách tên theo 19 mã [error] (MapIo có `AlreadyMapped`/`Alignment`/`NotMapped` không)?
3. `IOSpace.Attach` nhận gì: BDF u16 trần, hay cap `Frame` MMIO của thiết bị, hay `(bus,dev,fn)` như `IrqControl.GetMsi` (spec:387-391)? `Flush` có tham số `iova?`/`len?` hay flush cả IOSpace?
4. Tên lỗi cho ca âm #2: dùng reason của virtio-iommu (UNMAPPED/PERM/…) làm TAP name, hay buộc map về mã ABI có tên (`NotMapped` 11)? Có cần thêm TAP vào ảnh chính (đổi TAP_TESTS 3 nơi) hay tách ảnh `ktest-iommu`?
5. Được phép thêm `-device virtio-iommu-pci` vào riscv64 (run.sh hiện 0 `-device`, ảnh sản phẩm) và vào ktest.sh, hay chỉ 2 arch a64/x64 (riscv64 IOMMU để HW1)?
