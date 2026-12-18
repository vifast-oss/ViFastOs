# STATE — ViFastOs v2

Người ghi: **Agent 2 / Lead**. Cập nhật sau mỗi bước.
Lịch sử trước các đợt dọn lưu tại tag **`docs-archive-2026-12`** và **`docs-archive-2026-12-18`** (đợt dọn tài liệu 2026-12-18).

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-18/19 (U5 DONE + KT-849; T2 118/118 + nightly core/soak PASS; U5.2 đang làm; D2-383) ===
HEAD          : `f794143f` (mã U5 + `KT-849` cuối; sau đó chỉ merge docs `docs/don-tai-lieu-2026-12-18` + sổ U5 — 0 đổi `inputs`; U5 — `D2-379`..`D2-383`) — **U5 DONE**: T2 118/118 `@f794143f`, nightly core 3/3 + soak 7/7 `@f794143f`; chi tiết `agent/JOURNAL/u5-ke-hoach-20261218.md`, `kt849-t2-hardening-20261218.md`, `kt840-*.md`..`kt843-*.md`.
KẾ HOẠCH      : G0 DONE; **G1–G6 ĐẠT**; **G5 ĐẠT mức QEMU** (host SVG/PNG + renderer **trong guest** font 16×16); K6 `19 ĐẠT / 2 MỘT PHẦN (N1,N3) / 0 KHÔNG / 1 N/A`.
                **`D2-373` (`KT-819..KT-831`) U1/U2/U3 DONE**; `KT-742`/`KT-834`/`KT-835`/`KT-847` DONE; `D2-375` chấp nhận hash-chain audit; `D2-376` kế hoạch U4.
                **U4 DONE** (`agent/JOURNAL/ke-hoach-u4-20261218.md`): `KT-840` DONE (`c38ee33d`), `KT-835b` DONE (`e4dc7e6b`), `KT-841a` DONE (`2fd03aaa`), `KT-842` DONE (`afbf0315`), `KT-843` DONE (`83622f6c`) — T2 113/113 `@1fb96a5f` + nightly core 3/3 `@82eda38a` + soak 7/7 `@03b4b7f6` + `check` PASS.
                **U5 DONE** (`D2-379`; `agent/JOURNAL/u5-ke-hoach-20261218.md`): `KT-844a` (`178105e7`), `KT-844b` (`2a32e84e`), `KT-846a` (`2af096ac`), `KT-845` (`02b7039c`), `KT-846b` (`865829e3`), `KT-841b` (`9194e681`), **`KT-849`** (`1b911672` harness + `5c1072ba` input/render + socket `f794143f`) — T2 118/118 + nightly core/soak. `KT-848` giữ U6 (chờ K5′).
                **U5.2 đang làm** (`D2-383`; `agent/JOURNAL/u5.2-ke-hoach-20261218.md`): `KT-850` (`DM-17` kernel preemption), `KT-851` (netsrv đa listener), `KT-852` (nợ nhỏ: 4th WS 503 + build.rs watch + uigw-desktop retry + socket ngắn); chốt merge **20:15 UTC**.
ĐIỂM VÀO      : `docs/hien-trang/08-lich-su-u1-u3.md` (chắt lọc `D2-373`; toàn văn ở tag `docs-archive-2026-12-18`) · `./bin/vifast ui os --disk os.img` (U1) · `bash test/boot/uigw-os-e2e.sh` (e2e U1) ·
                `./bin/vifast ui` (demo) · `./bin/vifast ui live --fs --render /tmp/ui.svg` (QEMU thật) · `./bin/vifast ui desktop --disk os.img` (U3) · `agent/NOW.md` · `agent/JOURNAL/ke-hoach-u4-20261218.md` · `agent/JOURNAL/u5-ke-hoach-20261218.md` · `kt849-t2-hardening-20261218.md`
CỔNG GẦN NHẤT : **T2 `gate --fast` PASS 118/118 `@f794143f`** (15:09–15:36 UTC; `wall 1571482 ms`; `build-inputs=8ee0838fbf7af8c6`, `kernel-inputs=badf3338e29ce8bf`, `dirty=0`; bước mới 116 lease 48665 ms, 117 actor 33655 ms, 118 net-listen 26035 ms, 119 guest-ws 42011 ms, 120 term-resize 117856 ms; `editor` 62107 ms, `mouse` 36999 ms; 116–120 ở làn `sau` độc quyền).
                **nightly --core PASS 3/3 `@f794143f`** (`nightly-20261218-153620-f794143f`, dirty=0; L1 566 s, Miri 756 s, đột biến 2856 s; log `target-task/nightly/…`, bản chép `agent/JOURNAL/nightly/…`).
                **nightly --soak PASS 7/7 `@f794143f`** (`nightly-20261218-164621-66211e00`, dirty=0; 166/355/499/498 s + 8/7/8 s).
                `check` PASS 166516 ms (sau merge docs + sổ). KT-849: T2 lượt 1 115/118 (`editor` 8/15, `mouse` 14/15, `actor-roles` hub refused) → lượt 2 117/118 (`actor-roles` do `monitor.93043.sock` 107 B > 104 B) → lượt 3 118/118. Nhật ký `agent/JOURNAL/kt849-t2-hardening-20261218.md`.
G5            : ĐẠT mức **host + guest** — `render --out ui.svg|ui.png`: SVG (3 cột, clipPath) + **PNG** bằng font 16×16
                (`glyph16`: tiếng Việt đủ dấu + CJK; ASCII phóng 2× nên nét 8×8 cũ giữ nguyên); renderer **trong guest**
                (`gpusrv::render`) vẽ cùng cây và xanh trong cổng (PPM riêng `ui.ppm`, `ui_ppm.py`); `--from-log` phát lại log không cần QEMU.
KIẾN TRÚC     : 5 tầng + Lõi Kép (`StaticStore` + `UntypedStore`), 0 driver trong kernel, 3 arch + UEFI, `spawn` 0-ABI (`KT-731`),
K6            : 19 ĐẠT / 2 MỘT PHẦN (`N1`, `N3`) / 0 KHÔNG / 1 N/A — bảng `agent/JOURNAL/K6-EVIDENCE-CURRENT.md` (neo T2 `@56d0b5ae` + nightly `@fa56a329` + soak `@65198e6e`, inputs `c2eb7d59d6dfabc5`; G4 neo trên đó).
TASK          : **87 DONE trong QUEUE** (87 task); `DM-04`/`DM-05`/`DM-07` DONE, `DM-06` DONE, `DM-08` chờ A0, `DM-17` MỞ (đang `KT-850`), `DM-18` MỞ (busy-poll, phiên sau); **BLOCKED**: `KT-732`; **READY**: `KT-850`, `KT-851`, `KT-852` (U5.2).
ĐANG CHẠY    : **U5.2 đã merge đủ 3 task** — `KT-850` (`f62fe6c7`), `KT-851` (`016325b6`), `KT-852` (`feca3ef0`); không sub-agent/QEMU. Lead chạy cổng cuối U5.2 trên `f62fe6c7`: `check` → T2 118 bước (bước 120 unpaced) → nightly core → soak → sổ trước **00:45 UTC 2026-12-19**; hạn **10:00 JST = 01:00 UTC 2026-12-19**.
                **Files trong `product-desktop` trên main đã đọc/ghi/xoá đĩa thật qua `fs.vidl`** (KT-835; giới hạn: tệp thường gốc `/`, tên ≤23 B, Preview ≤256 B, ẩn + chặn `audit.log`, chưa create/rename); **audit bền có hash-chain SHA-256** (KT-847; giới hạn: cắt đuôi không phát hiện nếu không có head ngoài; bản ghi legacy không nối chuỗi; `audit.log` tăng ~32 B/bản ghi).
                **Còn nợ**: `DM-17` (đang `KT-850`; workaround 120 ms `D2-381`); busy-poll (~350 `poll_gateway`/s + QEMU idle ~100%; `DM-18`); netsrv 1 listener + thiếu RTO (`KT-851`); 4th WS 503 + `build.rs` watch `generated_socket.rs` + `tools/uigw-desktop.sh` retry + socket ngắn harness còn lại (`KT-852`); resize accepted không audit; KT-842 (Editor append+backspace, >512 B từ chối, Local save không audit); KT-841a (không kill con foreground); KT-843 (legacy bump `fs_qemu`); Web panel Files semantic qua relay trống; Processes rỗng; chuột phải/cuộn/kéo; RTC harness flaky; `DM-08` chờ A0; K6 `N1`/`N3`; `KT-848` chờ K5′; worktree tạm chờ dọn sau khi merge U5.
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
