# KT-880 — IME native Terminal/Editor (Telex/VNI) + dịch vụ IME tái dùng

- **Worktree**: `/Users/mps/dvchd/wt-kt880`, nhánh `task/kt880`, base `b8c2e8377`.
- **Thời gian**: bắt đầu 19:56 JST, kết thúc 21:03 JST (≈67 phút). Không commit/push/merge.
- **QEMU**: 1 con một lúc cho task này, dùng `qemu_guard.sh`; không `pkill` toàn cục. KT-872 chạy song song ngoài task.
- **Ngoài T2**: không thêm bước vào `test/boot/expected.txt` (T2 giữ nguyên 118); không chạy T2/nightly.

## 1. Thay đổi

| Tệp | Nội dung |
|---|---|
| `user/uigw/src/ime.rs` (mới, 610 dòng) | Dịch vụ IME host-testable: `ViFastKeyEngine` (`vifast_gateway_core::ime::{ImeEngine,ImeSession}`) bọc `vfk_core::Composer`; `ImeService` (mode Off/Telex/VNI, gating `FieldKind::compose()`, modifier từ `KeyCode`, preedit ≤128 B, ≤24 phím thô tự chốt, `take_commit`/`take_replace`, toggle, set_field huỷ preedit, đếm). |
| `user/uigw/tests/ime.rs` (mới, 415 dòng) | 11 test host: toggle Alt+I; Telex `tieengs`→`tiếng`, `Vieejt`→`Việt`; VNI `tie61ng`, `Vie65t`; Backspace sửa từ (`tieengss`→`tiếng`); biên 24 phím (`b`×30); gating Password/Url/Number/None vs Terminal/Editor/Text; cancel khi đổi field/Esc/toggle; Tab/Ctrl cancel; engine giả Replace/Ignore; adapter conformance. |
| `user/uigw/src/lib.rs`, `user/uigw/Cargo.toml`, `user/Cargo.lock` | `pub mod ime;` + path dep `vfk-core` (kéo `vi-syllable`, `arrayvec` đã có trong lock root). |
| `user/gpusrv/src/render.rs` | `ImeView`; `status_line` thêm ` ime=<mode>` + `[preedit]` **chỉ khi mode ≠ Off hoặc preedit không rỗng** (giữ nguyên pixel mặc định Off); `render_desktop_with_ime`/`render_desktop_static_with_ime`; wrapper cũ delegate `None`. |
| `user/programs/termsrv_qemu/desktop_ime.rs` (mới, 225 dòng) | Tích hợp guest: `ImeState`, `ime_field_kind` (modal⇒None, Editor⇒Editor, focus Terminal⇒Terminal, còn lại None), `preedit_diff` (pop+insert theo `char_indices().peekable()`), `ime_editor_apply`, `ime_sync_editor`, `ime_cancel`, `ime_handle_event` (nhận `EV_KEY` thô trước `TermIn`). Commit Terminal→`srv.push_input`; commit Editor→thay preedit trong buffer. Marker chỉ `len`/`dseq`/`daudit`/`heap`, **không nội dung**. |
| `user/programs/termsrv_qemu/main.rs`, `desktop.rs`, `desktop_ui.rs` | Thêm module/field/khởi tạo; render `ImeView`; chặn `EV_KEY` trong `poll_keyboard`; gọi `ime_cancel()` khi mở Editor/đổi UI action/đóng Editor. |
| `kernel/vifast-kbin-riscv64/build_desktop.rs` | Engine (`arrayvec`, `vi_syllable`, `vfk_core`) **luôn** link idx 0..2; dịch chỉ số libs/extern; bỏ `probe_libs` riêng (probe feature chỉ thêm `vfk_probe.rs`); thêm `desktop_ime.rs` + `uigw/src/ime.rs` vào `KT742_WATCH`/remap. |
| `test/boot/kt880-ime.sh` (mới, 520 dòng) | Harness QEMU ngoài T2: 21 TAP, 1 boot `product-desktop,app-rig`, HMP `sendkey`, kiểm Terminal/Editor Telex+VNI, sửa từ, toggle Off, heap, gating, marker/audit, ratchet. |

### Toggle & hành vi
- **`Alt+I`** vòng `Off → Telex → VNI → Off`; không đụng `Alt+P/T/O/R/E/C/V/S`.
- Trong preedit: Backspace xoá phím thô cuối; Esc/Tab/Ctrl/Alt/mất focus huỷ preedit; Enter/space/dấu câu/điều hướng chốt preedit rồi pass; VNI 1–9 compose; phím lạ pass không mất.
- Native v0.1 chưa có ô Password/URL/Number ⇒ gating các field đó chứng minh ở `ImeService` + host test, **không bịa UI**.

## 2. Bằng chứng máy

### 2.1 Host tests
```
$ cargo test --manifest-path user/Cargo.toml -p vifast-uigw-guest --test ime
running 11 tests
test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```
Lưu: `host-ime-test.log`. Bằng chứng đỏ-trước (không lưu tệp): trước khi tạo `ime.rs`, test không biên dịch — `unresolved import vifast_uigw_guest::ime` (E0432) tại `user/uigw/tests/ime.rs`; sau khi thêm module mới xanh 11/11.

```
$ RUSTFLAGS="--cfg rt_alloc" cargo test --manifest-path user/Cargo.toml -p vifast-gpusrv
test result: ok. 30 passed; ...
test result: ok. 26 passed; ...
```
Lưu: `host-gpusrv-test.log` (0 failed).

### 2.2 `./bin/vifast check`
```
$ PATH="$HOME/.cargo/bin:$PATH" ./bin/vifast check
# step-time-total   289969 ms  TỔNG check
CHECK_RC=0
```
Lưu: `vifast-check.log` (fmt root+user/lockfile/ABI/IDL/evidence đều qua).

### 2.3 Harness KT-880 (`test/boot/kt880-ime.sh`)
Ảnh `product-desktop,app-rig`; 1 QEMU; log `/tmp/kt880-ime-run4`; TAP:
```
ok 1 boot ... ready heap=12688/65536 < 57344/65536
ok 2 Alt+I bật Telex (marker ime: mode=telex)
ok 3 Terminal Telex: preedit hiển thị ('tiếng'=7 B, 'Việt'=6 B, chỉ len)
ok 4 Terminal Telex: chốt đúng 'tiếng' + 'Việt' (commit len=7/6)
ok 5 Terminal Telex: shell thật nhận 'echo tiếng Việt' và in kết quả
ok 6 raw key 'tieengs' KHÔNG xuất hiện trong serial (preedit không lọt ra log/shell)
ok 7 Terminal VNI: 'tie61ng'/'Vie65t' chốt tiếng/Việt (commit len=7/6 lần 2)
ok 8 Alt+I chuyển Telex → VNI (marker ime: mode=vni)
ok 9 raw key VNI ('tie61ng'/'Vie65t') không có trong serial
ok 10 Alt+I từ VNI về Off (marker ime: mode=off)
ok 11 tắt toggle: gõ ASCII 'echo ascii' chạy shell, không thêm preedit/commit
ok 12 Terminal sửa từ: 'tieengss' + Backspace ⇒ 'tiếng' (shell echo đúng, không thừa s)
ok 13 heap bounded: 5 chu kỳ compose+Backspace, heap preedit đầu=cuối (25320/65536 = 25320/65536)
ok 14 Editor Telex: 'tieengss'+Backspace+Space+'Vieejt'+Enter ⇒ lưu len=30 rồi đóng (15 gốc + 7 + 1 + 6 + newline)
ok 15 Editor VNI: 'tie61ng'+Space+'Vie65t'+Enter ⇒ lưu len=45 rồi đóng (cộng thêm 7+1+6+newline)
ok 16 gating: field None (focus Files) + mode VNI ⇒ không preedit/commit
ok 17 Editor lưu đĩa đúng từng byte: 'ViFast desktop\ntiếng Việt\ntiếng Việt\n'
ok 18 marker IME chỉ có len/dseq/daudit/heap (không nội dung); mọi lời gọi IME có dseq=0 daudit=0 (OK lines=158 groups=15 dseq0=1 daudit0=1)
ok 19 audit.log không chứa raw key/preedit/nội dung ('tieengs'/'tie61ng'/'tiếng'/'Việt' vắng)
ok 20 0 PANIC + 0 u-mode fault trên log (panic=0 fault=0)
ok 21 KT-880 ratchet M3: termsrv_desktop.elf = 126/160 (PT_LOAD=118 + 7 stack + 1 IPC ≤ 140)
# kt880-ime.sh: checks=21 fails=0
```
Lưu: `kt880-ime.tap`, `kt880-ime-serial.log`.

**Bằng chứng preedit/commit/seq/audit (trích serial run4):**
```
# term: ime: mode=telex dseq=0 daudit=0 heap=24920/65536
# term: ime: preedit len=1 dseq=0 daudit=0 heap=25072/65536
...
# term: ime: preedit len=7 dseq=0 daudit=0 heap=25072/65536
# term: ime: commit len=7 dseq=0 daudit=0 heap=24984/65536
# term: ime: preedit len=0 dseq=0 daudit=0 heap=24952/65536
```
- `dseq`/`daudit` đo **trước–sau trong cùng lời gọi `ime_handle_event`** (đơn luồng): mọi dòng `ime:` đều `dseq=0 daudit=0` ⇒ preedit/commit không ghi cây/`seq`/audit. `seq` giữa các từ vẫn đổi do vòng poll khác (process refresh), không phải IME.
- Heap: 5 chu kỳ `tieengs`+7 Backspace trong Terminal: `preedit len=1` đầu = cuối = `25320/65536`; ready `12688/65536`; không panic/fault.
- Nội dung không vào log: `grep -aF tieengs/tie61ng/Vie65t` trên serial = 0; `/audit.log` không chứa `tieengs`,`tie61ng`,`tiếng`,`Việt`; marker `ime:` chỉ có số.
- Editor: `# [UIGW] editor op=save ok=1 path=hello.txt len=30 status=saved`; `len=45`; file đĩa sau khi tắt QEMU đúng từng byte UTF-8.

### 2.4 Probe `vfk-probe` (đổi đường link engine)
Ảnh build `--features product-desktop,vfk-probe` (`vfk_probe.rs` + engine luôn link), chạy lại chính harness KT-880 trên ảnh probe; marker guest:
```
# term: vfk: probe pin=71e1a68 vectors=6/6 composer=1 heap=0/65536 delta=0
```
Harness probe: `kt880-ime-probe.tap` (21/21; check 13 heap `17984/65536` do ảnh không app-rig; check 21 ELF `127/160`). Lưu `kt880-ime-probe.tap`, `kt880-ime-probe-serial.log`.

### 2.5 Hồi quy hiện có (chạy tuần tự, 1 QEMU/lần)
| Harness | Kết quả | Log |
|---|---|---|
| `test/boot/desktop.sh` (KT829_SKIP_BUILD=1) | **21/21** | `reg-desktop.tap` |
| `test/boot/editor.sh` (KT842_SKIP_BUILD=1) | **15/15** | `reg-editor.tap` |
| `test/boot/kt870-app-subtree.sh --no-build` | **18/18**, ELF `126/160` | `reg-kt870.tap` |
| `test/boot/app-rig.sh --no-build` | **18/18** | `reg-apprig.tap` |
| `test/boot/kt865-auth.sh` (KT865_SKIP_BUILD=1) | **15/15** | `reg-auth.tap` |
| `test/boot/guest-direct-web.sh` (KT859_SKIP_BUILD=1, `KT859_UIGW_BIN=target/debug/vifast-uigw`) | **8/8** (lần 1 hụt env path ⇒ chạy lại đúng env) | `reg-web2.tap` |
| `test/boot/desktop-sync.sh` (KT831_SKIP_BUILD=1) | **15/16** — xem T-INFRA | `reg-sync2.tap`, `reg-sync2-serial.log` |

Ghi chú lần chạy đầu `desktop-sync`: lỗi `pair fail profile=agent reason=no-entropy` (`rng: bytes=0 dist=0 ok=0`) khi chạy song song với `./bin/vifast check` (tải máy); lần 2 (sau khi check xong, ảnh `product-desktop` rebuild) qua 14/15 check rồi **check 15 `heap-stability-64k`**: timeout chờ `# shell: echo h07`. Serial h01..h06 đều xanh, heap `30040/65536` ổn định, **không có marker `ime:`**, không PANIC/fault; log bị cắt dòng kiểu `# shell: echo # term: idle tick=310 …` (marker idle tick xen giữa output nhiều `put` của shell) — dấu hiệu flake serial/UI có sẵn, không phải IME. Theo D2-07 ghi `T-INFRA` (không retry thêm để lấy xanh); chưa có bằng chứng base xanh trên đúng máy/lúc này.

## 3. ELF (đo bằng đọc `PT_LOAD` + 7 stack + 1 IPC, thang 160)

| Ảnh | Đường dẫn | Byte | sha256 | Dùng/160 |
|---|---|---|---|---|
| base default (theo giao) | — | — | — | 119/160 |
| `product-desktop` (cuối, sau fmt) | `kernel/target/riscv64gc-unknown-none-elf/release/build/vifast-kbin-riscv64/6cf6cf0b57537913/out/termsrv_desktop.elf` | 410120 | `36096b2a65dac63f6ae43465a9bafe39bf0c5e3b53770546b8332abf5ed39fa4` | **126/160** |
| `product-desktop,app-rig` (lúc chạy harness run4) | `.../5f074c754e64da81/out/termsrv_desktop.elf` | 410120 | `2594d13c910bfed04508f1b66b0d3999782883dc2eccfb9e752a1f746faea395` | **126/160** |
| `product-desktop,vfk-probe` | `.../7f2cfc03fd22a6c2/out/termsrv_desktop.elf` | 414216 | `6cc3b63b4431170be4af489a3345c7d8ce5d5443dc0d19cfe025be7cf8689ec5` | **127/160** |

- M3 ≤140 đạt; mục tiêu ≤133 đạt; trần 160 còn 34 trang (default). Engine+IME luôn link làm probe từ 108→127 (+19 trang); chưa có M2 riêng cho probe.
- Sha `product-desktop` khác `app-rig` dù cùng byte/kích thước: do `cargo fmt` sau lần build app-rig (chỉ định dạng) và feature set; harness run4 chạy trên mã trước fmt (khác biệt chỉ format).
- Chưa chạy lại harness run4 sau fmt trên ảnh `app-rig`; ảnh probe sau fmt đã chạy 21/21 (cùng logic IME). Sau khi probe, build lại `product-desktop` từ mã cuối: `RC=0`, ELF 410120 B sha `36096b2a…` (xác nhận lại 126/160).

## 4. Nợ / giới hạn / sự cố
- **Password/URL/Number**: chưa có ô UI native v0.1; chỉ chứng minh `FieldKind::compose()` + host test; không thêm UI giả.
- **Adapter Replace**: `ViFastKeyEngine` chỉ phát Preedit/finish; nhánh `take_replace` viết đủ hợp đồng port và có test engine giả.
- **Probe**: không có file harness `test/boot/vfk-probe.sh` trong cây; đã build+chạy probe qua harness KT-880, marker `vectors=6/6 composer=1 delta=0`.
- **desktop-sync**: `T-INFRA` check 15 như trên; cần lead quyết có chạy lại trên máy rảnh/base hay không.
- **T2/nightly**: không chạy theo phạm vi; `expected.txt` giữ nguyên.
- **R1**: `ime.rs` 610 dòng <1500; `desktop_ime.rs` 225; `kt880-ime.sh` 520.
- **QEMU**: không dùng `pkill`; mọi lần chạy qua `qemu_guard.sh`; tổng ~4 lần harness KT-880 + 8 lần hồi quy + probe (tuần tự).

## 5. Trạng thái git
Chỉ `git add -A` (không commit/push). Danh sách tệp: xem `git status` cuối; gồm 8 tệp sửa + 4 tệp mới (`ime.rs`, `tests/ime.rs`, `desktop_ime.rs`, `kt880-ime.sh`) + journal này và log trong `agent/JOURNAL/kt880-ime-terminal-editor-20261220/`.

## 9. Bổ sung lead (2026-12-20 ~21:39 JST) — sửa `desktop-sync` 15/16: marker `idle tick` chỉ khi thật idle

- Triệu chứng: `test/boot/desktop-sync.sh` (serial) fail check 15 `heap-stability-64k` hai lần
  (timeout chờ `# shell: echo h07`/`h08`); serial thấy `# shell: echo # term: idle tick=310 …` —
  marker chẩn đoán idle của `termsrv` in chen giữa dòng echo của shell U-mode trên UART, đúng
  lúc check 15 đang gửi 20 chu kỳ `echo hNN`. Chạy nền base `b8c2e8377` (`product-desktop`
  trước KT-880) `desktop-sync.sh` 16/16 (idle tick rơi giữa dòng, không chen) ⇒ race hạ tầng
  quan sát (không phải logic IME), nhưng thời điểm bị lộ do KT-880 đổi nhịp.
- Sửa (chỉ chẩn đoán, 0 đổi đường phục vụ): `user/programs/termsrv_qemu/main.rs` thêm
  `idle_input_bytes`; marker `idle tick` chỉ in khi `input_bytes` không đổi kể từ cửa sổ trước
  (đúng nghĩa idle). `dm18-idle.sh` không gửi input ⇒ marker vẫn in; test có input liên tục
  không còn marker chen dòng.
- Bằng chứng: build lại ảnh `product-desktop` (`lead-idlefix-build.log`, 35,08 s); chạy lại
  `KT831_SKIP_BUILD=1 bash test/boot/desktop-sync.sh` ⇒ **16/16** (check 15: 20 chu kỳ, seq=50,
  heap=30000/65536; `reg-sync3-after-idle-fix.tap`). Baseline `b8c2e8377` 16/16 (chẩn đoán).
- Còn nợ: `dm18-idle.sh` chưa chạy lại riêng sau patch (T2 sẽ chạy); red-before host test không
  lưu log (chỉ quan sát E0432 lúc tạo module); chưa chạy lại harness `kt880-ime.sh` sau patch
  idle (patch chỉ chạm marker chẩn đoán; T2/regression sẽ xác nhận); hành vi khi mất focus/đổi
  cửa sổ qua phím Tab/Alt+O kiểm ở harness; Password/URL/Number chỉ ở tầng service + host test.
