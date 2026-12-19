# KT-862 — Heap user-space thu hồi được (free-list) cho desktop — REVIEW (2026-12-19)

## Bối cảnh và quyết định
User-space runtime dùng bump allocator (`BumpAlloc`/`PageArena`): `dealloc` no-op, mỗi lần `Vec`/`String`
lớn lên là rò byte đến hết arena 64 KiB desktop. Hệ quả cũ: panel Processes bị cắt, Editor bị kẹp 512 B,
đường Web vẫn là giàn giáo.

Người dùng cho phép cải thiện phần nào thấy cần, không bị trói bởi cơ chế/kế hoạch cũ. Tư vấn
`antigravity-planner` với model **`gemini-helium-xhigh`** (conversation
`3409c3cd-0905-4171-98d8-bc48c33697b0`) chọn hướng **hybrid A' + B1→B2**:
1. Free-list thu hồi/tái dùng trước, trên arena hiện tại (KT-862, đợt này).
2. `PageSource` động qua `VSpace`/`Untyped.Retype`/`Frame.Map` cho `termsrv` (sau), rồi broker
   `mem.vidl` cho app ngoài; kernel vẫn bounded, không thêm syscall cho B1; giữ `StaticPageSource` cho
   Mission; `MAX_INIT_PAGES=96` chỉ còn là trần ảnh, không phải trần heap.
3. Thay tiêu chí dừng 56 KiB bằng leak-slope + quota theo process + object-table gate; giữ
   `heap_stats()/heap_reset()/dòng evidence` tương thích, thêm `heap_stats_detailed()`.

## Đã làm (đã merge main: `8c0aae6f`; tinh chỉnh: `ddc34c8d`)
- `user/runtime/freelist.rs` (mới, 1436 dòng): lõi free-list thuần an toàn; header/flags/back-word/
  footer; split prefix/suffix; hấp thụ phần đệm căn lề; coalesce trước/sau; align 1..=4096; `alloc_zeroed`;
  `reset`; fail-closed OOM; test host gồm random stress 2 seed × 2500 op.
- `user/runtime/lib.rs`: `rt_freelist` chọn `GlobalAlloc` freelist cho desktop; bump giữ nguyên cho ảnh
  khác; `heap_stats_detailed()`, `heap_reset()`; siết biên `dealloc`; sửa comment stale
  `rt_heap_64k` = 16 trang = 64 KiB.
- `kernel/vifast-kbin-riscv64/build_desktop.rs`: bật `--cfg rt_freelist` cho runtime rlib desktop;
  thêm watch `freelist.rs` + `page.rs` vào `KT742_WATCH` (giữ R1 của `build.rs`).
- `user/rt/lib.rs`: re-export `heap_stats_detailed`/`HeapStats`.
- `bin/lib/steps_check.sh`: thêm lượt host test `rt_alloc+rt_freelist` và clippy đúng biến thể desktop.
- Reviewer `allocator-review` đã đọc; các must-fix R1/dealloc/clippy được xử lý (xem lịch sử).

## Bằng chứng
- `RUSTFLAGS="--cfg rt_alloc" cargo test -p vifast-urt --lib` → 76 passed.
- `RUSTFLAGS="--cfg rt_alloc --cfg rt_freelist" ...` → 79 passed (thêm 4 ca glue `GlobalAlloc`).
- `./bin/vifast rules` → PASS; `./bin/vifast check` → PASS (`TỔNG check 204423 ms`).
- Host `vifast-uigw` targeted (KT-860): `web_app` 2 + `hub` 26 passed.
- **T2** (`./bin/vifast gate --fast`, cùng mã `ddc34c8d`, cây sạch, inputs `774a1aface41ebd9` /
  `884a3ba3aa7174cf`):
  - Lượt 1: **FAIL 117/118**, `QEMU product-smp` smp2 `tlb timeouts=1`; tổng 1531743 ms.
  - Lượt 2 (được phép 1 lần để phân loại): **FAIL 116/118**, `product-all` exec `/u1a.elf`
    `NotEnoughMemory` (frames=190 objects=285) và `product-smp` smp8 `tlb timeouts=1`; tổng 1518696 ms.
  - Cả **hai lượt** đều PASS mọi bước desktop liên quan (`termsrv`, `sync`, `editor`, `lease`, `actor`,
    `term-resize`), tức đường allocator/QEMU thực đã chạy. Chi tiết + log: `kt862-t2-flake-20261219.log`.
  - Vì chưa có T2 xanh, task giữ **REVIEW**, không tuyên bố DONE; `KT-863` vẫn BLOCKED. Không retry thêm
    theo D2-07. Hai lỗi khác nhau, product-all lượt 1 PASS, nên nghi T-INFRA; chưa đủ bằng chứng quy kết
    mã, cần điều tra riêng khi chạy T2 sạch.
- Miri: 18/19 ca xanh trước khi dừng ca `stress_ngau_nhien_tat_dinh` quá lâu — **không** tính là Miri full.

## Giới hạn đã biết
- `dealloc` xác thực metadata trước payload; không phải ranh giới bảo mật chống payload cố tình giả mạo
  back-word (caller `GlobalAlloc` phải truyền đúng pointer). Giới hạn này đã ghi rõ ở đầu `freelist.rs`.
- Chưa có dynamic PageSource / CNode quota / broker: vẫn 64 KiB cố định; app vẫn in-process; CNode 64 ô
  của termsrv và `RAM_UNTYPED` dùng chung chưa tách.
- Chưa chạy guest leak-slope chuyên biệt (Q1/Q2 của kế hoạch); chưa đo peak/leak so bump.
  Không chạy nightly --core/--soak cho mã này.
- `heap_stats().used` trên desktop đổi nghĩa sang "byte khối đang cấp" (giảm khi free), vẫn giữ dạng
  `(used, HEAP_BYTES)`; harness cũ chỉ so `< 60000/57344` và editor so bằng nhau sau 10 chu kỳ — cả hai
  đã PASS trong hai lượt T2 nêu trên.
- Watch `page.rs` trước đây thiếu; nay đã thêm cùng `freelist.rs` qua `KT742_WATCH`.

## Bước tiếp theo
- Chạy T2 sạch khi tải thấp/không đua ảnh dùng chung, phân loại dứt điểm `product-all`/`product-smp`
  (T-INFRA hay lỗi thật) rồi mới chốt KT-862. Sau đó `KT-863`: stress/đo leak-slope guest, tách module
  `user/uigw`; rồi dynamic `PageSource` cho termsrv + broker cho app ngoài (cần quyết định CNode/
  megapage; có thể xin APPROVED cho spec).
- De-demo: guest-direct mặc định (`KT-859`), bỏ `DemoWorkspace` khỏi đường sản phẩm, tách Editor thành
  app ngoài trước khi tách `uigw`, Processes lấy dữ liệu thật; sau đó input raw-key + ViFastKey.
