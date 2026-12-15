#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-739n`** (`D2-371` G1/G2) — chạy **thật**: QEMU (ảnh `product-shell`) mở serial TCP, `vifast-uigw hub`
# nối vào, bơm `ps` định kỳ, rồi client `agent` đọc cây ngữ nghĩa mà **browser** cũng thấy.
#
# Vì sao bài này quan trọng: trước đó G1 chỉ được chứng minh bằng **phát lại log** (`--from-log`) và test
# in-process. Bài này khép vòng: kernel → shell U-mode → khung `Snapshot` (hex) → bridge → gateway →
# WebSocket → client, **không** sửa một dòng `kernel/` hay `spec/` nào.
#
# Dùng:
#   bash tools/uigw-live.sh                     # dùng ảnh đã build trong kernel/target
#   bash tools/uigw-live.sh --build             # build lại ảnh `--features product-shell` trước
#   bash tools/uigw-live.sh --seconds 12 --two-tabs   # kiểm 2 tab + audit trên guest thật
#   bash tools/uigw-live.sh --fs --build              # ảnh product-fs ⇒ thêm cửa sổ Files (guest) từ `ls`
#   bash tools/uigw-live.sh --g4                      # agent gửi dồn ⇒ bị hạn mức chặn + audit ghi `rejected`
#   bash tools/uigw-live.sh --g3                      # tab mất mạng rồi nối lại bằng `last_seq` ⇒ chỉ nhận delta
#   bash tools/uigw-live.sh --fs-sync                 # KT-741: 2 client đồng bộ Files(guest) + reconnect last_seq
#   bash tools/uigw-live.sh --g4b                     # phá huỷ cần Local duyệt: agent xin vé, local duyệt
#   bash tools/uigw-live.sh --render /tmp/ui.svg      # G5: renderer native (SVG) từ **cây thật**
#   bash tools/uigw-live.sh --g3b                     # tab vắng đủ lâu (log trượt cửa sổ) ⇒ nối lại nhận Snapshot
#   bash tools/uigw-live.sh --g4c                     # scope: remote bị chặn ghi, local ghi được
#   bash tools/uigw-live.sh --all --seconds 10        # TOÀN BỘ bằng chứng trong một lần boot (bàn giao)
#   bash tools/uigw-live.sh --seconds 12 --keep-log /tmp/uigw-live.log
#
# Yêu cầu: `qemu-system-riscv64`, OpenSBI fw_dynamic, `target/debug/vifast-uigw` (hoặc `--bin`).
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
IMG="${ROOT}/kernel/target/riscv64gc-unknown-none-elf/release/vifast-kbin-riscv64"
BIN="${ROOT}/target/debug/vifast-uigw"
SBI="${OPENSBI:-/opt/homebrew/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin}"
PORT="${PORT:-47811}"
SECONDS_RUN=8
BUILD=0
TWO_TABS=0
ALL=0
FS=0
G4=0
G3=0
G3B=0
G4C=0
G4B=0
FS_SYNC=0
RENDER_OUT=""
KEEP_LOG=""

while [ $# -gt 0 ]; do
    case "$1" in
        --build) BUILD=1; shift ;;
        --two-tabs) TWO_TABS=1; shift ;;
        --all) ALL=1; shift ;;
        --fs) FS=1; shift ;;
        --g4) G4=1; shift ;;
        --g3) G3=1; shift ;;
        --g3b) G3B=1; shift ;;
        --g4c) G4C=1; shift ;;
        --g4b) G4B=1; shift ;;
        --fs-sync) FS_SYNC=1; shift ;;
        --render) RENDER_OUT="${2:?}"; shift 2 ;;
        --seconds) SECONDS_RUN="${2:-8}"; shift 2 ;;
        --port) PORT="${2:-47811}"; shift 2 ;;
        --image) IMG="${2:?}"; shift 2 ;;
        --bin) BIN="${2:?}"; shift 2 ;;
        --keep-log) KEEP_LOG="${2:?}"; shift 2 ;;
        -h | --help)
            /usr/bin/sed -n '2,18p' "$0"
            exit 0
            ;;
        *)
            echo "uigw-live: tham số lạ: $1" >&2
            exit 2
            ;;
    esac
done

# `--all`: một lần boot chạy **toàn bộ** bằng chứng (dùng cho bàn giao).
if [ "$ALL" = 1 ]; then
    FS=1
    TWO_TABS=1
    G3=1
    G3B=1
    G4=1
    G4B=1
    G4C=1
    FS_SYNC=1
    [ -n "$RENDER_OUT" ] || RENDER_OUT="/tmp/uigw-all.png"
    [ "$SECONDS_RUN" = 8 ] && SECONDS_RUN=10
fi

# `cargo` có thể không nằm trong PATH khi script chạy từ cron/agent khác.
if ! command -v cargo >/dev/null 2>&1; then
    [ -d "$HOME/.cargo/bin" ] && PATH="$HOME/.cargo/bin:$PATH"
    export PATH
fi

[ -f "$SBI" ] || {
    echo "uigw-live: không thấy OpenSBI ($SBI) — đặt OPENSBI=…" >&2
    exit 2
}
command -v qemu-system-riscv64 >/dev/null 2>&1 || {
    echo "uigw-live: thiếu qemu-system-riscv64" >&2
    exit 2
}

FEAT="product-shell"
[ "$FS" = 1 ] && FEAT="product-fs"
if [ "$BUILD" = 1 ]; then
    echo "# live: build ảnh $FEAT …"
    ( cd "$ROOT/kernel" &&
        CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/kernel/target}" cargo build --release \
            -p vifast-kbin-riscv64 --target riscv64gc-unknown-none-elf --features "$FEAT" ) ||
        {
            echo "uigw-live: build ảnh FAIL (cargo trong PATH=$(command -v cargo || echo 'không có'))" >&2
            exit 1
        }
fi
[ -f "$IMG" ] || {
    echo "uigw-live: không thấy ảnh $IMG (chạy với --build)" >&2
    exit 2
}
[ -x "$BIN" ] || {
    echo "uigw-live: không thấy $BIN (cargo build -p vifast-uigw)" >&2
    exit 2
}

TMP="$(mktemp -d "${TMPDIR:-/tmp}/uigw-live.XXXXXX")" || exit 1
QEMU_PID=""
HUB_PID=""
cleanup() {
    # Chỉ giết tiến trình **do script này** tạo (luật QEMU §9: cấm pkill toàn cục).
    [ -n "$HUB_PID" ] && kill "$HUB_PID" 2>/dev/null
    [ -n "$QEMU_PID" ] && kill "$QEMU_PID" 2>/dev/null
    wait 2>/dev/null
    if [ -n "$KEEP_LOG" ] && [ -f "$TMP/console.log" ]; then
        cp "$TMP/console.log" "$KEEP_LOG" 2>/dev/null
    fi
    rm -rf "$TMP"
}
trap cleanup EXIT INT TERM

dd if=/dev/zero of="$TMP/disk.img" bs=1024 count=4096 >/dev/null 2>&1 || exit 1
if [ "$FS" = 1 ]; then
    TD="${CARGO_TARGET_DIR:-$ROOT/kernel/target}"
    FSUTIL="$TD/release/vifast-fsutil"
    if [ ! -x "$FSUTIL" ]; then
        echo "# live: build vifast-fsutil (host) …"
        ( cd "$ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil ) >"$TMP/fsutil.log" 2>&1 || {
            echo "uigw-live: build vifast-fsutil FAIL (xem $TMP/fsutil.log)" >&2
            exit 1
        }
    fi
    "$FSUTIL" mkfs "$TMP/disk.img" >/dev/null || {
        echo "uigw-live: mkfs đĩa FAIL" >&2
        exit 1
    }
    ELF_DIR="$TD/riscv64gc-unknown-none-elf/release/user-elfs"
    if [ -f "$ELF_DIR/hello.elf" ]; then
        "$FSUTIL" put-file "$TMP/disk.img" /hello.elf "$ELF_DIR/hello.elf" >/dev/null || {
            echo "uigw-live: put-file /hello.elf FAIL" >&2
            exit 1
        }
        echo "# live: đĩa có /hello.elf (để \`ls\` trả về tệp thật)"
    fi
    echo "# live: đĩa đã format bằng vifast-fsutil"
fi

qemu-system-riscv64 -machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$IMG" -display none \
    -serial "tcp:127.0.0.1:${PORT},server=on,wait=off" -cpu rv64 -m 128M -smp 1 -no-reboot \
    -drive "file=$TMP/disk.img,if=none,id=d0,format=raw" -device virtio-blk-pci,drive=d0 \
    >"$TMP/qemu.log" 2>&1 &
QEMU_PID=$!
echo "# live: qemu pid=$QEMU_PID ảnh=$(basename "$IMG") port=$PORT"

# Chờ QEMU mở cổng serial rồi mới cho hub nối (nếu nối sớm, `connect` bị từ chối).
tries=0
while [ "$tries" -lt 100 ]; do
    if (exec 3<>"/dev/tcp/127.0.0.1/${PORT}") 2>/dev/null; then
        exec 3>&-
        break
    fi
    sleep 0.1
    tries=$((tries + 1))
done

HUB_EXTRA=()
[ "$FS" = 1 ] && HUB_EXTRA=(--ls-every-ms 2500)
# **KT-821**: harness này kiểm G4b/G4c trên tệp demo `README.txt`/`notes.txt` ⇒ xin workspace demo
# tường minh (`hub --serial` mặc định là `LiveGuestWorkspace` sạch của OS thật).
"$BIN" hub --bind 127.0.0.1:0 --serial "tcp:127.0.0.1:${PORT}" --ps-cmd 'ps\n' --ps-every-ms 1500 \
    ${HUB_EXTRA[@]+"${HUB_EXTRA[@]}"} --demo-workspace --log "$TMP/console.log" --root 'ViFastOs Live' >"$TMP/hub.out" 2>"$TMP/hub.err" &
HUB_PID=$!
tries=0
while [ "$tries" -lt 100 ]; do
    grep -q 'listening on http://' "$TMP/hub.out" 2>/dev/null && break
    sleep 0.1
    tries=$((tries + 1))
done
ADDR="$(sed -n 's/^vifast-uigw hub listening on http:\/\///p' "$TMP/hub.out" | head -1)"
[ -n "$ADDR" ] || {
    echo "uigw-live: hub không in địa chỉ" >&2
    sed -n '1,20p' "$TMP/hub.err" >&2
    exit 1
}
echo "# live: hub=$ADDR console=tcp:127.0.0.1:$PORT"

# Chờ dòng `shell>` đầu tiên (U-mode đã lên), rồi để `--ps-cmd` chạy vài nhịp.
tries=0
while [ "$tries" -lt 300 ]; do
    grep -q 'shell>' "$TMP/console.log" 2>/dev/null && break
    sleep 0.1
    tries=$((tries + 1))
done
sleep "$SECONDS_RUN"

echo "--- cây ngữ nghĩa (đúng dữ liệu browser thấy) ---"
"$BIN" agent --addr "$ADDR" --role local --tree | head -30 || true
if [ "$FS" = 1 ]; then
    echo "--- Files (guest) từ \`ls\` thật ---"
    grep -ao '# shell: ls n=[0-9]* path=[^ ]*' "$TMP/console.log" | head -2 || true
    "$BIN" agent --addr "$ADDR" --role local --tree | grep -E 'Files \(guest\)|ListItem' | head -6 || true

    # G2: xoá tệp **qua lệnh shell thật** rồi kiểm lại bằng `ls` (không phải chỉ ảnh chụp một chiều).
    echo "--- G2: xoá tệp trên guest thật ---"
    "$BIN" agent --addr "$ADDR" --role local --cmd 'rm /hello.elf' >"$TMP/rm.out" 2>&1 || true
    # Chờ tối đa 20 s cho **guest** xác nhận rồi tới nhịp `ls` kế tiếp (hub chỉ gửi khi thấy `shell>`).
    n=0
    while [ "$n" -lt 100 ]; do
        grep -aq '# shell: ls n=0 path=/' "$TMP/console.log" && break
        sleep 0.2
        n=$((n + 1))
    done
    if grep -aq '# shell: rm path=/hello.elf ok' "$TMP/console.log"; then
        echo "# live: rm trên guest = ok"
    else
        echo "uigw-live: guest không xác nhận rm /hello.elf" >&2
        exit 1
    fi
    if grep -aq '# shell: ls n=0 path=/' "$TMP/console.log"; then
        echo "# live: ls sau khi xoá = n=0 ⇒ Files (guest) rỗng theo dữ liệu mới"
    else
        echo "uigw-live: ls chưa cập nhật sau khi xoá" >&2
        exit 1
    fi
fi
echo "--- bằng chứng máy đọc được ---"
grep -ao 'pid=[0-9]* state=[A-Za-z]*' "$TMP/console.log" | head -5 || true
grep -ao '# shell: ps-frame n=[0-9]* bytes=[0-9]*' "$TMP/console.log" | head -3 || true
sed -n '1,6p' "$TMP/hub.out" | sed -n 's/^\(# hub: .*\)$/\1/p' || true

echo "--- G3: hai tab trên guest thật ---"
if [ "$TWO_TABS" = 1 ]; then
    # Tab A (local, có quyền ghi) gõ một lệnh; tab B (remote, chỉ đọc) phải thấy **cùng** nội dung.
    "$BIN" agent --addr "$ADDR" --role local --cmd 'echo live-a' >"$TMP/tabA-cmd.out" 2>&1 || true
    sed -n '1,3p' "$TMP/tabA-cmd.out" | sed 's/^/# tabA-cmd: /'
    # Chờ có bằng chứng `echo live-a` (guest đang bận poll ⇒ có thể trễ vài giây, không phải mất lệnh).
    n=0
    while [ "$n" -lt 20 ]; do
        "$BIN" agent --addr "$ADDR" --role local --tree >"$TMP/tabA.tree" 2>&1 || true
        grep -q 'live-a' "$TMP/tabA.tree" 2>/dev/null && break
        sleep 0.5
        n=$((n + 1))
    done
    "$BIN" agent --addr "$ADDR" --role remote --id 2 --tree >"$TMP/tabB.tree" 2>&1 || true
    a_has=0
    b_has=0
    [ -f "$TMP/tabA.tree" ] && { a_has=$(grep -c 'live-a' "$TMP/tabA.tree" || true); b_has=$(grep -c 'live-a' "$TMP/tabB.tree" || true); }
    pids_a=$({ grep -c 'pid=[0-9]* state=' "$TMP/tabA.tree" || true; })
    pids_b=$({ grep -c 'pid=[0-9]* state=' "$TMP/tabB.tree" || true; })
    echo "# live: tabA live-a=$a_has pid=$pids_a | tabB live-a=$b_has pid=$pids_b"
    # Kiểm toán qua HTTP (cùng dữ liệu agent thấy).
    AUDIT="$(curl -s "http://$ADDR/audit" 2>/dev/null || true)"
    echo "$AUDIT" | head -2
    if [ "$a_has" -gt 0 ] && [ "$b_has" -gt 0 ]; then
        echo "# live: hai tab cùng thấy lệnh vừa gõ trên guest thật"
    else
        echo "uigw-live: hai tab KHÔNG cùng thấy nội dung" >&2
        exit 1
    fi
    case "$AUDIT" in
        *'"outcome":"allowed"'*) echo "# live: audit allowed=1" ;;
        *) echo "uigw-live: audit thiếu bản ghi allowed" >&2; exit 1 ;;
    esac
fi

if [ "$FS_SYNC" = 1 ]; then
    echo "--- KT-741: 2 client đồng bộ Files(guest) + reconnect last_seq trên guest thật ---"
    "$BIN" agent --addr "$ADDR" --role local --fs-sync-test 2>&1 |
        tee "$TMP/fs-sync.out" | grep -E '^# fs-sync:' || true
    if grep -q '^# fs-sync: OK' "$TMP/fs-sync.out" &&
        grep -q 'resume_delta=1' "$TMP/fs-sync.out" &&
        grep -q 'snapshot=0' "$TMP/fs-sync.out"; then
        echo "# live: KT-741 OK — 2 client đồng bộ danh sách tệp + nối lại last_seq (delta, không Snapshot)"
    else
        echo "uigw-live: fs-sync thất bại" >&2
        exit 1
    fi
fi

if [ "$G3" = 1 ]; then
    echo "--- G3: mất mạng rồi nối lại bằng last_seq (chỉ delta) ---"
    "$BIN" agent --addr "$ADDR" --role local --resume-test --cmd 'echo gap-live' 2>&1 | tee "$TMP/resume.out" | grep -E '^# resume:' || true
    LINE="$(grep -E '^# resume:' "$TMP/resume.out" | head -1 || true)"
    if echo "$LINE" | grep -q 'text_ok=1' && echo "$LINE" | grep -q 'snapshot=0'; then
        echo "# live: nối lại nhận delta, KHÔNG nhận Snapshot ($LINE)"
    else
        echo "uigw-live: resume sai kỳ vọng: $LINE" >&2
        exit 1
    fi
fi

if [ "$G4B" = 1 ]; then
    echo "--- G4: hành động phá huỷ cần Local xác nhận ---"
    "$BIN" agent --addr "$ADDR" --role agent --id 8 --delete 'README.txt' 2>&1 |
        tee "$TMP/del.out" | grep -E '^# delete:' || true
    TICKET="$(sed -n 's/^# delete: ticket=\([0-9]*\).*/\1/p' "$TMP/del.out" | head -1)"
    if [ -z "$TICKET" ]; then
        echo "uigw-live: agent không xin được vé xác nhận" >&2
        exit 1
    fi
    "$BIN" agent --addr "$ADDR" --role local --confirm "$TICKET" 2>&1 |
        tee "$TMP/confirm.out" | grep -E '^# confirm:' || true
    sleep 1
    if "$BIN" agent --addr "$ADDR" --role local --tree | grep -q 'README.txt'; then
        echo "uigw-live: duyệt rồi mà README.txt vẫn còn" >&2
        exit 1
    fi
    echo "# live: duyệt xong README.txt đã bị xoá"
    AUDITB="$(curl -s "http://$ADDR/audit" 2>/dev/null || true)"
    if echo "$AUDITB" | grep -q '"outcome":"confirmed:'; then
        echo "# live: audit ghi confirmed=1"
    else
        echo "uigw-live: audit thiếu bản ghi confirmed" >&2
        exit 1
    fi
fi

if [ "$G4C" = 1 ]; then
    echo "--- G4c: scope — remote chỉ đọc, local ghi được ---"
    "$BIN" agent --addr "$ADDR" --role remote --id 9 --try-write 2>&1 |
        tee "$TMP/remote.out" | grep -E '^# write:' || true
    if grep -Eq 'outcome=(forbidden|no-lease)' "$TMP/remote.out" &&
        ! grep -q 'lease=ok' "$TMP/remote.out"; then
        echo "# live: remote bị chặn đúng (không có quyền ghi)"
    else
        echo "uigw-live: remote ghi được — luật scope sai" >&2
        exit 1
    fi
    "$BIN" agent --addr "$ADDR" --role local --try-write 2>&1 |
        tee "$TMP/local.out" | grep -E '^# write:' || true
    if ! grep -q 'lease=ok outcome=ok' "$TMP/local.out"; then
        echo "uigw-live: local bị chặn — luật scope sai" >&2
        exit 1
    fi
    if "$BIN" agent --addr "$ADDR" --role local --tree | grep -q 'notes.txt'; then
        echo "uigw-live: local ghi mà notes.txt vẫn còn" >&2
        exit 1
    fi
    echo "# live: local ghi được ⇒ notes.txt đã xoá"
fi

if [ "$G3B" = 1 ]; then
    echo "--- G3b: tab vắng đủ lâu ⇒ last_seq rơi khỏi cửa sổ ⇒ Snapshot ---"
    "$BIN" agent --addr "$ADDR" --role local --resume-test --overflow 300 \
        --cmd 'echo resume-after-overflow' 2>&1 | tee "$TMP/g3b.out" | grep -E '^# resume:' || true
    if grep -q 'snapshot_seen=[1-9]' "$TMP/g3b.out"; then
        echo "# live: nối lại sau khi log trượt ⇒ nhận Snapshot, cây dựng lại đúng"
    else
        echo "uigw-live: overflow mà không thấy Snapshot — luật last_seq sai" >&2
        exit 1
    fi
fi

if [ "$G4" = 1 ]; then
    echo "--- G4: agent gửi dồn, scope hạn mức phải chặn ---"
    "$BIN" agent --addr "$ADDR" --role agent --id 7 --spam 35 2>&1 | tee "$TMP/spam.out" | grep -E '^# spam:' || true
    SPAM="$(grep -o 'rejected=[0-9]*' "$TMP/spam.out" | head -1 || true)"
    REJ="${SPAM#rejected=}"
    if [ "${REJ:-0}" -gt 0 ]; then
        echo "# live: scope chặn $REJ hành động vượt hạn mức"
    else
        echo "uigw-live: agent không bị chặn (hạn mức chưa hoạt động?)" >&2
        exit 1
    fi
    AUDIT4="$(curl -s "http://$ADDR/audit" 2>/dev/null || true)"
    if echo "$AUDIT4" | grep -q '"outcome":"rejected:'; then
        echo "# live: audit ghi rejected=1"
    else
        echo "uigw-live: audit thiếu bản ghi rejected" >&2
        exit 1
    fi
fi

if [ -n "$RENDER_OUT" ]; then
    echo "--- G5: renderer native (SVG) từ cây thật ---"
    "$BIN" render --addr "$ADDR" --role local --out "$RENDER_OUT" --title 'ViFastOs live' || {
        echo "uigw-live: render lỗi" >&2
        exit 1
    }
    ok=0
    case "$RENDER_OUT" in
        *.png)
            [ -s "$RENDER_OUT" ] && head -c 8 "$RENDER_OUT" | od -An -tx1 | tr -d ' \n' | grep -qi '^89504e470d0a1a0a$' && ok=1
            ;;
        *)
            [ -s "$RENDER_OUT" ] && grep -q '<svg' "$RENDER_OUT" && ok=1
            ;;
    esac
    if [ "$ok" = 1 ]; then
        echo "# live: render ok $(wc -c <"$RENDER_OUT" | tr -d ' ') B ⇒ $RENDER_OUT"
    else
        echo "uigw-live: tệp SVG rỗng/không hợp lệ" >&2
        exit 1
    fi
fi

if grep -aq 'pid=[0-9]* state=' "$TMP/console.log"; then
    echo "# live: OK — shell thật trả về danh sách tiến trình, khung Snapshot đi qua bridge"
    exit 0
fi
echo "uigw-live: KHÔNG thấy dữ liệu tiến trình trên console" >&2
exit 1
