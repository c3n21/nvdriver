#!/usr/bin/env python3
"""GP106 (chip HAL 0x20) VBIOS-source and THERM bindings in 580.178.04, [E].

Runs the original binders under Unicorn (no GPU access, no target calls):
  - _nv006018rm (OBJVBIOS, RM HAL 2): slots 0x100..0x2b0 for chip HAL 0x20,
    0x21 and 0x23 (GV100), e.g. +0x158 capacity getter, +0x118 base lookup;
  - THERM (via tools/gp106/pmu_hal_diff.py): +0x1b0 sensor read, +0x1b8
    provider range, +0x260 provider count, properties +0x35b and +0x362.
Usage: nix develop ./reports/gp106/devshell -c python3 tools/gp106/vbios_therm_hal.py
"""
import json
import struct
import sys
import warnings
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools")); sys.path.insert(0, str(ROOT / "tools/gp106"))
warnings.filterwarnings("ignore")
from _binary_path import resolve_580_binary  # noqa: E402
from elftools.elf.elffile import ELFFile  # noqa: E402
from unicorn import Uc, UC_ARCH_X86, UC_MODE_64  # noqa: E402
from unicorn.x86_const import UC_X86_REG_RDI, UC_X86_REG_RSI, UC_X86_REG_RDX, UC_X86_REG_RSP, UC_X86_REG_RBP, UC_X86_REG_RIP  # noqa: E402

TEXT, DATA, STACK, STOP = 0x10000000, 0x30000000, 0x40000000, 0x60000000


def vbios_slots():
    path = resolve_580_binary(verify=True)
    with path.open("rb") as f:
        e = ELFFile(f)
        symbols = list(e.get_section_by_name(".symtab").iter_symbols())
        byname = {s.name: s for s in symbols}
        text = bytearray(e.get_section_by_name(".text").data())
        index = e.get_section_index(".text")
        name = "_nv006018rm"
        lo, size = byname[name]["st_value"], byname[name]["st_size"]
        for rel in e.get_section_by_name(".rela.text").iter_relocations():
            if lo <= rel["r_offset"] < lo + size:
                sym = symbols[rel["r_info_sym"]]
                assert rel["r_info_type"] == 11 and sym["st_shndx"] == index
                struct.pack_into("<i", text, rel["r_offset"], TEXT + sym["st_value"] + rel["r_addend"])
        reverse = {TEXT + s["st_value"]: s.name for s in symbols if s["st_info"]["type"] == "STT_FUNC"}
    uc = Uc(UC_ARCH_X86, UC_MODE_64)
    uc.mem_map(TEXT, (len(text) + 4095) & ~4095); uc.mem_write(TEXT, bytes(text))
    uc.mem_map(DATA, 0x30000); uc.mem_map(STACK, 0x10000); uc.mem_map(STOP, 4096)
    out = {}
    for chip in (0x20, 0x21, 0x23):
        uc.mem_write(DATA, bytes(0x10000))
        uc.mem_write(DATA + 0x20010, struct.pack("<H", 2))       # RM HAL 2 (PF monolithic)
        uc.mem_write(DATA + 0x21010, struct.pack("<H", chip))    # chip HAL
        uc.reg_write(UC_X86_REG_RDI, DATA); uc.reg_write(UC_X86_REG_RSI, DATA + 0x21000)
        uc.reg_write(UC_X86_REG_RDX, DATA + 0x21000)
        uc.reg_write(UC_X86_REG_RSP, STACK + 0xfff8); uc.reg_write(UC_X86_REG_RBP, STACK + 0x8000)
        uc.mem_write(STACK + 0xfff8, struct.pack("<Q", STOP))
        uc.emu_start(TEXT + byname[name]["st_value"], STOP, count=20000)
        assert uc.reg_read(UC_X86_REG_RIP) == STOP
        slots = {}
        for off in range(0x100, 0x2b8, 8):
            v = struct.unpack("<Q", uc.mem_read(DATA + off, 8))[0]
            if v in reverse:
                slots[hex(off)] = reverse[v]
        out[hex(chip)] = slots
    return out


def therm():
    import pmu_hal_diff as h
    o = h.o
    rep = json.loads((ROOT / "reports/gv100-engine-hal-bindings.json").read_text())
    out = {}
    for chip, b0, b42 in ((0x20, 0x136000a1, 0x136a1000), (0x21, 0x137000a1, 0x137a1000)):
        o.TEMPLATE = o.build_template(chip, b0, b42)
        o.reset(dict(registers={}, registry={}, sizes={}))
        slots, _, raw = h.bind_classes(rep)
        t = slots["Therm"]
        out[hex(chip)] = {k: t.get(k) for k in ("0x1b0", "0x1b8", "0x1e0", "0x260")} | {
            "prop_0x35b": raw["Therm"][0x35b], "prop_0x362": raw["Therm"][0x362]}
    return out


if __name__ == "__main__":
    print(json.dumps({"vbios_006018rm": vbios_slots(), "therm": therm()}, indent=1))
