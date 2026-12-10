<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# K6R-01 — đưa bằng chứng nightly vào repo + máy kiểm fail-closed

> Trạng thái: HOST-ONLY — không chạy QEMU, không biên dịch, không chạy lại nightly. Nhánh
> `task/k6r01-nightly-evidence`, base `d739709c`; đã stage, **chưa commit** (chờ Lead).

**Kết luận ngắn**: log của lượt nightly-certified `nightly-20261210-001254-295bdc8b` (mức D đầy
đủ, `# result=PASS` mười/mười) đã nằm **nguyên byte** trong repo, cạnh `summary.log` và
`manifest.tsv` đã có từ KT-680; sha256 và số byte khớp từng tệp giữa nguồn và bản sao. Kèm máy
kiểm `tools/check-nightly-evidence.py`: từ chối bằng chứng thiếu tệp log, log rỗng, thiếu dòng
`# step=`/`# result=PASS`, run-id lệch tên thư mục, và manifest lệch summary — fail-closed, in
đúng tên tệp/bước bị hỏng.

## 1. Vì sao (nợ evidence P1-1)

`v2 nightly` chạy từng bước và ghi log vào `target-task/nightly/<run-id>/` — thư mục **bị
gitignore** (`.gitignore`: `target-task/`). Cuối lượt, runner chỉ chép `manifest.tsv` vào
`agent/JOURNAL/nightly/<run-id>/` (`bin/lib/nightly.sh`:308) và ghi `summary.log` **thẳng** vào
đó (`bin/lib/nightly.sh`:301); **không** chép `step-*.log`. Vì vậy bản commit chỉ còn **lời
khai** `# result=PASS` + bảng rc — không một tệp log nào để đối chiếu rc, thời lượng hay dấu
vết lỗi; khi `target-task/` bị dọn hoặc máy khác clone thì bằng chứng gốc **mất vĩnh viễn**.
Đây đúng nợ evidence kiểu **P1-1**, và cùng lớp lỗi KT-134 ở cấp dữ liệu: việc kiểm không có
cổng nào gọi thì sẽ không ai chạy — ở đây là “bằng chứng không có máy kiểm nào đọc”.

Lượt được chọn là lượt mức D đầy đủ đã được ghi nhận PASS trong KT-680, `head=295bdc8b`,
`dirty` bằng không, mười bước và **mọi** rc bằng không. Trước task này, mười tệp log của lượt ấy chỉ
nằm trong `target-task/` — tức là **không** kiểm lại được từ repo.

## 2. Đã chép gì, và chứng minh khớp

Mười tệp `step-*.log` được chép bằng `shutil.copyfile` (bản sao từng byte; **không** nén,
không cắt, không sửa, không đổi tên). Ngay trước khi chép, `shasum` (băm sha-256) và `wc -c` được
tính trên **nguồn**; ngay sau khi chép, tính lại trên **đích**; cả mười tệp trùng khớp cả
sha256 lẫn số byte. Toàn bộ số liệu là đầu ra lệnh thật, lưu ở
`agent/reports/K6R-01-evidence.log` (máy sinh, không viết tay):

```text scope=agent/reports/K6R-01-evidence.log
# [A] nguồn (chỉ đọc, gitignored): target-task/nightly/nightly-20261210-001254-295bdc8b/ — TRƯỚC khi chép
d576aea4204c7feb5df7460d5df9d112e72ba0f76e003ad32fb8bfc7489e2612  1129  step-1-l1.log
73f5efc79df71682975c11224c6509aa32b8863517d0c3ef2f2dd0d05c388c0d  128161  step-2-miri.log
860afbed1a1f4daa37d81356e5ca4f2aed94cff4cc2b1cb48e1677afada65b4b  7965  step-3-mutation.log
b4485d29c2fbcc6369b17da14aab4d3312b5fc1bfa6e6eebcb146a25d62ab51b  20342  step-4-soak.log
968232f9341f83ccc6fd0ea6acb41339e2fbc7139530758c21d3c93428cdf614  21491  step-5-soak.log
3e486ca21257a32013f52ae06c9dfb984091d19f166f57e351f741c9cf012884  12785  step-6-soak.log
de341c119d90dddf036ed9fbdf1966be1c17e0d60ac97e97632c434dacf7f773  12853  step-7-soak.log
36f41345efe65087a9eece004c93593f17c1a7e2281d22593b193e30861802f9  1388  step-8-product.log
712bb3deaa04692c1b33c1ed6ddd3f07ca9bbd43c075245a461bb059fdf68070  1456  step-9-product.log
92e7770d03179c17c22db76476de26ee1d6a93f6e429f0bbd850a6714d22f125  4285  step-10-product.log
# [A'] đích trong repo: agent/JOURNAL/nightly/nightly-20261210-001254-295bdc8b/ — SAU khi chép (từng dòng trùng mục [A])
d576aea4204c7feb5df7460d5df9d112e72ba0f76e003ad32fb8bfc7489e2612  1129  step-1-l1.log
73f5efc79df71682975c11224c6509aa32b8863517d0c3ef2f2dd0d05c388c0d  128161  step-2-miri.log
860afbed1a1f4daa37d81356e5ca4f2aed94cff4cc2b1cb48e1677afada65b4b  7965  step-3-mutation.log
b4485d29c2fbcc6369b17da14aab4d3312b5fc1bfa6e6eebcb146a25d62ab51b  20342  step-4-soak.log
968232f9341f83ccc6fd0ea6acb41339e2fbc7139530758c21d3c93428cdf614  21491  step-5-soak.log
3e486ca21257a32013f52ae06c9dfb984091d19f166f57e351f741c9cf012884  12785  step-6-soak.log
de341c119d90dddf036ed9fbdf1966be1c17e0d60ac97e97632c434dacf7f773  12853  step-7-soak.log
36f41345efe65087a9eece004c93593f17c1a7e2281d22593b193e30861802f9  1388  step-8-product.log
712bb3deaa04692c1b33c1ed6ddd3f07ca9bbd43c075245a461bb059fdf68070  1456  step-9-product.log
92e7770d03179c17c22db76476de26ee1d6a93f6e429f0bbd850a6714d22f125  4285  step-10-product.log
# [A''] manifest.tsv: đã commit từ KT-680; nguồn và đích trùng nhau (không chép lại, không sửa)
df9d0537b9a67d796e66afcad4a958e61e71a9f14e2f343c4766a7f278948079  1659  manifest.tsv  nguồn
df9d0537b9a67d796e66afcad4a958e61e71a9f14e2f343c4766a7f278948079  1659  manifest.tsv  đích
# [A'''] summary.log: chỉ có trong repo (runner ghi thẳng vào đây); nguồn KHÔNG có tệp này
10b7871345f7580ab83de450c748625358f63d1daab9ccb41e55dffd0398c921  1487  summary.log  đích
# [B] tổng đã chép (mười tệp log bước)
  211855 total
```

Hai tệp **không** phải chép lại, và đây là lý do (không phải bỏ sót):

- `manifest.tsv` đã được KT-680 commit cùng lượt; bản trong repo **trùng từng byte** với nguồn
  (cùng sha256, cùng số byte — hai dòng `manifest.tsv` ở khối trên), nên task này **không** ghi
  đè: `git status` sau khi stage chỉ có thêm mới, không có `manifest.tsv` bị sửa.
- `summary.log` do chính runner ghi thẳng vào repo (`bin/lib/nightly.sh`:301) nên **nguồn
  không có tệp này**; bản trong repo là bản gốc duy nhất, giữ nguyên, không sửa một byte.
- `meta` (nếu runner có sinh) **không tồn tại** trong nguồn: ở mức tệp, thư mục lượt chỉ có
  `manifest.tsv` và mười `step-*.log`; các thư mục con (`soak-*`, `product-*`, `l1/`) là log
  QEMU thô của từng lần boot — **không** thuộc phạm vi bằng chứng của task này (chúng rất lớn và
  là đầu vào của các bước, đã có log bước tóm tắt).

Đối chiếu lời khai với tệp vừa chép — mười dòng `# step=` và dòng kết luận, trích **nguyên
văn** từ `summary.log` đã commit:

```text scope=nightly/nightly-20261210-001254-295bdc8b/summary.log
# step=l1 rc=0 wall_ms=1338000 label=L1-full (hợp đồng K6: 100.000 seed × smp 1,2,4,8 = 400.000) log=step-1-l1.log
# step=miri rc=0 wall_ms=1792000 label=Miri (tập chọn KT-17/KT-23..KT-43, D2-47(a)) log=step-2-miri.log
# step=mutation rc=0 wall_ms=3429000 label=Đột biến (`v2 mutants --all --jobs 1`: 41 mục = selfbreak + 40 đột biến / 60 khai báo đã thay thế, §9.9) log=step-3-mutation.log
# step=soak rc=0 wall_ms=160000 label=Soak riscv64 ảnh sản phẩm (N=1000 × 3 luồng) log=step-4-soak.log
# step=soak rc=0 wall_ms=491000 label=Soak aarch64 ảnh sản phẩm (N=1000 × 3 luồng) log=step-5-soak.log
# step=soak rc=0 wall_ms=772000 label=Soak x86_64 ảnh sản phẩm (N=600 × 3 luồng) log=step-6-soak.log
# step=soak rc=0 wall_ms=712000 label=Soak x86_64 -cpu max ảnh sản phẩm (N=600 × 3 luồng) log=step-7-soak.log
# step=product rc=0 wall_ms=14000 label=Ảnh sản phẩm aarch64 (boot thật + ca âm) log=step-8-product.log
# step=product rc=0 wall_ms=9000 label=Ảnh sản phẩm x86_64 (boot thật + ca âm) log=step-9-product.log
# step=product rc=0 wall_ms=18000 label=pmemsave-ring (ring đã pmemsave, ca âm) log=step-10-product.log
# result=PASS
```

## 3. Cách chạy

```bash
python3.12 tools/check-nightly-evidence.py --root .            # quét mọi lượt dưới agent/JOURNAL/nightly/
python3.12 tools/check-nightly-evidence.py --selftest          # tự kiểm trên thư mục tạm
python3.12 tools/check-nightly-evidence.py --root . --verbose  # in cả dòng PASS của từng lượt
```

Dòng tổng kết bắt buộc (đúng khuôn để máy khác đọc):
`# nightly-evidence: runs=<n> pass=<n> fail=<n>`, cộng một dòng phụ `red=<n> legacy=<n>
strict=<n> skipped=<n>`. Mã thoát: **xanh** khi mọi lượt vẹn bằng chứng; **đỏ** ngay khi có một
lượt hỏng (fail-closed); cờ sai là lỗi tham số riêng. Lượt có `# result=FAIL` **đã ghi nhận**
không làm đỏ cổng — nó là bằng chứng đỏ trung thực, được đếm riêng ở `red=` — nhưng nó vẫn
phải qua mọi kiểm hình dạng (đúng một bước đỏ, ở cuối, khớp manifest).

Những gì máy kiểm từ chối (mỗi điều là một mã lỗi có tên, in kèm lượt và bước):

- thiếu `summary.log`, hoặc `summary.log` rỗng, hoặc sai khuôn dòng `# nightly run=… head=…
  dirty=…` / `# started=… ended=…`;
- mục dưới `agent/JOURNAL/nightly/` không phải thư mục, hoặc thư mục **không** mang tên lượt
  (`nightly-…`) — `E_NOT_DIR` / `E_NAME`: fail-closed, **không** bỏ qua im lặng; chỉ vài tên hạ
  tầng có tên (`__pycache__`, thư mục bắt đầu bằng dấu chấm) mới được bỏ qua, và **in tên** ra;
- run-id trong summary **khác** tên thư mục (chống chép nhầm lượt) — `E_RUNID`;
- thiếu dòng `# result=PASS|FAIL`, hoặc có hơn một dòng kết luận;
- `# result=PASS` mà có bước `rc` khác không — `E_RC_NONZERO` nêu đúng số bước và tên phase;
- `# result=FAIL` mà không có bước đỏ, hoặc bước đỏ không phải bước cuối — `E_FAIL_SHAPE`;
- bước khai `log=<tên>` nhưng **không có tệp** trong thư mục lượt — `E_LOG_MISSING` nêu tên tệp;
- tệp log **rỗng không byte** (`E_LOG_EMPTY`) hoặc chỉ toàn khoảng trắng (`E_LOG_BLANK`);
- tên log không phải tên tệp trần (`E_LOG_PATH`) hoặc hai bước cùng trỏ một tệp (`E_LOG_DUP`);
- `manifest.tsv` lệch summary (run-id, head, result, số bước, chỉ số bước, phase, rc, wall_ms,
  tên log) — `E_MANIFEST_*`;
- lượt **sau** mốc `LEGACY_STEPLOG_CUTOFF` (`tools/check-nightly-evidence.py`:80) mà thiếu
  manifest hoặc thiếu bất kỳ log bước nào — `E_NO_MANIFEST` / `E_LOG_MISSING`;
- lượt **trước** mốc (bằng chứng kiểu cũ) mà chỉ có **một phần** log — `E_PARTIAL_LOGS`:
  bằng chứng nửa vời tệ hơn không có, vì nó làm người đọc tưởng đã đủ.

Mốc kiểu cũ là **hằng số trong tệp**, không phải danh sách miễn trừ mở: lượt mới luôn có
`started` sau mốc nên luôn bị kiểm nghiêm. Hai mươi lượt cũ (chỉ có summary, phần lớn có
manifest) vẫn được kiểm đầy đủ phần summary và được in nhãn `legacy` — trạng thái thật của
chúng, không bị che.

## 4. Tự kiểm (fail-closed)

`--selftest` dựng fixture trong thư mục tạm — **không** đọc cây thật, không mạng, không QEMU,
không cargo. Mỗi ca khẳng định **đúng mã lỗi** (không phải “đỏ vô tội vạ”); số ca bị chốt bởi
`SELFTEST_CASES_EXPECTED` (`tools/check-nightly-evidence.py`:83), thêm/bớt ca mà không sửa hằng
thì tự kiểm ĐỎ. Danh sách ca:

| Ca | Nội dung | Kỳ vọng |
|---|---|---|
| (a) | đủ mười log + manifest khớp | PASS |
| (b) | thiếu một log bước | ĐỎ `E_LOG_MISSING`, nêu tên tệp |
| (c) | log bước rỗng không byte | ĐỎ `E_LOG_EMPTY` |
| (d) | thiếu dòng `# result=PASS` | ĐỎ `E_NO_RESULT` |
| (e) | một bước có `rc` khác không (summary và manifest cùng khai) | ĐỎ `E_RC_NONZERO`, nêu bước |
| (f) | run-id trong summary khác tên thư mục | ĐỎ `E_RUNID` |
| (g) | thiếu `summary.log` | ĐỎ `E_NO_SUMMARY` |
| (h) | thư mục lạ, không manifest | ĐỎ `E_NAME` (fail-closed, **không** bỏ qua im lặng) |
| (i) | ca dương mười bước kiểu soak (tên/thứ tự phase khác) | PASS |
| (j) | lượt kiểu cũ chỉ có summary (không manifest, không log) | PASS, nhãn `legacy` |
| (k) | lượt kiểu cũ mà chỉ có một phần log | ĐỎ `E_PARTIAL_LOGS` |
| (l) | manifest lệch rc so với summary | ĐỎ `E_MANIFEST_ROW` |
| (m) | lượt đỏ đã ghi: `result=FAIL`, đúng một bước đỏ ở cuối, đủ log | PASS + đếm `red` |
| (n) | `result=FAIL` mà mọi rc bằng không | ĐỎ `E_FAIL_SHAPE` |
| (o) | thư mục rác có tên (`__pycache__`) | bỏ qua, **in tên**, không tính là lượt |
| (p) | lượt sau mốc, đủ log nhưng thiếu manifest | ĐỎ `E_NO_MANIFEST` |
| (q) | hai bước cùng trỏ một tệp log | ĐỎ `E_LOG_DUP` |
| (r) | log chỉ toàn khoảng trắng | ĐỎ `E_LOG_BLANK` |

Kết quả tự kiểm và kết quả quét cây thật (đầu ra lệnh thật, cùng tệp log ở §2):

```text scope=agent/reports/K6R-01-evidence.log
# [C] máy kiểm trên cây thật, tái dựng trạng thái TRƯỚC khi chép log bước (bản sao /tmp, xoá mười tệp step-*.log) — exit khác không
# nightly-evidence: quét /private/tmp/k6r01-before/agent/JOURNAL/nightly
# nightly-evidence: FAIL nightly-20261210-001254-295bdc8b E_LOG_MISSING thiếu log của bước 1 (`l1`): `step-1-l1.log` (+9 tệp khác)
# nightly-evidence: runs=21 pass=20 fail=1
# nightly-evidence: red=10 legacy=20 strict=1 skipped=0
# [D] máy kiểm trên cây thật SAU khi chép — exit không
# nightly-evidence: quét /private/tmp/vifast-wt/3/agent/JOURNAL/nightly
# nightly-evidence: runs=21 pass=21 fail=0
# nightly-evidence: red=10 legacy=20 strict=2 skipped=0
# [E] ca âm trên bản sao dữ liệu THẬT (không sửa cây): xoá một log bước của lượt đã chép
# nightly-evidence: quét /private/tmp/k6r01-neg/agent/JOURNAL/nightly
# nightly-evidence: FAIL nightly-20261210-001254-295bdc8b E_LOG_MISSING thiếu log của bước 7 (`soak`): `step-7-soak.log`
# nightly-evidence: runs=21 pass=20 fail=1
# [F] tự kiểm của máy kiểm (thư mục tạm, không đọc cây thật)
check-nightly-evidence: selftest 18/18 ok
```

Dòng `[C]` là **đỏ-trước** (D2-05): tái dựng đúng trạng thái trước khi chép — máy kiểm báo
thiếu log của bước một và chín tệp còn lại, exit khác không. Dòng `[E]` là ca âm trên **bản
sao dữ liệu thật** (xoá một tệp log của lượt đã chép trong `/tmp`, cây thật không bị sửa):
máy kiểm gọi đúng tên `step-7-soak.log`. Dòng `[D]` là trạng thái sau khi chép: mọi lượt vẹn
bằng chứng, không lượt nào hỏng.

## 5. Wiring đề xuất (ba dòng, Lead nối)

Task K6R-01 **không** được sửa `bin/lib/steps_check.sh` (task khác đang giữ tệp lúc chạy song
song), nên ba dòng dưới đây để Lead dán:

- dòng một → `bin/lib/check.sh`, ngay sau bước `step_no_v2_prefix` (bước cuối của dải `check`
  hiện có; cùng làn `E` chỉ đọc, không QEMU);
- dòng hai → `bin/lib/steps_check.sh` (hàm bước gọi **cả** `--selftest` lẫn quét cây thật, nên
  `tools/check-selftest-wiring.py` thấy một lời gọi thật kèm cờ tự kiểm trên cùng dòng);
- dòng ba → `bin/lib/consts.sh`, tăng `CHECK_STEPS_EXPECTED` thêm một (nhớ sửa cả chú thích
  cuối dòng cho khớp).

```text scope=agent/reports/K6R-01-evidence.log
lane_step E 95 "bằng chứng nightly trong repo (K6R-01, fail-closed)" step_nightly_evidence
step_nightly_evidence() { step_py "$V2_ROOT/tools/check-nightly-evidence.py" --selftest || return 1; step_py "$V2_ROOT/tools/check-nightly-evidence.py" --root "$REPO_ROOT"; }
CHECK_STEPS_EXPECTED=53
```

Hai việc đi kèm khi nối, để không để lại nợ:

- **xoá** mục ngoại lệ tạm của `tools/check-nightly-evidence.py` trong `NGOAI_LE` của
  `tools/check-selftest-wiring.py` (mục có ghi “K6R-01” + “XOÁ mục này khi nối”) — để lại sẽ
  sinh `W_EXEMPT_UNUSED`, đúng như công cụ tự báo;
- chạy lại `python3.12 tools/check-nightly-evidence.py --root .` sau khi stage, vì cổng sẽ gọi
  nó trên mọi cây có `agent/JOURNAL/nightly/`.

## 6. Giới hạn — và điều task này **không** làm

- Chỉ chứng minh **bằng chứng được giữ và khớp với lời khai**: đủ tệp, đúng tên, cùng run-id,
  rc/result/head khớp giữa `summary.log` và `manifest.tsv`.
- **Không** xác thực lại phép đo: không chạy lại L1/Miri/đột biến/soak/ảnh sản phẩm, không
  đối chiếu nội dung log với phép đo đã sinh ra nó, **không** thay T2 và **không** cấp lại
  chứng nhận nghiệm thu.
- Không chống được người **sửa tệp bằng tay** rồi commit: thứ chặn việc đó là lịch sử git +
  review, không phải tệp này. Máy kiểm chỉ bảo đảm không có đường “thiếu mà vẫn xanh”.
- Ngoại lệ kiểu cũ dựa trên `# started=` trong summary. Một người sửa summary để lùi ngày có
  thể lách mốc; đó là hành vi sửa bằng chứng, thấy được trong diff — nên không thêm cơ chế
  “ký” nào ở đây (sẽ là bảo vệ giả).
- Các lượt cũ trước mốc **chưa** có log bước trong repo (nợ lịch sử). Muốn trả hết thì phải
  chép log của chúng từ `target-task/` — ngoài phạm vi K6R-01, và có thể đã mất nếu thư mục
  nguồn bị dọn; máy kiểm sẽ **tự đỏ** ngay khi một lượt cũ có log mà thiếu một phần.
- Không chạm `spec/`, `kernel/`, `test/boot/`, `agent/QUEUE.md`, `agent/DECISIONS.md`,
  `bin/lib/steps_check.sh`; không chạy QEMU; không build; không commit (chỉ stage).

## 7. Tệp đã thêm/sửa trong nhánh này

| Tệp | Việc |
|---|---|
| `agent/JOURNAL/nightly/nightly-20261210-001254-295bdc8b/step-1-l1.log` … `step-10-product.log` | **thêm**: mười log bước, nguyên byte từ nguồn |
| `tools/check-nightly-evidence.py` | **thêm**: máy kiểm fail-closed + tự kiểm |
| `agent/reports/K6R-01-evidence.log` | **thêm**: log máy (sha256/số byte, kết quả kiểm) làm nguồn số cho báo cáo này |
| `agent/reports/K6R-01-nightly-evidence.md` | **thêm**: báo cáo này |
| `tools/check-selftest-wiring.py` | **sửa**: một mục `NGOAI_LE` **tạm thời** cho máy kiểm mới (xoá khi nối bước) |

Trạng thái stage lúc bàn giao — **chưa commit**; ngoài `tools/check-selftest-wiring.py` không
tệp nào bị sửa, `manifest.tsv` và `summary.log` của lượt **không** nằm trong danh sách (nên
không bị ghi đè):

```text scope=agent/reports/K6R-01-evidence.log
# [H] trạng thái stage trong worktree — git status --short (chưa commit; ngoài tools/check-selftest-wiring.py không tệp nào bị sửa, chỉ thêm mới)
A  agent/JOURNAL/nightly/nightly-20261210-001254-295bdc8b/step-1-l1.log
A  agent/JOURNAL/nightly/nightly-20261210-001254-295bdc8b/step-10-product.log
A  agent/JOURNAL/nightly/nightly-20261210-001254-295bdc8b/step-2-miri.log
A  agent/JOURNAL/nightly/nightly-20261210-001254-295bdc8b/step-3-mutation.log
A  agent/JOURNAL/nightly/nightly-20261210-001254-295bdc8b/step-4-soak.log
A  agent/JOURNAL/nightly/nightly-20261210-001254-295bdc8b/step-5-soak.log
A  agent/JOURNAL/nightly/nightly-20261210-001254-295bdc8b/step-6-soak.log
A  agent/JOURNAL/nightly/nightly-20261210-001254-295bdc8b/step-7-soak.log
A  agent/JOURNAL/nightly/nightly-20261210-001254-295bdc8b/step-8-product.log
A  agent/JOURNAL/nightly/nightly-20261210-001254-295bdc8b/step-9-product.log
A  agent/reports/K6R-01-evidence.log
A  agent/reports/K6R-01-nightly-evidence.md
A  tools/check-nightly-evidence.py
M  tools/check-selftest-wiring.py
```

