#!/usr/bin/env python3
"""Run the stock NV0073 query leaf handlers on initialized synthetic EVO objects.

Uses the same request/response values as the Rust test gp106_evo_controls.
This does not execute OBJDISP initialization or access hardware/board ROM.
"""

from pathlib import Path
import struct
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rmapi_binary_emulator import Emulator  # noqa: E402


def main():
    emu = Emulator()
    common = emu.allocate(0x1C0)
    device = emu.allocate(0x130)
    gpu = emu.allocate(0x2000)
    disp = emu.allocate(0x4000)
    hal = emu.allocate(0x20)
    chip = emu.allocate(0x20)
    emu.wd(hal + 0x12, 7)  # DispIpHal for EVO v02_08
    emu.wd(chip + 0x10, 0x20)  # GP106
    emu.call('_nv005960rm', disp, hal, chip)
    for slot, name in ((0x1C0, '_nv022923rm'), (0x438, '_nv024227rm'), (0xD78, '_nv023211rm')):
        assert emu.q(disp + slot) == emu.address_of(name)
    dcb = emu.allocate(0xAA0)
    output = emu.allocate(0x1AC)
    high_type_output = emu.allocate(0x1AC)
    params = emu.allocate(72)

    def resolve(args):
        emu.wq(args[2], gpu)
        emu.wq(args[3], disp)
        return 0

    def rom_property(args):
        return 0x56  # no internal-eDP ROM property in this fixture

    for obj, slot, fixture in (
        (device, 0x118, resolve),
        (gpu, 0x578, rom_property),
    ):
        address = emu.allocate(16)
        emu.install(address, fixture)
        emu.wq(obj + slot, address)

    # `_nv023211rm` consumes the initialized ID mask and DCB visibility flags.
    emu.wq(common + 0x1B8, device)
    emu.wq(gpu + 0x20D0, dcb)
    emu.install('_nv030705rm', lambda _args: 0)  # physical non-virtualized GPU
    emu.wd(disp + 0x2B0C, 0xC10)
    emu.wd(disp + 0x1D88, 2)
    emu.wq(disp + 0x1B08, output)
    emu.wq(disp + 0x1B10, high_type_output)
    emu.wd(disp + 0x1D0C, 0x400)
    emu.wd(disp + 0x1D10, 0x800)
    emu.wd(output + 0xC0, 6)
    emu.wd(high_type_output + 0xC0, 0xF)
    dfp = emu.address_of('_nv003093rm')
    emu.install('_nv005245rm', lambda args: output if args[:2] == [output, dfp] else 0)

    emu.wd(output + 0x110, 0)  # connector array base index
    emu.wd(output + 0x114, 1)
    emu.wd(output + 0x128, 0)  # location
    emu.wd(output + 0x12C, 0x46)
    emu.wd(output + 0x1A8, 0xF)
    emu.wd(disp + 0x2BDC, 0x20)
    emu.install('_nv023303rm', lambda _args: 5)  # GPU-side head routing mask

    emu.wd(disp + 0x1A20, 4)
    for i in range(4):
        head = emu.allocate(0x3C2)
        emu.wq(disp + 0x19E0 + 8 * i, head)
        emu.wb(head + 0x3C0, (0xD >> i) & 1)
        emu.wb(head + 0x3C1, (0x9 >> i) & 1)

    def check(handler, words, expected_words, status=0):
        emu.write(params, struct.pack(f'<{len(words)}I', *words))
        assert emu.call(handler, common, params) == status, handler
        actual = tuple(emu.d(params + 4 * i) for i in range(len(words)))
        assert actual == expected_words, (handler, actual, expected_words)

    p = 0xA5A5A5A5
    check('_nv025654rm', (p, p, p), (p, 0xC10, 0x400))
    check('_nv025644rm', (p, 0, p), (p, 0, 4))
    check('_nv025644rm', (p, 1, p), (p, 1, 2))
    check('_nv025477rm', (p, p), (p, 0xD))
    check('_nv025511rm', (p, 0x400, p), (p, 0x400, 2))
    check('_nv025511rm', (p, 0x10, p), (p, 0x10, p), status=0x1F)
    check('_nv025483rm', (p, 0x400) + (p,) * 16,
          (p, 0x400, 1, 5, 1, 0, 0x46, 0) + (p,) * 9 + (0x20,))
    words = (p, 0x410) + (p,) * 16
    emu.install('_nv047869rm', lambda _args: 0)  # diagnostic on invalid displayId
    check('_nv025483rm', words, words, status=0x1F)
    print('GP106 EVO HAL binding and 8 stock NV0073 initialized-state cases passed')


if __name__ == '__main__':
    main()
