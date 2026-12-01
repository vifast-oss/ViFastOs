# `KT-419c` (W8i-1) — `GetMsi` + GIC SPI a64 + IOAPIC/LAPIC/MSI x64 + MAIR-device a64 — 2026-12-02

Nhánh `task/kt419c` (slot 1) từ `05ea8a3b`; commit `7668c1ee` + `1187322a`; **T1 PASS 758 s** (07:09:59–07:22:37 JST);
merge `main` **`12096dbb`**; **T2 PASS 84/84 failed=0** (788 s, 07:40:35–07:53:43 JST, gộp cùng `KT-419e`).

## Nội dung
- `spec`: `GetMsi` **đã cài**, `errors` giữ **6 mã** `D2-269`; gen `--check` 0 byte đổi; `check_abi` selftest **35/35** (+3 ca âm).
- Core `get_msi`: BDF nén `u16`, vector dải, `Busy 14`, fail-closed `18` **trước** mọi kiểm; nguyên tử (hook route
  trước → commit → rollback); `getmsi_abi_code` chiếu về 6 mã; `IrqTable` 288 B, **`Machine=180112`/`PARTS=31`
  không đổi** (có test riêng).
- aarch64 `plat-aarch64/src/irq.rs` (231): GIC SPI INTID 32..1023 (`IGROUPR→IPRIORITYR→IROUTER→ISENABLER` + đọc lại);
  trap chỉ `note_claimed` + mask (0 `with_machine`); `drain()` ở đầu `svc` EL0; không ITS ⇒ `msi_supported=false`;
  MAIR `Device-nGnRnE` index 0.
- x86_64 `plat-x86_64/src/irq.rs` (566): IOAPIC/LAPIC vector 32..255, ISA IRQ→vector→pin; MSI/MSI-X cap walk
  `0x05`/`0x11`, `MSI_ROUTES[16]` **ngoài `Machine`**; `comirq::on_irq` chỉ `note_claimed`+EOI; `drain()` ở `int 0x80`.
- Bằng chứng QEMU thật (1 boot/arch, 1 QEMU/lúc): `qemu-aarch64-irq.log:93`
  `# irq: arch=aarch64 gicd_ctlr=0x52 gicr_waker=0x0 spi=33 enabled=1 masked=1 unmasked=1 claimed=1 drains=1 msi_supported=0 ok=1`;
  `qemu-x86_64-irq.log:47` `# irq: arch=x86_64 lapic_id=0 svr=0x1ff ioapic_entries=24 vector=0x24 redir_ok=1 line_ok=1
  masked=1 unmasked=1 claimed=1 drains=1 msi_supported=1 msi_probe=18 ok=1`. `run-{aarch64,x86_64}.sh` thêm `check_irq()`
  (regex chặt + `GICD_CTLR`/`ioapic_entries>=5`) + 1 ca âm/arch; **0 đổi TAP** (`expected.txt`/`ktest.sh`/`tap-parity.sh`).
- Mutant `mut-msi-no-busy` (`declarations 56→57`) **KILLED 11,1 s** (`/tmp/kt403-mutants-vou5mbqs/`).
- Nợ: `Ack/Clear` mới đo tầng thanh ghi (chưa gọi core `IrqHandler.Ack/Clear` trên ảnh); MSI chưa đo trên thiết bị
  thật (`KT-423g`); a64/x64 chưa có `ArchVmOps` ⇒ `Frame.Map device` vẫn `NotSupported` (port riêng).
