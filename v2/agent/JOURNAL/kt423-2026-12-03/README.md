# `KT-423b` (nvmesrv p1) + `KT-423i` (tách wire khỏi `vifast-virtio`) — đã merge

## `KT-423b` — `v2/user/nvmesrv/` (crate mới, `#![forbid(unsafe_code)]`)
- `proto.rs`: `Command`/`Completion`/`StatusField` (SCT/SC/CRD/M/DNR), `Prp` (1–2 trang + danh sách), `Identify` Controller/NS/List, `create_iocq/iosq`, `read/write/flush`, `set/get_features`, thanh ghi CAP/CC/CSTS/AQA/doorbell; mọi lỗi `ProtoError` **có tên** + `check-*` biên.
- `msix.rs`: capability `0x11`, `table_size = (mc & 0x7FF) + 1`, `program(vector,addr,data)`, mask/unmask/PBA.
- `dev.rs`: `Nvme<R: Regs, D: DmaPool>` init đầy đủ (reset → AQA/ASQ/ACQ → CC.EN → CSTS.RDY → Identify → SetFeatures NumQueues → CreateIOCQ/IOSQ), `read/write/flush`, `report()`; **`attach`/`map_io` ⇒ `Err(NotSupported)` mã 18** (tra `vifast_abi::ERRORS`), `pa_only`/`placement` IOVA=PA.
- `programs/nvmesrv.rs` (feature `probe`): quét PCI `01:08:02` → claim → map BAR0 → đọc CAP/VS thật → **một** dòng `# nvme:`.
- **49 host ca** (proto 23 + msix 7 + dev 19); 2 bug **đỏ-trước** (#1 mask `0x3FF` thiếu bit 10; #2 `Prp::total_pages` không `-1`) + 1 bug thật test bắt (`StatusField` DNR ở bit 15 → sửa về SF[14]).
- `objdump`: `elf-probe insns=1777 privileged=0`, `nvmesrv insns=4173 privileged=0`; R5 0 vi phạm; **0 dòng `v2/kernel/`**.

## `KT-423i` — tách wire non-driver sang `vifast-plat-common`
- `conchan.rs` (138 dòng, 3 ca host) dời từ `vifast-virtio`; **8 điểm gọi** UART console đổi (thêm `ktest_con.rs` và `init/con_client_user.rs` dùng `#[path]` vì ELF không link được plat-common).
- `pci_wire.rs` (984 dòng, 5 ca host) + `tests/pci_wire.rs` (207 dòng): ECAM/BAR/caps/`PciReport`/`PciBus`/`discover`, đúng API `plat-*/pci.rs` đang dùng; chuyển 3 `plat-*/src/pci.rs` + `plat-aarch64/tests/pci.rs` + `plat-x86_64/tests/virtio_blk.rs`.
- **3 `driver_report.rs` cầu nối tạm** (87 dòng/tệp) cho 3 driver còn ở `vifast-virtio` — **`KT-423f` phải xoá** cùng 8 mục driver.
- `grep -rn "vifast_virtio::conchan\|::pci\|::pcibus" v2/kernel` = **0**; `vifast-virtio` còn 11 dòng khai báo trong 6 manifest (423f xoá).
- Bằng chứng: `vifast-plat-common` **112 ca host**; ảnh `rv 721.832 B` (=base), `a64 +40 B`, `x64 +8 B`; `v2 check` PASS; ratchet `driver_files=14 stale=0`.

## Cổng
- `v2 check` PASS sau mỗi merge; teeth: siết `plat-riscv64-logic/tests/tlb.rs` (2 chỗ `let _ = allocate()` → `assert!(!…rollover)`).
- Lead wiring: member `nvmesrv` (bỏ `[workspace]` rỗng), `steps_check` chạy host test 49 ca.
