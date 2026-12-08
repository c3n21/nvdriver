#!/usr/bin/env python3
"""Run 580.178.04's GP106 MCLK switch (_nv021141rm -> _nv020814rm) under Unicorn.

Set NV_RS_580_BINARY, NV_RS_GP106_VBIOS, and NV_RS_GP106_TRACE.
Optionally set NV_RS_GP106_SEQ13 and NV_RS_GP106_SEQ14 to compare the
emitted SEQ scripts against the captured binaries (never hard-coded).
"""

import os
import struct
from pathlib import Path
import sys

from unicorn import UC_HOOK_CODE
from unicorn.x86_const import (
    UC_X86_REG_RDI,
    UC_X86_REG_RDX,
    UC_X86_REG_RIP,
    UC_X86_REG_RSI,
    UC_X86_REG_RSP,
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

    def write_reg(a):
        regs[a[2] & 0xffffffff] = a[3] & 0xffffffff
        if train_trace['in_nv014107']:
            train_trace['reg_writes_during_nv014107'] += 1
        return 0

    h.install(h.by_name['_nv053912rm'], write_reg, replace=True)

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

    lst = h.allocate(0x40)
    h.wd(lst + 0x00, 1)
    h.wd(lst + 0x04, 0)
    h.wd(lst + 0x08, 5)
    h.wd(lst + 0x0c, 4004000)
    transport_stop = {}
    submit_fn = h.by_name['_nv016035rm']
    nv045447_fn = h.by_name['_nv045447rm']
    nv014107_fn = h.by_name['_nv014107rm']
    nv014107_state3_pc = h.BASES['.text'] + 0x4f1f97

    def on_nv045447(uc, _addr, _size, _data):
        memsys = uc.reg_read(UC_X86_REG_RSI)
        caller = h.q(uc.reg_read(UC_X86_REG_RSP)) - h.BASES['.text']
        train_trace['nv045447_calls'].append(
            f'caller={caller:#x} ({h.function_at(h.q(uc.reg_read(UC_X86_REG_RSP)))}), '
            f'MEMSYS+0x8aa8={h.d(memsys + 0x8aa8)}, +0x8aac={h.d(memsys + 0x8aac)}'
        )

    def on_nv014107(uc, _addr, _size, _data):
        memsys = uc.reg_read(UC_X86_REG_RSI)
        caller = h.q(uc.reg_read(UC_X86_REG_RSP)) - h.BASES['.text']
        train_trace['in_nv014107'] = True
        train_trace['nv014107_calls'].append(
            f'caller={caller:#x} ({h.function_at(h.q(uc.reg_read(UC_X86_REG_RSP)))}), '
            f'MEMSYS+0x8aa8={h.d(memsys + 0x8aa8)}, +0x8aac={h.d(memsys + 0x8aac)}'
        )

    def on_nv014107_state3(uc, addr, _size, _data):
        # 0x4f1f97: mov DWORD PTR [r14+0x8aa8], 0x3
        train_trace['state3_writes'].append(
            f'pc={addr - h.BASES[".text"]:#x}, '
            f'MEMSYS+0x8aa8_before={h.d(h.MEMSYS + 0x8aa8)}, +0x8aac={h.d(h.MEMSYS + 0x8aac)}, '
            f'reg_writes={train_trace["reg_writes_during_nv014107"]}'
        )
        train_trace['in_nv014107'] = False

    def stop_at_pmu_transport(uc, _addr, _size, _data):
        gpu = uc.reg_read(UC_X86_REG_RDI)
        objseq_a = uc.reg_read(UC_X86_REG_RSI)
        seq_a = uc.reg_read(UC_X86_REG_RDX)
        caller = h.q(uc.reg_read(UC_X86_REG_RSP)) - h.BASES['.text']
        transport_stop.update(
            caller=caller,
            caller_fn=h.function_at(h.q(uc.reg_read(UC_X86_REG_RSP))),
            objpmu=h.q(gpu + 0x2120),
            seq_state=h.d(seq_a + 0x3c),
            active_seq=h.q(objseq_a + 0x340),
            seq_a=seq_a,
            objseq_busy=h.d(objseq_a + 0x260),
        )
        uc.reg_write(UC_X86_REG_RIP, h.STOP)
        uc.emu_stop()

    hooks = [
        h.cpu.hook_add(UC_HOOK_CODE, on_nv045447, begin=nv045447_fn, end=nv045447_fn),
        h.cpu.hook_add(UC_HOOK_CODE, on_nv014107, begin=nv014107_fn, end=nv014107_fn),
        h.cpu.hook_add(UC_HOOK_CODE, on_nv014107_state3, begin=nv014107_state3_pc, end=nv014107_state3_pc),
        h.cpu.hook_add(UC_HOOK_CODE, stop_at_pmu_transport, begin=submit_fn, end=submit_fn),
    ]
    h.cpu.ctl_flush_tb()
    try:
        ret13 = h.call('_nv021141rm', h.GPU, clock, lst, 0, 1, 0, 0)
    finally:
        for hk in hooks:
            h.cpu.hook_del(hk)

    stop_state = snapshot_training_state(h, clock, objseq)
    seq = stop_state['seq']
    buf = h.q(seq + 0x10)
    s13 = bytes(h.cpu.mem_read(buf, h.q(seq + 0x40) - buf))
    assert stop_state['memsys_8aa8'] == 3

    print(f'Host training producer trace: '
          f'_nv045447rm={train_trace["nv045447_calls"]}, '
          f'_nv014107rm={train_trace["nv014107_calls"]}, '
          f'state3_store={train_trace["state3_writes"]}')
    print(f'Stop training state (at _nv016035rm boundary): {format_training_state(stop_state)}')
    print(f'_nv021141rm(seq-13) stopped at _nv016035rm transport boundary: '
          f'caller={transport_stop["caller"]:#x} ({transport_stop["caller_fn"]}), '
          f'GPU+0x2120={transport_stop["objpmu"]:#x}, seq+0x3c={transport_stop["seq_state"]}, '
          f'objseq+0x340={transport_stop["active_seq"]:#x} (seq={seq:#x}), '
          f'objseq+0x260={transport_stop["objseq_busy"]}, '
          f'emulator_stop_ret={ret13:#x} (stop artifact)')
    print(f'Prepared seq-13 candidate (4004000 kHz, pre-submission): {len(s13):#x} bytes')

    # Verify _nv056251rm hits the (seq+0x3c & ~4) != 2 assert at 0xa467b0 without PMU completion;
    # non-halting asserts in the emulator still let it force-clear objseq+0x340, so do not use it to run seq-14.
    rel_assert_hits = []
    rel_assert_pc = h.BASES['.text'] + 0xa467b0
    rel_hook = h.cpu.hook_add(
        UC_HOOK_CODE,
        lambda uc, addr, _sz, _d: rel_assert_hits.append(addr - h.BASES['.text']),
        begin=rel_assert_pc,
        end=rel_assert_pc,
    )
    h.cpu.ctl_flush_tb()
    try:
        rel_status = h.call('_nv056251rm', h.GPU, objseq, seq)
    finally:
        h.cpu.hook_del(rel_hook)
    print(f'_nv056251rm(seq-13) without PMU completion: ret={rel_status:#x}, '
          f'assert_0xa467b0_hits={[hex(x) for x in rel_assert_hits]}; seq-14 not run')
    print('Stubs active: _nv015312rm (heap), _nv005245rm (cast), _nv020681rm (delay), '
          '_nv031521rm (OBJINTR register), _nv049612rm (reg readback), _nv053912rm (reg writeback)')
    volt_hits = [
        f'{r[3][i]:#x}={r[3][i+1]:#x}'
        for r in seq_decode.records(s13)
        if r[1] == 0x21
        for i in range(0, len(r[3]), 2)
        if r[3][i] in (0xd604, 0xd630, 0xd638)
    ]
    fbpa_hits = [
        f'{r[3][i]:#x}={r[3][i+1]:#x}'
        for r in seq_decode.records(s13)
        if r[1] == 0x21
        for i in range(0, len(r[3]), 2)
        if r[3][i] in (0x9a065c, 0x9a0d40)
    ]
    memsys_hits = [
        f'{r[3][i]:#x}={r[3][i+1]:#x}'
        for r in seq_decode.records(s13)
        if r[1] == 0x21
        for i in range(0, len(r[3]), 2)
        if r[3][i] == 0x100750
    ]
    delays = [f'{r[3][0]:#x}' for r in seq_decode.records(s13) if r[1] == 0x2e]
    print(f'seq-13 key operands: volt={volt_hits}, memsys={memsys_hits}, fbpa={fbpa_hits}, delays_0x2e={delays}')
    mismatch = False
    if 'NV_RS_GP106_SEQ13' in os.environ:
        # The script-open header is written by the prepare helper, which this harness does not run:
        # _nv056276rm (0xa48a56) calls _nv056268rm(script, 0x200, 1) -> op 0x14, n=3:
        # word1 = (1 << 16) | 0x200; word2 = GPU+0x90e ? 0x1dcd6500 : (0x1dcd6500 + 0xe4e88b70) & 0xffffffff
        # (cmp [gpu+0x90e],1 / sbb / and / add at 0xa493a0..0xa493b4). GPU+0x90e == 0 on this board.
        header = struct.pack('<III', 0x00030014, 0x00010200, 0x02B5F070)
        if not compare_records('seq-13', header + s13, Path(os.environ['NV_RS_GP106_SEQ13'])):
            mismatch = True
    if 'NV_RS_GP106_SEQ14' in os.environ:
        print('seq-14: not run (blocked at _nv016035rm transport boundary for seq-13), exact=False')
        mismatch = True
    if mismatch or transport_stop:
        sys.exit(1)


if __name__ == '__main__':
    main()
