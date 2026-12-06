#!/usr/bin/env python3
"""Run 580 GP106 PMGR constructors, monitor SET and rich ioctl copyback offline.

Set NV_RS_580_BINARY and NV_RS_GP106_VBIOS; run in reports/gp106/devshell.
This fixture supplies PMU surface, command and I/O results, not firmware behavior.
NV_RS_GP106_STOCK_CAPTURE optionally checks the entire stock status reply;
--policy-fixture also exercises the policy serializer and PMGR_LOAD wrapper.
See reports/gp106/m5b3-power-rea.md for fixture limits.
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
    0x27: '034018d269b4d0e1c8f0865bfe6214d98135eb5fbd72f21f162b66202e00b2e7',
    0x28: 'b45a2a7f5fa76907577d005fa1cb6c9813bf1fc90fdc3cf017d4a72b784d8892',
}
POLICY_FIXTURE_DIGESTS = SET_DIGESTS | {
    0x26: 'eba430e30711da58b9e1dd319d0ba64ce559c3f3b74900540b920853ee2394a1',
    0x28: 'c6034bb0db97f285a3cdd40bea6cde79351637867883670a48d1de51ac010ec5',
    0x29: '0ec65f0607a00abd195c1edf31a91a0bfcb857f0554e99fed53388fbb7950707',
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


def construct_monitor(gpu, rom, policy_fixture=False):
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
    h.wd(bios + 0x510, 0x41)
    mapped_0xcb = h.call('_nv059995rm', bios, 0, 0xCB)
    h.install(h.by_name['_nv016359rm'], lambda args: mapped_0xcb if args[1] == 0x200 else 0xFFFFFFFF)
    h.install(h.by_name['_nv030019rm'], lambda args: 1 if (args[1] == mapped_0xcb and args[2] == 0x200) else 0)
    bus = h.allocate(0x1000)
    h.wq(gpu + 0x2078, bus)
    h.wq(bus + 0x188, h.by_name['_nv059273rm'])  # OBJTHERM HAL for GP106 BA13HW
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
    perf = h.allocate(0x3000)
    h.wq(gpu + 0x2058, perf)
    h.wq(perf + 0x14B8, h.allocate(0x400))
    perf_get = h.by_name['_nv051573rm']
    h.install(perf_get, lambda args: (h.wd(args[3], 0x1A5E0), 0)[1] if args[2] == 0x12 else 0x56)
    h.wq(perf + 0x198, perf_get)
    assert h.call('_nv051501rm', gpu, pmgr) == 0
    if policy_fixture:
        assert h.q(pmgr + 0x260) == h.by_name['_nv051656rm']  # GP106 no-op patch method
        assert h.d(pmgr + 0x29C8) == 0
        # External clients are deliberately dry: no clock-domain objects,
        # no programmed Therm provider and no silicon registration.
        h.wq(gpu + 0x20E0, h.allocate(0x8000))
        h.wq(gpu + 0x2068, h.allocate(0x8DA44))
        for name in ('_nv051579rm', '_nv051734rm'):
            assert h.call(name, gpu, pmgr) == 0, name
        lookup = h.q(pmgr + 0xE40)
        callbacks = []
        for public, idx in enumerate(h.cpu.mem_read(pmgr + 0xFF8, 19)):
            if idx != 0xFF:
                pol = h.call(lookup, pmgr + 0xE08, idx)
                if pol:
                    callbacks.append((public, idx, h.function_at(h.q(pol + 0x2A0))))
        print(f'Policy event lookup (public index, object index, method): {callbacks}')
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


def check_monitor(gpu, pmgr, pmu, monitor, capture=None, policy_fixture=False):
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
    h.wb(dispatcher + 0x50 + 0x18, 3)  # PMGR function 0 (group) and 2 (LOAD)
    h.wq(dispatcher + 0x78 + 8 * 0x18, h.allocate(3 * 0x68))
    i2c_group = pmgr + 0x2E0
    i2c = h.call(h.q(h.q(i2c_group + 0x20)), i2c_group, 1)
    sensors = h.call('_nv053435rm', h.q(pmgr + 0x590), 1)
    groups = ((i2c, 0x2A, 0x1B6E0, 0x210), (sensors, 0x27, 0x132B0, 0x7E20),
              (monitor, 0x28, 0x203B0, 0x3240))
    if policy_fixture:
        eq_group, policy_group = pmgr + 0x5E0, pmgr + 0xE08
        eq = h.call(h.q(h.q(eq_group + 0x20)), eq_group, 1)
        policy = h.call('_nv053483rm', policy_group, 1)
        groups = (groups[0], (eq, 0x26, 0x1B0D0, 0x610), *groups[1:],
                  (policy, 0x29, 0x1BCF0, 0x46C0))
    for group, _, _, size in groups:
        assert h.d(group + 0xB0) == size
        h.wq(group + 0xB8, h.allocate(size, 0xA5))
    assert h.d(monitor + 0xC8) == 0xE20
    h.wq(monitor + 0xD0, h.allocate(0xE20, 0xA5))
    events = []
    rpc_status = 0
    replay = None

    def dma(args):
        assert args[1] == backing
        off, size, read = args[2:5]
        events.append((off, size, read))
        if read:
            assert (off, size) == (0x38690, 0xE20)
            surface = h.q(monitor + 0xD0)
            for i in CHANNELS:
                entry = surface + 0x10 + 0x60 * i
                if replay is None:
                    h.cpu.mem_write(entry + 0x0C, struct.pack('<10I', *(readings(i) * 2)))
                else:
                    # Inverse of _nv053389rm: firmware type, timestamp and two samples.
                    at = 0x0C + i * 0x204
                    h.wb(entry, replay[at + 1])
                    h.cpu.mem_write(entry + 4, replay[at + 0x2C:at + 0x34])
                    h.cpu.mem_write(entry + 0x0C, replay[at + 4:at + 0x2C])
                    h.wb(entry + 0x34, replay[at + 0x34])
        return 0

    def rpc(args):
        assert args[3] == 0x14
        data = bytes(h.cpu.mem_read(args[2], 0x14))
        assert data[:2] == b'\x00\x18' and data[3:0x10] == b'\x00\x1b' + bytes(11)
        if data[2] == 2:
            events.append(('load', struct.unpack_from('<I', data, 0x10)[0]))
        else:
            assert data[2] == 0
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
        digests = POLICY_FIXTURE_DIGESTS if policy_fixture else SET_DIGESTS
        assert digest == digests[cls], (hex(cls), digest)
        if cls == 0x29:
            assert struct.unpack_from('<3I', data, 0x468) == (80000, 200000, 180000)
            print('Class 0x29 policy limit words: min=80000 max=200000 default=180000 mW')
        print(f'Class {cls:#x} SET (synthetic transport): {digest}')

    if policy_fixture:
        # A fixture notifier object has one ready dependency. This tests the
        # release and the synchronous LOAD envelope, not real notifier order.
        notifier = h.allocate(0x10)
        h.wq(pmgr + 0x5B0, notifier)
        h.wd(notifier + 0x08, 1)
        h.wd(notifier + 0x0C, 1)
        h.wb(pmgr + 0x5A2, 2)
        events.clear()
        assert h.call('_nv051626rm', gpu, pmgr) == 0 and not events
        assert h.cpu.mem_read(pmgr + 0x5A2, 1) == b'\x01'
        assert h.call('_nv051626rm', gpu, pmgr) == 0
        assert events == [('load', h.d(pmgr + 0x29C8))]
        assert h.cpu.mem_read(pmgr + 0x5A1, 2) == b'\x01\x00'
        print(f'Last fixture hold emitted PMGR_LOAD with patch mask {events[0][1]:#x}')
        events.clear()
        h.wb(pmgr + 0x5A1, 0)
        h.wd(notifier + 0x0C, 0)
        assert h.call('_nv051627rm', gpu, pmgr) == 0x56 and not events
        h.wd(notifier + 0x0C, 1)
        rpc_status = 0x40
        assert h.call('_nv051627rm', gpu, pmgr) == 0xFFFF
        assert events == [('load', h.d(pmgr + 0x29C8))]
        assert h.cpu.mem_read(pmgr + 0x5A1, 1) == b'\x00'
        rpc_status = 0
        h.wb(pmgr + 0x5A1, 1)  # return to the successful LOAD fixture state
        print('PMGR_LOAD: mismatched dependency counts suppressed RPC; submit failure did not mark ready')
    else:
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

    if capture is not None:
        pin, replay = capture
        out = h.allocate(len(pin))
        h.cpu.mem_write(out, pin)
        assert h.call('_nv058590rm', resource, out) == 0
        actual = bytes(h.cpu.mem_read(out, len(pin)))
        diffs = [i for i, (a, b) in enumerate(zip(actual, replay)) if a != b]
        assert not diffs, [hex(i) for i in diffs][:20]
        print(f'a613 capture replay: all {len(pin)} bytes equal')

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
    if policy_fixture:
        # Deliver synthetic messages through the original event dispatcher.
        # Only the firmware timer and diagnostic sink are fixture callbacks.
        stats, frame = h.allocate(0x1A8), h.allocate(0x24)
        pointer_return('_nv059599rm', 0)
        h.wb(frame + 5, 0x18)
        msg = frame + 4
        h.wb(msg + 0x10, 1)  # one policy event entry
        h.wb(msg + 0x14, 4)   # public index mapped to object 15 by the ROM
        h.wb(msg + 0x15, 2)   # select object limit block +0xe4
        h.wd(msg + 0x18, 12345)
        obj = h.call(h.q(pmgr + 0xE40), pmgr + 0xE08, 15)
        assert h.cpu.mem_read(obj + 0x44, 1) == b'\x00'
        h.call('_nv052457rm', gpu, stats, frame)
        assert h.q(stats + 0x188) == 1
        assert h.cpu.mem_read(obj + 0x44, 1) == b'\x01'
        limits = obj + 0xE4
        changes = [h.d(limits + 0x10 + 8*i) for i in range(h.cpu.mem_read(limits + 1, 1)[0])
                   if h.cpu.mem_read(limits + 0x0C + 8*i, 1) == b'\xFD']
        assert changes == [12345]
        print('PMGR event 0 updated the original policy object limit client 0xfd')

        logs = []
        h.install(h.by_name['_nv046764rm'], lambda args: logs.append(args[1]) or 0)
        h.wb(frame + 6, 1)
        before = bytes(h.cpu.mem_read(limits, 0x68))
        for selector, reason in ((1, 1), (1, 2), (1, 3), (2, 0), (3, 0), (4, 0)):
            h.wb(msg + 0x10, selector)
            h.wd(msg + 0x14, reason)
            h.call('_nv052457rm', gpu, stats, frame)
        assert logs == [0xA3, 0xA3, 0xA3, 0xA2, 0xA4, 0xA5]
        assert h.q(stats + 0x188) == 7
        assert bytes(h.cpu.mem_read(limits, 0x68)) == before
        print('PMGR event 1 dispatched six diagnostic cases without updating the tested limit block')


def captured_status(path):
    import json
    from ioctl_capture.replay_diff import step_of

    with Path(path).open() as stream:
        for line in stream:
            record = json.loads(line)
            if step_of(record) == dict(kind='control', cmd=0x2080A613, size=16916, status=0):
                pin, pout = (bytes.fromhex(record[name]) for name in ('pin', 'pout'))
                assert len(pin) == len(pout) == 16916
                assert struct.unpack_from('<I', pin, 4)[0] == CHANNEL_MASK
                return pin, pout
    raise ValueError('capture has no successful 580 GP106 a613')


def main():
    path = os.environ.get('NV_RS_GP106_VBIOS')
    if not path:
        sys.exit('set NV_RS_GP106_VBIOS to the captured GP106 board image')
    h.TEMPLATE = h.build_template(0x20, 0x136000A1, 0x136A1000)
    h.reset(dict(registers={}, registry={}, sizes={}))
    cap = os.environ.get('NV_RS_GP106_STOCK_CAPTURE')
    if sys.argv[1:] not in ([], ['--policy-fixture']):
        sys.exit(f'usage: {sys.argv[0]} [--policy-fixture]')
    policy_fixture = bool(sys.argv[1:])
    check_monitor(h.GPU, *construct_monitor(h.GPU, Path(path).read_bytes(), policy_fixture),
                  capture=captured_status(cap) if cap else None, policy_fixture=policy_fixture)


if __name__ == '__main__':
    main()
