# KT-860 — Web renderer semantic generic (2026-12-19)

## Vì sao
`tools/vifast-uigw/web/app.js` (~961 dòng) trước đây dò cửa sổ theo nhãn (`findWindowByLabel('Files')`,
`renderGuestWindow('Processes')`, ...) và HTML có sẵn các panel `#file-list`, `#proc-list`, `#guest-list`,
`#system-list`, `#apps-list`. App/cửa sổ mới chỉ hiện nếu sửa JS + HTML; đó là giàn giáo demo, không phải
renderer của cây ngữ nghĩa.

## Đã làm (merge `582c6ba8` → `c30da6e6`)
- `web/app.js`: một dispatcher theo `Role` (`Root`, `Window`, `Terminal`, `List`, `ListItem`, `Button`,
  `TextField`, `Label`, `Group`) + fallback `Unknown`; mọi `Window` vào `#windows`; action lạ vẫn dispatch
  `Invoke` đúng `node.id` + `expected_version`; `TextField` gửi `SetValue`; toolbar chuyên dụng vẫn giữ
  nhưng dò node theo Role/capability (không theo tên panel).
- `web/index.html`: bỏ các panel hard-code; thêm `#windows`; giữ `term-*`, `file-*`, `guest-*`, `app-*`,
  `#tree`, `#audit`, `#log`, form và xác nhận.
- `tests/web_app_harness.js`: selector theo section Window generic; thêm case **L** — cửa sổ/app tổng hợp
  mới (Label/TextField/Button/Group/List/ListItem/Terminal phụ/Unknown) tự hiện và dispatch đúng.
- `tests/web_app.rs`/`tests/hub.rs`: khoá tĩnh renderer generic, cấm `findWindowByLabel`/
  `renderGuestWindow`/panel ID cũ; kiểm tra ID HTML duy nhất.

## Bằng chứng
- `cargo test -p vifast-uigw --test web_app --test hub` → 2 + 26 passed.
- `./bin/vifast check` trên bản merge → PASS (TỔNG check 182011 ms).
- (T2 xem `agent/STATE.md`/journal KT-862; Web không thêm bước T2.)

## Giới hạn còn lại
- Toolbar chuyên dụng vẫn dùng heuristic capability (chưa có định danh ngữ nghĩa kiểu "guest file manager"
  ở protocol); nhiều Terminal cùng lúc chỉ Terminal đầu tiên có panel run; action cần tham số cấu trúc
  (`create`, `mkdir`, `save`, `run`, `rename`) vẫn do toolbar/form đảm nhiệm.
- Đây mới là Web semantic generic; **native renderer trong guest** vẫn là bản cũ; đường sản phẩm còn host
  relay/console-parse (`KT-859`/`KT-861`/`KT-881`); `Processes` vẫn cần dữ liệu thật từ `procsrv`.
- `findPreviewLabel` vẫn suy ra preview từ Label/ListItem (chưa có field semantic riêng); nên bổ sung
  role/thuộc tính chuẩn ở app bridge.
