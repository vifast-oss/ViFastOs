# Brief KT-475 — BootInfo/DTB + `General` RAM động (Tường #6, chốt GĐ 5)

Base: `main` sau `KT-473b` (0 % chồng `KT-474b`). Ngân sách **2,5 h**. Giữ `Mission StaticStore` **181.424 B** bất biến.

## Việc
1. Đọc `BootInfo`/DTB OpenSBI: RAM base/size, UART base, PLIC base, PCIe ECAM/MMIO; in
   `# bootinfo: source=dtb ram=0x… size=0x… uart=0x… plic=0x… pci=0x…` và thay hằng cứng tương ứng trong
   `kernel/vifast-plat-riscv64/src/resources.rs`/`mmu.rs` bằng giá trị đọc được (fallback hằng cứng + cảnh báo
   nếu DTB thiếu node, fail-closed chứ không đoán).
2. `General` (profile-general): cấp vùng bảng từ RAM thực (`endpoints_cap > 16`, `mappings_cap > 256`) thay mảng tĩnh;
   in `# general: …,endpoints_cap=… mappings_cap=… source=ram`.
3. Ca kiểm: boot `-m 128M`, `-m 256M`, `-m 512M` báo đúng RAM; `product-riscv64` 75/75; `product-general` 12/12;
   `Mission` footprint **181.424 B** (assert compile-time giữ nguyên).
4. Nếu `KT-474b` chưa xong, vẫn giữ 0 % chồng tệp (không sửa `proc_pager.rs`/`user/*srv`).

## Bẫy
- DTB parse 0 dependency: viết parser FDT tối thiểu trong `plat` (đọc magic/struct block/token), cấm thêm crate.
- `mmu::init` đang giả định layout cứng ⇒ thay theo RAM thật phải cập nhật `.corespace`/`.perhart` trong leaf 2 MiB.
- Số `[ƯL]` phải đo lại, không chép từ tài liệu.

## Bàn giao
stage + T0, log 3 cấu hình `-m`, số `endpoints_cap/mappings_cap`, footprint, rủi ro.
