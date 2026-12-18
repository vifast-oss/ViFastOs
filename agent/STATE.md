# STATE — ViFastOs v2

Người ghi: **Agent 2 / Lead**. Cập nhật sau mỗi bước.
Lịch sử trước các đợt dọn lưu tại tag **`docs-archive-2026-12`** và **`docs-archive-2026-12-18`** (đợt dọn tài liệu 2026-12-18).

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-19 (U5.2 DONE, DM-17 đóng; T2 118/118 + nightly core/soak PASS; D2-384) ===
HEAD          : `f62fe6c7` (mã U5.2 — KT-850/851/852; đo trên `0020f5d3`; sau đó chỉ sổ + bằng chứng nightly; 0 đổi `inputs`; U5/U5.2 — `D2-379`..`D2-384`) — **U5 DONE** `@f794143f` + **U5.2 DONE** `@0020f5d3`: T2 118/118, nightly core 3/3 + soak 7/7; chi tiết `agent/JOURNAL/u5.2-ke-hoach-20261218.md`, `kt850-dm17-preemption-20261218.md`, `kt851-netsrv-multi-20261218.md`, `kt852-no-nho-u5-20261218.md`, `kt849-t2-hardening-20261218.md`.
KẾ HOẠCH      : G0 DONE; **G1–G6 ĐẠT**; **G5 ĐẠT mức QEMU** (host SVG/PNG + renderer **trong guest** font 16×16); K6 `19 ĐẠT / 2 MỘT PHẦN (N1,N3) / 0 KHÔNG / 1 N/A`.
                **`D2-373` (`KT-819..KT-831`) U1/U2/U3 DONE**; `KT-742`/`KT-834`/`KT-835`/`KT-847` DONE; `D2-375` chấp nhận hash-chain audit; `D2-376` kế hoạch U4.
                **U4 DONE** (`agent/JOURNAL/ke-hoach-u4-20261218.md`): `KT-840` DONE (`c38ee33d`), `KT-835b` DONE (`e4dc7e6b`), `KT-841a` DONE (`2fd03aaa`), `KT-842` DONE (`afbf0315`), `KT-843` DONE (`83622f6c`) — T2 113/113 `@1fb96a5f` + nightly core 3/3 `@82eda38a` + soak 7/7 `@03b4b7f6` + `check` PASS.
                **U5 DONE** (`D2-379`; `agent/JOURNAL/u5-ke-hoach-20261218.md`): `KT-844a` (`178105e7`), `KT-844b` (`2a32e84e`), `KT-846a` (`2af096ac`), `KT-845` (`02b7039c`), `KT-846b` (`865829e3`), `KT-841b` (`9194e681`), **`KT-849`** (`1b911672` harness + `5c1072ba` input/render + socket `f794143f`) — T2 118/118 + nightly core/soak. `KT-848` giữ U6 (chờ K5′).
                **U5.3 đang làm** (`D2-385`): `KT-853` (race 503), `KT-854` (identity watch) — 2 sub-agent, chốt merge **21:45 UTC**. **U5.2 DONE** (`D2-384`; `agent/JOURNAL/u5.2-ke-hoach-20261218.md`): `KT-850` (`DM-17` preemption — `f62fe6c7`), `KT-851` (netsrv đa listener — `016325b6`), `KT-852` (4th WS 503 + WATCH + retry/socket — `feca3ef0`) — T2 118/118 + nightly core 3/3 + soak 7/7 `@0020f5d3`; gỡ workaround `D2-381` (bước 120 unpaced); `DM-17` đóng; `DM-18` mở.
ĐIỂM VÀO      : `docs/hien-trang/08-lich-su-u1-u3.md` (chắt lọc `D2-373`; toàn văn ở tag `docs-archive-2026-12-18`) · `./bin/vifast ui os --disk os.img` (U1) · `bash test/boot/uigw-os-e2e.sh` (e2e U1) ·
                `./bin/vifast ui` (demo) · `./bin/vifast ui live --fs --render /tmp/ui.svg` (QEMU thật) · `./bin/vifast ui desktop --disk os.img` (U3) · `agent/NOW.md` · `agent/JOURNAL/ke-hoach-u4-20261218.md` · `agent/JOURNAL/u5-ke-hoach-20261218.md` · `kt849-t2-hardening-20261218.md`
CỔNG GẦN NHẤT : **T2 `gate --fast` PASS 118/118 `@0020f5d3`** (mã `f62fe6c7`; 18:31–18:58 UTC; `wall 1594500 ms`; `build-inputs=c34cd7bb474f8477`, `kernel-inputs=228c9e66b9a25540`, dirty=0; bước 120 unpaced 97980 ms; `net-listen` 28147, `guest-ws` 40548, `actor` 34729, `lease` 50949, `editor` 63645, `mouse` 37399, `sync` 89280; `registered=118 ran=118 skipped=0 failed=0`).
                **nightly --core PASS 3/3 `@0020f5d3`** (`nightly-20261218-185835-0020f5d3`, dirty=0; L1 560 s, Miri 764 s, đột biến 2858 s; `inputs=c34cd7bb474f8477`).
                **nightly --soak PASS 7/7 `@0020f5d3`** (`nightly-20261218-200831-3a06f378`, dirty=0; 170/358/503/502 s + 8/7/8 s).
                `check` PASS 176179 ms (sau sổ U5.2). KT-850: unpaced 8/8 (z1–z3 ảnh sạch `0c5f00ae`), đỏ-trước 3/9 (`/tmp/kt850/repro1`); KT-849: 115/118 → 117/118 → 118/118 (`kt849-t2-hardening-20261218.md`).
G5            : ĐẠT mức **host + guest** — `render --out ui.svg|ui.png`: SVG (3 cột, clipPath) + **PNG** bằng font 16×16
                (`glyph16`: tiếng Việt đủ dấu + CJK; ASCII phóng 2× nên nét 8×8 cũ giữ nguyên); renderer **trong guest**
                (`gpusrv::render`) vẽ cùng cây và xanh trong cổng (PPM riêng `ui.ppm`, `ui_ppm.py`); `--from-log` phát lại log không cần QEMU.
KIẾN TRÚC     : 5 tầng + Lõi Kép (`StaticStore` + `UntypedStore`), 0 driver trong kernel, 3 arch + UEFI, `spawn` 0-ABI (`KT-731`),
K6            : 19 ĐẠT / 2 MỘT PHẦN (`N1`, `N3`) / 0 KHÔNG / 1 N/A — bảng `agent/JOURNAL/K6-EVIDENCE-CURRENT.md` (neo T2 `@56d0b5ae` + nightly `@fa56a329` + soak `@65198e6e`, inputs `c2eb7d59d6dfabc5`; G4 neo trên đó).
TASK          : **90 DONE trong QUEUE** (90 task); `DM-04`/`DM-05`/`DM-07` DONE, `DM-06` DONE, `DM-08` chờ A0, `DM-17` DONE (`KT-850`), `DM-18` MỞ (busy-poll, phiên sau); **BLOCKED**: `KT-732`; **READY**: `KT-853`, `KT-854` (U5.3).
ĐANG CHẠY    : **2 sub-agent U5.3** (`kt853-ws503`, `kt854-watch`) trên worktree riêng; chốt merge **21:45 UTC**; sau đó lead chạy `check` → T2 → nightly core → soak → sổ U5.3 trước **00:45 UTC 2026-12-19**.
                **Files trong `product-desktop` trên main đã đọc/ghi/xoá đĩa thật qua `fs.vidl`** (KT-835; giới hạn: tệp thường gốc `/`, tên ≤23 B, Preview ≤256 B, ẩn + chặn `audit.log`, chưa create/rename); **audit bền có hash-chain SHA-256** (KT-847; giới hạn: cắt đuôi không phát hiện nếu không có head ngoài; bản ghi legacy không nối chuỗi; `audit.log` tăng ~32 B/bản ghi).
                **Còn nợ**: busy-poll (~350 `poll_gateway`/s + QEMU idle ~100%; `DM-18`); netsrv tối đa 2 listener + accept queue 2 + thiếu RTO server-side; 4th WS 503 còn race hẹp khi client rời cùng lúc; `kernel/vifast-kbuild/src/identity.rs` watch đường thiếu tiền tố `kernel/` (build.rs chạy lại mỗi lượt); `proc_rt.rs` 1474/1500 dòng; entry REG cũ nếu ObjId tái dùng trước `register`; resize accepted không audit; KT-842 (Editor append+backspace, >512 B từ chối, Local save không audit); KT-841a (không kill con foreground); KT-843 (legacy bump `fs_qemu`); Web panel Files semantic qua relay trống; Processes rỗng; chuột phải/cuộn/kéo; RTC harness flaky; `DM-08` chờ A0; K6 `N1`/`N3`; `KT-848` chờ K5′; worktree tạm chờ dọn sau khi merge.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
