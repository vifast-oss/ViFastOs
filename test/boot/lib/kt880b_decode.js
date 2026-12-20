#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
// **`KT-880b`** — giải khung COBS trong serial log (Upsert/Snapshot → node `TextField`) bằng
// `web/proto.js` (cùng codec Web/Native), so giá trị node với kỳ vọng; **chỉ in số** (không in
// nội dung giá trị): `OK upserts=<n> len=<byte> expected_len=<byte>` hoặc `MISMATCH ...`.
// Dùng: node kt880b_decode.js <serial.log> <proto.js> <expected-text>
'use strict';
const fs = require('fs');
const path = require('path');
const serial = fs.readFileSync(process.argv[2]);
const P = require(path.resolve(process.argv[3]));
const expected = process.argv[4];

function cobsDecode(src) {
  const out = [];
  let i = 0;
  while (i < src.length) {
    const code = src[i++];
    if (code === 0) throw new Error('zero');
    for (let j = 1; j < code; j++) {
      if (i >= src.length) throw new Error('trunc');
      out.push(src[i++]);
    }
    if (code < 0xff && i < src.length) out.push(0);
  }
  return new Uint8Array(out);
}

let value = null;
let upserts = 0;
let frames = 0;
let bad = 0;
let start = 0;
for (let i = 0; i <= serial.length; i++) {
  if (i < serial.length && serial[i] !== 0) continue;
  if (i > start) {
    const chunk = serial.subarray(start, i);
    try {
      const payload = cobsDecode(chunk);
      const ev = P.decodeEvent(payload);
      frames++;
      if (ev.kind === 'Snapshot') {
        for (const n of ev.nodes) {
          if (n.role === 'TextField' && n.value && n.value.kind === 'Text') value = n.value.value;
        }
      } else if (ev.kind === 'Upsert') {
        if (ev.node.role === 'TextField') {
          upserts++;
          if (ev.node.value && ev.node.value.kind === 'Text') value = ev.node.value.value;
        }
      }
    } catch (_) {
      bad++;
    }
  }
  start = i + 1;
}
const got = value === null ? '' : value;
const gotLen = Buffer.byteLength(got, 'utf8');
const expLen = Buffer.byteLength(expected, 'utf8');
if (got === expected) {
  console.log(`OK upserts=${upserts} len=${gotLen} expected_len=${expLen} frames=${frames} ignored=${bad}`);
} else {
  console.log(`MISMATCH upserts=${upserts} len=${gotLen} expected_len=${expLen} frames=${frames}`);
  process.exit(1);
}
