#!/usr/bin/env python3
"""Run 580 GP106 PMGR constructors, monitor SET and rich ioctl copyback offline.

Set NV_RS_580_BINARY and NV_RS_GP106_VBIOS; run in reports/gp106/devshell.
This fixture supplies PMU surface, command and I/O results, not firmware behavior.
See reports/gp106/m5b2-power-rea.md for boundary and initialization details.
"""

import hashlib
import os
from pathlib import Path
import struct
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import check_gpu_memory_placement_binary as h  # noqa: E402

CHANNEL_MASK = 0xCDB
CHANNELS = [i for i in range(32) if CHANNEL_MASK & (1 << i)]
SET_DIGESTS = {
    0x2A: '94ee4a713c5dc9ddb2e3b1080df7abfe9afe87dfdbc3b9a46b740a5e7a4a0014',
    0x27: '2f5a01fc8e98d19baf17313d4cfebc2cc8ade1ec12443c47104d798f7dbb008d',
    0x28: 'b45a2a7f5fa76907577d005fa1cb6c9813bf1fc90fdc3cf017d4a72b784d8892',
}


def pointer_return(name, value):
    addr = h.by_name[name]
    h.install(addr, lambda _args: value)
    return addr


def install_rom(gpu, rom):
    # Expose only the real BIT P descriptor, as in pmgr_power_oracle.py.
    bit = rom.index(b'\xff\xb8BIT\x00')
    assert rom[bit + 8:bit + 10] == bytes((12, 6))
    tokens = range(bit + 12, bit + 12 + rom[bit + 10] * 6, 6)
    p = next(rom[i:i + 6] for i in tokens if rom[i] == ord('P'))
    fixture = bytearray(rom)
    fixture[bit + 10] = 1
    fixture[bit + 12:bit + 18] = p
    bios = h.allocate(0x2000)
    image = h.allocate(len(fixture))
    h.cpu.mem_write(image, bytes(fixture))
    h.wq(bios + 0x2E8, image)
    h.wd(bios + 0x2F0, len(fixture))
    h.wd(bios + 0x124C, 0x11000)
    h.wd(bios + 0x1250, 0xF000)
    h.wq(gpu + 0x20C8, bios)
    assert h.call('_nv037435rm', gpu, bios, bit) == 0
    return bios


def construct_monitor(gpu, rom):
    bios = install_rom(gpu, rom)
    pmgr, pmu = h.allocate(0x4000), h.allocate(0x2000)
    h.wq(gpu + 0x22E8, pmgr)
    h.wq(gpu + 0x2120, pmu)
    h.call('_nv005997rm', pmgr + 0x118, h.CHIP, h.RM)
    h.call('_nv006028rm', pmgr, h.CHIP, 0)
    h.call('_nv005851rm', pmgr, h.RM, h.CHIP)
    h.call('_nv005852rm', pmu, h.RM, h.CHIP)
    h.call('_nv003365rm', pmu + 0xE8, h.CHIP, h.CHIP)
    h.call('_nv006035rm', pmu, h.CHIP, 0)
    props = h.q(pmu + 0x330)
    assert h.function_at(props) == '_nv052502rm'
    h.call(props, gpu, pmu)
    assert tuple(h.cpu.mem_read(pmu + i, 1)[0] for i in (0x7EF, 0x814, 0x836)) == (1, 0, 1)

    # Notifier registration/delivery is outside this constructor fixture. The
    # shared harness supplies allocations and board-independent OS services.
    pointer_return('_nv052999rm', 0)
    pointer_return('_nv053004rm', 0)
    h.wq(gpu + 0x20E8, h.allocate(0x1000))
    h.wq(gpu + 0x20D8, h.allocate(0x4000))  # dry GPIO fixture; no pins/routes installed
    bus = h.allocate(0x1000)
    h.wq(gpu + 0x2078, bus)
    h.wq(bus + 0x188, h.by_name['_nv051531rm'])  # optional hardware registration: 0x56
    dcb = h.allocate(0x3C)
    assert h.call('_nv000066rm', gpu, dcb, int.from_bytes(rom[0x36:0x38], 'little')) == 0
    extdev = h.d(dcb + 0x20)
    assert extdev == 0x557D
    # Primary/secondary route are fixture inputs; no I2C bus transactions.
    # Do not interpret _nv060134rm's RAX (its caller ignores it).
    h.call('_nv060134rm', bios, extdev, 0, 1)
    assert h.cpu.mem_read(pmgr + 0x2E0, 1) == b'\x01'
    for name in ('_nv051675rm', '_nv051664rm', '_nv051697rm'):
        assert h.call(name, gpu, pmgr) == 0, name
    assert h.cpu.mem_read(pmgr + 0xB30, 1) == b'\x00'
    group = pmgr + 0x890
    get = h.q(h.q(group + 0x20))
    monitor = h.call(get, group, 1)
    assert monitor == h.call(get, group, 0)
    slots = {off: h.function_at(h.q(monitor + off)) for off in (0x38, 0xF0, 0xF8, 0x100, 0x108, 0x110)}
    assert list(slots.values()) == [
        '_nv015433rm', '_nv053368rm', '_nv053371rm', '_nv053370rm', '_nv017936rm', '_nv053367rm',
    ]
    print(f'DCB external devices: {extdev:#x}; GP106 monitor methods: {slots}')
    for label, objgrp in (('I2C', pmgr + 0x2E0), ('sensors', h.q(pmgr + 0x590)),
                          ('channels', group), ('relationships', pmgr + 0xB38)):
        lookup = h.q(objgrp + 0x38)
        objects = [(i, h.call(lookup, objgrp, i)) for i in range(32)]
        print(f'{label} index/type:', [(i, h.cpu.mem_read(obj, 1).hex()) for i, obj in objects if obj])
    return pmgr, pmu, monitor


def readings(idx):
    return (10000 + idx, 1000 + idx, 12000000 + idx, 1050 + idx, 0)


def check_monitor(gpu, pmgr, pmu, monitor):
    # Model lookup of a PMU FB backing object and permit PMGR RPC dispatch.
    pmu_vtable, surfaces, pointers, backing = (h.allocate(n) for n in (0x418, 0x180, 8, 0x80))
    h.wq(pmu, pmu_vtable)
    h.wq(pmu_vtable + 0x410, pointer_return('_nv051502rm', surfaces))
    h.wq(surfaces + 0x38, pointer_return('_nv051503rm', backing))
    h.wq(surfaces + 8, pointers)
    h.wd(surfaces + 0x18, 1)
    h.wq(pointers, backing)
    h.wq(backing + 0x40, 1)
    permission, permission_vtable = h.allocate(8), h.allocate(0x80)
    h.wq(pmu + 0xB08, permission)
    h.wq(permission, permission_vtable)
    h.wq(permission_vtable + 0x78, h.by_name['_nv031395rm'])
    dispatcher, transport, transport_vtable = (h.allocate(n) for n in (0x220, 0x50, 0x38))
    h.wq(pmu + 0xF68, dispatcher)
    h.wq(dispatcher, transport_vtable)
    h.wq(dispatcher + 0x48, transport)
    h.wq(transport + 0x40, permission)
    h.wb(dispatcher + 0x50 + 0x18, 1)  # one PMGR function in this fixture
    h.wq(dispatcher + 0x78 + 8 * 0x18, h.allocate(0x68))
    i2c_group = pmgr + 0x2E0
    i2c = h.call(h.q(h.q(i2c_group + 0x20)), i2c_group, 1)
    sensors = h.call('_nv053435rm', h.q(pmgr + 0x590), 1)
    groups = ((i2c, 0x2A, 0x1B6E0, 0x210), (sensors, 0x27, 0x132B0, 0x7E20),
              (monitor, 0x28, 0x203B0, 0x3240))
    for group, _, _, size in groups:
        assert h.d(group + 0xB0) == size
        h.wq(group + 0xB8, h.allocate(size, 0xA5))
    assert h.d(monitor + 0xC8) == 0xE20
    h.wq(monitor + 0xD0, h.allocate(0xE20, 0xA5))
    events = []
    rpc_status = 0

    def dma(args):
        assert args[1] == backing
        off, size, read = args[2:5]
        events.append((off, size, read))
        if read:
            assert (off, size) == (0x38690, 0xE20)
            surface = h.q(monitor + 0xD0)
            for i in CHANNELS:
                h.cpu.mem_write(surface + 0x10 + 0x60 * i + 0x0C,
                                struct.pack('<10I', *(readings(i) * 2)))
        return 0

    def rpc(args):
        assert args[3] == 0x14
        data = bytes(h.cpu.mem_read(args[2], 0x14))
        assert data[:0x10] == b'\x00\x18\x00\x00\x1b' + bytes(11)
        events.append(('rpc', data[0x10], data[0x11]))
        return rpc_status

    timer = 'os_get_monotonic_time_ns_hr'
    h.HANDLERS[timer] = lambda _args: 0
    h.install(h.externals[timer], h.HANDLERS[timer])
    h.install(h.by_name['_nv052565rm'], dma)
    transport_stub = h.by_name['_nv051950rm']
    h.wq(transport_vtable + 0x30, transport_stub)
    h.install(transport_stub, rpc)
    h.wb(pmgr + 0x5A0, 1)  # command-path precondition; no load experiment
    # Independent serializer calls; this fixture order is NOT a firmware recipe.
    for group, cls, offset, size in groups:
        events.clear()
        assert h.call(h.q(group + 0x100), gpu, group, 0, 0, 0) == 0, hex(cls)
        assert events == [(offset, size, 0), ('rpc', cls, 0)]
        data = bytes(h.cpu.mem_read(h.q(group + 0xB8), size))
        if cls == 0x28:
            assert data[:12] == bytes.fromhex('01 ff 28 00 0c 00 00 00 db 0c 00 00')
        digest = hashlib.sha256(data).hexdigest()
        assert digest == SET_DIGESTS[cls], (hex(cls), digest)
        print(f'Class {cls:#x} SET (synthetic transport): {digest}')

    # PMGR_LOAD itself is deliberately not executed. Mark sampling ready to
    # test the control wrappers with constructed objects and synthetic data.
    h.wb(pmgr + 0x5A1, 1)
    resource, ref = h.allocate(0x160), h.allocate(0xE8)
    h.wq(resource + 0x158, ref)
    h.wq(ref + 0xE0, gpu)
    info = h.allocate(11680)
    assert h.call('_nv058589rm', resource, info) == 0
    masks = tuple(h.d(info + off) for off in (8, 12, 0x279C))
    assert masks == (CHANNEL_MASK, 1, 0x67)
    print('a612 masks:', *(f'{mask:#x}' for mask in masks))

    events.clear()
    status = h.allocate(16916)
    h.wd(status + 4, CHANNEL_MASK)
    assert h.call('_nv058590rm', resource, status) == 0
    assert events == [(0x38690, 0xE20, 0), ('rpc', 0x28, 1), (0x38690, 0xE20, 1)]
    assert h.d(status + 8) == readings(0)[0]
    for i in range(32):
        start = status + 0x10 + 0x204 * i
        data = bytes(h.cpu.mem_read(start, 0x28))
        assert data == (struct.pack('<10I', *(readings(i) * 2)) if i in CHANNELS else bytes(0x28))
    print(f'a613 copy-out: 8 indexed channels, first two samples per channel, total={h.d(status + 8)} mW')

    rpc_status = 0x40
    events.clear()
    error = h.allocate(16916)
    sentinel = b'\xA5' * (0x408C - 0x10)
    h.cpu.mem_write(error + 0x10, sentinel)
    h.wd(error + 4, CHANNEL_MASK)
    assert h.call('_nv058590rm', resource, error) == 0x40
    assert events == [(0x38690, 0xE20, 0), ('rpc', 0x28, 1)]
    assert h.d(error + 8) == 0 and h.cpu.mem_read(error + 0x10, len(sentinel)) == sentinel
    print('a613 failed RPC: zero total, no DMA read and no channel copyback')


def main():
    path = os.environ.get('NV_RS_GP106_VBIOS')
    if not path:
        sys.exit('set NV_RS_GP106_VBIOS to the captured GP106 board image')
    h.TEMPLATE = h.build_template(0x20, 0x136000A1, 0x136A1000)
    h.reset(dict(registers={}, registry={}, sizes={}))
    check_monitor(h.GPU, *construct_monitor(h.GPU, Path(path).read_bytes()))


if __name__ == '__main__':
    main()
