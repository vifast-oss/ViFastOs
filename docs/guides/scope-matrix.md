# Ma trận kiểm theo phạm vi — nguồn máy đọc (KT-690, D2-342)

**Ngày**: 2026-12-11 · **Task**: KT-690 · **Quyết định gốc**: `D2-342` trong
[`agent/DECISIONS.md`](../../agent/DECISIONS.md) · **Cổng**: bước 97 của `./bin/vifast check`.

## 1. Vì sao có tài liệu này

`D2-342` ban hành ma trận "phạm vi thay đổi → bộ lệnh tối thiểu" để thay phản xạ chạy lại
nightly sau mỗi sửa nhỏ. Ma trận đó là **văn xuôi**: không ai kiểm được nó có bị bỏ hàng, bỏ
lệnh, hay gọi một binary không tồn tại. KT-690 biến nó thành **máy đọc được**:

- `bin/lib/scope-matrix.sh` giữ bảng và API (`--list`, `--scope`, `--selftest`);
- tài liệu này chỉ **in lại** bảng và giải thích cách dùng;
- bước 97 của `./bin/vifast check` gọi `--selftest` + `--list`, nên bảng không thể lệch âm thầm.

## 2. Script là nguồn, tài liệu không phải nguồn

**Mọi sửa bảng phải vào `bin/lib/scope-matrix.sh`.** Không sửa bảng trong tài liệu này rồi coi
là đã đổi ma trận: bảng dưới đây là bản in từ script, và cổng kiểm script chứ không kiểm bản in.
Sửa một hàng trong script ⇒ chạy lại `--list` và dán lại khối ở §4 trong cùng thay đổi.

Script **không** thay `D2-342` và **không** nới bất kỳ ngưỡng nào. Nó chỉ trả lời câu hỏi "bộ
tối thiểu đủ cho phạm vi này là gì"; `T2` trên ứng viên tích hợp vẫn bắt buộc theo
[`AGENTS.md`](../../AGENTS.md) §6.1, và tái dùng bằng chứng vẫn theo §6.3.

## 3. API

```bash
bash bin/lib/scope-matrix.sh --list              # bảng TSV: scope, tối thiểu bắt buộc, ghi chú
bash bin/lib/scope-matrix.sh --scope <tên>       # các lệnh tối thiểu, mỗi dòng một lệnh
bash bin/lib/scope-matrix.sh --selftest          # 11 ca, không chạy lệnh nặng
bash bin/lib/scope-matrix.sh --help
```

- `--list` in **một** dòng tiêu đề rồi đúng chín hàng của `D2-342`, thứ tự cố định, ba cột
  phân tách bằng TAB. Đây là dạng để máy đọc; đừng đổi thứ tự/định dạng khi chưa sửa cả
  `--selftest`.
- `--scope` chỉ in cột lệnh, mỗi dòng một lệnh, **không** kèm ghi chú. Dùng trong vòng lặp của
  agent: `while read -r cmd; do ...; done < <(bash bin/lib/scope-matrix.sh --scope core)`.
- `--selftest` kiểm hình dạng bảng, lệnh không rỗng, binary tham chiếu tồn tại, API `--list`/
  `--scope`, và các mã thoát. Nó **không** chạy cargo/QEMU/test nào.

Mã thoát: `0` = xanh; `1` = selftest FAIL; `2` = dùng sai (tham số lạ, `--scope` lạ/thiếu tên).

## 4. Bảng (in từ `--list`)

Cột phân tách bằng TAB. Khối này là **bản in**, không phải nguồn:

```text scope=scope-matrix
scope	tối thiểu bắt buộc	ghi chú
docs	./bin/vifast-agentctl lint --strict-state; python3.12 tools/verify-numbers.py; ./bin/vifast check	T0 sổ sách + bước tài liệu của check; giữ bằng chứng cũ (AGENTS §6.3) và ghi lý do
host-tooling	bash <công-cụ> --selftest; ./bin/vifast check; ./bin/vifast gate --dev; ./bin/vifast gate --fast --no-cache	T1 chỉ khi chạm wiring cổng; T2 trước bàn giao; ca âm bắt buộc cho checker mới
runner-message	bash -n test/boot/<runner>.sh; bash test/boot/<runner>.sh; ./bin/vifast check; ./bin/vifast gate --fast --no-cache	Chỉ sửa thông điệp/chú thích, không đổi EXPECT_*/TAP; runner hẹp 1 boot; T2 trước bàn giao
runner-expect	bash test/boot/<runner>.sh; ./bin/vifast gate --fast --no-cache	Đổi kỳ vọng/runner mới: runner hẹp + ca âm fail-closed; T2 no-cache (gpu.sh: 5 lần boot ⇒ chạy `bash test/boot/gpu.sh` rồi T2)
kbin	cargo build -p vifast-kbin-<biến-thể> --target <arch>; ./bin/vifast check; ./bin/vifast gate --dev; ./bin/vifast gate --fast --no-cache	Chỉ cfg/clippy/chú thích, không đổi luồng; ma trận clippy phải phủ biến thể vừa chạm; T2 khi hợp nhất
core	cargo test -p vifast-core; ./bin/vifast check; ./bin/vifast gate --fast --no-cache	Không đổi ABI/layout; thêm bash tools/l1-tier.sh --tier smoke nếu chạm lập lịch/vòng đời
plat-mmu-pci-sched	cargo test -p <crate-plat> --target <arch>; ./bin/vifast check; ./bin/vifast gate --fast --no-cache	Test hẹp đúng arch; T2 no-cache buộc ngay (AGENTS §6.1); Mức D-Core nếu là mốc batch
boot-linker-toolchain	bash tools/repro-build.sh; bash test/boot/build-rev.sh --selftest; ./bin/vifast gate --fast --no-cache; ./bin/vifast nightly --all	Đổi inputs= ⇒ mọi sha ảnh đổi; không tuyên bố "0 byte"; T2 no-cache + Mức D đầy đủ
spec	./bin/vifast check	Cấm thay đổi ngoài cửa sổ được Agent 0 duyệt (§4.1); D2-342 ghi "—", check là lệnh canh tối thiểu
```

Ghi chú đọc bảng:

- Dấu `<...>` là **chỗ điền theo ngữ cảnh** (tên runner, biến thể kbin, crate plat/arch), không
  phải lệnh chạy nguyên văn. `--selftest` chỉ kiểm token đầu (binary) phân giải được.
- Cột "tối thiểu bắt buộc" gộp **T0 trong lúc sửa** và **cổng chốt** của `D2-342`; điều kiện
  "T1 nếu…", "T2 khi hợp nhất" nằm ở ghi chú. Có mặt trong danh sách **không** có nghĩa là được
  bỏ `T2` khi `AGENTS.md` §6.1 buộc chạy ngay.
- Hàng `spec` giữ đúng luật cấm của `D2-342`/`AGENTS.md` §4.1: không có ngoại lệ thay đổi
  `spec/` ngoài cửa sổ Agent 0 duyệt. Lệnh `./bin/vifast check` chỉ là lưới canh tối thiểu,
  không phải giấy phép sửa `spec/`.

## 5. Cổng

Bước 97 của `./bin/vifast check` chạy:

```bash
bash bin/lib/scope-matrix.sh --selftest
bash bin/lib/scope-matrix.sh --list >/dev/null
```

Bước này là làn `E` (chỉ đọc, không ghi `target/`, không QEMU). Không có miễn trừ `E_ORPHAN`
cho script: `--selftest` phải được cổng gọi thật, và `tools/check-selftest-wiring.py` kiểm đúng
điều đó.

## 6. Bất biến khi sửa

1. Đúng **chín** hàng của `D2-342`, đúng thứ tự, đúng tên; không tự thêm/bớt hàng.
2. Mọi hàng đủ ba trường; mọi lệnh không rỗng; token đầu phân giải được.
3. `--scope` lạ hoặc thiếu tên ⇒ mã thoát `2`, thông điệp nêu tên phạm vi.
4. `--selftest` không chạy lệnh nặng; số ca chốt bằng `SELFTEST_CASES_EXPECTED`.
5. Sửa bảng ⇒ cập nhật khối §4 và chạy lại `./bin/vifast check` (bước 97).
