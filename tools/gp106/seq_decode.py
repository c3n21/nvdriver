#!/usr/bin/env python3
"""Decode a GP106 PMU SEQ script (as extracted by seq_dump.py) into records.

Record format [D]: a dword `(word_count << 16) | opcode`, word_count including the header, followed by
word_count - 1 argument dwords (WRITE_REG: `_nv056272rm` emits [21, 00, count, 00] + (addr, value) pairs,
m7a-mclk-rea.md). Emitter per opcode [D]: the 580.178.04 function that passes the opcode to the shared
append helpers `_nv056244rm` / `_nv056245rm` (see trace1-stock.md). Argument semantics beyond WRITE_REG are
not established; only the emitter is named.

usage: seq_decode.py SCRIPT.bin
"""
import struct
import sys

EMITTER = {
    0x01: "_nv056263rm (poll: register select)",
    0x02: "_nv056263rm (poll: register select, alt)",
    0x0b: "_nv056264rm",
    0x13: "_nv056267rm/_nv056270rm",
    0x14: "_nv056268rm",
    0x15: "_nv056263rm (poll: mask/value, timeout)",
    0x16: "_nv056265rm",
    0x20: "_nv056266rm",
    0x21: "_nv056272rm WRITE_REG",
    0x22: "_nv056260rm",
    0x23: "_nv056260rm",
    0x2e: "_nv056269rm",
    0x34: "_nv056261rm",
    0x35: "_nv056261rm",
    0x41: "_nv056236rm/_nv056237rm",
    0x42: "_nv056236rm",
    0x43: "_nv056259rm",
}


def records(data):
    words = struct.unpack("<%dI" % (len(data) // 4), data[: len(data) // 4 * 4])
    i = 0
    while i < len(words):
        head = words[i]
        op, count = head & 0xFFFF, head >> 16
        if count == 0 or i + count > len(words):
            yield i * 4, op, count, list(words[i + 1 :]), "truncated"
            return
        yield i * 4, op, count, list(words[i + 1 : i + count]), None
        i += count


def main():
    data = open(sys.argv[1], "rb").read()
    for off, op, count, args, err in records(data):
        name = EMITTER.get(op, "unknown")
        if op == 0x21 and not err:
            pairs = ", ".join(f"{args[j]:#08x}={args[j + 1]:#010x}" for j in range(0, len(args) - 1, 2))
            print(f"{off:04x} op=0x{op:02x} n={count:2d} {name}: {pairs}")
        else:
            print(f"{off:04x} op=0x{op:02x} n={count:2d} {name}: " + " ".join(f"{a:#x}" for a in args)
                  + (f" [{err}]" if err else ""))


if __name__ == "__main__":
    main()
