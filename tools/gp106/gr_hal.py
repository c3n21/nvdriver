#!/usr/bin/env python3
"""Execute the stock 580.178.04 GR HAL setters for GP106; never access a GPU.

Runs the original _nv005883rm (+ _nv005886..890rm) instructions in private
Unicorn RAM, exactly as tools/inspect_native_gr_selection.py does for GV100,
but with the chip HAL index 0x20 (GP106). The GV100 run (0x23) is repeated and
must reproduce reports/native-gr-hal-selection.json before the GP106 table is
trusted. Evidence class [E]: selected slot bodies only, no body executes.
"""

import argparse
import json
from pathlib import Path
import struct
import sys
import warnings

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import inspect_native_gr_selection as base  # noqa: E402

ROOT = base.ROOT


def select(start, spans, text, ro, names, chip, runtime, fill=0):
    from unicorn import UC_ARCH_X86, UC_HOOK_CODE, UC_MODE_64, Uc
    from unicorn.x86_const import (UC_X86_REG_RDI, UC_X86_REG_RDX, UC_X86_REG_RIP,
                                   UC_X86_REG_RSI, UC_X86_REG_RSP)
    TEXT, RO, DATA, STACK, STOP = base.TEXT, base.RO, base.DATA, base.STACK, base.STOP
    uc = Uc(UC_ARCH_X86, UC_MODE_64)
    for addr, size in [(TEXT, len(text)), (RO, len(ro)), (DATA, 0x10000), (STACK, 0x10000), (STOP, 4096)]:
        uc.mem_map(addr, (size + 4095) & ~4095)
    uc.mem_write(TEXT, text)
    uc.mem_write(RO, ro)
    obj, rt, ch = DATA, DATA + 0x8000, DATA + 0x9000

    def guard(emu, address, size, user):
        if address != STOP and not any(TEXT + a <= address < TEXT + b for a, b in spans):
            raise RuntimeError(f"escaped GR HAL selection spans at {address:#x}")

    uc.hook_add(UC_HOOK_CODE, guard)
    uc.mem_write(DATA, bytes([fill]) * 0x10000)
    uc.mem_write(rt, bytes(0x1000))
    uc.mem_write(ch, bytes(0x1000))
    uc.mem_write(rt + 0x10, struct.pack("<H", runtime))
    uc.mem_write(ch + 0x10, struct.pack("<H", chip))
    uc.mem_write(STACK + 0xFFF8, struct.pack("<Q", STOP))
    for reg, value in ((UC_X86_REG_RDI, obj), (UC_X86_REG_RSI, rt), (UC_X86_REG_RDX, ch),
                       (UC_X86_REG_RSP, STACK + 0xFFF8)):
        uc.reg_write(reg, value)
    uc.emu_start(TEXT + start, STOP, count=20000)
    if uc.reg_read(UC_X86_REG_RIP) != STOP:
        raise SystemExit("GR HAL selection did not reach STOP")
    data = bytes(uc.mem_read(obj, 0x45F8))
    out = {}
    for off in range(0, len(data) - 7, 8):
        addr = struct.unpack_from("<Q", data, off)[0]
        if addr in names:
            out[hex(off)] = names[addr]
    return out


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--rm-object", type=Path, default=None)
    p.add_argument("--output", type=Path,
                   default=ROOT / "target/gp106-reports/gp106-gr-hal-slots.json")
    args = p.parse_args(argv)
    warnings.filterwarnings("ignore", category=UserWarning, module="unicorn")
    loaded = base.load_relocated_gr_hal(base._discover_rm_object(args.rm_object))

    ref = json.loads((ROOT / "reports/native-gr-hal-selection.json").read_text())
    expected = {m["offset"]: m["symbol"] for m in ref["cases"][0]["methods"]}
    gv100 = select(*loaded, chip=0x23, runtime=3)
    assert gv100 == expected, "GV100 baseline does not reproduce native-gr-hal-selection.json"

    runs = {}
    for runtime in (2, 3):
        for fill in (0, 0xA5):
            runs[(runtime, fill)] = select(*loaded, chip=0x20, runtime=runtime, fill=fill)
    gp106 = runs[(2, 0)]
    assert all(r == gp106 for r in runs.values()), "GP106 selection depends on runtime/fill"

    slots = sorted(set(gv100) | set(gp106), key=lambda s: int(s, 16))
    report = {
        "evidence": "E: original _nv005883rm/_nv005886..890rm instructions under Unicorn",
        "artifact_sha256": base.SHA,
        "chip_hal": {"gp106": "0x20", "gv100": "0x23"},
        "runtime_index": "2 and 3 (identical selection)",
        "gv100_reproduces_reports_native_gr_hal_selection": True,
        "gp106_selected": len(gp106), "gv100_selected": len(gv100),
        "slots": {s: {"gp106": gp106.get(s), "gv100": gv100.get(s)} for s in slots},
        "different": {s: {"gp106": gp106.get(s), "gv100": gv100.get(s)}
                      for s in slots if gp106.get(s) != gv100.get(s)},
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + "\n")
    print(f"GV100 {len(gv100)} slots reproduced; GP106 {len(gp106)} slots, "
          f"{len(report['different'])} differ; {args.output}")


if __name__ == "__main__":
    main()
