import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

from test_lab_report import HOST, LOG, PERF, control


GP106 = Path(__file__).resolve().parents[2] / "tools/gp106"
STUB = r'''#!/usr/bin/env bash
set -eu
printf '%s|%s|%s|%s|%s\n' "$1" "$2" "${LAB_MODPARAMS-unset}" \
    "${LAB_STRESS-unset}" "${LAB_TIMEOUT-unset}" >>"$CALLS"
case "$2" in
    refusal) echo 'refuse: a QEMU process is running'; exit 7 ;;
    missing) exit 0 ;;
    outside) echo "results: $FIXTURES"; exit 0 ;;
esac
res="$LAB_ROOT/20261206-120000-$1-$2"
mkdir -p "$res"
cp "$FIXTURES"/* "$res/"
if [[ $1 == stock ]]; then
    sed -i 's/arm=rust/arm=stock/' "$res/host.txt" "$res/lab.log"
    cp "$STOCK_CAPTURE" "$res/cap-smi.jsonl"
fi
case "$2" in
    unsafe) sed -i 's/host_after=ok/host_after=CHECK/;s/vm_exit=0/vm_exit=124/' "$res/host.txt" ;;
    slow) sed -i 's/3724.2/10/' "$res/baseline.txt" ;;
    guest-failure) sed -i 's/baseline rc=0/baseline rc=1/' "$res/lab.log" ;;
esac
printf 'results: %s\n' "$res"
'''


class BatchTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        # Copy the entry point to a sandbox. Its sibling run.sh can only be our stub.
        for path in ("tools/gp106/vfio-lab", "tools/ioctl_capture", "reports/gp106/lab-baselines"):
            (self.root / path).mkdir(parents=True)
        repo = GP106.parents[1]
        for path in (GP106 / "vfio-lab").glob("batch.*"):
            shutil.copy2(path, self.root / "tools/gp106/vfio-lab")
        for name in ("lab_report.py", "clock_summary.py", "stress_summary.py"):
            shutil.copyfile(GP106 / name, self.root / "tools/gp106" / name)
        for name in ("payload_diff.py", "replay_diff.py"):
            shutil.copyfile(repo / "tools/ioctl_capture" / name, self.root / "tools/ioctl_capture" / name)
        (self.root / "reports/gp106/lab-baselines/rust-tlb611.json").write_text(json.dumps({
            "known_control_differences": [], "performance_floors": {"fp32_fma_GFLOPS": 3600},
        }))
        self.script = self.root / "tools/gp106/vfio-lab/batch.sh"
        stub = self.script.with_name("run.sh")
        stub.write_text(STUB)
        stub.chmod(0o755)
        self.calls = self.root / "calls"
        self.lab = self.root / "lab results"
        fixtures = self.root / "fixtures"
        fixtures.mkdir()
        (fixtures / "host.txt").write_text(HOST)
        (fixtures / "lab.log").write_text(LOG)
        (fixtures / "baseline.txt").write_text(PERF)
        (fixtures / "clock-load.txt").write_text("sm_clock_mhz_min 1506\nsm_clock_mhz_median 1506\n"
                                                "sm_clock_mhz_max 1506\nprobe_ms 25\n")
        stock = self.root / "stock.jsonl"
        stock.write_text(control(1, "00"))
        self.env = dict(os.environ, HOME=str(self.root), LAB_ROOT=str(self.lab), CALLS=str(self.calls),
                        FIXTURES=str(fixtures), STOCK_CAPTURE=str(stock), LAB_TIMEOUT="777",
                        LAB_STRESS="inherited", LAB_MODPARAMS="inherited", PYTHONDONTWRITEBYTECODE="1")

    def batch(self, plan, *flags):
        path = self.root / "plan.txt"
        path.write_text(plan)
        return subprocess.run([str(self.script), *flags, str(path)], cwd=self.root, env=self.env,
                              text=True, capture_output=True, timeout=15)

    def entries(self):
        log, = self.lab.glob("batch-*/batch.log")
        return [json.loads(line) for line in log.read_text().splitlines()]

    def test_dry_run_quotes_values_without_evaluating_or_creating_files(self):
        proc = self.batch('# comment\n\nstock clock\nrust clock LAB_MODPARAMS="gp106_msi=1 $(touch PWNED)" # inline\n',
                          "--dry-run")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertIn("'LAB_MODPARAMS=gp106_msi=1 $(touch PWNED)'", proc.stdout)
        self.assertIn("--stock", proc.stdout)
        self.assertIn("lab_report.py", proc.stdout)
        for path in (self.calls, self.lab, self.root / "PWNED"):
            self.assertFalse(path.exists())

    def test_invalid_last_row_prevents_any_run(self):
        for row in ("wrong label", "rust ../unsafe", "rust label X=1", "rust label LAB_TIMEOUT=oops",
                    "rust label LAB_TIMEOUT=2 LAB_TIMEOUT=3", 'rust label LAB_MODPARAMS="unterminated',
                    'stress label LAB_STRESS="cycles=0 minutes=1 processes=1"'):
            with self.subTest(row=row):
                proc = self.batch(f"stock clock\n{row}\n")
                self.assertNotEqual(proc.returncode, 0)
                self.assertIn("plan.txt:2:", proc.stderr)
                self.assertFalse(self.calls.exists())
                self.assertFalse(self.lab.exists())

    def test_sequential_reports_and_per_row_settings(self):
        proc = self.batch('stock clock\nrust clock LAB_MODPARAMS="a=1 b=2" LAB_TIMEOUT=30\nrust clock\n')
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        self.assertEqual(self.calls.read_text().splitlines(), ["stock|clock|unset|unset|unset",
                         "rust|clock|a=1 b=2|unset|30", "rust|clock|unset|unset|unset"])
        records = self.entries()
        self.assertEqual([entry["verdict"] for entry in records], ["PASS"] * 3)
        self.assertEqual(records[1]["performance"]["fp32_fma_GFLOPS"], 3724.2)
        self.assertEqual(records[1]["sm_clock_mhz_median"], {"sustained_probe": 1506})
        paths = {Path(record["results"]) for record in records}
        self.assertEqual(len(paths), 3)
        for path in paths:
            self.assertTrue((path / "lab-report.md").is_file())
            self.assertTrue((path / "lab-report.json").is_file())
        stock = Path(records[0]["results"])
        self.assertEqual(json.loads((stock / "lab-report.json").read_text())["control"]["stock_capture"], str(stock))

    def assert_stopped(self, label, reason):
        proc = self.batch(f"rust good\nrust {label}\nrust never\n")
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn(reason, proc.stderr)
        self.assertEqual([line.split("|")[1] for line in self.calls.read_text().splitlines()], ["good", label])
        self.assertEqual([entry["verdict"] for entry in self.entries()], ["PASS", "FAIL"])

    def test_stops_on_run_refusal(self):
        self.assert_stopped("refusal", "refuse: a QEMU process is running")

    def test_stops_on_missing_result(self):
        self.assert_stopped("missing", "results marker")

    def test_stops_on_results_outside_the_run_root(self):
        self.assert_stopped("outside", "invalid results marker")

    def test_stops_on_host_anomaly_despite_zero_runner_exit(self):
        self.assert_stopped("unsafe", "host_after=CHECK")

    def test_stops_on_report_regression(self):
        self.assert_stopped("slow", "below floor")

    def test_stops_on_guest_failure(self):
        self.assert_stopped("guest-failure", "guest baseline: rc=1")


if __name__ == "__main__":
    unittest.main()
