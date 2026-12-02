#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-421c`** (`D2-271` mục 3) — runner ảnh test virtio-net **đã nghỉ hưu**.
#
# Vì sao: `KT-421c` xoá sạch driver kernel (`plat-{a64,rv,x64}/src/virtio_net.rs`,
# `plat-{a64,rv}/src/tcp.rs`, `kbin-riscv64/src/net_svc.rs`) cùng hai ảnh `ktest-net`/
# `ktest-netsrv`. Đường mạng nay là **driver + ngăn xếp + `socket.vidl` ở U-mode**
# (`v2/user/netsrv/`, `v2/user/programs/netsrv_qemu.rs`) và bằng chứng sống của nó nằm ở
# `v2/test/boot/product-riscv64.sh` (DHCP/ifconfig/ping/ICMP+TCP/serve thật trên ảnh sản phẩm).
#
# Tệp này giữ lại **chỉ** để hai làn `step_net_red`/`step_net_run` của `v2/bin/lib/gate.sh`
# không gãy; chúng thuộc `v2/bin/**` (không phải phạm vi `KT-421c`). Khi Lead gỡ hai làn đó,
# xoá luôn tệp này. Cho tới lúc đó: **bỏ qua có tuyên bố**, không giả xanh một phép đo nào —
# bằng chứng mạng thật do `product-riscv64.sh` giữ, và cổng vẫn chạy nó.
set -euo pipefail

echo "# net.sh: BỎ QUA (KT-421c) — ảnh ktest-net/ktest-netsrv đã xoá; bằng chứng mạng ở product-riscv64.sh"
echo "# net.sh: Lead cần gỡ step_net_red/step_net_run khỏi v2/bin/lib/gate.sh (ngoài phạm vi KT-421c)"
exit 0
