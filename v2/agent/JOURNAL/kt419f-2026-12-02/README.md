# `KT-419f` (W8i-2) — G5 cho 4 chữ ký IO + 2 mutant `mut-io-*` — 2026-12-02

Nhánh `task/kt419f` (slot 2) từ `35eb648d` (= `main`, đã có `KT-419b`). Chạy **song song `KT-419d`**,
**0 % chồng tệp**: nhóm này chỉ chạm `v2/test/abi/check_abi.py`, `v2/test/mutants.toml` và thư mục
`v2/agent/JOURNAL/kt419f-2026-12-02/`. **Không** commit/push — bàn giao `READY-FOR-REVIEW`.

## 1. G5 — bốn chữ ký IO có nguồn (F3 "mã khai vs spec")

`KT-419b` đã cài `Frame.{MapIo,UnmapIo}` + `IOSpace.{Attach,Flush}` nhưng G5 mới chỉ phủ
`PageTable.{Map,Unmap}`; bốn chữ ký mới chỉ có F6 ("tập con khác rỗng") canh. `KT-419f` nối chúng
vào cùng bảo đảm "errors suy từ mã":

| Thành phần | Trước | Sau |
|---|---|---|
| `G5_CODE_SLICE` | 2 method (`PageTable.Map/Unmap`) | **6** (+`Frame.MapIo`, `Frame.UnmapIo`, `IOSpace.Attach`, `IOSpace.Flush`) |
| `G5_CODE_FILES` | 6 tệp | **8** (+`invoke_io.rs`, `core_io.rs`) |
| `_g5_parse_kerror_projection` | 1 cửa `vm_abi_code` | **danh sách** `("vm_abi_code", "io_abi_code")` |
| `--selftest` | 35 ca | **37** ca |

Tập suy ra (in bằng `g5_expected_errors()`) khớp **đúng** pin `io_sigs` trong `check_abi.py`:
`Frame.MapIo` 9 mã · `Frame.UnmapIo` 6 · `IOSpace.Attach` 7 · `IOSpace.Flush` 6.

Lát cắt dùng **tên hàm thật** trong mã (recon ghi tên *dự kiến* `io_map`/`vm_io_map`/`iospace_attach`/
…, nhưng `KT-419b` đã đặt tên khác — đọc mã rồi mới chốt):

- `Frame.MapIo`: `map_io` + `require_iommu` (fail-closed `NotSupported`) + `cptr_obj` (cap `IOSpace`)
  → `io_map_prepare`, `io_map_commit`.
- `Frame.UnmapIo`: `unmap_io` + `require_iommu` + `cptr_obj` → `io_unmap_prepare`, `io_unmap_commit`.
- `IOSpace.Attach`: `attach` + `require_iommu` + `io_attach` (1:1 BDF ⇒ `Busy`) + `io_space_index`.
- `IOSpace.Flush`: `invoke_io.rs::flush` + `require_iommu` + `io_flush_prepare` + `io_space_slot`,
  `io_space_index`.

Ba khác biệt so với recon, **có lý do đo được**:

1. `invoke_io` dùng **`cptr_obj`** (không phải `cptr_cap` của `invoke_vm.rs`): `cptr_cap` là cửa của
   đường VM; khai nó vào lát cắt IO sẽ đếm lỗi của đường khác (cùng tập mã nên kết quả *hôm nay*
   trùng, nhưng mô hình sai — đổi `cptr_cap` sau này sẽ làm G5 IO đỏ oan).
2. `flush` có **ba** định nghĩa trong lá cắt: `ArchVmOps::flush` (`vm/mod.rs:436` khai + `:491`
   impl), `IommuOps::flush` (`core_io.rs:277`, không thân) và hàm dispatch (`invoke_io.rs:327`).
   Tên trần lấy nhầm thân `ArchVmOps` ⇒ ca chạy đầu **thiếu `InsufficientRights`** ở `IOSpace.Flush`.
   Vá: `find_fn` nhận dạng **`"<đuôi-tệp>::<tên>"`**; lát cắt dùng `invoke_io.rs::flush`. Hậu tố chỉ
   **thu hẹp phạm vi tìm**, không miễn kiểm (không thấy ⇒ vẫn `G5Error`).
3. `_g5_parse_kerror_projection` parse **từng cửa riêng** rồi hợp nhất; cùng một `KError` nguồn mà
   hai cửa chiếu về hai mã khác nhau ⇒ `G5Error` (không để cửa sau ghi đè im lặng). `io_abi_code`
   hiện chiếu bằng danh sách trắng `allowed: &[KError]` (không `match`) nên chưa có cặp chiếu nào —
   vẫn parse để nếu đổi sang `match` thì không rơi về "đầu ra nguyên trạng".

## 2. +2 ca âm selftest (35 → 37)

Đột biến **mã thật** trên cây sao (không đột biến spec) — bằng chứng F3 cho 4 chữ ký IO:

1. `IOSpace.Attach` trả `HasChildren` 13 thay `Busy` 14 ở nhánh trùng BDF (`core_io.rs`,
   `io_attach`) ⇒ tập suy ra **thừa** `HasChildren` ⇒ đỏ `G5: IOSpace.Attach.errors`.
2. `IOSpace.Flush` đổi `Alignment` 6 → `Busy` 14 ở nhánh căn 4 KiB của dải (`core_io.rs`,
   `io_flush_prepare`) ⇒ spec **thiếu** `Alignment` + **thừa** `Busy` ⇒ đỏ `G5: IOSpace.Flush.errors`.

Kết quả: `# selftest: 37/37 ca đúng như kỳ vọng` (15 s, gồm ca dương spec thật + gen đối chứng).

## 3. Hai mutant `mut-io-*` — `declarations 57 → 59`

Suite mới `core-io419b-host` (host, không QEMU):
`cargo test --manifest-path v2/kernel/Cargo.toml -p vifast-core --lib io419b`,
marker `test result: FAILED|panicked at|^not ok `.

| Mutant | Kết quả | Thời gian | Ca đỏ đúng lý do | Log |
|---|---|---|---|---|
| `mut-io-attach-no-busy` | **KILLED** (rc=101, marker ok, `sites=2`) | **10,9 s** | `io419b_tests::attach_hai_lan_va_bdf_trung_busy` (`io419b_tests.rs:488`), `19 passed; 1 failed` | `/tmp/kt403-mutants-cfi40hkc/mut-io-attach-no-busy.log` |
| `mut-io-frame-free-gate` | **KILLED** (rc=101, marker ok, `sites=2`) | **10,5 s** | `io419b_tests::frame_free_gate_io_maps` (`io419b_tests.rs:978`), `19 passed; 1 failed` | `/tmp/kt403-mutants-uzxof4tz/mut-io-frame-free-gate.log` |

Lệnh: `python3.12 v2/tools/mutants.py --root . --verbose --keep <id>` (bắt buộc `python3.12` —
`python3` hệ thống < 3.11 không có `tomllib`; xem nợ `T-INFRA` của `KT-419b`). Bản sao + log giữ ở
`/tmp`, **không** để trong repo.

`--lint`: `# mutants lint: mutants=40 feature=39 declarations=59 covered=59 leftover=0 suites=14 problems=0`.
Hai `declarations` tăng = hai cặp `(vifast-core, mut-io-*)` mới. Mỗi móc có **2 điểm cfg**
(`#[cfg(not(feature = …))]`/`#[cfg(feature = …)]`) do `KT-419b` đặt sẵn trong `core_io.rs` — nhóm này
**0 sửa** `vifast-core/**`, chỉ bật/tắt trên bản sao.

## 4. Ghi chú Miri `core_io`

- **Đủ điều kiện**: `core_io.rs`/`invoke_io.rs` nằm dưới `#![forbid(unsafe_code)]` của crate
  (`v2/kernel/vifast-core/src/lib.rs:48`), 0 `unsafe`, 0 raw pointer, 0 cấp phát, 0 I/O; 20 ca
  `io419b_tests` là Rust an toàn thuần (`Vec<u8>` RAM + hook `FakeIommu`), tất định.
- **Hiện Miri CHƯA phủ**: `v2 nightly --only-miri` (`v2/bin/lib/steps_nightly.sh:114-168`) chỉ chọn
  `vifast-objmem`, `vifast-sim` (lib + 19 tệp), `vifast-pte`, `vifast-sync` — **không** có
  `-p vifast-core`, nên bảng IOVA 816 B hôm nay không đi qua Miri.
- **Đề xuất cho Cao điểm 2** (Lead, ngoài quyền `KT-419f` vì phải sửa `v2/bin/**`): thêm một bước
  `cargo +nightly miri test --manifest-path v2/kernel/Cargo.toml -p vifast-core --lib io419b`
  (hoặc tương đương trong `run_nightly_miri`) ⇒ Miri phủ `io_attach`/`io_*_prepare/commit`/
  `io_flush_prepare` + 6 móc teardown. Không đặt trong `mutants.toml`: manifest đó chỉ có
  `kind=feature/build/script` + `command`/`marker` cho **đột biến**, không có khuôn "suite Miri";
  Miri là bước của `nightly`, không phải phép đột biến.

## 5. T0 (2026-12-02 ~13:0x JST) — không QEMU

| Lệnh | Kết quả |
|---|---|
| `python3.12 v2/test/abi/check_abi.py` | **PASS** (`spec/abi.toml`) |
| `python3.12 v2/test/abi/check_abi.py --selftest` | **37/37** ca đúng kỳ vọng (15 s) |
| `python3.12 v2/test/abi/check_reserved.py` | **PASS** (2 object reserved) |
| `./v2/bin/vifast-gen --check` | **PASS** (code + docs khớp spec) |
| `python3.12 v2/tools/mutants.py --root . --lint` | **0 problems** (`declarations=59`) |
| `cargo test --manifest-path v2/kernel/Cargo.toml -p vifast-core` | **252 passed**, 0 failed (không đổi; gồm `io_table_816_byte_va_pin_machine_181424` ⇒ `Machine=181424`/`PARTS=32`/`scalars=311` giữ nguyên) |
| `bash -n v2/test/abi/run_fixtures.sh` | OK |
| `./v2/bin/v2 rules` | **PASS** (2365 tên tracked) |

## 6. Bàn giao

- `git add -A` + `READY-FOR-REVIEW`; **không** commit/push.
- 0 chạm `spec/`, `vifast-core/**`, `plat-*/**`, `kbin-*/**`, `v2/test/boot/ktest.sh`,
  `expected.txt`, `v2/user/**`, `v2/bin/**`; 0 chạm tệp của nhóm `KT-419d`.
- Việc còn lại cho Lead: chạy T2 trên ứng viên tích hợp (và tuỳ chọn bước Miri ở §4).
