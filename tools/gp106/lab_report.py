#!/usr/bin/env python3
"""Report a completed GP106 VFIO lab run from saved artifacts only."""

import argparse
import json
from math import isfinite
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
from gp106 import clock_summary, stress_summary
from ioctl_capture import payload_diff, replay_diff

DEFAULT_STOCK = Path("~/nvdriver-ref/lab-results/20261204-221741-stock-capture")
DEFAULT_BASELINE = ROOT / "reports/gp106/lab-baselines/rust-tlb611.json"
HOST_FUNCTIONS = ("0000:01:00.0", "0000:01:00.1")  # vfio-lab/run.sh
CAPTURE_ORDER = ("smi_L", "smi", "cuda_basic")  # first reply wins, in guest capture order
STEP = re.compile(r"LAB (step|capture) (\S+) rc=(\S+)")
NOTE = re.compile(r"\bbringup note\s+(?:0x)?(4c47[0-9a-f]{4})\s+(?:0x)?([0-9a-f]+)\b", re.I)


def integer(value):
    return int(value) if re.fullmatch(r"\d+", value) else None


def read_host(root):
    values, drivers = {}, {}
    for line in stress_summary.lines(root / "host.txt"):
        if line.startswith("arm="):
            values.update(field.split("=", 1) for field in line.split() if "=" in field)
        elif match := re.fullmatch(r"(\S+) driver=(\S*)", line):
            drivers[match[1]] = match[2]
        elif match := re.fullmatch(r"(\w+)=(.*)", line):
            values[match[1]] = match[2]

    host = {key: integer(values.get(key, "")) for key in ("taint_before", "taint_after", "vm_exit")}
    host.update(host_after=values.get("host_after"), drivers=drivers, anomalies=[])
    anomalies = host["anomalies"]
    if None in (host["taint_before"], host["taint_after"]):
        anomalies.append("missing or invalid host taint evidence")
    elif host["taint_before"] != host["taint_after"]:
        anomalies.append(f"host taint changed: {host['taint_before']} → {host['taint_after']}")
    if host["vm_exit"] != 0:
        anomalies.append(f"vm_exit={host['vm_exit']} (expected 0)")
    if host["host_after"] != "ok":
        anomalies.append(f"host_after={host['host_after']} (expected ok)")
    for bdf in HOST_FUNCTIONS:
        if drivers.get(bdf) != "vfio-pci":
            anomalies.append(f"{bdf} driver={drivers.get(bdf)} (expected vfio-pci)")
    return host, {key: values.get(key) for key in ("arm", "label", "module_sha256", "git")}


def read_guest(root):
    steps, pending = [], {}
    arm = params = None
    done = False
    for line in stress_summary.lines(root / "lab.log"):
        if match := re.fullmatch(r"LAB start arm=(\S+).*", line):
            arm = match[1]
        elif line.startswith("LAB modparams:"):
            params = line.partition(":")[2].strip()
        elif match := stress_summary.BEGIN.fullmatch(line):
            entry = {"kind": "step", "step": match[1], "rc": None}
            pending[match[1]] = entry
            steps.append(entry)
        elif match := STEP.match(line):
            kind, step, raw = match.groups()
            rc = integer(raw)
            if kind == "step" and step in pending:
                pending.pop(step)["rc"] = raw if rc is None else rc
            else:
                steps.append({"kind": kind, "step": step, "rc": raw if rc is None else rc})
        elif line == "LAB done":
            done = True

    failure = next(({"step": entry["step"], "rc": entry["rc"]} for entry in steps
                    if entry["rc"] != 0 and not (entry["kind"] == "step" and
                    entry["step"] == "smi-under-load" and entry["rc"] == 143)), None)
    if failure is None and (not arm or not steps or not done):
        failure = {"step": "guest", "rc": None}
    return {"arm": arm, "steps": steps, "done": done, "first_failure": failure}, params


def performance(root, guest, stress, floors):
    metrics = {}
    regressions = []
    path = root / "baseline.txt"
    if stress is not None:
        metrics = stress["single_process_minima"]
        source = "single-process stress minima"
    elif path.is_file() or any(step["step"] == "baseline" for step in guest["steps"]):
        content = stress_summary.lines(path)
        if "result ok" not in content:
            regressions.append("baseline.txt missing successful 'result ok'")
        for line in content:
            if match := stress_summary.METRIC.fullmatch(line):
                if (value := clock_summary.number(match[2])) is not None:
                    metrics[match[1]] = value
        source = path.name
    else:
        source = None
    if source:
        for metric, floor in floors.items():
            if metric not in metrics:
                regressions.append(f"{source}: missing {metric}")
            elif metrics[metric] < floor:
                regressions.append(f"{metric} {metrics[metric]:g} below floor {floor:g} ({source})")
    return {"source": source, "metrics": metrics, "floors": floors}, regressions


def capture_files(root):
    captures = {path.stem.removeprefix("cap-"): path for path in sorted(root.glob("cap-*.jsonl"))}
    return {name: captures[name] for name in (*CAPTURE_ORDER, *captures) if name in captures}


def pairs(keys):
    return [{"cmd": cmd, "request": request} for cmd, request in sorted(keys)]


def compare_captures(root, stock_root, known):
    captures, stock_captures = capture_files(root), capture_files(stock_root)
    ours, stock = payload_diff.load(captures.values()), payload_diff.load(stock_captures.values())
    common = ours.keys() & stock.keys()
    differences = payload_diff.differences(stock, ours)
    keys = differences.keys()
    if not captures:
        unavailable = "no candidate captures"
    elif not stock_captures:
        unavailable = "no stock captures"
    elif not common:
        unavailable = "no common control pairs"
    else:
        unavailable = None
    control = {
        "available": unavailable is None, "unavailable_reason": unavailable,
        "stock_capture": str(stock_root), "common": len(common),
        "stock_only": len(stock.keys() - ours.keys()), "ours_only": len(ours.keys() - stock.keys()),
        "differences": [dict(pair, detail=differences[(pair["cmd"], pair["request"])]) for pair in pairs(keys)],
        "known": pairs(known & keys), "new": pairs(keys - known),
        "fixed": pairs((known & common) - keys), "uncompared": pairs(known - common),
    }
    sequence = {}
    for name in captures:
        if name in stock_captures:
            expected, actual = replay_diff.load_raw(stock_captures[name]), replay_diff.load_raw(captures[name])
            sequence[name] = {"stock_steps": len(expected), "ours_steps": len(actual),
                              "differences": replay_diff.diff_workload(name, expected, actual)}
    return control, sequence


def bringup_notes(root):
    notes = {}
    for path in sorted(root.iterdir()):
        if not path.is_file() or not (path.name.startswith("dmesg") or path.suffix == ".dmesg"):
            continue
        for line in stress_summary.lines(path):
            if match := NOTE.search(line):
                entry = notes.setdefault(line, {"tag": "0x" + match[1].lower(), "value": "0x" + match[2].lower(),
                                                "line": line, "files": []})
                if path.name not in entry["files"]:
                    entry["files"].append(path.name)
    return list(notes.values())


def make_report(root, stock_root, baseline):
    known = {(item["cmd"], item["request"]) for item in baseline["known_control_differences"]}
    if any(type(cmd) is not int or not isinstance(request, str) for cmd, request in known):
        raise ValueError("baseline control pairs require integer cmd and string request")
    floors = baseline["performance_floors"]
    if not isinstance(floors, dict) or any(type(v) not in (int, float) or not isfinite(v) or v < 0
                                           for v in floors.values()):
        raise ValueError("baseline performance floors must be finite nonnegative numbers")
    host, metadata = read_host(root)
    guest, params = read_guest(root)
    metadata["modparams"] = (root / "modparams").read_text().strip() if (root / "modparams").is_file() else params
    stress = stress_summary.summarize(root) if (root / "LAB_STRESS").is_file() or guest["arm"] == "stress" else None
    perf, perf_errors = performance(root, guest, stress, floors)
    clock = clock_summary.summarize(root)
    # The accepted Rust differences aren't fixes when looking at a stock run.
    control, sequence = compare_captures(root, stock_root, set() if guest["arm"] == "stock" else known)
    regressions = host["anomalies"] + perf_errors
    if metadata["arm"] != guest["arm"]:
        regressions.append(f"host/guest arm mismatch: {metadata['arm']} / {guest['arm']}")
    failure = guest["first_failure"]
    if failure:
        regressions.append(f"guest {failure['step']}: rc={failure['rc']} (missing/incomplete if None)")
    if stress and any(state != "pass" for state in stress["cycles"].values()):
        regressions.append("stress cycles did not all pass")
    if control["new"]:
        regressions.append(f"{len(control['new'])} new control reply differences")
    return {
        "results": str(root), "verdict": "FAIL" if regressions else "PASS", "regressions": regressions,
        "metadata": metadata, "host": host, "guest": guest, "performance": perf, "stress": stress,
        "clock": clock if any(value is not None for value in clock.values()) else None,
        "control": control, "sequence": sequence, "bringup_notes": bringup_notes(root),
    }


def markdown(report):
    metadata, host, guest = (report[key] for key in ("metadata", "host", "guest"))
    yield f"### GP106 lab `{Path(report['results']).name}` — {report['verdict']}"
    yield ""
    yield (f"- Arm `{metadata['arm']}`; git `{metadata['git'] or 'n/a'}`; "
           f"module SHA-256 `{metadata['module_sha256'] or 'n/a'}`; modparams `{metadata['modparams'] or 'n/a'}`.")
    yield (f"- Host: VM exit `{host['vm_exit']}`, taint `{host['taint_before']} → {host['taint_after']}`, "
           f"`host_after={host['host_after']}`; VFIO functions "
           f"{sum(host['drivers'].get(bdf) == 'vfio-pci' for bdf in HOST_FUNCTIONS)}/2.")
    yield f"- Guest: {len(guest['steps'])} steps/captures, {'done' if guest['done'] else 'incomplete'}."
    perf = report["performance"]
    if perf["source"]:
        metrics = ", ".join(f"{key.removesuffix('_GFLOPS').removesuffix('_GBps')} {value:g} "
                            f"{'GFLOPS' if key.endswith('_GFLOPS') else 'GB/s'}"
                            for key, value in sorted(perf["metrics"].items()))
        yield f"- Performance ({perf['source']}): {metrics or 'unavailable'}."
    if stress := report["stress"]:
        cycles = stress["cycles"]
        yield (f"- Stress: {sum(state == 'pass' for state in cycles.values())}/{len(cycles)} cycles passed, "
               f"{len(stress['error_lines'])} diagnostic lines flagged.")
        if workers := stress["parallel_samples"]:
            copies = [sample["kernel_copy_GBps"] for sample in workers.values() if "kernel_copy_GBps" in sample]
            bandwidth = f"; kernel copy {min(copies):g}–{max(copies):g} GB/s per worker" if copies else ""
            yield f"- Parallel stress (informational): {len(workers)} worker samples{bandwidth}."
    if clock := report["clock"]:
        stats = [f"{name} SM median {clock[name]['sm_clock_mhz_median']:g} MHz"
                 for name in ("baseline_probe", "sustained_probe") if clock[name]]
        if clock["smi"] is not None:
            stats.append(f"{clock['smi']['rows']} SMI samples")
        yield "- Clocks: " + ", ".join(stats) + "."
    control = report["control"]
    if control["available"]:
        yield (f"- Control replies: {len(control['differences'])}/{control['common']} differ "
               f"({len(control['known'])} known, {len(control['new'])} NEW, {len(control['fixed'])} fixed; "
               f"{len(control['uncompared'])} known pairs not compared).")
        for key in ("new", "fixed"):
            for pair in control[key][:5]:
                yield f"  - {key.upper()}: `{pair['cmd']:#010x}` request `{pair['request']}`."
    else:
        yield f"- Control replies: not compared ({control['unavailable_reason']})."
    if sequence := report["sequence"]:
        yield "- Sequence differences (informational): " + ", ".join(
            f"{name} {len(info['differences'])}" for name, info in sequence.items()) + "."
    if notes := report["bringup_notes"]:
        tags = sorted({note["tag"] for note in notes})
        preview = ", ".join(tags[:6]) + (", …" if len(tags) > 6 else "")
        yield f"- Bring-up notes: {len(notes)} entries, {len(tags)} tags ({preview})."
    for reason in report["regressions"]:
        yield f"- **Regression:** {reason}."


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("results", type=Path)
    parser.add_argument("--stock", type=Path, default=DEFAULT_STOCK, help="stock capture directory")
    parser.add_argument("--baseline", type=Path, default=DEFAULT_BASELINE, help="accepted differences and floors JSON")
    parser.add_argument("--json", type=Path, metavar="OUT", help="write full report JSON in addition to Markdown")
    args = parser.parse_args()
    root = args.results.expanduser()
    if not root.is_dir():
        parser.error(f"not a results directory: {root}")
    try:
        baseline = json.loads(args.baseline.expanduser().read_text())
        report = make_report(root, args.stock.expanduser(), baseline)
        if args.json:
            args.json.expanduser().write_text(json.dumps(report, indent=2, allow_nan=False) + "\n")
    except (OSError, KeyError, TypeError, ValueError) as error:
        print(f"lab_report: {error}", file=sys.stderr)
        return 2
    print("\n".join(markdown(report)))
    return int(report["verdict"] == "FAIL")


if __name__ == "__main__":
    sys.exit(main())
