# KT-420b — `BootCapLayout` v2 (`boot_abi = 2`) + Ratchet Sunset 17 `EP_*` + đóng `G5` + `# build:` a64/x64

**Nhánh**: `task/kt420b-bootcap` (base `124b84cd`, worktree `/private/tmp/vifast-wt/3`) · **Ngày**: 2026-11-29
**Căn cứ**: `QUEUE.md:492` (KT-420b), `D2-264` mục 4, `review/agent0/GOI-ABI-KIEN-TRUC.md` §B.0/§B.2,
báo cáo thẩm định `v2/agent/reports/GOI-DUYET-AGENT0-2026-11-28/03-tra-loi-ky-thuat-VmObjMeta-BootCap-EP.md` §2.
**Không chạy QEMU/T1/T2** (Lead chạy sau commit). Không commit/push/`VIFAST_ROLE`.

## 0. Đường dẫn thật (brief ghi lệch — ghi lại để người sau không tìm sai)

| Brief ghi | Tệp thật trong repo |
|---|---|
| `v2/gen/gen.py` | `v2/tools/vifast-gen/gen.py` (entry: `./v2/bin/vifast-gen`) |
| `generated.rs` | `v2/lib/vifast-abi/src/generated.rs` |
| `v2/docs/abi.md` | `docs/abi.md` (golden của `step_gen`) |
| `boot_caps_layout.rs` | `v2/lib/vifast-abi/tests/boot_caps_layout.rs` |

## 1. Mục (1) — `BootCapLayout` v2: 3 trường, 6 B, align 2, **một** profile

**`spec/abi.toml`** (chủ sở hữu duy nhất ở W8c; chỉ sửa đúng `[boot_caps]` + version của nó):

```toml
[boot_caps]
boot_abi = 2                 # 1 → 2
none_cspace = 0xFFFF         # giữ
# xoá: none_proc, [boot_caps.cspace], [boot_caps.proc], [boot_caps.proc.test], [boot_caps.proc.product]

[boot_caps.self]
self_tcb    = { value = 10, source = "...proc_abi.rs#TCB_SLOT_SELF" }
self_cspace = { value = 20, source = "...proc_abi.rs#SLOT_CSPACE" }
ns_ep       = { value = 28, source = "...proc_abi.rs#NS_EP" }
```

`abi_version` **không đổi** (giữ 1 — D2-261 §B.0: `boot_abi` là khoá riêng của hợp đồng boot).

**Bằng chứng 6 B / align 2 (số đo thật, không ước lượng)** — 2 tầng ghim:

1. `v2/lib/vifast-abi/tests/boot_caps_layout.rs` (sinh từ spec) — `boot_cap_layout_tripwire_3_truong_6_byte`
   ghim `size_of::<BootCapLayout>() == 6`, `align_of == 2`, `size/2 == 3`; `boot_cap_layout_offset_self`
   ghim `offset_of!` = `self_tcb:0`, `self_cspace:2`, `ns_ep:4`; `boot_abi_2_va_sentinel_duoc_ghim` ghim
   `BOOT_ABI == 2` + `none_cspace == 0xFFFF`; `boot_caps_profile_doc_khoi_tao_cung_boc_cuc` ghim 3 giá
   trị 10/20/28. → **`cargo test -p vifast-abi` 4/4 ok** (log §4).
2. `v2/kernel/vifast-core/src/invoke417_tests.rs::so_method_va_boot_caps_sinh_tu_spec` ghim lại
   `BOOT_ABI == 2`, 3 trường + `size_of == 6` từ phía crate kernel.

**Gen**: `v2/tools/vifast-gen/gen.py` — `gen_boot_caps` viết lại (1 danh sách thứ tự `self_tcb`/
`self_cspace`/`ns_ep`, **không** còn `cspace`/`proc`), `die` nếu `boot_abi != 2`, nếu còn
`none_proc`/`cspace`/`proc`, hoặc thừa/thiếu trường; phát **một** `BOOT_CAPS` (bỏ
`BOOT_CAPS_TEST`/`BOOT_CAPS_PRODUCT`/`BOOT_CAPS_NONE_PROC`). `gen_md` sinh mục Boot caps v2 cho
`docs/abi.md`. Đã sinh lại: `generated.rs` (`BOOT_ABI = 2`, struct 3 × u16, `BOOT_CAPS = {10,20,28}`)
và `docs/abi.md` (mục `## Boot caps (… boot_abi = 2)`).

**`proc_abi.rs`** (riscv64 kbin) — 3 hằng **còn thuộc bố cục boot**:
`TCB_SLOT_SELF = 10` (= `TCB_SLOTS[0]`), `SLOT_CSPACE = 20` (đã có), **mới** `NS_EP = 28` (slot cap
`Endpoint` của `namesrv`; ô 28 trống sau bố cục cũ, không đụng slot nào). Chọn 28 vì bố cục cũ dùng
0..27 (trừ 19) và 30..34; tên `NS_EP` khớp tên trường spec.

**Tripwire `boot_abi` 2 → 3** (ghi ở 4 chỗ, đỏ khi bố cục đổi mà không bump):
- `boot_caps_layout.rs` — doc + test `boot_abi_2_va_sentinel_duoc_ghim` (message "phải bump 2 → 3")
  và test 3-trường (`= 8 B` nếu thêm trường thứ 4 ⇒ đỏ);
- `gen.py` — `die` nếu `boot_abi != 2` / có `[boot_caps.proc*]` sót;
- `check_abi.py` — ca âm selftest "`boot_abi` 2→3 ⇒ đỏ" + gen ca âm tương ứng;
- `spec/abi.toml` — comment tripwire: cần cap thứ 4 lúc boot (vd. cap trang cho `PageSource`) ⇒
  bump 3; `IOSpace` **không** phải cap boot (tạo lúc chạy qua `Untyped.Retype`, chốt cho `KT-419b`).

## 2. Mục (2) — 17 `EP_*` theo PA (a) Ratchet Sunset

- **Không sửa `v2/user/**`** (đúng cam kết): 17 `EP_*` vẫn ở `proc_abi.rs` + bản sao U-mode; bỏ đúng
  vòng đối chiếu `[boot_caps] ↔ proc_abi.rs` khỏi `check_abi.py` (`check_boot_caps` nay chỉ kiểm 3
  trường boot + 2 hằng nguồn).
- `proc_abi.rs`: khối 17 `EP_*` mang nhãn **`// LEGACY (KT-420b)`** nói rõ chúng **không còn** thuộc
  bố cục boot, vẫn được `check-boot-abi.py` canh, và chết dần `KT-421` (6 `EP_NET*`) → `KT-422`
  (`EP_FS`) → `KT-423`… → dọn sạch `KT-424`.
- `v2/tools/check-boot-abi.py`: **luật 8 mới** — `EP_NAMES_MAX = 17`, `check_ratchet(len(names) ≤ 17)`
  chạy ở đầu `run_check` **và** trong `--selftest` (ca 18 > 17 ⇒ ĐỎ, ca 17 ⇒ XANH). Luật 1–7 giữ
  nguyên (vẫn canh 17 `EP_*` ↔ userland tới khi dịch vụ rời kernel). Thêm bất biến bố cục boot:
  `NS_EP` tham gia tập chống trùng slot; `TCB_SLOT_SELF == TCB_SLOTS[0]`.
- `--selftest` **18 → 23 ca** (thêm 5: ratchet 18⇒đỏ, ratchet 17⇒xanh, thiếu `NS_EP`⇒đỏ,
  `TCB_SLOT_SELF` lệch `TCB_SLOTS[0]`⇒đỏ, `NS_EP` trùng `EP_NET`=9⇒đỏ).

## 3. Mục (3) — đóng audit `G5`: F3 **có nguồn** (không còn pin tay)

**Trước**: `check_abi.py` pin **chép tay** đúng tập `errors` của `PageTable.{Map,Unmap}`
(`exact_errors`), "nguồn độc lập" là người (`/tmp/audits/test-audit.md` G5).

**Sau**: `g5_expected_errors()` **suy tập kỳ vọng từ đường mã thật**:
1. Đọc bảng ánh xạ của object layer: `ObjError::abi_code()` (variant → mã `[error]`, `None` = lỗi
   nội bộ) và `ObjError::to_abi_code_for_invoke()` (F1 review W8a: `NoSlots ⇒ NotEnoughMemory 9`,
   lỗi `None` khác ⇒ `NotSupported 18`).
2. Đọc **thân hàm thật** của lát cắt dispatch (`G5_CODE_SLICE`): `pt_map`/`pt_unmap`/`aux_cap`/
   `map_flags` (invoke.rs) → `map_page_table`/`install_leaf_table`/`map`/`unmap_page_table`/`unmap`/
   `ensure_flush_slots` (core vm) — lấy mọi `ObjError::*`/`KError::*` **thoát ra caller** (bỏ mẫu
   match `Err(ObjError::X) => …` vì tên đó được ánh xạ tại chỗ, và **không** khai `missing_tables` —
   lỗi của nó không thoát nguyên trạng: `AlreadyMapped ⇒ NotMapped` tại chỗ gọi, `Corrupt` chiếu 18;
   lý do ghi ngay trong mã).
3. So **ba chiều**: spec `[method_signature."X.Y"].errors` ↔ tập suy từ mã ↔ bảng `[error]`; thêm
   chiều "mã `abi_code()` phải trùng `[error]` của spec" (đổi số trong core mà quên spec ⇒ ĐỎ).

**Có răng (ca âm đột biến MÃ, không phải spec)** — 3 ca mới trong `--selftest`, dựng cây core tạm
rồi chạy `--code-root`:
(i) `abi_code(Busy) 14→15` ⇒ ĐỎ; (ii) bỏ 2 nhánh `return Err(ObjError::MissingPageTable)` trong
`unmap_page_table` ⇒ ĐỎ (spec **thừa** mã — chiều mà pin cũ chỉ bắt nhờ tay); (iii) đổi tên
`map_page_table` trong mã ⇒ ĐỎ fail-closed (không bỏ qua khi không thấy hàm).

**Rủi ro đã biết (ghi để Lead/review biết, không giấu)**: G5 **gắn vào tên hàm** của lát cắt core.
`KT-417e` đang tách `vm/mod.rs` → `vm/objects.rs` — `G5_CODE_FILES` đã liệt kê sẵn `vm/objects.rs`
(tệp vắng vẫn OK, tìm hàm theo tên), nhưng nếu task sau **đổi tên/dời hàm** thì máy kiểm **ĐỎ** và
phải sửa `G5_CODE_SLICE` **có chủ ý** — đúng fail-closed, không âm thầm bỏ phép kiểm.

`SELFTEST_CASES_EXPECTED` (check_abi.py): **26 → 29** (thêm 3 ca G5; 3 ca F3 cũ đổi tên `âm G5`).

## 4. Mục (4) — `BUILD_LINE` (`# build:`) trên ảnh ktest a64/x64 (nợ `KT-404c` #2)

- `kbin-aarch64/src/main.rs` + `kbin-x86_64/src/main.rs`: nhánh `#[cfg(feature = "ktest")]` in
  `BUILD_LINE` **ngay sau** `# conf image:` (đúng thứ tự ảnh sản phẩm ở `product.rs`) — dòng
  `# build: algo=… inputs=… dirty=…` (dữ liệu đã có sẵn qua `vifast-kbuild::identity::build_identity`).
- `run-aarch64.sh` / `run-x86_64.sh`: `check_log` (ảnh ktest) kiểm **đúng một** dòng khớp định dạng
  **chặt** của `build-rev.sh::vbrev_parse`:
  `^# build: algo=[A-Za-z0-9_.-]+ inputs=([0-9a-f]{16}|unknown) dirty=[01]$` — thiếu/sai ⇒ `bad=1`.
  Regex đã kiểm bằng mẫu (`kt134-v5` + `b15fc2f60a7d436b` + `dirty=1` ⇒ khớp; inputs rác ⇒ không).
  Chưa chạy QEMU ⇒ dòng thật sẽ do Lead xác nhận ở T2.

## 5. T0 — kết quả chạy thật

```text
$ python3.12 v2/tools/vifast-gen/gen.py --root . --check
gen-check: PASS (code + docs khớp spec/abi.toml)

$ python3.12 v2/tools/check-boot-abi.py --selftest          -> 23/23 ok
$ python3.12 v2/tools/check-boot-abi.py --root .
check-boot-abi: kernel 17/17 EP_* (ratchet) + 1 slot boot self + 8 SLOT_*/LOOP_* + 2 mảng;
userland 17 const EP_* trong 4 tệp; 16 bản sao khớp tên+giá trị; netsrv 5 ô SLOT_EP_* khớp;
0 lệch                                                        (rc=0)

$ python3.12 v2/test/abi/check_abi.py --selftest            -> 29/29 ca đúng như kỳ vọng
$ python3.12 v2/test/abi/check_abi.py --file spec/abi.toml  -> abi-check: PASS (rc=0)

$ cargo test --manifest-path v2/kernel/Cargo.toml -p vifast-core --lib
test result: ok. 149 passed; 0 failed       (gồm invoke417_tests::so_method_va_boot_caps_sinh_tu_spec)
$ cargo test --manifest-path v2/kernel/Cargo.toml -p vifast-ktest
test result: ok. 6 + 10 passed; 0 failed
$ cargo test --manifest-path v2/Cargo.toml -p vifast-abi
test result: ok. 4 passed (boot_caps_layout.rs)
$ cargo check --manifest-path v2/kernel/Cargo.toml --target aarch64-unknown-none -p vifast-kbin-aarch64
Finished dev profile (chỉ warning build-identity dirty=1 của worktree)
$ cargo check --manifest-path v2/kernel/Cargo.toml --target x86_64-unknown-none -p vifast-kbin-x86_64
Finished dev profile (1 warning có sẵn: unused dependency vifast-ring)
$ cargo fmt --manifest-path v2/kernel/Cargo.toml --all -- --check
$ cargo fmt --manifest-path v2/Cargo.toml --all -- --check     -> sạch
```

## 6. Tệp chạm (13 + journal)

`spec/abi.toml` (đúng `[boot_caps]`), `v2/tools/vifast-gen/gen.py`,
`v2/lib/vifast-abi/src/generated.rs` (sinh), `docs/abi.md` (sinh),
`v2/lib/vifast-abi/tests/boot_caps_layout.rs`, `v2/kernel/vifast-core/src/invoke417_tests.rs`,
`v2/kernel/vifast-kbin-riscv64/src/proc_abi.rs`, `v2/test/abi/check_abi.py`,
`v2/tools/check-boot-abi.py`, `v2/kernel/vifast-kbin-{aarch64,x86_64}/src/main.rs`,
`v2/test/boot/run-{aarch64,x86_64}.sh`.

**0 chạm xác nhận** (`git status --porcelain`): `v2/user/**`, `v2/kernel/vifast-core/src/vm/**`,
`store.rs`, `plat-riscv64/**`, `plat-x86_64/**`, `product-*.sh`, `check-selftest-wiring.py`,
`v2/agent/{QUEUE,DECISIONS,STATE}.md`, `spec/kernel.toml`.

## 7. Còn lại cho Lead

- T1 (`v2 gate --dev`) + T2 (`v2 gate --fast`) — T2 **bắt buộc** (chạm boot/layout/ABI theo §6.1).
- T2 xác nhận thật: ảnh ktest `a64`/`x64` in đúng **một** dòng `# build: …` và `check_log` xanh.
- Commit hộ: `[KT-420b] BootCapLayout v2 (boot_abi=2, 3 trường 6 B) + Ratchet Sunset EP_* + G5 + # build:`.

## 8. Vá T1 lần 1 — sàn `L0_TESTS_MIN` (Lead báo đỏ `1096 < 1097`)

**Nguyên nhân**: bản v2 gộp 2 profile (`BOOT_CAPS_TEST`/`BOOT_CAPS_PRODUCT`) thành **một** profile và
viết lại `boot_caps_layout.rs` từ **5 → 4** ca test ⇒ tổng test L0 **giảm 1** (`1096` so với sàn
`1097`). **Không** hạ sàn (luật audit test, `v2/bin/lib/consts.sh:25` giữ nguyên `L0_TESTS_MIN=1097`).

**Vá**: thêm **2 ca test thật** (không `#[ignore]`, không rỗng) vào
`v2/lib/vifast-abi/tests/boot_caps_layout.rs` (mỗi ca kiểm một bất biến **khác** nhau):

1. `boot_caps_profile_ba_truong_trong_dai_hop_le_va_phan_biet` (:65) — 3 cap boot ∈ `1..=0xFFFE`
   (`0` = `CS_SELF`, `0xFFFF` = sentinel vắng) và **phân biệt từng đôi** (hai cap cùng ô = bố cục hỏng).
2. `boot_cap_layout_lien_tung_khong_co_dem` (:84) — 3 trường là `u16` **liền nhau**: offset `0/2/4`,
   căn theo `align_of`, trường cuối kết thúc **đúng** `size_of` ⇒ **0 byte đệm** (đổi kiểu/chèn
   trường/thêm trường thứ 4 ⇒ đỏ, song hành tripwire `boot_abi 2 → 3`).

**Đo lại (cùng harness, không chạy QEMU)**:

```text
$ cargo test -p vifast-abi                 -> boot_caps_layout: 6 passed (trước: 4)
$ cargo test -p vifast-core --lib          -> 149 passed, 0 failed
$ cargo test -p vifast-ktest               -> 6 + 10 passed, 0 failed
$ cargo test --workspace --no-run --message-format=json  (v2/Cargo.toml)
  + mỗi binary `--list`  -> 110 binary, 1098 test (trước: 1096)  ⇒ ≥ 1097  ✔
$ check-boot-abi --selftest 23/23 · --root 0 lệch
$ check_abi --selftest 29/29 · --file spec/abi.toml PASS
$ gen --check PASS · cargo fmt --check sạch (kernel + v2)
```

Đếm bằng `--list` khớp ngữ nghĩa sàn (harness cộng `N passed`; T1 trước đó 0 đỏ nên `listed == passed`).
