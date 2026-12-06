import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


SCRIPT = Path(__file__).resolve().parents[2] / "tools/gp106/clock_summary.py"
HEADER = ("clocks.current.sm [MHz], clocks.current.memory [MHz], power.draw [W], "
          "temperature.gpu, clocks_event_reasons.active\n")


class ClockSummaryTests(unittest.TestCase):
    def summary(self, **files):
        with tempfile.TemporaryDirectory() as tmp:
            results = Path(tmp)
            for name, text in files.items():
                (results / name).write_text(text)
            command = subprocess.run([sys.executable, SCRIPT, results], capture_output=True, text=True)
            self.assertEqual(command.returncode, 0, command.stderr)
            return json.loads(command.stdout)

    def test_reports_distinct_baseline_and_sustained_probe_windows(self):
        report = self.summary(**{
            "baseline.txt": "clock_khz 1708500\nresult ok\nsm_clock_mhz_min 1504.5\n"
                            "sm_clock_mhz_median 1505.5\nsm_clock_mhz_max 1506\nprobe_ms 500.1\n",
            "clock-load.txt": "sm_clock_mhz_min 1500\nsm_clock_mhz_median 1501\n"
                              "sm_clock_mhz_max 1502\nprobe_ms 500.2\n",
        })
        self.assertEqual(report["baseline_probe"], {"sm_clock_mhz_min": 1504.5,
                         "sm_clock_mhz_median": 1505.5, "sm_clock_mhz_max": 1506, "probe_ms": 500.1})
        self.assertEqual(report["sustained_probe"]["sm_clock_mhz_median"], 1501)

    def test_unsupported_fields_are_not_zero_samples(self):
        report = self.summary(**{"smi-under-load.csv": HEADER +
            "1900 MHz, 4004 MHz, 65.5 W, 45, 0x0000000000000000\n"
            "1920 MHz, 4004 MHz, [N/A], 46, 0x0000000000000004\n"
            "[Not Supported], 4004 MHz, 70 W, 47, [N/A]\n"
            "partial, line\n"})["smi"]
        self.assertEqual(report["rows"], 3)
        self.assertEqual(report["metrics"]["sm_mhz"], {"count": 2, "min": 1900, "median": 1910, "max": 1920})
        self.assertEqual(report["metrics"]["mem_mhz"]["median"], 4004)
        self.assertEqual(report["metrics"]["power_w"]["median"], 67.75)
        self.assertEqual(report["metrics"]["temperature_c"]["max"], 47)
        self.assertEqual(report["throttle_reasons"], {"0x0": 1, "0x4": 1})

    def test_missing_or_incomplete_artifacts_do_not_report_a_measurement(self):
        report = self.summary(**{"baseline.txt": "clock_khz 1708500\nsm_clock_mhz_min 1900\n",
                                 "smi-under-load.csv": HEADER + "[N/A], [N/A], [N/A], [N/A], [N/A]\n"})
        self.assertIsNone(report["baseline_probe"])
        self.assertIsNone(report["sustained_probe"])
        self.assertEqual(report["smi"]["metrics"], {})
        self.assertIsNone(self.summary()["smi"])
        self.assertIsNone(self.summary(**{"smi-under-load.csv": ""})["smi"])


if __name__ == "__main__":
    unittest.main()
