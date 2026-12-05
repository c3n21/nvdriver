#!/usr/bin/env python3
"""Chip HAL 0x20 (GP106) versus 0x21 (GP107): PMU and power-class bindings.

Runs the original 580.178.04 binders and property initialisers of the PMU,
SEC2, ACR, LSFM, BSP (NVDEC), Falcon, display (DPU getter) and the power
classes (Perf, Therm, OBJVOLT, ClockManager, Pmgr, Fan, Lpwr) under Unicorn
for each chip HAL index, records every object slot that holds a function and
diffs them. It then executes the original firmware getters (PMU LS bundle and
signature, SEC2 LS bundle, HS ACR bundle, SEC2 HS loader bundle, DPU LS
bundle) for each chip. No GPU access; CPU-only fixtures as in ls_firmware.py.

Evidence class: [E] original instructions under Unicorn.
"""
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import check_gpu_memory_placement_binary as o

ROOT = Path(__file__).resolve().parents[2]
CHIPS = {0x1e: ("GP102", 0x132000a1, 0x132a1000), 0x1f: ("GP104", 0x134000a1, 0x134a1000),
         0x20: ("GP106", 0x136000a1, 0x136a1000), 0x21: ("GP107", 0x137000a1, 0x137a1000)}
CLASSES = (None, "KernelPmu", "OBJSEC2", "OBJACR", "OBJLSFM", "OBJBSP", "Perf", "KernelPerf",
           "Therm", "OBJVOLT", "ClockManager", "Pmgr", "Fan", "Lpwr")
# Display binder (DPU getter at +0x1548); its RmHalspecOwner+0x12 display-IP
# index is swept because the harness has no display-IP discovery.
DISPLAY_BINDER = "_nv005960rm"
DISPLAY_IPS = range(0, 32)


def canonical(address):
    return address - o.BASES[".rodata"] + 0x111d660


def slots(base, size):
    found = {}
    for offset in range(0, size, 8):
        name = o.function_at(o.q(base + offset))
        if name:
            found[f"{offset:#x}"] = name
    return found


def bind_classes(report):
    by_label = {c["class_label"]: c for c in report["classes"]}
    result, failures, raw = {}, {}, {}
    for label in CLASSES:
        c = by_label[label]
        size = max(int(slot, 16) for slot in c["hal_slots"]) + 0x2000 if c["hal_slots"] else 0x2000
        allocation = o.allocate(size + 0x1000)
        engine = allocation + int(c["engine_object_offset_in_allocation"], 16)
        for binder in c["binders"] + c["property_binders"]:
            convention = c["argument_conventions"][binder]
            if "rsi" not in convention:
                # The creation routine itself; it needs the full object
                # factory and is not a binder this harness can run alone.
                failures[f"{label}:{binder}"] = "creation routine, not run"
                continue
            offset = int(convention["object_argument"].replace("object", "") or "0", 16)
            owner = lambda text: o.CHIP if "GpuHalspecOwner" in text else o.RM
            try:
                o.call(binder, engine + offset, owner(convention["rsi"]), owner(convention["rdx"]))
            except AssertionError as error:
                failures[f"{label}:{binder}"] = str(error)[:200]
        result[str(label)] = slots(engine, size)
        raw[str(label)] = bytes(o.cpu.mem_read(engine, size))
    falcon = o.allocate(0x1000)
    o.call("_nv005876rm", falcon, o.CHIP, o.RM)
    result["Falcon(_nv005876rm)"] = slots(falcon, 0x1000)
    raw["Falcon(_nv005876rm)"] = bytes(o.cpu.mem_read(falcon, 0x1000))
    return result, failures, raw


def property_differences(a, b, function_slots):
    """Byte ranges (outside function-pointer slots) that differ between chips."""
    out = {}
    for label in sorted(set(a) & set(b)):
        skip = {int(slot, 16) for slot in function_slots.get(label, {})}
        changed = [i for i in range(min(len(a[label]), len(b[label])))
                   if a[label][i] != b[label][i] and (i & ~7) not in skip]
        if changed:
            out[label] = {f"{i:#x}": dict(gp106=f"{a[label][i]:#04x}", gp107=f"{b[label][i]:#04x}")
                          for i in changed}
    return out


def display_dpu():
    found, slot_maps = {}, {}
    for ip in DISPLAY_IPS:
        o.reset(dict(registers={}, registry={}, sizes={}))
        o.cpu.mem_write(o.RM + 0x12, ip.to_bytes(2, "little"))
        display = o.allocate(0x4000)
        try:
            o.call(DISPLAY_BINDER, display, o.RM, o.CHIP)
        except AssertionError as error:
            found[ip] = f"fail:{str(error)[:80]}"
            continue
        getter = o.function_at(o.q(display + 0x1548))
        if getter:
            found[ip] = getter
        if ip == 7:
            slot_maps["Display(_nv005960rm, display IP 7)"] = slots(display, 0x4000)
    o.cpu.mem_write(o.RM + 0x12, bytes(2))
    return found, slot_maps


def getters():
    """Firmware data getters the original selects for this chip."""
    out = {}
    o.reset(dict(registers={}, registry={}, sizes={}))
    acr = o.allocate(0x1000)
    o.call("_nv005947rm", acr, o.CHIP, o.RM)
    out["acr+0x1f0"] = o.function_at(o.q(acr + 0x1f0))
    out["hs_acr_bundle"] = f"{canonical(o.call(o.q(acr + 0x1f0), acr)):#x}"
    pmux = o.allocate(0x2000)
    pmu = pmux + 8
    o.call("_nv005744rm", pmux, o.CHIP, o.RM)
    o.call("_nv005852rm", pmu, o.RM, o.CHIP)
    falcon = o.allocate(0x1000)
    o.call("_nv005876rm", falcon, o.CHIP, o.RM)
    o.wq(o.q(pmu + 0x200) + 0x18, falcon)
    o.wd(falcon + 0x650, 1)
    lsfm = o.allocate(0x1000)
    o.call("_nv006000rm", lsfm, o.CHIP, o.RM)
    o.call("_nv005835rm", lsfm, o.RM, o.CHIP)
    o.wq(o.GPU + 0x2310, lsfm)
    o.wb(falcon + 0x3a9, 0)
    out["pmu_ls_bundle"] = f"{canonical(o.call('_nv052119rm', o.GPU, pmu)):#x}"
    out["pmu+0x318"] = o.function_at(o.q(pmu + 0x318))
    out["pmu_ls_signature"] = f"{canonical(o.call('_nv052142rm', o.GPU, pmu)):#x}"
    out["pmu+0x378"] = o.function_at(o.q(pmu + 0x378))
    sec2 = o.allocate(0x2000)
    o.call("_nv005735rm", sec2, o.CHIP, o.RM)
    o.call("_nv005840rm", sec2, o.CHIP, o.RM)
    out["sec2+0x2d8"] = o.function_at(o.q(sec2 + 0x2d8))
    out["sec2_ls_bundle"] = f"{canonical(o.call(o.q(sec2 + 0x2d8), sec2)):#x}"
    loader = o.allocate(0x1000)
    for binder in ("_nv006010rm", "_nv006011rm"):
        o.call(binder, loader, o.CHIP, o.RM)
    out["sec2+0x3a0"] = o.function_at(o.q(loader + 0x3a0))
    out["sec2_hs_loader_bundle"] = f"{canonical(o.call(o.q(loader + 0x3a0), loader)):#x}"
    out["dpu_getter_by_display_ip"], display_slots = display_dpu()
    getter = {v for v in out["dpu_getter_by_display_ip"].values() if v.startswith("_nv")}
    out["dpu_ls_bundles"] = sorted(f"{canonical(o.call(name)):#x}" for name in getter)
    return out, display_slots


# OBJBSP (NVDEC) firmware getter slots; on GV100 +0x288 is the NVDEC LS image,
# +0x2c8 its descriptor and +0x2e8 its signature (tools/extract_gv100_firmware.py).
BSP_FIRMWARE_SLOTS = ("0x278", "0x288", "0x2c0", "0x2c8", "0x2e8")


def bsp_firmware(bindings):
    out = {}
    for slot in BSP_FIRMWARE_SLOTS:
        name = bindings["OBJBSP"][slot]
        address = o.call(name)
        out[slot] = dict(getter=name, descriptor=f"{canonical(address):#x}",
                         decoded_size=f"{o.d(address):#x}", stored_bytes=f"{o.d(address + 4):#x}",
                         flags=f"{o.d(address + 0x10):#x}")
    return out


def bundle_tags(address):
    base = address - 0x111d660 + o.BASES[".rodata"]
    return [dict(tag=f"{o.d(base + 8 + 16 * i):#x}",
                 descriptor=f"{canonical(o.q(base + 16 + 16 * i)):#x}")
            for i in range(o.d(base))]


def main():
    report = json.loads((ROOT / "reports/gv100-engine-hal-bindings.json").read_text())
    assert report["original_sha256"] == o.DIGEST
    per_chip = {}
    for chip, (name, boot0, boot42) in CHIPS.items():
        o.TEMPLATE = o.build_template(chip, boot0, boot42)
        o.reset(dict(registers={}, registry={}, sizes={}))
        o.install(o.by_name["_nv049765rm"], lambda args: 0, replace=True)
        bindings, failures, raw = bind_classes(report)
        chip_getters, display_slots = getters()
        bindings.update(display_slots)
        chip_getters["nvdec_ls"] = bsp_firmware(bindings)
        per_chip[chip] = dict(name=name, bindings=bindings, binder_failures=failures,
                              getters=chip_getters, raw=raw)
    a, b = per_chip[0x20]["bindings"], per_chip[0x21]["bindings"]
    differences = {}
    for label in sorted(set(a) | set(b)):
        sa, sb = a.get(label, {}), b.get(label, {})
        diff = {slot: dict(gp106=sa.get(slot), gp107=sb.get(slot))
                for slot in sorted(set(sa) | set(sb), key=lambda s: int(s, 16))
                if sa.get(slot) != sb.get(slot)}
        if diff:
            differences[label] = diff
    bundles = {}
    for chip in (0x20, 0x21):
        g = per_chip[chip]["getters"]
        for key in ("hs_acr_bundle", "pmu_ls_bundle", "sec2_ls_bundle", "sec2_hs_loader_bundle"):
            bundles.setdefault(g[key], bundle_tags(int(g[key], 16)))
        for value in g["dpu_ls_bundles"]:
            bundles.setdefault(value, bundle_tags(int(value, 16)))
    out = dict(
        original_sha256=o.DIGEST,
        evidence="[E] original 580.178.04 binders and getters under Unicorn; chip HAL index at "
                 "GpuHalspecOwner+0x10; no GPU access",
        chips={f"{c:#x}": v["name"] for c, v in per_chip.items()},
        getters={f"{c:#x}": v["getters"] for c, v in per_chip.items()},
        bundles=bundles,
        slot_counts={f"{c:#x}": {k: len(v) for k, v in p["bindings"].items()}
                     for c, p in per_chip.items()},
        binder_failures={f"{c:#x}": p["binder_failures"] for c, p in per_chip.items()},
        gp106_vs_gp107_slot_differences=differences,
        gp106_vs_gp107_property_byte_differences=property_differences(
            per_chip[0x20]["raw"], per_chip[0x21]["raw"],
            {k: {**per_chip[0x20]["bindings"].get(k, {}), **per_chip[0x21]["bindings"].get(k, {})}
             for k in per_chip[0x20]["raw"]}),
        gp106_bindings=a,
    )
    path = ROOT / "reports/gp106/m4-pmu-hal-diff.json"
    path.write_text(json.dumps(out, indent=1, sort_keys=False) + "\n")
    total = sum(len(v) for v in differences.values())
    print(f"GP106 vs GP107: {total} differing slots in {len(differences)} classes; "
          f"getters 0x20 {per_chip[0x20]['getters']['pmu+0x318']} "
          f"0x21 {per_chip[0x21]['getters']['pmu+0x318']}")


if __name__ == "__main__":
    main()
