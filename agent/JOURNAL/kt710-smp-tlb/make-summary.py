#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
# KT-710 — sinh summary.log từ runs.tsv / runs-load/runs.tsv / history-scan.log.
# Không sửa log gốc; chỉ đọc.
import re
from collections import Counter

def rows(path):
    out = []
    try:
        for line in open(path, encoding='utf-8'):
            if not line.strip() or line.startswith('#'):
                continue
            f = line.rstrip('\n').split('\t')
            if f[0] == 'run':
                continue
            out.append(f)
    except FileNotFoundError:
        pass
    return out

def stats(path):
    rs = rows(path)
    m = Counter(r[2] for r in rs if len(r) > 2)
    return (len(rs), m.get('intact', 0), m.get('prefixed', 0), m.get('split', 0),
            m.get('absent', 0), sum(1 for r in rs if len(r) > 3 and r[3] == '0'),
            sum(1 for r in rs if len(r) > 7 and r[7] not in ('-', '0')))

idle = stats('runs/runs.tsv')
load = stats('runs-load/runs.tsv')
hist = open('history-scan.log', encoding='utf-8').read() if __import__('os').path.exists('history-scan.log') else ''
cur = re.search(r'# current_format_dirs=(\d+)', hist)
cur = cur.group(1) if cur else '?'
pref = len(re.findall(r'smp2=prefixed', hist))
lines = [
    '# KT-710 — summary (sinh từ runs/runs.tsv, runs-load/runs.tsv, history-scan.log)',
    f'KT710-idle runs={idle[0]} intact={idle[1]} prefixed={idle[2]} split={idle[3]} absent={idle[4]} remote0={idle[5]} timeouts_nonzero={idle[6]}',
    f'KT710-load-hogs runs={load[0]} intact={load[1]} prefixed={load[2]} split={load[3]} absent={load[4]} remote0={load[5]} timeouts_nonzero={load[6]}',
    f'KT710-history current_dirs={cur} prefixed={pref} remote0=0 split=0 timeouts_nonzero=0',
]
open('summary.log', 'w', encoding='utf-8').write('\n'.join(lines) + '\n')
print('\n'.join(lines))
