import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


SCRIPT = Path(__file__).resolve().parents[2] / "tools/gp106/stress_summary.py"


class StressSummaryTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.results = Path(temporary.name)
        self.write("LAB_STRESS", "cycles=3 minutes=1 processes=2\n")

    def write(self, name, text):
        (self.results / name).write_text(text)

    def summary(self):
        return json.loads(subprocess.check_output([sys.executable, SCRIPT, self.results]))

    def test_completed_and_failed_cycles_and_ordered_errors(self):
        self.write("lab.log", "LAB step cycle-1-baseline rc=0\n"
                   "LAB step cycle-1-rmmod rc=0\n"
                   "LAB step cycle-2-baseline rc=1\n")
        self.write("cycle-1-baseline.txt", "h2d_pinned_GBps 6\nfp32_fma_GFLOPS 20\nresult ok\n")
        self.write("cycle-2-baseline.txt", "h2d_pinned_GBps 99\nCORRUPT h2d\nresult CORRUPTION\n")
        self.write("cycle-2-baseline.dmesg", "[ 12.5] NVRM: Xid (PCI:0000:01:00): 31\n")
        report = self.summary()
        self.assertEqual(report["cycles"], {"1": "pass", "2": "fail", "3": "not_run"})
        self.assertEqual(report["first_failure"], {"step": "cycle-2-baseline", "rc": 1})
        self.assertEqual(report["metrics"]["h2d_pinned_GBps"], {"min": 6, "median": 6, "max": 6})
        self.assertEqual([entry["line"] for entry in report["error_lines"]],
                         ["CORRUPT h2d", "result CORRUPTION", "[ 12.5] NVRM: Xid (PCI:0000:01:00): 31"])

    def test_parallel_and_soak_samples_are_included(self):
        self.write("lab.log", "LAB step soak-1-baseline rc=0\nLAB step parallel rc=0\nLAB done\n")
        for name, value in [("soak-1-baseline", 5), ("parallel-1-baseline", 2), ("parallel-2-baseline", 8)]:
            self.write(f"{name}.txt", f"fp32_fma_GFLOPS {value}\nresult ok\n")
        report = self.summary()
        self.assertEqual(report["metrics"]["fp32_fma_GFLOPS"], {"min": 2, "median": 5, "max": 8})
        self.assertEqual(report["single_process_minima"], {"fp32_fma_GFLOPS": 5})
        self.assertEqual(report["parallel_samples"], {
            "parallel-1-baseline.txt": {"fp32_fma_GFLOPS": 2},
            "parallel-2-baseline.txt": {"fp32_fma_GFLOPS": 8},
        })
        self.assertIsNone(report["first_failure"])

    def test_last_started_step_without_exit_is_a_failure(self):
        self.write("lab.log", "LAB begin cycle-1-insmod\nLAB step cycle-1-insmod rc=0\n"
                   "LAB begin cycle-1-bind\n")
        self.write("host.txt", "vm_exit=124\n")
        report = self.summary()
        self.assertEqual(report["cycles"]["1"], "fail")
        self.assertEqual(report["first_failure"], {"step": "cycle-1-bind", "rc": None})

    def test_guest_never_started(self):
        self.write("host.txt", "vm_exit=124\n")
        self.assertEqual(self.summary()["first_failure"], {"step": "guest", "rc": 124})


    def test_descriptive_dumps_are_not_errors(self):
        self.write("lab.log", "LAB step cycle-1-smi_q rc=0\nLAB done\n")
        self.write("lspci.txt", "\tCapabilities: [420 v2] Advanced Error Reporting\n")
        self.write("cycle-1-smi_q.txt", "    ECC Errors\n")
        self.assertEqual(self.summary()["error_lines"], [])

if __name__ == "__main__":
    unittest.main()
