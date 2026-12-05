#!/usr/bin/env python3
"""Execute the stock 580.178.04 PCIe link-speed path in Unicorn; never touch a GPU.

Runs the original instructions of _nv017755rm (OBJBIF +0x468), _nv017105rm
(+0x470), _nv017318rm (+0x528) and _nv017323rm (+0x530) from
nv-kernel.o_binary in private emulator RAM. These four are the bodies the
OBJBIF HAL binders _nv005948rm/_nv005949rm select for chip HAL index 0x20
(GP106) and 0x23 (GV100) alike (see reports/gp106/m3-pcie-rea.md).

Every other callee is a recording stub: BAR0 read/write (_nv053907rm,
_nv053912rm, _nv049698rm), GPU+0x210 configuration read (offset o is served
from the BAR0 mirror 0x88000+o), timer start/check (_nv059509rm,
_nv059505rm), the access validator _nv031156rm (returns 0), logging
(_nv047869rm, _nv046745rm) and the two policy callbacks OBJBIF +0x4a0/+0x4a8.
The device behind the stubs is the small scripted model below; the Rust test
in src/nvidia/src/gpu/xp_link_tests.rs implements the same model, replays
each scenario through nv_rs_core::gpu::xp_link and must reproduce the event
sequence, return status and OBJBIF fields recorded here. Evidence class [E].
"""

from __future__ import annotations

import argparse
import hashlib
from pathlib import Path
import struct
import sys
import warnings

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import inspect_native_gr_selection as base  # noqa: E402

ROOT = base.ROOT
OUT = ROOT / "src/nvidia/src/gpu/xp_link_vectors.rs"
TEXT, STUB, GPU, BIF, STACK, RMSTACK, STOP = (
    0x10000000, 0x20000000, 0x30000000, 0x31000000, 0x40000000, 0x41000000, 0x50000000)
EXECUTED = ["_nv017755rm", "_nv017105rm", "_nv017318rm", "_nv017323rm"]
STUBS = ["_nv053907rm", "_nv053912rm", "_nv049698rm", "_nv059509rm", "_nv059505rm",
         "_nv031156rm", "_nv047869rm", "_nv046745rm", "__x86_indirect_thunk_rax"]
CFG_READ, CB_80, CB_100 = "gpu+0x210", "bif+0x4a0", "bif+0x4a8"
EXPIRED = 0x65


class Model:
    """Scripted register model; xp_link_tests.rs::Model mirrors it exactly."""

    def __init__(self, sc):
        self.regs = {0x88088: sc["cfg88"], 0x88150: sc["xv0"], 0x8b8c0: sc["cya"],
                     0x8c040: sc["link"]}
        self.idle_busy = sc["idle_busy"]       # reads of 0x8c040 still busy before phase 1
        self.busy = sc["busy"]                 # reads still busy after each trigger
        self.lag = sc["lag"]                   # non-trigger 0x8c040 writes that do not stick
        self.succeed = sc["succeed"]           # trigger number that trains (0 = never)
        self.expire = sc["expire"]             # checks per timer before expiry (0 = never)
        self.pending = 0
        self.triggers = 0
        self.checks = 0

    def read(self, off):
        value = self.regs.get(off, 0)
        if off == 0x8c040:
            if self.idle_busy:
                self.idle_busy -= 1
                return value | 0x10
            if self.pending:
                self.pending -= 1
                return value | 1
        return value

    def write(self, off, value):
        if off == 0x8c040 and value & 0xF == 1:
            self.triggers += 1
            self.pending = self.busy
            self.regs[off] = value & ~0x1F
            if self.succeed and self.triggers >= self.succeed:
                rate = (value >> 18) & 3
                speed = {0: 3, 1: 2}.get(rate, 1)
                self.regs[0x88088] = (self.regs[0x88088] & ~0xF0000) | (speed << 16)
            return
        if off == 0x8c040 and self.lag:
            self.lag -= 1
            return
        self.regs[off] = value

    def timer_begin(self):
        self.checks = 0

    def timer_check(self):
        self.checks += 1
        return EXPIRED if self.expire and self.checks > self.expire else 0


SCENARIOS = [
    # name, requested mode, OBJBIF 954/955/9a8, GPU 4de5, device model
    dict(name="gen1_to_gen3_x16", mode=3, b954=1, b955=1, r9a8=0, g4de5=0,
         cfg88=(16 << 20) | (1 << 16), xv0=0, cya=0, link=0x80000, idle_busy=2, busy=3,
         lag=1, succeed=1, expire=0),
    dict(name="gen1_to_gen2_x8_4de5_saved_controls", mode=2, b954=1, b955=0, r9a8=0, g4de5=1,
         cfg88=(8 << 20) | (1 << 16), xv0=0x180, cya=0x10, link=0x80000, idle_busy=0, busy=1,
         lag=0, succeed=1, expire=0),
    dict(name="gen3_to_gen1_x4", mode=1, b954=1, b955=1, r9a8=3, g4de5=0,
         cfg88=(4 << 20) | (3 << 16), xv0=0x80, cya=4, link=0, idle_busy=0, busy=0,
         lag=0, succeed=1, expire=0),
    dict(name="third_attempt_trains", mode=3, b954=1, b955=1, r9a8=0, g4de5=0,
         cfg88=(16 << 20) | (1 << 16), xv0=0x100, cya=0, link=0x80000, idle_busy=0, busy=2,
         lag=0, succeed=3, expire=0),
    dict(name="eleven_attempts_fail", mode=3, b954=1, b955=1, r9a8=0, g4de5=0,
         cfg88=(16 << 20) | (1 << 16), xv0=0, cya=0, link=0x80000, idle_busy=0, busy=0,
         lag=0, succeed=0, expire=0),
    dict(name="timer_expiry_fails", mode=3, b954=1, b955=1, r9a8=0, g4de5=0,
         cfg88=(16 << 20) | (2 << 16), xv0=0, cya=0, link=0x40000, idle_busy=0, busy=50,
         lag=0, succeed=0, expire=6),
    dict(name="gen3_not_allowed_no_write", mode=3, b954=1, b955=0, r9a8=0, g4de5=0,
         cfg88=(16 << 20) | (1 << 16), xv0=0, cya=0, link=0x80000, idle_busy=0, busy=0,
         lag=0, succeed=1, expire=0),
    dict(name="already_at_speed", mode=1, b954=1, b955=1, r9a8=0, g4de5=0,
         cfg88=(16 << 20) | (1 << 16), xv0=0, cya=0, link=0x80000, idle_busy=0, busy=0,
         lag=0, succeed=1, expire=0),
    dict(name="stored_lower_forces_retrain", mode=3, b954=1, b955=1, r9a8=1, g4de5=0,
         cfg88=(16 << 20) | (3 << 16), xv0=0, cya=0, link=0, idle_busy=0, busy=0,
         lag=0, succeed=1, expire=0),
    dict(name="invalid_request_normalized", mode=7, b954=1, b955=1, r9a8=0, g4de5=0,
         cfg88=(16 << 20) | (1 << 16), xv0=0, cya=0, link=0x80000, idle_busy=0, busy=0,
         lag=0, succeed=1, expire=0),
]


def load(rm_object: Path):
    raw = rm_object.read_bytes()
    if hashlib.sha256(raw).hexdigest() != base.SHA:
        raise SystemExit(f"SHA-256 mismatch for {rm_object}")
    idx, text_bytes, _ro, symbols, rela = base._parse_elf64(raw)
    text_idx = idx[".text"]
    syms = {}
    for name, info, shndx, val, size in symbols:
        if name and name not in syms:
            syms[name] = (shndx, val, size)
    spans = {n: (syms[n][1], syms[n][1] + syms[n][2]) for n in EXECUTED}
    stub_addr = {n: STUB + 0x100 * i for i, n in enumerate(STUBS + [CFG_READ, CB_80, CB_100])}
    text = bytearray(text_bytes)
    for off, info, addend in rela:
        if not any(a <= off < b for a, b in spans.values()):
            continue
        name, _sinfo, shndx, sval, _ = symbols[info >> 32]
        kind = info & 0xFFFFFFFF
        if name in EXECUTED:
            target = TEXT + sval
        elif name in stub_addr:
            target = stub_addr[name]
        else:
            raise SystemExit(f"unexpected relocation to {name!r} (shndx {shndx}) at {off:#x}")
        value = target + addend
        if kind in (2, 4):
            value -= TEXT + off
            struct.pack_into("<i", text, off, value)
        elif kind in (10, 11):
            struct.pack_into("<I", text, off, value & 0xFFFFFFFF)
        else:
            raise SystemExit(f"unsupported relocation kind {kind} at {off:#x}")
    assert syms["_nv017755rm"][0] == text_idx
    return bytes(text), spans, stub_addr, {n: TEXT + v[0] for n, v in spans.items()}


def run(loaded, sc):
    from unicorn import UC_ARCH_X86, UC_HOOK_CODE, UC_MODE_64, Uc
    from unicorn import x86_const as X
    text, spans, stubs, entry = loaded
    by_addr = {a: n for n, a in stubs.items()}
    uc = Uc(UC_ARCH_X86, UC_MODE_64)
    for addr, size in ((TEXT, len(text)), (STUB, 0x10000), (GPU, 0x10000), (BIF, 0x2000),
                       (STACK, 0x10000), (RMSTACK, 0x10000), (STOP, 0x1000)):
        uc.mem_map(addr, (size + 0xFFF) & ~0xFFF)
    uc.mem_write(TEXT, text)
    uc.mem_write(STUB, b"\xcc" * 0x10000)
    model = Model(sc)
    events, logs = [], []
    gpu, bif = GPU, BIF
    uc.mem_write(gpu + 0x210, struct.pack("<Q", stubs[CFG_READ]))
    uc.mem_write(gpu + 0x4DE5, bytes([sc["g4de5"]]))
    for slot, name in ((0x470, "_nv017105rm"), (0x528, "_nv017318rm"), (0x530, "_nv017323rm")):
        uc.mem_write(bif + slot, struct.pack("<Q", entry[name]))
    uc.mem_write(bif + 0x4A0, struct.pack("<Q", stubs[CB_80]))
    uc.mem_write(bif + 0x4A8, struct.pack("<Q", stubs[CB_100]))
    uc.mem_write(bif + 0x954, bytes([sc["b954"], sc["b955"]]))
    uc.mem_write(bif + 0x9A8, struct.pack("<I", sc["r9a8"]))
    uc.mem_write(bif + 0x9AC, struct.pack("<I", 0))
    uc.mem_write(bif + 0x12C8, b"\xaa\xaa")

    def ret(value=None):
        if value is not None:
            uc.reg_write(X.UC_X86_REG_RAX, value & 0xFFFFFFFF)
        rsp = uc.reg_read(X.UC_X86_REG_RSP)
        uc.reg_write(X.UC_X86_REG_RIP, struct.unpack("<Q", uc.mem_read(rsp, 8))[0])
        uc.reg_write(X.UC_X86_REG_RSP, rsp + 8)

    def hook(emu, address, size, user):
        if address == STOP:
            return
        if any(TEXT + a <= address < TEXT + b for a, b in spans.values()):
            return
        name = by_addr.get(address)
        r = lambda reg: uc.reg_read(getattr(X, "UC_X86_REG_" + reg))  # noqa: E731
        if name == "__x86_indirect_thunk_rax":
            uc.reg_write(X.UC_X86_REG_RIP, r("RAX"))
        elif name == "_nv053907rm":
            off = r("RCX") & 0xFFFFFFFF
            value = model.read(off)
            events.append(("Read", off))
            ret(value)
        elif name == "_nv049698rm":
            off = r("RSI") & 0xFFFFFFFF
            value = model.read(off)
            events.append(("Read", off))
            ret(value)
        elif name == "_nv053912rm":
            off, value = r("RCX") & 0xFFFFFFFF, r("R8") & 0xFFFFFFFF
            events.append(("Write", off, value))
            model.write(off, value)
            ret(0)
        elif name == CFG_READ:
            off = 0x88000 + (r("RSI") & 0xFFFFFFFF)
            value = model.read(off)
            events.append(("Read", off))
            uc.mem_write(r("RDX"), struct.pack("<I", value))
            ret(0)
        elif name == "_nv059509rm":
            events.append(("TimerBegin",))
            model.timer_begin()
            ret(0)
        elif name == "_nv059505rm":
            line = r("RDX") & 0xFFFFFFFF
            events.append(("TimerCheck", line))
            ret(model.timer_check())
        elif name == "_nv031156rm":
            ret(0)
        elif name in ("_nv047869rm", "_nv046745rm"):
            logs.append((name, r("RSI") & 0xFFFFFFFF, r("RDI") & 0xFFFFFFFF))
            ret(0)
        elif name in (CB_80, CB_100):
            events.append(("Control80" if name == CB_80 else "Control100", r("RDX") & 0xFF))
            ret(0)
        else:
            raise RuntimeError(f"escaped executed spans at {address:#x}")

    uc.hook_add(UC_HOOK_CODE, hook)
    uc.mem_write(STACK + 0xFFF8, struct.pack("<Q", STOP))
    for reg, value in (("RDI", gpu), ("RSI", bif), ("RDX", sc["mode"]),
                       ("RSP", STACK + 0xFFF8), ("RBP", RMSTACK + 0x8000)):
        uc.reg_write(getattr(X, "UC_X86_REG_" + reg), value)
    uc.emu_start(entry["_nv017755rm"], STOP, count=200000)
    if uc.reg_read(X.UC_X86_REG_RIP) != STOP:
        raise SystemExit(f"{sc['name']}: did not return")
    status = uc.reg_read(X.UC_X86_REG_RAX) & 0xFFFFFFFF
    b = bytes(uc.mem_read(bif, 0x2000))
    fields = dict(r9a8=struct.unpack_from("<I", b, 0x9A8)[0],
                  r9ac=struct.unpack_from("<I", b, 0x9AC)[0], c8=b[0x12C8], c9=b[0x12C9])
    return status, events, fields, logs


def render(results):
    out = ["// Generated by tools/gp106/xp_link_oracle.py; do not edit.",
           "// Original 580.178.04 _nv017755rm/_nv017105rm/_nv017318rm/_nv017323rm",
           "// instructions executed in Unicorn against the scripted model (evidence [E]).",
           "// Included by xp_link_tests.rs.",
           "const SCENARIOS: &[Scenario] = &["]
    for sc, (status, events, fields, _logs) in results:
        ev = []
        for e in events:
            if e[0] == "Read":
                ev.append(f"Ev::Read({e[1]:#x})")
            elif e[0] == "Write":
                ev.append(f"Ev::Write({e[1]:#x}, {e[2]:#x})")
            elif e[0] == "TimerBegin":
                ev.append("Ev::TimerBegin")
            elif e[0] == "TimerCheck":
                ev.append(f"Ev::TimerCheck({e[1]:#x})")
            else:
                ev.append(f"Ev::{e[0]}({'true' if e[1] else 'false'})")
        out.append("    Scenario {")
        out.append(f"        name: {sc['name']!r},".replace("'", '"'))
        for k in ("mode", "r9a8", "cfg88", "xv0", "cya", "link", "idle_busy", "busy", "lag",
                  "succeed", "expire"):
            out.append(f"        {k}: {sc[k]:#x},")
        for k in ("b954", "b955", "g4de5"):
            out.append(f"        {k}: {'true' if sc[k] else 'false'},")
        out.append(f"        status: {status:#x},")
        out.append(f"        out_9a8: {fields['r9a8']:#x},")
        out.append(f"        out_9ac: {fields['r9ac']:#x},")
        out.append(f"        out_12c8: {fields['c8']:#x},")
        out.append(f"        out_12c9: {fields['c9']:#x},")
        out.append("        events: &[")
        out.extend(f"            {e}," for e in ev)
        out.append("        ],")
        out.append("    },")
    out.append("];")
    return "\n".join(out) + "\n"


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--rm-object", type=Path, default=None)
    p.add_argument("--check", action="store_true", help="fail if the vectors file differs")
    p.add_argument("--verbose", action="store_true")
    args = p.parse_args(argv)
    warnings.filterwarnings("ignore", category=UserWarning, module="unicorn")
    loaded = load(base._discover_rm_object(args.rm_object))
    results = []
    for sc in SCENARIOS:
        status, events, fields, logs = run(loaded, sc)
        results.append((sc, (status, events, fields, logs)))
        print(f"{sc['name']}: status={status:#x} events={len(events)} 9a8={fields['r9a8']} "
              f"9ac={fields['r9ac']} 12c8={fields['c8']} 12c9={fields['c9']} logs={len(logs)}")
        if args.verbose:
            for e in events:
                print("   ", e)
    text = render(results)
    if args.check:
        if not OUT.exists() or OUT.read_text() != text:
            raise SystemExit(f"{OUT} is stale; rerun tools/gp106/xp_link_oracle.py")
        return 0
    OUT.write_text(text)
    print(f"wrote {OUT.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
