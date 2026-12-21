# STATE — ViFastOs v2

Người ghi: **Agent 2 / Lead**. Cập nhật sau mỗi bước.
Lịch sử trước các đợt dọn lưu tại tag **`docs-archive-2026-12`** và **`docs-archive-2026-12-18`** (đợt dọn tài liệu 2026-12-18).

```
=== KHỐI TRẠNG THÁI HIỆN TẠI (duy nhất) — cập nhật 2026-12-21 (v0.1.0 **ĐÃ PHÁT HÀNH**, tag annotated `v0.1.0`; M0–M4 ĐẠT; 41/41 task v0.1 DONE; hậu v0.1.0 `KT-893` DONE; T2 pass2 118/118 @874a7c054; nightly core 3/3 @874a7c054; check PASS; soak 7/7 @d1639fbda; ELF merge 124/160; KT-876 host-only / guest No-Go) ===
HEAD          : `874a7c054` (merge `KT-893`; T2 pass2/nightly core/check sạch; release `v0.1.0` giữ tag annotated, docs/evidence `KT-893` commit sau; release trước ở `83a08e1f9488`/`b8a84ac81`).
KẾ HOẠCH      : G0 DONE; **G1–G6 ĐẠT**; **G5 ĐẠT mức QEMU**; K6 `19 ĐẠT / 2 MỘT PHẦN (N1,N3) / 0 KHÔNG / 1 N/A`.
                **v0.1** (`D2-387`..`D2-395`; `agent/JOURNAL/v0.1-ke-hoach-20261219.md` bản v0.1.3): **M0 ĐẠT**, **M1 ĐẠT**, **M2 ĐẠT**, **M3 ĐẠT**, **M4 ĐẠT**, **M5 báo cáo `KT-876` DONE** (ViScript host-only Go, guest No-Go; 0 code).
                **41 task v0.1** (`KT-855..KT-892`, gồm `865b/866b/880b`): **41 DONE, 0 READY, 0 REVIEW, 0 BLOCKED** — `KT-873`/`KT-880b` (cycle5), `KT-874` (docs/workflow), `KT-875` (release), `KT-876` (báo cáo) DONE 2026-12-21.
                **Hậu v0.1.0**: `KT-893` (flake `spawn caps` 203/202) DONE 2026-12-21 — `spawn_scope_caps`/`spawn_caps` evidence + harness đồng bộ wait/reap; T2 pass2 **118/118** @874a7c054, nightly core **3/3** @874a7c054, check PASS; 0 đổi `spec/`/ABI/user ELF; journal `agent/JOURNAL/kt893-spawn-caps-20261221.md`.
                **Cổng cuối v0.1.0**: T2 **118/118** @83a08e1f9488 (wall 1.708.445 ms; inputs `bc6049c82e72db3b`, dirty=0; pass2 đỏ 2 flake T-INFRA `product-smp`/`spawn caps` rồi pass3 xanh);
                nightly --core **3/3** @81b293585 (L1 565 s, Miri 786 s, đột biến 2.965 s); nightly --soak **7/7** @d1639fbda (162/370/504/505/9/7/9 s); `check` PASS;
                `termsrv_desktop.elf` **124/160** (406.024 B, sha `259db6bc…`, M4 ≤148); ảnh `app-rig-kt872` compat **119/160** (385.544 B, sha `3025c661…`);
                release bundle 8 tệp checksum 8/8 OK (`artifacts/release-v0.1.0/`, manifest `docs/releases/v0.1.0.sha256`; ảnh 1.615.024 B sha `cfec66e0…`).
                **Đóng băng/không đổi**: `spec/` 0 đổi; không thêm bước T2 (`expected.txt` 118); `test/trace/pmemsave-riscv64*` cập nhật theo soak.
ĐIỂM VÀO      : [`docs/releases/v0.1.0.md`](../docs/releases/v0.1.0.md) · [`docs/guides/quickstart.md`](../docs/guides/quickstart.md) · [`docs/guides/workflow-agent.md`](../docs/guides/workflow-agent.md) · [`docs/guides/limits.md`](../docs/guides/limits.md) ·
                `agent/JOURNAL/kt880b-873-merge-20261221.md` + log `agent/JOURNAL/kt880b-873-merge-20261221/` · `agent/JOURNAL/kt876-viscript-go-nogo-20261221.md` · `./bin/vifast ui desktop` · `tools/release-v0.1.0.sh` · `tools/workflow-agent-demo.sh` · `agent/NOW.md` · `agent/QUEUE.md`.
                Hậu v0.1.0: `agent/JOURNAL/kt893-spawn-caps-20261221.md` + log `agent/JOURNAL/kt893-spawn-caps-20261221/`.
CỔNG HIỆN TẠI : **T2 `gate --fast` PASS 118/118** @874a7c054 (wall 1.708.714 ms; inputs `4235c221b9f9021d`, kernel-inputs `766ad8994bab250b`, dirty=0; `registered=118 ran=118 skipped=0 failed=0`; pass1 chỉ đỏ flake `product-smp` TLB T-INFRA, bước spawn 93/93) — log [`t2-pass2-pass.log`](JOURNAL/kt893-spawn-caps-20261221/t2-pass2-pass.log); **nightly --core 3/3** @874a7c054 (L1 573 s, Miri 940 s, đột biến 3135 s; cùng inputs, dirty=0) — evidence `agent/JOURNAL/nightly/nightly-20261221-051255-874a7c054/`; `check` PASS (187528 ms) — log [`check-pass.log`](JOURNAL/kt893-spawn-caps-20261221/check-pass.log); evidence nightly trong repo 24 lượt pass/0 fail.
CỔNG CŨ       : release v0.1.0 T2 118/118 @83a08e1f9488 (wall 1.708.445 ms; inputs `bc6049c82e72db3b`, dirty=0), nightly --core 3/3 @81b293585, soak 7/7 @d1639fbda; T2 118/118 @db22f0849 (KT-880+KT-872; trước cycle5); nightly --core/soak đợt trước @f8198e48/@ad1de18e; U5.3 @f8198e48; U5 @2a32e84e; U4 @afbf0315 — log trong lịch sử/journal.
G5            : ĐẠT mức **host + guest** — `render --out ui.svg|ui.png` + renderer trong guest (`gpusrv::render`); xem `agent/JOURNAL/K6-EVIDENCE-CURRENT.md`.
KIẾN TRÚC     : 5 tầng + Lõi Kép (`StaticStore` + `UntypedStore`), 0 driver trong kernel, 3 arch + UEFI, `spawn` 0-ABI (`KT-731`), Rust-first + Elm-style; **ViScript ngoài v0.1** (báo cáo KT-876: host-only, guest No-Go).
K6            : 19 ĐẠT / 2 MỘT PHẦN (`N1`, `N3`) / 0 KHÔNG / 1 N/A — bảng `agent/JOURNAL/K6-EVIDENCE-CURRENT.md` (neo lịch sử; bằng chứng v0.1.0 hiện tại ở journal cycle5 + nightly evidence).
TASK          : **134 DONE trong QUEUE**; **135 hàng**: 134 DONE, 0 READY, 0 REVIEW, 1 BLOCKED (`KT-732`, ngoài v0.1); backlog v0.1 **41 task** (`KT-855..KT-892`, gồm `865b/866b/880b`): 41 DONE, 0 READY, 0 REVIEW, 0 BLOCKED — KT-873/874/875/876/880b DONE; hậu v0.1.0 `KT-893` DONE.
ĐANG CHẠY    : **không sub-agent/QEMU cổng**; release v0.1.0 đã đóng gói/tag/push; `KT-893` DONE. **Nợ công khai**: `procsrv wait` trả mã cũ khi pid tái dùng (KT-893 chỉ đồng bộ harness); flake `product-smp` TLB timeout (T-INFRA, `DM-09`, đang điều tra/sửa); `desktop-sync`/`roles` có flake T-INFRA đã lưu log (T2 pass3 16/16, roles chẩn đoán riêng 6/6);
                `DEBT-1` tên state; freelist KT-862; ảnh gộp IME + app chưa vừa heap 64 KiB; chưa có harness QEMU `kt873-*`; Password/URL/Number chưa có ô native; Web chưa gửi `Surrounding`;
                serial log chứa token Local plaintext một lần (`--display none` không mint token); workflow demo đầy đủ 5/6 chặng một lượt (`roles` T-INFRA rồi 6/6 riêng).
=== HẾT KHỐI HIỆN TẠI — mọi mục dưới đây là LỊCH SỬ ===
```
