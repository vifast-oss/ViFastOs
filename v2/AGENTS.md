# AGENTS.md — dòng ViFastOs v2 (tóm tắt)

Bản đầy đủ: [`../AGENTS.md`](../AGENTS.md). Tệp này chỉ thêm phần riêng của `v2/`.
Nguồn sự thật của vòng vá: [`../docs/QUYET-DINH-sau-review.md`](../docs/QUYET-DINH-sau-review.md) (**QD**).

## 1. Thứ tự nguồn sự thật (áp cho v2)

1. **Code + harness** trong `v2/`: crate chạy được, sim, `.scn`, TAP, log cổng.
2. **`spec/`** — `spec/abi.toml`, `spec/kernel.toml`: một nguồn sự thật duy nhất; code sinh từ spec không sửa tay (D2-11).
3. [`agent/DECISIONS.md`](agent/DECISIONS.md) — D-01..D-08 (chỉ v1) + **D2-01..D2-95**.
4. Tài liệu thiết kế [`../docs/v2/ViFastOs-v2-thiet-ke.md`](../docs/v2/ViFastOs-v2-thiet-ke.md) — tham chiếu, không phải hiện trạng.

QD thắng tài liệu thiết kế. Số đo chỉ do `./v2/bin/v2 nightly` sinh.

## 2. Tài liệu thiết kế và điều khiển

| Tệp | Vai trò |
|---|---|
| [`../docs/v2/ViFastOs-v2-thiet-ke.md`](../docs/v2/ViFastOs-v2-thiet-ke.md) | thiết kế đầy đủ (mục 3 kiến trúc, 4 kernel, 9 kiểm thử, 10 lộ trình K0→K6, 11 quy trình) |
| [`../docs/v1/KNOWN-ISSUES.md`](../docs/v1/KNOWN-ISSUES.md) | 7 lỗi v1 mang sang v2 + ca kiểm tương ứng |
| [`agent/QUEUE.md`](agent/QUEUE.md) | 49 dòng: vòng 1 + K1a' + K1b + K1c (DONE) + **K2** (KT-35..KT-43) |
| [`agent/DECISIONS.md`](agent/DECISIONS.md) | D-01..D-08 (v1) + D2-01..D2-95 |
| [`agent/STATE.md`](agent/STATE.md) | HEAD, BUILD_ID, task, bước — Agent 2 cập nhật sau mỗi bước |
| [`agent/BLOCKED.md`](agent/BLOCKED.md) | task bị chặn + câu hỏi cho Agent 0 |
| `agent/JOURNAL/`, `agent/reports/` | nhật ký ngày, `R<n>-v2.md` + `R<n>-v2.json` |

## 3. Trạng thái duyệt hiện tại

- **KT-04d = APPROVED 2026-11-12 Agent 0**: đã duyệt checklist 5 mục/method + 21 kịch bản ABI + draft chữ ký (D2-35..43). **KT-05 đã mở** (`vifast-gen` + gen-check); sau duyệt chỉ Agent 0 sửa `spec/`. T04 cũ = KT-04d.
- Câu hỏi O1 của vòng review (**Exit** vào ABI bằng gì) **đã chốt** trong QD §1 Q-A: syscall **14 `Exit(code)`**: lưu `exit_code`, TCB `BlockedOnSend` trên `fault_ep` mang `FaultKind::Exit{code}` (không Reply); procsrv `Recv` xong mới `Inactive`; `wait`/`kill` là giao thức procsrv. Không mở lại.
- `./v2/bin/v2 check` và `./v2/bin/v2 gate --fast` **đã có từ KT-03** (`gate --fast` PASS); `gen-check` bật từ KT-05, L1 từ KT-08.

## 4. Riêng của dòng OS

- Lộ trình không ngày: K0 → **K0.5 boot riscv64** → K1a (sim store giả + CNode/MDB) → K1a' (objmem + Miri) → K1b (TCB, scheduler, MCS donation) → K1c (IPC/Reply/Notification/WaitAddr/Exit) → K2 VM → K3 riscv64 đủ → K3.5 procsrv + shell Rust → K6 tương đương v1 → K4'/K5' (aarch64, x86_64, UEFI).
- **Chỉ riscv64 tới K6** (D2-10); 2 arch còn lại chỉ giữ số reserved trong `abi.toml`.
- Trace **luôn bật**, không có cờ tắt (D2-09). Test kernel **không** nằm trong boot sản phẩm (D2-08).
- Cổng cứng `.data + .bss ≤ 256 KiB` [TK], đo ở K0.5 (QD §3.5).
- **L1 đã bật** từ KT-08 trong `gate --fast`: sim 1.000 seed; nightly 100.000 seed.
- **Toolchain ghim Rust 1.100.0** ở `v2/rust-toolchain.toml`, `v2/kernel/rust-toolchain.toml`,
  `rust-version` (`v2/Cargo.toml`), `v2/tools/repro-build.sh`, `v2/tools/repro-build-windows.ps1`.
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

## 5. Lệnh

```bash
./v2/bin/v2 check                  # nhanh: fmt + clippy + luật, không chạy sim
./v2/bin/v2 gate --dev             # T1: kiểm tích hợp nhanh — KHÔNG phải full gate
./v2/bin/v2 gate --fast            # T2: cổng đầy đủ, bắt buộc trên ứng viên tích hợp
./v2/bin/v2 nightly                # L1 100.000 seed, mutation, Miri, soak

bash v2/tools/l1-tier.sh --tier smoke|medium|full   # ba mức L1 (tự chia lô)
bash v2/tools/l1-tier.sh --selftest                 # 27 ca, không chạy sim
```

Lệnh nằm ở `v2/bin/v2`; có thể `export PATH="$PWD/v2/bin:$PATH"` để gõ `v2 …`.
Gốc repo suy **một chỗ** ở `v2/bin/lib/os-root.sh` (`OS_ROOT` = gốc repo, `OS_SRC` = cây mã,
`v2_path <rel>` đổi tiền tố `v2/`; override bằng env `OS_ROOT`) — `KT-466`/`D2-320`.
Checker `python3.12 v2/tools/check-no-v2-prefix.py` (bước 93 của `v2 check`) chặn đường dẫn cứng
`v2/` ở vị trí thực thi; legacy có lý do khai trong `v2/tools/no-v2-prefix-allow.txt`.

`gate --fast` chạy các làn song song cho checker **chỉ đọc**; bước QEMU/persist/git-guard và bước
**sửa cây** giữ **độc quyền** ở làn `sau`. Log từng bước phát lại theo số thứ tự cố định nên log
hai lần chạy vẫn so sánh được.

Commit: `[KT-##] <tóm tắt>`. Push sau mỗi commit xanh: `git push origin main`. Duyệt: dòng `APPROVED <YYYY-MM-DD> Agent 0` trong `agent/QUEUE.md`.
