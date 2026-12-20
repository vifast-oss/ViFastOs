#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-874`** (v0.1-19) — một lệnh chạy **workflow Agent** trên đường sản phẩm guest-direct bằng
# cách điều phối các harness QEMU **đã có** (không viết lại harness, không sửa harness, không dùng
# đường demo/host relay/console-parse làm sản phẩm). Mỗi harness tự dựng ảnh + tự dọn QEMU của nó.
#
# Các chặng (xem `--list`):
#   token           test/boot/kt865-auth.sh          mint/revoke/TTL token Local + audit chain + no-RNG
#   ws-auth         test/boot/guest-ws-direct.sh     WS `/ws` strict, Bearer/subprotocol, actor, lease, 503
#   roles           test/boot/desktop-actor-roles.sh Agent/Remote scope, Local preempt lease
#   app-demo        test/boot/kt872-sample-app.sh    app ngoài (`go`/`sleep`/relaunch/timeout) — WS Agent
#   textfield-ime   test/boot/kt880b-textfield.sh    IME native TextField trong cây (Telex/VNI/Off)
#   audit           test/boot/kt866b-audit-head.sh   audit head/anchor/verifier (`audit-verify`), 2 boot
#
# **Chưa có log chạy toàn bộ script** trong KT-874/KT-875 — mới kiểm `bash -n` (lead chưa cung cấp
# log E2E toàn bộ). Các chặng lẻ đã chạy xanh riêng: token 15/15, ws-auth 12/12, roles 6/6,
# app-demo 35/35 (--fault 31/31; đo lại merge cycle5 `028cc157e`), textfield-ime 14/14, audit 34/34
# — nguồn: các journal trong `agent/JOURNAL/kt865*-2026122*`, `kt872-sample-app-20261220.md`,
# `kt880b-textfield-web-20261220.md`, `kt866b-audit-head-20261220.md`. Xem
# `docs/guides/workflow-agent.md` §3; số cổng cuối chờ lead điền ở `docs/releases/v0.1.0.md` §8.
#
# Dùng:
#   bash tools/workflow-agent-demo.sh [--only <tên>] [--logdir <dir>] [--list]
#   bash tools/workflow-agent-demo.sh --only app-demo --logdir /tmp/kt874
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
LOGDIR="${KT874_LOGDIR:-${TMPDIR:-/tmp}/kt874-agent-workflow}"
ONLY=""
LIST_ONLY=0

# thứ tự chạy: tên|harness (tương đối ROOT)
STEPS=(
  "token|test/boot/kt865-auth.sh"
  "ws-auth|test/boot/guest-ws-direct.sh"
  "roles|test/boot/desktop-actor-roles.sh"
  "app-demo|test/boot/kt872-sample-app.sh"
  "textfield-ime|test/boot/kt880b-textfield.sh"
  "audit|test/boot/kt866b-audit-head.sh"
)

usage() {
  cat <<'EOF'
workflow-agent-demo.sh — điều phối harness QEMU của workflow Agent (guest-direct, token Local).

  --only <tên[,tên…]>   chỉ chạy các chặng này (mặc định: tất cả)
  --logdir <dir>        thư mục log (mặc định $KT874_LOGDIR hoặc $TMPDIR/kt874-agent-workflow)
  --list                in danh sách chặng rồi thoát
  -h | --help           trợ giúp

Chặng: token, ws-auth, roles, app-demo, textfield-ime, audit.
Lưu ý: mỗi chặng tự build ảnh/harness (cần Rust/QEMU/OpenSBI/Node ≥ 22) và tự dọn QEMU của nó;
script này KHÔNG sửa harness, KHÔNG dùng đường demo/relay/console-parse, KHÔNG thêm bước T2.
EOF
}

while [ $# -gt 0 ]; do
  case "$1" in
    --only)
      [ $# -ge 2 ] || { echo "workflow-agent-demo.sh: --only cần tên" >&2; exit 2; }
      ONLY="$2"
      shift 2
      ;;
    --logdir)
      [ $# -ge 2 ] || { echo "workflow-agent-demo.sh: --logdir cần thư mục" >&2; exit 2; }
      LOGDIR="$2"
      shift 2
      ;;
    --list) LIST_ONLY=1; shift ;;
    -h | --help) usage; exit 0 ;;
    *) echo "workflow-agent-demo.sh: tham số lạ: $1" >&2; usage >&2; exit 2 ;;
  esac
done

selected() { # <tên>
  [ -z "$ONLY" ] && return 0
  case ",$ONLY," in
    *",$1,"*) return 0 ;;
    *) return 1 ;;
  esac
}

if [ "$LIST_ONLY" = 1 ]; then
  for entry in "${STEPS[@]}"; do
    name="${entry%%|*}"
    harness="${entry#*|}"
    printf '%-14s %s\n' "$name" "$harness"
  done
  exit 0
fi

command -v qemu-system-riscv64 >/dev/null 2>&1 ||
  { echo "workflow-agent-demo.sh: cần qemu-system-riscv64 trong PATH" >&2; exit 1; }
command -v python3 >/dev/null 2>&1 ||
  { echo "workflow-agent-demo.sh: cần python3 trong PATH" >&2; exit 1; }
command -v node >/dev/null 2>&1 ||
  { echo "workflow-agent-demo.sh: cần node (≥ 22, WebSocket toàn cục) trong PATH" >&2; exit 1; }

# Kiểm tên --only hợp lệ trước khi chạy bất cứ thứ gì.
if [ -n "$ONLY" ]; then
  IFS=',' read -r -a want <<<"$ONLY"
  for w in "${want[@]}"; do
    found=0
    for entry in "${STEPS[@]}"; do
      [ "${entry%%|*}" = "$w" ] && { found=1; break; }
    done
    [ "$found" = 1 ] || {
      echo "workflow-agent-demo.sh: chặng lạ: $w (xem --list)" >&2
      exit 2
    }
  done
fi

mkdir -p "$LOGDIR"
SUMMARY="$LOGDIR/summary.txt"
: >"$SUMMARY"
FAILS=0
RAN=0

echo "# workflow-agent-demo: root=$ROOT logdir=$LOGDIR"
echo "# chỉ điều phối harness QEMU sẵn có; chưa có log chạy toàn bộ script (KT-874/875) — xem docs/guides/workflow-agent.md §3."
for entry in "${STEPS[@]}"; do
  name="${entry%%|*}"
  harness="${entry#*|}"
  selected "$name" || continue
  RAN=$((RAN + 1))
  log="$LOGDIR/$name.log"
  echo "# --- [$name] bash $harness"
  set +e
  (cd "$ROOT" && bash "$harness") >"$log" 2>&1
  rc=$?
  set -e
  ok="$(grep -cE '^ok [0-9]+' "$log" 2>/dev/null || true)"
  notok="$(grep -cE '^not ok [0-9]+' "$log" 2>/dev/null || true)"
  status="PASS"
  [ "$rc" = 0 ] || { status="FAIL"; FAILS=$((FAILS + 1)); }
  printf '%-14s %-4s rc=%-3s ok=%-3s not_ok=%-3s log=%s\n' "$name" "$status" "$rc" "$ok" "$notok" "$log" | tee -a "$SUMMARY"
  if [ "$rc" != 0 ]; then
    echo "# [$name] đỏ — xem $log (không retry tự động; T-INFRA theo D2-07)" >&2
    echo "# [$name] phân loại đỏ theo log; KHÔNG sửa harness/ngưỡng để xanh." >&2
  fi
done

echo "# workflow-agent-demo: chạy $RAN chặng, đỏ $FAILS; tổng hợp $SUMMARY"
[ "$RAN" -gt 0 ] || { echo "workflow-agent-demo.sh: không có chặng nào được chọn" >&2; exit 2; }
[ "$FAILS" = 0 ]
