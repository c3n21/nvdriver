#!/usr/bin/env python3
"""Offline GP106 PMGR evidence: 580 BIT pointers and two RPC wrappers.

Run from the root with NV_RS_580_BINARY and NV_RS_GP106_VBIOS set:
  nix develop ./reports/gp106/devshell -c python3 tools/gp106/pmgr_power_oracle.py

The dispatcher is stubbed at entry. This does not execute PMU firmware,
validate a monitor-only load sequence, or model stock's other status path.
"""

import os
from pathlib import Path
import struct
import sys

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_RCX, UC_X86_REG_RDX

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import check_gpu_memory_placement_binary as h  # noqa: E402


def check_rpc(gpu):
    pmgr = h.allocate(0x3000)
    pmu = h.allocate(0x1000)
    dst = h.allocate(0x280, 0xA5)
    reply = bytes(i % 251 for i in range(0x280))
    h.wq(gpu + 0x2120, pmu)
    h.wb(pmgr + 0x5A0, 1)
    h.wb(pmu + 0x850, 1)
    seen = []

    def on_rpc(uc, _pc, _size, _data):
        payload = uc.reg_read(UC_X86_REG_RDX)
        size = uc.reg_read(UC_X86_REG_RCX)
        seen.append((size, bytes(uc.mem_read(payload, 20))))
        if size == 0x294:
            uc.mem_write(payload + 0x14, reply)
        h.leave(0)

    addr = h.by_name['_nv052461rm']
    hook = h.cpu.hook_add(UC_HOOK_CODE, on_rpc, begin=addr, end=addr)
    try:
        # Equal (zero) group counts and a synthetic patch mask. Policy state is absent.
        h.wq(pmgr + 0x5B0, h.allocate(0x10))
        h.wd(pmgr + 0x29C8, 0x1234)
        assert h.call('_nv051627rm', gpu, pmgr) == 0
        assert h.cpu.mem_read(pmgr + 0x5A1, 1) == b'\x01'
        assert h.call('_nv051622rm', gpu, pmgr, 0xCDB, dst) == 0
        assert h.cpu.mem_read(dst, len(reply)) == reply
    finally:
        h.cpu.hook_del(hook)
    assert seen == [
        (0x14, b'\x00\x18\x02\x00' + bytes(12) + struct.pack('<I', 0x1234)),
        (0x294, b'\x00\x18\x08\x00' + bytes(12) + struct.pack('<I', 0xCDB)),
    ]
    for size, head in seen:
        print(f'{size:#x}: {head.hex(" ")}')
    print('0x280 reply bytes copied exactly; PMGR_LOAD success set Pmgr+0x5a1')


def check_bit(gpu, rom):
    bit = rom.index(b'\xff\xb8BIT\x00')
    assert rom[bit + 8:bit + 10] == bytes((12, 6))
    tokens = range(bit + 12, bit + 12 + rom[bit + 10] * 6, 6)
    p = next(rom[i:i + 6] for i in tokens if rom[i] == ord('P'))
    assert p[1] == 2
    # The real token descriptor and contents, with unrelated BIT tokens hidden.
    fixture = bytearray(rom)
    fixture[bit + 10] = 1
    fixture[bit + 12:bit + 18] = p
    bios = h.allocate(0x2000)
    image = h.allocate(len(fixture))
    h.cpu.mem_write(image, bytes(fixture))
    h.wq(bios + 0x2E8, image)
    h.wd(bios + 0x2F0, len(fixture))
    h.wq(gpu + 0x20C8, bios)
    h.wq(h.GPU + 0x20C8, bios)  # Fixture cast returns the harness GPU.
    assert h.call('_nv037435rm', gpu, bios, bit) == 0
    token = int.from_bytes(p[4:6], 'little')
    for name, slot, off, raw, header in (
        ('_nv060083rm', 0x3FC, 0x28, 0x1C03D, '20 08 15 07'),
        ('_nv060081rm', 0x400, 0x2C, 0x1C42B, '30 25 2e 14'),
        ('_nv060084rm', 0x410, 0x3C, 0x1C0D8, '20 06 16 14'),
    ):
        assert h.d(bios + slot) == struct.unpack_from('<I', rom, token + off)[0] == raw
        h.wd(bios + 0x124C, 0x11000)
        h.wd(bios + 0x1250, 0xF000)
        out = h.allocate(4)
        assert h.call(name, bios, out) == 0
        physical = h.d(out)
        assert physical == raw + 0x11000
        assert rom[physical:physical + 4] == bytes.fromhex(header)
        print(f'{name}: P+{off:#04x} -> {raw:#x} -> {physical:#x} ({header})')


def main():
    image = os.environ.get('NV_RS_GP106_VBIOS')
    if not image:
        sys.exit('set NV_RS_GP106_VBIOS to the captured GP106 board image')
    h.TEMPLATE = h.build_template(0x20, 0x136000A1, 0x136A1000)
    h.reset(dict(registers={}, registry={}, sizes={}))
    gpu = h.allocate(0x2300)
    check_rpc(gpu)
    check_bit(gpu, Path(image).read_bytes())


if __name__ == '__main__':
    main()
