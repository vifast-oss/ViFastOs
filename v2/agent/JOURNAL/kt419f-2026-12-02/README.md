# `KT-419f` (W8i-3) — G5 cho 4 chữ ký IO + 2 mutant — 2026-12-02

Nhánh `task/kt419f` (slot 2) từ `35eb648d`; commit `2ec5522d`; **T1 PASS 897 s** (13:10:02–13:24:59 JST);
merge **`3ad8e9af`**.

## Nội dung
- `v2/test/abi/check_abi.py`: `G5_CODE_SLICE` **2 → 6** (`Frame.MapIo`, `Frame.UnmapIo`, `IOSpace.Attach`,
  `IOSpace.Flush`), `G5_CODE_FILES` **6 → 8** (+`invoke_io.rs`, `core_io.rs`); `_g5_parse_kerror_projection` thành
  **danh sách** `("vm_abi_code","io_abi_code")` (cùng nguồn chiếu 2 đích khác nhau ⇒ `G5Error`).
- Lát cắt dùng **tên hàm thật** (`map_io`/`unmap_io`/`attach`/`flush`/`io_*_prepare`/`commit`/`io_attach`/
  `io_space_index`/`slot`/`require_iommu`/`cptr_obj`) và `find_fn("<đuôi-tệp>::<tên>")` — **bắt lỗi thật**:
  `flush` có 3 định nghĩa (`ArchVmOps`, `IommuOps`, dispatch) nên tên trần lấy nhầm thân `ArchVmOps`, ca đầu
  thiếu `InsufficientRights`.
- +2 ca âm selftest ⇒ **37/37** (Attach trả `HasChildren` thay `Busy`; Flush đổi `Alignment` → `Busy`).
- `mutants.toml`: suite `core-io419b-host` + `mut-io-attach-no-busy` (**KILLED 10,9 s**, ca
  `attach_hai_lan_va_bdf_trung_busy`) + `mut-io-frame-free-gate` (**KILLED 10,5 s**, ca `frame_free_gate_io_maps`);
  `declarations 57 → 59`, lint `mutants=40 feature=39 covered=59 leftover=0 suites=14 problems=0`.

## Nợ
- `_g5_parse_kerror_projection` parse **theo tên trần, không ghim tệp** ⇒ 2 cửa cùng tên sẽ bỏ qua im lặng (hiện 0 cặp).
- `37/37` không có log trong repo (chỉ README); T2 trên cây cuối chạy Cao điểm 2.
