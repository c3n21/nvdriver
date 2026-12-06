#!/usr/bin/env python3
"""Run a GP106 VFIO lab plan sequentially and stop on the first failure."""

import argparse
from datetime import datetime
import json
import os
from pathlib import Path
import re
import shlex
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ARMS = ("stock", "rust", "trace", "stress")
SETTINGS = ("LAB_MODPARAMS", "LAB_STRESS", "LAB_TIMEOUT")
STRESS = r"cycles=[1-9][0-9]{0,3} minutes=[1-9][0-9]{0,3} processes=[1-9][0-9]?"


def parse_plan(path):
    rows = []
    for number, line in enumerate(path.read_text().splitlines(), 1):
        try:
            tokens = shlex.split(line, comments=True)
            if not tokens:
                continue
            if len(tokens) < 2 or tokens[0] not in ARMS:
                raise ValueError(f"expected <arm> <label> [KEY=VALUE ...]; arms: {', '.join(ARMS)}")
            arm, label, *assignments = tokens
            if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.-]*", label):
                raise ValueError(f"invalid label: {label!r}")
            settings = {}
            for assignment in assignments:
                key, sep, value = assignment.partition("=")
                if not sep or key not in SETTINGS or key in settings:
                    raise ValueError(f"unknown, duplicate or malformed setting: {assignment!r}")
                if "\0" in value:
                    raise ValueError(f"NUL in {key}")
                if key == "LAB_TIMEOUT" and not re.fullmatch(r"[1-9][0-9]*", value):
                    raise ValueError("LAB_TIMEOUT must be a positive whole number of seconds")
                if key == "LAB_STRESS" and (arm != "stress" or not re.fullmatch(STRESS, value)):
                    raise ValueError("LAB_STRESS requires the stress arm and 'cycles=N minutes=M processes=P'")
                settings[key] = value
        except ValueError as error:
            raise ValueError(f"{path}:{number}: {error}") from error
        rows.append((number, arm, label, settings))
    if not rows:
        raise ValueError(f"{path}: no runs in plan")
    return rows


def report_command(results, arm):
    command = [sys.executable, str(HERE.parent / "lab_report.py"), str(results),
               "--json", str(results / "lab-report.json")]
    if arm == "stock":
        command.extend(("--stock", str(results)))
    return command


def results_path(output, run_root, arm, label):
    # run.sh prints the authoritative results path as its final line.
    lines = output.splitlines()
    if not lines or not lines[-1].startswith("results: "):
        raise ValueError("missing results marker from run.sh")
    result = Path(lines[-1].removeprefix("results: "))
    if (result.resolve().parent != run_root or not result.is_dir()
            or result.is_symlink() or not result.name.endswith(f"-{arm}-{label}")):
        raise ValueError(f"invalid results marker from run.sh: {result}")
    return result


def run_one(record, run_root, settings):
    arm, label = record["arm"], record["label"]
    env = {key: value for key, value in os.environ.items() if key not in SETTINGS}
    env.update(settings, LAB_ROOT=str(run_root))
    log = run_root / "runner.log"
    with log.open("w") as stream:
        runner = subprocess.run([str(HERE / "run.sh"), arm, label], env=env,
                                stdout=stream, stderr=subprocess.STDOUT)
    output = log.read_text(errors="replace")
    if runner.returncode:
        last_line = (output.strip().splitlines() or ["no runner output"])[-1]
        raise ValueError(f"run.sh exited {runner.returncode}: {last_line}; see {log}")
    results = results_path(output, run_root, arm, label)
    record["results"] = str(results)
    with (results / "lab-report.md").open("w") as stream:
        report = subprocess.run(report_command(results, arm), stdout=stream, stderr=subprocess.PIPE,
                                text=True, errors="replace")
    if report.returncode not in (0, 1):
        raise ValueError(f"lab_report.py exited {report.returncode}: {report.stderr.strip()}")
    data = json.loads((results / "lab-report.json").read_text())
    record["performance"] = data["performance"]["metrics"]
    if clock := data["clock"]:
        record["sm_clock_mhz_median"] = {
            name: clock[name]["sm_clock_mhz_median"] for name in ("baseline_probe", "sustained_probe")
            if clock[name] and "sm_clock_mhz_median" in clock[name]
        }
    if report.returncode or data["verdict"] != "PASS":
        reasons = "; ".join(data["regressions"]) or "no regression detail"
        raise ValueError(f"lab report: {reasons}")
    record["verdict"] = "PASS"


def main():
    parser = argparse.ArgumentParser(prog="batch.sh", description=__doc__)
    parser.add_argument("--dry-run", action="store_true", help="validate and print commands without running them")
    parser.add_argument("plan", type=Path, metavar="PLAN_FILE")
    args = parser.parse_args()
    try:
        rows = parse_plan(args.plan)
        root = Path(os.environ.get("LAB_ROOT") or "~/nvdriver-ref/lab-results").expanduser().resolve()
        if args.dry_run:
            batch_root = root / "<new-batch>"
        else:
            root.mkdir(parents=True, exist_ok=True)
            stamp = datetime.now().strftime("%Y%m%d-%H%M%S")
            batch_root = Path(tempfile.mkdtemp(prefix=f"batch-{stamp}-", dir=root))
            print(f"batch log: {batch_root / 'batch.log'}", flush=True)
        for index, (line, arm, label, settings) in enumerate(rows, 1):
            run_root = batch_root / f"run-{index:04d}"
            if args.dry_run:
                env = ["env", *(f"--unset={key}" for key in SETTINGS), f"LAB_ROOT={run_root}",
                       *(f"{key}={value}" for key, value in settings.items())]
                print(f"# {args.plan}:{line}")
                print(shlex.join([*env, str(HERE / "run.sh"), arm, label])
                      + f" >{shlex.quote(str(run_root / 'runner.log'))} 2>&1")
                results = run_root / "<results-from-run.sh>"
                print(shlex.join(report_command(results, arm))
                      + f" >{shlex.quote(str(results / 'lab-report.md'))}")
                continue

            run_root.mkdir()
            print(f"{args.plan}:{line}: {arm} {label} (output: {run_root / 'runner.log'})", flush=True)
            record = dict(line=line, arm=arm, label=label, results=None, verdict="FAIL")
            # Open the log before launching anything so an unavailable log stops the batch.
            with (batch_root / "batch.log").open("a") as log:
                try:
                    run_one(record, run_root, settings)
                except (OSError, KeyError, TypeError, ValueError) as error:
                    record["reason"] = str(error)
                log.write(json.dumps(record) + "\n")
            if record["verdict"] == "FAIL":
                print(f"{args.plan}:{line}: stopped at {arm} {label}: {record['reason']}", file=sys.stderr)
                return 1
            print(f"PASS: {record['results']}", flush=True)
    except (OSError, ValueError) as error:
        print(f"batch.sh: {error}", file=sys.stderr)
        return 2
    except KeyboardInterrupt:
        print("batch.sh: interrupted; no further runs started", file=sys.stderr)
        return 130
    return 0


if __name__ == "__main__":
    sys.exit(main())
