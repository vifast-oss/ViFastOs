#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# KT-78 — OD-K6-6: chụp trạng thái hạ tầng quanh một phép đo **không** do script boot sinh ra.
#
# Vì sao tệp riêng: `ktest.sh`/`soak.sh`/`persist.sh`/`run.sh` tự gọi `qg_infra` trước và sau phép
# đo của chúng. `gate`/`L1` do `bin/vifast` chạy (tệp đó **không** mở QEMU — `grep -c qemu-system
# bin/vifast` = 0), nên không sửa `bin/vifast`; thay vào đó chụp hạ tầng quanh lệnh gate bằng tệp này
# và dán hai dòng kết quả vào log bằng chứng của task:
#
#   bash test/boot/infra.sh before-gate agent/JOURNAL/kt78-gate-infra.log
#   ./bin/vifast gate --fast
#   bash test/boot/infra.sh after-gate  agent/JOURNAL/kt78-gate-infra.log
#
# Dòng in ra: `# infra <tag>: qemu_total=… qemu_ppid1=… qemu_own=… qemu_foreign=… loadavg_1m=…
# loadavg_5m=… loadavg_15m=… ncpu=… boot_done=… verdict=OK|KHONG_HOP_LE [ly_do=…]`
#
# Exit: 0 = phép đo HỢP LỆ; 1 = KHÔNG HỢP LỆ (QEMU mồ côi/lạ hoặc load 1 phút > ncpu); 2 = lỗi môi trường.
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
. "$HERE/qemu_guard.sh"
QG_DIR="${TMPDIR:-/tmp}"
QG_LOG="${KT78_INFRA_LOG:-}"
qg_init || exit 2
qg_infra "${1:-?}" "${2:-}" || exit 1
exit 0
