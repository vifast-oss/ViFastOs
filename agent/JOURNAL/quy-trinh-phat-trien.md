# Quy trình phát triển — đo chỗ nghẽn và cách sửa (`KT-740`, `KT-741`)

**Bối cảnh**: người điều phối phản ánh "hơi tí không làm gì thay đổi nhiều mà cũng chạy lại đợi mấy
tiếng liền". Ghi này trả lời bằng **số đo từ log máy**, không bằng cảm giác, rồi nêu đúng ba thứ
đã sửa trong ngày và bốn thứ còn phải xin phép/đo tiếp.

## 1. Số đo chỗ nghẽn (T2 #47, `/tmp/t2-run47.log`, HEAD `8b7b396d`)

- `# gate-steps registered=103 ran=103 skipped=0 failed=1`
- `# gate-critical-path 1712244 ms` · `# step-time-total 1715347 ms` (≈ **28,6 phút**)
- Thời gian **bước** chia theo làn (cộng từ chính các dòng `# step-time` của lượt đó):

  | làn | thời gian bước | số bước |
  |---|---|---|
  | `sau6` | **1.192,3 s** | 18 |
  | `sau2` | 171,2 s | 2 |
  | `main` | 143,1 s | 7 |
  | `C` | 92,1 s | 2 |
  | `sau5` | 74,0 s | 1 |
  | `sau` | 70,6 s | 4 |
  | `D` | 58,0 s | 4 |
  | `sau3` | 43,5 s | 3 |
  | `B` | 43,4 s | 4 |

  ⇒ **một làn gánh 63 % tổng thời gian**, tám làn còn lại ngồi không. Đây là lý do "đợi mấy tiếng"
  dù máy 12 nhân: cổng không thiếu CPU, nó thiếu **cân làn**.

- Bước đỏ duy nhất của cả lượt: `not ok 33 - smp4: # tlb timeouts=1 ≠ 0` (54/55 ca còn lại xanh,
  kể cả `smp8` nặng nhất) ⇒ đỏ **do tải host**, không phải hồi quy kernel. Cùng chữ ký này đã xuất
  hiện ở T2 #42/#44/#46/#47 ⇒ ~50 % lượt T2 phải chạy lại 29 phút vì một dòng.

## 2. Ba thứ đã sửa (không nới luật nào)

1. **Cân làn + cách ly bước nhạy tải** (`KT-740`, `bin/lib/gate.sh`):
   `product-smp` (94) → làn `sau` (**độc quyền**, chạy một mình như nhóm persist);
   `x86_64` (59) + `power` (105) → `sau2`; `uefi-aarch64/x86_64` (106/107), `virtio-gpu` (63),
   `vishell` (90) → `sau5`. Trần **3 QEMU đồng thời** (AGENTS §9) **không đổi**, số bước **103**
   không đổi, id không đổi, không ngưỡng nào bị nới.
2. **`./bin/vifast scope`** (`KT-741`): biến câu "thiếu/không chắc ⇒ chạy lại" của §6.3 thành phép
   đo. Nó in `# scope: closure-diff files=N` trên **đúng** bao đóng mà `nightly --core` đo; `N=0`
   là căn cứ máy đọc được để **tái dùng** bằng chứng nightly cũ. Kèm phân lớp `kernel` /
   `gate-harness` / `ui-gateway` / `user-image` / `docs` → in bộ lệnh tối thiểu, trong đó
   `ui-gateway` in `T2=batched` theo `D2-371` (lặp T0/T1, gom T2 theo đợt).
3. **Demand Ticket cho phần chưa làm** (`agent/DEMAND.md`): `DM-08` (định danh bằng chứng 2 hash),
   `DM-09` (gốc kernel của `tlb timeouts=1`), `DM-10` (chế độ lặp `--only` không được tính là cổng).

## 3. Bốn thứ còn lại (cần đo hoặc cần duyệt)

- **DM-08 — định danh bằng chứng tách 2 hash**: hiện `# build: … inputs=<hex>` gộp mọi thứ, nên
  commit chỉ sửa `docs/` hay `tools/vifast-uigw` vẫn làm `inputs=` đổi ⇒ `nightly` (~2 h) bị coi là
  hết hiệu lực. Đề xuất `# build: … kernel=<hex> image=<hex>` để máy quyết định. **Chạm câu chữ
  `AGENTS.md` §6.3 + checker `verify-numbers.py`** ⇒ cần Agent 0 duyệt trước khi đổi.
- **DM-10 — `gate --fast --only <ids>`**: chỉ để lặp khi sửa một bước; in `PARTIAL`, **không** in
  `PASS`, không được ghi làm bằng chứng (giữ `D2-07`: không retry để lấy xanh).
- **DM-09 — gốc kernel của `tlb timeouts=1`**: cách ly làn chỉ **che** triệu chứng. Gốc là vòng chờ
  ack shootdown có hạn trong kernel; cần test đỏ-trước ở `sim/` (trì hoãn ack) rồi mới sửa kernel.
- **Nhịp "đợt tích hợp"**: quy ước vận hành (chưa phải luật): gom thay đổi tầng trên, chạy T2 **một
  lần** mỗi đợt; chạy `nightly --core` **một lần** khi `closure-diff ≠ 0`, và một lần cuối trước
  bàn giao. Mọi lượt đo vẫn ghi nguyên văn số từ output máy vào `agent/STATE.md`.


## 5. Sửa lại lần hai: chia làn phải theo **tài nguyên**, không theo **số giây** (`KT-742`)

Lượt T2 #48 (sau `KT-740`) chạy **1.082 s** thay vì 1.715 s — chứng minh chẩn đoán làn đúng — nhưng
đỏ một bước **mới**: `not ok 23 - budget: .corespace=189744 < 703944 B` ở `product-general`.
Gốc: tôi đã dời `virtio-gpu` (63) sang `sau5`; bước này dựng **cùng triple riscv64** vào
`kernel/target` **dùng chung** nên ghi đè `target/riscv64gc-unknown-none-elf/release/vifast-kbin-riscv64`
bằng bộ feature khác **đúng lúc** `product-general` (91) đang đọc ELF đó.

Luật rút ra (đã ghi vào `bin/lib/gate.sh`, `KT-742`): **cùng triple + target dùng chung ⇒ cùng một
làn**; bước có `*_TARGET` riêng (`kt424`, `kt703`, `kt723`, `kt726`, `kt731`, `q3b-nc`) hoặc triple
khác (aarch64/x86_64) thì được ở làn khác. Kế hoạch cuối:

| làn | bước | Σ thời gian bước (đo #47/#48) |
|---|---|---|
| `sau6` | 44, 45, 60, 63, 88, 91, 92, 101 (riscv64 dùng chung) | 489,4 s |
| `sau5` | 56, 79, 87, 90, 102, 103, 104, 106, 107 (riêng/triple khác) | 457,7 s |
| `sau2` | 59, 105, 108 | 250,8 s |
| `sau` | 49, 50, 100, 94 (độc quyền) | 310,3 s |

Bài học quy trình: **đo tổng theo làn chưa đủ** — phải biết bước nào **dùng chung tài nguyên ghi
được** (`kernel/target`, cổng TCP, `expected.txt`, git index) rồi mới được phép tách làn. Một bước
chạy nhanh mà ghi đè tài nguyên chung sẽ làm bước khác đỏ **không liên quan** — đắt hơn nhiều so
với 8 phút tiết kiệm được.

## 6. Điều **không** làm

- Không nới ngưỡng/`MAX_*`/ngân sách để T2 xanh; không thêm `#[ignore]`; không chạy lại để lấy xanh.
- Không đổi thứ tự/ý nghĩa bước để "cho nhẹ": `product-smp` được **cách ly**, không bị **bỏ**.
- Không sửa `AGENTS.md` §6.3 hay định danh ảnh khi chưa có duyệt (`KT-740`/`KT-741` không chạm hai thứ đó).

## 7. Hai bài học vận hành cổng (đã trả giá bằng một lượt T2 mỗi cái)

### 7a. `nightly` tự ghi vào cây ⇒ `T2` từ chối vì "cây bẩn"

`nightly --core` kết thúc bằng việc ghi `agent/reports/STATUS.md` + `agent/JOURNAL/nightly/<run>/`, nên
chạy `gate --fast` **ngay sau** luôn bị `T2 pre-flight: TỪ CHỐI — cây làm việc **bẩn**`. Trình tự đúng:

1. `nightly --core` xong → copy log vào `agent/JOURNAL/nightly/<run>/` (checker `check-nightly-evidence.py`
   phải xanh) → **commit** bằng chứng;
2. rồi mới `gate --fast`. Quên bước 1 là mất trắng một lượt T2 (~18 phút) mà không đo được gì.

Đã xảy ra đúng một lần (sau nightly #9); lượt `35ce75f7` chạy lại mới xanh.

### 7b. Luật làn thứ ba: **cổng TCP trên host** (`KT-743`)

T2 #53 đỏ **1/103** (`# step-time-total 1076878 ms`): `product-riscv64` (88) thiếu dòng
`^# net: tcp connect 10\.0\.2\.2:45678 …` vì nó và `hardening-max` (87) **cùng bind `127.0.0.1:45678`**
nhưng bị xếp `sau6`/`sau5` ⇒ chạy song song, một bên `bind` hỏng. Ba lần liên tiếp lỗi "tài nguyên
dùng chung" xuất hiện dưới ba hình thức khác nhau:

| Tài nguyên dùng chung | Bước | Luật |
|---|---|---|
| `kernel/target` + triple riscv64 | 44, 45, 60, 63, 88, 91, 92, 101 | cùng làn `sau6` |
| triple aarch64 | 56, 87 | cùng làn |
| triple x86_64 | 59, 79, 87 | cùng làn |
| cổng host `45678` | 87, 88 | cùng làn |
| độc quyền (đo tải) | 49, 50, 100, 94 | làn `sau` |

`KT-743` gộp: `sau2` = {56, 59, 79, 87, 88, 105, 108}; `sau5` = {90, 102, 103, 104, 106, 107};
`sau6` = {44, 45, 60, 63, 91, 92, 101}. Lần sau chỉ cần **tra bảng tài nguyên** trước khi đặt bước mới.


## 7c. Lặp một bước (`gate --fast --only`, `KT-744` / `DM-10`)

Sửa một bước mà phải chờ trọn 103 bước (~18 phút) mới biết xanh/đỏ là phí thời gian thật. Từ nay:

```bash
./bin/vifast gate --fast --no-cache --only 41        # chỉ bước 41 (L0 test)
./bin/vifast gate --fast --no-cache --only 94 41     # nhiều bước, cách nhau bởi khoảng trắng
```

Luật cứng (không nới ngưỡng, không giả danh cổng):

* Đăng ký vẫn đủ mọi bước; bước ngoài danh sách ghi `.skip` ⇒ `registered=103`, `ran` = đúng số id đã nêu.
* Nhãn kết quả là `PARTIAL` (xanh) hoặc `PARTIAL-FAIL` (đỏ), **không bao giờ** in `PASS`.
* Id không tồn tại ⇒ đỏ ngay sau đăng ký, không chạy bước nào (`fail-closed`).
* Kết quả `--only` **không** phải bằng chứng nghiệm thu (`D2-07`): chỉ dùng để lặp trong lúc sửa.
  Bằng chứng vẫn là một lượt `gate --fast` đầy đủ trên cây sạch (`dirty=0`).
* Pre-flight T2 (cây bẩn/đĩa trống) và khoá đo vẫn áp như cũ — `--only` không chạy trên cây bẩn.

Đo khi cài (`KT-744`, xem `/tmp/only41.log`):

```text
# gate-steps registered=103 ran=1 skipped=102 failed=0
--- L0 test: OK
# step-time L0 test 36850 ms            (xấp xỉ; giá trị đổi theo lần chạy)
v2 gate --fast --only 41: PARTIAL (...)
```

và ca âm: `--only 9999` ⇒ `--- LỖI: --only nêu id không có trong danh sách bước T2: 9999 …` rồi `PARTIAL-FAIL`, `RC=1`.


## 7d. Hash con `kernel-inputs=` (`KT-752` / `DM-08` lát song song)

Mọi lượt `gate --fast` nay in thêm `kernel-inputs=<16hex>` ngay sau `build-inputs=` trong dòng
`# measure-key:`. Giá trị này băm **tập con kernel** của đúng danh sách `inputs=` (loại hai crate UI),
tiền tố thuật toán riêng `kt-kernel-sub-v1` nên không bao giờ trùng `inputs=`. Đổi riêng UI ⇒
`build-inputs` đổi, `kernel-inputs` đứng yên — đọc được bằng máy thay vì phải luận về `closure-diff`.
`./bin/vifast scope` cũng in `# scope: kernel-inputs(HEAD)=…`. Lát này **không** đổi `build-rev.sh`,
không tăng `VBREV_ALGO`, không đổi luật tái dùng §6.3 hiện hành; thay hẳn định danh vẫn chờ Agent 0.
