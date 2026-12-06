#!/usr/bin/env python3
"""Compare first RM control replies for matching command/request prefixes."""

import argparse
import json
import struct

if __package__:
    from .replay_diff import step_of
else:
    from replay_diff import step_of


def load(paths):
    first = {}
    for path in paths:
        with open(path) as source:
            for line in source:
                if not line.strip():
                    continue
                record = json.loads(line)
                step = step_of(record)
                if step["kind"] != "control" or step["cmd"] is None or "pout" not in record:
                    continue
                key = (step["cmd"], record.get("pin", "")[:64])
                first.setdefault(key, (step, bytes.fromhex(record["pout"])))
    return first


def differences(stock, ours):
    """Return {(cmd, request_prefix): description} for different common replies."""
    rows = {}
    for key in sorted(stock.keys() & ours.keys()):
        (stock_step, sb), (our_step, ob) = stock[key], ours[key]
        if sb == ob and stock_step["status"] == our_step["status"]:
            continue
        words = []
        for off in range(0, min(len(sb), len(ob)) // 4 * 4, 4):
            a, b = struct.unpack_from("<I", sb, off)[0], struct.unpack_from("<I", ob, off)[0]
            if a != b:
                words.append(f"+{off:#x}:{a:#x}->{b:#x}")
        rows[key] = (f"cmd={key[0]:#010x} status {stock_step['status']}->{our_step['status']} "
                     f"size {len(sb)}/{len(ob)} nwords={len(words)} " + " ".join(words[:8]))
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stock", help="comma-separated JSONL captures")
    parser.add_argument("ours", help="comma-separated JSONL captures")
    args = parser.parse_args()
    stock, ours = load(args.stock.split(",")), load(args.ours.split(","))
    rows = differences(stock, ours)
    print("\n".join(rows.values()))
    print(f"# {len(rows)} differing (cmd,request) pairs of {len(stock.keys() & ours.keys())} common; "
          f"stock-only {len(stock.keys() - ours.keys())}, ours-only {len(ours.keys() - stock.keys())}")


if __name__ == "__main__":
    main()
