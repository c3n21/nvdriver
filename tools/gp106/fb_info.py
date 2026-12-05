#!/usr/bin/env python3
"""GP106 FB_GET_INFO_V2 producers under the original instructions (Unicorn, no GPU).

Builds the GP106 (chip HAL 0x20) object template, binds OBJFUSE with `_nv005974rm`, and
executes the producers that `_nv041602rm` uses for indexes 0xb, 0xd, 0x1a, 0x22, with
register values supplied by the fixture. Prints the registers each one read and its
result; src/nvidia/src/rmapi/pascal_fb.rs must agree (see reports/gp106/m2-identity-rea.md).
"""
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import check_gpu_memory_placement_binary as o  # noqa: E402


class Registers(dict):
    """Unlisted registers read 0 (the LTC/FBPA side reads of _nv045274rm's state setup)."""

    def __missing__(self, offset):
        LOG.append((offset, 0))
        return 0


LOG, REGS = [], Registers()


def read(a):
    offset = a[3] & 0xffffffff
    value = REGS[offset]
    LOG.append((offset, value))
    return value


def prepare(registers):
    o.TEMPLATE = o.build_template(0x20, 0x136000a1, 0x136a1000)
    REGS.clear()
    REGS.update(registers)
    o.reset(dict(registers=REGS, registry={}, sizes={}))
    o.install(o.by_name['_nv053907rm'], read, replace=True)
    fuse = o.allocate(0x400)
    o.call('_nv005974rm', fuse, o.CHIP, o.RM)
    o.wq(o.GPU + 0x1e78, fuse)
    o.wq(o.GPU + 0x1e70, o.allocate(0x400))
    bus = o.allocate(0x1000)
    o.wq(o.GPU + 0x1f78, bus)
    o.wd(bus + 0x664, registers.get(0x22438, 0) & 0x1f)
    LOG.clear()


def main():
    base = {0x2243c: 6, 0x21c14: 0x38, 0x21c00: 0, 0x22438: 6, 0x21d38: 0x38,
            0x120074: 3, 0x12006c: 6, 0x9a0590: 4}
    for change in ({}, {0x21c14: 0x3c}, {0x2243c: 8, 0x21c14: 0xf0}, {0x21c00: 0xffffffff}):
        prepare({**base, **change})
        out = o.allocate(16)
        status = o.call('_nv044800rm', o.GPU, o.MEMSYS, out)
        print('BUS_WIDTH', {hex(k): hex(v) for k, v in change.items()}, status, o.d(out))
    prepare(base)
    out = o.allocate(16)
    print('FBP_MASK', o.call('_nv044886rm', o.GPU, o.MEMSYS, out), hex(o.d(out)),
          [hex(r) for r, _ in LOG])
    prepare(base)
    print('LTC_COUNT', o.call('_nv044754rm', o.GPU), [hex(r) for r, _ in LOG])
    types = []
    for mode in range(16):
        prepare({**base, 0x9a0590: mode})
        assert o.function_at(o.q(o.MEMSYS + 0x888)) == '_nv045288rm'
        o.call('_nv045288rm', o.GPU, o.MEMSYS)
        types.append(o.call('_nv045097rm', o.MEMSYS))
    print('RAM_TYPE by DDR mode', types)


if __name__ == '__main__':
    main()
