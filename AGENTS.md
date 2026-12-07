# AGENTS.md — luật làm việc trong repo ViFastOs

Cập nhật: 2026-11-24 (D2-256: lịch vận hành theo khung giờ DeepSeek; KT-242: ba tầng kiểm, tầng L1, tái dùng bằng chứng). Nguồn sự thật của vòng vá:
[`docs/QUYET-DINH-sau-review.md`](docs/QUYET-DINH-sau-review.md) (gọi tắt **QD**).
Tệp này áp cho **mọi** agent làm việc trong repo. Phần **riêng dòng OS v2** ở §12 của tệp này. **Dòng ViScript đã tách sang repo riêng** — xem [`VISCRIPT.md`](VISCRIPT.md).

## 1. Thứ tự nguồn sự thật

Khi hai nguồn nói khác nhau, **nguồn đứng trước thắng**:

1. **Code + harness** — thứ chạy được và đo được: `bin/`, `kernel/`, `lib/`, `sim/`, `boot/`, `tools/`, `test/`, sim, tệp `.scn`, TAP, log cổng.
2. **`spec/`** — `spec/abi.toml`, `spec/kernel.toml`: một nguồn sự thật duy nhất cho ABI. (Ngữ nghĩa ViScript: `docs/SPEC-lex.md` trong repo **ViScript**.)
3. **`agent/DECISIONS.md`** (D-01..D-08, D2-01..D2-95). (Quyết định ViScript VD-01…: `agent/DECISIONS.md` trong repo **ViScript**.)
4. **Tài liệu thiết kế** — [`docs/v2/ViFastOs-v2-thiet-ke.md`](docs/v2/ViFastOs-v2-thiet-ke.md). (Thiết kế ViScript: `docs/ViScript-thiet-ke.md` trong repo **ViScript**.)

QD mạnh hơn hai tài liệu thiết kế. Không có nguồn nào cho phép **nới ngưỡng để qua cổng**.

Nhãn số liệu (bắt buộc, QD §2.2): `[V1:CODE]` `[V1:ĐO]` `[V1:DOC]` (từ dossier, giữ độ tin cậy gốc), `[TK]` thiết kế mới (**mặc định** cho dòng không nhãn), `[GT]` giả thuyết, `[ƯL]` số ước lượng cần đo. Hằng số thiết kế là `[TK]`, **không** phải `[ƯL]`. Số đo chỉ do `./bin/vifast nightly` / `vis-dev nightly` sinh; tài liệu không chứa số đo viết tay (QD §9 Q12).

## 2. Bản đồ tài liệu

| Nhóm | Đường dẫn | Trạng thái |
|---|---|---|
| Quyết định vòng vá | `docs/QUYET-DINH-sau-review.md` | nguồn sự thật, **cấm sửa** |
| Thiết kế v2 | `docs/v2/ViFastOs-v2-thiet-ke.md` | cấm sửa (chỉ Agent 0 / Agent 1 theo QD) |
| Điều khiển OS | `agent/{QUEUE,STATE,BLOCKED,DECISIONS}.md`, `JOURNAL/`, `reports/` | xem bảng chủ sở hữu §3 |
| Lưu trữ v1 | `docs/v1/` (toàn bộ báo cáo `agent2-report-*`, `overnight-log.md`, `decisions/`, `KNOWN-ISSUES.md`) | **đọc-only** |

## 3. Ai ghi tệp nào

| Tệp | Người ghi | Ghi chú |
|---|---|---|
| `agent/QUEUE.md`, `agent/DECISIONS.md` | **Agent 0** (qua người điều phối) | Agent 2 **không** sửa; cần đổi thì BLOCKED + đề xuất |
| `agent/STATE.md`, `agent/BLOCKED.md`, `agent/JOURNAL/`, `agent/reports/` | **Agent 2** dòng OS | STATE cập nhật **sau mỗi bước** |
| `spec/` | chỉ task được ghi rõ (KT-04a, KT-04b một lần theo D2-32, **KT-05** một lần theo D2-33/D2-35, ST-02a, ST-02b chỉ bảng mã lỗi) | xem §4 |
| `AGENTS.md` | người điều phối / Agent 0 | Agent 2 không sửa |

Hai QUEUE **độc lập**: một task OS bị BLOCKED **không** chặn dòng ViScript và ngược lại (trừ cặp phụ thuộc ghi trong chính QUEUE).

## 4. Cấm

Cấm tuyệt đối, không có ngoại lệ "tạm thời":

1. **Sửa `spec/`** trừ task được ghi rõ trong QUEUE (`KT-04a`: `spec/abi.toml`, `spec/kernel.toml`; `KT-04b`: một lần theo D2-32, chỉ chép draft reserved đã sửa + D2-29; `KT-05`: một lần, chỉ chép `[method_signature]` + `[debug_info].return_channel` theo D2-33/D2-35; `ST-02a`: `docs/SPEC-lex.md` (nay ở repo ViScript); `ST-02b`: chỉ bảng mã lỗi trong SPEC/phụ lục, theo VD-27). Mọi thay đổi ABI/ngữ nghĩa khác phải qua Agent 0 (D2-04, D2-22).
2. Sửa `accept()` / kỳ vọng / snapshot của harness để test xanh.
3. Thêm `#[ignore]`, `#[should_panic]` để né, tắt test, hoặc bỏ case khỏi danh sách chạy.
4. **Nới ngưỡng** (thời gian, seed, số ca đỏ, `MAX_IO`, `MAX_TCBS`, `MAX_OBJECTS`, `KERNEL_STATIC_BUDGET`).
5. **Retry** để qua cổng (D2-07). Flake ghi `T-INFRA` kèm log; chạy lại **tối đa một lần** chỉ để phân loại, không để lấy xanh.
6. Sửa `docs/QUYET-DINH-sau-review.md`, `docs/v2/ViFastOs-v2-thiet-ke.md`.
7. Sửa bất kỳ tệp nào trong `docs/v1/` (kho lưu trữ v1, tag `v1-archive`).
8. Thêm `unsafe` ngoài danh sách crate đóng (D2-17); thêm `cfg(target_arch)` vào kernel/runtime.
9. Thêm phụ thuộc crate ngoài allowlist giấy phép (D2-21, QD §9.3).
10. Đưa số đo viết tay vào tài liệu.
11. **Dùng GitHub Actions / CI trên GitHub** (D2-241, chỉ đạo trực tiếp của người điều phối 2026-11-22).
    Không tạo `.github/workflows/**`, không workflow nào khác của GitHub. Cổng chạy **trên máy**
    (`./bin/vifast check|gate --dev|gate --fast|nightly`); nếu cần chạy định kỳ thì dùng script +
    bộ hẹn giờ trên máy, **không** dùng dịch vụ CI ngoài. Lý do: cổng có bước QEMU nhiều phút và
    ngưỡng thời gian/đo đạc chỉ đúng trên máy đo — CI ngoài sẽ sinh bằng chứng **không hợp lệ**
    mà vẫn xanh, tức là bỏ âm thầm phép kiểm (trái §4.2/§4.3).

## 5. v1 đã đóng băng

- Tag **`v1-archive`** trên commit `ca2eaf5`. **Không** có tag `v1-final`.
- `docs/v1/` là **đọc-only**: toàn bộ báo cáo `agent2-report-*` của v1, `overnight-log.md`, `decisions/`, `KNOWN-ISSUES.md`, `README.md`.
- **Không soak lại v1**, không phát triển v1, không mở tính năng trên v1 (D-02 hết hiệu lực từ khi lưu trữ, QD §2.3).
- Sổ lỗi v1 còn mở đã mang sang v2 dưới dạng ca kiểm: [`docs/v1/KNOWN-ISSUES.md`](docs/v1/KNOWN-ISSUES.md).

## 6. Lệnh

```bash
./bin/vifast check                  # nhanh: fmt + clippy + luật cấu trúc, không chạy sim
./bin/vifast gate --dev             # T1: kiểm tích hợp nhanh (§6.1) — KHÔNG phải full gate
./bin/vifast gate --fast            # T2: cổng đầy đủ, bắt buộc trên ứng viên tích hợp
./bin/vifast nightly                # L1 100.000 seed, mutation, Miri, soak (không chạy trong vòng task)

./vis-dev check             # dòng ViScript
./vis-dev gate --fast       # cổng bắt buộc cuối mỗi task ViScript
./vis-dev nightly
```

- Lệnh OS nằm ở `bin/vifast` (wrapper tương thích `bin/v2`). Có thể `export PATH="$PWD/bin:$PATH"` rồi gõ `vifast …`; tài liệu dùng dạng đầy đủ `./bin/vifast`.
- `./bin/vifast nightly` và soak **không** chạy song song với build/cổng khác.
- **L1 đã bật** trong `gate --fast` từ KT-08 (1.000 seed; nightly 100.000 seed).
- Chưa có `gate` đầy đủ trong vòng 1; `gate --fast` là **T2** (đầy đủ nhất hiện có).
- Đo thời gian L1 ngay khi sim chạy; vượt 60 s thì giảm seed của `--fast`, **không** giảm invariant (QD §5.2).

### 6.1 Ba tầng kiểm (KT-242, A0 2026-11-20)

| Tầng | Lệnh | Nội dung | Khi chạy |
|---|---|---|---|
| **T0** | agent tự chạy | `cargo test -p <crate>`, test đỏ-trước, checker liên quan | trong lúc sửa |
| **T1** | `./bin/vifast gate --dev` | fmt/lint + luật + checker + compile-fail + L0 + L1 1.000 + smoke QEMU; **bỏ 8 bước selftest harness** | trước khi tích hợp nhóm thay đổi |
| **T2** | `./bin/vifast gate --fast` | đầy đủ mọi bước | trên ứng viên tích hợp / bàn giao |

- **T1 không phải full gate.** Không được gọi kết quả T1 là "full gate PASS"; output T1 in rõ nhãn.
- Không bỏ âm thầm bước nào: mỗi bước bị bỏ in `--- <tên>: BỎ QUA (T1 — chỉ chạy ở T2)`.
- **T2 bắt buộc ngay** (không trì hoãn) khi thay đổi chạm: đồng bộ SMP/memory ordering/vòng đời
  đối tượng; page table/quyền truy cập/revoke/allocator; boot/linker/layout ảnh/toolchain; persist
  và toàn vẹn dữ liệu; bản sửa cho lỗi chỉ tái hiện dưới stress.
- `main` có thể ở trạng thái "đã kiểm T1, chờ T2" — phải ghi rõ; **không** gọi là ứng viên nghiệm thu.

### 6.2 Tầng L1

| Mức | Seed | Dùng khi |
|---|---:|---|
| **L1-smoke** | 1.000 (mặc định của `gate --fast`/`--dev`) | mọi lần T1/T2 |
| **L1-medium** | 10.000 | thay đổi chạm sim/scheduler/IPC |
| **L1-full** | 100.000 × 4 cấu hình = 400k (hợp đồng K6) | ứng viên nghiệm thu |

```bash
bash tools/l1-tier.sh --tier smoke|medium|full   # tự chia lô, gộp bảng, đỏ nếu thiếu seed
bash tools/l1-tier.sh --selftest                 # 27 ca, không chạy sim
```

Không gọi smoke/medium là "tương đương full". Chia lô **không** đổi seed/`SO_OP`/cấu hình/ngưỡng.

### 6.3 Tái dùng bằng chứng (chống chạy lặp vô ích)

Mỗi phép đo lưu **khóa đầu vào**: `commit` + `build-inputs` + `toolchain` + `config/seed` +
`binary.sha256` (+ dòng `# build:` của ảnh nếu dùng ảnh) + lệnh + kết quả + log.

- Chỉ sửa tài liệu/runner **không** ảnh hưởng phép kiểm ⇒ **giữ bằng chứng cũ**, ghi lý do.
- **Không** chỉ nhìn SHA ảnh để quyết định tái dùng L1: L1 còn phụ thuộc source mô phỏng, harness,
  cấu hình, seed.
- **Nợ P20**: sha256 ảnh **phụ thuộc thư mục build**; danh tính bền là dòng
  `# build: algo=… inputs=… dirty=…`.
- Thiếu dữ liệu / không chắc ⇒ **chạy**, không PASS mặc định.
- Mặc định **≤ 1 đợt T2 theo lịch / 24 giờ**, cộng 1 đợt trên ứng viên bàn giao nếu đầu vào đổi;
  vượt phải có lý do kỹ thuật và ghi lại.
- Không chạy lại L1-full/soak trên cùng fingerprint chỉ để tăng số lần PASS.

### 6.4 Lịch vận hành theo khung giờ DeepSeek (D2-256)

Tối ưu chi phí token và tận dụng tối đa máy đo cục bộ theo biểu giá giờ của DeepSeek API
(nguồn chuẩn **`UTC`**; thấp điểm giảm **50 %** mọi loại token, cao điểm **2×** chỉ áp dụng
Thứ 2–Thứ 6 trừ lễ công Trung Quốc). Kiểm tra khung hiện tại trước khi mở phiên bằng:
`date -u '+%u %H:%M UTC'` (`1..5` = T2–T6, `6..7` = cuối tuần).

| Khung giờ | `UTC` (chuẩn) | `ICT` (`UTC+7`, VN) | `JST` (`UTC+9`, máy đo) | Biểu giá | Chế độ bắt buộc |
|---|---|---|---|---|---|
| **Cao điểm 1** *(3 h, T2–T6)* | `01:00–04:00` | `08:00–11:00` | `10:00–13:00` | **2×** | **CHẠY NẶNG**: T2 gộp lô (`gate --fast`), `repro-check.sh --arch`, `l1-tier.sh --tier medium`, `vifast-bench`, bảo trì máy |
| **Khe thấp điểm trưa** *(2 h, T2–T6)* | `04:00–06:00` | `11:00–13:00` | `13:00–15:00` | **0,5×** | **PHÁT TRIỂN NGẮN (≤ 2 h)**: triage log Cao điểm 1, bugfix gọn, journal/RFC, chốt ứng viên sạch trước `05:50 UTC` |
| **Cao điểm 2** *(4 h, T2–T6)* | `06:00–10:00` | `13:00–17:00` | `15:00–19:00` | **2×** | **CHẠY NẶNG DÀI NHẤT**: `v2 nightly --all` (L1 400k + Miri + `mutants`), `nightly --soak` (3 arch + đĩa thật), `l1-tier.sh --tier full` |
| **Thấp điểm chính** *(15 h liên tục, T2–T6)* | `10:00–01:00` (+1) | `17:00–08:00` (+1) | `19:00–10:00` (+1) | **0,5×** | **PHÁT TRIỂN TÍNH NĂNG & REFACTOR**: mở tối đa 4 slot worktree (`wt.sh`), viết mã/test đỏ-trước/RFC, sub-agent chạy T0+T1 |
| **Cuối tuần & lễ công TQ** *(63 h liên tục)* | T6 `10:00` → T2 `01:00` | T6 `17:00` → T2 `08:00` | T6 `19:00` → T2 `10:00` | **0,5×** | **TỰ DO**: chạy đầy đủ cả phát triển 4 slot song song lẫn các đợt T2/nightly giữa chặng |

**Quy tắc thi hành:**

1. **Biên an toàn 10 phút (`00:50 UTC` & `05:50 UTC`, T2–T6)**: ngừng mở task code mới và ngừng
   spawn sub-agent mới; chốt commit + T1 đang dở để bàn giao nhánh cho Lead chạy cổng nặng đúng
   lúc bước sang Cao điểm.
2. **Giờ Cao điểm — 0/tối thiểu token LLM**:
   - **Cấm** spawn nhiều sub-agent phát triển tính năng mới trong khung `01:00–04:00` và
     `06:00–10:00 UTC` (T2–T6).
   - Toàn bộ việc chạy nặng chạy độc quyền trên máy đo (`qemu_foreign=0`, `dirty=0`) bằng script /
     bộ hẹn giờ cục bộ (**không** GitHub Actions theo §4.11) và ghi log ra tệp.
   - Nếu cổng nặng hoặc soak báo **ĐỎ** trong giờ Cao điểm: chỉ lưu log + phân loại `T-INFRA`
     (tối đa 1 lượt ngắn của Lead); **dồn vòng điều tra/vá mã nhiều lượt LLM sang khung Thấp điểm
     kế tiếp** (`04:00 UTC` hoặc `10:00 UTC`).
3. **Giờ Thấp điểm — tối đa hoá năng suất code (giá 0,5×) + Prompt Cache**:
   - Sub-agent chỉ chạy **T0 (`v2 t0`) + T1 (`v2 gate --dev`)**; Lead chỉ chạy **T2 (`v2 gate --fast`,
     ~10 phút)** trong khối 15 h đêm khi cần mở khoá đường găng cho đợt kế — còn toàn bộ `nightly --all`,
     `soak`, `L1-full`, `repro-check` 3 arch gom chạy ở giờ Cao điểm.
   - Giữ đầu ngữ cảnh ổn định (`AGENTS.md`, `STATE.md`, `QUEUE.md` gọn), tránh chèn timestamp biến đổi
     ở đầu prompt, giữ đúng 1 tệp `JOURNAL/kt<n>-<ten>.md`/task để tối đa hoá DeepSeek prompt cache-hit.
4. **Không nới luật vì lịch giờ**: lịch giờ chỉ đổi **thời điểm chạy**, không bỏ T2 trên ứng viên
   tích hợp (§6.1), không retry lấy xanh (§4.5), và tuân thủ tái dùng bằng chứng (§6.3 — cùng
   fingerprint không chạy lại `L1-full`/soak vô ích chỉ vì đang là giờ Cao điểm).

## 7. Commit

- Dòng OS: `[KT-##] <tóm tắt>` — ví dụ `[KT-07] boot riscv64 qua OpenSBI, 50 boot 0 lỗi`.
- Dòng ViScript: `[ST-##] <tóm tắt>` — ví dụ `[ST-04] lexer theo SPEC-lex`.
- Hậu tố task con giữ nguyên: `[KT-04a]`.
- Mỗi commit: `cargo fmt` đã chạy, cổng `--fast` xanh, header SPDX đúng loại tệp (QD §9.3: `//` cho Rust/asm, `#` cho `.vis .vish .vidl .toml`).
- Commit chạm `kernel/` hoặc `lib/` phải xanh `--fast`; lỗi logic phải có `.scn` đỏ trước (D2-05).
- Hồi quy ⇒ **revert trước**, điều tra sau (D2-03).
- **Push sau mỗi commit xanh của task**: `git push origin main`; tag đẩy riêng `git push origin <tag>`. Không push khi cổng đỏ; không push commit WIP.
- Hook `vifast-guard` đòi `VIFAST_ROLE=lead` khi commit/push lên nhánh bảo vệ. Agent **không** tự
  đặt biến này và **không** dùng `--no-verify`: stage xong thì báo lead commit.

## 8. Duyệt

- Duyệt **chỉ** bằng một dòng trong tệp, không bằng chat:
  `APPROVED <YYYY-MM-DD> Agent 0` — ghi ngay dưới mục task trong `agent/QUEUE.md` (ViScript: `agent/QUEUE.md` trong repo ViScript), kèm một mục D2/VD mới nếu quyết định thay đổi nội dung.
- `KT-04d` = **APPROVED 2026-11-12 Agent 0** (gói bản 2 + D2-35..43); **KT-05 mở**. `ST-02a` = **DONE** (APPROVED 2026-11-12). **Dòng ViScript đã tách sang repo riêng** (`VISCRIPT.md`): đọc `agent/ROADMAP.md`, báo cáo mới nhất `ls agent/reports/ | sort -V | tail -1`, rồi `agent/QUEUE.md` **trong repo ViScript**. Tệp luật không chứa số đếm để không lỗi thời.
**Quy trình hiện hành**: VD-119 (Agent 0 soạn, Agent 2 dán nguyên văn, commit `[ST-00]`).
- Agent 2 soạn nháp spec ở trạng thái REVIEW; sau duyệt chỉ Agent 0 sửa (D2-22).
- Không tự duyệt, không tự suy ra "coi như đã duyệt".

## 9. QEMU và tiến trình nền

- **Cấm** `pkill -f qemu-system` toàn cục: chỉ giết **PID do chính task tạo** (`kill <pid>`, hoặc `pkill -P <pid>`).
- Tối đa 3 QEMU song song; sim dùng tối đa `số core − 1`.
- Máy bận/QEMU treo: giết đúng PID đã ghi, ghi `T-INFRA`, tiếp.

## 10. Trạng thái task

`QUEUE.md` dùng đúng 4 trạng thái: `READY | BLOCKED | REVIEW | DONE`.
`vifast-agentctl --project v2` : `next` (task kế có phụ thuộc đã DONE) **bỏ qua REVIEW**, `start <id>`, `done <id>`, `block <id> <lý do>`, `report`. (ViScript: dùng `agent/` trong repo ViScript.)
Mỗi task ≤ 3 giờ; task lớn hơn phải tách (QD §5.1, §10.4).

## 11. Định nghĩa "bàn giao xong"

Người mới mở máy, đọc **một** thư mục `agent/` + **hai** tài liệu là chạy được vòng lặp mà không hỏi ai: mọi task có (i) tiêu chí đo được, (ii) ngân sách, (iii) lệnh cổng, (iv) trạng thái.

---

## 12. Riêng dòng v2 (sáp nhập `v2/AGENTS.md` — `KT-467`/`D2-320`)

> Phần này là nội dung `v2/AGENTS.md` trước `KT-467`, đã cập nhật **đường dẫn** theo bố cục gọn
> (mã OS ở gốc repo: `bin/`, `kernel/`, `lib/`, `sim/`, `boot/`, `tools/`, `test/`, `agent/`;
> tài liệu v2 ở `docs/guides/`). **Không** đổi luật nào.

### 1. Thứ tự nguồn sự thật (áp cho v2)

1. **Code + harness** ở gốc repo (`bin/`, `kernel/`, `lib/`, `sim/`, `boot/`, `tools/`, `test/`): crate chạy được, sim, `.scn`, TAP, log cổng.
2. **`spec/`** — `spec/abi.toml`, `spec/kernel.toml`: một nguồn sự thật duy nhất; code sinh từ spec không sửa tay (D2-11).
3. [`agent/DECISIONS.md`](agent/DECISIONS.md) — D-01..D-08 (chỉ v1) + **D2-01..D2-95**.
4. Tài liệu thiết kế [`docs/v2/ViFastOs-v2-thiet-ke.md`](docs/v2/ViFastOs-v2-thiet-ke.md) — tham chiếu, không phải hiện trạng.

QD thắng tài liệu thiết kế. Số đo chỉ do `./bin/vifast nightly` sinh.

### 2. Tài liệu thiết kế và điều khiển

| Tệp | Vai trò |
|---|---|
| [`docs/v2/ViFastOs-v2-thiet-ke.md`](docs/v2/ViFastOs-v2-thiet-ke.md) | thiết kế đầy đủ (mục 3 kiến trúc, 4 kernel, 9 kiểm thử, 10 lộ trình K0→K6, 11 quy trình) |
| [`docs/v1/KNOWN-ISSUES.md`](docs/v1/KNOWN-ISSUES.md) | 7 lỗi v1 mang sang v2 + ca kiểm tương ứng |
| [`agent/QUEUE.md`](agent/QUEUE.md) | 49 dòng: vòng 1 + K1a' + K1b + K1c (DONE) + **K2** (KT-35..KT-43) |
| [`agent/DECISIONS.md`](agent/DECISIONS.md) | D-01..D-08 (v1) + D2-01..D2-95 |
| [`agent/STATE.md`](agent/STATE.md) | HEAD, BUILD_ID, task, bước — Agent 2 cập nhật sau mỗi bước |
| [`agent/BLOCKED.md`](agent/BLOCKED.md) | task bị chặn + câu hỏi cho Agent 0 |
| `agent/JOURNAL/`, `agent/reports/` | nhật ký ngày, `R<n>-v2.md` + `R<n>-v2.json` |

### 3. Trạng thái duyệt hiện tại

- **KT-04d = APPROVED 2026-11-12 Agent 0**: đã duyệt checklist 5 mục/method + 21 kịch bản ABI + draft chữ ký (D2-35..43). **KT-05 đã mở** (`vifast-gen` + gen-check); sau duyệt chỉ Agent 0 sửa `spec/`. T04 cũ = KT-04d.
- Câu hỏi O1 của vòng review (**Exit** vào ABI bằng gì) **đã chốt** trong QD §1 Q-A: syscall **14 `Exit(code)`**: lưu `exit_code`, TCB `BlockedOnSend` trên `fault_ep` mang `FaultKind::Exit{code}` (không Reply); procsrv `Recv` xong mới `Inactive`; `wait`/`kill` là giao thức procsrv. Không mở lại.
- `./bin/vifast check` và `./bin/vifast gate --fast` **đã có từ KT-03** (`gate --fast` PASS); `gen-check` bật từ KT-05, L1 từ KT-08.

### 4. Riêng của dòng OS

- Lộ trình không ngày: K0 → **K0.5 boot riscv64** → K1a (sim store giả + CNode/MDB) → K1a' (objmem + Miri) → K1b (TCB, scheduler, MCS donation) → K1c (IPC/Reply/Notification/WaitAddr/Exit) → K2 VM → K3 riscv64 đủ → K3.5 procsrv + shell Rust → K6 tương đương v1 → K4'/K5' (aarch64, x86_64, UEFI).
- **Chỉ riscv64 tới K6** (D2-10); 2 arch còn lại chỉ giữ số reserved trong `abi.toml`.
- Trace **luôn bật**, không có cờ tắt (D2-09). Test kernel **không** nằm trong boot sản phẩm (D2-08).
- Cổng cứng `.data + .bss ≤ 256 KiB` [TK], đo ở K0.5 (QD §3.5).
- **L1 đã bật** từ KT-08 trong `gate --fast`: sim 1.000 seed; nightly 100.000 seed.
- **Toolchain ghim Rust 1.100.0** ở `rust-toolchain.toml`, `kernel/rust-toolchain.toml`,
  `rust-version` (`Cargo.toml`), `tools/repro-build.sh`, `tools/repro-build-windows.ps1`.
  Đổi toolchain là thay đổi **ảnh hưởng ảnh** ⇒ phải build ảnh mới + đo lại K6.
- **Ba tầng kiểm** (KT-242): T0 agent tự chạy, **T1** `gate --dev`, **T2** `gate --fast`.
  T1 **không** phải full gate — xem `AGENTS.md` §6.1. **Tầng L1** smoke/medium/full: §6.2.
- **Tái dùng bằng chứng** theo khóa đầu vào (`commit` + `build-inputs` + `toolchain` + `config` +
  `binary.sha256` + dòng `# build:` của ảnh), fail-closed khi thiếu: `AGENTS.md` §6.3.
- **Nợ P20**: sha256 ảnh **phụ thuộc thư mục build** (cùng `build-inputs` vẫn ra sha khác nhau giữa
  các thư mục). Danh tính bền là dòng `# build: algo=… inputs=… dirty=…`; **không** dùng sha ảnh
  làm danh tính xuyên thư mục.
- Cấm `pkill -f qemu-system` toàn cục: chỉ `kill <pid>` của chính task. Tối đa 3 QEMU song song.
- **Không GitHub Actions** (D2-241): **không** `.github/workflows/**`, **không** dịch vụ CI
  ngoài. Cổng chạy trên máy (`check`/`gate --dev`/`gate --fast`/`nightly`); chạy định kỳ thì
  dùng script + hẹn giờ cục bộ. Lý do: QEMU + ngưỡng thời gian chỉ đúng trên máy đo.
- **Lịch vận hành theo giờ DeepSeek** (`D2-256`, chi tiết `AGENTS.md` §6.4):
  - **Giờ Cao điểm (2× giá, T2–T6: `01:00–04:00` & `06:00–10:00 UTC` = `08:00–11:00` & `13:00–17:00 ICT` = `10:00–13:00` & `15:00–19:00 JST`)**: **chạy nặng cục bộ (0/tối thiểu token LLM)** — `v2 nightly --all`, `v2 nightly --soak`, `l1-tier.sh --tier medium|full`, `v2 gate --fast` gộp lô, `repro-check.sh --arch`, `vifast-bench`. Ngừng mở task/sub-agent mới trước mốc **10 phút** (`00:50` & `05:50 UTC`); lỗi phát sinh chỉ thu log, để phiên Thấp điểm sửa.
  - **Giờ Thấp điểm (0,5× giá: `10:00–01:00 UTC` 15 h liên tục, khe trưa `04:00–06:00 UTC` 2 h, trọn cuối tuần T6 `10:00 UTC` → T2 `01:00 UTC` 63 h & lễ công TQ)**: **phát triển tính năng & refactor** tối đa 4 slot worktree (`wt.sh`), sub-agent chỉ chạy T0/T1; khe trưa chỉ làm task ≤ 2 h và cắt trước `05:50 UTC`. Không nới bất kỳ ngưỡng/cổng nào.
- Ngân sách 3 giờ/task; vượt thì dừng, ghi tiến độ, chuyển task không phụ thuộc.

### 5. Lệnh

```bash
./bin/vifast check                  # nhanh: fmt + clippy + luật, không chạy sim
./bin/vifast gate --dev             # T1: kiểm tích hợp nhanh — KHÔNG phải full gate
./bin/vifast gate --fast            # T2: cổng đầy đủ, bắt buộc trên ứng viên tích hợp
./bin/vifast nightly                # L1 100.000 seed, mutation, Miri, soak

bash tools/l1-tier.sh --tier smoke|medium|full   # ba mức L1 (tự chia lô)
bash tools/l1-tier.sh --selftest                 # 27 ca, không chạy sim
```

Lệnh nằm ở `bin/vifast`; wrapper tương thích `bin/v2`. Có thể `export PATH="$PWD/bin:$PATH"` để gõ
`vifast …`.
Gốc repo suy **một chỗ** ở `bin/lib/os-root.sh` (`OS_ROOT` = gốc repo, `OS_SRC` = cây mã; sau
`KT-467` `OS_SRC = OS_ROOT`; `v2_path <rel>` giữ tương thích tiền tố; override bằng env `OS_ROOT`) —
`KT-466`/`KT-467`/`D2-320`. Checker `python3.12 tools/check-no-v2-prefix.py` (bước 93 của `vifast
check`, cờ `--strict-paths`) chặn đường dẫn cứng `v2/` ở vị trí thực thi; legacy có lý do khai
trong `tools/no-v2-prefix-allow.txt` (**rỗng** từ `KT-467`).

`gate --fast` chạy các làn song song cho checker **chỉ đọc**; bước QEMU/persist/git-guard và bước
**sửa cây** giữ **độc quyền** ở làn `sau`. Log từng bước phát lại theo số thứ tự cố định nên log
hai lần chạy vẫn so sánh được.

Commit: `[KT-##] <tóm tắt>`. Push sau mỗi commit xanh: `git push origin main`. Duyệt: dòng `APPROVED <YYYY-MM-DD> Agent 0` trong `agent/QUEUE.md`.
