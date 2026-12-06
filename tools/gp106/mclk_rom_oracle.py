#!/usr/bin/env python3
"""Run the 580 GP106 MCLK table readers offline (not the switch builder).

Set NV_RS_580_BINARY, NV_RS_GP106_VBIOS, and NV_RS_GP106_TRACE to the
stock object, full board PROM and capture-1 mmiotrace.txt, respectively.
"""

import os
from pathlib import Path
import struct
import sys

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import UC_X86_REG_RDI, UC_X86_REG_RDX, UC_X86_REG_RIP, UC_X86_REG_RSP

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import check_gpu_memory_placement_binary as h  # noqa: E402


def trace_registers(path):
    # Stable read-only inputs, not values recovered from the SEQ scripts.
    offsets = (0x1078, 0x10ebb0, 0x2243c, 0x21c14, 0x21c1c, 0x9a0590, 0x137f20, 0x137f24, 0x137f28)
    wanted = {f'{0x81000000 + off:#x}'.encode(): off for off in offsets}
    registers = {}
    with path.open('rb') as trace:
        for line in trace:
            if not line.startswith(b'R 4 '):
                continue
            fields = line.split()
            if fields[4] in wanted:
                offset, value = wanted[fields[4]], int(fields[5], 16)
                assert registers.setdefault(offset, value) == value, hex(offset)
    assert set(registers) == set(wanted.values())
    return registers


def prepare_bios(rom):
    bit = rom.index(b'\xff\xb8BIT\x00')
    header, stride, count = rom[bit + 8:bit + 11]
    assert (header, stride) == (12, 6)
    start = bit + header
    tokens = [rom[i:i + stride] for i in range(start, start + count * stride, stride)
              if rom[i] in b'MP']
    assert sorted(t[0] for t in tokens) == [ord('M'), ord('P')]
    assert all(t[1] == 2 for t in tokens)
    # Narrow the BIT dispatch to the two relevant tokens, leaving table bytes intact.
    fixture = bytearray(rom)
    fixture[bit + 10] = len(tokens)
    fixture[start:start + len(tokens) * stride] = b''.join(tokens)
    image = h.allocate(len(rom))
    h.cpu.mem_write(image, bytes(fixture))
    bios = h.allocate(0x2000)
    h.call('_nv006018rm', bios, h.CHIP, h.RM)
    h.wq(bios + 0x2e8, image)
    h.wd(bios + 0x2f0, len(fixture))
    h.wq(h.GPU + 0x20c8, bios)
    assert h.call('_nv037435rm', h.GPU, bios, bit) == 0
    # Prior board PROM fixture (M6B1); image admission flag as in _nv060116rm.
    h.wd(bios + 0x124c, 0x11000)
    h.wd(bios + 0x1250, 0xf000)
    h.wb(bios + 0x2e7, 1)
    return bios


def main():
    rom = Path(os.environ['NV_RS_GP106_VBIOS']).read_bytes()
    registers = trace_registers(Path(os.environ['NV_RS_GP106_TRACE']))
    h.TEMPLATE = h.build_template(0x20, 0x136000a1, 0x136a1000)
    h.reset(dict(registers=registers, registry={}, sizes={}))
    bios = prepare_bios(rom)
    clock = construct_clock_manager()
    out = h.allocate(4)
    tables = {}
    for getter, slot in (('_nv060069rm', 0x3b4), ('_nv060038rm', 0x3f4), ('_nv060042rm', 0x3f0),
                         ('_nv060039rm', 0x3e0), ('_nv060041rm', 0x3e4), ('_nv060040rm', 0x3e8)):
        assert h.call(getter, bios, out) == 0, getter
        tables[slot] = h.d(out)
        print(f'{getter}: OBJVBIOS+{slot:#x} -> ROM {tables[slot]:#x}')
    hdr = h.allocate(0x40)
    assert h.call('_nv013082rm', bios, hdr, out) == 0
    version, header, entry, count, subentry, subcount = struct.unpack('<6I', h.cpu.mem_read(hdr, 24))
    assert (version, header, entry, count, subentry, subcount) == (0x11, 0x1a, 0x14, 11, 0xa, 6)
    print(f'Memory Clock v{version:02x}: {count} rows, {subcount} subrows per row')

    records = h.allocate(0xe0)
    timing = tables[0x3f0]
    assert tuple(rom[timing:timing + 4]) == (0x20, 6, 0x40, 12)
    for index in range(12):
        assert h.call('_nv000298rm', bios, h.GPU, index, records) == 0, index
    print('Memory Timing: stock _nv000298rm parsed all 12 v2.0 rows')
    assert h.function_at(h.q(bios + 0x160)) == '_nv060177rm'
    strap = h.call('_nv000354rm', h.GPU, 5, 0, 0)
    assert isinstance(strap, int) and strap == registers[0x10ebb0] & 0x1f
    print(f'GP106 raw memory strap {strap}, from captured read through stock HAL')
    fuse = h.allocate(0x1000)
    h.call('_nv005974rm', fuse, h.CHIP, h.RM)
    assert h.function_at(h.q(fuse + 0x118)) == '_nv029004rm'
    h.wq(h.GPU + 0x1e78, fuse)
    h.wq(h.GPU + 0x1e70, h.allocate(0x200))  # No virtual fuse override in this fixture.
    assert h.call(h.q(h.GPU + 0x3a0), h.GPU) == 0x7
    assert h.call('_nv000299rm', h.GPU, h.MEMSYS + 0x8a78) == 0
    assert (h.d(h.MEMSYS + 0x8a80), h.d(h.MEMSYS + 0x8a84)) == (1, 0)
    print('Stock FBP mask 0x7; ROM topology count/index 1/0')
    assert h.function_at(h.q(h.MEMSYS + 0x888)) == '_nv045288rm'
    h.call(h.q(h.MEMSYS + 0x888), h.GPU, h.MEMSYS)
    assert h.call('_nv045275rm', h.GPU, h.MEMSYS) == 0
    assert h.d(h.MEMSYS + 0x4384) == 8
    print('Stock DRAM type 8 selects ClockManager+0x258 in phase 6')
    check_clock_rows(count, tables[0x3f0])
    check_training_init(clock)
    probe_clock_preload(clock)


def construct_clock_manager():
    def cast(args):
        # Same object-graph shim as the shared harness, with the two real
        # selector owners for the class constructor instead of the GPU base.
        owner = {'_nv002957rm': h.CHIP, '_nv003247rm': h.RM}
        return next((ptr for name, ptr in owner.items() if args[1] == h.by_name[name]), args[0])

    h.install(h.by_name['_nv005245rm'], cast, replace=True)
    result = h.allocate(8)
    assert h.call('_nv006448rm', result, h.GPU, 1) == 0
    clock = h.q(result)
    h.wq(h.GPU + 0x2058, clock)
    assert h.function_at(h.q(clock + 0x258)) == '_nv020814rm'
    # The EngState-derived vtable resolves the construction callback.
    init = h.q(h.q(clock + 8) + 0xd8)
    assert h.function_at(init) == '_nv020141rm'
    assert h.call(init, h.GPU, clock) == 0
    sub = h.call('_nv029329rm', h.q(clock + 0x800), 0x100)
    assert sub and (h.d(sub + 0x63c), h.d(sub + 0x640)) == (0, 0x20)
    assert 'r:1078:0' in h.state['events']
    load = h.q(h.q(clock) + 0x108)
    assert h.function_at(load) == '_nv021154rm'
    print('Constructed GP106 ClockManager; subobject +0x63c=0, +0x640=0x20')
    return clock


def check_training_init(clock):
    assert h.q(h.GPU + 0x2058) == clock
    # The round-2 parser exercised the ROM reader separately. This time the
    # real boot training initializer invokes it and writes the lifecycle pair.
    assert h.d(h.MEMSYS + 0x8aa8) == 0
    h.call('_nv045419rm', h.GPU, h.MEMSYS)
    state = (h.d(h.MEMSYS + 0x8aa8), h.d(h.MEMSYS + 0x8aac))
    assert state == (2, 1), state
    assert h.d(h.MEMSYS + 0x16c0) == 1_150_000
    h.call('_nv045419rm', h.GPU, h.MEMSYS)
    assert (h.d(h.MEMSYS + 0x8aa8), h.d(h.MEMSYS + 0x8aac)) == (2, 1)
    print('Boot training initializer populated (2, 1); a repeated call did not reset the lifecycle')


def probe_clock_preload(clock):
    assert h.call('_nv006625rm', h.GPU + 0x1f78, h.GPU, 1) == 0
    bus = h.q(h.GPU + 0x1f78)
    assert h.function_at(h.q(bus + 0x2c0)) == '_nv018499rm'
    assert h.q(h.GPU + 0x4118) == 0  # No OS callback dispatcher in this fixture.
    stopped = False

    def stop_at_callback_registration(cpu, _addr, _size, _data):
        nonlocal stopped
        caller = h.q(cpu.reg_read(UC_X86_REG_RSP)) - h.BASES['.text']
        assert caller == 0x193266, hex(caller)
        assert cpu.reg_read(UC_X86_REG_RDI) == 0
        stopped = True
        cpu.reg_write(UC_X86_REG_RIP, h.STOP)
        cpu.emu_stop()

    boundary = h.by_name['_nv052999rm']
    hook = h.cpu.hook_add(UC_HOOK_CODE, stop_at_callback_registration, begin=boundary, end=boundary)
    h.cpu.ctl_flush_tb()
    try:
        h.call('_nv021153rm', h.GPU, clock)
    finally:
        h.cpu.hook_del(hook)
    assert stopped
    print('Pre-load stopped at _nv019963rm:0x193261 (GPU+0x4118 callback dispatcher)')


def check_clock_rows(count, timing_base):
    rows = h.MEMSYS + 0x43a0
    row_size = 0xe0
    text = h.BASES['.text']
    timing_indices = []

    def record_timing_read(cpu, _addr, _size, _data):
        # _nv000298rm's v2.0 row read (not the header read).
        row_offset = cpu.reg_read(UC_X86_REG_RDX) - timing_base - 6
        index, remainder = divmod(row_offset, 0x40)
        assert index >= 0 and remainder == 0
        timing_indices.append(index)

    callsite = text + 0x2791e0
    hook = h.cpu.hook_add(UC_HOOK_CODE, record_timing_read, begin=callsite, end=callsite)
    h.cpu.ctl_flush_tb()
    try:
        for index in range(count):
            dst = rows + index * row_size
            status = h.call('_nv000234rm', h.GPU, index, 0, dst)
            assert status == (0 if index < 6 else 0xffff), (index, status)
    finally:
        h.cpu.hook_del(hook)
    assert timing_indices == list(range(6)), timing_indices
    # Hand off the dense bank as populated by _nv045883rm for topology 0.
    # This is lookup-only: stock postprocessing and per-transition state are absent.
    h.wd(h.MEMSYS + 0x4394, len(timing_indices))
    for test_khz, expected_row in ((405_000, 0), (810_000, 1), (3_802_000, 5), (4_004_000, 5)):
        ptr = h.call('_nv045096rm', h.MEMSYS, test_khz, 0)
        assert ptr == rows + expected_row * row_size
        print(f'Lookup {test_khz} kHz: clock row {expected_row}, timing row {timing_indices[expected_row]}')


if __name__ == '__main__':
    main()
