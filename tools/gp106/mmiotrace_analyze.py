#!/usr/bin/env python3
"""Analyze GP106 guest mmiotrace files. Never consults live PCI resources."""

import argparse
from collections import Counter, defaultdict
from dataclasses import dataclass
import difflib
from pathlib import Path
import re
import sys


BAR0_SIZE = 0x1000000
# Reporting windows, not claims that every address in a window is implemented.
# Offsets from tools/analyze_mmiotrace.py BLOCKS unless otherwise cited.
UNITS = (
    (0x000000, 0x001000, 'PMC'),
    (0x001000, 0x002000, 'PBUS'),
    (0x002000, 0x009000, 'PFIFO'),
    (0x009000, 0x00a000, 'PTIMER'),
    (0x00a000, 0x00b000, 'PCOUNTER'),
    (0x00d000, 0x00e000, 'PGPIO/AUX'),  # engine_bodies_more.rs: dpaux_init_locked
    (0x00e000, 0x00f000, 'PMGR/I2C'),  # dp_aux.rs: NV_PMGR_DP_AUX_BASE
    (0x020000, 0x021000, 'PTHERM'),
    (0x021000, 0x022000, 'PFUSE'),
    (0x022000, 0x023000, 'PTOP'),
    (0x040000, 0x044000, 'PBDMA'),
    (0x070000, 0x071000, 'PFLUSH'),
    (0x084000, 0x085000, 'NVDEC'),
    (0x087000, 0x088000, 'SEC2'),  # reports/gp106/m2f-wpr-unload.md, SEC2 Falcon
    (0x088000, 0x089000, 'XP/PCIe'),  # reports/gp106/m3-pcie-rea.md, XP lane
    (0x100000, 0x101000, 'PFB'),
    (0x104000, 0x105000, 'CE'),  # m2h-interrupt-latency.md §5
    (0x10a000, 0x10b000, 'PMU'),
    (0x120000, 0x121000, 'PRI hub'),  # tools/analyze_mmiotrace.py block_label_notes comment
    (0x130000, 0x138000, 'CLOCK/PTRIM'),  # m7a-mclk-rea.md §2 PLLs
    (0x140000, 0x180000, 'LTC'),  # tools/analyze_mmiotrace.py block_label_notes comment
    (0x300000, 0x400000, 'PROM'),  # src/nvidia/src/rmapi/nvml_ctrl.rs PROM_{BASE,BYTES}
    (0x400000, 0x500000, 'GR'),
    (0x500000, 0x530000, 'GR/GPC'),  # gr_init.rs MAX_GPCS and per-GPC 0x8000 stride
    (0x610000, 0x640000, 'PDISP'),  # m9a-display-rea.md §§2,4.2 (includes DPU)
    (0x640000, 0x680000, 'PDISP/EVO user'),  # m9a-display-rea.md §1.1
    (0x700000, 0x800000, 'PRAMIN'),
    (0x9a0000, 0x9a1000, 'FBPA'),  # gddr5x_timings.rs, Pascal broadcast window
)


@dataclass(frozen=True, slots=True)
class Record:
    line: int
    kind: str
    time: str = ''
    map_id: int = -1
    phys: int = 0
    virt: int = 0
    length: int = 0
    width: int = 0
    value: int = 0
    pc: int = 0
    pid: int = 0
    text: str = ''


def records(path):
    """Linux Documentation/trace/mmiotrace.rst, format 20070824."""
    with path.open() as stream:
        for number, line in enumerate(stream, 1):
            parts = line.split()
            if not parts or parts[0].startswith('#'):
                continue
            kind, *args = parts
            try:
                if kind in ('R', 'W'):
                    width, time, ident, phys, value, pc, pid = args
                    width, value = int(width), int(value, 16)
                    if width not in (1, 2, 4, 8) or not 0 <= value < 1 << (width * 8):
                        raise ValueError('invalid access width or value')
                    yield Record(number, kind, time, int(ident), int(phys, 16),
                                 width=width, value=value, pc=int(pc, 16), pid=int(pid))
                elif kind == 'MAP':
                    time, ident, phys, virt, length, pc, pid = args
                    yield Record(number, kind, time, int(ident), int(phys, 16),
                                 int(virt, 16), int(length, 16), pc=int(pc, 16), pid=int(pid))
                elif kind == 'UNMAP':
                    time, ident, pc, pid = args
                    yield Record(number, kind, time, int(ident), pc=int(pc, 16), pid=int(pid))
                elif kind == 'MARK':
                    _, time, *text = line.strip().split(maxsplit=2)
                    # guest-test.sh writes “MARK modprobe” into trace_marker.
                    mark = (text[0] if text else '').removeprefix('MARK ')
                    yield Record(number, 'LOSS' if re.fullmatch(r'Lost \d+ events\.', mark)
                                 else kind, time, text=mark)
                elif kind == 'UNKNOWN':
                    time, ident, phys, data, pc, pid = args
                    yield Record(number, kind, time, int(ident), int(phys, 16),
                                 pc=int(pc, 16), pid=int(pid), text=data)
                elif kind == 'VERSION':
                    if args != ['20070824']:
                        raise ValueError(f'unsupported VERSION {" ".join(args)}')
                elif kind not in ('PCIDEV', 'LSPCI', 'OPEN', 'CLOSE'):
                    raise ValueError(f'unrecognized record {kind!r}')
            except ValueError as exc:
                raise ValueError(f'{path}:{number}: {exc}') from exc


def bar_ranges(path, lspci=None):
    """Prefer the captured GP106's full BARs over individual ioremap spans."""
    sibling = path.with_name('lspci.txt')
    lspci = lspci or (sibling if sibling.is_file() else None)
    if lspci is not None:
        blocks = re.split(r'(?m)(?=^(?:[\da-f]{4}:)?[\da-f]{2}:[\da-f]{2}\.[0-7]\s)',
                          lspci.read_text())
        devices = [block for block in blocks if '[10de:1c03]' in block.split('\n', 1)[0]]
        if len(devices) != 1:
            raise ValueError(f'{lspci}: expected exactly one GTX 1060 [10de:1c03]')
        bars = {}
        for index, address, size, suffix in re.findall(
                r'(?mi)^\s*Region ([0-5]): Memory at ([0-9a-f]+)\s+[^\n]*?\[size=(\d+)([KMG]?)\]',
                devices[0]):
            bars[int(index)] = (int(address, 16), int(size) << {'': 0, 'K': 10, 'M': 20, 'G': 30}[suffix.upper()])
        if 0 not in bars or bars[0][1] != BAR0_SIZE:
            raise ValueError(f'{lspci}: no 16 MiB BAR0 for the GTX 1060')
        return bars

    bases = {event.phys for event in records(path)
             if event.kind == 'MAP' and event.length == BAR0_SIZE}
    if len(bases) != 1:
        raise ValueError(f'{path}: expected one distinct 16 MiB MAP base; give --lspci')
    print(f'{path}: BAR0 inferred from 16 MiB MAP; other BARs unattributed', file=sys.stderr)
    return {0: (bases.pop(), BAR0_SIZE)}


def events(path, lspci=None):
    """Yield (phase, bar, BAR-relative offset, record) in capture order."""
    bars = bar_ranges(path, lspci)
    phase = 'before-first-marker'
    maps = {}
    for event in records(path):
        bar, offset = None, None
        if event.kind == 'MARK':
            phase = event.text
        elif event.kind == 'LOSS':
            print(f'{path}:{event.line}: {event.text} Capture is incomplete.', file=sys.stderr)
        elif event.kind in ('R', 'W', 'UNKNOWN', 'MAP'):
            for index, (base, size) in bars.items():
                if base <= event.phys < base + size:
                    bar, offset = index, event.phys - base
                    break
            if event.kind == 'MAP':
                maps[event.map_id] = (bar, offset, event.length)
        elif event.kind == 'UNMAP':
            mapped_bar, start, length = maps.pop(event.map_id, (None, None, 0))
            if mapped_bar == 0 and start < 0x10b000 and start + length > 0x10a000:
                bar = 0
        yield phase, bar, offset, event


def show_phases(trace):
    phase = 'before-first-marker'
    bars, units = Counter(), Counter()

    def emit():
        print(f'[{phase}]')
        for counts, indent in ((bars, '  '), (units, '    ')):
            for key in sorted({name for name, _ in counts}):
                print(f'{indent}{key:<17} R={counts[key, "R"]} W={counts[key, "W"]}')

    for current, bar, offset, event in trace:
        if event.kind == 'MARK':
            emit()
            phase = current
            bars.clear()
            units.clear()
        elif event.kind in ('R', 'W'):
            bars['unattributed' if bar is None else f'BAR{bar}', event.kind] += 1
            if bar == 0:
                unit = next((name for lo, hi, name in UNITS if lo <= offset < hi), 'UNKNOWN')
                units[unit, event.kind] += 1
    emit()


def access_text(offset, event):
    return f'{event.kind}{event.width} {offset:#08x}=0x{event.value:0{event.width * 2}x}'


def show_regs(trace, bounds, wanted_phase):
    last, first, count = None, None, 0

    def emit():
        if first is not None:
            phase, offset, event = first
            suffix = f' x{count}' if count > 1 else ''
            print(f'{event.time} [{phase}] {access_text(offset, event)}{suffix}')

    for phase, bar, offset, event in trace:
        if event.kind in ('MARK', 'LOSS', 'UNMAP', 'UNKNOWN'):
            emit()
            last, first = None, None
        if bar != 0 or event.kind not in ('R', 'W') or not bounds[0] <= offset <= bounds[1]:
            continue
        if wanted_phase is not None and phase != wanted_phase:
            continue
        key = (offset, event.width, event.value, event.map_id)
        if event.kind == 'R' and key == last:
            count += 1
            continue
        emit()
        last = key if event.kind == 'R' else None
        first, count = (phase, offset, event), 1
    emit()


# pmu_dmem.rs + legacy_hal.rs (Falcon port I/O); envytools rnndb/falcon.xml
# DATA_INDEX gives the byte-address mask/stride and maximum port window.
DMEMC, DMEMD = 0x10a1c0, 0x10a1c4
DMEM_MASK = 0xfffc
AINC = {'W': 1 << 24, 'R': 1 << 25}
# GP107 HPQ/LPQ and MSGQ: pmu_fbq.rs; the other command indices and
# command tails: NVIDIA nvgpu include/nvgpu/hw/gp10b/hw_pwr_gp10b.h,
# pwr_pmu_queue_{head,tail}_r (Pascal family reference).
QUEUES = {
    **{0x10a4a0 + i * 4: (name, 'HEAD', 'W')
       for i, name in enumerate(('HPQ', 'LPQ', 'CMDQ2', 'CMDQ3'))},
    **{0x10a4b0 + i * 4: (name, 'TAIL', None)
       for i, name in enumerate(('HPQ', 'LPQ', 'CMDQ2', 'CMDQ3'))},
    0x10a4c8: ('MSGQ', 'HEAD', None),
    0x10a4cc: ('MSGQ', 'TAIL', 'R'),
}


def direct_frame(words, old, new):
    """Require both a complete header/payload and matching cursor advance.

    Header is unit, total byte size, ctrl flags, seq (pmu_fbq.rs
    command_header_with_scratch and pmu_reply.rs); direct queue rounds to a
    dword (pmu_queue.rs). Do not infer the base of a wrapped ring.
    """
    # pmu_fbq.rs ELEMENTS = 16; when both values could be FBQ slot
    # indices, cursor arithmetic alone cannot identify the transport.
    if old is None or old & 3 or new & 3 or not 0 <= old < new <= 0x10000 or new < 16:
        return None
    header = words.get(old)
    if not header or not header[0] or header[1] < 4:
        return None
    size = header[1]
    if old + ((size + 3) & ~3) != new:
        return None
    try:
        data = b''.join(words[addr] for addr in range(old, new, 4))[:size]
    except KeyError:
        return None
    for addr in range(old, new, 4):
        del words[addr]
    return data


def pmu_events(trace):
    """Yield (record, phase, text, optional (kind, frame)) in file order."""
    ports, cursors = {}, {}
    words = {'R': {}, 'W': {}}
    spans = {}

    def drain(key):
        event, phase, offset, data = spans.pop(key)
        port, direction = key
        return event, phase, f'DMEM {direction} port={port} @{offset:#x}: {data.hex()}', None

    def drains(port=None):
        for key in list(spans):
            if port is None or key[0] == port:
                yield drain(key)

    def invalidate():
        ports.clear()
        cursors.clear()
        for memory in words.values():
            memory.clear()

    for phase, bar, offset, event in trace:
        if event.kind in ('MARK', 'LOSS') or (event.kind == 'UNMAP' and bar == 0):
            yield from drains()
            if event.kind != 'MARK':
                invalidate()
            continue
        if bar != 0:
            continue
        if event.kind == 'UNKNOWN':
            # Exact opcode/width are unavailable. Discard PMU state rather
            # than letting an unobserved pointer advance label a later word.
            if 0x10a000 <= offset < 0x10b000:
                yield from drains()
                invalidate()
            continue
        if event.kind not in ('R', 'W'):
            continue
        value = event.value
        if DMEMC <= offset < DMEMC + 8 * 8 and (offset - DMEMC) % 8 in (0, 4):
            port, lane = divmod(offset - DMEMC, 8)
            if event.width != 4:
                yield from drains(port)
                ports.pop(port, None)
                for memory in words.values():
                    memory.clear()
                yield event, phase, f'DMEM {event.kind} port={port} unknown (non-dword I/O)', None
                continue
            if lane == 0:
                # pmu_dmem.rs PORT_ERROR. Do not retain bytes from a failed
                # protected operation as queue evidence.
                if value & 0xe0000000:
                    yield from drains(port)
                    ports.pop(port, None)
                    for memory in words.values():
                        memory.clear()
                elif event.kind == 'W' or ports.get(port) != (value & DMEM_MASK, value & 0x1f000000):
                    yield from drains(port)
                    ports[port] = value & DMEM_MASK, value & 0x1f000000
                if event.kind == 'W':
                    yield event, phase, (f'DMEMC port={port} addr={value & DMEM_MASK:#x} '
                                         f'AINCW={bool(value & AINC["W"]):d} '
                                         f'AINCR={bool(value & AINC["R"]):d} raw={value:#010x}'), None
                continue
            if port not in ports:
                yield event, phase, f'DMEM {event.kind} port={port} unknown addr value={value:#010x}', None
                continue
            address, control = ports[port]
            data = value.to_bytes(4, 'little')
            words[event.kind][address] = data
            if event.kind == 'W':
                words['R'].pop(address, None)
            key = port, event.kind
            previous = spans.get(key)
            if previous is not None and previous[2] + len(previous[3]) == address:
                previous[3].extend(data)
            else:
                if previous is not None:
                    yield drain(key)
                spans[key] = (event, phase, address, bytearray(data))
            if control & AINC[event.kind]:
                # Without a verified live DMEM limit, don't infer wrapping.
                if address == DMEM_MASK:
                    ports.pop(port)
                else:
                    ports[port] = address + 4, control

        if offset in QUEUES and event.width == 4:
            name, cursor, capture = QUEUES[offset]
            old = cursors.get(offset)
            cursors[offset] = value
            if event.kind == 'W' or old != value:
                yield event, phase, f'{name} {cursor} {access_text(offset, event)}', None
            if event.kind == 'W' and capture and old != value:
                frame = direct_frame(words[capture], old, value)
                if frame is None:
                    yield event, phase, f'{name}: packet not resolved (FBQ cursor, wrap, or missing DMEM evidence)', None
                else:
                    kind = 'CMD' if capture == 'W' else 'MSG'
                    unit, size, ctrl, seq = frame[:4]
                    yield event, phase, (f'{kind} {name} @{old:#x} unit={unit:#04x} size={size} '
                                         f'ctrl={ctrl:#04x} seq={seq:#04x} payload={frame[4:].hex()}'), (kind, frame)
    yield from drains()


def show_pmu(trace):
    for event, phase, text, _ in sorted(pmu_events(trace), key=lambda row: row[0].line):
        print(f'{event.time} [{phase}] {text}')


# Checklist labels cite report sections, with supplemental source where the
# report identifies a block but does not yet know the exact register sequence.
M5B = 'm5b-power-rea.md'
M5B2 = 'm5b2-power-rea.md'
M5B3 = 'm5b3-power-rea.md'
M7 = 'm7a-mclk-rea.md'
M9 = 'm9a-display-rea.md'
HEAP = 'm2g-heap-layout.md §Lab capture checklist'
IRQ = 'm2h-interrupt-latency.md §5'

# (source, question, BAR0 offsets); a group preserves inter-register order.
REGISTER_CHECKS = (
    (f'{M5B} §Load; {M5B2} §Rich status and transport; {M5B3} §Board groups and PMGR_LOAD',
     'PMU command and message cursors (pmu_fbq.rs; GP10B hw_pwr_gp10b.h)', QUEUES),
    (f'{M5B} §Load; {M5B3} §Board groups and PMGR_LOAD',
     'PMU DMEM port accesses (pmu_dmem.rs; falcon.xml)',
     tuple(DMEMC + i * 8 + lane for i in range(8) for lane in (0, 4))),
    (f'{M7} §2', 'REFMPLL source mux and conditional preceding write', (0x1373f0, 0x1373f4)),
    (f'{M7} §2', 'DRAMPLL control/coefficients and PLL lock', (0x132000, 0x132004, 0x137390)),
    (f'{M7} §2', 'Clock descriptor candidates (not a proven GP106 script)',
     (0x137190, 0x137294, 0x137304, 0x1373f4, 0x9a0e00, 0x9a0e04, 0x9a0e20, 0x9a0e24)),
    (f'{M7} §§2–5', 'FBPA broadcast timing/MRS/training candidates (gddr5x_timings.rs; exact MRS unknown)',
     range(0x9a0000, 0x9a1000)),
    (f'{M9} §§1.1,2.1,4.2', 'Display fuse gates, FE IP version, instance and EVO init',
     (0x021c04, 0x1373a0, 0x610018, 0x610010, 0x610014, *range(0x610700, 0x6107c0, 8))),
    (f'{M9} §§1.1,2.2–2.3', 'EVO Core/Base/Overlay DMA PUT/GET and Overlay/Cursor PIO',
     (*(base + reg for base in range(0x640000, 0x649000, 0x1000) for reg in (0, 4)),
      *range(0x64d000, 0x655000))),
    (f'{M9} §§2.3,4.2', 'PDISP/SOR/head/SUPERVISOR candidate window (exact VPLL/vblank sequence unknown)',
     range(0x610000, 0x628000)),
    (f'{M9} §4.2', 'DPU Falcon (necessity unresolved)', range(0x627000, 0x628000)),
    (f'{M9} §2.3', 'SOR mux/power/sequence and head control/timing candidates (display_channels.rs)',
     (0x612000, *(base + head * 0x800 for head in range(4) for base in
                  (0x610038, 0x616340, 0x616360, 0x616364, 0x6163c8)),
      *(base + sor * 0x800 for sor in range(4) for base in (0x620004, 0x620018, 0x62002c, 0x620030)))),
    (f'{M9} §§2.3–2.4,4.2', 'DDC/DP AUX candidates (Nouveau auxgm200.c, dp_aux.rs, '
     'engine_bodies_more.rs; 0x402c is a class)',
     (0xdc60, 0xdc68, *range(0xd930, 0xdb60, 4), *range(0xe400, 0xe680, 4))),
    (HEAP, 'FB size / LTC / comptags', (0x100ce0, 0x12006c, 0x17e3f4)),
    (HEAP, 'Fault/BAR2', (0x2a78,)),
    (HEAP, 'DRAM extra: RAM type [3:0] and type-7 config ([25:24], [15:12] of 0x9a0204)',
     (0x9a0590, 0x9a0200, 0x9a0204)),
    (HEAP, 'GR topology: GPC counts and PPC masks (gr_init.rs: MAX_GPCS and ppc_masks)',
     (0x409604, *(0x502608 + gpc * 0x8000 for gpc in range(6)),
      *(0x500c30 + gpc * 0x8000 + ppc * 4 for gpc in range(6) for ppc in range(3)))),
    (HEAP, 'VPR/WPR raw indexed accesses (look for WPR selectors 2–5; raw only)', (0x100cd0, 0x100cd4)),
    (IRQ, 'PTOP device-info records (legacy_hal.rs: 64 entries)', range(0x22700, 0x22800, 4)),
    (IRQ, 'PMC pending, enable and SET/CLEAR (stall and non-stall)',
     (0x100, 0x104, 0x140, 0x144, 0x160, 0x164, 0x180, 0x184)),
    (IRQ, 'Non-stall order: PMC1, GR and CE status/enable/W1C and FIFO bit 31 W1C',
     (0x104, 0x400120, 0x400124, 0x2100,
      *(0x104400 + i * 0x80 + reg for i in range(8) for reg in (0xc, 0x10)))),
    (IRQ, 'Stall order: runlist submit/progress/IRQ, GR trap/FIFO access and MMU PDB/invalidate/status',
     (0x100, 0x2270, 0x2274, *range(0x2284, 0x2304, 8), 0x2100, 0x2140, 0x2a00,
      0x400100, 0x400704, 0x400708, 0x400500, 0x100cb8, 0x100cec, 0x100cbc, 0x100c80)),
    (IRQ, 'MSI rearm candidate relative to PMC sampling and ack', (0x100, 0x104, 0x88704)),
)

# Not BAR0 offsets: retain requests the trace alone cannot resolve, so that a
# negative result is never confused with a negative stock observation.
OTHER_CHECKS = (
    (f'{M5B} §§Query,Board image and construction,Load; {M5B2} §Rich status and transport',
     'PMGR a612/a613, ROM/device topology and I²C routing; compare idle/loaded sensor samples; '
     'rich class 0x28 operation 0/copy-out 1, surface 0x38690 length 0xe20 (alternate 0x52bf70 / 0x4220)'),
    (f'{M5B3} §Board groups and PMGR_LOAD; {M5B2} §Why a monitor-only load is not established',
     'Signed PMGR SET wire order and replies (class/surface/length: 0x2a/0x1b6e0/0x210, '
     '0x26/0x1b0d0/0x610, 0x27/0x132b0/0x7e20, 0x28/0x203b0/0x3240, 0x29/0x1bcf0/0x46c0; '
     'other groups unknown), readiness/hold/release, unit 0x18 function 2 LOAD mask, function 3 '
     'and post-load notification 9; FBQ request/surface bytes and internal host state not attributed'),
    (f'{M7} §§1–5', 'SEQ unit 0x02 request selectors 0/1, script surface 0x206f60 and results 0x207660; '
     'WRITE_REG opcode 0x21, wait/guard/training/MRS and rollback sequence, ROM-selected timings, '
     'P8→P0 and P0→P8 measured clocks, voltage/LPWR pre/post ordering and result (not host MMIO alone)'),
    (f'{M9} §§2.1–2.4,4.2', 'VGA/GOP handoff, pushbuffer/notifier/UPDATE and NV0073/NV5070 controls, '
     'DCB/connector/EDID/link training and scanout backing (BAR1 activity alone is not ownership)'),
    (HEAP, 'POST/HAL/effective RAM and compression sizing path; Fault/BAR2 ranges, registry and '
     'GPU/KernelGmmu aperture predicates; DRAM extra software fields and RMBug1848110War'),
    (HEAP, 'Display object/instance bytes and head count, VGA/EFI ownership and physical ranges; '
     'GR post-discovery caps, Graphics and Falcon fields, descriptor sizes and FECS MAIN byte count'),
    (HEAP, 'PMA flags, region table/heap bounds/eligibility and all exclusions; decoded live stock WPR '
     'interval and replacement snapshot/teardown (requires selector and ownership evidence)'),
    (IRQ, 'Effective MSI vs INTx, PCI mode and IRQ counters; ioctl-window alignment, '
     'NVOS64 0x79 and 0x21 hMemory, poll/fd readiness, USERD progress and semaphore/notifier state'),
)


def show_checklist(trace):
    hits = defaultdict(dict)
    observed = defaultdict(list)
    seen_offsets = defaultdict(set)
    # Index small/fixed sets. Keep large contiguous windows as O(1) range tests.
    fixed, windows = defaultdict(list), []
    for i, (_, _, offsets) in enumerate(REGISTER_CHECKS):
        if isinstance(offsets, range):
            windows.append((i, offsets))
        else:
            for offset in offsets:
                fixed[offset].append(i)

    phase_id = 0

    def collect():
        nonlocal phase_id
        for row in trace:
            phase, bar, offset, event = row
            if event.kind == 'MARK':
                phase_id += 1
            if bar == 0 and event.kind in ('R', 'W'):
                for i in (*fixed.get(offset, ()), *(i for i, offsets in windows if offset in offsets)):
                    key = phase_id, offset, event.kind, event.width
                    if event.kind == 'W' or hits[i].get(key) != event.value:
                        seen_offsets[i].add(offset)
                        observed[i].append((phase, event.time, access_text(offset, event)))
                    # A write can change the next read even if its value is unchanged.
                    if event.kind == 'W':
                        hits[i].pop((phase_id, offset, 'R', event.width), None)
                    hits[i][key] = event.value
            yield row

    decoded = defaultdict(list)
    for event, phase, text, packet in pmu_events(collect()):
        if packet is None:
            continue
        kind, frame = packet
        label = None
        if frame[0] == 0x18:
            label = 'PMGR unit 0x18 packet candidates (inner RPC not inferred)'
        if kind == 'MSG' and len(frame) >= 7 and frame[5:7] in (b'\x18\x00', b'\x18\x01'):
            label = f'PMGR event candidate kind {frame[6]} (outer bytes 5,6)'
        if kind == 'CMD' and frame[0] == 0x02:
            label = 'SEQ unit 0x02 command candidates (surface script not inferred)'
        if label is not None:
            decoded[label].append((event.line, f'  {event.time} [{phase}] {text}'))

    for i, (source, title, offsets) in enumerate(REGISTER_CHECKS):
        rows = observed[i]
        print(f'{source}: {title}: {"" if rows else "not seen"}'.rstrip())
        for phase, time, text in rows:
            print(f'  {time} [{phase}] {text}')
        if rows and not isinstance(offsets, range):
            missing = set(offsets) - seen_offsets[i]
            if missing and len(offsets) <= 64:
                print('  not seen: ' + ', '.join(f'{offset:#08x}' for offset in sorted(missing)))
    for source, label in (
            (f'{M5B} §Load; {M5B3} §Board groups and PMGR_LOAD',
             'PMGR unit 0x18 packet candidates (inner RPC not inferred)'),
            (f'{M5B3} §Events and fail-safe disposition',
             'PMGR event candidate kind 0 (outer bytes 5,6)'),
            (f'{M5B3} §Events and fail-safe disposition',
             'PMGR event candidate kind 1 (outer bytes 5,6)'),
            (f'{M7} §1', 'SEQ unit 0x02 command candidates (surface script not inferred)')):
        print(f'{source}: {label}: {"" if decoded[label] else "not seen"}'.rstrip())
        for _, text in sorted(decoded[label]):
            print(text)
    for source, title in OTHER_CHECKS:
        print(f'{source}: {title}: not seen (requires separate evidence)')


def parse_range(text):
    try:
        lo, hi = (int(part, 16) for part in text.split('-'))
    except ValueError as exc:
        raise argparse.ArgumentTypeError('expected inclusive hex BAR0 range A-B') from exc
    if not 0 <= lo <= hi < BAR0_SIZE:
        raise argparse.ArgumentTypeError('range must be ascending within BAR0 (0-ffffff)')
    return lo, hi


def write_sequence(trace, bounds, wanted_phase):
    return [access_text(offset, event) for phase, bar, offset, event in trace
            if bar == 0 and event.kind == 'W' and bounds[0] <= offset <= bounds[1]
            and (wanted_phase is None or phase == wanted_phase)]


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest='command', required=True)
    for name in ('phases', 'pmu', 'regs', 'checklist', 'diff'):
        command = commands.add_parser(name)
        command.add_argument('trace', type=Path)
        command.add_argument('--lspci', type=Path, help='guest lspci -nnvvv output (default: sibling lspci.txt)')
        if name == 'diff':
            command.add_argument('other', type=Path)
            command.add_argument('--lspci-b', type=Path, help='guest PCI listing for second capture')
        if name in ('regs', 'diff'):
            command.add_argument('--range', required=True, type=parse_range)
            command.add_argument('--phase', help='limit to one named MARK phase')
    opts = parser.parse_args(argv)
    trace = events(opts.trace, opts.lspci)
    try:
        if opts.command == 'phases':
            show_phases(trace)
        elif opts.command == 'pmu':
            show_pmu(trace)
        elif opts.command == 'regs':
            show_regs(trace, opts.range, opts.phase)
        elif opts.command == 'checklist':
            show_checklist(trace)
        else:
            a = write_sequence(trace, opts.range, opts.phase)
            b = write_sequence(events(opts.other, opts.lspci_b), opts.range, opts.phase)
            for line in difflib.unified_diff(a, b, str(opts.trace), str(opts.other), lineterm=''):
                print(line)
            if a == b:
                print(f'no write-sequence differences ({len(a)} writes)')
    except (OSError, ValueError) as exc:
        parser.error(str(exc))
    return 0


if __name__ == '__main__':
    sys.exit(main())
