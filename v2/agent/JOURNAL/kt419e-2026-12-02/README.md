# `KT-419e` (PA a `D2-273`) — ảnh `ktest-irq`: Device Untyped MMIO UART0 + U-mode LSR + `WxViolation` — 2026-12-02

Nhánh `task/kt419e` (slot 2) từ `05ea8a3b`; commit `9be4a197`; **T1 PASS 772 s** (07:25:21–07:38:13 JST);
merge `main` `fe7e69d7`; T2 gộp **84/84** @`12096dbb`.

## Nội dung
- `suite-irq = ["ktest","user"]` (2 `[[bin]]` giữ nguyên); `build.rs` nhánh `SUITE_IRQ` dựng `irq_mmio.elf` `--cfg rt_alloc`;
  `ktest.rs` dispatcher; `ktest_irq_image.rs` (420) cấp Device Untyped `UART0_BASE` 4 KiB qua `add_vm_untyped`
  (dùng đúng khe Untyped thứ 4 của `MAX_UNTYPEDS=4`), `put_cap` khe 0 CSpace chương trình.
- `irq_mmio.rs` (299, `forbid(unsafe_code)`): `Retype(Frame,12)` → `Map(device,RW,U)` → `MmioRegion::read_u8(5)`
  (LSR `0x60` ⇒ `tx_empty=1`); ca âm cùng Frame `DEVICE+EXEC ⇒ WxViolation 4` + map lại cùng VA trả 0 + `Unmap`.
  `irq_mmio_entry.rs`: shim `_start` 32 dòng (0 `unsafe`/asm/logic; `no_mangle` bắt buộc cho `ENTRY(_start)`).
- Bằng chứng QEMU rv: `plan=2 ok=2, 12 evidence`; `# irq mmio: lsr=0x60 tx_empty=1`;
  `# irq mmio neg: wx=4 atomic=1`; `# irq pte: ... device=1`; `# irq stats: retype=1 map=2 unmap=1 denied=0`;
  `# irq u: enter=1 exit=0 lsr=0x60 objmem=1 caps=1`. `ktest.sh --check-log PASS`; ảnh stage lại cùng sha256.
- `objdump irq_mmio.elf`: `insns=2116 privileged=0` (14.552 B); budget `data+bss=14960 ≤ 262144`.
- `expected.txt` `ktest-irq 2 2`; `ktest.sh` thêm 7 mục; 10 ảnh cũ 0 đổi; `selftest.sh` **31/31 PASS**.
