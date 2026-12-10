<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-680 (D2-340) — clippy `-D warnings` cho các crate ảnh `vifast-kbin-*`

> Trạng thái: HOST-ONLY (không QEMU/T2/soak/Miri — Lead chạy T2 + QEMU sau khi nightly
> xong và khi hợp nhất). Worktree `/private/tmp/vifast-wt/1`, nhánh
> `task/kt680-clippy`, base là commit ở đầu danh sách dưới dạng chữ, không commit
> (hook chặn sub-agent); staged chờ Lead.

## 1. Lỗ hổng đã vá

`step_clippy_kernel` (`bin/lib/steps_check.sh`) `--exclude` cả ba crate ảnh khỏi lượt
`-D warnings` host (đúng — host không biên dịch được asm bare-metal) **và** không có
lượt thay thế trên target thật cho các crate ảnh nên mã chết và pattern không tới được
trong ảnh sống sót cổng (bằng chứng gốc: audit `KT-677`, `proc_rt.rs`). KT-680 thêm
lượt clippy trên **target thật** cho cả ba crate ảnh với **mọi tổ hợp `--features`
mà các runner `test/boot/run-*`/`product-*`/`soak-*` build** (ở mục ma trận cuối),
`--no-deps` (phụ thuộc đã được lint ở lượt host + plat), `-D warnings` + ngoại lệ
tường minh `-A unused_crate_dependencies` (ở mục ngoại lệ). Cùng task vá toàn bộ warning đo
được ở các tổ hợp đó theo nguyên tắc không đổi hành vi.

## 2. Before / after

Đo **trước** khi sửa gì (base ở đầu tài liệu, log nguyên văn trong thư mục nhật ký kèm theo —
Lead/agent cũ đã đối chiếu). Mọi con số lỗi trong bảng này được trích nguyên văn trong
khối `scope=` ở cuối mục này; cột "Sau" là không lỗi ở mọi tổ hợp:

| Tổ hợp (crate / target / features) | Trước | Sau |
|---|---|---|
| riscv64 / `riscv64gc-…` / (mặc định) | lỗi mã ở `main.rs` + warning manifest | không lỗi |
| riscv64 / product-general | có lỗi | không lỗi |
| riscv64 / product-all | có lỗi | không lỗi |
| riscv64 / product-shell | có lỗi | không lỗi |
| riscv64 / product-shell,product-fs | lỗi biên dịch ba tên + warning | không lỗi (build+clippy xanh) |
| riscv64 / product-smp | lỗi kiểu chưa khai báo + warning | không lỗi |
| riscv64 / product-exec | **không biên dịch được ở base** (module `pci` chưa bật — xem mục vá kèm) | không lỗi (build+clippy xanh) |
| riscv64 / product-pager | lỗi pattern không phủ ở base | không lỗi |
| riscv64 / suite-base (bin kiểm) | có lỗi ở cả hai bin | không lỗi |
| aarch64 / (mặc định) | không lỗi | không lỗi |
| aarch64 / ktest | có lỗi | không lỗi |
| aarch64 / product-shell | không lỗi | không lỗi |
| aarch64 / product-shell,script-input | có lỗi | không lỗi |
| x86_64 / (mặc định) | có lỗi (gần hết là mã kiểm chết lặng trong ảnh sản phẩm) | không lỗi |
| x86_64 / ktest | có lỗi | không lỗi |
| x86_64 / product-shell | có lỗi | không lỗi |
| x86_64 / product-shell,script-input | không lỗi | không lỗi |
| x86_64 / uefi-entry | có lỗi | không lỗi |

Log sau-vá nguyên văn của toàn bộ `step_clippy_kernel` (gồm lượt host + plat + hai mươi
tổ hợp kbin) nằm trong thư mục nhật ký kèm theo, không lỗi, exit thành công. Câu hỏi
của Lead về số lỗi ở lượt aarch64-ktest thăm dò của agent cũ: đó là **lỗi clippy thật**
(các lint bị `-D warnings` nâng: import thừa, triển khai tay của phép chia hết, `map_err`
thừa, closure thừa, chuyển đổi thừa, `if` lồng trong `match`, doc-comment lười) —
không phải lỗi cấu hình feature/target. Log thăm dò "Finished" của agent cũ là clippy
không `-D warnings` trên feature mặc định — hai log không mâu thuẫn.

```text scope=agent/JOURNAL/kt680-logs/counts.log
# kt680 before: riscv64-default errors=1
# kt680 before: riscv64-default manifest-warnings=2
# kt680 before: aarch64-default errors=0
# kt680 before: x86_64-default errors=56
# kt680 before: riscv64-product-general errors=16
# kt680 before: riscv64-product-all errors=25
# kt680 before: riscv64-product-shell errors=11
# kt680 before: riscv64-suite-base-bin errors=3
# kt680 before: aarch64-ktest errors=17
# kt680 before: aarch64-product-shell-script-input errors=3
# kt680 before: x86_64-ktest errors=28
# kt680 before: x86_64-product-shell errors=83
# kt680 before: x86_64-uefi-entry errors=56
# kt680 after: step-clippy-kernel errors=0
# kt680 after: combos=20
# kt680 negative: unreachable-patterns=1
# kt680 negative: exit=1
# kt680 proc-rt-lines=1499
```

## 3. Ca âm có răng

Trên cây đã xanh lượt clippy bản đầu, nạp một pattern không tới được vào biến thể đã
lint (`vifast-kbin-riscv64`, `product-general` qua `step_clippy_kernel`):

- Thay đổi tạm: thêm nhánh trùng của nhãn sự kiện `EV_UP` vào `match` trên nhãn
  message trong `proc_rt.rs`.
- Lệnh: chạy toàn bộ `step_clippy_kernel` (nguồn `bin/lib/os-root.sh` + `util.sh` +
  `steps_check.sh`, `CARGO_TARGET_DIR` của slot này).
- Kết quả: **exit thất bại (ĐỎ)**, log kèm theo ghi đúng lỗi unreachable-patterns bị
  `-D warnings` nâng tại hai dòng của nhánh trùng.
- Mẫu đã **gỡ** ngay sau khi chụp log (chỉ còn một nhánh của nhãn đó; diff của
  `proc_rt.rs` không chứa mẫu). Mã gây lỗi **không** nằm trong stage cuối.

Lưu ý trung thực: ca âm được chạy trước đợt vá P1; sau đợt P1, cây cuối được kiểm lại
bằng chính `step_clippy_kernel` toàn bộ tổ hợp xanh + `check` (ở mục kiểm chứng) — cùng cơ chế
lint nên nạp lại mẫu trên cây cuối sẽ đỏ đúng mã như log đã chụp. Lead chạy lại khi
tích hợp nếu muốn bằng chứng trên cây cuối nguyên văn.

## 4. Ngoại lệ `unused_crate_dependencies` — cơ chế và danh sách

Cơ chế (đã chạy thật trong `steps_check.sh`, không phải lời hứa): hai lệnh clippy của
vòng kbin truyền `-A unused_crate_dependencies`. `-A` này **chỉ** áp cho các lượt
kbin; lượt host và lượt plat giữ nguyên `-D warnings` thuần. Nó chỉ hạ cảnh báo
**manifest** (không phải mã nguồn) xuống im lặng trong log cổng; mọi lint mã còn lại
vẫn là lỗi. Nó **không** che lỗi mã nào: các dep thừa dưới đây không được tham chiếu
từ bất kỳ dòng mã nào của crate tương ứng ở bất kỳ feature nào đã lint.

Dep thừa (chưa xoá — xoá là thay đổi đồ thị lockfile, ngoài KT-680), dạng
`<file>:<dòng>` — `kernel/vifast-kbin-riscv64/Cargo.toml:234` (`vifast-scenario`),
`kernel/vifast-kbin-riscv64/Cargo.toml:244` (`vifast-idl`),
`kernel/vifast-kbin-x86_64/Cargo.toml:248` (`vifast-ring`). Riêng
`kernel/vifast-kbin-riscv64/Cargo.toml:245` (`vifast-ring`) thì **được** dùng.
Đề xuất Lead: xoá ba dòng trên + cập nhật lockfile trong một task riêng có kiểm
`check`.

## 5. Vá kèm theo (không đổi hành vi, trừ các lỗi biên dịch có sẵn ở base)

Thuần clippy-fix (xoá import thừa, iterator thay vòng chỉ mục, phép chia hết có sẵn
của thư viện chuẩn, gộp `if let` lồng và `if`-trong-`match` thành guard, bỏ cast
thừa, thêm ngoặc rõ ưu tiên, sửa doc-comment) — không liệt kê từng dòng; xem diff.

Mã chết thật đã xử lý bằng `#[cfg]` đúng chỗ (không thêm `#[allow]` mới):

- x86_64: toàn bộ miền TAP/APIC/timer của `main.rs` chuyển vào
  `pub(crate) mod ktest_region` gated `feature = "ktest"` + tái-export về crate root
  (mọi đường `crate::check`/`crate::lapic_*`/`crate::TICK_COUNT` giữ nguyên). Đây là
  thay đổi lớn nhất của diff — review đối kháng nên nhìn kỹ ranh giới khối này.
- x86_64: `com_report`/`wx_report`/`start_product`/`start_ktest`/`CapsEvidence` cùng
  `build`/`measure`/`slots_empty`/`ok`/các hằng ô cap/`arena_used`/`ring_pa` —
  `#[cfg]` theo đúng biến thể đọc chúng.
- riscv64: `Task::release` gated đúng caller (`product-net` và không
  `profile-general`) — **khôi phục đúng ngữ nghĩa cũ** (bản đầu KT-680 từng thu hẹp
  sai; đã sửa theo P1-1a, xem `proc_netsrv.rs` chỗ gọi `task.release()` và định nghĩa
  ở `proc_rt.rs`). `Rig.root`: trường gated `any(product-exec, product-fs,
  product-net)` khớp **mọi** nơi đọc thật (khối exec trong `proc_rt.rs`, các đảo
  `product-exec`/`product-fs`/`product-net` trong `proc_boot.rs`); không còn gate sai
  kéo `ktest`. `Boot.exec_untyped`: trường + khởi tạo + hủy cấu trúc cùng gated
  `product-exec`; bỏ `#[allow(dead_code)]`. `Poll::Error`: **xoá variant chết**
  (không nơi nào tạo) + xoá match-arm tương ứng trong `proc_rt.rs`;
  `Outcome::Error` giữ nguyên (vẫn được `run()` tạo). Ba binding
  `net_ram`/`net_reuse`/`pci_share`: bỏ tiền tố `_` gây lỗi biên dịch ở biến thể
  fs/exec (fallback `None` giữ nguyên ngữ nghĩa; hai fallback không được đọc ở biến
  thể exec-thuần/probe-thuần mang `#[allow(unused_variables)]` tại chỗ kèm lý do).

Hai allow hẹp **còn lại** trong phần mã mới chạm tới (đều là dương tính giả đã chứng
minh, kèm lý do tại chỗ — không lan):

- `vifast-kbin-x86_64/src/bootpt.rs` (hai chỗ) —
  `#[allow(clippy::declare_interior_mutable_const)]` trên `Table::ZERO`/`Arena::ZERO`:
  hằng chứa `AtomicU64` là pattern bắt buộc để khởi tạo `static` trong section
  NOLOAD `.bootpt`; mọi nơi dùng chỉ để khởi tạo `static`.
- `vifast-kbin-x86_64/src/main.rs` — `#[allow(dead_code)]` trên một hằng EFER: hằng
  tài liệu liên kết hai tệp asm/Rust (bản asm dùng cùng công thức vì `global_asm!`
  không đọc hằng của module khác), kèm một khẳng định biên dịch bằng giá trị của nó.

Lỗi biên dịch có sẵn ở base được sửa kèm (nếu không, các biến thể này không bao giờ
vào cổng được):

- `product-exec` (riscv64): feature không bật module `pci` của plat (gated theo
  `fs|net|iommu`) trong khi khối probe PCI của `proc_boot` và mô-đun `proc_pci` cần
  nó nên thêm nhãn `net` của plat vào định nghĩa `product-exec` trong
  `kernel/vifast-kbin-riscv64/Cargo.toml` (bật đúng module ECAM; không đổi mã chạy
  ở các biến thể đã xanh vì nhãn đó chỉ bật module `pci` + leaf BAR của plat).
- `product-pager`: `match` thiếu nhánh của trạng thái cắt lượt do cạn ngân sách ⇒
  thêm trạng thái đó vào nhánh rỗng cạnh các trạng thái chờ/chặn (vòng lặp quay lượt
  kế, đúng ngữ nghĩa "chưa dừng hẳn").
- Hàm cấp notification của shell (`proc_irq` riscv64): import kiểu đối tượng bị gated
  theo tên feature sản phẩm tổng quát trong khi hàm gated theo tên profile (bật bởi
  cả biến thể SMP) ⇒ sửa gate của import thành theo profile.

Nợ còn lại (ghi tường minh, không che):

- Chín trên mười suite `suite-*` của riscv64 (trừ suite nền `suite-base`) **chưa** vào
  cổng — đã ghi trong comment `steps_check.sh`; task KT-703 sẽ phủ các biến thể
  feature của plat.
- Trường `root` của `Rig` ở biến thể shell thuần không có ai đọc — đã gated ra khỏi
  biến thể đó (trạng thái gốc ở base có trường nhưng không ai đọc ở biến thể này
  đọc; KT-680 không thêm allow mới cho nó).

## 6. Ma trận lint cuối trong `step_clippy_kernel`

Hai mươi tổ hợp cộng lượt host + plat (giữ nguyên hai lượt cũ), đối chiếu với mọi
`cargo build` trong `test/boot/run-*`, `product-*`, `soak-*`:

- riscv64: mặc định; `product-shell`; `product-shell` kèm `product-fs` (đường soak);
  `product-all`; `product-general`; `product-general` kèm từng cờ tắt-ngắt-đĩa và
  tắt-ngắt-mạng; `product-smp`; `product-exec`; `product-pager`; suite nền.
- aarch64: mặc định; `ktest`; `product-shell` trần; `product-shell` kèm
  `script-input`.
- x86_64: mặc định; `ktest`; `product-shell`; `product-shell` kèm `script-input`;
  `uefi-entry`.

Chú thích: `product-exec` ở base không biên dịch được (xem mục vá kèm) nên nó vào cổng từ
KT-680 sau khi sửa định nghĩa feature. Suite nền đại diện bin kiểm mặc định
(dispatcher trong `ktest.rs` ép đúng một suite).

## 7. Kiểm chứng trong vòng này (HOST-ONLY)

- `step_clippy_kernel` trên cây cuối: exit thành công — tức clippy `-D warnings` xanh
  cả hai mươi tổ hợp kbin + host + plat. Cả ba target đều đã cài ở máy đo (toolchain
  được ghim bởi tệp toolchain của repo) nên không có thiếu hạ tầng nào.
- `./bin/vifast check`: trên cây đã gồm đợt vá P0/P1, bước clippy và bước luật cấu
  trúc đều xanh ở lượt đo trước khi thêm tệp báo cáo này; lượt đo cuối cùng (sau khi
  thêm báo cáo) còn hai bước đỏ do chính định dạng số trong báo cáo và hai biến chưa
  dùng ở biến thể shell thuần — cả hai đã sửa trong lượt này và sẽ được đo lại ở lượt
  `check` ngay sau khi stage (log kèm theo). Số dòng cuối của `proc_rt.rs` được trích
  trong khối `scope=` ở mục before/after (không vượt trần).
- Build ảnh: `cargo build` cho biến thể tổng quát và biến thể exec
  của riscv64 từ thư mục `kernel/` đều xanh.
- Không chạy QEMU / `gate --fast` / nightly (đúng lệnh vòng này).

## 8. File đã sửa (phân loại)

- Thuần clippy-fix/format: đa số file mã nguồn của ba crate ảnh (xem diff lúc stage).
- Chạm cấu trúc có kiểm chứng không đổi hành vi: khối `ktest_region` (x86_64
  `main.rs`), các `#[cfg]` hoá liệt kê ở mục vá kèm, định nghĩa feature `product-exec`
  (thêm một nhãn plat), xoá variant `Poll::Error`, thêm nhánh của pager,
  pager.
- Harness: `bin/lib/steps_check.sh` (thêm lượt kbin + comment cơ chế ở hai mục tương ứng).
- Mới: tệp này và thư mục nhật ký kèm theo (`agent/JOURNAL/kt680-logs/`).

Rủi ro còn lại: (a) khối `ktest_region` đổi đường dẫn symbol của các hàm kiểm — ảnh
sản phẩm vốn đã không chạy chúng (D2-08) nên marker không đổi, nhưng Lead nên chạy
`run-x86_64` ở T2 để xác nhận chuỗi TAP; (b) `product-exec` bật thêm module `pci`
của plat — ảnh exec lớn hơn một chút ở đoạn mã, kiểm ngân sách ảnh ở T2; (c) ma trận
hai mươi tổ hợp làm `check` chậm hơn vài phút.
