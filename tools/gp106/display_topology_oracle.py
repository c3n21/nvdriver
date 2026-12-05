#!/usr/bin/env python3
"""Run NVIDIA 580.178.04's GP106 EVO display topology producer under Unicorn.

Executes `_nv000057rm` (DCB/CCB/connector normalization, `_nv021849rm` ID
assignment via `_nv023469rm`, `_nv021797rm` physical object creation, and
`_nv021848rm`/`_nv024771rm`/`_nv049095rm` connector association) followed by
`_nv023731rm` (DDC/I2C routing-conflict mask initialization at `od+0x1a8`) on
chip HAL `0x20` / display IP index `7`.

Usage:
  NV_KERNEL_O_BINARY=... python tools/gp106/display_topology_oracle.py
  NV_KERNEL_O_BINARY=... GP106_DCB_ROM=... python tools/gp106/display_topology_oracle.py
  NV_KERNEL_O_BINARY=... python tools/gp106/display_topology_oracle.py --emit-rust src/nvidia/src/gpu/display_topology_vectors.rs
  NV_KERNEL_O_BINARY=... python tools/gp106/display_topology_oracle.py --check src/nvidia/src/gpu/display_topology_vectors.rs
"""

import argparse
import os
from pathlib import Path
import struct
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rmapi_binary_emulator import Emulator  # noqa: E402


def build_synthetic_rom(
    dcb_entries: list[tuple[int, int]],
    ccb_entries: list[int],
    conn_entries: list[int],
    *,
    conn_platform: int = 0,
    dcb_flags: int = 0x40,
    ccb_version: int = 0x41,
) -> tuple[bytes, int]:
    """Construct a minimal DCB 4.1 ROM image for the 580 producer."""
    rom = bytearray(0x400)
    dcb_off = 0x40
    struct.pack_into("<H", rom, 0x36, dcb_off)

    hdr_len = 27
    conn_off = 0x200
    ccb_off = 0x180

    # DCB 4.1 header (27 bytes): version=0x41, hdr_len=27, entry_count, entry_size=8
    rom[dcb_off + 0] = 0x41
    rom[dcb_off + 1] = hdr_len
    rom[dcb_off + 2] = len(dcb_entries)
    rom[dcb_off + 3] = 8
    struct.pack_into("<H", rom, dcb_off + 4, ccb_off)
    struct.pack_into("<I", rom, dcb_off + 6, 0x4EDCBDCB)
    struct.pack_into("<H", rom, dcb_off + 20, conn_off)
    rom[dcb_off + 22] = dcb_flags & 0xFF

    # DCB device entries (8 bytes each)
    for i, (raw_path, raw_caps) in enumerate(dcb_entries):
        struct.pack_into("<II", rom, dcb_off + hdr_len + i * 8, raw_path, raw_caps)

    # CCB header (4 bytes) + 4-byte entries
    rom[ccb_off + 0] = ccb_version & 0xFF
    rom[ccb_off + 1] = 4
    rom[ccb_off + 2] = len(ccb_entries)
    rom[ccb_off + 3] = 4
    for i, word in enumerate(ccb_entries):
        struct.pack_into("<I", rom, ccb_off + 4 + i * 4, word)

    # Connector table header (5 bytes) + 4-byte entries
    rom[conn_off + 0] = 0x40
    rom[conn_off + 1] = 5
    rom[conn_off + 2] = len(conn_entries)
    rom[conn_off + 3] = 4
    rom[conn_off + 4] = conn_platform & 0xFF
    for i, word in enumerate(conn_entries):
        struct.pack_into("<I", rom, conn_off + 5 + i * 4, word)

    return bytes(rom), dcb_off


def dcb_path(
    dev_type: int,
    i2c_index: int,
    head_mask: int,
    conn_idx: int,
    or_mask: int,
    *,
    bus: int = 0,
    location: int = 0,
) -> int:
    return (
        (dev_type & 0xF)
        | ((i2c_index & 0xF) << 4)
        | ((head_mask & 0xF) << 8)
        | ((conn_idx & 0xF) << 12)
        | ((bus & 0xF) << 16)
        | ((location & 0x3) << 20)
        | ((or_mask & 0xF) << 24)
    )


def ccb_entry(comm_type: int, write_port: int = 0, read_port: int = 0) -> int:
    return ((comm_type & 0xFF) << 24) | ((write_port & 0x1F) << 5) | (read_port & 0x1F)


def ccb41_entry(i2c_port: int = 0x1F, aux_port: int = 0x1F, comm_flags: int = 0x10) -> int:
    """Raw CCB 4.1 entry: bits 4:0 = I2C port, bits 9:5 = AUX port, bits 31:24 = flags."""
    return ((comm_flags & 0xFF) << 24) | ((aux_port & 0x1F) << 5) | (i2c_port & 0x1F)


def conn_entry(kind: int, location: int = 0, hotplug: int = 0) -> int:
    return (kind & 0xFF) | ((location & 0xF) << 8) | ((hotplug & 0x3) << 12)


def run_producer(emu: Emulator, rom: bytes, dcb_off: int) -> dict:
    """Execute 580's `_nv000057rm` + `_nv023731rm` on `rom` at `dcb_off`."""
    gpu = emu.allocate(0x7000)
    disp = emu.allocate(0x4000)
    vbios = emu.allocate(0x1000)
    dcb = emu.allocate(0x1000)
    pmgr = emu.allocate(0x2000)
    dpaux = emu.allocate(0x1000)
    i2c = emu.allocate(0x1000)
    gpio = emu.allocate(0x1000)
    objsys = emu.allocate(0x1000)
    objsys_210 = emu.allocate(0x1000)
    objsys_1e0 = emu.allocate(0x1000)
    emu.wq(objsys + 0x210, objsys_210)
    emu.wq(objsys + 0x1e0, objsys_1e0)
    emu.wb(objsys_1e0 + 0xaf0, 1)
    emu.wq(emu.address_of("_nv029075rm"), objsys)

    rom_mem = emu.allocate(len(rom))
    emu.write(rom_mem, rom)

    hal = emu.allocate(0x20)
    chip = emu.allocate(0x20)
    emu.wd(hal + 0x12, 7)     # DispIpHal for EVO v02_08 (IP index 7)
    emu.wd(chip + 0x10, 0x20) # GP106
    emu.call("_nv005960rm", disp, hal, chip)

    stub_fn = emu.allocate(16)
    emu.install(stub_fn, lambda _args: 0)

    def make_or(idx: int) -> int:
        o = emu.allocate(0x200)
        emu.wd(o + 0x4c, idx)
        emu.wq(o + 0x68, o)
        emu.wq(o + 0xa0, stub_fn)
        return o

    emu.wd(disp + 0x1a20, 4)
    for i in range(4):
        h = emu.allocate(0x400)
        emu.wd(h + 0x3cc, i)
        emu.wq(h + 0x350, stub_fn)
        emu.wq(disp + 0x19e0 + 8 * i, h)
    emu.wd(disp + 0x1a90, 3)
    for i in range(3):
        emu.wq(disp + 0x1a78 + 8 * i, make_or(i))
    emu.wd(disp + 0x1ab8, 4)
    for i in range(4):
        emu.wq(disp + 0x1a98 + 8 * i, make_or(i))
    emu.wd(disp + 0x1ae0, 4)
    for i in range(4):
        emu.wq(disp + 0x1ac0 + 8 * i, make_or(i))
    for i in range(3):
        emu.wq(disp + 0x1ae8 + 8 * i, make_or(i))
    emu.wd(disp + 0x1b00, 3)
    emu.wd(disp + 0x2bdc, 0xFFFFFFFF)
    emu.wq(disp + 0x2b28, 0xFFFFFFFFFFFFFFFF)

    emu.wq(gpu + 0x1f70, disp)
    emu.wq(gpu + 0x20c8, vbios)
    emu.wq(gpu + 0x20d0, dcb)
    emu.wq(gpu + 0x20d8, i2c)
    emu.wq(gpu + 0x20e8, pmgr)
    emu.wq(gpu + 0x2118, dpaux)
    emu.wq(gpu + 0x9d8, gpio)
    emu.wq(vbios + 0x2e8, rom_mem)
    emu.wd(vbios + 0x2f0, len(rom))
    emu.wd(dcb + 0x180, dcb_off)

    for obj, slot in [
        (vbios, 0x178),
        (dcb, 0x120),
        (pmgr, 0x1f0),
        (pmgr, 0x200),
        (pmgr, 0x240),
        (i2c, 0x2f0),
    ]:
        emu.wq(obj + slot, stub_fn)
    for off in range(0x100, 0x300, 8):
        emu.wq(dpaux + off, stub_fn)

    emu.install("_nv052687rm", lambda args: emu.allocate(args[0] or 8))
    emu.install("_nv052701rm", lambda _args: 0)
    emu.install(
        "_nv052705rm",
        lambda args: (emu.write(args[0], bytes([args[1] & 0xFF]) * args[2]), args[0])[1],
    )
    emu.install("_nv047869rm", lambda _args: 0)
    emu.install("_nv047868rm", lambda _args: 0)
    emu.install("_nv047867rm", lambda _args: 0)
    emu.install("_nv046745rm", lambda _args: 0)
    emu.install("_nv015880rm", lambda _args: 0)
    emu.install("_nv049086rm", lambda args: gpu if args[1] == 0x7EF3CB else 0)
    emu.install("_nv059935rm", lambda _args: 0)
    emu.install("_nv049837rm", lambda _args: 0)
    emu.install("_nv059559rm", lambda _args: 0)
    emu.install("_nv049209rm", lambda _args: 0)

    c_gpu = emu.address_of("_nv003109rm")
    c_crt = emu.address_of("_nv003090rm")
    c_dfp = emu.address_of("_nv003093rm")

    def cast(args):
        obj, desc = args[0], args[1]
        if obj == 0:
            return 0
        if obj == gpu:
            return gpu if desc == c_gpu else 0
        if desc == c_crt:
            for i in range(emu.d(disp + 0x1da8)):
                crt = emu.q(disp + 0x1d90 + 8 * i)
                if crt == obj or emu.q(crt + 0x580) == obj:
                    return crt
            return 0
        if desc == c_dfp:
            for i in range(emu.d(disp + 0x1ea8)):
                dfp = emu.q(disp + 0x1db0 + 8 * i)
                if dfp == obj or emu.q(dfp + 0x580) == obj:
                    return dfp
            return 0
        return obj

    emu.install("_nv005245rm", cast)

    rc = emu.call("_nv000057rm", gpu, dcb_off)
    assert rc == 0, f"_nv000057rm returned {rc:#x}"
    emu.call("_nv023731rm", gpu, disp)

    emu.install("_nv030705rm", lambda _args: 0)
    emu.wq(objsys + 0x250, 0)
    supported_mask = emu.call("_nv023211rm", gpu, disp)
    routing_gpu_mask = emu.call("_nv023303rm", disp, 0)

    allocated_mask = emu.d(disp + 0x2b0c)
    conn_ver_raw = emu.d(disp + 0x2bdc)
    conn_ver = None if conn_ver_raw == 0xFFFFFFFF else conn_ver_raw
    count = emu.d(disp + 0x1d88)

    outputs = []
    for i in range(count):
        od = emu.q(disp + 0x1b08 + 8 * i)
        did = emu.d(disp + 0x1d0c + 4 * i)
        rm_type = emu.d(od + 0xc0)
        head_compat = emu.d(od + 0xc4)
        cbase = emu.d(od + 0x110)
        ccnt = emu.d(od + 0x114)
        routing_mask = emu.d(od + 0x1a8) & routing_gpu_mask
        conns = []
        for j in range(min(ccnt, 4)):
            base = od + 0x120 + j * 16
            if emu.b(base):
                conns.append((cbase + j, emu.d(base + 12), emu.d(base + 8)))
        outputs.append(
            {
                "index": i,
                "display_id": did,
                "rm_type": rm_type,
                "head_compat": head_compat,
                "routing_mask": routing_mask,
                "connectors": conns,
            }
        )

    return {
        "allocated_mask": allocated_mask,
        "supported_mask": supported_mask,
        "connector_table_version": conn_ver,
        "outputs": outputs,
    }


def synthetic_cases() -> list[dict]:
    cases = []

    # 1. Headless
    rom, off = build_synthetic_rom([], [], [])
    cases.append({"name": "headless", "rom": rom, "dcb_off": off})

    # 2. Single CRT (CCB 4.1 raw I2C port 0 -> bit 0 = 0x1)
    rom, off = build_synthetic_rom(
        [(dcb_path(0, 0, 0xF, 0, 1), 0)],
        [ccb41_entry(i2c_port=0, aux_port=0x1F, comm_flags=0x30)],
        [conn_entry(0x00, location=0)],
    )
    cases.append({"name": "single_crt", "rom": rom, "dcb_off": off})

    # 3. Single TMDS (CCB 4.1 raw I2C port 4 -> bit 8 = 0x100)
    rom, off = build_synthetic_rom(
        [(dcb_path(2, 4, 0xF, 0, 1), 0)],
        [ccb41_entry()] * 4 + [ccb41_entry(i2c_port=4, aux_port=5, comm_flags=0x10)],
        [conn_entry(0x31, location=1)],
    )
    cases.append({"name": "single_tmds", "rom": rom, "dcb_off": off})

    # 4. Paired DP + TMDS on shared I2C 7 & connector 0 (DP + TMDS -> 0x100, 0x200)
    rom, off = build_synthetic_rom(
        [
            (dcb_path(6, 7, 0xF, 0, 2), 0),
            (dcb_path(2, 7, 0xF, 0, 2), 0),
        ],
        [ccb41_entry()] * 7 + [ccb41_entry(i2c_port=7, aux_port=1, comm_flags=0x10)],
        [conn_entry(0x46, location=0)],
        conn_platform=0x20,
    )
    cases.append({"name": "paired_dp_tmds", "rom": rom, "dcb_off": off})

    # 5. Multi-port board with out-of-order I2C indices (4, 9, 6, 7) using raw CCB 4.1 entries
    rom, off = build_synthetic_rom(
        [
            (dcb_path(2, 4, 0xF, 0, 1), 0),
            (dcb_path(6, 9, 0xF, 1, 4), 0),
            (dcb_path(2, 9, 0xF, 1, 4), 0),
            (dcb_path(2, 6, 0xF, 2, 2), 0),
            (dcb_path(6, 7, 0xF, 3, 2), 0),
            (dcb_path(2, 7, 0xF, 3, 2), 0),
        ],
        [
            ccb41_entry(),
            ccb41_entry(i2c_port=1, aux_port=0x1F, comm_flags=0x30),
            ccb41_entry(i2c_port=2, aux_port=0x1F, comm_flags=0x30),
            ccb41_entry(),
            ccb41_entry(i2c_port=4, aux_port=5, comm_flags=0x10),
            ccb41_entry(i2c_port=5, aux_port=6, comm_flags=0x10),
            ccb41_entry(i2c_port=6, aux_port=0, comm_flags=0x10),
            ccb41_entry(i2c_port=7, aux_port=1, comm_flags=0x10),
            ccb41_entry(i2c_port=8, aux_port=2, comm_flags=0x10),
            ccb41_entry(i2c_port=9, aux_port=3, comm_flags=0x10),
        ],
        [
            conn_entry(0x31, location=1),
            conn_entry(0x46, location=0),
            conn_entry(0x61, location=0),
            conn_entry(0x46, location=0),
        ],
    )
    cases.append({"name": "multi_port_out_of_order_i2c", "rom": rom, "dcb_off": off})

    # 6. Connector normalization: 0x73 -> 0x74 -> 0x46, 0x55 -> 0x31, 0x57 -> 0x46, 0x42 -> 0x40
    rom, off = build_synthetic_rom(
        [
            (dcb_path(2, 0, 0xF, 0, 1), 0),
            (dcb_path(6, 1, 0xF, 1, 2), 0),
            (dcb_path(2, 2, 0xF, 2, 4), 0),
            (dcb_path(6, 3, 0xF, 3, 4), 0),
        ],
        [
            ccb41_entry(i2c_port=0, aux_port=0x1F, comm_flags=0x30),
            ccb41_entry(i2c_port=1, aux_port=0, comm_flags=0x10),
            ccb41_entry(i2c_port=2, aux_port=0x1F, comm_flags=0x30),
            ccb41_entry(i2c_port=3, aux_port=1, comm_flags=0x10),
        ],
        [
            conn_entry(0x55, location=0),
            conn_entry(0x57, location=1),
            conn_entry(0x42, location=0),
            conn_entry(0x73, location=2),
        ],
    )
    cases.append({"name": "connector_normalization", "rom": rom, "dcb_off": off})

    # 7. Pre-pass (dcb_flags=0, i2c_index=0xf): CRT -> 0x1, TMDS -> 0x100
    rom, off = build_synthetic_rom(
        [
            (dcb_path(0, 0xF, 0xF, 0, 1), 0),
            (dcb_path(2, 0xF, 0xF, 1, 2), 0),
        ],
        [ccb41_entry()],
        [conn_entry(0x00, location=0), conn_entry(0x31, location=0)],
        dcb_flags=0,
    )
    cases.append({"name": "no_i2c_prepass", "rom": rom, "dcb_off": off})

    # 8. Legacy CCB 4.0 (comm_type 5/6 in bits 31:24)
    rom, off = build_synthetic_rom(
        [
            (dcb_path(2, 0, 0xF, 0, 1), 0),
            (dcb_path(6, 2, 0xF, 1, 2), 0),
        ],
        [ccb_entry(5), ccb_entry(0), ccb_entry(6)],
        [conn_entry(0x31, location=0), conn_entry(0x46, location=1)],
        ccb_version=0x40,
    )
    cases.append({"name": "ccb_v40_legacy", "rom": rom, "dcb_off": off})

    return cases


def render_rust_vectors(emu: Emulator) -> str:
    lines = [
        "// Generated by tools/gp106/display_topology_oracle.py — do not edit by hand.",
        "",
        "#[derive(Clone, Copy, Debug, PartialEq, Eq)]",
        "pub struct TopologyConnectorVector {",
        "    pub index: u32,",
        "    pub kind: u32,",
        "    pub location: u32,",
        "}",
        "",
        "#[derive(Clone, Copy, Debug, PartialEq, Eq)]",
        "pub struct TopologyOutputVector {",
        "    pub dcb_index: usize,",
        "    pub display_id: u32,",
        "    pub rm_type: u32,",
        "    pub head_mask: u32,",
        "    pub connectors: &'static [TopologyConnectorVector],",
        "}",
        "",
        "#[derive(Clone, Copy, Debug, PartialEq, Eq)]",
        "pub struct TopologyCaseVector {",
        "    pub name: &'static str,",
        "    pub rom: &'static [u8],",
        "    pub dcb_offset: u32,",
        "    pub supported_mask: u32,",
        "    pub connector_table_version: Option<u32>,",
        "    pub outputs: &'static [TopologyOutputVector],",
        "}",
        "",
        "#[rustfmt::skip]",
        "pub const TOPOLOGY_VECTORS: &[TopologyCaseVector] = &[",
    ]
    for case in synthetic_cases():
        res = run_producer(Emulator(), case["rom"], case["dcb_off"])
        rom_bytes = ", ".join(f"0x{b:02x}" for b in case["rom"])
        ver = (
            f"Some({res['connector_table_version']})"
            if res["connector_table_version"] is not None
            else "None"
        )
        lines.append("    TopologyCaseVector {")
        lines.append(f"        name: \"{case['name']}\",")
        lines.append(f"        rom: &[{rom_bytes}],")
        lines.append(f"        dcb_offset: {case['dcb_off']},")
        lines.append(f"        supported_mask: {res['supported_mask']:#x},")
        lines.append(f"        connector_table_version: {ver},")
        lines.append("        outputs: &[")
        for out in res["outputs"]:
            conns = ", ".join(
                f"TopologyConnectorVector {{ index: {c[0]}, kind: {c[1]:#x}, location: {c[2]} }}"
                for c in out["connectors"]
            )
            lines.append("            TopologyOutputVector {")
            lines.append(f"                dcb_index: {out['index']},")
            lines.append(f"                display_id: {out['display_id']:#x},")
            lines.append(f"                rm_type: {out['rm_type']},")
            lines.append(f"                head_mask: {out['routing_mask']:#x},")
            lines.append(f"                connectors: &[{conns}],")
            lines.append("            },")
        lines.append("        ],")
        lines.append("    },")
    lines.append("];")
    lines.append("")
    return "\n".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--emit-rust", type=Path)
    parser.add_argument("--check", type=Path)
    parser.add_argument("--rom", type=Path)
    args = parser.parse_args()

    emu = None

    if args.emit_rust or args.check:
        text = render_rust_vectors(emu)
        if args.emit_rust:
            args.emit_rust.write_text(text)
            print(f"wrote {args.emit_rust}")
        if args.check:
            existing = args.check.read_text()
            if existing != text:
                print(f"MISMATCH: {args.check} is out of date", file=sys.stderr)
                return 1
            print(f"OK: {args.check} matches oracle output")
        return 0

    for case in synthetic_cases():
        res = run_producer(Emulator(), case["rom"], case["dcb_off"])
        ids = [hex(o["display_id"]) for o in res["outputs"]]
        print(
            f"{case['name']}: supported={res['supported_mask']:#x} "
            f"conn_ver={res['connector_table_version']} ids={ids}"
        )

    rom_path = args.rom or (
        Path(os.environ["GP106_DCB_ROM"]) if os.environ.get("GP106_DCB_ROM") else None
    )
    if rom_path is not None:
        rom = rom_path.read_bytes()
        dcb_off = struct.unpack_from("<H", rom, 0x36)[0]
        res = run_producer(Emulator(), rom, dcb_off)
        print(
            f"board_rom: supported={res['supported_mask']:#x} "
            f"allocated={res['allocated_mask']:#x} "
            f"conn_ver={res['connector_table_version']}"
        )
        for o in res["outputs"]:
            print(
                f"  path={o['index']} id={o['display_id']:#x} "
                f"rm_type={o['rm_type']} head_compat={o['head_compat']:#x} "
                f"routing_mask={o['routing_mask']:#x} conns={o['connectors']}"
            )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
