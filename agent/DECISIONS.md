# DECISIONS — Các quyết định D2 còn hiệu lực

> **Lưu trữ toàn văn**: quyết định chi tiết từ `D-01..D-08`, `D2-01..D2-370` được bảo tồn bất biến tại
> tag Git **`docs-archive-2026-12`** (`git show docs-archive-2026-12:agent/DECISIONS.md`) và
> [`archive/DECISIONS-pre-D2-200.md`](archive/DECISIONS-pre-D2-200.md) (ghim bởi `K6-EVIDENCE-CURRENT.md`).
> Tệp này chỉ giữ **luật đang có hiệu lực** để agent tra cứu nhanh, tránh nhiễu lịch sử.

---

## 1. Luật nền bất biến (D2-01..D2-95)

- **D2-03**: Hồi quy ⇒ **revert trước**, điều tra sau.
- **D2-04 / D2-22**: Mọi thay đổi `spec/` (ABI/IDL) phải qua Agent 0 duyệt bằng dòng `APPROVED` trong `QUEUE.md`.
- **D2-05**: Mọi sửa lỗi logic phải có test / `.scn` **đỏ-trước** chứng minh lỗi trước khi vá.
- **D2-07**: Cấm retry để qua cổng; flake ghi `T-INFRA` kèm log.
- **D2-08 / D2-09**: Test kernel không nằm trong ảnh sản phẩm; trace luôn bật, không có cờ tắt.
- **D2-11**: Code và `docs/abi.md` sinh từ `spec/` (`vifast-gen`, `vifast-idl`) không sửa tay.
- **D2-17**: Danh sách đóng `unsafe`: `boot/`, `kernel/vifast-plat-*`, `user/runtime/`, `lib/vifast-sync/`, `lib/vifast-objmem/`. Cấm `cfg(target_arch)` trong `vifast-core` và `lib/`.
- **D2-21**: Phụ thuộc crate phải nằm trong allowlist giấy phép [`../deny.toml`](../deny.toml) (`check-licenses.py`).

## 2. Kỷ luật cổng, bằng chứng & vận hành (D2-108..D2-354)

- **D2-108..118 (OD-K6-5 / `verify-numbers.py`)**: 5 luật máy (1, 2, 3, 7, 8) kiểm số liệu trong `agent/reports/*.md` và `docs/guides/k6-*.md` — mọi số đo phải nằm trong khối `scope=<log>` trích nguyên văn từ log đã commit.
- **D2-230 (`check-filenames.py`)**: Tên tệp/thư mục tracked phải tương thích Windows/NTFS.
- **D2-235 / D2-245**: Số bước `check` và `gate --fast` chốt cứng trong `bin/lib/consts.sh` (fail-closed).
- **D2-241**: **Cấm GitHub Actions** (`.github/workflows/**`); mọi cổng chạy cục bộ trên máy đo.
- **D2-243 / D2-248**: Khoá độc quyền cấp máy đo `tools/measure-lock.sh`; hai lớp khoá T0/T1 vs T2/nightly.
- **D2-256**: Lịch vận hành theo khung giờ DeepSeek (giờ cao điểm chạy nặng cục bộ, thấp điểm/cuối tuần phát triển).
- **D2-259..323**: Kiến trúc 5 tầng sạch đã hoàn tất — bố cục phẳng (`v2/` = 0, `check-no-v2-prefix.py`), Lõi Kép `StaticStore`/`UntypedStore` (0 global `static`), 0 driver trong kernel (ratchet B1.1), 3 `Cargo.lock` đồng bộ (`check-lockfile-sync.py`), `user/` là workspace Cargo thật với `forbid(unsafe_code)` + R5 (`check-user-raw-bypass.py`).
- **D2-342 (`scope-matrix.sh`)**: Ma trận chọn tầng kiểm T0/T1/T2/nightly theo phạm vi tệp chạm.
- **D2-343..349 (K6R)**: Bằng chứng nightly nằm trong repo (`check-nightly-evidence.py`), bảng K6 kiểm máy (`check-k6-evidence.py`), baseline parity kiểm máy (`check-parity-baseline.py`), danh tính build `# build:` kiểm máy (`check-build-identity.py`, nợ P20).

## 3. Quyết định gần nhất (D2-364..D2-371)

- **D2-364 (`KT-726`)**: `PowerControl` dùng **SBI SRST** (`0x53525354`, đọc `sbiret` ở `a1`), bỏ leaf MMIO `sifive,test` (tránh chiếm `root[0]` scratch `ktest`).
- **D2-365 (`KT-727`)**: SMP đo tới 8 hart S-mode (`product-smp.sh`); U-mode trần 2 hart theo thiết kế `KT-473c`.
- **D2-366 / D2-367 / D2-368 (`KT-728..730`)**: UEFI boot tới shell thật trên `aarch64` AAVMF và `x86_64` OVMF; shell sản phẩm không chết khi hết ngân sách `yield`; nhận tài liệu kiến trúc Headless UI Gateway (`agent/JOURNAL/kien-truc-headless-ui-gateway.md`) vào kế hoạch.
- **D2-369 (`KT-731`)**: `spawn(path, argv)` 0-ABI (`proc_spawn.rs`, `SPAWN_BEGIN`/`SPAWN_REPLY`, `argv[0]=path` chỉ spawn, `spawn.sh` nối T2 id 108).
- **D2-370 (`KT-732`)**: Revert Q-11A hotplug PCIe khỏi `main` (QEMU 11.1.3 không lộ ECAM khi `device_add` + `pci_wire.rs` vượt 1.500 dòng); giữ nhánh `task/q11-hotplug`.
- **D2-371 (2026-12-13 — Người điều phối duyệt kế hoạch dọn tài liệu 4 tầng + Headless UI Gateway & vòng tiến hoá theo nhu cầu)**:
  1. **Dọn tài liệu 4 tầng ngữ cảnh**: lưu trữ nguyên trạng trước dọn tại tag **`docs-archive-2026-12`**; xoá tài liệu lịch sử/trùng lặp/log không ghim khỏi cây làm việc; giữ toàn bộ tập khoá luật (`AGENTS.md` §4) và tập ghim cổng (`numbers-policy`, `criteria`, `counters`, `K6-EVIDENCE-CURRENT`, `k6r02`, 3 lượt nightly ghim); thay bộ `docs/` v1 bằng `docs/README.md`, `docs/ROADMAP.md`, `docs/hien-trang/00..06`; tinh gọn `AGENTS.md`/`DECISIONS.md`/`QUEUE.md`/`BLOCKED.md` + bổ sung `agent/NOW.md` và `agent/DEMAND.md`; nối checker `tools/check-doc-links.py` (link gãy + ngân sách dòng Tầng 1) vào `vifast check`.
  2. **Kiến trúc Headless UI Gateway (pha G0→G5)**: tách lõi thành crate `no_std + alloc`, `forbid(unsafe_code)`, 0 phụ thuộc ngoài (`lib/vifast-ui-proto`, `lib/vifast-gateway-core`) dùng chung giữa chế độ **hosted** (`tools/vifast-uigw` — lặp tính bằng giây với Web UI DOM thuần + Agent CLI) và service U-mode trong ViFastOs (`user/uigw`, pha G1 qua khung COBS/serial). Protocol UI thuộc user-space, **không** đưa vào `spec/abi.toml`.
  3. **Vòng phát triển kéo theo nhu cầu (Demand-Driven)**: thay đổi tính năng mới ở `kernel/` phải có phiếu `DM-xx` kèm test đỏ-trước trong `agent/DEMAND.md`; tạm dừng Track Q (như `KT-732` hotplug) khi chưa có nhu cầu. Commit chỉ chạm Headless UI Gateway lặp bằng T0/T1 và gom T2 khi tích hợp; không nới bất kỳ luật nào của `AGENTS.md` §4/§6.1.

## 4. Tái cấu trúc 2026-12-15 — bỏ v1/v2, gọn tài liệu, nhanh vòng lặp (D2-372..)

- **D2-372 (2026-12-15 — Người dùng cấp quyền Agent 0: "chưa phát hành gì nên có thể tái cấu trúc")**:
  1. **Bỏ `docs/v1/` và `docs/v2/` khỏi cây**: repo chưa phát hành — không còn hai thế hệ v1/v2.
     Hai kho này **chỉ** là lịch sử; nội dung còn giá trị đã chắt vào `docs/hien-trang/`, `docs/guides/`
     và `spec/`. Lịch sử vẫn đọc được ở tag `v1-archive` / `docs-archive-2026-12`.
  2. **Bỏ luật cấm-sửa-v1** (`AGENTS.md` §4.7) và mọi tiêu chí/thuộc tính trỏ `docs/v1|v2` trong
     `test/rules/criteria.toml`, `test/rules/selfbreak.sh`, `tools/verify-numbers.py`,
     `tools/doc-inventory.py`, `tools/mutants.py`.
  3. **`spec/v1-parity.toml` giữ nguyên tên + nội dung** (416 dòng, 28 lệnh shell là tiêu chí K6 đang
     dùng bởi `test/parity/run.sh`); chỉ **bỏ phần dẫn nguồn `docs/v1/...`** không còn tồn tại — nguồn
     thay thế là chính `spec/` + log parity.
  4. **Tài liệu cũ chắt lọc trước khi bỏ**; không bỏ tệp nào còn được **một cổng** đọc.
  5. **Tối ưu vòng lặp kiểm thử** trong khuôn §4.4: không nới ngưỡng, không bỏ ca, không retry; chỉ
     gộp bước trùng, đặt song song nơi tài nguyên cho phép, và bỏ bước đã bị bước khác chứng minh.

## 5. Kế hoạch OS cơ bản có giao diện (`D2-373`..)

- **D2-373 (2026-12-15 — Người dùng uỷ quyền tự quyết định kế hoạch thực thi hệ điều hành cơ bản có giao diện cho agent khác thực thi)**:
  1. **Phê chuẩn lộ trình 3 chặng `U1 → U2 → U3`** (`KT-819..KT-831`, đặc tả chi tiết tại [`../docs/KE-HOACH-OS-CO-BAN-GIAO-DIEN.md`](../docs/KE-HOACH-OS-CO-BAN-GIAO-DIEN.md)):
     - **U1 (`KT-820..KT-824`)**: ưu tiên làm ngay để dùng được OS cơ bản qua Web Desktop trên đĩa bền (`./bin/vifast ui os`) với **0 dòng `kernel/`, 0 dòng `spec/`** (lặp T0/T1, gom 1 T2 tại `KT-824`, `NIGHTLY=reuse-ok`).
     - **U2 (`KT-740` M2/M3, `KT-825..KT-827`, `KT-741`, `KT-742`)**: mở `DM-02`, `DM-13`, `DM-14` và khép `DM-11` trên `fssrv` để OS chạy đa tiến trình dài hạn.
     - **U3 (`KT-828..KT-831`)**: giao diện đồ hoạ native tương tác (`product-desktop`, `./bin/vifast ui desktop`) dùng chung `vifast-ui-proto` giữa màn hình QEMU + Web + Agent.
  2. **Bảo toàn tuyệt đối profile Mission (`StaticStore`)**: mọi mở rộng `MAX_PROCS` (`DM-02`), pool `spawn` (`DM-13`) và ảnh `product-desktop` chỉ áp dụng trên **`profile-general`**; 0 nới hằng Mission (`AGENTS.md` §4.4).
  3. **Giữ khoá `spec/` (`D2-04`, `D2-22`)**: gói `KT-819..KT-831` đi theo đường **0-ABI**; nếu phát sinh nhu cầu sửa `spec/protocols/term.vidl` (`DM-04`) hoặc `fs.vidl` (`DM-06`) thì chỉ mở khi có test đỏ-trước và duyệt riêng.
  4. **Kỷ luật gom cổng (`D2-342`, `D2-371`)**: cụm kernel U2 chạy kiểm hẹp khi phát triển rồi gom **1 lượt T2 `--no-cache` + 1 lượt `nightly --core`** sau khi hợp nhất (`KT-827`).

## 6. Chốt U3/U4 và audit hash-chain (`D2-374`..)

- **D2-374 (2026-12-17 — kế hoạch kỹ thuật `KT-831`/`KT-742`, ghi lại khi chốt sổ 2026-12-18)**: chấp nhận kế hoạch `agent/JOURNAL/ke-hoach-kt831-kt742-20261217.md` (agy conversation `856b80d6-afdd-476b-8a15-5b882062ec1d`): `KT-831` không bật lại snapshot timer, dùng `Upsert` gom lô + `Snapshot` theo yêu cầu, tái dùng scratch buffer; gỡ miễn trừ writer-lease cho `Actor::Local` (vi phạm G4), `Local` phải `RequestWrite`, chỉ `Local` được duyệt `Confirm`; `KT-742` không sửa `spec/fs.vidl`, framing crash-safe `[magic][ver][len][seq][payload][crc32]` + write-before-ack + phục hồi torn-write.
- **D2-375 (2026-12-18 — Agent 0: chấp nhận `KT-847` hash-chain audit)**: hợp nhất nhánh `wip/kt-847` vào `main` ở `56b26bc8`; chấp nhận định dạng audit bền có **hash-chain SHA-256** (`FLAG_HASH_CHAIN = 0x02`, `h_i = SHA256("vifast-audit-chain-v1" || prev_hash || header16 || payload)`, `GENESIS = [0u8;32]`), tương thích ngược với bản ghi legacy (không nối chuỗi); `recover` phân biệt torn-tail ở EOF với tamper giữa tệp (`corrupt`), `FsSrvAuditStore` trả `AuditStoreError::Tamper` khi mở chuỗi đã hỏng và không ghi tiếp; `/audit.log` vẫn ẩn khỏi panel Files và bị từ chối mọi thao tác đọc/ghi/xoá từ UI/Agent (giữ ranh giới bảo mật `KT-742`/`KT-835`). Giới hạn trung thực: **không** phát hiện cắt đuôi (truncate tail) khi không có head tin cậy bên ngoài; bản ghi legacy không nối chuỗi; `audit.log` tăng ~32 B/bản ghi. Bằng chứng của nhánh (T2 107/107 `@56d0b5ae`, nightly core 3/3 `@fa56a329`, soak 7/7 `@65198e6e`, `inputs=c2eb7d59d6dfabc5`, `dirty=0`) được **tái dùng** sau hợp nhất vì cây mã không đổi kể từ `56d0b5ae` (chỉ thêm tài liệu/evidence, `inputs=` giữ nguyên; §6.3). Không cần Demand Ticket mới: `DM-11` đã bao trùm audit bền.
- **D2-376 (2026-12-18 — Agent 0: kế hoạch đợt U4 "Desktop dùng được bằng chuột & phím")**: phê chuẩn kế hoạch `agent/JOURNAL/ke-hoach-u4-20261218.md` (agy conversation `05541526-0295-45a4-a1c7-a170b59a71f3`) với thứ tự `KT-835b` (harness 2-boot xoá) → `KT-841a` (Ctrl-C, 0-spec) → `KT-840` (chuột `virtio-tablet`, 0-spec) → `KT-842` (Editor + clipboard, buffer cố định) → `KT-843` (generation counter `fssrv`); `KT-841b` (`Resize` `term.vidl`) hoãn. Cụ thể:
  1. **Đường 0-spec cho `KT-840`/`KT-841a`**: không tạo `spec/protocols/input.vidl` (driver input nhúng trong `termsrv_desktop.elf`, kiểu `PointerEvent`/`PointerState` nằm trong `lib/vifast-virtio`), Ctrl-C xử lý ở `user/programs/shell.rs` với byte `0x03` sẵn có của `term.vidl`; chỉ chạm `kernel/` ở rig cap `proc_termsrv.rs` + `build_desktop.rs` trên `product-desktop`/`profile-general` (0 đổi `spec/`, 0 đổi byte Mission).
  2. **Chưa duyệt `spec/` nào trong đợt này**: `KT-843` chỉ được thêm 1 method chỉ đọc append-only vào cuối `spec/protocols/fs.vidl` (giữ `version 1`, 10 method id 0..9 và mọi bố cục hiện có; xác nhận `gen_idl.py` chấp nhận `u64` trước khi ký) sau khi có test đỏ-trước `DM-06` và dòng `APPROVED <ngày> Agent 0` riêng trong `QUEUE.md`; `KT-841b` cần dòng `APPROVED` riêng cho `term.vidl` và test đỏ-trước từ Web UI/maximize.
  3. **Bảo toàn ngân sách**: không nới `rt_heap_64k` (64 KiB), `MAX_INIT_PAGES = 96`, `MAX_PROCS = 12`; `KT-842` dùng buffer cố định và **dừng** khi heap > 56 KiB hoặc chạm `MAX_INIT_PAGES=96` (tiêu chí dừng `[TK]`, không phải số đo); `KT-843` không làm `/audit.log` kích vòng reload UI.
  4. **Demand Ticket**: kích hoạt `DM-15` cho `KT-840` (0 chạm `spec/`, test đỏ-trước click chuột QEMU); `DM-04` giữ theo dõi (Ctrl-C `KT-841a` 0-spec; còn `Resize` `KT-841b`); `DM-06` chuyển kích hoạt ở `KT-843` sau `KT-842`; `DM-11` DONE (gồm `KT-742` + `KT-847`).
  5. **Cổng**: `KT-835b` + `KT-841a` gom 1 lượt T2; `KT-840` bắt buộc T2 ngay sau khi xong (chạm `proc_termsrv.rs`/`build_desktop.rs`); `KT-842` T1 lặp rồi gom; `KT-843` chốt U4 bằng T2 + `nightly --core` + `nightly --soak`; tái dùng bằng chứng chỉ khi `inputs=` không đổi.
  6. **`DM-08` chưa đổi công thức** `inputs=`/`kernel-inputs=` trong U4 (giữ khả năng đối chiếu chuỗi bằng chứng hiện có), tách commit hạ tầng riêng sau; **không tạo** tài liệu `docs/KE-HOACH-U4-U6.md` mới (cập nhật `docs/ROADMAP.md` + journal).
- **D2-377 (2026-12-18 — Agent 0: chấp nhận `KT-840` — renderer thường trú 0-heap + chuột `virtio-tablet`)**: chấp nhận phạm vi mở rộng của `KT-840` sau khi thấy `render_desktop_full()` chưa từng được gọi và renderer host cấp phát mỗi khung: (1) **màn hình guest** `product-desktop` là desktop 3 panel thật qua `gpusrv::render::render_desktop_static` (**0 cấp phát/khung**; `ClipBuf` stack, `NodeView` mượn `TreeStore` qua `TreeStore::iter()`/`GuestDesktop::tree()`) cùng `hit_test`/`UiHit` dùng chung hình học với `render_desktop` (test so từng byte static↔reference; thêm control phải cập nhật cả ba); (2) **cây `uigw` 3 panel**: `Window("Terminal")` bọc Terminal, Window Files/Processes; Window Processes **để rỗng** — 2 mục demo `shell`/`termsrv` bị bỏ vì làm cây ≥9 nút ⇒ đệm gateway phình +8192 B (ready 15200→23392, desktop-sync steady 59006 > 56 KiB), giữ heap desktop-sync steady **50814/65536** (< 56 KiB cho `KT-842`); (3) **chuột** `virtio-tablet` 0-spec: `PointerState`/`PointerEvent` ở `lib/vifast-virtio::input`, thiết bị input thứ 2 trong `termsrv_desktop.elf` chỉ `product-desktop`; kernel `PciPolicy.skip` chọn function khớp thứ `skip+1` (class tablet QEMU `09:80` ⇒ `find_other` so lớp `0x09`), BAR tablet gán **trong cùng leaf Input + 64 KiB** (dùng lại Frame 2 MiB slot 40, 0 leaf/mapping mới) + Frame DMA 4 KiB ô 44; thiếu tablet ⇒ fail-soft `tablet=0`, desktop vẫn chạy; (4) **harness**: `desktop_ppm.py` (chấm ảnh PPM bảng màu UI đóng + dialog `--confirm`) và `desktop-mouse.sh` (QMP `input-send-event`, click mục/panel/Confirm, ca âm vắng tablet) — thêm bước T2-only **68** `QEMU desktop mouse`, T2 = **108** bước; (5) **bằng chứng**: T2 **108/108 `@c38ee33d`** (1120507 ms, `build-inputs=6849f9175532e4cd`, `kernel-inputs=e35dbd61a59f9645`, `dirty=0`), `desktop.sh` 15/15, `desktop-mouse.sh` 15/15, `desktop-sync.sh` 16/16, `audit-persist.sh` 10/10, host tests 16/16+40/40+46+14/14+15/15+31/31; đỏ-trước trên ảnh `63594184` (mouse 15/15 đỏ; `desktop_ppm.py` đỏ) + tiêm lỗi `skip`; ghi nhận nợ hạ tầng race ảnh `kernel/target` giữa các làn T2 (lượt đầu FAIL `desktop sync`, log giữ, chạy lại 1 lần PASS theo D2-07) và nợ Processes rỗng.

- **D2-378 (2026-12-18 — Agent 0: chấp nhận `KT-835b`/`KT-841a`/`KT-842`/`KT-843`; đóng khung U4 trừ `KT-841b`)**: chấp nhận kết quả đợt U4 trên `main` `1fb96a5f`:
  1. **`KT-835b`** (harness 2-boot xoá bền Files thật): merge `e4dc7e6b`; `desktop-delete-persist.sh` **18/18** (đỏ-trước 4/18 trên ảnh trước KT-835 `75639612`); T2 bước 111 `39161 ms`.
  2. **`KT-841a`** (Ctrl-C `0x03` huỷ dòng `shell_termsrv`, 0-spec): merge `2fd03aaa`; host test đỏ-trước → xanh; `shell-ctrlc.sh` **6/6**; T2 bước 112 `36430 ms` + selftest bước 113; **không làm** vế kill con foreground (đổi contract `wait` — cần ticket riêng); nhánh Mission không đổi.
  3. **`KT-842`** (Editor 512 B + Clipboard 256 B, 0-spec/0-kernel): merge `afbf0315`; Agent `save` qua `pending_confirm` (Policy `save` có sẵn), chặn `audit.log` mọi đường; heap editor `19784/65536` (10 chu kỳ mở/lưu `19784→19784`, **0 B**), desktop-sync steady `50814/65536`; harness `editor.sh` dùng phím QMP (`lib/qmp-key.py`) sau khi lộ 2 lỗi harness (mất phím khi dồn lô/HMP giữ phím ~100 ms; 10 chu kỳ chậm > TTL lease 15 s); T2 bước 114 `65582 ms`. Giới hạn: Editor append + backspace (chưa con trỏ/selection dải), tệp >512 B từ chối mở, Local save không tạo audit entry.
  4. **`KT-843` (`DM-06`)**: `APPROVED` lúc `5f75ffc2` sau test đỏ-trước `fs-watch.sh` **4/10 đỏ** (`1cc49322`) và xác nhận `gen_idl.py` trả `u64`; append đúng 1 method chỉ đọc `method generation` (`returns u64`, id 10) cuối `spec/protocols/fs.vidl` (version 1, 10 method cũ nguyên văn); `FsServer::root_gen` tăng sau đột biến thành công trừ `/audit.log`; legacy `OP_*` bump ở `fs_qemu::Svc::request`; `termsrv` poll 5 tick = 500 ms `[TK]`, hoãn 5 tick sau phím; harness `fs-watch.sh` **10/10** xanh; T2 bước 115 `49844 ms`. **Chốt U4 bằng `nightly --core` + `nightly --soak`**: `nightly --core` PASS 3/3 `@82eda38a` `nightly-20261218-063758-82eda38a` (L1 557 s, Miri 753 s, đột biến 2851 s; dirty=0) + `nightly --soak` PASS 7/7 `@03b4b7f6` `nightly-20261218-074746-03b4b7f6` (165/351/505/500 s + 8/7/8 s; dirty=0; inputs=`2f2cdc30a2a45984`).
  5. **Sửa lỗi kèm**: `hub --desktop-relay` chỉ khớp `/ws` nên Web UI (`/ws?role=local`) bị đóng `1006` — vá `path_only` + unit test (`a3238a03`); `check-test-teeth` `let _ = readdir(…)` ở test `fssrv` — kiểm `ok_value` thay vì nuốt.
  6. **Hạ tầng cổng**: lượt T2 đầu trên `1fb96a5f` FAIL ở bước có sẵn `QEMU RTC + date (KT-723)` (boot-b thiếu dòng `# shell: date …` — flake, chạy riêng bước 103 PASS `16001 ms`); chạy lại **1 lượt** theo D2-07 ⇒ **PASS 113/113** (wall 1367228 ms, `build-inputs=2f2cdc30a2a45984`, `kernel-inputs=4309218872f78066`, `dirty=0`). Ghi nợ T-INFRA: RTC harness flaky dưới tải T2 (log `/tmp/kt84-t2.out` đỏ, `/tmp/kt84-t2b.out` xanh).
  7. **Chưa làm / nợ**: `KT-841b` (`Resize`, cần `APPROVED` riêng `term.vidl`); Web panel Files semantic qua relay chưa có item (relay hiện đồng bộ terminal; nợ KT-831/U5); Processes rỗng; chuột phải/cuộn/kéo; race ảnh `kernel/target` giữa làn T2 (các bước mới đã dùng target-task riêng); `DM-08` giữ nguyên công thức; dọn worktree tạm.

- **D2-379 (2026-12-18 — Agent 0: phê chuẩn kế hoạch U5 "Mạng OS tự chủ", duyệt append `term.vidl`/`socket.vidl`)**: trên cơ sở kế hoạch `agent/JOURNAL/u5-ke-hoach-20261218.md` (agy `bbab2db7-5420-42c3-b0a8-1727f4a09705`, lead đối chiếu trên cây):
  1. **Phê chuẩn append-only** (điều kiện: test đỏ-trước đã commit trước khi sửa spec; `./bin/vifast-idl gen` + `--check` xanh): `spec/protocols/term.vidl` thêm đúng 2 method `resize(cols u32, rows u32)->u32`, `get_size()->u64` (`KT-841b`, `DM-04`; giữ `term version 1` + method 0..1); `spec/protocols/socket.vidl` thêm đúng 2 method `listen(handle u32, port u32, backlog u32)->u32`, `accept(handle u32)->u32` (`KT-844b`, `DM-07`; giữ `socket version 1` + method 0..5). **Đính chính**: spec mạng là `socket.vidl`, nhật ký 2026-12-17 ghi `net.vidl`; không có `net.vidl`. `get_size` **không tham số** (vifast-idl hỗ trợ method 0 tham số + `returns u64` như `method generation`, `KT-843`); trùng cổng listen dùng `Busy (14)` (không có `AlreadyExists`).
  2. **Ranh giới bộ nhớ `KT-841b`**: `gpusrv` giữ lưới tĩnh 80×24 (`12.800 B` trên stack); **không** lưới động/heap; `(cols, rows)` do `termsrv` làm authority + Gateway/Web UI; native hiển thị tối đa 80×24 (clip/an toàn).
  3. **Tách task ≤ 3 h** (`AGENTS.md §7`): `KT-844` → `KT-844a` (TCP passive-open `lib/vifast-net`, 0-spec) + `KT-844b` (spec+netsrv+QEMU, `APPROVED`); `KT-846` → `KT-846a` (WS codec `no_std` 0-alloc + tách `Remote(id)`/`Agent(id)`, 0-spec) + `KT-846b` (WS server trong guest, T2+nightly+soak). Cổng Go/No-Go `KT-846b` lúc **16:30 UTC**; đóng băng code **22:00 UTC**; chuỗi cuối `check` → `T2` → `nightly --core` → `nightly --soak` → sổ (22:00–01:00 UTC, hạn 10:00 JST).
  4. **`KT-848` giữ ở U6, không mở**: trên cây không có log máy x86 K5′ (`agent/BLOCKED.md` N1 chờ K5′); không bịa số đo.
  5. **Giá trị tối thiểu U5**: `KT-845` + `KT-844a`/`KT-844b` + `KT-841b` (+ `KT-846a` song song); `KT-846b` chỉ mở nếu `KT-844b` xong + T1 xanh trước 16:30 UTC; không có `APPROVED` nào khác cho `spec/`/kernel trong đêm.
  6. **Giờ cao điểm/thấp điểm (`D2-256`)**: cao điểm còn lại `≤ 10:00 UTC` chỉ chốt sổ + worktree; dev 4 sub-agent song song ở thấp điểm `10:00–22:00 UTC`; cổng/nigthly chạy yên máy; ghi `T-INFRA` cho flake (T2 lại `@dc5a6caf` FAIL 3 bước QEMU do race ảnh `kernel/target`/tải — mã neo `@1fb96a5f` PASS, inputs y hệt `2f2cdc30a2a45984`).

