#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
# KT-710 — quét các thư mục artifact `kt473c-product-smp.*` từng chạy trên máy này,
# phân loại dòng `# tlb: remote=` của smp2/smp4 (đúng neo đầu dòng / có tiền tố / không khớp).
# Chỉ đọc; không sửa /var/folders. Đường dẫn glob có thể truyền qua argv[1].
import glob, os, re, sys
pat = sys.argv[1] if len(sys.argv) > 1 else '/var/folders/*/*/T/v2run.*/kt473c-product-smp.*'
rx = re.compile(r'# tlb: remote=(\d+) shootdowns=(\d+) targets=(\d+) tlb_shootdown_acks=(\d+) timeouts=(\d+) busy=(\d+)')
dirs = sorted(d for d in glob.glob(pat) if os.path.isdir(d))
print(f'# dirs={len(dirs)}')
cur = 0
for d in dirs:
    p1 = os.path.join(d, 'smp1.log')
    if not os.path.exists(p1):
        continue
    t1 = open(p1, 'rb').read().decode('utf-8', 'replace')
    if '# tlb: remote=' not in t1:
        continue
    cur += 1
    out = []
    for smp in ('2', '4'):
        p = os.path.join(d, f'smp{smp}.log')
        if not os.path.exists(p):
            continue
        t = open(p, 'rb').read().decode('utf-8', 'replace')
        bol = [m for m in rx.finditer(t) if t.rfind('\n', 0, m.start()) + 1 == m.start()]
        any_ = list(rx.finditer(t))
        if bol:
            mode = 'intact'
        elif any_:
            mode = 'prefixed'
        elif '# tlb' in t and 'remote=' in t:
            mode = 'split'
        else:
            mode = 'absent'
        vals = (bol or any_)
        v = vals[-1].groups() if vals else ('-',) * 6
        out.append(f'smp{smp}={mode} remote={v[0]} shootdowns={v[1]} targets={v[2]} acks={v[3]} timeouts={v[4]}')
    print(f'{os.path.basename(d)}: ' + '; '.join(out))
print(f'# current_format_dirs={cur}')
