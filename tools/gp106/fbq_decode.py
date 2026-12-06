#!/usr/bin/env python3
"""Decode stock PMU FBQ command posts from a GP106 mmiotrace (trace arm).

Keeps a byte image of every BAR3 write, and on each write to a PMU command-queue head register
(BAR0 0x10a4a0 / 0x10a4a4) dumps the element the new head value just published:
element = base(queue) + ((head - 1) % 16) * 0x800. Queue bases are given on the command line
(found by inspection: the 0x10a4a4 queue's element 0 is at BAR3 0x7010012200).

usage: fbq_decode.py TRACE BAR0_PHYS QBASE_A4 [QBASE_A0]
"""
import sys

trace, bar0, qa4 = sys.argv[1], int(sys.argv[2], 16), int(sys.argv[3], 16)
qa0 = int(sys.argv[4], 16) if len(sys.argv) > 4 else None
heads = {bar0 + 0x10a4a4: ("Q4", qa4), bar0 + 0x10a4a0: ("Q0", qa0)}
mem = {}
phase = "-"
for line in open(trace, errors="replace"):
    f = line.split()
    if not f:
        continue
    if f[0] == "MARK":
        phase = f[-1]
        continue
    if f[0] != "W":
        continue
    width, ts, addr, val = int(f[1]), f[2], int(f[4], 16), int(f[5], 16)
    if addr in heads:
        name, base = heads[addr]
        if base is None:
            print(f"{ts} [{phase}] {name} post head={val} (base unknown)")
            continue
        k = (val - 1) % 16
        e = base + k * 0x800
        hdr = bytes(mem.get(e + 8 + i, 0) for i in range(8))
        unit, size, ctrl, seq = hdr[0], hdr[1], hdr[2], hdr[3]
        body = bytes(mem.get(e + 8 + i, 0) for i in range(max(size, 8)))
        pre = bytes(mem.get(e + i, 0) for i in range(8))
        total = pre[4] | (pre[5] << 8)
        payload = bytes(mem.get(e + 0x14 + i, 0) for i in range(max(0, min(total, 0x800) - 0x14)))
        print(f"{ts} [{phase}] {name} post head={val} elem={k} unit=0x{unit:02x} seq={seq} "
              f"total=0x{total:x} hdr={body.hex()} payload={payload.hex()}")
        continue
    for i in range(width):
        mem[addr + i] = (val >> (8 * i)) & 0xff
