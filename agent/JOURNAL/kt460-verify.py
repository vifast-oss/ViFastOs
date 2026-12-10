#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""KT-683 (D2-340, nợ bằng chứng audit P2-8) — bộ kiểm **độc lập** cho log boot ipc2c.

Đọc một tệp log boot x86_64 (đã lưu nguyên văn trong
``agent/JOURNAL/kt460-evidence.log``), tự parse các dòng ``# ipc2c: …`` và
``ok 47 - …`` rồi khẳng định lại sáu điều kiện của brief KT-683 **chỉ từ
log**, không đọc kernel, không đọc số cũ trong QUEUE/commit:

1. ``cr3_a != cr3_b`` trên dòng ``# ipc2c: done`` (sau KT-678 hai giá trị này
   là CR3 đọc từ phần cứng quanh ``mov cr3``);
2. ``pa_diff=1`` (cùng VA ``same_va`` nhưng PA khác nhau trên hai bảng);
3. ``frames_before == frames_after`` (pha ipc2c không rò frame arena);
4. ``cap_xfer=1`` (cap Endpoint thật qua receive window);
5. mọi dòng ``# ipc2c: neg cap`` có ``slot_empty=1`` (ô bị từ chối thật sự
   rỗng trong CSpace của client, đọc lại từ ``Machine`` phía kernel);
6. mọi dòng ``# ipc2c: switch`` có ``cr3`` (gốc định ghi) == ``cr3_b`` ==
   ``cr3_read`` (đọc lại từ phần cứng sau ``mov cr3``, khuôn dòng 1068
   ``ipc2c.rs``), hai CR3 thuộc tập {``cr3_a``, ``cr3_b``} của dòng
   ``done``, và dòng ``done`` có ``cr3_read_ok=1`` (mọi lần ghi CR3 đều
   đọc lại khớp).

Thêm các chốt phụ để log bị sửa một số là ĐỎ: đúng một dòng ``done``, đúng
một dòng ``ok 47 - umode: ipc2c 2 procs cr3 + call/recv/reply`` nguyên văn,
``ok=1``/``cr3_diff=1``/``cr3_read_ok=1``, ``done.switches`` **khớp đúng**
số dòng ``switch`` thật (và ``>=3``; thiếu/không phải số ⇒ FAIL) với các
số ``i`` tăng dần ``1..N``, đúng **hai** dòng ``neg cap`` với
``neg_cap_slots`` trong ``done`` khớp đúng thứ tự hai ô,
và không có dòng ``# ipc2c: cr3 fail``. ``--self-test`` còn chạy
mutation-test: sửa **từng** trường bắt buộc trên bản sao log tổng hợp
(``cr3_a``, ``cr3_b``, ``cr3_read``, ``pa_a``/``pa_b``,
``frames_before``/``frames_after``, ``cap_xfer``, ``slot_empty``,
``neg_cap_slots``, ``switches``) và đòi script ĐỎ đúng lý do trên từng
trường.

Dùng:
    python3.12 agent/JOURNAL/kt460-verify.py <log>
    python3.12 agent/JOURNAL/kt460-verify.py --self-test   # log tổng hợp, không QEMU

Mã kết thúc: 0 = mọi khẳng định xanh; 1 = có khẳng định đỏ;
2 = dùng sai / thiếu dòng bắt buộc trong log.
"""

import contextlib
import hashlib
import io
import re
import sys

DONE_PREFIX = "# ipc2c: done "
NEG_PREFIX = "# ipc2c: neg cap "
SWITCH_PREFIX = "# ipc2c: switch "
OK47 = "ok 47 - umode: ipc2c 2 procs cr3 + call/recv/reply"


def parse_kv(line):
    """Tách các cặp ``k=v`` trong một dòng log thành dict (giữ nguyên văn giá trị)."""
    out = {}
    for tok in line.split():
        if "=" in tok:
            k, v = tok.split("=", 1)
            out[k] = v
    return out


def hex_or_int(v):
    """``0x…`` → int hệ 16; còn lại int hệ 10. Ném ValueError nếu không phải số."""
    v = v.strip()
    if v.lower().startswith("0x"):
        return int(v, 16)
    return int(v, 10)


class Report:
    def __init__(self):
        self.failures = []

    def check(self, name, cond, detail=""):
        mark = "PASS" if cond else "FAIL"
        suffix = f" ({detail})" if detail else ""
        print(f"{mark} {name}{suffix}")
        if not cond:
            self.failures.append(name)
        return cond


def verify_lines(lines, source_name):
    rep = Report()
    done = [ln for ln in lines if ln.startswith(DONE_PREFIX)]
    neg = [ln for ln in lines if ln.startswith(NEG_PREFIX)]
    switches = [ln for ln in lines if ln.startswith(SWITCH_PREFIX)]
    ok47 = [ln for ln in lines if ln.strip() == OK47]
    cr3_fail = [ln for ln in lines if ln.startswith("# ipc2c: cr3 fail")]
    not_ok = [ln for ln in lines if ln.startswith("not ok ")]

    print(f"# kt460-verify: source={source_name}")
    print(
        f"# found done={len(done)} neg_cap={len(neg)} switch={len(switches)} "
        f"ok47={len(ok47)} cr3_fail={len(cr3_fail)} not_ok={len(not_ok)}"
    )
    if not done:
        print("FAIL missing '# ipc2c: done' line (log không phải boot ipc2c hoàn chỉnh)")
        return 2
    if len(done) != 1:
        rep.check("done exactly once", False, f"count={len(done)}")
        print("# kt460-verify: summary FAIL (done not exactly once)")
        return 1

    d = parse_kv(done[0])
    print(f"# done fields: {done[0].strip()}")

    def need_int(key):
        v = d.get(key)
        if v is None:
            return None
        try:
            return hex_or_int(v)
        except ValueError:
            return None

    cr3_a = need_int("cr3_a")
    cr3_b = need_int("cr3_b")
    pa_a = need_int("pa_a")
    pa_b = need_int("pa_b")
    frames_before = need_int("frames_before")
    frames_after = need_int("frames_after")

    # 1. cr3_a != cr3_b (cả hai khác 0)
    rep.check(
        "cr3_a != cr3_b",
        cr3_a is not None and cr3_b is not None and cr3_a != 0 and cr3_b != 0 and cr3_a != cr3_b,
        f"cr3_a={d.get('cr3_a')} cr3_b={d.get('cr3_b')}",
    )
    # 2. pa_diff=1 và pa_a != pa_b
    rep.check(
        "pa_diff=1",
        d.get("pa_diff") == "1" and pa_a is not None and pa_b is not None and pa_a != pa_b and pa_a != 0 and pa_b != 0,
        f"pa_a={d.get('pa_a')} pa_b={d.get('pa_b')} pa_diff={d.get('pa_diff')}",
    )
    # 3. frames_before == frames_after
    rep.check(
        "frames_before == frames_after",
        frames_before is not None and frames_before == frames_after,
        f"frames_before={d.get('frames_before')} frames_after={d.get('frames_after')}",
    )
    # 4. cap_xfer=1
    rep.check("cap_xfer=1", d.get("cap_xfer") == "1", f"cap_xfer={d.get('cap_xfer')}")
    # 5. mọi neg cap có slot_empty=1 (KT-678: đúng 2 ô thật bị từ chối)
    neg_fields = [parse_kv(ln) for ln in neg]
    rep.check(
        "neg cap exactly 2",
        len(neg_fields) == 2,
        f"count={len(neg_fields)}",
    )
    for i, f in enumerate(neg_fields):
        rep.check(
            f"slot_empty=1 (neg #{i + 1} slot={f.get('slot')})",
            f.get("slot_empty") == "1",
            f"slot_empty={f.get('slot_empty')}",
        )
    # neg_cap_slots trong done khớp thứ tự ô thật của các dòng neg (KT-678)
    neg_slots = [f.get("slot") for f in neg_fields]
    rep.check(
        "neg_cap_slots match neg lines",
        d.get("neg_cap_slots") is not None and d.get("neg_cap_slots") == ",".join(neg_slots),
        f"done={d.get('neg_cap_slots')} lines={','.join(neg_slots)}",
    )
    rep.check("neg_cap=1", d.get("neg_cap") == "1", f"neg_cap={d.get('neg_cap')}")
    rep.check(
        "neg slots distinct",
        len(set(neg_slots)) == len(neg_slots) and None not in neg_slots,
        f"slots={neg_slots}",
    )

    # 6. cr3_read khớp cr3_b trên từng dòng switch; done.switches phải khớp đúng số dòng thật
    rep.check("switch lines >= 3", len(switches) >= 3, f"count={len(switches)}")
    sw = need_int("switches")
    rep.check(
        "done switches == switch lines",
        sw is not None and sw == len(switches),
        f"switches={d.get('switches')} lines={len(switches)}",
    )
    done_roots = {cr3_a, cr3_b}
    for i, ln in enumerate(switches):
        f = parse_kv(ln)
        try:
            s_a = hex_or_int(f["cr3_a"])
            s_cr3 = hex_or_int(f["cr3"])
            s_b = hex_or_int(f["cr3_b"])
            s_read = hex_or_int(f["cr3_read"])
        except (KeyError, ValueError):
            rep.check(f"switch #{i + 1} parse", False, ln.strip())
            continue
        rep.check(
            f"switch #{i + 1} cr3_read == cr3_b",
            s_read == s_b,
            f"cr3_read={f.get('cr3_read')} cr3_b={f.get('cr3_b')}",
        )
        rep.check(
            f"switch #{i + 1} cr3 == cr3_b",
            s_cr3 == s_b,
            f"cr3={f.get('cr3')} cr3_b={f.get('cr3_b')}",
        )
        rep.check(
            f"switch #{i + 1} cr3_a != cr3_b",
            s_a != s_b,
            f"cr3_a={f.get('cr3_a')} cr3_b={f.get('cr3_b')}",
        )
        rep.check(
            f"switch #{i + 1} cr3_b in done roots",
            s_b in done_roots and s_a in done_roots,
            f"switch=({f.get('cr3_a')},{f.get('cr3_b')}) done=({d.get('cr3_a')},{d.get('cr3_b')})",
        )
        rep.check(
            f"switch #{i + 1} cr3_diff=1 ok=1",
            f.get("cr3_diff") == "1" and f.get("ok") == "1",
            f"cr3_diff={f.get('cr3_diff')} ok={f.get('ok')}",
        )
        try:
            s_i = hex_or_int(f["i"])
        except (KeyError, ValueError):
            s_i = None
        rep.check(
            f"switch #{i + 1} i sequential",
            s_i == i + 1,
            f"i={f.get('i')} expect={i + 1}",
        )

    # Chốt phụ
    rep.check("done ok=1", d.get("ok") == "1", f"ok={d.get('ok')}")
    rep.check("done cr3_diff=1", d.get("cr3_diff") == "1", f"cr3_diff={d.get('cr3_diff')}")
    rep.check("done switches>=3", sw is not None and sw >= 3, f"switches={d.get('switches')}")
    rep.check(
        "done cr3_switch_ok=1",
        d.get("cr3_switch_ok") == "1",
        f"cr3_switch_ok={d.get('cr3_switch_ok')}",
    )
    rep.check(
        "done cr3_read_ok=1",
        d.get("cr3_read_ok") == "1",
        f"cr3_read_ok={d.get('cr3_read_ok')}",
    )
    rep.check("no cr3 fail line", len(cr3_fail) == 0, f"count={len(cr3_fail)}")
    rep.check("ok 47 exactly once", len(ok47) == 1, f"count={len(ok47)}")
    rep.check("no 'not ok' line", len(not_ok) == 0, f"count={len(not_ok)}")

    if rep.failures:
        print(f"# kt460-verify: summary FAIL failures={len(rep.failures)}: {', '.join(rep.failures)}")
        return 1
    print("# kt460-verify: summary PASS (all assertions hold)")
    return 0


SYNTHETIC = [
    "# ipc2c: neg cap slot=6 cspace=46 slot_empty=1 err=InvalidCapability code=1 named=1 panic=0 ok=1",
    "# ipc2c: neg cap slot=7 cspace=46 slot_empty=1 err=InvalidCapability code=1 named=1 panic=0 ok=1",
    "# ipc2c: switch i=1 from=a to=b tcb=48 cr3_a=0x214000 cr3=0x21d000 cr3_b=0x21d000 cr3_read=0x21d000 cr3_diff=1 ok=1",
    "# ipc2c: switch i=2 from=b to=a tcb=47 cr3_a=0x21d000 cr3=0x214000 cr3_b=0x214000 cr3_read=0x214000 cr3_diff=1 ok=1",
    "# ipc2c: switch i=3 from=a to=b tcb=48 cr3_a=0x214000 cr3=0x21d000 cr3_b=0x21d000 cr3_read=0x21d000 cr3_diff=1 ok=1",
    (
        "# ipc2c: done procs=2 tcb_a=47 tcb_b=48 cspace_a=46 cspace_b=57 cs_distinct=1 ep=49 reply=50 "
        "same_va=0x70100000 pa_a=0x215000 pa_b=0x21e000 pa_diff=1 cr3_a=0x214000 cr3_b=0x21d000 "
        "cr3_diff=1 switches=3 switch_min=3 cr3_read_ok=1 cap_ep=1 cap_xfer=1 ipc_call=1 ipc_reply=1 "
        "reply_mr0=43 exit_a=43 exit_b=0 neg_cap=1 neg_cap_code=1 neg_cap_slots=6,7 cr3_switch_ok=1 "
        "neg_cross=1 cross_cr2=0x701fd000 cross_cs=0x23 cross_hits=1 canary_intact=1 tcbs_live=2 "
        "cr4_before=0x100e0 cr4_after=0x100e0 smep_smap_kept=1 frames_before=61 frames_after=61 "
        "frames_total=128 ok=1"
    ),
    "ok 47 - umode: ipc2c 2 procs cr3 + call/recv/reply",
]


def _set_field(lines, prefix, key, new_value, first_only=False):
    """Bản sao đã sửa **đúng một trường**: ``key=<cũ>`` → ``key=<new_value>`` trên các dòng
    bắt đầu bằng ``prefix`` (mặc định mọi dòng khớp; ``first_only`` ⇒ chỉ dòng đầu)."""
    out = []
    replaced = 0
    for ln in lines:
        if ln.startswith(prefix) and not (first_only and replaced):
            new_ln, n = re.subn(rf"\b{re.escape(key)}=\S+", f"{key}={new_value}", ln, count=1)
            if n:
                replaced += 1
                ln = new_ln
        out.append(ln)
    return out


# Mutation-test từng trường bắt buộc trên log tổng hợp (khuôn thật ipc2c.rs:1068/1159/1424):
# sửa riêng lẻ một trường ⇒ script phải ĐỎ **đúng lý do** của trường đó (rc=1 và có dòng
# `FAIL <expect>` nguyên văn). Bản nguyên phải XANH (rc=0).
MUTATIONS = [
    ("cr3_a", "done cr3_a=0x214000 -> 0x21d000 (=cr3_b)",
     lambda L: _set_field(L, DONE_PREFIX, "cr3_a", "0x21d000"), "cr3_a != cr3_b"),
    ("cr3_b", "done cr3_b=0x21d000 -> 0x214000 (=cr3_a)",
     lambda L: _set_field(L, DONE_PREFIX, "cr3_b", "0x214000"), "cr3_a != cr3_b"),
    ("cr3_read", "switch#1 cr3_read=0x21d000 -> 0x214000 (!=cr3_b)",
     lambda L: _set_field(L, SWITCH_PREFIX, "cr3_read", "0x214000", first_only=True),
     "switch #1 cr3_read == cr3_b"),
    ("pa_a", "done pa_a=0x215000 -> 0x21e000 (=pa_b)",
     lambda L: _set_field(L, DONE_PREFIX, "pa_a", "0x21e000"), "pa_diff=1"),
    ("pa_b", "done pa_b=0x21e000 -> 0x215000 (=pa_a)",
     lambda L: _set_field(L, DONE_PREFIX, "pa_b", "0x215000"), "pa_diff=1"),
    ("frames_before", "done frames_before=61 -> 62 (!=frames_after)",
     lambda L: _set_field(L, DONE_PREFIX, "frames_before", "62"),
     "frames_before == frames_after"),
    ("frames_after", "done frames_after=61 -> 60 (!=frames_before)",
     lambda L: _set_field(L, DONE_PREFIX, "frames_after", "60"),
     "frames_before == frames_after"),
    ("cap_xfer", "done cap_xfer=1 -> 0",
     lambda L: _set_field(L, DONE_PREFIX, "cap_xfer", "0"), "cap_xfer=1"),
    ("slot_empty", "neg#1 slot_empty=1 -> 0",
     lambda L: _set_field(L, NEG_PREFIX, "slot_empty", "0", first_only=True),
     "slot_empty=1"),
    ("neg_cap_slots", "done neg_cap_slots=6,7 -> 7,6 (đảo thứ tự)",
     lambda L: _set_field(L, DONE_PREFIX, "neg_cap_slots", "7,6"),
     "neg_cap_slots match neg lines"),
    ("switches", "done switches=3 -> 99 (!=3 dòng switch thật)",
     lambda L: _set_field(L, DONE_PREFIX, "switches", "99"),
     "done switches == switch lines"),
]


FENCE_OPEN = b"```text scope="


def integrity_errors(raw):
    """Kiểm ``sha256=``/``lines=`` ở header so với khối fence (byte-for-byte).

    Trả list mã lỗi (rỗng ⇔ khớp). Không có header ⇒ coi là log rời, bỏ qua ([]).
    """
    lines = raw.split(b"\n")
    sha = n = None
    for ln in lines[:80]:
        if ln.startswith(b"sha256="):
            sha = ln[len(b"sha256="):].decode("ascii", "replace").strip()
        elif ln.startswith(b"lines="):
            try:
                n = int(ln[len(b"lines="):])
            except ValueError:
                n = None
    if sha is None and n is None:
        return []
    start = None
    for i, ln in enumerate(lines):
        if ln.startswith(FENCE_OPEN):
            start = i + 1
            continue
        if start is not None and ln == b"```":
            block = b"\n".join(lines[start:i]) + b"\n"
            errs = []
            if sha is None or hashlib.sha256(block).hexdigest() != sha:
                errs.append("header sha256")
            if n is None or (i - start) != n:
                errs.append("header lines")
            return errs
    return ["fence"]


def _run_capture(lines, source_name):
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        rc = verify_lines(lines, source_name)
    return rc, buf.getvalue()


def self_test():
    print("# kt460-verify --self-test (synthetic lines, NOT QEMU evidence)")
    print("## synthetic intact -> expect PASS rc=0")
    rc_good, out_good = _run_capture(SYNTHETIC, "<synthetic-intact>")
    print(out_good, end="")
    print(f"# self-test intact rc={rc_good}")
    ok = rc_good == 0
    for label, desc, mutate, expect in MUTATIONS:
        print(f"## mutation {label}: {desc} -> expect FAIL rc=1 reason '{expect}'")
        rc, out = _run_capture(mutate(SYNTHETIC), f"<synthetic-mutated-{label}>")
        print(out, end="")
        reason_ok = f"FAIL {expect}" in out
        print(f"# mutation {label} rc={rc} reason_ok={reason_ok}")
        ok = ok and rc == 1 and reason_ok
    # integrity: sha256/lines ở header phải khớp khối fence (KT-683 vá P1-2/P2-10).
    def _ev(sha_hex, nlines, body):
        return (b"head=" + b"0" * 40 + b"\nsha256=" + sha_hex.encode()
                + b"\nlines=" + str(nlines).encode() + b"\n\n```text scope=x\n"
                + body + b"```\n")

    body = ("\n".join(SYNTHETIC) + "\n").encode()
    good = _ev(hashlib.sha256(body).hexdigest(), len(SYNTHETIC), body)
    bad_sha = _ev("0" * 64, len(SYNTHETIC), body)
    bad_lines = _ev(hashlib.sha256(body).hexdigest(), len(SYNTHETIC) + 1, body)
    bad_body = _ev(hashlib.sha256(body).hexdigest(), len(SYNTHETIC),
                   body.replace(b"frames_before=61", b"frames_before=62", 1))
    for label, raw, expect_err in (
        ("integrity-intact", good, []),
        ("integrity-sha", bad_sha, ["header sha256"]),
        ("integrity-lines", bad_lines, ["header lines"]),
        ("integrity-body", bad_body, ["header sha256"]),
    ):
        got = integrity_errors(raw)
        good_case = got == expect_err
        ok = ok and good_case
        print(f"# self-test {label}: errors={got} expect={expect_err} "
              f"-> {'OK' if good_case else 'FAIL'}")
    print(f"# kt460-verify --self-test summary {'PASS' if ok else 'FAIL'}")
    return 0 if ok else 1


def main(argv):
    if len(argv) == 2 and argv[1] == "--self-test":
        return self_test()
    if len(argv) != 2:
        print("usage: kt460-verify.py <boot-log> | --self-test", file=sys.stderr)
        return 2
    path = argv[1]
    try:
        raw = open(path, "rb").read()
        lines = raw.decode("utf-8", "replace").splitlines()
    except OSError as exc:
        print(f"kt460-verify: cannot read {path}: {exc}", file=sys.stderr)
        return 2
    errs = integrity_errors(raw)
    if errs:
        for e in errs:
            print(f"FAIL {e}")
        print(f"# kt460-verify: summary FAIL integrity={','.join(errs)}")
        return 1
    return verify_lines(lines, path)


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
