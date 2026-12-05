#!/usr/bin/env python3
"""Chip HAL 0x20 (GP106) vs 0x21 (GP107) and 0x1e (GP102): Clock/Perf/Power HAL bindings.

Executes the original 580.178.04 binders and property initialisers for
ClockManager, Perf, Pmgr, Therm, OBJVOLT, Fan, and Lpwr under Unicorn for
chips 0x1e (GP102), 0x20 (GP106), and 0x21 (GP107), and records all slot
differences plus Perf change-sequence version selection bytes (+0x358..0x35b).

Supports --check to verify reports/gp106/m6a-clock-perf-hal-diff.json.
Evidence class: [E] original instructions under Unicorn.
"""
import argparse
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import check_gpu_memory_placement_binary as o

ROOT = Path(__file__).resolve().parents[2]
OUT_PATH = ROOT / "reports/gp106/m6a-clock-perf-hal-diff.json"
CHIPS = {
    0x1e: ("GP102", 0x132000a1, 0x132a1000),
    0x20: ("GP106", 0x136000a1, 0x136a1000),
    0x21: ("GP107", 0x137000a1, 0x137a1000),
}
CLASSES = ("ClockManager", "Perf", "Pmgr", "Therm", "OBJVOLT", "Fan", "Lpwr")


def slots(base, size):
    found = {}
    for offset in range(0, size, 8):
        name = o.function_at(o.q(base + offset))
        if name:
            found[f"{offset:#x}"] = name
    return found


def bind_power_classes(report):
    by_label = {c["class_label"]: c for c in report["classes"]}
    result, raw = {}, {}
    for label in CLASSES:
        c = by_label[label]
        size = max(int(slot, 16) for slot in c["hal_slots"]) + 0x2000 if c["hal_slots"] else 0x2000
        allocation = o.allocate(size + 0x1000)
        engine = allocation + int(c["engine_object_offset_in_allocation"], 16)
        for binder in c["binders"] + c["property_binders"]:
            convention = c["argument_conventions"][binder]
            if "rsi" not in convention:
                continue
            offset = int(convention["object_argument"].replace("object", "") or "0", 16)
            owner = lambda text: o.CHIP if "GpuHalspecOwner" in text else o.RM
            o.call(binder, engine + offset, owner(convention["rsi"]), owner(convention["rdx"]))
        result[label] = slots(engine, size)
        raw[label] = bytes(o.cpu.mem_read(engine, size))
    return result, raw


def build_report():
    report = json.loads((ROOT / "reports/gv100-engine-hal-bindings.json").read_text())
    assert report["original_sha256"] == o.DIGEST
    per = {}
    for chip, (name, boot0, boot42) in CHIPS.items():
        o.TEMPLATE = o.build_template(chip, boot0, boot42)
        o.reset(dict(registers={}, registry={}, sizes={}))
        o.install(o.by_name["_nv049765rm"], lambda args: 0, replace=True)
        bindings, raw = bind_power_classes(report)
        per[chip] = dict(
            name=name,
            bindings=bindings,
            perf_358_35c=raw["Perf"][0x358:0x35c].hex(),
        )

    diffs = {}
    for cls in CLASSES:
        s1e = per[0x1e]["bindings"][cls]
        s20 = per[0x20]["bindings"][cls]
        s21 = per[0x21]["bindings"][cls]
        all_slots = sorted(set(s1e) | set(s20) | set(s21), key=lambda s: int(s, 16))
        cls_diff = {}
        for sl in all_slots:
            if not (s1e.get(sl) == s20.get(sl) == s21.get(sl)):
                cls_diff[sl] = dict(
                    gp102=s1e.get(sl),
                    gp106=s20.get(sl),
                    gp107=s21.get(sl),
                )
        if cls_diff:
            diffs[cls] = cls_diff

    return dict(
        original_sha256=o.DIGEST,
        evidence="[E] original 580.178.04 binders and property initialisers under Unicorn",
        chips={f"{c:#x}": per[c]["name"] for c in sorted(CHIPS)},
        slot_counts={cls: len(per[0x20]["bindings"][cls]) for cls in CLASSES},
        perf_change_seq_flags_358_35c={f"{c:#x}": per[c]["perf_358_35c"] for c in sorted(CHIPS)},
        slot_differences_across_gp102_gp106_gp107=diffs,
    )


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true", help="Verify existing JSON matches Unicorn output")
    args = parser.parse_args()
    out = build_report()
    text = json.dumps(out, indent=1, sort_keys=False) + "\n"
    if args.check:
        existing = OUT_PATH.read_text()
        if existing != text:
            print(f"MISMATCH: {OUT_PATH} is out of date", file=sys.stderr)
            sys.exit(1)
        print(f"OK: {OUT_PATH} matches Unicorn output")
    else:
        OUT_PATH.write_text(text)
        print(f"Wrote {OUT_PATH}")


if __name__ == "__main__":
    main()
