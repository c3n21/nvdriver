#!/usr/bin/env python3
"""Read-only GP106 display event log for Linux mmiotrace format 20070824."""

import argparse
from collections import Counter, defaultdict
from pathlib import Path
import struct
import sys

import dp_aux_decode as aux
from mmiotrace_analyze import access_text, events


M9A = 'm9a-display-rea.md'
M9E = 'm9e-display-trace.md'
DC = 'display_channels.rs:regs'
NVKM = 'Linux v6.12 nouveau/disp/'
GP102 = NVKM + 'gp102.c'
GF119 = NVKM + 'gf119.c'
RING_BYTES = 0x1000  # gp102_disp_{core,dmac}_func -> nv50_disp_dmac_push

# Exact register names or descriptive labels. Window membership below is not
# evidence for the semantics (or even existence) of all registers in the bank.
REGS = {
    0x610010: ('Core', 'FE_INST_MEM0', M9A + ' §2.1'),
    0x610014: ('Core', 'FE_INST_MEM1', M9A + ' §2.1'),
    0x610018: ('Core', 'FE_IP_VER', M9A + ' §2.1'),
    0x610088: ('IRQ', 'interrupt summary', GF119),
    0x61008c: ('IRQ', 'channel event status/ack', GF119),
    0x61009c: ('IRQ', 'channel error status/ack', GF119),
    0x6100ac: ('IRQ', 'SUPERVISOR status/ack', M9E + ' §3'),
    0x6100b0: ('IRQ', 'SUPERVISOR interrupt mask', GF119),
    0x6101d0: ('IRQ', 'SUPERVISOR latch control', M9E + ' §3'),
    0x612000: ('SOR', 'FE_SOR_CLK_MUX', DC),
    0x613300: ('Head[3]', 'RG/clk', M9E + ' §3'),
    0x617e00: ('SOR[2]', 'DP link control', M9E + ' §3'),
    0x617e18: ('SOR[2]', 'SUPERVISOR-stage control', M9E + ' §3'),
    0x617ef0: ('SOR[2]', 'DP link control', M9E + ' §3'),
    0x619494: ('Core', 'SUPERVISOR_1 clear', M9E + ' §3'),
    0x61d110: ('SOR[2]', 'DP lane drive/padctl', M9E + ' §3'),
    0x61d12c: ('SOR[2]', 'DP lane drive/padctl', M9E + ' §3'),
    0x61d1e0: ('SOR[2]', 'DP TPG', M9E + ' §3'),
    0x627100: ('DPU', 'CPUCTL', M9E + ' §3'),
    0x627130: ('DPU', 'CPUCTL_ALIAS', M9E + ' §3'),
    0x6271c0: ('DPU', 'DMEMC', M9E + ' §3'),
    0x6271c4: ('DPU', 'DMEMD', M9E + ' §3'),
    0xdc60: ('AUX IRQ', 'INTR_EN_AUX', M9E + ' §1.2'),
    0xdc68: ('AUX IRQ', 'INTR_AUX', M9E + ' §1.2'),
}

CORE_METHODS = {
    0x80: 'UPDATE', 0x84: 'SET_NOTIFIER_CONTROL', 0x88: 'SET_CONTEXT_DMA_NOTIFIER',
}
HEAD_METHODS = {
    0x408: 'HEAD_SET_CONTROL', 0x414: 'RASTER_SIZE', 0x418: 'RASTER_SYNC_END',
    0x41c: 'RASTER_BLANK_END', 0x420: 'RASTER_BLANK_START',
    0x450: 'PIXEL_CLOCK_FREQUENCY', 0x454: 'PIXEL_CLOCK_CONFIGURATION',
    0x458: 'PIXEL_CLOCK_FREQUENCY_MAX', 0x494: 'CONTROL_OUTPUT_SCALER',
    0x4b8: 'VIEWPORT_SIZE_IN', 0x4c0: 'VIEWPORT_SIZE_OUT', 0x4d0: 'BASE_CHANNEL_USAGE_BOUNDS',
}
BASE_METHODS = {
    0x80: 'UPDATE', 0x84: 'SET_PRESENT_CONTROL', 0xa4: 'SET_CONTEXT_DMA_NOTIFIER',
    0xc0: 'SET_CONTEXT_DMAS_ISO(0)', 0x400: 'SURFACE_SET_OFFSET(0,0)',
    0x408: 'SURFACE_SET_SIZE(0)', 0x40c: 'SURFACE_SET_STORAGE(0)',
    0x410: 'SURFACE_SET_PARAMS(0)',
}


def channel(ch):
    if ch == 0:
        return 'Core'
    for first, name in ((1, 'Base'), (5, 'Overlay'), (0xd, 'Overlay imm'), (0x11, 'Cursor')):
        if first <= ch < first + 4:
            return f'{name}[head {ch - first}]'
    return 'unknown'


def core_method(off):
    if 0x400 <= off < 0x1000:
        head, local = divmod(off - 0x400, 0x300)
        return f'Head[{head}]', HEAD_METHODS.get(local + 0x400, 'unknown'), M9A + ' §§1.2,2.3'
    if 0x200 <= off < 0x300:
        sor, local = divmod(off - 0x200, 0x20)
        return f'SOR[{sor}]', 'SOR_SET_CONTROL' if local == 0 else 'unknown', M9A + ' §2.3'
    # Nouveau's Pascal Core uses the gk104 method table and its GF119 IOR lists.
    for start, count, name in ((0x180, 3, 'DAC'), (0x300, 4, 'PIOR')):
        if start <= off < start + count * 0x20:
            return f'{name}[{(off - start) // 0x20}]', 'unknown', GP102 + ' / gf119.c method table'
    return 'Core', CORE_METHODS.get(off, 'unknown'), M9A + ' §§2.2,2.3'


def label(off):
    if off in REGS:
        return REGS[off]
    if aux.AUX_BASE - 0x10 <= off < aux.AUX_BASE - 0x10 + aux.MAX_PORTS * aux.AUX_STRIDE:
        port, reg = divmod(off - (aux.AUX_BASE - 0x10), aux.AUX_STRIDE)
        name = {0x20: 'ADDR', 0x24: 'CTRL', 0x28: 'STAT', 0x40: 'HYBRID_PADCTL'}.get(reg, 'unknown')
        if reg < 0x20 and reg % 4 == 0:
            name = f'DATA_{"OUT" if reg < 0x10 else "IN"}[{reg % 0x10 // 4}]'
        return f'AUX[{port}]', name, M9E + ' §1.2'
    if 0x660000 <= off < 0x661000:
        group, name, source = core_method(off - 0x660000)
        return f'EVO Core pending/{group}', name, f'{GF119} (shadow); {source} (method)'
    if 0x640000 <= off < 0x680000:
        ch, local = divmod(off - 0x640000, 0x1000)
        block = f'EVO USER ch{ch} {channel(ch)}'
        if ch < 9 and local in (0, 4):
            return block, 'PUT' if local == 0 else 'GET', M9A + ' §2.2'
        if ch == 0 and local >= 0x80:
            group, name, source = core_method(local)
            return f'EVO Core active/{group}', name, f'{GF119} (shadow); {source} (method)'
        return block, 'unknown', M9A + ' §§1.1,2.2'
    for base, n, names in (
        (0x610490, 17, {0: 'CHANNEL_CTL'}),
        (0x611490, 9, {4: 'PUSH_CFG', 8: 'DMA init +0x8 (unknown)', 12: 'DMA init +0xc (unknown)'}),
    ):
        if base <= off < base + n * 0x10:
            ch, reg = divmod(off - base, 0x10)
            # User IDs for PIO are control-slot IDs +4 (gp102_disp_{curs,oimm}).
            user = ch if ch < 9 else ch + 4
            return f'EVO CTL slot{ch} {channel(user)}', names.get(reg, 'unknown'), GP102
    if 0x617e00 <= off < 0x617f00:
        return 'SOR[2]', 'unknown', M9E + ' §3'
    for head in range(4):
        stride = 0x800 * head
        if off == 0x610038 + stride:
            return f'Head[{head}]', 'FE_HEAD_CTRL', DC
        if off in (0x6100bc + stride, 0x6100c0 + stride):
            return f'IRQ Head[{head}]', 'head interrupt status/ack' if off == 0x6100bc + stride else 'head interrupt enable', GF119
        if off in (0x610798 + stride, 0x61079c + stride):
            return f'Head[{head}]', 'channel control' if off == 0x610798 + stride else 'unknown', M9E + ' §3'
        if off == 0x6101d4 + 4 * head:
            return 'IRQ', 'SUPERVISOR latch data', M9E + ' §3 / ' + GF119
        if 0x614140 + stride <= off < 0x614160 + stride:
            name = 'VPLL programming' if off - (0x614140 + stride) in (0, 4, 0xc, 0x10) else 'unknown'
            return f'VPLL[{head}]', name, M9E + ' §§3,4'
        if 0x616000 + stride <= off < 0x616800 + stride:
            names = {0x340: 'RG_RASTER_ACTIVE', 0x360: 'RG_RASTER_V_EXTEND_HEIGHT_BP',
                     0x364: 'RG_RASTER_V_EXTEND_HEIGHT_FP', 0x3c8: 'RG_RASTER_V_EXTEND_MULT'}
            return f'Head[{head}] RG', names.get(off - 0x616000 - stride, 'unknown'), DC
    if 0x619e04 <= off <= 0x619e3c:
        return 'Core/IMP', 'unknown (mempool window)', M9E + ' §3'
    if 0x61a000 <= off < 0x61b800:
        return 'DAC window', 'unknown', GF119 + ' (legacy bank; not proof of GP106 DAC)'
    if 0x61c000 <= off < 0x61e000:
        sor, reg = divmod(off - 0x61c000, 0x800)
        names = {0x118: 'SF_DP_STREAM_CTL_TS', 0x120: 'SF_DP_STREAM_CTL_SLOTS',
                 0x130: 'SF_DP_LINKCTL', 0x14c: 'SF_DP_STREAM_CTL_ALLOC'}
        return f'SOR[{sor}] DP/SF', names.get(reg, 'unknown'), DC
    if 0x620000 <= off < 0x622000:
        sor, reg = divmod(off - 0x620000, 0x800)
        names = {4: 'SOR_CAP', 0x18: 'SOR_SEQ_CTL', 0x2c: 'SOR_PWR', 0x30: 'SOR_SET_CONTROL'}
        return f'SOR[{sor}] SF', names.get(reg, 'unknown'), DC
    if off == 0x62502c:
        return 'Core/IHUB', 'unknown (SUPERVISOR_2 work)', M9E + ' §3 / ' + DC
    if 0x627000 <= off < 0x628000:
        return 'DPU', 'unknown', M9E + ' §3'
    if 0x610000 <= off < 0x640000:
        return 'PDISP', 'unknown', 'mmiotrace_analyze.py:UNITS'
    return None


class Pushbuffers:
    """Use explicit channel-to-map evidence, never guess from BAR addresses."""

    def __init__(self, bindings):
        self.bindings = bindings
        self.maps = {}
        self.put = {}
        self.writes = defaultdict(dict)

    def map(self, bar, rec):
        if rec.map_id not in self.bindings.values():
            return
        self.unmap(rec.map_id)
        if bar in (1, 3) and rec.length >= RING_BYTES and rec.phys % 4 == 0:
            self.maps[rec.map_id] = rec.phys

    def unmap(self, ident):
        self.maps.pop(ident, None)
        for ch, map_id in self.bindings.items():
            if ident == map_id:
                self.writes.pop(ch, None)

    def write(self, rec):
        # Only writes through the evidenced map count. If another alias touches
        # those physical bytes, drop them rather than use a stale value.
        for ch, ident in self.bindings.items():
            base = self.maps.get(ident)
            if base is None or rec.phys >= base + RING_BYTES or rec.phys + rec.width <= base:
                continue
            for i, value in enumerate(rec.value.to_bytes(rec.width, 'little')):
                pos = rec.phys - base + i
                if 0 <= pos < RING_BYTES:
                    if ident == rec.map_id:
                        self.writes[ch][pos] = value
                    else:
                        self.writes[ch].pop(pos, None)

    def update(self, ch, end):
        begin = self.put.get(ch)
        self.put[ch] = end
        if begin is None:
            self.writes[ch].clear()
            return ['unknown PUT baseline']
        if begin == end:
            return []
        span = f'{begin:#x} -> {end:#x}'
        captured = self.writes.pop(ch, {})
        ident = self.bindings.get(ch)
        if end < begin:
            return [f'{span}: wrap/reset not decoded']
        if begin % 4 or end % 4 or end > RING_BYTES:
            return [f'{span}: not an aligned bounded ring interval']
        if ident is None:
            return [f'{span}: no proven BAR1/BAR3 binding']
        if ident not in self.maps:
            return [f'{span}: map {ident} not live']
        if (missing := next((i for i in range(begin, end) if i not in captured), None)) is not None:
            return [f'{span}: missing bytes (first at ring +{missing:#x}, map {ident})']
        image = bytes(captured[i] for i in range(begin, end))
        try:
            methods = list(push_methods(image))
        except ValueError as exc:
            return [f'{span}: {exc}']
        lines = [f'{span}: {len(methods)} method write(s) (supplied map {ident}; NVIDIA EVO class DMA headers)']
        for method, data in methods:
            if ch == 0:
                group, name, source = core_method(method)
            elif ch <= 4:
                group, name, source = channel(ch), BASE_METHODS.get(method, 'unknown'), M9A + ' §§2.2,2.3'
            else:
                group, name, source = channel(ch), 'unknown', M9A + ' §1.1'
            lines.append(f'  {method:#06x} {group} {name} = {data:#010x} [{source}]')
        return lines


def push_methods(image):
    # Public NVIDIA cl987d.h / cl927c.h / cl917e.h: DMA_OPCODE 31:29,
    # DMA_METHOD_COUNT 27:18, DMA_METHOD_OFFSET 11:2 (shown as a byte offset).
    # Do not try to follow jumps or change subdevice state from this linear span.
    words = struct.unpack(f'<{len(image) // 4}I', image)
    i = 0
    while i < len(words):
        header = words[i]
        opcode, count, method = header >> 29, (header >> 18) & 0x3ff, header & 0xffc
        addr_step = 4 if opcode == 0 else 0
        if (opcode not in (0, 2) or header & 0x1003f003 or not count
                or method + addr_step * (count - 1) > 0xffc):
            raise ValueError(f'unsupported packet header {header:#010x} at span +{i * 4:#x}')
        i += 1
        if i + count > len(words):
            raise ValueError('incomplete method packet')
        for step in range(count):
            yield method + step * addr_step, words[i + step]
        i += count


def aux_notes(packets):
    for t in aux.decode_accesses(packets)[0]:
        name = aux.CMD_NAMES.get(t['cmd'], f"CMD{t['cmd']}")
        reply = aux.REPLY_NAMES.get(t['reply'], 'reply unknown')
        addr = aux.decode_dpcd_label(t['cmd'], t['addr'])
        data = t['data'].hex(' ') if t['data'] else '-'
        if t['addr'] == 0x50 and t['cmd'] in (1, 5):
            data = f"EDID {len(t['data'])}B redacted"
        err = f" ERR={t['err']:#x}" if t['err'] else ''
        yield t['line'], f"{name} {addr} -> {reply}{err} data=[{data}] [dp_aux_decode.py]"


def collect(trace, lspci, phase, bindings):
    pb = Pushbuffers(bindings)
    shown, requests = [], []
    notes, counts = {}, Counter()
    active = found = False
    aux_runs = []
    for current, bar, off, rec in events(trace, lspci):
        if rec.kind == 'MARK':
            if active:
                shown.append((rec, None, f'END {phase} (MARK {rec.text})'))
                break
            if current == phase:
                active = found = True
                shown.append((rec, None, f'BEGIN {phase}'))
        elif rec.kind == 'LOSS':
            pb = Pushbuffers(bindings)
            if active:
                aux_runs.append(requests)
                requests = []
                shown.append((rec, None, rec.text))
        elif rec.kind == 'MAP':
            pb.map(bar, rec)
            if active and bar in (1, 3):
                shown.append((rec, None, f'BAR{bar} MAP {rec.map_id} +{off:#x} len={rec.length:#x}'))
        elif rec.kind == 'UNMAP':
            if active and rec.map_id in pb.maps:
                shown.append((rec, None, f'pushbuffer UNMAP {rec.map_id}'))
            pb.unmap(rec.map_id)
        elif active and rec.kind == 'UNKNOWN' and rec.map_id in pb.maps:
            shown.append((rec, None, f'UNKNOWN access in pushbuffer map {rec.map_id}; binding invalidated'))
            pb.unmap(rec.map_id)
        elif active and rec.kind in ('R', 'W'):
            if bar in (1, 3):
                counts[f'BAR{bar} aperture', rec.kind] += 1
            if rec.kind == 'W' and bindings:
                pb.write(rec)
            if bar != 0 or (tag := label(off)) is None:
                continue
            block, name, source = tag
            counts[block, rec.kind] += 1
            detail = ''
            if off == 0x6100ac and rec.width == 4 and rec.value & 7:
                bits = '/'.join(f'SUPERVISOR_{i + 1}' for i in range(3) if rec.value & (1 << i))
                name = f'{bits} {"status" if rec.kind == "R" else "ack"}'
            if block.startswith('AUX[') and rec.width == 4:
                requests.append((rec.line, rec.kind, float(rec.time), off, rec.value))
            if name == 'PUT' and rec.width == 4 and rec.kind == 'W':
                delta = pb.update((off - 0x640000) // 0x1000, rec.value)
                if delta:
                    detail = ' | ' + '\n    '.join(delta)
            shown.append((rec, off, f'[{block}] {access_text(off, rec)} {name} [{source}]{detail}'))
    if not found:
        raise ValueError(f'{trace}: no MARK {phase}')
    for run in (*aux_runs, requests):
        notes.update(aux_notes(run))
    return shown, notes, counts


def render(shown, notes):
    i = 0
    while i < len(shown):
        rec, off, text = shown[i]
        end = i + 1
        if rec.kind == 'R':
            while end < len(shown):
                other, other_off, _ = shown[end]
                if (other.kind, other_off, other.value, other.width, other.map_id) != (
                        'R', off, rec.value, rec.width, rec.map_id):
                    break
                end += 1
        suffix = f' x{end - i} (through {shown[end - 1][0].time})' if end > i + 1 else ''
        if rec.line in notes:
            suffix += f' | {notes[rec.line]}'
        print(f'{rec.time} L{rec.line} {text}{suffix}')
        i = end


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('trace', type=Path)
    ap.add_argument('--phase', default='modeset', help='start MARK (default: modeset), stop at the next MARK')
    ap.add_argument('--lspci', type=Path, help='captured PCI regions; defaults to sibling lspci.txt')
    ap.add_argument('--push-map', action='append', default=[], metavar='CHANNEL:MAP_ID',
                    help='externally verified BAR1/3 map starting at the channel ring (repeatable)')
    args = ap.parse_args()
    bindings = {}
    for arg in args.push_map:
        try:
            ch, ident = (int(field, 0) for field in arg.split(':'))
            if not 0 <= ch < 9 or ident < 0 or ch in bindings or ident in bindings.values():
                raise ValueError
        except ValueError:
            ap.error(f'invalid or duplicate DMA CHANNEL:MAP_ID: {arg}')
        bindings[ch] = ident
    try:
        shown, notes, counts = collect(args.trace, args.lspci, args.phase, bindings)
    except (OSError, ValueError) as exc:
        ap.error(str(exc))
    render(shown, notes)
    print(f'\nCounts (raw accesses before poll collapse; {len(notes)} completed AUX requests):')
    if len(shown) < 2 or shown[-1][0].kind != 'MARK':
        print(f'{args.trace}: no closing MARK; phase extends to EOF', file=sys.stderr)
    for block in sorted({block for block, _ in counts}):
        print(f'{block}: R={counts[block, "R"]} W={counts[block, "W"]}')


if __name__ == '__main__':
    main()
