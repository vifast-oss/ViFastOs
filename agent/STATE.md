# STATE — ViFastOs v2

Người ghi: **Agent 2 / Lead**. Cập nhật sau mỗi bước.
Lịch sử trước các đợt dọn lưu tại tag **`docs-archive-2026-12`** và **`docs-archive-2026-12-18`** (đợt dọn tài liệu 2026-12-18).

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-21 (v0.1.0 **ĐÃ PHÁT HÀNH**, tag annotated `v0.1.0`; M0–M4 ĐẠT; 41/41 task v0.1 DONE; T2 118/118 @83a08e1f9488; nightly core 3/3 @81b293585; soak 7/7 @d1639fbda; check PASS; ELF merge 124/160; KT-876 host-only / guest No-Go) ===
HEAD          : `83a08e1f9488` (code + sửa cycle5; T2 pass3; docs/evidence/release sau: merge KT-874 `81b293585`, merge KT-875 `907a60cc7`, evidence `d1639fbda`/`415de7a5e`/`4e2ad9592`, commit tài liệu/bằng chứng cuối trước tag `v0.1.0`).
KẾ HOẠCH      : G0 DONE; **G1–G6 ĐẠT**; **G5 ĐẠT mức QEMU**; K6 `19 ĐẠT / 2 MỘT PHẦN (N1,N3) / 0 KHÔNG / 1 N/A`.
                **v0.1** (`D2-387`..`D2-395`; `agent/JOURNAL/v0.1-ke-hoach-20261219.md` bản v0.1.3): **M0 ĐẠT**, **M1 ĐẠT**, **M2 ĐẠT**, **M3 ĐẠT**, **M4 ĐẠT**, **M5 báo cáo `KT-876` DONE** (ViScript host-only Go, guest No-Go; 0 code).
                **41 task v0.1** (`KT-855..KT-892`, gồm `865b/866b/880b`): **41 DONE, 0 READY, 0 REVIEW, 0 BLOCKED** — `KT-873`/`KT-880b` (cycle5), `KT-874` (docs/workflow), `KT-875` (release), `KT-876` (báo cáo) DONE 2026-12-21.
                **Cổng cuối v0.1.0**: T2 **118/118** @83a08e1f9488 (wall 1.708.445 ms; inputs `bc6049c82e72db3b`, dirty=0; pass2 đỏ 2 flake T-INFRA `product-smp`/`spawn caps` rồi pass3 xanh);
                nightly --core **3/3** @81b293585 (L1 565 s, Miri 786 s, đột biến 2.965 s); nightly --soak **7/7** @d1639fbda (162/370/504/505/9/7/9 s); `check` PASS;
                `termsrv_desktop.elf` **124/160** (406.024 B, sha `259db6bc…`, M4 ≤148); ảnh `app-rig-kt872` compat **119/160** (385.544 B, sha `3025c661…`);
                release bundle 8 tệp checksum 8/8 OK (`artifacts/release-v0.1.0/`, manifest `docs/releases/v0.1.0.sha256`; ảnh 1.615.024 B sha `cfec66e0…`).
                **Đóng băng/không đổi**: `spec/` 0 đổi; không thêm bước T2 (`expected.txt` 118); `test/trace/pmemsave-riscv64*` cập nhật theo soak.
ĐIỂM VÀO      : [`docs/releases/v0.1.0.md`](../docs/releases/v0.1.0.md) · [`docs/guides/quickstart.md`](../docs/guides/quickstart.md) · [`docs/guides/workflow-agent.md`](../docs/guides/workflow-agent.md) · [`docs/guides/limits.md`](../docs/guides/limits.md) ·
                `agent/JOURNAL/kt880b-873-merge-20261221.md` + log `agent/JOURNAL/kt880b-873-merge-20261221/` · `agent/JOURNAL/kt876-viscript-go-nogo-20261221.md` · `./bin/vifast ui desktop` · `tools/release-v0.1.0.sh` · `tools/workflow-agent-demo.sh` · `agent/NOW.md` · `agent/QUEUE.md`.
CỔNG HIỆN TẠI : **T2 `gate --fast` PASS 118/118** @83a08e1f9488 (wall 1.708.445 ms; inputs `bc6049c82e72db3b`, dirty=0; `registered=118 ran=118 skipped=0 failed=0`; count=762) — log [`t2-pass3-20261221.log`](JOURNAL/kt880b-873-merge-20261221/t2-pass3-20261221.log), evidence nightly trong repo 23 lượt pass/0 fail.
CỔNG CŨ       : T2 118/118 @db22f0849 (KT-880+KT-872; trước cycle5); nightly --core/soak đợt trước @f8198e48/@ad1de18e; U5.3 @f8198e48; U5 @2a32e84e; U4 @afbf0315 — log trong lịch sử/journal.
G5            : ĐẠT mức **host + guest** — `render --out ui.svg|ui.png` + renderer trong guest (`gpusrv::render`); xem `agent/JOURNAL/K6-EVIDENCE-CURRENT.md`.
KIẾN TRÚC     : 5 tầng + Lõi Kép (`StaticStore` + `UntypedStore`), 0 driver trong kernel, 3 arch + UEFI, `spawn` 0-ABI (`KT-731`), Rust-first + Elm-style; **ViScript ngoài v0.1** (báo cáo KT-876: host-only, guest No-Go).
K6            : 19 ĐẠT / 2 MỘT PHẦN (`N1`, `N3`) / 0 KHÔNG / 1 N/A — bảng `agent/JOURNAL/K6-EVIDENCE-CURRENT.md` (neo lịch sử; bằng chứng v0.1.0 hiện tại ở journal cycle5 + nightly evidence).
TASK          : **133 DONE trong QUEUE** (133 task); **134 hàng**: 133 DONE, 0 READY, 0 REVIEW, 1 BLOCKED (`KT-732`, ngoài v0.1); backlog v0.1 **41 task** (`KT-855..KT-892`, gồm `865b/866b/880b`): 41 DONE, 0 READY, 0 REVIEW, 0 BLOCKED — KT-873/874/875/876/880b DONE.
ĐANG CHẠY    : **không sub-agent/QEMU**; release v0.1.0 đã đóng gói/tag/push. **Nợ công khai**: flake `spawn caps` (tiền lệ KT-862/KT-892) chưa điều tra xong; `desktop-sync`/`roles` có flake T-INFRA đã lưu log (T2 pass3 16/16, roles chẩn đoán riêng 6/6);
                `DEBT-1` tên state; freelist KT-862; ảnh gộp IME + app chưa vừa heap 64 KiB; chưa có harness QEMU `kt873-*`; Password/URL/Number chưa có ô native; Web chưa gửi `Surrounding`;
                serial log chứa token Local plaintext một lần (`--display none` không mint token); workflow demo đầy đủ 5/6 chặng một lượt (`roles` T-INFRA rồi 6/6 riêng).
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
