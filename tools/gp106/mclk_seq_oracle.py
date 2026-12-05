#!/usr/bin/env python3
"""Offline 580 binder, WRITE_REG and source-selection checks, not a reclock oracle."""
import argparse
import json
from pathlib import Path
import struct

from clock_perf_hal_diff import CHIPS, bind_power_classes, o


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true', required=True)
    parser.parse_args()
    root = Path(__file__).resolve().parents[2]
    report = json.loads((root / 'reports/gv100-engine-hal-bindings.json').read_text())
    slots = {
        '0x140': '_nv020152rm', '0x240': '_nv020819rm', '0x248': '_nv020825rm',
        '0x250': '_nv020817rm', '0x258': '_nv020814rm', '0x2a0': '_nv020830rm',
    }
    for chip in (0x1e, 0x20):
        name, boot0, boot42 = CHIPS[chip]
        o.TEMPLATE = o.build_template(chip, boot0, boot42)
        o.reset(dict(registers={}, registry={}, sizes={}))
        o.install(o.by_name['_nv049765rm'], lambda _: 0, replace=True)
        bindings, _ = bind_power_classes(report)
        observed = {slot: bindings['ClockManager'].get(slot) for slot in slots}
        print(name, observed, flush=True)
        assert observed == slots

    seq, objseq, buf = (o.allocate(0x200) for _ in range(3))
    o.wq(seq + 0x8, objseq)
    o.wd(seq + 0x3c, 1)  # building
    o.wq(seq + 0x10, buf)
    o.wq(seq + 0x40, buf + 4)
    o.wq(seq + 0x48, buf + 0x200)
    o.wq(seq + 0x50, buf)
    o.cpu.mem_write(buf, b'\x16\x00\x01\x00')  # preceding, non-WRITE_REG header
    o.call('_nv056272rm', seq, 0x132000, 0x89abcdef)
    assert o.q(seq + 0x40) == buf + 16
    assert bytes(o.cpu.mem_read(buf + 4, 12)).hex() == '2100030000201300efcdab89'
    o.call('_nv056272rm', seq, 0x132004, 0x01234567)
    assert o.q(seq + 0x40) == buf + 24
    assert bytes(o.cpu.mem_read(buf + 4, 20)).hex() == '2100050000201300efcdab890420130067452301'
    print('OK: clock slots and WRITE_REG header/pair coalescing')

    saved = o.allocate(4)
    for mode, first, final in [(0, 0x1120, 0x1120), (1, 0x1121, 0x1121), (2, 0x1122, 0x0022)]:
        # Synthetic prior mux, not a measured board register. Reset the builder cursor.
        o.wd(saved, 0x1123)
        o.wq(seq + 0x40, buf + 4)
        o.wq(seq + 0x50, buf)
        o.call('_nv012781rm', seq, 1, saved, mode)
        words = struct.unpack('<5I', bytes(o.cpu.mem_read(buf + 4, 20)))
        assert words == (0x00050021, 0x1373f4, first, 0x1373f4, final), (mode, words)
        assert o.q(seq + 0x40) == buf + 24
        assert struct.unpack('<I', bytes(o.cpu.mem_read(saved, 4)))[0] == final
    print('OK: synthetic REFMPLL mux modes 0/1/2')


if __name__ == '__main__':
    main()
