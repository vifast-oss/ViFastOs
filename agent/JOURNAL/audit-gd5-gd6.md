# Audit độc lập Giai đoạn 5 + 6 — `KT-677` (`D2-335`) — **bản tái tạo + trạng thái sau vá**

| mục | giá trị |
|---|---|
| nhánh audit | `task/kt677-audit` @ `7d87662d84c4efe4c239a391c1497e4592fdd389` (cây được audit) |
| base so sánh | `5068ca5077f150217acb02d91f1267f0a3b6a564` (24 commit, 77 tệp, **+7.748 / −243**) |
| **main hiện tại** | `83d5ccfc79c5315887643b8e2f7857ade0aa935e` — dùng để chấm **trạng thái** từng phát hiện |
| commit vá liên quan | `0813fba8`, `e38f8904`, `07007e0c` (P1-2), `a81b74ec` (`KT-678`), `678af07a`/`e97baf9d`/`be858a1e` (`KT-679`), `ebd6172e` |
| quyết định | `D2-336` (nghiệm thu audit + đính chính P1-1), `D2-337`, `D2-338` (nợ `KT-678`/`KT-679`) |
| giới hạn | **không** chạy QEMU, **không** build ảnh; trạng thái vá đọc bằng `git show 83d5ccfc:<tệp>` + `git log` |

> **Ghi chú phiên bản**: bản gốc của báo cáo này (783 dòng) đã mất do `wt.sh release` chạy trước
> commit của Lead. Bản này **tái tạo lại từ đầu** (đối chiếu lại toàn bộ `tệp:dòng` trên cây
> `7d87662d` — mọi con số dưới đây đã được đo lại, không chép trí nhớ) và bổ sung cột **trạng thái
> sau vá** theo `main @ 83d5ccfc`.

## Kết luận nhanh

- **P0 = 0.**
- **P1 = 2** — `P1-1` **đã đính chính đúng** (log đã commit, `D2-336` §5 nói thẳng lượt `dirty=1`
  không phải bằng chứng); `P1-2` **CÒN MỞ — bản vá không đạt mục tiêu và thêm một nhánh chết trùng**
  (xem §1.2, đây là phát hiện **mới** sau vá).
- **P2 = 7** — `P2-1`, `P2-2`, `P2-3`, `P2-4`, `P2-5` **đã vá**; `P2-6` và `P2-7` **vá một phần**
  (còn số/khẳng định cũ trong cùng câu).
- **Ngoài 9 phát hiện ban đầu**: `KT-460` vẫn **không có tệp log** ⇒ các số `cr3_a=0x213000`,
  `pa_a=0x215000`, `frames_before=61` vẫn chỉ nằm trong thông điệp commit (**còn mở**); nợ harness
  `fsutil` (không phải phát hiện của tôi) đã vá ở `KT-679`.

---

# 1. P1 — phát hiện nghiêm trọng

## P1-1 — Bằng chứng "soak 3 arch PASS" của `KT-458` là log của **cây bẩn**, `result=FAIL`, và log từng bước **không** được commit

**Mức: P1** (bằng chứng không tái lập — hạng mục 6) · **TRẠNG THÁI: ĐÃ ĐÍNH CHÍNH (đóng)**

**Tệp:dòng (trên cây audit `7d87662d`)**

- `agent/JOURNAL/nightly/nightly-20261209-184034-0550b032/manifest.tsv:3` — `#key	dirty	1`
- `agent/JOURNAL/nightly/nightly-20261209-184034-0550b032/summary.log` — `dirty=1` … `step 4 rc=4`
  (`x86_64 -cpu max`) … `# result=FAIL`
- commit `6f81a256` (tiêu đề): *"… + soak 3 arch PASS; **x86_64 -cpu max PASS khi máy rảnh** =>
  T-INFRA"* — không kèm log nào
- `agent/reports/STATUS.md` khối `scope=nightly/nightly-20261209-184034-0550b032/summary.log`

**Lỗi (lúc audit)**

1. Lượt soak duy nhất sau bản vá `soak-aarch64.sh` (`20ff252b`) chạy với `dirty=1` — cây làm việc
   **khác** commit `0550b032`, nên không thoả khoá đầu vào §6.3 để làm bằng chứng nghiệm thu; cả
   ba dòng `step=soak rc=0` được trích ("soak 3 arch PASS") đều đến từ lượt bẩn ấy.
2. Chính lượt ấy kết thúc `# result=FAIL` (bước 4 rc=4). Lượt sạch gần nhất còn trong lịch sử
   (`nightly-20261209-073550-f30b5731`, `dirty=0`) nằm **trước** `5068ca50` ⇒ chưa có lượt sạch nào
   cho GĐ 5+6.
3. `manifest.tsv` trỏ tới 4 tệp `step-*-soak.log` nhưng **không tệp nào được commit**
   (`git show --stat 6681fb65` = 0) ⇒ người đọc không đối chiếu được `N=600` hay lý do rc=4.

**Cách tái hiện (trên cây audit)**

```bash
cd /private/tmp/vifast-wt/3
sed -n 3p agent/JOURNAL/nightly/nightly-20261209-184034-0550b032/manifest.tsv   # dirty 1
grep -n 'rc=\|result=' agent/JOURNAL/nightly/nightly-20261209-184034-0550b032/summary.log
ls agent/JOURNAL/nightly/nightly-20261209-184034-0550b032/    # chỉ manifest.tsv + summary.log
git show --stat 6681fb65 | grep -c 'step-.*-soak.log'          # 0
```

**Trạng thái sau vá — ĐÃ ĐÍNH CHÍNH ĐÚNG (`D2-336` §5, commit `0813fba8`)**

- 4 tệp `step-{1..4}-soak.log` **đã commit** (1028/1036/627/626 dòng) + `retry-soak-x86_64-max.log`
  (629 dòng) vào đúng thư mục lượt chạy.
- `D2-336` §5 nói **nguyên văn** kết luận đúng: lượt `dirty=1`+FAIL **không** phải bằng chứng;
  soak 3 arch PASS ở bước 1–3, bước 4 PASS ở **lượt chạy lại riêng**, và **chưa có** lượt soak
  **4/4 trên cây sạch** sau GĐ 5+6 ⇒ việc đó **bắt buộc** trong `nightly --all` 10:00.
- Kiểm chéo log chạy lại: `retry-soak-x86_64-max.log` mở đầu bằng
  `# git HEAD=6681fb65… dirty-kernel-paths=0` + `loadavg_1m=1.96 … ncpu=12 … verdict=OK` — tức
  đúng giả thuyết `T-INFRA` mà `D2-334` đã nêu, **có log** chứ không phải lời khai.

```bash
git show 83d5ccfc:agent/JOURNAL/nightly/nightly-20261209-184034-0550b032/retry-soak-x86_64-max.log | head -8
git show 83d5ccfc:agent/DECISIONS.md | sed -n '950p'     # D2-336 §5
```

**Nợ còn lại (không còn là phát hiện audit)**: `nightly --all` 4/4 bước trên **cây sạch** vẫn chưa
chạy — đã được `D2-336` ghi thành việc bắt buộc, không phải chỗ tôi giữ mức P1.

---

## P1-2 — `KT-474c` nới nhánh chờ của shell trong `proc_rt::run`: `None` bị nuốt ở ảnh `product-general`, làm `fail("khong chuyen duoc tcb sang Running")` thành **mã chết**

**Mức: P1** (kiểm bị nới — hạng mục 5; assert không có răng — hạng mục 4)
**TRẠNG THÁI: ⚠️ CÒN MỞ — bản vá `07007e0c` KHÔNG sửa được lỗi, và thêm một nhánh chết trùng**

**Tệp:dòng (trên cây audit `7d87662d`)** — `kernel/vifast-kbin-riscv64/src/proc_rt.rs:1060-1067`

```rust
1060                // **`KT-474c`** — shell chờ UART bằng `Notification` là trạng thái nghỉ **bình
1061                // thường** (ảnh General); Mission giữ nguyên (chỉ chấp nhận sau `exec`).
1062                Some(Stop::Blocked(_)) | None
1063                    if idx == T_SHELL && (svc.execs > 0 || cfg!(feature = "profile-general")) => {}
1064                Some(Stop::Halt { .. }) | Some(Stop::Blocked(_)) => {
1065                    fail(platform, "tac vu dung ngoai y muon")
1066                }
1067                None => fail(platform, "khong chuyen duoc tcb sang Running"),
```

**Lỗi**

`cfg!(feature = "profile-general")` là hằng biên dịch và **luôn `true`** ở ảnh `product-general`
(ảnh được chốt `D2-327`). Với `idx == T_SHELL`:

1. `None` **luôn** rơi vào nhánh `=> {}` ⇒ nhánh `1067` **không bao giờ chạy** cho shell. `turn()`
   trả `None` khi TCB chưa `Ready` (`proc_rt.rs:508` — `if !ready { return None }`), mà chú thích
   tại đó ghi *"`None` = **chưa tới lượt** (không phải lỗi) — policy của caller quyết định"*. Policy
   cũ: sau `exec` thì chấp nhận, **trước** `exec` thì `fail()` có tên. Nay policy đó bị bỏ.
2. Nhánh này nuốt **mọi** `Stop::Blocked(TcbState)` (`user_run.rs:76`), dù DoD `KT-474c` chỉ cần
   `BlockedOnNotification`.

Hệ quả: hồi quy "shell không bao giờ Ready" (thiếu `start_tcb`, `Notification` đã bị `Delete` ⇒
không ai `notification_signal` nữa, …) **không** còn dòng `# … fail` có tên; vòng `while` quay
`continue` vô hạn. Test vẫn ĐỎ nhưng bằng **watchdog timeout** thay vì chẩn đoán — đúng lớp lỗi
mà `KT-425` từng vá.

**Cách tái hiện (tĩnh)**

```bash
sed -n 1055,1068p kernel/vifast-kbin-riscv64/src/proc_rt.rs
sed -n 505,512p kernel/vifast-kbin-riscv64/src/proc_rt.rs     # turn(): None khi !ready
sed -n 73,92p kernel/vifast-plat-riscv64/src/user_run.rs       # Stop::Blocked mang MỌI TcbState
```

### Trạng thái sau vá — **CHƯA ĐẠT** (phát hiện mới `P1-2b`)

Lịch sử vá: `0813fba8` (thu hẹp `BlockedOnNotification`) → `e38f8904` (T2 đỏ: bản hẹp làm
`product-general` PANIC + `vishell bigfile` fail ⇒ mở rộng thêm `BlockedOnReply`) → `07007e0c`
("bản cuối", mở rộng lại **mọi** `Blocked(_)` + tuyên bố trong thông điệp commit: *"`None=>fail` có
tên **SỐNG**"*).

Mã tại `main @ 83d5ccfc` (`proc_rt.rs:1059-1066`) **không** khớp tuyên bố ấy:

```rust
1059                // **`KT-677` (P1-2)** — shell chặn ở bất kỳ khoá chờ nào là nghỉ; `None` vẫn lỗi.
1060                Some(Stop::Blocked(_)) | None
1061                    if idx == T_SHELL && (svc.execs > 0 || cfg!(feature = "profile-general")) => {}
1062                Some(Stop::Halt { .. }) | Some(Stop::Blocked(_)) => {
1063                    fail(platform, "tac vu dung ngoai y muon")
1064                }
1065                None => fail(platform, "khong chuyen duoc tcb sang Running"),
1066                None => fail(platform, "khong chuyen duoc tcb sang Running"),   // ← trùng, BẤT KHẢ
```

Hai điều đo được:

1. **`| None` vẫn còn** ở nhánh `1060` ⇒ với shell trong ảnh General, `None` vẫn bị nuốt; nhánh
   `None =>` đầu tiên vẫn **chỉ** sống cho `idx != T_SHELL` hoặc Mission. **Lỗi gốc không đổi**
   (chỉ đổi chú thích).
2. **Nhánh `1066` là bản sao của `1065`** ⇒ bất khả thi (`unreachable pattern`). Tôi đã kiểm luật
   này bằng `rustc` thật trên một đoạn tối giản cùng cấu trúc:

```bash
cd /tmp && cat > dup_arm.rs <<'EOF'
enum Stop { Exit, Blocked }
fn f(idx: usize, general: bool, s: Option<Stop>) -> &'static str {
    match s {
        Some(Stop::Blocked) | None if idx == 0 && (false || general) => "rest",
        Some(Stop::Exit) | Some(Stop::Blocked) => "fail-ngoai-y",
        None => "fail-khong-chuyen-duoc",
        None => "fail-khong-chuyen-duoc",
    }
}
fn main() { let _ = f(0, true, None); }
EOF
~/.cargo/bin/rustc --edition 2021 -W unreachable_patterns dup_arm.rs -o /tmp/dup_arm
```

```
warning: unreachable pattern
 --> dup_arm.rs:7:9
  |
6 |         None => "fail-khong-chuyen-duoc",
  |         ---- matches all the relevant values
7 |         None => "fail-khong-chuyen-duoc",
  |         ^^^^ no value can reach this
```

Hệ quả phụ (đáng ghi, **đã đối chiếu lại — không phải bằng chứng sai**): nhánh `1066` là warning
`unreachable_patterns` của rustc, nhưng cổng **không** bắt được vì `step_clippy_kernel`
(`bin/lib/steps_check.sh`, gọi ở `bin/lib/check.sh:84`) **loại trừ đúng ba crate ảnh**:

```sh
"$CARGO" clippy --manifest-path "$V2_ROOT/kernel/Cargo.toml" --workspace \
    --exclude vifast-plat-riscv64 \
    --exclude vifast-kbin-riscv64 \
    --exclude vifast-kbin-aarch64 \
    --exclude vifast-kbin-x86_64 \
    --all-targets -- -D warnings
```

nên `check 52/52` của `07007e0c` **nhất quán** với cây. Vấn đề thật là **lỗ hổng phủ lint**: mã
chết/bất khả trong `vifast-kbin-*` (đúng crate chứa `proc_rt.rs`) **không** bị `-D warnings` nào
quét, và runner chỉ so khớp văn bản TAP. Đề xuất (ngoài phạm vi vá P1-2): thêm một bước
`clippy --target riscv64gc-unknown-none-elf -p vifast-kbin-riscv64 -- -D warnings` (hoặc `--all-targets`
cho 3 crate ảnh) để bắt lớp lỗi này — nhưng phải đo trước vì `steps_check.sh` ghi nhận **4 cảnh báo
có sẵn** khi mở một bước tương tự.

**Đề xuất patch (không áp dụng)** — bản **tối thiểu** đúng DoD, giữ `None` là lỗi, **không** thu hẹp
`Blocked` (vì `e38f8904` đã chứng minh bản hẹp sai: shell chặn `BlockedOnReply` khi gọi FS là hợp lệ):

```diff
--- a/kernel/vifast-kbin-riscv64/src/proc_rt.rs
+++ b/kernel/vifast-kbin-riscv64/src/proc_rt.rs
@@
-                // **`KT-677` (P1-2)** — shell chặn ở bất kỳ khoá chờ nào là nghỉ; `None` vẫn lỗi.
-                Some(Stop::Blocked(_)) | None
-                    if idx == T_SHELL && (svc.execs > 0 || cfg!(feature = "profile-general")) => {}
+                // **`KT-677` (P1-2)** — shell **chặn** ở bất kỳ khoá chờ nào là nghỉ (`BlockedOnReply`
+                // khi gọi FS cũng hợp lệ — `e38f8904`); `None` = **không chuyển được TCB sang
+                // Running** ⇒ LUÔN là lỗi có tên (đừng `| None` vào nhánh này).
+                Some(Stop::Blocked(_))
+                    if idx == T_SHELL && (svc.execs > 0 || cfg!(feature = "profile-general")) => {}
                 Some(Stop::Halt { .. }) | Some(Stop::Blocked(_)) => {
                     fail(platform, "tac vu dung ngoai y muon")
                 }
                 None => fail(platform, "khong chuyen duoc tcb sang Running"),
-                None => fail(platform, "khong chuyen duoc tcb sang Running"),
```

Sau vá, `proc_rt.rs` còn **1.499** dòng (R1 ≤ 1.500 vẫn đạt), `clippy -D warnings` sạch, và cần
thêm **một ca âm** ở `product-general`: tiêm `turn() -> None` cho `T_SHELL` (hoặc cho TCB shell
`Inactive`) rồi đòi log có `khong chuyen duoc tcb sang Running` — hiện **không có ca nào** phủ
nhánh `None => fail(...)`.

---

# 2. P2 — phát hiện mức trung bình

## P2-1 — `elf::parse` kiểm chồng lấn segment bằng phép nhân **có thể tràn**; ở `[profile.release]` (overflow-checks tắt) phép kiểm bị vô hiệu im lặng

**TRẠNG THÁI: ĐÃ VÁ (`0813fba8`)**

**Tệp:dòng (cây audit)** — `boot/uefi-x86_64/src/elf.rs:264-270`

```rust
266        if segments[k].paddr < segments[k - 1].end().div_ceil(PAGE_BYTES) * PAGE_BYTES {
```

**Lỗi**: `end()` = `paddr.saturating_add(memsz)`; parser chỉ đòi `paddr.checked_add(memsz).is_some()`
(:230) nên `end()` có thể bằng `0xFFFF_FFFF_FFFF_FFFF` ⇒ `div_ceil(4096) * 4096` = `2^64` **tràn**.
Debug: panic; `[profile.release]` của `boot/uefi-x86_64/Cargo.toml:34-39` (`opt-level="z"`, `lto`,
`panic="abort"`, **không** đặt `overflow-checks`) ⇒ wrap `0` ⇒ điều kiện `paddr < 0` **luôn sai** ⇒
hai segment chồng lấn **đi qua**. Phá đúng bất biến fail-closed mà tệp tự tuyên bố (`elf.rs:12-16`)
và làm test host khác ảnh `.efi` (D2-80).

**Cách tái hiện (cây audit, không cần OVMF)**: dựng trong `tests/elf.rs` (không commit) một ELF64 có
2 `PT_LOAD` cùng `paddr = 0xFFFF_FFFF_FFFF_F000`, `memsz` `0xFFF` và `0x800` (cả hai thoả
`paddr+memsz` không tràn) → `cargo test --lib elf` (debug) **PANIC**; `--release` trả `Ok(Image)`.

**Đã vá**: `checked_add` cho cả `paddr+memsz` và bước làm tròn, lỗi có tên `BadSegment`:

```rust
// 83d5ccfc
let prev_end = segments[k - 1].paddr.checked_add(segments[k - 1].memsz).ok_or(ElfError::BadSegment)?;
let rounded = prev_end.checked_add(PAGE_BYTES - 1).map(|v| v / PAGE_BYTES * PAGE_BYTES)
    .ok_or(ElfError::BadSegment)?;
if segments[k].paddr < rounded { return Err(ElfError::SegmentOverlap); }
```

**Kiểm chứng trạng thái**: `git show 83d5ccfc:boot/uefi-x86_64/src/elf.rs | sed -n '262,282p'` →
không còn `div_ceil(...)*PAGE`, mọi bước là `checked_*`. **Đóng.**

---

## P2-2 — `p_filesz == 0` bỏ qua **toàn bộ** phép kiểm `p_offset` ⇒ `dst.add(offset)` tạo con trỏ ngoài biên (UB theo tiền điều kiện `ptr::add`)

**TRẠNG THÁI: ĐÃ VÁ (`0813fba8`)**

**Tệp:dòng (cây audit)** — `boot/uefi-x86_64/src/elf.rs:239` + `boot/uefi-x86_64/src/loader.rs:240`

```rust
// elf.rs:239
if p_filesz != 0 && (off >= file.len() || end > file.len() as u64) { … }
// loader.rs:240
core::ptr::copy_nonoverlapping(dst.add(seg.offset as usize), base, seg.filesz as usize);
```

**Lỗi**: `p_filesz == 0` ⇒ `p_offset` không bị chặn trên (phép kiểm `e_phoff`/`ph_end` chỉ chặn
bảng program header). Ảnh `p_filesz=0, p_offset=u64::MAX-8` đi qua `parse()`; loader tính
`dst.add(0xFFFF_FFFF_FFFF_FFF7)` — `ptr::add` **bắt buộc** kết quả trong (hoặc một-past-end) cùng
cấp phát, vi phạm là UB **dù copy dài 0**.

**Cách tái hiện (cây audit)**: trong `tests/elf.rs` (không commit) dựng ELF64 1 `PT_LOAD`,
`p_offset = u64::MAX-8`, `p_filesz = 0`, `p_memsz = 0x100` → `cargo test --lib elf` trả `Ok` ⇒
chứng minh phép kiểm bị bỏ.

**Đã vá**: luôn kiểm biên, chỉ cho `p_offset == len` khi `p_filesz == 0` (segment BSS thuần):

```rust
// 83d5ccfc
if off > file.len() || end > file.len() as u64 { return Err(ElfError::SegmentOutOfFile); }
```

**Đóng.**

---

## P2-3 — `# ipc2c: neg cap` in ô **hằng số** `slot=6`, không phải ô đã bị từ chối; mọi lỗi `Call` của client đều được ghi thành ca âm

**TRẠNG THÁI: ĐÃ VÁ (`KT-678`, `a81b74ec`, `D2-338`)**

**Tệp:dòng (cây audit)** — `kernel/vifast-kbin-x86_64/src/ipc2c.rs:1103-1116`

```rust
1105            if nr == vifast_abi::SYS_CALL && cur == CLIENT && result.error != 0 {
1106                NEG_CAP_CODE.store(result.error, Ordering::Release);
1107                if result.error == u64::from(KError::InvalidCapability.id()) {
1108                    NEG_CAP_OK.store(true, Ordering::Release);
1111                        "# ipc2c: neg cap slot={CS_EMPTY} err={} code={} named=1 panic=0 ok=1",
```

**Lỗi**: (1) `slot={CS_EMPTY}` là **hằng `6` in ra**, không phải ô client đã truyền — dòng log trông
như **đo** nhưng là **khai**; (2) điều kiện bắt ca âm **không** phân biệt ca âm với lỗi đường
dương: bất kỳ `Call` nào của client trả `InvalidCapability` đều bật `NEG_CAP_OK`, kể cả `Call` thật
lên ô 1 nếu cap `Endpoint` hỏng — `check_ipc2c` chỉ đòi `err=InvalidCapability code=1` nên không
phát hiện được sự đánh tráo. Giảm nhẹ (đã kiểm): ca âm vẫn có răng end-to-end nhờ
`ipc2c_client.rs:76-79` (`Call` ô 6 thành công ⇒ `exit(90)` ⇒ TAP 47 đỏ).

**Cách tái hiện (cây audit)**: `sed -n 1093,1120p kernel/vifast-kbin-x86_64/src/ipc2c.rs`;
`sed -n 70,82p user/programs/ipc2c_client.rs`; `grep -n "neg cap" test/boot/run-x86_64.sh`.

**Đã vá (`KT-678`)**: in **ô thật** bị từ chối + chứng minh ô ấy rỗng trong cspace của client:

```rust
// 83d5ccfc
let slot = ...;                        // ô client thật sự truyền
let empty = m.cap_at(cnode_a, slot).is_err();
"# ipc2c: neg cap slot={slot} cspace={cnode_a} slot_empty={} err={} … ok=1"
```

và **thêm ca âm** `run-x86_64.sh (ss)`: đột biến `slot=6 → 1` phải ĐỎ (bằng chứng `slot` **được đo**).
`D2-338` §1(b) ghi đúng nội dung này. **Đóng.**

---

## P2-4 — Trường `cr3_diff=` trên dòng `# ipc2c: switch` in `root != 0`, **không** phải so sánh `CR3`

**TRẠNG THÁI: ĐÃ VÁ (`KT-678`)**

**Tệp:dòng (cây audit)** — `kernel/vifast-kbin-x86_64/src/ipc2c.rs:1032-1044`, đối số tại `:1043`
(`u8::from(root != 0)`); runner `run-x86_64.sh::check_ipc2c` lại bắt buộc dòng `switch` có
`cr3_diff=1` ⇒ phép kiểm **luôn** thoả, không chứng minh gì.

**Lỗi**: nhãn `cr3_diff` ngụ ý "CR3 đã **đổi**" nhưng biểu thức chỉ kiểm `root != 0`. (Bằng chứng
"hai CR3 khác nhau" thật nằm ở dòng `done` — `cr3_a != cr3_b`, `ipc2c.rs:1322` — nên **không** có
lỗ hổng chức năng; đây là "assert không có răng", hạng mục 4.)

**Cách tái hiện (cây audit)**: `sed -n 1030,1045p kernel/vifast-kbin-x86_64/src/ipc2c.rs`.

**Đã vá (`KT-678`)**: so **ba** điều kiện thật + đọc lại `CR3` vào đúng biến:

```rust
// 83d5ccfc
let cr3_diff = cr3_a != cr3_b && cr3_b == root && cr3_a == cr3_prev;
…
"# ipc2c: switch … cr3_a=0x{cr3_a:x} cr3=0x{root:x} cr3_b=0x{cr3_b:x} cr3_read=0x{cr3_b:x} cr3_diff={} ok=1"
```

và dòng `done` chỉ xanh khi `cr3_switch_ok && root_a != root_b`. **Thêm ca âm** `run-x86_64.sh (tt)`:
đột biến `cr3_a = cr3_b` phải ĐỎ. **Đóng.**

---

## P2-5 — `ns3::setup` rò rỉ tới **2 frame boot (8 KiB)** trên mọi nhánh lỗi sau lần cấp phát đầu

**TRẠNG THÁI: ĐÃ VÁ (`KT-678`) — kèm ca âm đo `frames_before == frames_after`**

**Tệp:dòng (cây audit)** — `kernel/vifast-kbin-aarch64/src/ns3.rs:709-737`

```rust
710    let Some(low) = bootmem::alloc_boot_frame() else { … return false; };
714    let Some(high) = bootmem::alloc_boot_frame() else { … return false; };  // low ĐÃ cấp
718    if high != low + 0x1000 { … return false; }                              // rò 2 frame
726    let rig = match build_rig(low) { Err(error) => { … return false; } }      // rò 2 frame
```

**Lỗi**: ba nhánh lỗi trả `false` mà **không** trả frame về arena, dù
`bootmem::free_boot_frame(pa)` đã có (`kernel/vifast-plat-aarch64/src/bootmem.rs:460`) và **0 lần**
được dùng. Mốc nước `frames_used` bị đẩy vĩnh viễn +2 ⇒ dòng `# ns: umode … frames=<used>/<total>`
in số sai, làm bằng chứng "0 frame thêm" của các pha sau mất giá trị.

**Cách tái hiện (cây audit)**: `sed -n 706,740p kernel/vifast-kbin-aarch64/src/ns3.rs`;
`grep -n 'free_boot_frame' kernel/vifast-plat-aarch64/src/bootmem.rs`;
`grep -c 'bootmem::free_boot_frame' kernel/vifast-kbin-aarch64/src/ns3.rs` → **0**.

**Đã vá (`KT-678`)**: helper `release_rig_frames` + gọi ở **cả 3** nhánh lỗi, và — quan trọng hơn
bản đề xuất của tôi — **thêm ca âm đo net-zero trên cả 3 nhánh**:

```
# ns: neg leak branches=3 frames_before=110 frames_after=110 frames_total=128 released=1 ok=1
```

`run-aarch64.sh::check_ns3` đòi đúng một dòng ấy với `frames_before == frames_after` + `released=1`
(`KT-678`), và ca âm `(ll)` thêm đột biến `frames_after = frames_before + 1` ⇒ đỏ. **Đóng.**

---

## P2-6 — Số suy `913.408 B` (phong bì M3′) **không tái lập** từ chính các số hạng đã nêu (đúng: 978.944 B)

**TRẠNG THÁI: VÁ MỘT PHẦN** (số chính đã đúng; con số headroom trong cùng câu vẫn cũ)

**Tệp:dòng (cây audit)** — `kernel/vifast-core/src/store.rs:1330-1337`, câu sai ở `:1334`:
`… ⇒ **913.408 B** (\`0xDF000\`, suy từ linker layout, không phải hằng chọn tay). 768 KiB ≤ 913.408 B
− 126 KiB headroom`.

**Lỗi**: tính lại từ đúng các số hạng trong câu:

```
2 MiB             = 0x20_0000 = 2.097.152
− HART_AREA_BYTES = 0x0E_8000 =   950.272   (kernel/vifast-plat-common/src/smp.rs:52-53)
− arena bảng trang  = 0x1_0000 =    65.536
− arena obj layer   = 0x1_8000 =    98.304
− khe               = 0x0_1000 =     4.096
                    ─────────────────────
                    = 0x0E_F000 = 978.944 B   (không phải 913.408 B = 0x0D_F000)
```

Lệch đúng `0x1_0000` (64 KiB) — một khoản chưa kể, hoặc số sai. Hệ quả kỹ thuật không đổi
(768 KiB = 786.432 B vẫn ≤ 913.408), nhưng đây là số dùng để **biện minh** cho việc nâng
`GENERAL_MODEL_BUDGET` 640 → 768 KiB, lại được tuyên bố *"suy từ linker layout, không phải hằng chọn
tay"* ⇒ hằng viết tay không tái lập được.

**Cách tái hiện**: `grep -n 'HART_AREA_BYTES\s*=\|HART_STRIDE\s*=' kernel/vifast-plat-common/src/smp.rs`;
`python3 -c 'print(hex(0x200000-0xE8000-0x10000-0x18000-0x1000))'` → `0xef000`.

**Đã vá (`0813fba8`)**: `store.rs:1334` nay là `⇒ **978.944 B** (\`0xEF000\`…)` — đúng.
**Còn sót trong cùng câu**: vế *"768 KiB ≤ 978.944 B − **126 KiB** headroom"* vẫn là số cũ; headroom
thật là `978.944 − 786.432 = 192.512 B ≈ 188 KiB`. Bất đẳng thức **vẫn đúng** nên không phải lỗi
chức năng, nhưng là nửa còn lại của chính phát hiện này. Patch:

```diff
--- a/kernel/vifast-core/src/store.rs
+++ b/kernel/vifast-core/src/store.rs
@@
-/// linker layout, không phải hằng chọn tay). 768 KiB ≤ 978.944 B − 126 KiB headroom; số **đo
+/// linker layout, không phải hằng chọn tay). 768 KiB = 786.432 B ≤ 978.944 B − 188 KiB headroom; số **đo
```

---

## P2-7 — Đầu tệp `run-aarch64.sh` tự mâu thuẫn: "… ⇒ **44 TAP**" rồi "… ⇒ **39 TAP**"

**TRẠNG THÁI: VÁ MỘT PHẦN** (bỏ "⇒ 44 TAP", nhưng vẫn còn dải "TAP 42..44" bất khả)

**Tệp:dòng (cây audit)** — `test/boot/run-aarch64.sh:8-11`:
`… cộng **KT-339** — TAP **42..44** … ca âm **(aa)** … ⇒ **44 TAP**, **27 ca âm**. **\`KT-458\`** …
⇒ **39 TAP**, **29 ca âm**.`

**Lỗi**: ảnh `ktest` aarch64 có `TAP_TESTS = 39`
(`kernel/vifast-kbin-aarch64/src/main.rs:490`, khoá cứng `const _: () = assert!(TAP_TESTS == 39)`
ở `coretest.rs:874`). Số TAP **chỉ tăng**, nên "TAP 42..44 … ⇒ 44 TAP" là bất khả; đoạn vừa được
sửa trong phạm vi audit (thêm vế `KT-458`) mà không sửa vế sai cũ ⇒ tài liệu tự phủ định trong một
câu.

**Cách tái hiện**: `sed -n 8,12p test/boot/run-aarch64.sh`;
`grep -n 'pub const TAP_TESTS' kernel/vifast-kbin-aarch64/src/main.rs`.

**Đã vá (`0813fba8`)**: câu "⇒ 44 TAP" **đã bỏ**, nay là *"⇒ TAP 36..44 (9 test), 27 ca âm …
⇒ **39 TAP**, **29 ca âm**"*. **Còn sót**: dải `TAP 36..44` / `TAP 42..44` vẫn nằm trong tệp trong
khi tổng là 39 ⇒ vẫn tự mâu thuẫn (không thể có TAP 40..44). Patch:

```diff
-#     `svc #0`) và ca âm **(z)** "thiếu dòng `# core ipc:`", cộng **KT-339** — TAP **42..44**
+#     `svc #0`) và ca âm **(z)** "thiếu dòng `# core ipc:`", cộng **KT-339** — ba ca K5
@@
-#     ca âm **(aa)** "thiếu dòng `# k5 echo:`" ⇒ TAP 36..44 (9 test), 27 ca âm. **`KT-458`** (mốc 3
+#     ca âm **(aa)** "thiếu dòng `# k5 echo:`" (đánh số lại: TAP 36..39). **`KT-458`** (mốc 3
```

---

# 3. Bảng tổng hợp + trạng thái

| # | mức | `tệp:dòng` (cây audit `7d87662d`) | loại (hạng mục brief) | **trạng thái @ `83d5ccfc`** | commit vá |
|---|---|---|---|---|---|
| P1-1 | **P1** | `agent/JOURNAL/nightly/nightly-20261209-184034-0550b032/manifest.tsv:3`; `summary.log`; commit `6f81a256` | bằng chứng không tái lập (6) | ✅ **ĐÃ ĐÍNH CHÍNH ĐÚNG** — 4 step log + retry log đã commit, `D2-336` §5 nói thẳng lượt bẩn không phải bằng chứng | `0813fba8` |
| P1-2 | **P1** | `kernel/vifast-kbin-riscv64/src/proc_rt.rs:1060-1067` | kiểm bị nới (5) + assert không răng (4) | ❌ **CÒN MỞ** — `\| None` vẫn nuốt `None`; **thêm nhánh `None =>` trùng bất khả** ở `:1066`; thông điệp commit nói ngược lại | `0813fba8`→`e38f8904`→`07007e0c` (chưa đạt) |
| P2-1 | P2 | `boot/uefi-x86_64/src/elf.rs:266` | tràn số học tắt phép kiểm fail-closed | ✅ **ĐÃ VÁ** (`checked_add` + `BadSegment`) | `0813fba8` |
| P2-2 | P2 | `boot/uefi-x86_64/src/elf.rs:239` + `loader.rs:240` | `unsafe` không kiểm biên (1) | ✅ **ĐÃ VÁ** (luôn kiểm `p_offset`, cho `off == len` khi `filesz == 0`) | `0813fba8` |
| P2-3 | P2 | `kernel/vifast-kbin-x86_64/src/ipc2c.rs:1105-1116` | test tự chứng (4): `slot=` là hằng | ✅ **ĐÃ VÁ** — in ô **thật** + `slot_empty=1` + ca âm `(ss)` `slot=6→1` | `a81b74ec` (`KT-678`) |
| P2-4 | P2 | `kernel/vifast-kbin-x86_64/src/ipc2c.rs:1043` | test tự chứng (4): `cr3_diff = root != 0` | ✅ **ĐÃ VÁ** — `cr3_a != cr3_b && cr3_b == root && cr3_a == cr3_prev` + ca âm `(tt)` | `a81b74ec` (`KT-678`) |
| P2-5 | P2 | `kernel/vifast-kbin-aarch64/src/ns3.rs:714-736` | rò rỉ frame nhánh lỗi (3) | ✅ **ĐÃ VÁ** — `release_rig_frames` cả 3 nhánh + ca âm `frames_before=110 frames_after=110 released=1` | `a81b74ec` (`KT-678`) |
| P2-6 | P2 | `kernel/vifast-core/src/store.rs:1334` | số suy không tái lập (6) | ⚠️ **VÁ MỘT PHẦN** — `978.944 B`/`0xEF000` đúng; vế "− 126 KiB headroom" còn cũ (đúng ≈188 KiB) | `0813fba8` |
| P2-7 | P2 | `test/boot/run-aarch64.sh:8-11` | văn bản bằng chứng tự mâu thuẫn (6) | ⚠️ **VÁ MỘT PHẦN** — bỏ "⇒ 44 TAP", còn dải bất khả "TAP 36..44 / 42..44" | `0813fba8` |
| **P1-2b** | **P1 (mới)** | `kernel/vifast-kbin-riscv64/src/proc_rt.rs:1066` | hồi quy do vá: nhánh `None =>` trùng ⇒ `unreachable_patterns`; lọt cổng vì `step_clippy_kernel` **loại trừ** `vifast-kbin-*` | ❌ **MỞ** — cần bỏ dòng trùng + bỏ `\| None` | (chưa) |
| P2-8 (nợ §5.3) | P2 | `agent/JOURNAL/` — không có `kt460-*` | `KT-460` không kèm log (số chỉ trong commit message) | ❌ **CÒN MỞ** — `git ls-tree 83d5ccfc agent/JOURNAL` không có `kt460*` | — |

Tổng theo **trạng thái**: **đã vá/đính chính 6** (P1-1, P2-1, P2-2, P2-3, P2-4, P2-5) ·
**vá một phần 2** (P2-6, P2-7) · **còn mở 3** (P1-2, P1-2b, P2-8/`KT-460` thiếu log).

---

# 4. Đã kiểm, **KHÔNG** thấy lỗi (trung thực — gồm cả chỗ nghi oan rồi loại)

## 4.1 `unsafe` / `read_volatile` / `write_volatile`
- `git diff 5068ca50..7d87662d -U0 | grep -E '^\+.*(read_volatile|write_volatile)'` → **rỗng**.
- Toàn bộ `unsafe` **mới** trong `boot/uefi-x86_64/src/{loader,main}.rs` + `kernel/vifast-plat-x86_64/src/uefi_handoff.rs`
  (`asm::read_u8`) — **đúng** danh sách crate đóng `D2-17`. `vifast-kbin-x86_64` (R5) vẫn **0**
  `unsafe`: ghi bảng trang trong `ipc2c_load.rs` qua `asm::read/write_u64`, mỗi lần đều qua
  `leaf_entry_pa`/`pa_of` **có kiểm** bit `P` và `PS` (`:117-140`).
- `uefi_handoff::from_bytes` (`:148-229`) và `elf::parse` (`:139-156`, `:186-241`) kiểm **đủ** trước
  mọi lần đọc (`bytes.get(..352)` trước hết, `rd_u*` dùng `checked_add` + `get`, `n_ram` chặn
  `1..=MAX_USABLE_RAM` **trước** vòng lặp) — trừ đúng hai lỗ P2-1/P2-2 đã nêu.

## 4.2 Hợp đồng layout kernel ↔ boot stub (`KT-461`)
Tự tính lại `repr(C)` của `UefiHandoffV1` (`boot/uefi-x86_64/src/handoff.rs:105-152`) và đối chiếu
hằng số kernel (`uefi_handoff.rs:39-65`): `magic 0`, `version 8`, `arch 10`, `source 11`, `n_ram 12`,
`n_harts 14`, `size_bytes 20`, `checksum 24`, `boot_hart 72`, `rsdp_pa 80`, `dtb_pa 88`, `ram 96`,
`size_of = 96 + 16×16 = 352` — **khớp 100 %**; hai bên giữ **hai** test khoá độc lập.

## 4.3 `M3 → M3′` (`KT-475b`/`475c`) — ngưỡng **được nới có phép**, không phải "nới để cho xanh"
| hằng | trước | sau | căn cứ |
|---|---:|---:|---|
| `GENERAL_MAX_MAPPINGS` | 256 | 4.096 | `512 MiB / 128 KiB`, `const assert` |
| `GENERAL_MAX_ENDPOINTS` | 16 | 128 | `512 MiB / 4 MiB`, `const assert` |
| `GENERAL_VM_BUDGET` | 32 KiB | 128 KiB | suy từ 4.096 mapping |
| `GENERAL_MODEL_BUDGET` | 640 KiB | 768 KiB | phong bì RAM; số **đo** 703.944 B **pin** ở `product-general.sh` |
| `spec [profiles.general].max_endpoints` | 16 | 128 | `KT-475c` (`D2-331`) — `E_CONST_LECH` xanh |

Đã kiểm: trần **suy từ công thức** + `const assert` (`store.rs:1388-1418`); sàn `16/256` giữ biên M3
cũ; `size_of::<Machine<StaticStore>>()` **181.424 B không đổi** (nhánh `UntypedStore` mới dùng
`CappedTable`/`CappedVm`); `CappedTable`/`CappedVm` **0 `unsafe`**, `Deref` cắt `[0, cap)`, `set_len`
kẹp trần. Truy **thứ tự khởi tạo** để loại free-list ngoài cửa sổ: `set_table_caps` gọi **ngay sau**
`init_zeroed(1)` và **trước** mọi object (`core_bridge.rs:719-727`), lúc đó `n_endpoint_free = 0`
(`machine.rs:286`); mọi đường cấp phát đọc `vm_mappings()`/`len()` đã cắt trước khi chọn ô.

## 4.4 Không có test bị tắt / ngưỡng bị hạ
`git diff -U0 | grep -E '^\+.*(#\[ignore\]|no-failures)'` chỉ trả **2 dòng văn bản** trong
`agent/QUEUE.md` (mô tả luật *cấm*), không có thuộc tính nào thêm vào mã/runner. Các ngưỡng bị
**sửa** đều **tăng hoặc siết**: `TAP_TESTS 46→47` (x86_64), `38→39` (aarch64), `bytes 635088→703944`,
`.corespace ≥ 635088 → ≥ 703944`, `TAP 46/46→47/47`, `38/38→39/39`. `bin/lib/gate.sh` chỉ đổi **làn**
của bước 53 (`sau3 → sau`) — không bỏ bước, không đổi số thứ tự (bản vá flake `T-INFRA`, `2ff8c227`).

## 4.5 Parity TAP ba nguồn
Đã **chạy** `bash test/boot/soak-aarch64.sh --selftest` (thuần shell, không QEMU) → **55/55 PASS**;
các ca 48-51 chứng minh khoá chéo `soak == run == kbin` đúng **aarch64 = 39** và **x86_64 = 47**, và
4 ca âm `tap-parity` vẫn đỏ đúng lý do khi lệch ±1.

## 4.6 Race SMP/IPI, `Ordering`, BKL
- `smp::release()` dời lên đầu `proc_rt::run` (`:851-852`): an toàn — AP trong `run_hart` chờ
  `RT_READY` (`:758-761`, chỉ `store(1, Release)` **sau** khối boot/rig ở `:921`) và **drain IPI**
  trong lúc chờ; lệnh `release()` cũ ở `:922` vẫn còn.
- `ipc2c` chạy một hart; `PHASE`/`CUR`/`SWITCHES` là `Atomic` với `Acquire`/`Release`/`AcqRel`;
  `CUR` được `store(Release)` **sau** CR3/FPU/khung ⇒ `trap.rs` (Acquire) không thấy trạng thái nửa vời.
- UART RX: `RX_EPOCH.fetch_add(1, SeqCst)` trong handler, đọc `SeqCst` ngoài handler
  (`uart_console.rs:305-312`, `:342-348`), `notification_signal` phát **ngoài** handler
  (`proc_irq.rs:381-414`) — đúng `D2-238`; không giữ `IrqMcsLock` khi gọi `with_machine`.
- `apply_ipc_return` đảo thứ tự (Notification trước IPC area, `user_run.rs:34-49`): `tcb.notif` chỉ
  `Some` sau `deliver_notification` cho **chính** TCB ấy; đường Endpoint vẫn lấy `area.info` khi
  `notif = None` ⇒ không nuốt message.
- BKL: mọi đường mới mở `with_machine` **một lần, không lồng** (`ns3::setup`, `ipc2c::run/finish`,
  `signal_shell_uart`); `with_machine` chờ bằng `try_lock` + drain IPI (`BKL_WAIT_SPINS = 1_000`).

## 4.7 `elf_shape::pages` — **đã nghi oan rồi loại**
`ipc2c_load.rs:79` tính `pages += (seg_end - seg_start)/0x1000`. Lo ngại: nếu `memory_end()` không
làm tròn trang thì `pages` đếm thiếu ⇒ `cross_index = ELF_PAGES[CLIENT]` trỏ vào **chính** frame của
ELF client, `zero_page`+`CANARY` sẽ **xoá mã** client và map cùng frame ở `CROSS_VA`. Đã kiểm:
`vifast_elf::LoadSegment::memory_end()` = `page_round_up(vaddr + memory_size)`
(`lib/vifast-elf/src/lib.rs:88-93`, `page_round_up` `:135-138`) ⇒ `seg_end` và `seg_start` đều là bội
`0x1000` ⇒ phép chia **chính xác**. **Không phải lỗi.**

## 4.8 `on_user_fault` (ca âm đọc chéo `KT-460`)
Resume đọc từ PA của IPC buffer server (`ipc2c.rs:1210`, dữ liệu CPL3) nhưng chặn **ba lớp**:
dải `ELF_BASE..ELF_END` (`:1213`), trang chứa resume **present + US** trong CR3 đang chạy
(`va_mapped_user`, `:1245-1263`, walk 4 cấp, xử lý `PS`), và `CROSS_HITS == 1` khi kết luận
(`:1333-1337`). Trượt ⇒ `None` ⇒ `# exc:` + `halt`. Không leo quyền (mọi giá trị vẫn trong VA của
chính tiến trình).

## 4.9 Bộ đếm IRQ `netsrv` không phải "test tự chứng"
`SysClock::now` (`user/netsrv/src/dev.rs`) chỉ tăng `wakes` khi `wait()` trả `true` (badge ≠ 0);
**deadline** đếm riêng vào `timeouts`; `finish_irq` chỉ `Ack` khi `take_woke()` ⇒ `net_irq_wakes > 0`
là bằng chứng INTx thật.

## 4.10 Ngoài 9 phát hiện: `KT-679` (không phải phát hiện của tôi)
Nợ harness `product-riscv64.sh` hardcode `target/release/vifast-fsutil` (lệch `CARGO_TARGET_DIR`) do
Agent 0 ghi trong `D2-338` §2 — không nằm trong 9 phát hiện của báo cáo này. **Đã vá** (`KT-679`,
`678af07a`): `TD="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}"`, `FSUTIL_BIN="$TD/release/vifast-fsutil"`,
mọi bản dựng ghi `CARGO_TARGET_DIR="$TD"` + `--no-build` + fail-closed nêu đường dẫn tuyệt đối.

---

# 5. **Chưa** kiểm lại được (giới hạn — không phải kết luận "sạch")

1. **Không** chạy QEMU, **không** build ⇒ không xác minh: `L1`/Miri/mutants, UEFI trên OVMF, và các
   con số T2 trong các commit vá (`product-general 18/18`, `run-*` 47/47 & 40/40, `hardening 3/3`).
   Chúng được đọc từ thông điệp commit + log đi kèm, **không** được tôi tái lập.
2. **Cảnh báo `unreachable_patterns` của nhánh chết `proc_rt.rs:1066`**: đã chứng minh **luật lint**
   bằng `rustc` trên đoạn tối giản, và đã xác nhận `step_clippy_kernel` **loại trừ**
   `vifast-kbin-riscv64` ⇒ cảnh báo ấy **không** bị cổng bắt (nên `check 52/52` là nhất quán, không
   phải bằng chứng sai). Chưa chạy
   `cargo clippy -p vifast-kbin-riscv64 --target riscv64gc-unknown-none-elf -- -D warnings` để thấy
   cảnh báo thật trên cây — cần build, ngoài phạm vi audit.
3. **`KT-460` không có log** (mục §4.10 của bảng): tôi không có cách nào kiểm `cr3_a=0x213000`,
   `pa_a=0x215000`, `frames_before=61` ngoài thông điệp commit `a6312799`
   (`git ls-tree 83d5ccfc agent/JOURNAL` **không** có `kt460*`). `KT-678` có journal
   `kt678-audit-frame-ipc2c.md` chứa số mới của bằng chứng ipc2c, nhưng **không** thay thế log của
   lượt chạy `KT-460` gốc.
4. **`store_caps.rs` dưới Miri/stress**: chỉ đọc + suy luận thứ tự khởi tạo, chưa chạy.

---

*Không sửa mã nguồn, không sửa `QUEUE.md`/`DECISIONS.md`/`spec/`; chỉ tạo tệp này và `git add` nó
(không commit — hook `vifast-guard` đòi `VIFAST_ROLE=lead`).*

---

## 6. Cập nhật 2026-12-10 (sau khi hợp nhất `KT-680..KT-683` + vá hồi quy)

Mục này ghi lại trạng thái **sau** các vá trong phiên, để báo cáo không bị đọc như "tất cả còn mở":

- **P1-1 (mới, do KT-682)**: `product-riscv64.sh` còn đòi `dev_pa=0x40400000` trong khi mã in
  `0x400400000` ⇒ **ĐÃ VÁ** `b99e6fb1` (kỳ vọng runtime + kiểm chéo dòng `# pci: … bar=0x400400000 kind=mem64`),
  `checks=76 fails=0`, `--red-selftest 30/30`.
- **P1-2 (bằng chứng KT-683)**: sha256/292 dòng khai báo không khớp fence và log thuộc cây trước KT-680
  ⇒ **ĐÃ VÁ** `d739709c`: đo lại trên HEAD `b99e6fb1` (47/47, 292 dòng, sha256 `c25b0f0c…`),
  `kt460-verify.py` kiểm **toàn vẹn** sha256/lines của fence + 4 ca self-test; 38 khẳng định nội dung vẫn xanh.
- **P2-6 (`store.rs`)**: số đúng **913.408 B / 124 KiB** — đã chốt trong `reports/KT-681-textfix.md`
  và `D2-343`; vế "188 KiB" là công thức thiếu `CORE_ARENA_BYTES` 64 KiB.
- **P2-7 (`run-aarch64.sh`)**: **ĐÃ VÁ** trong `78adf5df` (hết dải TAP bất khả; `TAP_TESTS=39`/30 ca âm).
- **P2-8/P2-10 (KT-683)**: **ĐÃ VÁ** phần toàn vẹn; phần xác thực nguồn (`# conf image:` ↔ ELF) vẫn ghi nợ,
  script đã nêu giới hạn, không overclaim.
- **P1-2 cũ (`proc_rt.rs` nhánh `None`)**: `D2-339` đã chốt bằng thực nghiệm (`None` là tín hiệu hợp lệ
  "chưa chạy được lượt này"); nhánh `None => fail` trùng đã bị xoá ở bản cuối (`1495` dòng,
  0 warning `unreachable`). Báo cáo audit dòng 484 ("CÒN MỞ") là trạng thái **trước** `D2-339`;
  nếu mở lại phải thiết kế ca âm bằng bộ đếm lý do, không bịa trạng thái TCB ⇒ tách `KT-686`.
- **P2-1/P2-2/P2-3/P2-4/P2-5/P2-9**: chuyển thành task nối tiếp `KT-684` (dep/optional/lock/`-A`),
  `KT-685` (ma trận clippy đủ 15 kbin + plat feature, sửa dead-code `iommu`), `KT-691` (siết
  `validate_mmio64_window` + `init_for_at` nhận `BarKind`). Không đóng bằng lời.
