<!-- conversation_id: 84aaf6a7-2959-45d1-98db-111bae99a237 | duration: 94.179243s | usage: {"input_tokens": 16249, "output_tokens": 19382, "thinking_tokens": 12625, "cache_read_tokens": 0, "total_tokens": 35631} -->

Dưới đây là phân tích kỹ thuật và kế hoạch chi tiết dựa hoàn toàn trên ngữ cảnh và quy tắc trong [AGENTS.md](file:///Users/mps/dvchd/ViFastOs/AGENTS.md) (không gọi tool, không đọc/sửa tệp).

---

### Bối cảnh thời gian & lịch vận hành (`D2-256`)

- Hiện tại **06:58 JST 2026-12-18 (Thứ Sáu)** = **21:58 UTC 2026-12-17** → đang ở khung **Thấp điểm (0,5×)** (`10:00–01:00 UTC`).
- Mốc báo cáo **10:00 JST** = **01:00 UTC**, trùng đúng thời điểm bắt đầu khung **Cao điểm T2–T6 (`01:00–04:00 UTC`, 2×)**.
- Theo `D2-256` trong [AGENTS.md](file:///Users/mps/dvchd/ViFastOs/AGENTS.md), cần **cắt mở task mới trước 10 phút (`00:50 UTC` = `09:50 JST`)**.
- Thực tế ngân sách thời gian còn lại đến mốc cắt **09:50 JST** là **~2 giờ 50 phút** (thực chất trừ hao dọn dẹp/báo cáo là **~2,5 giờ**), trong khi riêng `./bin/vifast check` mất ~3 phút (`175.981 ms` ở KT-835) và T2 (`./bin/vifast gate --fast`) mất **~18 phút (`1.067.539 ms`)**.

---

### 1. Xếp hạng & Đánh giá các phương án (A, B, C, D)

#### Bảng xếp hạng tổng thể (từ tốt nhất đến kém phù hợp nhất cho khung ~2,5 h tới)

| Hạng | Phương án | Chạm `spec/` / `kernel/`? | Rủi ro kỹ thuật & heap `64 KiB` | Khả năng kịp T2 trước `09:50 JST`? | Kết luận |
|---|---|---|---|---|---|
| **1** | **C: WIP cho KT-847** (Hash-chain audit trên worktree riêng) | **Không** | Thấp (cô lập ở `audit_store.rs` + `audit_fs.rs`; stack buffer giữ heap gần như bất biến) | **Kịp** `[ƯL]` ~90–120 phút (gồm cả `check` + T2) | **Tối ưu nhất** nếu được phép mở worktree WIP trước khi Agent 0 điền `QUEUE.md` |
| **2** | **D (hướng 1): Bổ sung test 2-boot `delete`** củng cố KT-835 | **Không** | Rất thấp (chỉ tăng kiểm chứng hồi quy cho KT-835, không mở feature mới) | **Rất kịp** `[ƯL]` ~50–70 phút (gồm `check` + T2) | **An toàn nhất** nếu kỷ luật nhóm cấm mở code KT mới khi chưa có dòng `QUEUE.md` |
| **3** | **A: Chỉ đóng sổ & chuẩn bị đề xuất `QUEUE.md`** | **Không** | Bằng 0 | Không phát sinh T2 mới | Đúng quy trình 100% nhưng **lãng phí ~2,5 h Thấp điểm `0,5×`** |
| **4** | **B: WIP cho KT-842** (Editor + clipboard) | **Không** (nhưng chưa chốt UX/security boundary) | **Rất cao** (heap hiện `46.718 / 65.536 B`, chỉ còn `18.818 B`; chạm cả UI, `FilesService`, `gpusrv`, WS/native) | **Khó kịp** `[ƯL]` ~3,5–5 h (vượt ngưỡng ≤ 3 h/task và mốc `09:50 JST`) | **Không nên làm lúc này** |

---

#### Phân tích chi tiết từng phương án

##### Phương án C — WIP cho `KT-847` (Hash-chain tamper-evident cho audit log bền) — **[Khuyến nghị #1]**
- **Phạm vi & kiến trúc**:
  - Chỉ nằm trong [audit_store.rs](file:///Users/mps/dvchd/ViFastOs/lib/vifast-gateway-core/src/audit_store.rs) và [audit_fs.rs](file:///Users/mps/dvchd/ViFastOs/user/uigw/src/audit_fs.rs) (kèm kiểm tra khởi tạo tại [termsrv_audit.rs](file:///Users/mps/dvchd/ViFastOs/user/programs/termsrv_audit.rs) và harness `audit-persist.sh`).
  - Định dạng dòng JSONL trong `/audit.log` là nội bộ userland qua `FilesService::write_file`, **không thuộc `spec/protocols/fs.vidl` hay `spec/abi.toml`**.
- **Đánh đổi kỹ thuật cốt lõi**:
  1. **Thuật toán băm & `deny.toml`**: CRC32 chỉ chống lỗi bit/torn-tail, không chống giả mạo. Cần **SHA-256** (`no_std`, 0 `unsafe`, 0 `cfg(target_arch)`). Vì cấm thêm crate ngoài `deny.toml`, dùng hàm SHA-256 sẵn có trong workspace (nếu có) hoặc viết module `sha256` thuần Rust `no_std` (~110–140 dòng, đạt R1/R2/R3/R5).
  2. **Tiết kiệm bump heap (`46.718 / 65.536 B`, còn `18.818 B`)**:
     - Không lưu cả hai chuỗi hex dài (`prev` + `hash`) nếu không cần thiết: chỉ lưu `"seq":N` và `"h":"<64 hex>"` trong mỗi dòng JSONL, trong đó `h_i = SHA256("vifast-audit-v1" || seq_i || h_{i-1} || payload_i)` (với `h_{-1} = [0u8; 32]`). Vì `prev` của dòng `i` chính là `h` của dòng `i-1`, cách này giảm **~50% dung lượng phình thêm** (~75–85 B/dòng thay vì ~155 B/dòng), tránh đẩy `/audit.log` vượt ngưỡng tối đa của `FilesService::read_file` và giảm bộ nhớ lúc `recover`.
     - Tính SHA-256, mã hoá hex và đóng khung dòng trên **stack buffer cố định**, chỉ giữ `tail_hash: [u8; 32]` và `next_seq: u64` trong state của `FsSink`/`AuditStore`, **không** giữ danh sách bản ghi đã flush trong bump heap.
  3. **Phân biệt `TornTail` vs `Tamper` khi `recover` qua nhiều lần boot**:
     - `TornTail`: chỉ được phép xảy ra ở **dòng cuối cùng chưa hoàn chỉnh** (thiếu `\n` hoặc CRC khung dòng cuối sai do sập nguồn dở dang).
     - `Tamper`: bất kỳ dòng nào **đủ khung hoặc nằm trước EOF** mà sai `seq`, hoặc `hash != SHA256(seq, prev_hash, payload)`, hoặc có lỗi CRC ở **dòng giữa** -> bắt buộc trả lỗi/cảnh báo `TamperDetected` tường minh, không được im lặng bỏ qua.
     - Sau `recover`, Boot #2 phải nối tiếp `(next_seq, tail_hash)` từ bản ghi hợp lệ cuối cùng của Boot #1 (tránh reset về `GENESIS` làm gãy chuỗi liên boot).
- **Thời gian & T2**: `[ƯL]` ~60–80 phút code + test đỏ-trước + `audit-persist.sh`; ~25 phút chạy `./bin/vifast check` + T2 (`gate --fast`). Tổng **~90–110 phút** -> **Kịp T2 trước `09:50 JST`**.

##### Phương án D — Củng cố `KT-835` / `KT-742`
Trong 3 ví dụ nêu ở phương án D, chỉ **1 hướng thực sự nên làm ngay**, 2 hướng còn lại có rủi ro kỹ thuật/quy trình:
1. **Thêm kịch bản kiểm chứng 2-boot `delete` cho `KT-835` (`[Khuyến nghị #2 / Dự phòng an toàn]`)**:
   - *Lý do có giá trị*: KT-835 mới nêu `desktop-sync.sh` (16 check) và `audit-persist.sh` (10 check 2 boot); cần xác nhận chắc chắn hành động `delete` (`delete_root` = unlink + sync) không chỉ mất node ở boot 1 mà còn **biến mất vĩnh viễn trên cây Files ở boot 2** kèm audit record bền tương ứng.
   - *An toàn*: Không chạm `spec/`, không sửa `accept()` của test cũ (chỉ bổ sung kịch bản mới/assertion mới cho hành vi của KT-835), không tốn heap guest mới. Kịp T2 dễ dàng (`[ƯL]` ~50–70 phút tổng cộng).
2. **Cắt tail hỏng theo CRC trong `audit_store.rs` (`[KHÔNG nên làm ngay]`)**:
   - Theo ngữ cảnh, `FilesService` trong [fs.rs](file:///Users/mps/dvchd/ViFastOs/lib/vifast-gateway-core/src/fs.rs) chỉ liệt kê `read_file`, `read_prefix`, `write_file(path, data, sync)`, `remove`, `list_dir`, `stat` — **không có `truncate` hay atomic `rename`**.
   - Nếu không có `truncate` trong `fs.vidl` (`spec/` đang đóng băng!), cắt tail ở guest bằng cách đọc cả `/audit.log` rồi `write_file` đè lại từ đầu sẽ: (i) đốt bump heap 64 KiB khi kích thước log lớn lên, và (ii) **mất tính an toàn khi sập nguồn** (ghi đè tại chỗ có thể xoá sạch cả audit log nếu ngắt giữa chừng). Do đó việc này nên tách thành task riêng sau khi kiểm tra hoặc bổ sung `truncate` trong `fs.vidl` (cần Agent 0 duyệt `spec/`).
3. **T-INFRA helper cho soak (`[KHÔNG nên làm lúc này]`)**:
   - Mọi logic tự động chờ/thử lại quanh cổng kiểm dễ giẫm ranh giới cấm retry (`D2-07` trong [AGENTS.md](file:///Users/mps/dvchd/ViFastOs/AGENTS.md)) hoặc thay đổi hành vi harness chạy cổng mà không tăng giá trị sản phẩm trước 10:00 JST.

##### Phương án B — WIP cho `KT-842` (Panel Editor + clipboard) — **[Không nên làm ngay]**
- **Scope tối thiểu nếu buộc phải triển khai**:
  - `DesktopFs` ([files_fs.rs](file:///Users/mps/dvchd/ViFastOs/user/uigw/src/files_fs.rs)): thêm `read_text(path, max)` + `write_text(path, bytes)` (chỉ cho phép tệp ở `/`, **bắt buộc chặn ghi/mở `/audit.log`** để giữ nguyên ranh giới bảo mật của KT-742/KT-835).
  - `DesktopBackend` ([lib.rs](file:///Users/mps/dvchd/ViFastOs/user/uigw/src/lib.rs)): thêm node trạng thái Editor (tối đa 1 buffer nhỏ ~512–1024 B) + clipboard nội bộ cố định kích thước + action `edit_open` / `edit_set` / `edit_save` / `clip_copy` / `clip_paste` qua `Gateway` (kiểm tra writer lease + policy).
  - Cập nhật `desktop-sync.sh` / `desktop.sh` / `desktop_ws.js`.
- **Test đỏ-trước**:
  - Unit: mở tệp > max bị từ chối; mở/ghi `/audit.log` bị từ chối; không có writer lease không thể `edit_save`; `save` gọi `write_file(..., sync=true)`.
  - E2E: sửa tệp qua WS/native, lưu, reboot, mở lại thấy nội dung mới.
- **Vì sao KHÔNG kịp T2 và rủi ro cao**:
  1. **Nguy cơ tràn bump heap `64 KiB` (không free)**: Hiện `desktop-sync` đã dùng **`46.718 / 65.536 B`** (dư `18.818 B`). Thêm panel UI node + chuỗi nội dung Editor + clipboard + `Event::Upsert` lặp lại khi gõ/lưu sẽ tiêu thụ bump heap rất nhanh; cần tối ưu/cố định kích thước buffer và đo đạc lại cả 15 check `desktop.sh` lẫn 16 check `desktop-sync.sh`.
  2. **Mơ hồ thiết kế chưa chốt**: Chưa có `QUEUE.md` định nghĩa cơ chế nhập liệu (từng phím `Actor::Local` hay bulk action `SetText`), kích thước tối đa của tệp Editor, và quy tắc chia sẻ clipboard giữa Terminal/Editor.
  3. **Ước lượng thời gian**: `[ƯL]` **3,5–5 giờ** -> vượt quy định `≤ 3 giờ`/task và gần như chắc chắn **không kịp T2 xanh trước `09:50 JST`**.

##### Phương án A — Chỉ đóng sổ & chờ Agent 0
- Hợp lệ quy trình 100%, phù hợp nếu nghiêm cấm tuyệt đối nhánh WIP chưa có dòng `QUEUE.md`, nhưng sẽ bỏ phí ~2,5 giờ Thấp điểm `0,5×` trên máy đo sạch.

---

### 2. Kế hoạch triển khai chi tiết (cho Phương án khuyến nghị C: `KT-847`, kèm dự phòng D)

> **Nguyên tắc thực thi**: Tạo **worktree/nhánh WIP tách biệt** (ví dụ `git worktree add ../ViFastOs-kt847 -b wip/kt-847`), **không sửa `spec/`**, **không sửa [QUEUE.md](file:///Users/mps/dvchd/ViFastOs/agent/QUEUE.md)**, và chỉ báo cáo là nhánh WIP ứng viên chờ Agent 0 điền `QUEUE.md` để tích hợp.

#### Bước 1: Chuẩn bị & Test đỏ-trước (`[ƯL]` 20–25 phút)
- **Kiểm tra nhanh trong cây** xem workspace `lib/vifast-gateway-core` đã có sẵn cài đặt SHA-256 hay chưa (không thêm crate ngoài `deny.toml`).
- **Tạo test unit đỏ-trước** trong [audit_store.rs](file:///Users/mps/dvchd/ViFastOs/lib/vifast-gateway-core/src/audit_store.rs) (và test ở [audit_fs.rs](file:///Users/mps/dvchd/ViFastOs/user/uigw/src/audit_fs.rs) nếu có mock `FsVidl`):
  1. `chain_links_across_records`: ghi 3 record liên tiếp -> xác minh `seq = 0, 1, 2` và `h[i]` phụ thuộc vào `h[i-1]`.
  2. `detects_middle_byte_tamper`: sửa 1 byte payload (hoặc sửa lại đúng CRC32 của dòng giữa nhưng không đúng SHA-256 chain) -> `recover` **phải báo lỗi `TamperDetected`**, không được cắt bỏ âm thầm.
  3. `detects_truncated_middle_record_deleted`: xoá dòng giữa rồi nối dòng sau lên -> sai `seq` hoặc `h` -> `TamperDetected`.
  4. `allows_torn_tail_only_at_eof`: cắt nửa chừng dòng cuối (thiếu `\n` hoặc CRC cuối hỏng) -> `recover` giữ nguyên chuỗi hợp lệ trước đó (`seq = 0..k-1`, `tail_hash = h[k-1]`), báo cờ `torn_tail = true`, **không** nhầm thành `TamperDetected` ở giữa tệp.
  5. `multiboot_continuation_preserves_chain`: `recover` từ buffer của boot #1, ghi tiếp record ở boot #2 -> toàn bộ tệp 2 boot verify thông suốt từ `seq = 0` không bị reset về `GENESIS`.
- *Lưu ý luật `check-test-teeth`*: Không dùng `let _ = ...;` (tránh lỗi `E_LET_UNDERSCORE` từng gặp ở KT-835); luôn assert kết quả `Result` tường minh.

#### Bước 2: Triển khai cốt lõi (`[ƯL]` 35–45 phút)
1. **Hash SHA-256 (`no_std`, 0 `unsafe`, 0 deps)** (nếu repo chưa có sẵn):
   - `[Đề xuất file mới]` `lib/vifast-gateway-core/src/sha256.rs` (hoặc hàm nội bộ nếu gọn < 150 dòng) với đầu file có header `SPDX-License-Identifier` (R3), không `cfg(target_arch)` (R2), không `unsafe` (R5).
2. **[audit_store.rs](file:///Users/mps/dvchd/ViFastOs/lib/vifast-gateway-core/src/audit_store.rs)**:
   - `[Đề xuất]` Định nghĩa trạng thái chuỗi `ChainState { next_seq: u64, tail_hash: [u8; 32] }` và `AuditRecoverReport { valid_records: usize, valid_bytes: usize, torn_tail: bool, chain: ChainState }` + biến thể lỗi `TamperDetected { line: usize, seq: u64 }`.
   - Khi mã hoá 1 record mới:
     - Tính `h = sha256_record(state.next_seq, &state.tail_hash, payload_canonical_bytes)` bằng **buffer stack** (tránh cấp phát `Vec`/`String` thừa).
     - Gắn `"seq":<u64>,"h":"<64 hex>"` vào dòng JSONL trước khi tính/gắn CRC khung dòng.
     - Cập nhật `state.tail_hash = h`, `state.next_seq += 1` **chỉ sau khi sink ghi thành công** (nếu ghi lỗi, không làm sai lệch `tail_hash` trong RAM).
   - Khi `recover` xác minh toàn bộ dòng từ `GENESIS`:
     - Duyệt từng dòng từ offset `0`. Với dòng có `\n` và pass CRC khung: kiểm tra `seq == expected_seq` và `h == sha256_record(...)`; sai -> trả `Err(TamperDetected { ... })`.
     - Với dòng cuối thiếu `\n` hoặc fail CRC **ngay tại EOF**: ghi nhận `torn_tail = true`, dừng tại offset hợp lệ trước dòng torn đó (không nhận nhầm dòng rác ở giữa file là torn-tail!).
3. **[audit_fs.rs](file:///Users/mps/dvchd/ViFastOs/user/uigw/src/audit_fs.rs) & [termsrv_audit.rs](file:///Users/mps/dvchd/ViFastOs/user/programs/termsrv_audit.rs)**:
   - Khởi tạo `FsSink` bằng kết quả `recover()` để nối tiếp `ChainState` khi boot lại.
   - Đảm bảo hàm `recover` giải phóng/tái sử dụng buffer đọc hoặc đọc theo giới hạn hợp lý để kiểm chứng mức tiêu thụ bump heap trong `desktop-sync.sh` không tiến sát trần `65.536 B`.

#### Bước 3: Tích hợp kiểm thử 2-boot & chuỗi lệnh cổng (`[ƯL]` 30–35 phút)
1. **Cập nhật hoặc bổ sung kiểm tra** trong harness `audit-persist.sh`:
   - Giữ nguyên toàn bộ `accept()` của 10 check hiện có; bổ sung kiểm tra định dạng `"seq"` + `"h"` nối chuỗi liên tục qua 2 boot (dòng đầu boot 2 có `seq = N_boot1`, verify lại toàn bộ `/audit.log` trích ra từ ảnh đĩa sau 2 boot bằng hàm/tool verify độc lập — **hoặc** thêm ca kiểm tra unit với đĩa hỏng byte giữa tệp).
2. **Thứ tự chạy lệnh kiểm**:
   - Lần 1 (nhanh trong khi sửa): `cargo fmt` + test unit `vifast-gateway-core` / `uigw` -> `./bin/vifast t0`
   - Lần 2 (kiểm tra quy tắc + clippy 3 workspace): `./bin/vifast check` (~3 phút)
   - Lần 3 (kiểm tra UI/audit QEMU): chạy `audit-persist.sh` + `desktop-sync.sh` (kiểm tra dòng heap cuối không chạm trần `65536`) + `desktop.sh`
   - Lần 4 (cổng tích hợp T2, **phải bắt đầu chậm nhất lúc 09:20 JST**): `./bin/vifast gate --fast` (~18 phút; nhớ không chạy song song QEMU khác)
   - *Không chạy `nightly --core` trong ca này* (vì chỉ riêng nightly đã mất ~70 phút: L1 560 s + Miri 758 s + mutation 2847 s, sẽ lố mốc 10:00 JST).

#### Bước 4: Thứ tự commit & Điểm dừng nếu gần hết giờ (`09:50 JST`)
- **Thứ tự commit**:
  1. `[KT-847] test: thêm unit test đỏ cho audit hash-chain & phát hiện tamper` (chỉ nếu tách commit; hoặc gộp thành 2 commit xanh sạch):
  2. `[KT-847] core: thêm hash-chain SHA-256 tamper-evident và recover phân biệt torn-tail` (gồm `audit_store.rs` + test unit xanh)
  3. `[KT-847] uigw: nối chuỗi audit bền liên boot và kiểm chứng 2-boot` (gồm `audit_fs.rs` + kiểm tra 2-boot + heap)
  *(Luật `AGENTS.md`: chỉ commit xanh, chạy `cargo fmt`, push nhánh WIP nếu được phép, không `--no-verify`.)*
- **Điểm dừng an toàn (`Hard Cut` 09:15–09:20 JST)**:
  - Nếu đến **09:15 JST** vẫn còn lỗi kẹt ở Bước 2–3 -> **dừng sửa feature**, chạy lại `./bin/vifast check`, ghi rõ trạng thái WIP dở dang + số dòng/test đã pass vào báo cáo `10:00 JST`, tuyệt đối không chạy T2 vội quá `09:50 JST` (`00:50 UTC`).
  - Nếu đã xong Bước 2 lúc **≤ 09:20 JST** -> chạy `./bin/vifast check` + `./bin/vifast gate --fast` để có bộ kết quả T2 xanh hoàn chỉnh trước `09:50 JST`.

---

#### Kế hoạch gọn cho Phương án dự phòng D (nếu chọn không mở KT mới: 2-boot `delete` cho KT-835)
- **File**: harness `desktop-sync.sh` / `audit-persist.sh` (tạo/mở rộng ca 2-boot với thao tác `delete` file thật ở gốc `/` trên `product-desktop`, sync, reboot QEMU lần 2, kiểm tra `list_dir`/cây UI không còn tệp đó và `/audit.log` có đủ record trước/sau boot).
- **Lệnh kiểm**: `./bin/vifast check` -> chạy script 2-boot mới -> `./bin/vifast gate --fast`.
- **Commit**: `[KT-835] test: bổ sung kiểm chứng 2-boot persist sau delete trên product-desktop`.

---

#### Đề xuất dòng `agent/QUEUE.md` gửi Agent 0 (không tự ghi vào file)

Đề xuất xếp sẵn cả **KT-847** (nếu duyệt WIP ngay) và **KT-842** (cho ca sau / cuối tuần), kèm trạng thái yêu cầu `APPROVED` spec:

```markdown
| KT-847 | Hash-chain tamper-evident (SHA-256) cho audit log bền trên `fssrv` (`audit_store.rs`, `audit_fs.rs`): gắn `seq` + `h` liên chuỗi qua reboot, phân biệt `torn-tail` EOF với `tamper` giữa tệp, stack buffer giữ nguyên ngân sách bump heap 64 KiB; bổ sung verify 2-boot ở `audit-persist.sh` | KT-742, KT-835 | 2–3 h (≤ 1500 dòng/tệp, 0 deps mới ngoài `deny.toml`, không sửa `spec/`) | READY *(chờ Agent 0 điền)* | `check` PASS; unit test tamper giữa tệp / xoá dòng / torn-tail / multi-boot PASS; `audit-persist.sh` + `desktop-sync.sh` heap < 56 KiB; `gate --fast` (T2) PASS | **Không cần `APPROVED` spec** |
```

Và đề xuất bổ sung cho **KT-842** (để Agent 0 chốt ranh giới trước khi chạy ở khung thấp điểm tiếp theo):
```markdown
| KT-842 | Panel Editor đọc/ghi tệp `/` qua `fssrv` (`FilesService::write_file` sync) + clipboard nội bộ trên `GuestDesktop`: chặn đọc/ghi `/audit.log`, buộc kiểm writer lease & giới hạn kích thước tệp/buffer để giữ bump heap `desktop-sync` dưới ngưỡng `65.536 B` | KT-835 | 3 h (gồm kiểm `gpusrv` renderer + WS/native sync) | READY *(chờ Agent 0 duyệt phạm vi & giới hạn heap)* | `check` PASS; unit test chặn `/audit.log` & lease PASS; `desktop.sh` + `desktop-sync.sh` (kèm ca sửa+lưu+reboot) PASS; `gate --fast` (T2) PASS | **Không cần `APPROVED` spec** *(trừ khi muốn mở thêm `truncate` ở `fs.vidl`)* |
```

*(Lưu ý với Agent 0: trong nhóm U4/U5 chỉ `KT-840` (`input.vidl`), `KT-841` (`term.vidl`), `KT-843` (nếu thêm generation counter vào `fs.vidl`), `KT-844` (`net.vidl`) mới cần dòng `APPROVED <YYYY-MM-DD> Agent 0` cho `spec/`.)*

---

### 3. Rủi ro / Lợi ích của việc làm mã khi chưa có dòng `QUEUE.md` & Khuyến nghị chốt

- **Rủi ro**:
  1. **Lệch ưu tiên của Agent 0**: Agent 0 có thể muốn đẩy U4 (`KT-840`/`KT-841`/`KT-842`) trước U6 (`KT-847`) hoặc thay đổi thiết kế định dạng audit log.
  2. **Rủi ro quy trình nếu merge nhầm**: Code chưa có task trên `QUEUE.md` tuyệt đối không được trộn thẳng vào nhánh tích hợp chính hoặc cập nhật `QUEUE.md` thay Agent 0.
- **Lợi ích (nếu cô lập bằng worktree WIP)**:
  1. Tận dụng trọn vẹn **~2,5 giờ Thấp điểm `0,5×`** trước mốc cao điểm `01:00 UTC` (`10:00 JST`), khi máy đo đang tải thấp và tri thức về `audit_store.rs`/`audit_fs.rs`/`KT-835` còn nguyên vẹn.
  2. Nếu T2 xanh trước `09:50 JST`, lúc `10:00 JST` có thể bàn giao ngay cả mã chạy được lẫn bằng chứng T2 sạch trên worktree WIP; Agent 0 chỉ việc thêm dòng `QUEUE.md` và cho merge/chạy `nightly`.

#### Khuyến nghị dứt khoát
1. **Nên bắt đầu ngay trên worktree WIP tách biệt — chọn Phương án C (`KT-847`)**, đặt ngưỡng cắt cứng chạy `check` + T2 lúc **09:15 JST** để hoàn tất trước **09:50 JST (`00:50 UTC`)**. Không chạm `spec/`, không chạm [QUEUE.md](file:///Users/mps/dvchd/ViFastOs/agent/QUEUE.md), không merge vào nhánh chính khi chưa được Agent 0 ghi `QUEUE.md`.
2. **Nếu quy ước dự án cấm tuyệt đối mở code tính năng mới (dù ở nhánh WIP) khi chưa có dòng `QUEUE.md`**: chuyển ngay sang **Phương án D (mục 1: thêm kịch bản 2-boot `delete` củng cố KT-835)**, rồi chốt T2 trước `09:50 JST` kèm bộ đề xuất `QUEUE.md` trên cho Agent 0. **Không mở `KT-842` (Phương án B)** trong cửa sổ thời gian này.
