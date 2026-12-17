# Bối cảnh & Mục tiêu

- Dự án: **ViFastOs** — microkernel 5 tầng Rust (riscv64/aarch64/x86_64), Lõi Kép `StaticStore` (Mission) + `UntypedStore` (General), 0 driver trong kernel, Headless UI Gateway (G0–G5).
- Toolchain ghim Rust 1.100.0; cổng `./bin/vifast check` / `gate --fast` / `nightly --core` / `soak`.
- Mục tiêu hiện tại: đóng **Chặng U3** (`KT-831`) và **KT-742** (G4 audit bền trên `fssrv`) để hoàn tất MVP "OS cơ bản có giao diện" (`D2-373`).
- HEAD = `3389d602` (fmt sau WIP `243e7cf7`); working tree bẩn 1 dòng `user/runtime/page.rs` (`div_ceil`).

# Trạng thái hiện tại (tóm tắt)

- U1 DONE (KT-820..824), U2 cụm kernel DONE (KT-825 DM-02, KT-740 M2/M3, KT-826 DM-13, KT-827 DM-14, KT-828 KeyEvent, KT-741 host+guest DM-16, KT-832/KT-833 soak neo).
- U3: KT-829 DONE (product-desktop terminal 80×24 sống, desktop.sh 11/11), KT-830 DONE (renderer đa panel, desktop.sh 15/15).
- KT-831 **WIP** (commit `243e7cf7`): thêm crate `user/uigw` (GuestDesktop gateway authority, 539 dòng), `tools/vifast-uigw/src/desktop_relay_cli.rs` (relay WS↔serial COBS), `tools/uigw-desktop.sh`, wiring vào `termsrv_qemu.rs` (feed_serial demux, gw field), multi-page heap (`page.rs`), gateway lease bypass (`gateway.rs`), bin/vifast `ui desktop`.
- KT-742 READY (dep KT-741 DONE): audit bền qua reboot trên fssrv + 3–5 ca semantic song song.
- agentctl next → KT-831.

# Mã nguồn & Định nghĩa mấu chốt

- `user/uigw/src/lib.rs`: `GuestDesktop` (Gateway<DesktopBackend>, local+remote client, COBS frame demux `feed_serial`, `push_snapshot_to_remote`, confirm approve/reject, drain_out). Authority duy nhất ở guest.
- `user/programs/termsrv_qemu.rs`: `Desktop` struct có field `gw: GuestDesktop`; `drain_ring_desktop` gọi `self.gw.feed_serial(...)`; text → `srv.push_input`; changed → sync_confirm + flush_gateway_out. **Snapshot định kỳ đã bị comment out** ("tiết kiệm heap"). `sync_confirm_from_gateway` / `flush_gateway_out` tồn tại (đường dẫn).
- `tools/vifast-uigw/src/desktop_relay_cli.rs`: relay thuần WS↔serial, broadcast frame, cache last_hello/last_snapshot.
- `tools/uigw-desktop.sh`: launcher QEMU product-desktop + hub --desktop-relay.
- `user/runtime/page.rs`: PageArena multi-page (`div_ceil` chưa commit).
- `lib/vifast-gateway-core/src/gateway.rs`: lease bypass (WIP).
- `test/boot/desktop.sh`: 15/15 checks (KT-830) — phím sendkey → desktop state + PPM.

# Lỗi gặp phải / Các hướng đã thử

- Heap budget: `MAX_INIT_PAGES=32`; termsrv_desktop rig đã giảm 8→7 trang (KT-830) để chứa Term 12,8 KiB + init. GuestDesktop gateway thêm heap pressure ⇒ snapshot định kỳ bị tắt để "tiết kiệm heap". Đây là rủi ro: Web/Agent không nhận Snapshot tự động ⇒ đồng bộ không đầy đủ.
- Lease bypass trong gateway.rs: chưa rõ tác động bảo mật (G4 policy). Cần xem xét.
- Working tree bẩn 1 dòng page.rs: chưa commit; nếu chạy cổng với dirty=1 sẽ hỏng bằng chứng `E_BUILD_DIRTY`.
- KT-831 DoD yêu cầu e2e 2 mặt (QEMU sendkey ⇒ Web/Agent nhận Upsert; Agent action ⇒ Confirm dialog trên QEMU + Enter duyệt + Audit). Chưa có test tự động cho luồng này.
- KT-742 chưa bắt đầu: audit bền qua reboot trên fssrv (DM-11 lát guest), 3–5 ca semantic song song. Chạm kernel? KT-742 chỉ user-space + fssrv, không chạm kernel ⇒ T1 đủ, nhưng DoD nói "ca semantic chạy song song ca cũ" ⇒ cần harness.

# Câu hỏi cụ thể cần lập kế hoạch

1. **KT-831 hoàn tất**: Các bước còn lại để đạt DoD (e2e Native↔Web↔Agent sync + Confirm trên QEMU cho Agent action + Audit)? Cần bật lại snapshot push hay thay bằng event-driven push? Heap budget xử lý thế nào (tăng trang? tách service? LTO)?
2. **Thứ tự KT-831 vs KT-742**: Làm KT-831 xong (T2+nightly+soak) rồi KT-742, hay song song KT-742 (user-space, không chạm kernel) trong khi chờ cổng KT-831? Rủi ro đụng file?
3. **Commit page.rs**: Commit ngay (để dirty=0 cho cổng) hay gom vào commit KT-831 cuối? Ảnh hưởng `inputs=`/`kernel-inputs=`?
4. **Gate schedule**: T2 ~16 phút, nightly ~2h, soak ~? Theo D2-256 giờ cao điểm UTC 01:00–04:00/06:00–10:00. Khi nào chạy? Có cần chạy soak lại (inputs mới)?
5. **Lease bypass**: Có vi phạm G4 policy/audit không? Cần test đỏ-trước?
6. **Kiểm thử e2e 2 mặt**: Viết script `test/boot/desktop-sync.sh` hay mở rộng `desktop.sh`? Marker nào để harness chấm?
7. **KT-742 scope**: Audit bền qua reboot trên fssrv — cần sửa spec/fs.vidl không? (DM-11 nói IPC open/stat/seek/write/sync đã đủ, không cần sửa spec). Test đỏ-trước từ tầng trên?
