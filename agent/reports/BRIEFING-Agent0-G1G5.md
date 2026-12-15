# BRIEFING Agent 0 — Headless UI Gateway G1→G5 (host + renderer **trong guest**)

Cập nhật: rạng sáng 2026-12-15 (sau đợt `KT-745..KT-776`). Mọi con số dưới đây dán nguyên văn từ tệp
đã commit (khối `scope=`), không viết tay. **Phạm vi đã mở rộng**: ngoài tầng host, G5 nay có
renderer **trong guest** (`KT-760`) và một bản vá **kernel core** (`KT-769`, ack shootdown TLB).

## 1. Đã có gì (chạy được ngay trên máy đo)

| Thứ | Lệnh | Thấy gì |
|---|---|---|
| Demo không QEMU | `./bin/vifast ui` | cây ngữ nghĩa + `Processes` + `Files (guest)` trong một lần chạy |
| Live QEMU thật | `./bin/vifast ui live --fs` | shell thật → khung hex → hub → cây có `pid=` thật |
| Đa client + resume | `./bin/vifast ui live --two-tabs --g3 --g3b` | delta khi còn cửa sổ log, **Snapshot** khi đã trượt khỏi cửa sổ |
| Policy | `./bin/vifast ui live --g4 --g4b --g4c` | rate limit, phá huỷ hai pha (vé→duyệt), scope remote/local |
| Renderer | `... --render /tmp/ui.svg` hoặc `... --render /tmp/ui.png` | SVG nhiều cột / PNG bằng font 16×16 (`glyph16`: Việt đủ dấu + CJK) |
| Xem lại log | `vifast-uigw render --from-log <log> --out ui.png --scale <hệ số>` | ảnh phóng to từ log, không cần QEMU |
| **Toàn bộ bằng chứng** | `./bin/vifast ui live --all --seconds <n>` | fs, hai tab, resume delta, phá huỷ, scope, overflow, hạn mức, render trong **một** lần boot |
| **Lặp một bước (quy trình)** | `./bin/vifast gate --fast --no-cache --only <ids>` | chỉ bước đã nêu, nhãn `PARTIAL`, **không** phải bằng chứng (`KT-744`/`DM-10`) |
| **Renderer trong guest** | `bash test/boot/gpu.sh` (ca UI) | cây Semantic UI vẽ trong guest bằng font 16×16 **tiếng Việt đủ dấu**; QEMU `-device virtio-rng-pci` là tín hiệu, ảnh chụp **riêng** `ui.ppm`, `ui_ppm.py` chấm mực theo **nhiều nguồn** (`KT-760`) |

Crate: `lib/vifast-ui-proto` (kiểu + codec + COBS), `lib/vifast-gateway-core` (state store, event log, lease,
dedupe, policy/confirm/audit, `AppBackend`), `tools/vifast-uigw` (HTTP/WS thuần std, bridge/hub/agent/render CLI,
web UI DOM thuần). Shell U-mode phát `Event::Snapshot` dạng **hex text** trên console.

## 2. Bằng chứng cổng (dán nguyên văn, mới nhất trước)

```text scope=agent/JOURNAL/g1-cong.log
# T2 #81 @c838e062 PASS 103/103 — terminal 8×16 tiếng Việt (KT-780) đi qua cổng đầy đủ
# gate-steps registered=103 ran=103 skipped=0 failed=0
# step-time-total  1076779 ms  TỔNG gate --fast (T2)
```

```text scope=agent/JOURNAL/g1-cong.log
# T2 #80 @1235eee6 PASS 103/103 — test phủ đủ chữ tiếng Việt (KT-773) đi qua cổng đầy đủ
# gate-steps registered=103 ran=103 skipped=0 failed=0
# step-time-total  1063251 ms  TỔNG gate --fast (T2)
```

```text scope=agent/JOURNAL/g1-cong.log
# T2 #73 @3b62de19 PASS (KT-757 font 16 đấu vào cả hai renderer)
# step-time-total  1094543 ms  TỔNG gate --fast (T2)
# gate-steps registered=103 ran=103 skipped=0 failed=0
```

```text scope=agent/JOURNAL/g1-cong.log
# T2 #74 @d2df4c72 FAIL 102/103 — 1 bước đỏ là FLAKE đã phân loại `T-INFRA` (D2-07, chạy lại MỘT lần)
# gate-steps registered=103 ran=103 skipped=0 failed=1
# step-time-total  1107926 ms  TỔNG gate --fast (T2)
```

```text scope=agent/JOURNAL/g1-cong.log
# T2 #79 @b79338c0 PASS 103/103 — LTO fat (KT-771) đi qua cổng đầy đủ
# gate-steps registered=103 ran=103 skipped=0 failed=0
# step-time-total  1062058 ms  TỔNG gate --fast (T2)
```

```text scope=agent/JOURNAL/g1-cong.log
# T2 #78 @411d6d59 PASS 103/103 — bản sửa ack đơn điệu (KT-769) đi qua cổng đầy đủ
# gate-steps registered=103 ran=103 skipped=0 failed=0
# step-time-total  1073025 ms  TỔNG gate --fast (T2)
# product-smp trong cổng: `ok 33 - smp4: # tlb timeouts=0`, `ok 51 - smp8: # tlb timeouts=0`,
#   `# product-smp: tlb remote=1 shootdowns=45 acks=315 timeouts=0`, `ok 54 - targets=315 = acks`
```

```text scope=agent/JOURNAL/g1-cong.log
# T2 #76 @f31317e6 PASS 103/103 — ca QEMU **UI trong guest** xanh trong cổng (KT-760/765)
# gate-steps registered=103 ran=103 skipped=0 failed=0
# step-time-total  1064731 ms  TỔNG gate --fast (T2)
# ca UI: `ok 4 - gpu.sh: cây Semantic UI trong guest bằng font 16×16 (PPM có chữ tiếng Việt/CJK, mực khớp evidence)`
```

```text scope=agent/JOURNAL/g1-cong.log
# transcript sống `uigw-live.sh --all --seconds 10` @fa5a0e38 — chạy lại sau KT-778 (vá 2 lỗi vẽ) và KT-780 (terminal 8×16)
# live: render ok 1844048 B ⇒ /tmp/uigw-all.png
# live: OK — shell thật trả về danh sách tiến trình, khung Snapshot đi qua bridge
# lines=74 rc=0 — **giống hệt** hai lượt trước ⇒ các bản vá không đổi hành vi UI
```

```text scope=agent/JOURNAL/g1-cong.log
# transcript sống `uigw-live.sh --all --seconds 10` @32dc7265 — chạy lại trên HEAD cuối (sau KT-769 ack + KT-771 LTO)
# live: render ok 1844048 B ⇒ /tmp/uigw-all.png
# live: OK — shell thật trả về danh sách tiến trình, khung Snapshot đi qua bridge
# lines=74 rc=0 — **giống hệt** lượt @85347cbd (cùng số dòng, cùng 1844048 B) ⇒ LTO + sửa ack KHÔNG đổi hành vi UI
```

```text scope=agent/JOURNAL/g1-cong.log
# transcript sống `uigw-live.sh --all --seconds 10` @85347cbd — chạy lại sau KT-751..765 (bản cũ trước các lát đó)
# live: render ok 1844048 B ⇒ /tmp/uigw-all.png
# live: OK — shell thật trả về danh sách tiến trình, khung Snapshot đi qua bridge
# lines=74 rc=0 (transcript đầy đủ: agent/JOURNAL/g1-live-all.log)
```

```text scope=agent/JOURNAL/g1-cong.log
# build: algo=kt134-v6 inputs=7251d0e509fc14cf dirty=0
```

```text scope=agent/JOURNAL/g1-cong.log
# nightly run=nightly-20261214-171912-496e9def head=496e9def dirty=0
# step=l1 rc=0 wall_ms=560000 label=L1-full (hợp đồng K6: 100.000 seed × smp 1,2,4,8 = 400.000) log=step-1-l1.log
# step=miri rc=0 wall_ms=765000 label=Miri (tập chọn KT-17/KT-23..KT-43, D2-47(a)) log=step-2-miri.log
# step=mutation rc=0 wall_ms=2841000 label=Đột biến (`v2 mutants --all --jobs 1`: 41 mục = selfbreak + 40 đột biến / 60 khai báo đã thay thế, §9.9) log=step-3-mutation.log
# build: algo=kt134-v6 inputs=37a4daf85a4f10c7 dirty=0
# result=PASS
```

```text scope=agent/JOURNAL/g1-cong.log
# nightly run=nightly-20261214-152417-cb8301fb head=cb8301fb dirty=0
# step=l1 rc=0 wall_ms=562000 label=L1-full (hợp đồng K6: 100.000 seed × smp 1,2,4,8 = 400.000) log=step-1-l1.log
# step=miri rc=0 wall_ms=1098000 label=Miri (tập chọn KT-17/KT-23..KT-43, D2-47(a)) log=step-2-miri.log
# step=mutation rc=0 wall_ms=3048000 label=Đột biến (`v2 mutants --all --jobs 1`: 41 mục = selfbreak + 40 đột biến / 60 khai báo đã thay thế, §9.9) log=step-3-mutation.log
# build: algo=kt134-v6 inputs=0a39513a633b14d9 dirty=0
# result=PASS
```

```text scope=agent/JOURNAL/g1-cong.log
# nightly run=nightly-20261214-125755-05b7f766 head=05b7f766 dirty=0
# step=l1 rc=0 wall_ms=560000 label=L1-full (hợp đồng K6: 100.000 seed × smp 1,2,4,8 = 400.000) log=step-1-l1.log
# step=miri rc=0 wall_ms=1255000 label=Miri (tập chọn KT-17/KT-23..KT-43, D2-47(a)) log=step-2-miri.log
# step=mutation rc=0 wall_ms=3086000 label=Đột biến (`v2 mutants --all --jobs 1`: 41 mục = selfbreak + 40 đột biến / 60 khai báo đã thay thế, §9.9) log=step-3-mutation.log
# build: algo=kt134-v6 inputs=1ca6807a36c9babb dirty=0
# result=PASS
```

```text scope=agent/JOURNAL/g1-cong.log
# nightly run=nightly-20261214-110151-19643867 head=19643867 dirty=0
# step=l1 rc=0 wall_ms=559000 label=L1-full (hợp đồng K6: 100.000 seed × smp 1,2,4,8 = 400.000) log=step-1-l1.log
# step=miri rc=0 wall_ms=998000 label=Miri (tập chọn KT-17/KT-23..KT-43, D2-47(a)) log=step-2-miri.log
# step=mutation rc=0 wall_ms=3083000 label=Đột biến (`v2 mutants --all --jobs 1`: 41 mục = selfbreak + 40 đột biến / 60 khai báo đã thay thế, §9.9) log=step-3-mutation.log
# build: algo=kt134-v6 inputs=1ca6807a36c9babb dirty=0
# result=PASS
```

```text scope=agent/JOURNAL/g1-cong.log
# nightly run=nightly-20261214-091245-97a0f8da head=97a0f8da dirty=0
# step=l1 rc=0 wall_ms=563000 label=L1-full (hợp đồng K6: 100.000 seed × smp 1,2,4,8 = 400.000) log=step-1-l1.log
# step=miri rc=0 wall_ms=941000 label=Miri (tập chọn KT-17/KT-23..KT-43, D2-47(a)) log=step-2-miri.log
# step=mutation rc=0 wall_ms=3074000 label=Đột biến (`v2 mutants --all --jobs 1`: 41 mục = selfbreak + 40 đột biến / 60 khai báo đã thay thế, §9.9) log=step-3-mutation.log
# build: algo=kt134-v6 inputs=f49c6392868cc471 dirty=0
# result=PASS
```

```text scope=agent/JOURNAL/g1-cong.log
# step=l1 rc=0 wall_ms=1052000 label=L1-full (hợp đồng K6: 100.000 seed × smp 1,2,4,8 = 400.000) log=step-1-l1.log
# step=miri rc=0 wall_ms=1772000 label=Miri (tập chọn KT-17/KT-23..KT-43, D2-47(a)) log=step-2-miri.log
# step=mutation rc=0 wall_ms=3093000 label=Đột biến (`v2 mutants --all --jobs 1`: 41 mục = selfbreak + 40 đột biến / 60 khai báo đã thay thế, §9.9) log=step-3-mutation.log
# result=PASS
```


```text scope=agent/JOURNAL/g1-cong.log
# resume: last_seq=2 delta_after_ack=0 nodes=13 snapshot=0 snapshot_seen=1 overflow=300 text_ok=1
# write: role=remote&id=9 lease=rejected:Forbidden outcome=no-lease
# write: role=local lease=ok outcome=ok
# render: nodes=13 out=/tmp/g5-ui.png fmt=png bytes=1844048
```

## 2b. Hai lỗi thật đã sửa trong đợt này

* **Khử trùng lặp nuốt lệnh**: cache theo `actor` khiến hai client `local` cùng `action_id` coi nhau là
  “gửi lại” ⇒ `Ack` mà không chạy. Nay khoá theo `(Actor, ClientId)`.
* **Prompt-gate chết cứng**: hub nối console sau khi guest đã in lời nhắc ⇒ không bao giờ gửi lệnh.
  Nay có poll “bootstrap” sau khoảng lặng, lệnh browser xếp hàng tới prompt.

## 3. Trạng thái pha (định nghĩa ở `docs/ROADMAP.md`)

| Pha | Trạng thái | Còn thiếu để “xong” |
|---|---|---|
| G1 | **ĐẠT** | — |
| G2 | một phần | terminal hai chiều + `Files (guest)` open/delete đã có; resize/stream thật cần `DM-04` (`termsrv`) |
| G3 | một phần | hai tab + reconnect delta/Snapshot đã có; file manager trên `fssrv` (**`DM-05`**) và nhiều phiên hơn |
| G4 | một phần | rate limit, phá huỷ hai pha, scope, audit JSONL đã có; audit **bền trên `fssrv`** = `DM-11` |
| G5 | **ĐẠT mức QEMU** | SVG + PNG host bằng font 16×16 (Việt đủ dấu + CJK); renderer **trong guest** (`gpusrv::render`) xanh trong cổng — `gpu.sh` ca UI, PPM riêng `ui.ppm`, `ui_ppm.py` (`KT-760`); web **đã** responsive (`viewport` + `@media` một cột) |

## 3b. Gốc thứ hai của `DM-09` đã vá (`KT-769`)

Dấu hiệu timeout TLB và thiếu ack của `product-smp` có **nhiều** gốc; gốc thứ hai
là bất biến **đơn điệu của ack**: hai đường tự-ack của hart gọi dùng `ACKED[me].store(seq)`, nên
khi hart đó đã ack một `seq` **cao hơn** (yêu cầu nhận từ hart khác) rồi mới tự flush với `seq`
thấp hơn (lấy trước khi bị ngắt), ack bị **hạ** và người chờ `seq` cao hơn `TimedOut` oan — dù
hart đã flush thật. Nay mọi đường ghi đi qua `vifast_sync::ack_publish` (`fetch_max`), có **ba ca
đỏ-trước** khẳng định cả *không hạ* lẫn *vẫn tiến*.

```text scope=agent/JOURNAL/g1-cong.log
# KT-769 (DM-09) — đỏ-trước: `vifast-sync` với bản `store` cũ: `test result: FAILED. 4 passed; 3 failed` (3 ca ack đơn điệu)
# KT-769 (DM-09) — xanh sau `fetch_max`: `test result: ok. 7 passed; 0 failed`
# KT-769 — `product-smp` trên ảnh build tường minh với bản sửa (mtime 17:32:11, elf=1082024 B): 4/4 lượt
#          `ok 33 - smp4: # tlb timeouts=0` + `ok 51 - smp8: # tlb timeouts=0` (run7..run10)
# KT-769 — đầy đủ ack: `# product-smp: tlb remote=1 shootdowns=45 acks=315 timeouts=0` + `ok 53 - targets=315 = acks (không mất ack TLB)`
```

## 3c. Ngân sách trang của ảnh guest: LTO fat (`KT-771`)

Ảnh `gpu_qemu` từng **sát trần** `MAX_INIT_PAGES` (bảng font 16×16 đầy đủ làm nó vượt — `KT-760`).
Đòn bẩy rẻ nhất là **LTO fat** cho riêng ảnh này (tiền lệ block FS đã đo giảm ~12%): bật
`embed-bitcode=yes` ở **mọi** rlib tham gia link + `-C lto=fat` ở bước link ⇒ elf nhỏ đi **đúng hai
trang**, và **bốn** TAP của `gpu.sh` (bốn vùng màu, terminal 8×8, ảnh gộp phím→pixel, cây UI 16×16)
vẫn xanh. Không nới trần nào.

```text scope=agent/JOURNAL/g1-cong.log
# KT-771 — LTO fat cho riêng ảnh `gpu_qemu` (ngân sách `MAX_INIT_PAGES` đã kín): `gpu_qemu.elf 86368 B → 78176 B`
#   (giảm 8192 B = 2 trang; 22 trang → 20 trang). Ca QEMU kiểm lại: `bash test/boot/gpu.sh` → cả 4 TAP xanh:
#   `ok 1 - gpu.sh: virtio-gpu vẽ ở U-mode …`, `ok 2 - … terminal đồ hoạ 80×24 …`,
#   `ok 3 - … ảnh gộp product-gpu-input …`, `ok 4 - … cây Semantic UI trong guest bằng font 16×16 …`
```

Chỗ dư này **chưa** dùng để nhét khối CJK vào guest: bảng CJK nén tốt nhất (sparse, đo thật) vẫn
lớn hơn số dư cộng thêm code giải mã — muốn CJK trong ảnh guest thì cần **Demand Ticket** cho
ngân sách trang hoặc cơ chế nạp font từ đĩa (`DM-02`/`DM-04`), không phải một bản vá nhỏ.

## 3d. Phủ ký tự tiếng Việt (`KT-773`)

Bất biến của "OS tiếng Việt là chính" được **máy kiểm**: bảng 16×16 phải phủ đủ mọi nguyên âm ×
đủ thanh điệu + `đ`/`Đ`. Sáu nguyên âm dạng **không dấu** (`a e i o u y`) là ASCII nên đi qua đường
`FONT_8X8` phóng 2× — vẫn phải vẽ được, không rơi vào dấu `?`. Ca đỏ-trước: thêm một ký tự ngoài
bảng (U+A66E) thì test đỏ đúng thông điệp; bảng hiện tại xanh.

```text scope=agent/JOURNAL/g1-cong.log
# KT-773 — bảng 16×16 phủ ĐỦ 74 ký tự tiếng Việt (12 nguyên âm × 6 thanh + đ/Đ); 6 nguyên âm không dấu đi qua 8×8 phóng 2×
#   đỏ-trước: thêm một ký tự ngoài bảng (U+A66E) ⇒ `bảng 16×16 thiếu glyph tiếng Việt: ['ꙮ'] (tổng ký tự kiểm: 75)` + `test result: FAILED. 0 passed; 1 failed`
#   xanh: `test font16_phu_du_toan_bo_chu_tieng_viet ... ok` + `test result: ok. 41 passed; 0 failed`
```

**Giới hạn còn lại**: terminal (lưới ký tự rộng) vẫn dùng glyph 8×8 nên **không** hiện được dấu —
đo thử DejaVu ở cỡ ô nhỏ thấy dấu nhoè ở chữ nhiều dấu, nên cỡ đó **không đủ**; đã mở `DM-12` (đổi cỡ ô
sang 8×16 giữ nguyên số cột, hoặc lớp phủ 16×16), không phải bản vá nhỏ.

## 3e. Web responsive được máy kiểm (`KT-775`)

G5 có vế "Mobile": trang `tools/vifast-uigw/web/index.html` **đã** responsive (`viewport` + một
`@media` đổi `grid-template-columns` về một cột). Tính năng này từng **không** có test nên một lần
dọn CSS là mất âm thầm; nay có ca kiểm: bỏ khối `@media` thì test đỏ, trang hiện tại thì xanh.
Theo `scope`, thay đổi chỉ chạm tầng UI Gateway ⇒ `T2=batched`, `NIGHTLY=reuse-ok` (`D2-371`).

```text scope=agent/JOURNAL/g1-cong.log
# KT-775 — web ĐÃ responsive (`viewport` + `@media (max-width: 820px)` đổi grid về một cột); thêm test máy kiểm
#   đỏ-trước: bỏ khối `@media` khỏi `tools/vifast-uigw/web/index.html` ⇒ `test result: FAILED. 0 passed; 1 failed`
#   xanh: `test web_index_co_viewport_va_media_responsive ... ok` + `test result: ok. 1 passed; 0 failed`
```

## 3f. Hai lỗi vẽ thật của renderer guest (`KT-778`)

Rà **độ phủ test** (không phải đọc cảm tính) tìm ra hai lỗi đang xảy ra trong ảnh guest, cả hai đều
**im lặng** — không lỗi, không log, ảnh chụp ca QEMU vẫn xanh vì bộ chấm chỉ chấm ba điểm hình học:

* **Con của `List` tràn phải, đè viền**: con được thụt vào một glyph (`x + GLYPH16_W`) nhưng vẫn
   nhận bề ngang tính cho cả cửa sổ ⇒ chuỗi dài nhất kết thúc **ngoài viền phải**.
   Đo được số pixel màu chữ nằm ngoài cửa sổ (khối `scope=` dưới). Sửa: cấp bề ngang hẹp hơn đúng một glyph.
* **Tiêu đề cửa sổ mất trắng khi nhãn dài**: `draw_text16` kiểm biên **fail-closed** (từ chối cả
   khối) và `try_text` nuốt lỗi ⇒ nhãn dài ra **không pixel nào** của tiêu đề. Sửa: cắt nhãn theo bề ngang.

```text scope=agent/JOURNAL/g1-cong.log
# KT-778 — hai lỗi VẼ THẬT của renderer guest, phát hiện bằng rà độ phủ test (audit chỉ-đọc):
#   (1) con của `List` thụt 1 glyph nhưng vẫn nhận `text_w` của cả cửa sổ ⇒ chuỗi dài kết thúc ở 632 px
#       trong khi viền phải ở 623 ⇒ đè viền + tràn ngoài cửa sổ, im lặng;
#   (2) nhãn `Window` dài ⇒ `draw_text16` từ chối CẢ KHỐI (fail-closed) và `try_text` nuốt lỗi ⇒ tiêu đề mất trắng.
#   đỏ-trước: `có 36 pixel màu chữ ListItem ở x >= 624 (ngoài cửa sổ)` + `tiêu đề cửa sổ dài ra 0 pixel`
#              ⇒ `test result: FAILED. 6 passed; 2 failed`
#   xanh sau sửa: `test list_con_khong_tran_ra_ngoai_cua_so ... ok`, `test nhan_window_dai_van_hien_trong_cua_so ... ok`
#              ⇒ `test result: ok. 8 passed; 0 failed`; cả bộ gpusrv `17 + 8 + 19` xanh
#   QEMU sau sửa: `bash test/boot/gpu.sh` → 4 TAP xanh (ca UI `ok 4` vẫn khớp mực evidence)
```

## 3g. Terminal tiếng Việt — ô **8×16** (`KT-780`, đóng `DM-12`)

Terminal lưới ký tự từng vẽ bằng ô **vuông** nên byte ngoài ASCII trả glyph rỗng: không cách nào
hiện tiếng Việt có dấu. Chỗ thiếu **không** phải bề rộng — bề rộng nhỏ vẫn đủ nét; cái thiếu là
**chiều cao**, để dấu thanh ở trên và dấu nặng ở dưới của **cùng một chữ** (`ộ`) có chỗ riêng.

Vì vậy: bảng `FONT8X16` (**ASCII in được + toàn bộ ký tự Việt**) đặt **song song** bảng vuông cũ —
`gpu_console` và mọi mốc cũ **không đổi một pixel**. `term.rs` giải **UTF-8** rồi ánh xạ ký tự →
mã ô (`0x80..` cho chữ Việt), vẫn **một byte mỗi ô** (đổi sang `u16` mỗi ô sẽ phình quá stack
U-mode). Lưới cột × dòng nhân chiều cao mới vẫn nằm trong khung framebuffer.

```text scope=agent/JOURNAL/g1-cong.log
# KT-780 (DM-12) — terminal 80×24 chuyển ô **8×8 → 8×16** để hiện được tiếng Việt đủ dấu
#   bảng mới: 95 ASCII + 68 ký tự Việt = 163 glyph × 16 B = 2608 B (`.rodata`); bảng 8×8 GIỮ NGUYÊN
#   (gpu_console + mọi mốc cũ không đổi); `term.rs` giải UTF-8 → mã ô `0x80..` (1 byte/ô như cũ)
#   bộ chấm: `python3.12 test/boot/term_ppm.py --selftest` → `15/15`; gpu.sh → 4 TAP xanh
#   QEMU thật: `# term: screen cols=80 rows=24 … ink=5705 model=5705 sha=019cf37951cb40f4 kbd=0x1052 ok=1`
#   elf: `gpu_qemu.elf 82272 B` = 21 trang (ngân sách 23; không nới trần nào)
```

## 3h. Bảng 8×16 phủ thêm dấu câu/tiền tệ (`KT-784`)

Sau `KT-780`, ký tự ngoài ASCII và ngoài chữ Việt vẫn hiện `?` — trong đó có những thứ văn bản tiếng
Việt dùng hằng ngày: gạch ngang dài, ngoặc kép cong, ellipsis, bullet, ký hiệu đồng. Nay bảng có
thêm khối **dấu câu/tiền tệ** (mã ô kế tiếp dải Việt), nên câu như `ViFastOS — hệ điều hành học thuật.`
hiện đúng dấu gạch ngang thay vì `?`. Ký tự **ngoài** các khối đó vẫn `?` (fail-closed, có đếm).

```text scope=agent/JOURNAL/g1-cong.log
# KT-784 — bảng 8×16 thêm 15 dấu câu/tiền tệ hay gặp trong văn bản tiếng Việt (mã ô 0xC4..0xD2)
#   `— – “ ” ‘ ’ … • ₫ € £ ¥ ° × ÷` = 15 glyph × 16 B = 240 B; bảng 178 glyph = 2848 B
#   test: `vifast-virtio` toàn bộ xanh; ca mới `dau_cau_tieng_viet_co_o_that` (đòi `₫` phải có ô)
#   QEMU: `bash test/boot/gpu.sh` → 4 TAP xanh; `# term: screen … chars=786 ink=5961 model=5961 … ok=1`
#   elf: `gpu_qemu.elf 82272 B` = 21 trang (ngân sách 23)
```

## 3i. Tái cấu trúc `D2-372` — bỏ v1/v2, cắt guides cũ, tối ưu làn cổng (`KT-787`)

**Bỏ `docs/v1/` + `docs/v2/`**: repo chưa phát hành nên không giữ hai thế hệ tài liệu. Phần còn
giá trị chắt vào `docs/hien-trang/07-lich-su-v1-v2.md`; toàn văn ở tag `v1-archive`/`docs-archive-2026-12`.
Các luật/tiêu chí trỏ vào v1/v2 đã sửa: `criteria.toml` (bỏ hai bản trích nguồn v1/v2), `selfbreak.sh`
(ca phá luật bảy chuyển sang `K6-DOD`, bỏ hai dòng chèn v1/v2 vào index), `verify-numbers.py` (**sửa lỗi
thật**: khối DOD lọc dòng bắt đầu bằng `|` nên các dòng `N1 | …` **không bao giờ** được kiểm),
`doc-inventory.py`, `mutants.py`, các link chết + một token K6 evidence. `kt76-criteria.txt` + `K6-DOD.md`
(lịch sử, tự ghi không hiệu lực trên HEAD) đăng ký `[[legacy]]` ghim SHA.

**Bỏ các tệp `docs/guides/k6-*.md` cũ** (báo cáo KT đã xong); giữ các tệp vận hành (`scope-matrix`,
`k6-machine-rules`, `k6-git-guard`, `scn-format`), hai toml ABI, và `k1b-tcb-transition.md` (test Rust đọc
bằng `include_str!`).

**Tối ưu làn T2**: cho `step_clippy_kernel` target dir riêng và đặt vào làn nền A. Kết quả **trung thực**:
`main` giảm mạnh nhưng làn A lên ngang phần chặn pha một, đuôi vẫn dài ⇒ wall chỉ giảm **một phần
nhỏ**, không phải gần một nửa như dự tính (số đo ở khối dưới). Nút cổ chai thật là **các lượt clippy
bare-metal** — chúng chiếm phần lớn T2 và gần hết `check`.

```text scope=agent/JOURNAL/g1-cong.log
# T2 #81 @c838e062 PASS 103/103 — terminal 8×16 tiếng Việt (KT-780) đi qua cổng đầy đủ
# gate-steps registered=103 ran=103 skipped=0 failed=0
# step-time-total  1076779 ms  TỔNG gate --fast (T2)
```

```text scope=agent/JOURNAL/g1-cong.log
# T2 #80 @1235eee6 PASS 103/103 — test phủ đủ chữ tiếng Việt (KT-773) đi qua cổng đầy đủ
# gate-steps registered=103 ran=103 skipped=0 failed=0
# step-time-total  1063251 ms  TỔNG gate --fast (T2)
```

```text scope=agent/JOURNAL/g1-cong.log
# T2 #73 @3b62de19 PASS (KT-757 font 16 đấu vào cả hai renderer)
# step-time-total  1094543 ms  TỔNG gate --fast (T2)
# gate-steps registered=103 ran=103 skipped=0 failed=0
```

```text scope=agent/JOURNAL/g1-cong.log
# T2 #74 @d2df4c72 FAIL 102/103 — 1 bước đỏ là FLAKE đã phân loại `T-INFRA` (D2-07, chạy lại MỘT lần)
# gate-steps registered=103 ran=103 skipped=0 failed=1
# step-time-total  1107926 ms  TỔNG gate --fast (T2)
```

```text scope=agent/JOURNAL/g1-cong.log
# T2 #79 @b79338c0 PASS 103/103 — LTO fat (KT-771) đi qua cổng đầy đủ
# gate-steps registered=103 ran=103 skipped=0 failed=0
# step-time-total  1062058 ms  TỔNG gate --fast (T2)
```

```text scope=agent/JOURNAL/g1-cong.log
# T2 #78 @411d6d59 PASS 103/103 — bản sửa ack đơn điệu (KT-769) đi qua cổng đầy đủ
# gate-steps registered=103 ran=103 skipped=0 failed=0
# step-time-total  1073025 ms  TỔNG gate --fast (T2)
# product-smp trong cổng: `ok 33 - smp4: # tlb timeouts=0`, `ok 51 - smp8: # tlb timeouts=0`,
#   `# product-smp: tlb remote=1 shootdowns=45 acks=315 timeouts=0`, `ok 54 - targets=315 = acks`
```

```text scope=agent/JOURNAL/g1-cong.log
# T2 #76 @f31317e6 PASS 103/103 — ca QEMU **UI trong guest** xanh trong cổng (KT-760/765)
# gate-steps registered=103 ran=103 skipped=0 failed=0
# step-time-total  1064731 ms  TỔNG gate --fast (T2)
# ca UI: `ok 4 - gpu.sh: cây Semantic UI trong guest bằng font 16×16 (PPM có chữ tiếng Việt/CJK, mực khớp evidence)`
```

```text scope=agent/JOURNAL/g1-cong.log
# transcript sống `uigw-live.sh --all --seconds 10` @fa5a0e38 — chạy lại sau KT-778 (vá 2 lỗi vẽ) và KT-780 (terminal 8×16)
# live: render ok 1844048 B ⇒ /tmp/uigw-all.png
# live: OK — shell thật trả về danh sách tiến trình, khung Snapshot đi qua bridge
# lines=74 rc=0 — **giống hệt** hai lượt trước ⇒ các bản vá không đổi hành vi UI
```

```text scope=agent/JOURNAL/g1-cong.log
# transcript sống `uigw-live.sh --all --seconds 10` @32dc7265 — chạy lại trên HEAD cuối (sau KT-769 ack + KT-771 LTO)
# live: render ok 1844048 B ⇒ /tmp/uigw-all.png
# live: OK — shell thật trả về danh sách tiến trình, khung Snapshot đi qua bridge
# lines=74 rc=0 — **giống hệt** lượt @85347cbd (cùng số dòng, cùng 1844048 B) ⇒ LTO + sửa ack KHÔNG đổi hành vi UI
```

```text scope=agent/JOURNAL/g1-cong.log
# transcript sống `uigw-live.sh --all --seconds 10` @85347cbd — chạy lại sau KT-751..765 (bản cũ trước các lát đó)
# live: render ok 1844048 B ⇒ /tmp/uigw-all.png
# live: OK — shell thật trả về danh sách tiến trình, khung Snapshot đi qua bridge
# lines=74 rc=0 (transcript đầy đủ: agent/JOURNAL/g1-live-all.log)
```

```text scope=agent/JOURNAL/g1-cong.log
# build: algo=kt134-v6 inputs=7251d0e509fc14cf dirty=0
```

```text scope=agent/JOURNAL/g1-cong.log
# nightly run=nightly-20261214-171912-496e9def head=496e9def dirty=0
# step=l1 rc=0 wall_ms=560000 label=L1-full (hợp đồng K6: 100.000 seed × smp 1,2,4,8 = 400.000) log=step-1-l1.log
# step=miri rc=0 wall_ms=765000 label=Miri (tập chọn KT-17/KT-23..KT-43, D2-47(a)) log=step-2-miri.log
# step=mutation rc=0 wall_ms=2841000 label=Đột biến (`v2 mutants --all --jobs 1`: 41 mục = selfbreak + 40 đột biến / 60 khai báo đã thay thế, §9.9) log=step-3-mutation.log
# build: algo=kt134-v6 inputs=37a4daf85a4f10c7 dirty=0
# result=PASS
```

```text scope=agent/JOURNAL/g1-cong.log
# nightly run=nightly-20261214-152417-cb8301fb head=cb8301fb dirty=0
# step=l1 rc=0 wall_ms=562000 label=L1-full (hợp đồng K6: 100.000 seed × smp 1,2,4,8 = 400.000) log=step-1-l1.log
# step=miri rc=0 wall_ms=1098000 label=Miri (tập chọn KT-17/KT-23..KT-43, D2-47(a)) log=step-2-miri.log
# step=mutation rc=0 wall_ms=3048000 label=Đột biến (`v2 mutants --all --jobs 1`: 41 mục = selfbreak + 40 đột biến / 60 khai báo đã thay thế, §9.9) log=step-3-mutation.log
# build: algo=kt134-v6 inputs=0a39513a633b14d9 dirty=0
# result=PASS
```

```text scope=agent/JOURNAL/g1-cong.log
# nightly run=nightly-20261214-125755-05b7f766 head=05b7f766 dirty=0
# step=l1 rc=0 wall_ms=560000 label=L1-full (hợp đồng K6: 100.000 seed × smp 1,2,4,8 = 400.000) log=step-1-l1.log
# step=miri rc=0 wall_ms=1255000 label=Miri (tập chọn KT-17/KT-23..KT-43, D2-47(a)) log=step-2-miri.log
# step=mutation rc=0 wall_ms=3086000 label=Đột biến (`v2 mutants --all --jobs 1`: 41 mục = selfbreak + 40 đột biến / 60 khai báo đã thay thế, §9.9) log=step-3-mutation.log
# build: algo=kt134-v6 inputs=1ca6807a36c9babb dirty=0
# result=PASS
```

```text scope=agent/JOURNAL/g1-cong.log
# nightly run=nightly-20261214-110151-19643867 head=19643867 dirty=0
# step=l1 rc=0 wall_ms=559000 label=L1-full (hợp đồng K6: 100.000 seed × smp 1,2,4,8 = 400.000) log=step-1-l1.log
# step=miri rc=0 wall_ms=998000 label=Miri (tập chọn KT-17/KT-23..KT-43, D2-47(a)) log=step-2-miri.log
# step=mutation rc=0 wall_ms=3083000 label=Đột biến (`v2 mutants --all --jobs 1`: 41 mục = selfbreak + 40 đột biến / 60 khai báo đã thay thế, §9.9) log=step-3-mutation.log
# build: algo=kt134-v6 inputs=1ca6807a36c9babb dirty=0
# result=PASS
```

```text scope=agent/JOURNAL/g1-cong.log
# nightly run=nightly-20261214-091245-97a0f8da head=97a0f8da dirty=0
# step=l1 rc=0 wall_ms=563000 label=L1-full (hợp đồng K6: 100.000 seed × smp 1,2,4,8 = 400.000) log=step-1-l1.log
# step=miri rc=0 wall_ms=941000 label=Miri (tập chọn KT-17/KT-23..KT-43, D2-47(a)) log=step-2-miri.log
# step=mutation rc=0 wall_ms=3074000 label=Đột biến (`v2 mutants --all --jobs 1`: 41 mục = selfbreak + 40 đột biến / 60 khai báo đã thay thế, §9.9) log=step-3-mutation.log
# build: algo=kt134-v6 inputs=f49c6392868cc471 dirty=0
# result=PASS
```

```text scope=agent/JOURNAL/g1-cong.log
# step=l1 rc=0 wall_ms=1052000 label=L1-full (hợp đồng K6: 100.000 seed × smp 1,2,4,8 = 400.000) log=step-1-l1.log
# step=miri rc=0 wall_ms=1772000 label=Miri (tập chọn KT-17/KT-23..KT-43, D2-47(a)) log=step-2-miri.log
# step=mutation rc=0 wall_ms=3093000 label=Đột biến (`v2 mutants --all --jobs 1`: 41 mục = selfbreak + 40 đột biến / 60 khai báo đã thay thế, §9.9) log=step-3-mutation.log
# result=PASS
```


```text scope=agent/JOURNAL/g1-cong.log
# resume: last_seq=2 delta_after_ack=0 nodes=13 snapshot=0 snapshot_seen=1 overflow=300 text_ok=1
# write: role=remote&id=9 lease=rejected:Forbidden outcome=no-lease
# write: role=local lease=ok outcome=ok
# render: nodes=13 out=/tmp/g5-ui.png fmt=png bytes=1844048
```

## 2b. Hai lỗi thật đã sửa trong đợt này

* **Khử trùng lặp nuốt lệnh**: cache theo `actor` khiến hai client `local` cùng `action_id` coi nhau là
  “gửi lại” ⇒ `Ack` mà không chạy. Nay khoá theo `(Actor, ClientId)`.
* **Prompt-gate chết cứng**: hub nối console sau khi guest đã in lời nhắc ⇒ không bao giờ gửi lệnh.
  Nay có poll “bootstrap” sau khoảng lặng, lệnh browser xếp hàng tới prompt.

## 3. Trạng thái pha (định nghĩa ở `docs/ROADMAP.md`)

| Pha | Trạng thái | Còn thiếu để “xong” |
|---|---|---|
| G1 | **ĐẠT** | — |
| G2 | một phần | terminal hai chiều + `Files (guest)` open/delete đã có; resize/stream thật cần `DM-04` (`termsrv`) |
| G3 | một phần | hai tab + reconnect delta/Snapshot đã có; file manager trên `fssrv` (**`DM-05`**) và nhiều phiên hơn |
| G4 | một phần | rate limit, phá huỷ hai pha, scope, audit JSONL đã có; audit **bền trên `fssrv`** = `DM-11` |
| G5 | **ĐẠT mức QEMU** | SVG + PNG host bằng font 16×16 (Việt đủ dấu + CJK); renderer **trong guest** (`gpusrv::render`) xanh trong cổng — `gpu.sh` ca UI, PPM riêng `ui.ppm`, `ui_ppm.py` (`KT-760`); web **đã** responsive (`viewport` + `@media` một cột) |

## 3b. Gốc thứ hai của `DM-09` đã vá (`KT-769`)

Dấu hiệu timeout TLB và thiếu ack của `product-smp` có **nhiều** gốc; gốc thứ hai
là bất biến **đơn điệu của ack**: hai đường tự-ack của hart gọi dùng `ACKED[me].store(seq)`, nên
khi hart đó đã ack một `seq` **cao hơn** (yêu cầu nhận từ hart khác) rồi mới tự flush với `seq`
thấp hơn (lấy trước khi bị ngắt), ack bị **hạ** và người chờ `seq` cao hơn `TimedOut` oan — dù
hart đã flush thật. Nay mọi đường ghi đi qua `vifast_sync::ack_publish` (`fetch_max`), có **ba ca
đỏ-trước** khẳng định cả *không hạ* lẫn *vẫn tiến*.

```text scope=agent/JOURNAL/g1-cong.log
# KT-769 (DM-09) — đỏ-trước: `vifast-sync` với bản `store` cũ: `test result: FAILED. 4 passed; 3 failed` (3 ca ack đơn điệu)
# KT-769 (DM-09) — xanh sau `fetch_max`: `test result: ok. 7 passed; 0 failed`
# KT-769 — `product-smp` trên ảnh build tường minh với bản sửa (mtime 17:32:11, elf=1082024 B): 4/4 lượt
#          `ok 33 - smp4: # tlb timeouts=0` + `ok 51 - smp8: # tlb timeouts=0` (run7..run10)
# KT-769 — đầy đủ ack: `# product-smp: tlb remote=1 shootdowns=45 acks=315 timeouts=0` + `ok 53 - targets=315 = acks (không mất ack TLB)`
```

## 3c. Ngân sách trang của ảnh guest: LTO fat (`KT-771`)

Ảnh `gpu_qemu` từng **sát trần** `MAX_INIT_PAGES` (bảng font 16×16 đầy đủ làm nó vượt — `KT-760`).
Đòn bẩy rẻ nhất là **LTO fat** cho riêng ảnh này (tiền lệ block FS đã đo giảm ~12%): bật
`embed-bitcode=yes` ở **mọi** rlib tham gia link + `-C lto=fat` ở bước link ⇒ elf nhỏ đi **đúng hai
trang**, và **bốn** TAP của `gpu.sh` (bốn vùng màu, terminal 8×8, ảnh gộp phím→pixel, cây UI 16×16)
vẫn xanh. Không nới trần nào.

```text scope=agent/JOURNAL/g1-cong.log
# KT-771 — LTO fat cho riêng ảnh `gpu_qemu` (ngân sách `MAX_INIT_PAGES` đã kín): `gpu_qemu.elf 86368 B → 78176 B`
#   (giảm 8192 B = 2 trang; 22 trang → 20 trang). Ca QEMU kiểm lại: `bash test/boot/gpu.sh` → cả 4 TAP xanh:
#   `ok 1 - gpu.sh: virtio-gpu vẽ ở U-mode …`, `ok 2 - … terminal đồ hoạ 80×24 …`,
#   `ok 3 - … ảnh gộp product-gpu-input …`, `ok 4 - … cây Semantic UI trong guest bằng font 16×16 …`
```

Chỗ dư này **chưa** dùng để nhét khối CJK vào guest: bảng CJK nén tốt nhất (sparse, đo thật) vẫn
lớn hơn số dư cộng thêm code giải mã — muốn CJK trong ảnh guest thì cần **Demand Ticket** cho
ngân sách trang hoặc cơ chế nạp font từ đĩa (`DM-02`/`DM-04`), không phải một bản vá nhỏ.

## 3d. Phủ ký tự tiếng Việt (`KT-773`)

Bất biến của "OS tiếng Việt là chính" được **máy kiểm**: bảng 16×16 phải phủ đủ mọi nguyên âm ×
đủ thanh điệu + `đ`/`Đ`. Sáu nguyên âm dạng **không dấu** (`a e i o u y`) là ASCII nên đi qua đường
`FONT_8X8` phóng 2× — vẫn phải vẽ được, không rơi vào dấu `?`. Ca đỏ-trước: thêm một ký tự ngoài
bảng (U+A66E) thì test đỏ đúng thông điệp; bảng hiện tại xanh.

```text scope=agent/JOURNAL/g1-cong.log
# KT-773 — bảng 16×16 phủ ĐỦ 74 ký tự tiếng Việt (12 nguyên âm × 6 thanh + đ/Đ); 6 nguyên âm không dấu đi qua 8×8 phóng 2×
#   đỏ-trước: thêm một ký tự ngoài bảng (U+A66E) ⇒ `bảng 16×16 thiếu glyph tiếng Việt: ['ꙮ'] (tổng ký tự kiểm: 75)` + `test result: FAILED. 0 passed; 1 failed`
#   xanh: `test font16_phu_du_toan_bo_chu_tieng_viet ... ok` + `test result: ok. 41 passed; 0 failed`
```

**Giới hạn còn lại**: terminal (lưới ký tự rộng) vẫn dùng glyph 8×8 nên **không** hiện được dấu —
đo thử DejaVu ở cỡ ô nhỏ thấy dấu nhoè ở chữ nhiều dấu, nên cỡ đó **không đủ**; đã mở `DM-12` (đổi cỡ ô
sang 8×16 giữ nguyên số cột, hoặc lớp phủ 16×16), không phải bản vá nhỏ.

## 3e. Web responsive được máy kiểm (`KT-775`)

G5 có vế "Mobile": trang `tools/vifast-uigw/web/index.html` **đã** responsive (`viewport` + một
`@media` đổi `grid-template-columns` về một cột). Tính năng này từng **không** có test nên một lần
dọn CSS là mất âm thầm; nay có ca kiểm: bỏ khối `@media` thì test đỏ, trang hiện tại thì xanh.
Theo `scope`, thay đổi chỉ chạm tầng UI Gateway ⇒ `T2=batched`, `NIGHTLY=reuse-ok` (`D2-371`).

```text scope=agent/JOURNAL/g1-cong.log
# KT-775 — web ĐÃ responsive (`viewport` + `@media (max-width: 820px)` đổi grid về một cột); thêm test máy kiểm
#   đỏ-trước: bỏ khối `@media` khỏi `tools/vifast-uigw/web/index.html` ⇒ `test result: FAILED. 0 passed; 1 failed`
#   xanh: `test web_index_co_viewport_va_media_responsive ... ok` + `test result: ok. 1 passed; 0 failed`
```

## 3f. Hai lỗi vẽ thật của renderer guest (`KT-778`)

Rà **độ phủ test** (không phải đọc cảm tính) tìm ra hai lỗi đang xảy ra trong ảnh guest, cả hai đều
**im lặng** — không lỗi, không log, ảnh chụp ca QEMU vẫn xanh vì bộ chấm chỉ chấm ba điểm hình học:

* **Con của `List` tràn phải, đè viền**: con được thụt vào một glyph (`x + GLYPH16_W`) nhưng vẫn
   nhận bề ngang tính cho cả cửa sổ ⇒ chuỗi dài nhất kết thúc **ngoài viền phải**.
   Đo được số pixel màu chữ nằm ngoài cửa sổ (khối `scope=` dưới). Sửa: cấp bề ngang hẹp hơn đúng một glyph.
* **Tiêu đề cửa sổ mất trắng khi nhãn dài**: `draw_text16` kiểm biên **fail-closed** (từ chối cả
   khối) và `try_text` nuốt lỗi ⇒ nhãn dài ra **không pixel nào** của tiêu đề. Sửa: cắt nhãn theo bề ngang.

```text scope=agent/JOURNAL/g1-cong.log
# KT-778 — hai lỗi VẼ THẬT của renderer guest, phát hiện bằng rà độ phủ test (audit chỉ-đọc):
#   (1) con của `List` thụt 1 glyph nhưng vẫn nhận `text_w` của cả cửa sổ ⇒ chuỗi dài kết thúc ở 632 px
#       trong khi viền phải ở 623 ⇒ đè viền + tràn ngoài cửa sổ, im lặng;
#   (2) nhãn `Window` dài ⇒ `draw_text16` từ chối CẢ KHỐI (fail-closed) và `try_text` nuốt lỗi ⇒ tiêu đề mất trắng.
#   đỏ-trước: `có 36 pixel màu chữ ListItem ở x >= 624 (ngoài cửa sổ)` + `tiêu đề cửa sổ dài ra 0 pixel`
#              ⇒ `test result: FAILED. 6 passed; 2 failed`
#   xanh sau sửa: `test list_con_khong_tran_ra_ngoai_cua_so ... ok`, `test nhan_window_dai_van_hien_trong_cua_so ... ok`
#              ⇒ `test result: ok. 8 passed; 0 failed`; cả bộ gpusrv `17 + 8 + 19` xanh
#   QEMU sau sửa: `bash test/boot/gpu.sh` → 4 TAP xanh (ca UI `ok 4` vẫn khớp mực evidence)
```

## 3g. Terminal tiếng Việt — ô **8×16** (`KT-780`, đóng `DM-12`)

Terminal lưới ký tự từng vẽ bằng ô **vuông** nên byte ngoài ASCII trả glyph rỗng: không cách nào
hiện tiếng Việt có dấu. Chỗ thiếu **không** phải bề rộng — bề rộng nhỏ vẫn đủ nét; cái thiếu là
**chiều cao**, để dấu thanh ở trên và dấu nặng ở dưới của **cùng một chữ** (`ộ`) có chỗ riêng.

Vì vậy: bảng `FONT8X16` (**ASCII in được + toàn bộ ký tự Việt**) đặt **song song** bảng vuông cũ —
`gpu_console` và mọi mốc cũ **không đổi một pixel**. `term.rs` giải **UTF-8** rồi ánh xạ ký tự →
mã ô (`0x80..` cho chữ Việt), vẫn **một byte mỗi ô** (đổi sang `u16` mỗi ô sẽ phình quá stack
U-mode). Lưới cột × dòng nhân chiều cao mới vẫn nằm trong khung framebuffer.

```text scope=agent/JOURNAL/g1-cong.log
# KT-780 (DM-12) — terminal 80×24 chuyển ô **8×8 → 8×16** để hiện được tiếng Việt đủ dấu
#   bảng mới: 95 ASCII + 68 ký tự Việt = 163 glyph × 16 B = 2608 B (`.rodata`); bảng 8×8 GIỮ NGUYÊN
#   (gpu_console + mọi mốc cũ không đổi); `term.rs` giải UTF-8 → mã ô `0x80..` (1 byte/ô như cũ)
#   bộ chấm: `python3.12 test/boot/term_ppm.py --selftest` → `15/15`; gpu.sh → 4 TAP xanh
#   QEMU thật: `# term: screen cols=80 rows=24 … ink=5705 model=5705 sha=019cf37951cb40f4 kbd=0x1052 ok=1`
#   elf: `gpu_qemu.elf 82272 B` = 21 trang (ngân sách 23; không nới trần nào)
```

## 3h. Bảng 8×16 phủ thêm dấu câu/tiền tệ (`KT-784`)

Sau `KT-780`, ký tự ngoài ASCII và ngoài chữ Việt vẫn hiện `?` — trong đó có những thứ văn bản tiếng
Việt dùng hằng ngày: gạch ngang dài, ngoặc kép cong, ellipsis, bullet, ký hiệu đồng. Nay bảng có
thêm khối **dấu câu/tiền tệ** (mã ô kế tiếp dải Việt), nên câu như `ViFastOS — hệ điều hành học thuật.`
hiện đúng dấu gạch ngang thay vì `?`. Ký tự **ngoài** các khối đó vẫn `?` (fail-closed, có đếm).

```text scope=agent/JOURNAL/g1-cong.log
# KT-784 — bảng 8×16 thêm 15 dấu câu/tiền tệ hay gặp trong văn bản tiếng Việt (mã ô 0xC4..0xD2)
#   `— – “ ” ‘ ’ … • ₫ € £ ¥ ° × ÷` = 15 glyph × 16 B = 240 B; bảng 178 glyph = 2848 B
#   test: `vifast-virtio` toàn bộ xanh; ca mới `dau_cau_tieng_viet_co_o_that` (đòi `₫` phải có ô)
#   QEMU: `bash test/boot/gpu.sh` → 4 TAP xanh; `# term: screen … chars=786 ink=5961 model=5961 … ok=1`
#   elf: `gpu_qemu.elf 82272 B` = 21 trang (ngân sách 23)
```

## 3j. Sau tái cấu trúc — `check` xanh, T2 #84 xanh, thêm độ phủ thật (`KT-790`/`KT-791`)

Đợt tái cấu trúc `D2-372` kéo theo: thêm test **`vifast-rt`** (trước đây không cổng nào chạy), bật
`--cfg rt_alloc` cho `vifast-u1b-std`/`vifast-urt` để các ca `#[cfg(rt_alloc)]` **thật** chạy, và ba
chỗ **fail-open khi thiếu python3** chuyển thành **fail-closed** (`gpu.sh --red-selftest`,
`product-x86_64` D2-80, `run-x86_64` digest). Hai selftest đỏ đã sửa: `persist-umode.sh` thêm chuẩn
phân loại `qg_infra` (F7, mã riêng của T-INFRA) và `measure-key` ca đo "không đặt biến" chạy trong môi trường sạch
⇒ `t0 --selftest` từ FAIL lên **PASS**.

```text scope=agent/JOURNAL/g1-cong.log
# T2 #84 @714707de PASS 103/103 — D2-372: cắt guides, thêm test vifast-rt/u1b-std/urt (rt_alloc), 3 fail-closed python3
# measure-key: commit=714707de0777d2fbea110836b6f5148b4cfa6b04 build-inputs=fac03fc3d3831d53 kernel-inputs=9ad57d3ae2a85cec dirty=0 untracked=0 toolchain=1.100.0 seeds=1000
# gate-steps registered=103 ran=103 skipped=0 failed=0
# gate-wall 1060576 ms (1060.6 s)   ← T2 #83: 1064.7 s; T2 #82: 1129.0 s
```

## 3k. Nightly #18 xanh sau tái cấu trúc (`KT-793`)

```text scope=agent/JOURNAL/g1-cong.log
# nightly run=nightly-20261214-210042-8cb690d3 head=8cb690d3 dirty=0
# step=l1 rc=0 wall_ms=563000 label=L1-full (hợp đồng K6: 100.000 seed × smp 1,2,4,8 = 400.000) log=step-1-l1.log
# step=miri rc=0 wall_ms=769000 label=Miri (tập chọn KT-17/KT-23..KT-43, D2-47(a)) log=step-2-miri.log
# step=mutation rc=0 wall_ms=2963000 label=Đột biến (`v2 mutants --all --jobs 1`: 41 mục = selfbreak + 40 đột biến / 60 khai báo đã thay thế, §9.9) log=step-3-mutation.log
# build: algo=kt134-v6 inputs=fac03fc3d3831d53 dirty=0
# result=PASS
```

## 3l. Tối ưu clippy kbin song song (`KT-798`) — `check` nhanh hơn khoảng bốn mươi phần trăm

Phân tích nút cổ chai (kế hoạch + số đo ở `agent/JOURNAL/ke-hoach-toi-uu-cong.md`): các lượt clippy
kernel chiếm gần hết `check`; **nhóm kbin** gánh phần lớn thời gian (đo tay vài giây/lượt, target dir
mới nguội chỉ chậm thêm chút). Cho vòng kbin chạy **ba nhóm song song**, mỗi nhóm `CARGO_TARGET_DIR`
riêng (`<target>/clippy-kernel-kbin-<k>`), chia round-robin; **cùng toàn bộ tổ hợp, cùng `-D warnings`**;
gom rc cả ba nhóm. Kết quả đo thật:

```text scope=agent/JOURNAL/g1-cong.log
# check sau tối ưu D2-372 (clippy kbin 34 lượt → 3 nhóm song song, target dir riêng) — PASS
# # step-time workspace kernel: clippy host-testable (KT-409) 127419 ms
# # gate-wall 179720 ms (179.7 s)
# # gate-lane-time main=43346 ms F=62779 ms A=173923 ms D=36870 ms E=65171 ms B=21963 ms C=62444 ms sau=4788 ms
```

Trước tối ưu: wall và bước clippy kernel đều gấp đôi (số cũ ở `agent/JOURNAL/g1-cong.log` ngay trên khối này) ⇒ giảm mạnh cả hai.

## 3m. Xác nhận cổng sau tối ưu clippy (`KT-798`): T2 #85 xanh, nightly #18 tái dùng được

```text scope=agent/JOURNAL/g1-cong.log
# T2 #85 @1658d3c9 PASS 103/103 — D2-372/KT-798: clippy kbin 3 nhóm song song (target dir riêng)
# measure-key: commit=1658d3c9efb85a1b2611f4e5ac12fe650ae7b3ac build-inputs=fac03fc3d3831d53 kernel-inputs=9ad57d3ae2a85cec dirty=0 untracked=0 toolchain=1.100.0 seeds=1000
# gate-steps registered=103 ran=103 skipped=0 failed=0
# gate-wall 914233 ms (914.2 s)   ← T2 #84: 1060.6 s; T2 #83: 1064.7 s; T2 #82: 1129.0 s
```

`measure-key` của #85 **trùng** #84 ⇒ đổi `bin/lib/steps_check.sh` **không** vào `kernel-inputs`; `./bin/vifast scope --since 8cb690d3` in `NIGHTLY=reuse-ok`, `kernel-inputs=9ad57d3ae2a85cec` ⇒ **nightly #18 còn hiệu lực**, không cần chạy lại. T2 #85 giảm so #84 nhờ tối ưu clippy; tổng từ #82 tới #85 giảm khoảng một phần năm; `check` giảm khoảng bốn phần mười (số ở khối trên và `g1-cong.log`).

## 3n. Đóng nợ comment `bin/` (`KT-799`) — T2 #86 xanh, nightly tái dùng

```text scope=agent/JOURNAL/g1-cong.log
# T2 #86 @1fb364b2 PASS 103/103 — KT-799: đóng nợ 9 (comment bin/: consts 92→103, 37→45; gate 18→26; AGENTS §9→§7)
# measure-key: commit=1fb364b2a67bff52bf7c68f03c3e8915f22023a9 build-inputs=fac03fc3d3831d53 kernel-inputs=9ad57d3ae2a85cec dirty=0 untracked=0 toolchain=1.100.0 seeds=1000
# gate-steps registered=103 ran=103 skipped=0 failed=0
# gate-wall 915450 ms (915.5 s)   ← T2 #85: 914.2 s; T2 #84: 1060.6 s
# check trên cùng commit: wall 163916 ms (163.9 s)
```

`measure-key` vẫn trùng các lượt trước ⇒ chỉ comment nên `kernel-inputs` không đổi, **nightly #18 còn hiệu lực**.

## 4. Quyết định còn hiệu lực cho đợt này

* **Mặc định không sửa `kernel/`, không sửa `spec/`**: mọi thứ chạy qua console + tầng 4–5.
  **Ngoại lệ đã dùng**: `KT-769` sửa **lõi** `kernel/vifast-plat-riscv64/src/tlb.rs` (ack shootdown phải
  đơn điệu) — đây là **sửa lỗi đúng đắn**, có ba ca đỏ-trước + `product-smp` chứng minh + T2/nightly đầy đủ.
* `DM-02` (thêm slot tiến trình cho `user/uigw`) **chưa cần**: chưa có yêu cầu stream/resize.
* Thay đổi kernel chỉ khi có **DM** kèm test đỏ-trước từ tầng trên (`D2-371`).

## 5. Việc nên làm tiếp (theo thứ tự giá trị)

* Renderer **thường trú** hai chiều (`gpusrv` + `inputsrv` nhận event sống) — `DM-02`/`DM-04`; bản one-shot đã xong (`KT-760`).
* `DM-11`: audit bền trên `fssrv` (đang ghi JSONL ở host).
* `DM-04`/`DM-05` khi cần terminal stream / file manager thật trong ảnh.
* **`DM-12`** — terminal tiếng Việt: glyph 8×8 **không đủ** dấu (đo thật); phải đổi cỡ ô hoặc thêm lớp phủ 16×16.
* Kiểm thị giác web UI (hiện đã kiểm bằng assertion HTTP, chưa chụp màn hình trong CI).

## 6. Điểm vào tài liệu

* Kiến trúc: `docs/hien-trang/05-ui-gateway.md`, `agent/JOURNAL/kien-truc-headless-ui-gateway.md`.
* Nhật ký chi tiết từng mốc: `agent/JOURNAL/g1a-bridge.md`.
* Trạng thái + cổng: `agent/STATE.md`.
