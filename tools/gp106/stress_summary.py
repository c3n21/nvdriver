#!/usr/bin/env python3
"""Summarize a GP106 VFIO stress run, including incomplete guest runs."""

import argparse
from collections import defaultdict
import json
import math
from pathlib import Path
import re
from statistics import median


STEP = re.compile(r"LAB step ([a-z0-9_-]+) rc=(\d+)")
BEGIN = re.compile(r"LAB begin ([a-z0-9_-]+)")
CYCLE = re.compile(r"cycle-([1-9]\d*)-(.+)")
SINGLE_BASELINE = re.compile(r"(?:cycle|soak)-\d+-baseline\.txt")
CONFIG = re.compile(r"cycles=([1-9][0-9]{0,3}) minutes=[1-9][0-9]{0,3} processes=[1-9][0-9]?")
METRIC = re.compile(r"(\w+_(?:GBps|GFLOPS))\s+(\S+)")
ERROR = re.compile(
    r"\berrors?\b|\bfailed\b|\bfailure\b|\bCORRUPT(?:ION)?\b|\bXid\b|"
    r"\bOops\b|\bBUG:|WARNING:|Kernel panic|blocked for more than|lockup",
    re.IGNORECASE,
)


def lines(path):
    try:
        return path.read_text(errors="replace").splitlines()
    except FileNotFoundError:
        return []


def summarize(root):
    settings = CONFIG.fullmatch("\n".join(lines(root / "LAB_STRESS")))
    cycles = {str(i): "not_run" for i in range(1, int(settings[1]) + 1)} if settings else {}
    started = {}
    first_failure = None
    done = False
    for line in lines(root / "lab.log"):
        if match := BEGIN.fullmatch(line):
            started[match[1]] = None
        elif match := STEP.fullmatch(line):
            started[match[1]] = int(match[2])
        elif line == "LAB done":
            done = True

    outputs = []
    for step, rc in started.items():
        if match := CYCLE.fullmatch(step):
            cycle, phase = match.groups()
            if rc != 0:
                cycles[cycle] = "fail"
            elif cycles.get(cycle) != "fail":
                cycles[cycle] = "pass" if phase == "rmmod" else "incomplete"
        if rc != 0 and first_failure is None:
            first_failure = {"step": step, "rc": rc}
        outputs.append((root / f"{step}.txt", rc == 0))
        if step == "parallel":
            outputs.extend((path, rc == 0) for path in sorted(root.glob("parallel-*-baseline.txt")))
        outputs.append((root / f"{step}.dmesg", False))

    host_rc = None
    for line in lines(root / "host.txt"):
        if match := re.fullmatch(r"vm_exit=(\d+)", line):
            host_rc = int(match[1])
    if first_failure is None and (not done or host_rc):
        first_failure = {"step": "guest", "rc": host_rc or None}

    metrics = defaultdict(list)
    single_process_minima = {}
    parallel_samples = {}
    errors = []
    for path, ok in outputs:
        content = lines(path)
        sample = ok and path.name.endswith("-baseline.txt") and "result ok" in content
        # lspci and nvidia-smi -q are descriptive dumps ("Advanced Error Reporting", "ECC Errors" headings), not events.
        scan_errors = not (path.name.startswith("lspci") or "smi_q" in path.name)
        for line in content:
            if scan_errors and ERROR.search(line):
                errors.append({"file": path.name, "line": line})
            if sample:
                if match := METRIC.fullmatch(line):
                    try:
                        value = float(match[2])
                    except ValueError:
                        continue
                    if math.isfinite(value):
                        key = match[1]
                        metrics[key].append(value)
                        if SINGLE_BASELINE.fullmatch(path.name):
                            single_process_minima[key] = min(single_process_minima.get(key, value), value)
                        elif path.name.startswith("parallel-"):
                            parallel_samples.setdefault(path.name, {})[key] = value

    return {
        "cycles": cycles,
        "metrics": {key: {"min": min(values), "median": median(values), "max": max(values)}
                    for key, values in metrics.items()},
        "single_process_minima": single_process_minima,
        "parallel_samples": parallel_samples,
        "error_lines": errors,
        "first_failure": first_failure,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("results", type=Path)
    args = parser.parse_args()
    if not args.results.is_dir():
        parser.error(f"not a results directory: {args.results}")
    print(json.dumps(summarize(args.results), indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
