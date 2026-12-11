#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
# KT-710 — tổng hợp runs.tsv (không sửa log). In một dòng summary cho report.
import sys
from collections import Counter

def read(path):
    rows = []
    for line in open(path, encoding='utf-8'):
        if not line.strip() or line.startswith('#'):
            continue
        f = line.rstrip('\n').split('\t')
        if f[0] == 'run':
            continue
        rows.append(f)
    return rows

def summary(tag, path):
    rows = read(path)
    n = len(rows)
    modes = Counter(r[2] for r in rows if len(r) > 2)
    remote0 = sum(1 for r in rows if len(r) > 3 and r[3] == '0')
    timeouts = sum(1 for r in rows if len(r) > 7 and r[7] not in ('-', '0'))
    badhalt = sum(1 for r in rows if len(r) > 9 and r[9] != '1')
    panic = sum(1 for r in rows if len(r) > 10 and r[10] == '1')
    dur = [int(r[1]) for r in rows if len(r) > 1 and r[1].isdigit()]
    intacts = modes.get('intact', 0)
    pref = modes.get('prefixed', 0)
    split = modes.get('split', 0)
    absent = modes.get('absent', 0)
    extra = ''
    if dur:
        extra = f' ms_min={min(dur)} ms_max={max(dur)}'
    print(f'KT710-{tag} runs={n} intact={intacts} prefixed={pref} split={split} absent={absent} '
          f'remote0={remote0} timeouts_nonzero={timeouts} badhalt={badhalt} panic={panic}{extra}')

if __name__ == '__main__':
    for arg in sys.argv[1:]:
        tag, _, path = arg.partition('=')
        summary(tag, path)
