#!/usr/bin/env python3
"""Summarize GP106 VFIO clock probe and nvidia-smi artifacts as JSON."""

import argparse
from collections import Counter
import csv
import json
from math import isfinite
from pathlib import Path
from statistics import median


PROBE_KEYS = ("sm_clock_mhz_min", "sm_clock_mhz_median", "sm_clock_mhz_max", "probe_ms")
SMI_COLUMNS = {
    "clocks.sm": "sm_mhz", "clocks.current.sm": "sm_mhz",
    "clocks.mem": "mem_mhz", "clocks.current.memory": "mem_mhz",
    "power.draw": "power_w", "temperature.gpu": "temperature_c",
    "clocks_throttle_reasons.active": "throttle_reasons",
    "clocks_event_reasons.active": "throttle_reasons",
}


def number(text):
    try:
        value = float(text)
    except ValueError:
        return None
    return value if isfinite(value) else None


def read_probe(path):
    if not path.is_file():
        return None
    values = {}
    with path.open() as source:
        for line in source:
            fields = line.split()
            if len(fields) == 2 and fields[0] in PROBE_KEYS:
                values[fields[0]] = number(fields[1])
    if any(values.get(key) is None or values[key] <= 0 for key in PROBE_KEYS):
        return None
    low, middle, high, _ = (values[key] for key in PROBE_KEYS)
    return values if low <= middle <= high else None


def read_smi(path):
    if not path.is_file():
        return None
    with path.open(newline="") as source:
        reader = csv.reader(source, skipinitialspace=True)
        header = next(reader, [])
        columns = [SMI_COLUMNS.get(field.partition(" ")[0]) for field in header]
        if not any(columns):
            return None
        samples = {key: [] for key in columns if key and key != "throttle_reasons"}
        reasons = Counter()
        rows = 0
        for row in reader:
            if len(row) != len(header):
                continue
            rows += 1
            for key, field in zip(columns, row):
                tokens = field.split()
                if not tokens:
                    continue
                if key == "throttle_reasons" and tokens[0].lower().startswith("0x"):
                    try:
                        reasons[hex(int(tokens[0], 16))] += 1
                    except ValueError:
                        pass
                elif key in samples and (value := number(tokens[0])) is not None:
                    samples[key].append(value)
    return {
        "rows": rows,
        "metrics": {key: {"count": len(values), "min": min(values), "median": median(values), "max": max(values)}
                    for key, values in samples.items() if values},
        "throttle_reasons": dict(reasons),
    }


def summarize(results):
    return {
        "baseline_probe": read_probe(results / "baseline.txt"),
        "sustained_probe": read_probe(results / "clock-load.txt"),
        "smi": read_smi(results / "smi-under-load.csv"),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("results", type=Path, help="one stock or Rust lab results directory")
    results = parser.parse_args().results
    if not results.is_dir():
        parser.error(f"not a results directory: {results}")
    print(json.dumps(summarize(results), indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
