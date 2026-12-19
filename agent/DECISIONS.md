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
  1. **Phê chuẩn lộ trình 3 chặng `U1 → U2 → U3`** (`KT-819..KT-831`, đã DONE; bản chắt lọc tại [`../docs/hien-trang/08-lich-su-u1-u3.md`](../docs/hien-trang/08-lich-su-u1-u3.md), toàn văn kế hoạch ở tag `docs-archive-2026-12-18`):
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
- **D2-380 (2026-12-18 — Agent 0: actor mạng & `Local`; phạm vi `KT-846a`/`KT-846b`)**: giữ **hosted loopback = `Local`** như console dev mô phỏng (toàn bộ ~50 test hosted/CLI dựa vào; non-loopback vẫn từ chối `Local`); **relay (`desktop_relay_cli`) chỉ nhận `/ws?role=remote|agent&id=<u32>`**, `role=local`/role lạ/thiếu id bị **HTTP 403 trước upgrade**; Web UI bỏ option Local (mặc định `remote&id=1`). Guest hiện chỉ có **một** `remote_client` `Agent(1)` (relay đổ chung serial) nên tách `Remote(id)`/`Agent(id)` thật trong guest + nhiều WS client thuộc **`KT-846b`** (WS/multiplex trong guest qua socket.vidl); `KT-846a` làm codec `vifast-net::ws`, role gate relay/hosted, gateway tests và harness ghi đúng giới hạn (1 TAP SKIP). Relay watchdog 15 s/`ReleaseWrite` của `KT-845` là **lưới an toàn tạm** cho tới `KT-846b`. Hosted Web UI dùng chung không còn Local (dùng CLI/WS loopback nếu cần); nếu muốn UI hosted có Local cần index riêng (nợ).
- **D2-381 (2026-12-18 — Agent 0: workaround nhịp `term-resize` 120 ms; mở `DM-17`)**: chấp nhận driver `test/boot/lib/term_resize.js` của `KT-841b` giãn tuần tự **120 ms/action** (giữ nguyên cửa sổ rate/lease, 5 đợt × 24, heap 0 tăng) để tránh lỗi kernel preemption phát hiện khi burst unpaced (timer cắt U-mode; `fault Execute scause=0xc sepc=0x400049d4 src=u-mode` — return sau `SYS_YIELD` của `netsrv` dưới VSpace không map nó; red-first unpaced còn trong lịch sử `4b26a9a3`, log `/tmp/kt841b-red-qemu`). **Không** giảm kỳ vọng/accept; đây là workaround có ghi nợ, **mở `DM-17`** để sửa context switch/preemption + test đỏ-trước trước khi bỏ pacing. Không nới heap/stack/`MAX_INIT_PAGES`; các harness phải dưới ngưỡng (`desktop-sync` <60000, `guest-ws-direct` <60000).**
- **D2-382 (2026-12-18 — Agent 0: T2 lượt 1 sau U5 FAIL 3 bước; mở `KT-849`)**: T2 trên `2bdadae2` đạt 115/118, FAIL `editor` (8/15 — mất phím sau Ctrl+S khi tải, files refresh chen giữa), `desktop-mouse` (14/15 — ca âm vắng tablet không echo), `desktop-actor-roles` (hub serial `Connection refused` do QEMU chưa listen). **Không** xếp cả 3 là T-INFRA thuần; mở **`KT-849`** (0-spec, 0-kernel, 2 sub-agent song song): (a) sửa poll fairness/input drop ở `termsrv_qemu` (giữ KT-843/term-resize/Editor), (b) `retry start_hub` cho mọi harness relay, (c) readiness cho `boot_no_tablet` của desktop-mouse. Không nới ngưỡng/accept, không sửa kỳ vọng; sau khi merge phải chạy lại T2 + nightly core + soak. Các bước mới 116 lease OK (57982 ms), 118 net-listen OK (28251 ms), 119 guest-ws-direct OK (47205 ms), 120 term-resize OK (126009 ms); 117 actor-roles đỏ do race harness.
- **D2-383 (2026-12-18/19 — Agent 0: U5 DONE sớm; `KT-849`; nhận nhánh dọn tài liệu; mở U5.2)**: U5 chốt trên `f794143f`: T2 118/118 + `nightly --core` + `nightly --soak` xanh; `KT-849` (2 nhánh + socket fix) tiêu thụ 3 cửa sổ đỏ T2 lượt 1, gồm gốc thật `monitor.${PID}.sock` dài 107 B > giới hạn 104 B khi T2 chạy `$LOGDIR` tạm (sửa đường ngắn `$TMPDIR/kt<id>-$$.sock` cho 7 harness); 5 bước QEMU mới (116–120) chuyển sang làn `sau` độc quyền, T2 giữ 118 bước. Nhận nhánh `docs/don-tai-lieu-2026-12-18` (3d085a19): dọn 1.206 tệp cũ khỏi cây, lưu lịch sử bằng tag `docs-archive-2026-12-18` tại `2bdadae2`; cập nhật lại STATE/NOW/QUEUE sổ U5 + KT-849. Mở **U5.2** (`KT-850` DM-17 kernel preemption, `KT-851` netsrv đa listener, `KT-852` nợ nhỏ 503/build.rs/uigw-desktop/socket): 3 sub-agent song song, hạn chốt merge **20:15 UTC**, sau đó `check` → T2 → nightly core → soak → sổ trước **00:45 UTC**; task chưa chắc thì không merge. Busy-poll tách thành **DM-18** (đề xuất ABI, phiên sau). 0 thay đổi `spec/` mới.
- **D2-384 (2026-12-19 — Agent 0: U5.2 DONE; đóng `DM-17`; chấp nhận `KT-850`/`KT-851`/`KT-852`; bỏ workaround `D2-381`)**: chốt U5.2 trên mã `f62fe6c7` (đo trên `0020f5d3`): T2 **118/118** (wall 1594500 ms; `build-inputs=c34cd7bb474f8477`, `kernel-inputs=228c9e66b9a25540`, dirty=0), `nightly --core` **3/3** (L1 560 s, Miri 764 s, đột biến 2858 s), `nightly --soak` **7/7** (170/358/503/502 s + 8/7/8 s), `check` PASS.
  1. **`KT-850` (`DM-17`)**: merge `f62fe6c7`; nguyên nhân gốc: timer cắt lượt chủ rồi `switch_to` tác vụ kế chạy ngay trong `run_task` của chủ; tác vụ kế dừng ⇒ chủ nhận stop/frame lệch VSpace (`Task.tf` lệch, fault `Execute` 0x400049d4) và resume thiếu `apply_ipc_return` (`# term: reply err errors=1`). Sửa `OWNER` chủ lượt + park stop/frame + `apply_ipc_return` khi resume + khe preempt không trùng; gỡ workaround **`D2-381`** — `term-resize.sh` unpaced mặc định (5×24, nghỉ đợt 12,5 s theo cửa sổ rate thật 12 s `Policy::new(120)`, không nới ngưỡng); T2 bước 120 unpaced 97980 ms 9/9; đỏ-trước 3/9 (`/tmp/kt850/repro1`), unpaced 8/8 (z1–z3 ảnh sạch `0c5f00ae`).
  2. **`KT-851`**: merge `016325b6`; netsrv đa listener `MAX_LISTENERS=2` + `TcpStore` 2 ô lớn/2 dự phòng, giữ `MAX_SESSIONS=4`, shell `listen [port2]`, `net-listen.sh` 15 TAP; host 55/55, vifast-net 180/180.
  3. **`KT-852`**: merge `feca3ef0`; conn thứ 4 trong hàng `accept` nhận HTTP 503 + FIN (`MAX_SESSIONS=4` giữ, 503 ở `user/netsrv`, 0 heap desktop thêm), +1 WATCH `generated_socket.rs`, `uigw-desktop` retry hub, `hardening-max` socket ngắn; guest-ws-direct 12/12 (ca 10 đòi 503), netsrv host 58/58.
  4. **Nợ còn**: `DM-18` busy-poll/ABI timeout; netsrv tối đa 2 listener, accept queue 2, thiếu RTO server-side; race hẹp 503 khi client rời cùng lúc; `kernel/vifast-kbuild/src/identity.rs` watch đường thiếu tiền tố `kernel/` (build.rs chạy lại mỗi lượt); `proc_rt.rs` 1474/1500 dòng; entry REG cũ nếu ObjId tái dùng trước `register`; `DM-08`; K6 `N1`/`N3`; `KT-848` (K5′).
  5. **Tài liệu**: nhánh `docs/don-tai-lieu-2026-12-18` (3d085a19) hợp nhất ở `2689efa8`; tag `docs-archive-2026-12-18` → `2bdadae2`; không đổi `inputs`.
- **D2-385 (2026-12-19 — Agent 0: mở U5.3 trong quãng thấp điểm còn lại — `KT-853`/`KT-854`)**: sau U5.2 (`D2-384`, 20:40 UTC) còn ~4 giờ thấp điểm tới hạn **01:00 UTC 2026-12-19**; mở 2 task nhỏ 0-spec/0-kernel-runtime: (1) **`KT-853`** đóng race 503 — conn thứ 4 đã bị từ chối không được `accept` vào ô vừa trống (user/lib); (2) **`KT-854`** sửa `identity_watch_paths` thiếu tiền tố `kernel/` làm build script kernel chạy lại mỗi lượt (kernel build tooling). 2 sub-agent song song, test đỏ-trước; **chốt merge 21:45 UTC**; chỉ merge xanh; sau đó lead chạy lại `check` → T2 → nightly core → soak → sổ trước **00:45 UTC**. Không chạm `spec/`, không nới ngưỡng, không thêm bước cổng; task chưa xanh ⇒ không merge, giữ U5.2 green.
- **D2-386 (2026-12-19 — Agent 0: U5.3 DONE — `KT-853`/`KT-854`; đóng nợ race 503 + identity watch)**: chốt U5.3 trên mã `35881251` (đo trên `f8198e48`): T2 **118/118** (wall 1505937 ms; `build-inputs=53d407b6d3d09049`, `kernel-inputs=c37ddea24202d736`, dirty=0), `nightly --core` **3/3** (L1 564 s, Miri 773 s, đột biến 2898 s), `nightly --soak` **7/7** (nightly-20261218-223116-5b797923; 167/364/500/501 s + 9/7/8 s), `check` PASS 181080 ms.
  1. **`KT-853`**: merge `35881251`; `ServerConn.rejected` + `mark_rejected()`; `TcpServer::accept` bỏ conn đã reject 503 (FIFO conn hợp lệ, 0 heap thêm, `MAX_SESSIONS=4`/`MAX_LISTENERS=2` giữ); đỏ-trước 2 ca listen → netsrv 60/60, vifast-net 180/180, guest-ws 12/12, net-listen 15/15.
  2. **`KT-854`**: merge `a24876d2`; `identity_watch_paths` watch đúng `kernel/vifast-kbin-<arch>` thay vì `<repo>/vifast-kbin-<arch>` không tồn tại; test host 3 arch; trước 2 lượt đều `Compiling`, sau lượt 2 0 `Compiling` (0.03 s), touch vẫn rebuild; `inputs` `c34cd7bb474f8477` → `280531f8753fef87`.
  3. **Nợ còn**: `DM-18` busy-poll/ABI timeout (kế hoạch đề xuất `agent/JOURNAL/dm18-ke-hoach-20261219.md`); RTO server-side; 2 listener/accept queue 2; `proc_rt.rs` 1474/1500; entry REG cũ; `DM-08`; K6 `N1`/`N3`; `KT-848` (K5′).
  4. **Kết thúc đợt**: U5/U5.2/U5.3 DONE; không còn task READY/REVIEW; `KT-732` là task duy nhất BLOCKED.
- **D2-387 (2026-12-19 — Agent 0, người dùng uỷ quyền trực tiếp: chốt kế hoạch v0.1 "Agent-Native OS dùng được")**:
  1. **Sản phẩm**: v0.1 là bản dùng được cho một người dùng trên QEMU, có Web + Native + Agent trên cùng cây
     ngữ nghĩa, an toàn để giao việc cho Agent, có app SDK tối thiểu (Rust + Elm-style) và tái lập sau reboot;
     **không** phải bản production hay bản thay thế desktop phổ thông. Kế hoạch chi tiết:
     [`agent/JOURNAL/v0.1-ke-hoach-20261219.md`](JOURNAL/v0.1-ke-hoach-20261219.md); tóm tắt ở `docs/ROADMAP.md` §3g.
  2. **Phạm vi/anti-scope**: loại game/canvas, 3D/audio/USB/PCIe hotplug, hardware K5′, multiuser/installer/OTA,
     mobile native, TLS trong guest, ViScript runtime trong guest; kernel chỉ mở `DM-18` (xem `D2-389`). Ảnh tham chiếu
     mặc định `product-desktop` (Local native + Web guest-direct + Agent); `KT-855` chốt lần cuối, không duy trì hai đường sản phẩm.
     `ui os` + host hub/serial chỉ còn đường dev/legacy; Local seat là nơi duy nhất duyệt pairing/Confirm.
  3. **Kiến trúc**: app runtime hybrid (gateway gọn, app ngoài chạy process riêng, subtree scoped); allocator
     freelist/coalescing làm spike trước; `AppBackend` in-process chỉ cho hệ thống, `Gateway::ingest` mở patch có scope
     cho app ngoài; Web renderer tổng quát theo role/action; NodeId ổn định + keyed diff trong SDK. App-bridge nếu cần
     `.vidl` mới phải trình `APPROVED` riêng; nếu user-space vẫn phải có ADR + test.
  4. **Tin cậy**: pairing qua Local, bearer token guest (hash/scope/hạn/thu hồi), Actor từ token không từ query; một cổng
     policy cho mọi action ghi; audit đầy đủ (Local save, resize accepted) + head/checkpoint ngoài + verifier; TLS edge
     ở host cho dev preview, guest vẫn enforce token/policy; mặc định loopback, không mở non-loopback khi chưa xanh.
  5. **Lộ trình**: tính theo **mốc** (không dùng lịch/tuần/ước lượng thời gian) — nền tảng/guest-direct, tin cậy/app bridge,
     SDK/hoàn thiện/phát hành; tại thời điểm này 22 task `KT-855..KT-876` (7 READY, 15 BLOCKED, phụ thuộc theo bảng), được
     điều chỉnh bổ sung tại `D2-390`; mỗi task ≤3 h là trần kích thước, không phải lịch. Go/No-Go từng mốc; không nới
     cổng/ngưỡng; mọi thay đổi `spec/` cần `APPROVED`; kernel ngoài DM-18 theo Demand Ticket.
  6. **Phát hành**: tag annotated `v0.1.0` sau cổng cuối trên cây sạch (check, T2 118/118, nightly core 3/3, soak 7/7);
     kèm quickstart/app SDK/security model/limits/checksum; mọi số đo trích log; không che giới hạn.
  7. **Ghi nhận**: thay đổi kỳ này chỉ là kế hoạch + sổ + tài liệu (0 code, 0 `spec/`, 0 kernel).
- **D2-388 (2026-12-19 — Agent 0: ngôn ngữ app v0.1 — Rust-first + mô hình Elm; ViScript ngoài v0.1)**:
  1. App first-party/SDK v0.1 viết bằng Rust `no_std` + `alloc`; Elm-style chỉ là mô hình `State/Msg/update/view` +
     keyed diff trong SDK Rust, không phải compiler Elm, không thêm VM/ngôn ngữ mới trong guest.
  2. ViScript không nằm trong phạm vi v0.1, không phải điều kiện phát hành; có thể dùng phía host như automation/agent
     client nếu tiện, 0 byte guest RAM. Sau `v0.1.0`, `KT-876` làm Go/No-Go trên tiêu chí: API/bridge v0.1 ổn định,
     ViScript có đường `no_std`/WASI phù hợp, lọt heap/trang sau đo, qua allowlist; nếu go mới mở Demand Ticket riêng.
  3. Protocol UI/app-bridge giữ **trung lập ngôn ngữ** (không kiểu Rust, không giả định app luôn là Rust); ViScript sau này
     có thể cài cùng mô hình trên protocol mà không phải viết lại lõi.
- **D2-389 (2026-12-19 — Agent 0: duyệt hướng ABI/kernel cho `DM-18` idle; mở `KT-856`)**:
  1. Chấp thuận mở dải syscall reserved 16..17: **16 = `RecvTimeout`**, **17 = `WaitTimeout`**; không đổi chữ ký
     `Recv`/`Wait` cũ. Dùng mã lỗi **`Timeout` 16** sẵn có (không thêm mã lỗi). `RecvTimeout` bắt buộc cho v0.1;
     `WaitTimeout` chỉ merge khi test đỏ-trước chứng minh cần (không thêm code chết).
  2. Deadline gắn per TCB cho `BlockedOnRecv`/`BlockedOnWait`; kernel tick 100 Hz (10 ms); message đến đúng lúc deadline
     thắng deadline (message đã commit vào hộp thư); Exit/Kill/Abort xoá deadline; không tăng heap/Vec trong vòng nóng.
     Idle dùng `wfi`/`hlt` khi không còn TCB chạy, wake bằng timer/IPI đã có; phải có test SMP idle/wake cho RISC-V.
  3. Đo idle bằng **cả** CPU QEMU và đếm `poll_gateway`/`get`/`Recv`; baseline trước sửa; ngưỡng chốt sau baseline
     (đề xuất tạm `QEMU CPU < 30%` một core, `poll_gateway`≈0; không nới ngưỡng test cũ). Harness `dm18-idle.sh` giữ
     **ngoài T2** giai đoạn đầu, chưa thêm bước cổng 119 nếu chưa có duyệt riêng.
  4. Tách task: `KT-856` ABI/spec + fixtures đỏ-trước (READY, có `APPROVED` trong QUEUE), `KT-857` kernel deadline/idle,
     `KT-858` user timeout + harness/đo + cổng cuối. `KT-857`/`KT-858` chờ `KT-856`/`KT-857`; `D2-385`/`D2-386` giữ nguyên.
- **D2-390 (2026-12-19 — Agent 0, theo uỷ quyền người dùng: kế hoạch v0.1 chỉ theo mốc; rà "thật/nháp"; đưa kiến trúc nền + input ViFastKey vào v0.1)**:
  1. **Cách tính**: bỏ toàn bộ ước lượng lịch/tuần/ngày khỏi kế hoạch; thay bằng các mốc **M0–M4** (v0.1) và **M5**
     hậu phát hành, mỗi mốc có cổng Go/No-Go. Trần ≤3 h/task của `AGENTS.md` vẫn giữ như luật chia việc, không phải lịch.
  2. **Kiến trúc**: rà lại "thật/nháp": lõi kernel/test là thật; đường Web host relay/console-parse, `DemoWorkspace`/fixture,
     app in-process, window hard-code, heap bump và input ASCII-only là giàn giáo. Bổ sung mốc **M0** chốt ADR kiến trúc
     nền/input và **KT-881** cổng kiến trúc cấm đường demo/fixture/host relay/console-parse trong ảnh sản phẩm.
  3. **ViFastKey**: chọn hướng **B** — đưa input tiếng Việt tối thiểu vào v0.1. ViFastKey là repo riêng (workspace 0.1.3,
     Python oracle + Rust port, UEFI demo dùng `vfk-core`/`vi-syllable` `no_std`), ViFastOs chưa tích hợp. Chỉ dùng bản
     `vfk-core`+`vi-syllable` `no_std` cho Telex/VNI tối thiểu; không kéo std/FFI/macro/charset/candidate vào v0.1. Phải
     xử lý nguồn/giấy phép (`deny.toml`, `Cargo.lock`, THIRD-PARTY); git dependency bị cấm. Input là kiến trúc: raw key,
     IME protocol preedit/commit/replace, field kind, focus, ranh giới Web↔Native; không phải patch vào `termsrv`.
  4. **Task**: thêm **KT-877..KT-881**: 877 ADR kiến trúc/input (READY), 878 spike ViFastKey `no_std` (READY), 879 input
     protocol/raw-key, 880 IME Telex/VNI Terminal/Editor/native, 881 cổng kiến trúc. Tổng **27 task** (`KT-855..KT-881`):
     **8 READY**, **19 BLOCKED mới**; `KT-732` vẫn BLOCKED (tổng 20 BLOCKED); 92 DONE; 120 hàng. `KT-869` chuyển BLOCKED chờ
     KT-877; KT-859 thêm phụ thuộc KT-877; KT-873 thêm KT-880; KT-875 thêm KT-881. `KT-875` không tag nếu thiếu IME/guard.
  5. **Phát hành**: `v0.1.0` chỉ khi M0–M4 xanh (gồm IME tối thiểu, app ngoài, kiến trúc guard); nếu chưa, ghi rõ
     "developer preview" hoặc lùi mốc. ViScript vẫn ngoài v0.1 (`D2-388`).
  6. **Việc ngay**: 8 READY — KT-855, KT-856, KT-860, KT-862, KT-864, KT-868, KT-877, KT-878; ưu tiên M0 (baseline +
     KT-877 ADR + KT-878 spike). `D2-387`..`D2-389` giữ hiệu lực; đợt này 0 code, 0 `spec/`, 0 kernel.

- **D2-391 (2026-12-19 — Agent 0/Lead, theo uỷ quyền người dùng: chốt hướng bộ nhớ user-space; nhận KT-860; KT-862 REVIEW)**:
  1. **Tư vấn & uỷ quyền**: người dùng nói các mô hình cũ làm nháp, cho phép sửa phần nào thấy cần,
     không bị trói bởi cơ chế cũ; `antigravity-planner` dùng model **`gemini-helium-xhigh`** (conversation
     `3409c3cd-0905-4171-98d8-bc48c33697b0`) chọn hướng bộ nhớ hybrid **A' (free-list) trước → B1
     (`PageSource` động cho `termsrv`, qua `VSpace`/`Untyped.Retype`/`Frame.Map`) → B2 (broker `mem.vidl`
     cho app ngoài)**. Đợt này 0 `spec/`, 0 kernel; giữ `MAX_INIT_PAGES=96` như trần ảnh, không nới để
     chứa heap; `StaticPageSource` giữ cho Mission.
  2. **Bộ nhớ**: `KT-862` đã triển khai và merge (`8c0aae6f`, tinh chỉnh `ddc34c8d`) — free-list thu hồi/
     tái dùng trên arena desktop 64 KiB (`rt_freelist`), giữ đường bump cho ảnh khác; trên desktop
     `heap_stats().used` = byte khối đang cấp (giảm khi free), thêm `heap_stats_detailed()`; `dealloc`
     kiểm metadata, giới hạn back-word ghi rõ (không phải ranh giới bảo mật). **Trạng thái REVIEW**, chưa
     DONE: host/desktop tests xanh nhưng T2 toàn cục chưa xanh (`product-smp` tlb timeout, `product-all`
     NotEnoughMemory) — ghi `T-INFRA` kèm log, đã dùng 1 lượt chạy lại để phân loại, không retry thêm
     theo D2-07; xem `kt862-t2-flake-20261219.log`. Tiêu chí dừng 56 KiB của `D2-376`/`D2-377` **thay
     bằng** leak-slope + quota theo process + object-table gate khi có trang động (nợ đo guest ở KT-863+);
     không đóng băng heap như trước.
  3. **Web/app**: `KT-860` DONE — Web renderer semantic generic theo `Role`/action, bỏ hard-code tên
     panel; toolbar chuyên dụng dò theo capability (còn heuristic, ghi nợ); vẫn cần guest-direct/không
     host relay, `DemoWorkspace` chỉ `--demo`; tách leaf app Editor trước khi tách `uigw`, Processes lấy
     dữ liệu thật, rồi input raw-key/ViFastKey. **Chưa** tuyên bố đã xong các phần này.
  4. **Task**: `KT-860` DONE; `KT-862` REVIEW; `KT-863` vẫn BLOCKED. 120 hàng: **93 DONE, 6 READY,
     20 BLOCKED** (`KT-732` + 19 v0.1), **1 REVIEW**. READY: KT-855, KT-856, KT-864, KT-868, KT-877,
     KT-878. Đợt này 0 `spec/`/kernel; 0 task mới.
  5. **Bằng chứng**: host `vifast-urt` 76/76 (`rt_alloc`) và 79/79 (`rt_freelist`); `./bin/vifast check`
     PASS 204423 ms; `./bin/vifast rules` PASS; `vifast-uigw` targeted 2+26 passed; T2 2 lượt:
     FAIL 117/118 rồi FAIL 116/118, riêng mọi bước desktop liên quan PASS cả hai lượt; Miri freelist
     18/19 ca xanh rồi dừng ca stress kéo dài (không tính Miri full); nightly --core/--soak chưa chạy
     lại cho mã này. Journal: `kt860-web-generic-20261219.md`,
     `kt862-allocator-freelist-20261219.md`, `kt862-t2-flake-20261219.log`.

- **D2-392 (2026-12-19 — Agent 0/Lead, duyệt ADR/baseline/threat model v0.1; các hướng auth/audit)**:
  1. **KT-877 ADR**: duyệt làm định hướng v0.1: một thẩm quyền trong guest (cây/seq/lease/policy/audit/IME);
     app ngoài = process riêng, `AppBackend` in-process chỉ cho hệ thống; Web guest-direct qua hostfwd,
     host static-only ở đường sản phẩm; Local seat chỉ native; input raw-key/IME thuộc guest; ViFastKey
     dùng `vfk-core`+`vi-syllable` no_std. Các câu hỏi KT-869/881 còn lại giao task tương ứng; không tự
     đổi `spec/`/kernel khi chưa duyệt riêng.
  2. **KT-855 baseline**: chốt ảnh tham chiếu `product-desktop`; Local seat = native desktop (serial
     không phải Local). Số baseline trên host tải 6–7 (`boot ready` 1312 ms, heap ready 11616/65536,
     idle CPU trung bình 3×10 s = 76.3%, poll ≈314/s là ước lượng ring, latency p50/p95 137/237 ms) chỉ
     là baseline có caveat, không phải KPI; chưa có T2 xanh cho HEAD. KPI phải đo lại máy rảnh.
  3. **KT-864 threat model/auth design**: chấp nhận các quyết định D-02..D-14 của tài liệu
     `kt864-threat-model-20261219.md` (token header/subprotocol, ephemeral theo boot, bỏ `?role=`, Local
     native/internal, fail-closed audit, marker/anchor/verifier có giới hạn, Confirm huỷ khi rời/thu hồi,
     audit đầy đủ, bảo vệ `/audit.log`, không thêm `Actor::App` v0.1, default-deny/bỏ hard-code
     `Remote(2)`, reserve/remove `Agent(1)`, tối thiểu hoá summary). **D-01 RNG**: chọn hướng **A**
     (`virtio-rng` + `rngsrv` cho ảnh sản phẩm) làm hướng ưu tiên; chưa chốt triển khai vì ảnh desktop
     hiện 6/6 `Untyped`/trần trang (phải có DM/T2 và đo lại); **không merge token auth thật (KT-865) cho
     tới khi RNG guest được kiểm**. Nếu A không khả thi trong trần, trình Agent 0 chọn B/C.
  4. **KT-878 spike**: stock ViFastKey **không lắp** (+≈47 trang, heap ≥112 KiB); hướng ưu tiên cho
     KT-880 là **A** sửa upstream no_std gọn rồi đo lại; giữ 0 dependency sản phẩm; chưa mở implement
     cho tới khi KT-879/KT-863 có kết quả và có quyết định pin nguồn.
  5. **Trạng thái hiện tại**: `KT-856`, `KT-860`, `KT-877`, `KT-855`, `KT-864`, `KT-878` DONE;
     `KT-862` REVIEW (T2 chưa xanh; đã cô lập target product-all, chờ T2 sạch); `KT-868` REVIEW (code/
     host test xanh, chờ QEMU/T2; không có TX-data RTO/linger); `KT-863` BLOCKED (đã merge split module
     uigw, còn chờ KT-862); `KT-857`, `KT-859`, `KT-865`, `KT-866`, `KT-869` READY (KT-865 chờ RNG).
     Hàng đợi 120: **98 DONE, 5 READY, 15 BLOCKED, 2 REVIEW**.
  6. **Bằng chứng đợt**: `check` PASS sau merges ABI/uigw/net (203595 ms); direct product-all target
     riêng 80/80; KT-865/866 chưa code; T2 sẽ chạy lại trên cây sạch khi không còn subagent.

- **D2-393 (2026-12-19 — Agent 0, theo uỷ quyền người dùng: cập nhật kế hoạch v0.1.1; trả lời câu hỏi KT-869; mở DM-19/DM-20)**:
  1. **M0 ĐẠT; sửa cổng M0**: KT-855 (baseline, ảnh `product-desktop`, Local native), KT-877 (ADR),
     KT-878 (spike), KT-864 (threat model), KT-869 (bridge design) DONE; `D2-392` duyệt ADR/baseline/
     threat model. Cổng M0 chỉ đòi **danh sách đường demo bị cấm + test plan** trong ADR (không đòi
     test trong M0); test/chặn thật là KT-881 (M3). Điều kiện mang sang: pin nguồn/license ViFastKey
     và kết quả KT-885; nếu hướng A không đạt ⇒ trình Agent 0 chọn B/C.
  2. **KPI (§6.2 v0.1.1)**: baseline KT-855 chỉ là baseline có caveat, **không phải KPI** (`D2-392`);
     bỏ ngưỡng cũ p95 ≤ 100 ms / CPU < 30% cho tới khi đo lại trên máy rảnh (ghi ngày/commit/ảnh/
     uptime/tải); mục tiêu chốt sau re-baseline, chỉ trích log máy. Bản đồ harness/cổng ở §6.4:
     T2 118 giữ; harness mới ngoài T2 trước; cổng M2 gọi bộ AUTH/AUD + RNG/audit verifier; M3 gọi app/
     native/IME; M4 kịch bản §6.1.
  3. **Phạm vi kernel**: ngoài **DM-18** (timeout/idle), mở thêm **DM-19** (RNG ảnh sản phẩm: `virtio-rng-pci`
     + `vifast-rngsrv`, hướng A) và **DM-20** (rig app CNode riêng + `fault_ep`); mỗi số có DM + test
     đỏ-trước tầng trên + T2/nightly; 0 `spec/` nếu không duyệt riêng. Bộ nhớ động B1/B2 (`D2-391`)
     ngoài v0.1 trừ khi KT-863/đo mở DM riêng; không nới `MAX_INIT_PAGES`/heap/proc.
  4. **Task (v0.1.1)**: thêm **KT-882** (RNG, P0, READY, DM-19), **KT-883** (native renderer generic,
     READY), **KT-884** (Processes thật, READY), **KT-885** (ViFastKey engine `no_std` gọn, hướng A,
     READY), **KT-886** (rig app CNode riêng, P0, READY, DM-20); tách **KT-865b** (WS auth transport/
     bỏ query/`Agent(1)`), **KT-866b** (head/anchor/verifier), **KT-880b** (IME native TextField + Web
     boundary). Phụ thuộc mới: KT-865/866b chờ KT-882; KT-861→KT-884; KT-872→KT-883,KT-886;
     KT-873→KT-880,KT-884; KT-874→KT-865b,KT-866b,KT-880b; KT-875→KT-880b; KT-880→KT-885;
     KT-880b→KT-880,KT-883,KT-859. `KT-871` READY (KT-869 DONE); `KT-862`/`KT-868` REVIEW phải đóng
     (T2 sạch hoặc revert) trước khi mở KT-863/việc sau. Backlog v0.1: **35 task** (`KT-855..KT-886`,
     gồm `865b/866b/880b`); toàn sổ **128 hàng — 99 DONE, 10 READY, 17 BLOCKED (gồm KT-732), 2 REVIEW**.
     **Sửa `D2-392` §4**: KT-885 được mở ngay (repo ngoài, 0 dependency sản phẩm); pin/merge dependency
     vào sản phẩm vẫn chờ kết quả KT-879/KT-863 + quyết định pin của Agent 0.
  5. **Trả lời KT-869 (Q1–Q13)**: (1) duyệt transport **user-space** `vifast-ui-proto::appbr`, kênh
     IPC riêng + Frame 4 KiB `[TK]`, **không `.vidl`/`spec/`**; (2) không dùng `spawn` chung — rig app
     CNode riêng qua KT-886/DM-20, slot 11 `[TK]`; (3) chấp nhận heartbeat + timeout 50 tick `[TK]`
     để phát hiện chết (v0.1), fault notification để sau; (4) v0.1 chỉ **Local/shell** được launch/
     Register app; Agent không tự Register/launch; launch của Local ghi audit; (5) manifest app tự
     gửi trong Register (dữ liệu không tin cậy, parse strict); chưa có owner/provenance (A15) — nợ
     có tên trong docs/limits; (6) mở rộng native renderer generic — **KT-883**, không ghi nợ;
     (7) `Actor::App(u32)` tag 3 append-only trong UI protocol user-space + audit; WS/`parse_ws_actor`
     không nhận app/local; (8) app sở hữu text/cursor/surrounding của field mình; gateway sở hữu
     focus/input session/field kind/IME; Commit/Replace chỉ tới field focus của app sở hữu; encoding
     `FieldKind` thuộc KT-879; (9) KT-870 được sửa `KT742_WATCH` (chỉ thêm tệp, 0 logic kernel);
     (10) giữ hằng `[TK]` đề xuất (16 node/4096 B/frame 4 KiB/30 patch/12 s/50 tick/pending 8/dedupe
     16) chờ đo KT-872; không nới heap 64 KiB; (11) audit app 1 entry/patch, hook sink fail-closed
     KT-866; (12) app ngoài v0.1 chỉ khai `FieldKind::Text`; `Password/Url/Number` chỉ cho field hệ
     thống (không compose, không tuyên bố che được app); (13) Processes liệt kê pid/process thật qua
     KT-884, không parse `ps`.
  6. **KT-879**: duyệt raw-key/IME ở **user-space UI protocol** (`lib/vifast-ui-proto` +
     `lib/vifast-gateway-core`); giữ `term.vidl` là hợp đồng byte; **không sửa `spec/`** trong v0.1;
     nếu phát sinh sửa `spec/` phải trình duyệt riêng; `Action::Key` cũ là legacy, không dùng trên
     đường sản phẩm; preedit không vào cây/seq/audit; Password/URL/Number không compose.
  7. **KT-881**: duyệt thêm **một checker kiến trúc vào `check`** (không thêm bước T2), allowlist +
     selftest, cập nhật hằng số đếm bước check; phải chứng minh vế đỏ trên cây hiện tại trước khi
     sửa; không cấm `DemoWorkspace`/fixture trong test, chỉ cấm trong bao đóng/launcher sản phẩm.
  8. **Kỷ luật vòng**: `KT-855/856/860/864/869/877/878` DONE; `KT-857`, `KT-859`, `KT-866`, `KT-871`,
     `KT-879`, `KT-882`, `KT-883`, `KT-884`, `KT-885`, `KT-886` READY; `KT-862`, `KT-868` REVIEW phải
     đóng trước khi mở phụ thuộc; `KT-732` BLOCKED. Đợt này **0 code, 0 `spec/`, 0 kernel**; Lead cập
     nhật `STATE/NOW/BLOCKED/DEMAND`, journal và sổ sau khi duyệt.

- **D2-394 (2026-12-19 — Agent 0, theo uỷ quyền người dùng: kế hoạch v0.1.2; trần trang + DM-21; điều kiện pin ViFastKey; hiệu chỉnh wake N7)**:
  1. **Hiện trạng/đợt merge**: T2 118/118 PASS gần nhất `@fd8d4014` (đóng `KT-857/859/862/868`); sau đó
     **8 task** `KT-858/866/871/879/881/882/884/885` đã merge code vào `main` nhưng **chưa T2/nightly
     Đợt 0** ⇒ `QUEUE` giữ `REVIEW` (không DONE/READY), chưa để task phụ thuộc mở; khi T2/nightly xanh
     mới chuyển DONE (`KT-861` khi đó READY nhờ `KT-884` DONE). Phải chạy `check` (59 bước) → T2 118
     → `nightly --core` → `nightly --soak` trên cây sạch trước khi mở thêm thay đổi kernel/feature mới
     (`AGENTS` §6.3). Soát diff `KT-884` trước khi DONE để chắc không nới assertion khi đổi tên state →
     mã `0..10` (`AGENTS` §4.2).
  2. **Trần trang (nút thắt số 1)**: `termsrv_desktop.elf` đã **88 PT_LOAD (54 text + 15 rodata + 19 data)
     + 7 stack + 1 IPC = 96/96 trang**, 0 dự phòng; RNG bản đầy đủ từng là 97/96 và Processes bản có
     tên state là 98/96 (đều loader `kind=Image`) — đã xử lý tạm bằng làm mỏng RNG + ICF + mã state.
     Phân tích tham vấn **Antigravity planner** (chỉ suy nghĩ) + rà soát nguồn: hướng **(D)** — đóng M1
     trước; `KT-887` kiểm toán **chỉ đọc** (ELF, 16 rlib, heap/static, `InitPages`/CNode/stack/`MAX_OBJECTS`/
     feature-gate, tái hiện `Image` 97/96 & 98/96); nếu **GO** thì duyệt hướng **`DM-21`** (ứng viên nâng
     `MAX_INIT_PAGES` **profile-gated** `96 → 160 [TK]`, giữ `product-all`) và mở `KT-888`; nếu **NO-GO**
     chuyển phương án dự phòng tách `gpusrv` + `imesrv` (5–7 task, để sau v0.1/v0.2 tuỳ phạm vi). **0
     sửa `spec/`/ABI** (hằng nội bộ loader). `KT-867` TLS **ngoài** `termsrv_desktop.elf` (không link TLS
     stack vào guest desktop). `InitPages.caps` là CapId Frame do loader giữ, không phải ô CNode 64 của
     `termsrv` — còn xác nhận chính thức + kiểm stack/`MAX_OBJECTS` trong `KT-887`.
  3. **Task v0.1.2**: thêm `KT-887` (P0 READY, kiểm toán), `KT-888` (P0 BLOCKED, `DM-21`), `KT-889` (P1
     BLOCKED, vendor/pin ViFastKey + đo ELF thật), `KT-890` (P2 READY, tách module `termsrv_qemu`, tùy
     chọn khuyến nghị, không phải điều kiện cổng). Chặn theo `KT-888`: `KT-865`, `KT-866b`, `KT-870`,
     `KT-883`, `KT-886`; `KT-880` đổi phụ thuộc `KT-885` → `KT-889`; `KT-885` chốt phạm vi = **harness +
     pin nguồn** (DONE sau T2), tích hợp sản phẩm ở `KT-889`. `KT-890` nếu chạy song song `KT-888` phải
     merge sau T2 của `KT-888`. Backlog v0.1 **39 task** (`KT-855..KT-890`, gồm `865b/866b/880b`):
     **11 DONE, 3 READY, 8 REVIEW, 17 BLOCKED**; toàn sổ **132 hàng — 103 DONE, 3 READY, 8 REVIEW,
     18 BLOCKED (gồm `KT-732`)**. Khi T2 Đợt 0 xanh: dự kiến **111 DONE, 4 READY, 0 REVIEW, 17 BLOCKED**
     (v0.1: 19 DONE, 4 READY, 16 BLOCKED).
  4. **Pin ViFastKey (chấp thuận điều kiện, chưa thêm dependency)**: upstream phải push+tag commit
     `71e1a68771bbead9c97e7c5111813085b9347b2a`; vendor cục bộ (không `git` dep, không sibling path);
     chỉ `vfk-core` + `vi-syllable` `no_std` (không std/charset/emoji/FFI/proc-macro; `unsafe` ngoài 5
     vùng cấm); license MIT OR Apache-2.0 + `arrayvec` qua `Cargo.lock`/`THIRD-PARTY`/`deny.toml`/SPDX/
     R1..R5; chạy lại conformance **10.404/10.404** và đo trang/heap trên **ELF `termsrv_desktop` thật**;
     v0.1 chỉ riscv64 (aarch64 dời v0.2). Chỉ `KT-889` được thêm dependency, **sau** `KT-888`; `KT-885`
     giữ 0 dependency sản phẩm.
  5. **KPI/harness**: chốt ngưỡng chống hồi quy Idle từ log `KT-858` (`94.94/94.54/95.46% → 4.10/4.31/4.09%`,
     `poll_gateway` `340/s → 7.10/s`): **idle CPU ≤ 10% `[TK]`**, **`poll_gateway` ≤ 15/s `[TK]`**; không đo
     lại vô ích, chỉ đo lại ở `KT-875` hoặc khi đụng timer/wake/daemon. Thêm KPI trang ELF:
     `termsrv_desktop` **M2 ≤ 115/160**, **M3 ≤ 140/160**, **M4 ≤ 148/160** `[TK]`; ratchet in
     `<used>/<cap>` trong build (không thêm bước T2). Giữ T2 **118**; chạy T2 độc quyền tại đóng M1
     (Đợt 0), `KT-888`, `KT-886`, các cổng M2/M3/M4; harness mới ngoài T2. Heap/latency/leak-slope chốt
     ngưỡng sau baseline đo thật (không dùng số chưa kiểm chứng).
  6. **Hiệu chỉnh `D2-389`/DoD `KT-857`**: luật N7 **một kênh wake** — không phát `IpiKind::Wake` trực
     tiếp trong arch; `KT-857` đi bằng `wfi` + timer 100 Hz (đã qua T2 `@fd8d4014`); `aarch64`/`x86_64`
     khi bật wfi phải theo cùng luật. Cập nhật dòng `KT-857` trong `QUEUE`.
  7. **Kỷ luật**: giữ 8 task ở `REVIEW` tới khi T2 xanh; không đánh DONE trước cổng; không sửa `main`/
     chạy QEMU nặng trong lúc T2; đỏ logic ⇒ revert task trước (`D2-03`), không retry lấy xanh (`D2-07`);
     thêm task phụ thuộc phải dùng `lint --strict-state`. Đợt này **0 code, 0 `spec/`, 0 kernel**; Lead
     cập nhật `STATE/NOW/BLOCKED/DEMAND` + journal sau khi T2.

- **D2-395 (2026-12-19 — Agent 0, theo uỷ quyền người dùng: kế hoạch v0.1.3 sau `KT-887` NO-GO; hướng `A2→A1`; `KT-891`/`KT-892`/`KT-888`; đóng băng `termsrv`)**:
  1. **Hiện trạng cổng**: T2 Đợt 0 **118/118 PASS `@94808892`**; **nightly --soak PASS 7/7 `@ad1de18e`**;
     **nightly --core đang chạy** trên cây sạch `HEAD=38b54684 dirty=0` (L1-full PASS 791 s; Miri PASS 762 s; mutants
     đang chạy). 8 task `KT-858/866/871/879/881/882/884/885` vẫn giữ `REVIEW` cho tới khi core PASS; xong mới
     DONE, `KT-861` READY, **M1 ĐẠT**. Tham vấn lại **Antigravity planner** (tiếp cùng conversation
     `ff6662ef-fb4e-4018-a5a5-b2c8f215cf91`, chỉ suy nghĩ) để chốt hướng trần trang sau `KT-887`.
  2. **`KT-887` DONE — NO-GO `DM-21` nguyên trạng**: CNode 27/64, object/mapping/ELF/feature-gate **không**
     chặn; blocker duy nhất là **stack boot 64 KiB** (đường sâu 55.696/65.536 B; nâng cap `96→160` làm 13
     bản sao `InitPages`/`LoadedInit`/`Task` tăng +9.984 B > 9.840 B dư; chưa kể `Detached` +1.536 B).
     ELF vẫn 88 PT_LOAD + 7 stack + 1 IPC = 96/96; `.rodata` còn **89 B**; RNG 97/96, tên state 98/96.
     **0 sửa kernel/`spec/`** trong `KT-887`.
  3. **Hướng `A2 → A1` (`D2-395`)**: (a) **A2 ưu tiên** — gỡ 13 bản sao by-value `InitPages`/`LoadedInit`/
     `Task` và `Detached` khỏi stack boot (out-param `&mut` hoặc boot scratch ở tầng platform), giữ
     `HART_STACK_BYTES=64 KiB`, mục tiêu stack đỉnh **`≤ 49.152 B`** tại cap 160 (biên `≥ 16 KiB` = 25%
     `[TK]`), 0 đổi `smp.rs`/asm/`linker.ld`, 0 proc mới, 0 unsafe mới ngoài `D2-17`, 0 global static
     trong `vifast-core`. (b) **A1 dự phòng** — nâng stack 64→128 KiB (`HART_STRIDE=0x2D000`,
     `HART_AREA=0x168000`, sửa offset asm/trap/linker/assert, kiểm 3 arch), biên `≥ 32 KiB`, chấp nhận
     +512 KiB NOLOAD (8 hart). **Không chọn B (`gpusrv`+`imesrv`), C (heap-out `.bss`), D (cap 128–136),
     E (lai) làm hướng chính**: toán trang/stack kém hơn (B worst-case vẫn 90..113/96; C 104..122/96;
     D chỉ còn 4.080 B biên; E cần cả 2 cơ chế). B chỉ là fallback nếu A1 thất bại, kèm descope.
  4. **Task v0.1.3**: giữ **`KT-891`** READY (dep `KT-887` DONE) nhưng đổi thành **brief xác nhận & thiết
     kế thi công A2/A1** (call-graph 13 bản sao + `Detached`; dự phóng stack tại cap 160; kiểm `aarch64`/
     `x86_64`, linker/asm/`0x8040_0000`/arena; xung đột `KT-863`/`DM-20`; note nén `InitPages` v0.2;
     diff file `KT-892`; 0 code/0 QEMU). Thêm **`KT-892`** (P0, BLOCKED, dep `KT-891`, `DM-21b`, ≤3 h):
     A2 hoặc A1, **giữ `MAX_INIT_PAGES=96`**, tests watermark/guard/3 arch (nếu A1), `product-all 80/80`,
     T2 + nightly core. `KT-888` (P0, BLOCKED) đổi dep thành **`KT-892`**, vẫn `DM-21` `96→160`, test biên
     `cap`/`cap+1`, `product-all` 80/80, T2 + nightly core. Thứ tự **`KT-891 → KT-892 → KT-888`**.
     `KT-865`/`KT-866b`/`KT-870`/`KT-883`/`KT-886` tiếp tục chờ `KT-888`; `KT-889` sau `KT-888`; `KT-867`
     TLS ngoài ELF.
  5. **Đóng băng `termsrv` và gate task khác**: `.rodata` còn 89 B — không thêm code/chuỗi vào `termsrv`/
     rlib link vào ELF trước `KT-888`. **`KT-863` chuyển READY → BLOCKED**, thêm dep `KT-891`; chỉ mở lại
     READY nếu `KT-891` xác nhận **0 byte delta** lên `termsrv_desktop.elf`; nếu chạm `user/runtime` chung
     thì chờ `KT-888`. **`KT-890`** chỉ rời READY sau M1/nightly core, làm worktree riêng, 0 đổi
     ELF/ABI, không merge giữa lúc T2/nightly `KT-892`. `KT-861` READY sau khi `KT-884` DONE.
  6. **KPI/cổng mới**: thêm **biên stack boot ≥ 25% `[TK]`** — A2: stack đỉnh `≤ 49.152 B`/65.536 B
     (`≥16 KiB` dư); A1: `≥32 KiB` dư trên stack 128 KiB; đo watermark (`0xA5`) trên `product-desktop`,
     `product-smp`, `product-all` + test guard page. Giữ idle CPU `≤10% [TK]`, `poll_gateway ≤15/s [TK]`;
     giữ ratchet **M2 ≤115/160, M3 ≤140/160, M4 ≤148/160 `[TK]`**; giữ T2 **118**; `KT-892`/`KT-888` đều
     phải `T2 118 + nightly --core` trên cây sạch; harness mới chạy ngoài T2 trước (không thêm bước T2).
  7. **Sổ (snapshot trước nightly core)**: toàn sổ **134 hàng — 104 DONE, 2 READY (`KT-890`, `KT-891`),
     8 REVIEW, 20 BLOCKED** (gồm `KT-732` + 19 v0.1); backlog v0.1 **41 task** (`KT-855..KT-892`, gồm
     `865b/866b/880b`): **12 DONE, 2 READY, 8 REVIEW, 19 BLOCKED**. Khi nightly core PASS dự kiến
     **112 DONE, 3 READY (`KT-861`, `KT-890`, `KT-891`), 0 REVIEW, 19 BLOCKED** (v0.1: 20 DONE, 3 READY,
     0 REVIEW, 18 BLOCKED). Sau `KT-891` Agent 0 chốt lại `KT-892`/`KT-863`. Đợt cập nhật này **0 code,
     0 `spec/`, 0 kernel**; chỉ plan/sổ/quyết định; Lead cập nhật STATE/NOW/BLOCKED/DEMAND/journal.
