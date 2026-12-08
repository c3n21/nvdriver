#!/usr/bin/env python3
"""Run 580.178.04's GP106 MCLK switch (_nv021141rm -> _nv020814rm) under Unicorn.

Set NV_RS_580_BINARY, NV_RS_GP106_VBIOS, and NV_RS_GP106_TRACE (trace 1).
Set NV_RS_GP106_SEQ13..NV_RS_GP106_SEQ16 to compare the emitted SEQ scripts against the
captured binaries (never hard-coded). The run issues stock's three MCLK requests in order
(4004000, 3802000, 405000 kHz); each PMU post consumes the next capture, receives stock's
reply from the trace and is released by stock _nv016027rm -> _nv056248rm -> _nv056251rm.
Exit status 0 only if every capture is byte-exact (report: m7b-mclk-builder.md, round 21).
"""

import os
import struct
from pathlib import Path
import sys

from unicorn.x86_const import (
    UC_X86_REG_RDI,
    UC_X86_REG_RDX,
    UC_X86_REG_RIP,
    UC_X86_REG_RSI,
)

sys.path.insert(0, str(Path(__file__).resolve().parent))
import mclk_rom_oracle as m  # noqa: E402
import seq_decode  # noqa: E402


def load_registers_until(trace_path, max_ts, regs=None, min_ts=0.0):
    if regs is None:
        regs = {}
    with trace_path.open('rb') as f:
        for line in f:
            if not line.startswith(b'R 4 '):
                continue
            parts = line.split()
            ts = float(parts[2])
            if ts > max_ts:
                break
            if ts <= min_ts:
                continue
            addr = int(parts[4], 16)
            if 0x81000000 <= addr < 0x82000000:
                regs[addr - 0x81000000] = int(parts[5], 16)
    return regs


def prepare_full_bios(rom):
    h = m.h
    bit = rom.index(b'\xff\xb8BIT\x00')
    image = h.allocate(len(rom))
    h.cpu.mem_write(image, rom)
    bios = h.allocate(0x2000)
    h.call('_nv006018rm', bios, h.CHIP, h.RM)
    h.call('_nv005846rm', bios, h.CHIP, h.RM)
    h.wq(bios + 0x2e8, image)
    h.wd(bios + 0x2f0, len(rom))
    h.wq(h.GPU + 0x20c8, bios)
    assert h.call('_nv037435rm', h.GPU, bios, bit) == 0
    h.wd(bios + 0x124c, 0x11000)
    h.wd(bios + 0x1250, 0xf000)
    h.wb(bios + 0x2e7, 1)
    return bios


def compare_records(name, got_bytes, ref_path):
    ref_bytes = ref_path.read_bytes()
    got_recs = list(seq_decode.records(got_bytes))
    ref_recs = list(seq_decode.records(ref_bytes))
    exact = got_bytes == ref_bytes
    print(f'{name}: got {len(got_bytes):#x} B ({len(got_recs)} recs) vs '
          f'ref {len(ref_bytes):#x} B ({len(ref_recs)} recs), exact={exact}')
    return exact


BAR0 = 0x81000000
SS = 0x701000a000            # PMU super-surface through BAR2 in trace 1 (trace1-stock.md)
Q0 = 0x701000a200            # FBQ high-priority command queue, 16 elements of 0x800 B
Q0_HEAD = BAR0 + 0x10a4a0
SLOTS = SS + 0x207660        # SEQ result slots (_nv016027rm reads ss+0x207660 + 4*slot)


# Host-side registers around each post named in m7-fourway.md (PLL control, clock mux, FBPA 0x900050 RMW).
KEY_REGS = {0x132000, 0x137300, 0x900050, 0x904050, 0x908050, 0x625008}


def load_trace_window(trace_path, t0, t1):
    """(kind, ts, addr, value) for 4/8-byte accesses with t0 < ts <= t1."""
    out = []
    with trace_path.open('rb') as f:
        for line in f:
            if line[:1] not in (b'R', b'W'):
                continue
            parts = line.split()
            ts = float(parts[2])
            if ts <= t0:
                continue
            if ts > t1:
                break
            out.append((parts[0].decode(), int(parts[1]), ts, int(parts[4], 16), int(parts[5], 16)))
    return out


def trace_post(lines, t_post):
    """The Q0 head write at t_post and the 0x20 B payload written for it (elem = head - 1 mod 16)."""
    head = next(v for k, w, ts, a, v in lines if k == 'W' and ts == t_post and a == Q0_HEAD)
    elem = (head - 1) % 16
    base = Q0 + elem * 0x800
    image = {}
    for k, w, ts, a, v in lines:
        if ts > t_post:
            break
        if k == 'W' and base <= a < base + 0x40:
            for i, byte in enumerate(v.to_bytes(w, 'little')):
                image[a - base + i] = byte
    payload = bytes(image[o] for o in range(0x14, 0x34))
    return {'elem': elem, 'payload': payload}


def trace_reply(lines, t_post, elem):
    """Stock's read-back of the updated 0x20 B payload and the result slots after the post."""
    base = Q0 + elem * 0x800 + 0x14
    words, slots, t_end = {}, {}, None
    for k, w, ts, a, v in lines:
        if ts <= t_post:
            continue
        if k == 'W' and a == Q0_HEAD:
            break                       # next post
        if k == 'R' and w == 8 and base <= a < base + 0x20 and len(words) < 4:
            words[a - base] = v
            t_end = ts
        elif k == 'R' and w == 4 and len(words) == 4 and SLOTS <= a < SLOTS + 0x100:
            slots[(a - SLOTS) // 4] = v
            t_end = ts
    reply = b''.join(struct.pack('<Q', words[o]) for o in range(0, 0x20, 8))
    return reply, slots, t_end


def diff_records(got_bytes, ref_bytes, limit=12):
    got = list(seq_decode.records(got_bytes))
    ref = list(seq_decode.records(ref_bytes))
    shown = 0
    for i in range(max(len(got), len(ref))):
        g = got[i] if i < len(got) else None
        r = ref[i] if i < len(ref) else None
        if g is None or r is None or g[1:4] != r[1:4]:
            fmt = (lambda x: 'none' if x is None else
                   f'@{x[0]:#05x} op={x[1]:#04x} n={x[2]} ' + ' '.join(f'{v:#x}' for v in x[3]))
            print(f'    rec {i}: got {fmt(g)}\n            ref {fmt(r)}')
            shown += 1
            if shown >= limit:
                print('    ...')
                return


def envelope_compare(entries, lines, pre_window, post_window):
    """Emulated host BAR0 writes by phase vs stock trace writes in the matching window.

    build: from the start of _nv021141rm to the post (trace: pre_window, i.e. previous reply .. post);
    complete: after the reply until the next post or the return (trace: post_window)."""
    def window(t0, t1):
        return [(a - BAR0, v) for k, w, ts, a, v in lines
                if k == 'W' and w == 4 and t0 < ts < t1 and BAR0 <= a < BAR0 + 0x1000000]
    fmt = lambda xs: ', '.join(f'{o:#x}={v:#x}' for o, v in xs[:24]) + (' ...' if len(xs) > 24 else '')
    for phase, (t0, t1) in (('build', pre_window), ('complete', post_window)):
        got = [(o, v) for p, kind, o, v in entries if p == phase and kind == 'W']
        remaining = window(t0, t1)
        missing = []
        for item in got:
            if item in remaining:
                remaining.remove(item)
            else:
                missing.append(item)
        print(f'  host writes [{phase}] emulated {len(got)}: {fmt(got)}')
        print(f'    trace window {t0:.6f}..{t1:.6f}: emulated-not-in-trace {len(missing)}: {fmt(missing)}')
        print(f'    trace-only {len(remaining)}: {fmt(remaining)}')
        key_got = [f'{kind} {o:#x}={v:#x}' for p, kind, o, v in entries if p == phase and o in KEY_REGS]
        key_ref = [f'{k} {a - BAR0:#x}={v:#x}' for k, w, ts, a, v in lines
                   if t0 < ts < t1 and w == 4 and a - BAR0 in KEY_REGS]
        print(f'    key registers emulated: {key_got}')
        print(f'    key registers trace:    {key_ref}')


def snapshot_training_state(h, clock, objseq):
    seq = h.q(clock + 0x1658)
    return {
        'memsys_8aa8': h.d(h.MEMSYS + 0x8aa8),
        'memsys_8aac': h.d(h.MEMSYS + 0x8aac),
        'memsys_8cd6': h.d(h.MEMSYS + 0x8cd6) & 0xff,
        'memsys_16c0': h.d(h.MEMSYS + 0x16c0),
        'memsys_16c4': h.d(h.MEMSYS + 0x16c4),
        'seq': seq,
        'seq_state': h.d(seq + 0x3c),
        'seq_slots': h.d(seq + 0x28),
        'objseq_active': h.q(objseq + 0x340),
        'objseq_busy': h.d(objseq + 0x260),
    }


def format_training_state(st):
    return (
        f'MEMSYS+0x8aa8={st["memsys_8aa8"]}, +0x8aac={st["memsys_8aac"]}, '
        f'+0x8cd6={st["memsys_8cd6"]}, +0x16c0={st["memsys_16c0"]}, +0x16c4={st["memsys_16c4"]}, '
        f'seq+0x3c={st["seq_state"]}, seq+0x28={st["seq_slots"]}, '
        f'objseq+0x340={st["objseq_active"]:#x} (seq={st["seq"]:#x}), objseq+0x260={st["objseq_busy"]}'
    )


def main():
    h = m.h
    rom = Path(os.environ['NV_RS_GP106_VBIOS']).read_bytes()
    trace_path = Path(os.environ['NV_RS_GP106_TRACE'])
    regs = load_registers_until(trace_path, 34.539951)

    h.TEMPLATE = h.build_template(0x20, 0x136000a1, 0x136a1000)
    h.reset(dict(registers=regs, registry={}, sizes={}))
    prepare_full_bios(rom)

    fuse = h.allocate(0x1000)
    h.call('_nv005974rm', fuse, h.CHIP, h.RM)
    h.wq(h.GPU + 0x1e78, fuse)
    h.wq(h.GPU + 0x1e70, h.allocate(0x200))
    h.install(h.by_name['_nv015312rm'], lambda a: h.allocate(a[1]), replace=True)

    clock = m.construct_clock_manager()

    def cast(args):
        owner = {
            '_nv002957rm': h.CHIP,
            '_nv003247rm': h.RM,
            '_nv002892rm': 0,
            '_nv003100rm': 0,
            '_nv003109rm': h.GPU,
        }
        return next((ptr for name, ptr in owner.items() if args[1] == h.by_name[name]), args[0])

    h.install(h.by_name['_nv005245rm'], cast, replace=True)
    assert h.call('_nv006625rm', h.GPU + 0x1f78, h.GPU, 1) == 0
    assert h.call('_nv006750rm', h.GPU + 0x4118, h.GPU, 0, h.GPU) == 0

    # Initialize MemorySystem before ClockManager preload so _nv020173rm sees DRAM type 8.
    assert h.call('_nv000299rm', h.GPU, h.MEMSYS + 0x8a78) == 0
    h.call(h.q(h.MEMSYS + 0x888), h.GPU, h.MEMSYS)
    assert h.call('_nv045275rm', h.GPU, h.MEMSYS) == 0
    assert h.call('_nv045883rm', h.GPU, h.MEMSYS) == 0
    h.call('_nv045419rm', h.GPU, h.MEMSYS)
    # Populate MEMSYS+0x8a78 entry+0x10/+0x14/+0x18/+0x1c via _nv044206rm/_nv044205rm/_nv045559rm
    # (as in _nv044233rm at 0x484ae0..0x484b47) from trace-backed FBPA registers (0x984254, 0x9842fc).
    topo_cnt = h.d(h.MEMSYS + 0x8a80)
    base_entries = h.q(h.MEMSYS + 0x8a78)
    arg_p = h.allocate(0x30)
    for idx in range(topo_cnt):
        entry = base_entries + idx * 0x28
        h.wq(arg_p, entry)
        assert h.call('_nv044206rm', h.GPU, h.MEMSYS, arg_p) == 0
        assert h.call('_nv044205rm', h.GPU, h.MEMSYS, arg_p) == 0
        h.wd(entry + 0x10, h.d(arg_p + 0x10))
        h.wd(entry + 0x14, h.d(arg_p + 0x0c))
        h.wb(entry + 0x18, h.d(arg_p + 0x09) & 0xff)
        h.wd(entry + 0x1c, h.call('_nv045559rm', h.GPU, h.MEMSYS))

    # ClockManager XTAL, settle time, _nv000235rm (from _nv021152rm StateInit after _nv054113rm lock check),
    # Clocks 2.0 init, pre-load, and load.
    h.call('_nv030597rm', h.GPU)
    h.call('_nv020549rm', h.GPU, clock)
    h.wd(clock + 0x1518, 0)
    h.call('_nv000235rm', h.GPU, clock)
    assert h.d(h.MEMSYS + 0x8bf8) & 0xff == 1
    h.call(h.q(clock + 0x138), h.GPU, clock)
    assert h.call('_nv021153rm', h.GPU, clock) == 0

    # Construct real GP106 OBJSEQ (_nv006690rm -> _nv005841rm sets +0x118=1, +0x119=1;
    # _nv006012rm binds +0x108/_nv056234rm and +0x110/_nv056239rm) and run StateInit/Load.
    assert h.call('_nv006690rm', h.GPU + 0x1f48, h.GPU, 1) == 0
    objseq = h.q(h.GPU + 0x1f48)
    assert h.d(objseq + 0x118) & 0xff == 1
    assert h.call('_nv008842rm', h.GPU, objseq) == 0
    assert h.call('_nv008848rm', h.GPU, objseq, 0) == 0
    assert h.call('_nv008849rm', h.GPU, objseq, 0) == 0
    # PMU SEQ capabilities (+0x11c/+0x120/+0x124) are populated when OBJPMU reports caps.
    h.wd(objseq + 0x11c, 0x2000)
    h.wd(objseq + 0x120, 0x100)
    h.wd(objseq + 0x124, 0x200)
    assert h.call('_nv021154rm', h.GPU, clock, 0) == 0

    h.wq(h.GPU + 0x2068, h.allocate(0x90000))
    h.install(h.by_name['_nv020681rm'], lambda a: 0, replace=True)

    # Construct real GP106 KernelDisplay (GPU+0x1f58) and OBJDISP (GPU+0x1f70)
    # with trace-backed MMIO aperture so _nv023865rm/_nv023208rm/_nv023420rm run unmodified.
    h.wq(h.SYSTEM + 0x210, h.allocate(0x100))
    h.install(h.by_name['_nv049612rm'], lambda a: regs.get(a[2], 0), replace=True)
    h.install(h.by_name['_nv031521rm'], lambda a: 0, replace=True)
    h.wq(h.GPU + 0x2c8, h.q(h.by_name['_nv021335rm'] + 0x18))
    h.wb(h.GPU + 0x915, 1)
    io_ap = h.allocate(0x88)
    h.wq(io_ap + 0x60, h.GPU)
    h.wq(io_ap + 0x70, h.GPU)
    h.wd(io_ap + 0x80, 0x1000000)
    h.wq(h.GPU + 0x1d30, io_ap)

    assert h.call('_nv006549rm', h.GPU + 0x1f58, h.GPU, 1) == 0
    kdisp = h.q(h.GPU + 0x1f58)
    assert h.call('_nv040082rm', h.GPU, kdisp, 0) == 0

    assert h.call('_nv006634rm', h.GPU + 0x1f70, h.GPU, 1) == 0
    disp = h.q(h.GPU + 0x1f70)
    assert h.call('_nv022921rm', h.GPU, disp) == 0

    train_trace = {
        'in_nv014107': False,
        'nv045447_calls': [],
        'nv014107_calls': [],
        'state3_writes': [],
        'reg_writes_during_nv014107': 0,
    }

    # Host register log for the post envelope comparison (deliverable: writes the builder/caller
    # performs around each post). `reg_log['phase']` is set by the transition driver below.
    reg_log = {'phase': None, 'entries': []}

    def write_reg(a):
        # _nv053912rm(GPU+0x4120, 0, 0, offset, value), as h.write_register asserts for the same accessor.
        # (Before round 21 this stored regs[a[2]] = a[3], i.e. regs[0] = offset, so host writes never
        # reached the register model.)
        # Setup-time writes (object construction/init replayed here, done by stock at boot) are not applied:
        # the register model is trace 1 at the post time, which already reflects them. Writes made while a
        # transition runs (reg_log phase set) are applied, so later reads in the same run see them.
        assert (a[0], a[1] & 0xffffffff, a[2] & 0xffffffff) == (h.GPU + 0x4120, 0, 0), [hex(x) for x in a]
        if reg_log['phase'] is not None:
            regs[a[3] & 0xffffffff] = a[4] & 0xffffffff
        if train_trace['in_nv014107']:
            train_trace['reg_writes_during_nv014107'] += 1
        if reg_log['phase'] is not None:
            reg_log['entries'].append((reg_log['phase'], 'W', a[3] & 0xffffffff, a[4] & 0xffffffff))
        return 0

    h.install(h.by_name['_nv053912rm'], write_reg, replace=True)

    def read_reg(a):
        value = h.read_register(a)
        if reg_log['phase'] is not None:
            reg_log['entries'].append((reg_log['phase'], 'R', a[3] & 0xffffffff, value))
        return value

    h.install(h.by_name['_nv053907rm'], read_reg, replace=True)

    # Construct real GP106 OBJGPIO (GPU+0x20d0) and OBJVOLT (GPU+0x20d8), parse DCB/GPIO 4.1
    # (_nv021800rm -> _nv000055rm -> _nv060106rm -> _nv059910rm/_nv059995rm), and run _nv029995rm.
    bios = h.q(h.GPU + 0x20c8)
    assert h.call('_nv006252rm', h.GPU + 0x20d0, h.GPU, 1) == 0
    gpio = h.q(h.GPU + 0x20d0)
    assert h.call('_nv006646rm', h.GPU + 0x20d8, h.GPU, 1) == 0
    volt = h.q(h.GPU + 0x20d8)
    assert h.call('_nv029904rm', h.GPU, volt) == 0
    assert h.call(h.q(gpio + 0x100), h.GPU, gpio, bios + 0x514) == 0
    h.wd(gpio + 0x180, h.d(bios + 0x514))
    h.call('_nv000055rm', h.GPU, h.d(bios + 0x514))
    h.call('_nv060106rm', h.GPU, bios, 0)
    assert h.call('_nv029995rm', volt) == 0

    # Populate MEMSYS+0x43a0 row+0x50 (timing/MRS slot IDs 0/1/2) via stock MEMSYS+0x6b0
    # (_nv045446rm -> _nv045445rm, normally invoked from _nv045885rm StateLoad).
    assert h.call(h.q(h.MEMSYS + 0x6b0), h.GPU, h.MEMSYS, h.q(h.MEMSYS + 0x8ac8)) == 0

    entry_state = snapshot_training_state(h, clock, objseq)
    print(f'Entry training state (before _nv021141rm seq-13): {format_training_state(entry_state)}')

    # ---- PMU transport boundary (stubs replace transport/OS services only; see report round 21) ----
    # Shadow of the PMU super-surface (the CPU view stock reaches through [OBJPMU]vt+0x410 ->
    # surface descriptor +0x38 -> memdesc +0x40). Mapped outside the shared heap.
    shadow = 0x60000000
    h.cpu.mem_map(shadow, 0x210000)
    md = h.allocate(0x80)
    h.wq(md + 0x40, shadow)
    surf = h.allocate(0x180)
    surf_ptrs = h.allocate(8)
    h.wq(surf_ptrs, md)
    h.wq(surf + 0x8, surf_ptrs)
    h.cpu.mem_write(surf + 0x18, struct.pack('<H', 1))
    h.cpu.mem_write(surf + 0x178, struct.pack('<H', 0))
    surf_lookup = h.service('PMU surface descriptor +0x38: memdesc of super-surface')(lambda a: md)
    h.install(surf_lookup, lambda a: md)
    h.wq(surf + 0x38, surf_lookup)
    pmu = h.allocate(0x1000)
    pmu_vt = h.allocate(0x600)
    h.wq(pmu, pmu_vt)
    get_surf = h.service('OBJPMU vt+0x410: super-surface descriptor')(lambda a: surf)
    h.install(get_surf, lambda a: surf)
    h.wq(pmu_vt + 0x410, get_surf)
    queue_shim = h.allocate(0x100)
    h.wq(pmu + 0xf68, queue_shim)          # only passed to the stubbed _nv052461rm
    ready = h.allocate(0x100)
    ready_vt = h.allocate(0x100)
    ready_sub = h.allocate(0x600)
    h.wq(ready, ready_vt)
    is_ready = h.service('[OBJPMU+0xb08] vt+0x60: PMU queues ready')(lambda a: 1)
    h.install(is_ready, lambda a: 1)
    h.wq(ready_vt + 0x60, is_ready)
    h.wq(ready + 0x50, ready_sub)
    h.wb(ready_sub + 0x583, 1)
    h.wb(ready + 0x48, 0)
    h.wq(pmu + 0xb08, ready)
    h.wb(pmu + 0x8eb, 0)                   # path B (super-surface script), as stock on this board
    h.wb(pmu + 0x8ec, 1)
    h.wq(h.GPU + 0x2120, pmu)
    # OBJTMR (GPU+0x1f60, reports/gpu-clock-owner-audit.json) is not constructed here. Its +0x180 slot is the
    # timer delay (_nv059553rm in the GV100 binding); _nv020714rm (0x23e81c..0x23e832) calls it with 1000 ns
    # between the two PLL control writes. Replaced by a no-op delay that records the requested time.
    delays = []
    tmr = h.allocate(0x200)
    tmr_delay = h.service('OBJTMR+0x180: delay (ns)')(lambda a: 0)
    h.install(tmr_delay, lambda a: (delays.append(a[1] & 0xffffffff), 0)[1])
    h.wq(tmr + 0x180, tmr_delay)
    assert h.q(h.GPU + 0x1f60) == 0
    h.wq(h.GPU + 0x1f60, tmr)

    trace_lines = load_trace_window(trace_path, 34.30, 38.0)
    # Stock captures in trace order. Every post the emulated host makes consumes the next one: its script
    # and payload are compared, and the reply delivered is stock's reply to that post.
    captures = [
        (13, 34.539951, 'NV_RS_GP106_SEQ13'),
        (14, 36.272545, 'NV_RS_GP106_SEQ14'),
        (15, 37.755817, 'NV_RS_GP106_SEQ15'),
        (16, 37.806545, 'NV_RS_GP106_SEQ16'),
    ]
    trace_info = {}
    for number, t_post, _env in captures:
        post = trace_post(trace_lines, t_post)
        reply, slots, t_end = trace_reply(trace_lines, t_post, post['elem'])
        trace_info[number] = dict(post, reply=reply, slots=slots, t_end=t_end, t_post=t_post,
                                  status=h.call('_nv028473rm', reply[5]) & 0xffffffff)
    transport = {'queue': list(captures), 'current': None, 'pending': None, 'events': [], 'posts': []}

    def surface_sync(a):
        # _nv052565rm(gpu, memdesc, offset, size, dir): FB <-> CPU copy of a super-surface range.
        offset, size, direction = a[2] & 0xffffffff, a[3] & 0xffffffff, a[4] & 0xff
        transport['events'].append(f'_nv052565rm(off={offset:#x}, size={size:#x}, dir={direction})')
        if direction == 0 and offset == 0x206f60:
            transport['script'] = bytes(h.cpu.mem_read(shadow + offset, size))
        elif direction == 1 and offset == 0x207660:
            for slot, value in trace_info[transport['current']]['slots'].items():
                h.cpu.mem_write(shadow + offset + 4 * slot, struct.pack('<I', value))
        else:
            raise AssertionError(f'unexpected super-surface sync {offset:#x}/{size:#x}/{direction}')
        return 0

    def queue_post(a):
        # _nv052461rm(gpu, queue, cmd, size, msg, callback, ...): FBQ post. Stock writes cmd+0xc = 0 and
        # cmd+4 = 0x1b (a06515/a0651d) before the queue post; _nv052441rm keeps cmd as entry+0x50 (a06d9b),
        # which is the buffer _nv052433rm overwrites with the reply and passes to the callback.
        cmd, size, callback = a[2], a[3] & 0xffff, a[5]
        h.wd(cmd + 0xc, 0)
        h.wb(cmd + 4, 0x1b)
        assert transport['queue'], 'more posts than stock captures'
        number, t_post, env = transport['queue'].pop(0)
        transport['current'] = number
        transport['pending'] = (cmd, callback)
        transport['posts'].append(dict(number=number, env=env, script=transport.pop('script', None),
                                       payload=bytes(h.cpu.mem_read(cmd, size))))
        transport['events'].append(f'_nv052461rm(size={size:#x}, callback={h.function_at(callback)}) '
                                   f'-> capture {number}')
        reg_log['phase'] = (number, 'wait')
        return 0

    def service_interrupts(a):
        # _nv052478rm(gpu, pmu): interrupt service -> PMU ISR -> _nv052433rm MSGQ read. Replaced by the
        # trace reply: copy the 0x20 B payload into the registered buffer and tail-call the registered
        # callback with the status stock derives from msg[5] (_nv028473rm, a078e8..a078ec).
        if transport['pending'] is None:
            transport['events'].append('_nv052478rm: no pending reply')
            return 0
        cmd, callback = transport['pending']
        transport['pending'] = None
        info = trace_info[transport['current']]
        h.cpu.mem_write(cmd, info['reply'])
        transport['events'].append(f'_nv052478rm: reply {transport["current"]} -> '
                                   f'{h.function_at(callback)}(status={info["status"]:#x})')
        reg_log['phase'] = (transport['current'], 'complete')
        # Registers stock read up to its next post become visible now (reads only).
        if transport['queue']:
            load_registers_until(trace_path, transport['queue'][0][1], regs, min_ts=info['t_post'])
        h.cpu.reg_write(UC_X86_REG_RDI, h.GPU)
        h.cpu.reg_write(UC_X86_REG_RSI, cmd)
        h.cpu.reg_write(UC_X86_REG_RDX, info['status'])
        h.cpu.reg_write(UC_X86_REG_RIP, callback)
        return None

    h.install(h.by_name['_nv052565rm'], surface_sync, replace=True)
    h.install(h.by_name['_nv052461rm'], queue_post, replace=True)
    h.install(h.by_name['_nv052478rm'], service_interrupts, replace=True)

    # The script-open header is written by the prepare helper, which this harness does not run:
    # _nv056276rm (0xa48a56) calls _nv056268rm(script, 0x200, 1) -> op 0x14, n=3:
    # word1 = (1 << 16) | 0x200; word2 = GPU+0x90e ? 0x1dcd6500 : (0x1dcd6500 + 0xe4e88b70) & 0xffffffff
    # (cmp [gpu+0x90e],1 / sbb / and / add at 0xa493a0..0xa493b4). GPU+0x90e == 0 on this board.
    assert h.d(h.GPU + 0x90e) & 0xff == 0
    header = struct.pack('<III', 0x00030014, 0x00010200, 0x02B5F070)

    # MCLK requests (clock list {count 1; entry flags 0, domain 5, kHz}) in the order stock's caller made
    # them. 405000 is one request: 580 itself splits it into two posts (captures 15 and 16).
    requests = [4004000, 3802000, 405000]
    lst = h.allocate(0x40)
    results = {}
    prev_reply_end = None
    for khz in requests:
        h.wd(lst + 0x00, 1)
        h.wd(lst + 0x04, 0)
        h.wd(lst + 0x08, 5)
        h.wd(lst + 0x0c, khz)
        first = len(transport['posts'])
        transport['events'] = []
        reg_log.update(phase=(transport['queue'][0][0] if transport['queue'] else None, 'build'), entries=[])
        events_before = len(h.state['events'])
        ret = h.call('_nv021141rm', h.GPU, clock, lst, 0, 1, 0, 0)
        reg_log['phase'] = None
        asserts = [e for e in h.state['events'][events_before:] if e.startswith('A:')]
        st = snapshot_training_state(h, clock, objseq)
        posts = transport['posts'][first:]
        print(f'\n=== _nv021141rm(request {khz} kHz) ret={ret:#x}: {len(posts)} post(s) -> captures '
              f'{[p["number"] for p in posts]}')
        print(f'  transport: {transport["events"]}')
        print(f'  asserts during call: {asserts}')
        print(f'  state after: {format_training_state(st)}')
        for post in posts:
            number = post['number']
            info = trace_info[number]
            print(f' -- capture {number} (post elem={info["elem"]}, reply msg[5]={info["reply"][5]:#x} '
                  f'-> status {info["status"]:#x}, slots { {hex(k): hex(v) for k, v in info["slots"].items()} })')
            got_p = post['payload']
            adj = bytearray(got_p)
            struct.pack_into('<I', adj, 0x18, struct.unpack_from('<I', got_p, 0x18)[0] + len(header))
            print(f'  posted payload {got_p.hex()}; with the +{len(header)} B header length: '
                  f'{bytes(adj) == info["payload"]} vs trace {info["payload"].hex()}')
            exact = False
            if post['script'] is not None and post['env'] in os.environ:
                got = header + post['script']
                exact = compare_records(f'seq-{number}', got, Path(os.environ[post['env']]))
                if not exact:
                    diff_records(got, Path(os.environ[post['env']]).read_bytes())
            results[number] = exact
            later = [t for n, t, _e in captures if t > info['t_post']]
            post_end = min([info['t_end'] + 0.05] + later)
            pre_start = prev_reply_end if prev_reply_end is not None else info['t_post'] - 0.06
            envelope_compare([(ph[1], k, o, v) for ph, k, o, v in reg_log['entries'] if ph[0] == number],
                             trace_lines, (pre_start, info['t_post']), (info['t_post'], post_end))
            prev_reply_end = info['t_end']
        idle = st['seq_state'] == 0 and st['objseq_active'] == 0 and st['objseq_busy'] == 2
        if not idle or ret != 0:
            print('  script not released to idle or non-zero return; stopping')
            break

    print('\nStubs active: _nv015312rm (heap), _nv005245rm (cast), _nv020681rm (delay), '
          '_nv031521rm (OBJINTR register), _nv049612rm (reg readback), _nv053907rm/_nv053912rm (reg read/write), '
          '_nv052461rm (FBQ post), _nv052478rm (interrupt service -> trace reply), _nv052565rm (super-surface sync), '
          'OBJPMU transport shim (vt+0x410, +0xb08 ready, +0xf68 queue, +0x8eb=0, +0x8ec=1)')
    summary = ', '.join(f'{n}: exact={results.get(n)}' for n, *_ in captures)
    print(f'Summary: {summary}')
    if not all(results.get(n) for n, *_ in captures):
        sys.exit(1)


if __name__ == '__main__':
    main()
