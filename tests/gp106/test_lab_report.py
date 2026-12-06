import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest


SCRIPT = Path(__file__).resolve().parents[2] / "tools/gp106/lab_report.py"
HOST = """arm=rust label=synthetic vm=/vm
module_sha256=deadbeef
git=abcd
taint_before=14336
vm_exit=0
taint_after=14336
0000:01:00.0 driver=vfio-pci
0000:01:00.1 driver=vfio-pci
host_after=ok
"""
LOG = "LAB start arm=rust kernel=test\nLAB step baseline rc=0\nLAB done\n"
PERF = "fp32_fma_GFLOPS 3724.2\nkernel_copy_GBps 16.4\nh2d_pinned_GBps 3.1\nresult ok\n"


def control(cmd, payload):
    out = struct.pack("<8I", 0, 0, cmd, 0, 0, 0, 4, 0).hex()
    return json.dumps(dict(out=out, nr="2a", dev="/dev/nvidiactl", request="c020462a",
                           rc=0, pin="abcd", pout=payload)) + "\n"


class LabReportTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.run_dir = self.root / "run"
        self.stock = self.root / "stock"
        self.run_dir.mkdir()
        self.stock.mkdir()
        self.write("host.txt", HOST)
        self.write("lab.log", LOG)
        self.write("baseline.txt", PERF)
        self.baseline = self.root / "baseline.json"
        self.baseline.write_text(json.dumps({
            "known_control_differences": [{"cmd": 1, "request": "abcd"}],
            "performance_floors": {"fp32_fma_GFLOPS": 3600, "kernel_copy_GBps": 15},
        }))
        (self.stock / "cap-smi.jsonl").write_text(control(1, "00") + control(2, "00"))

    def write(self, name, content):
        (self.run_dir / name).write_text(content)

    def report(self, expected):
        out = self.root / "out.json"
        proc = subprocess.run([sys.executable, str(SCRIPT), str(self.run_dir),
                               "--stock", str(self.stock), "--baseline", str(self.baseline),
                               "--json", str(out)], cwd=self.root, capture_output=True, text=True)
        self.assertEqual(proc.returncode, expected, proc.stdout + proc.stderr)
        self.assertIn("PASS" if expected == 0 else "FAIL", proc.stdout)
        return json.loads(out.read_text())

    def test_known_difference_and_optional_artifacts(self):
        self.write("cap-smi.jsonl", control(1, "ff") + control(2, "00"))
        self.write("modparams", "gp106_boost=1\n")
        note = "[1.2] nvidia_rs: bringup note 4c470001 00000020\n"
        self.write("dmesg.txt", note)
        self.write("dmesg-after-insmod.txt", note)
        self.write("clock-load.txt", "sm_clock_mhz_min 1506\nsm_clock_mhz_median 1506\n"
                                     "sm_clock_mhz_max 1506\nprobe_ms 25\n")
        result = self.report(0)
        self.assertEqual(result["control"]["known"][0]["cmd"], 1)
        self.assertEqual(result["sequence"]["smi"]["differences"], [])
        self.assertEqual(result["metadata"]["modparams"], "gp106_boost=1")
        self.assertEqual(result["clock"]["sustained_probe"]["sm_clock_mhz_median"], 1506)
        self.assertEqual(len(result["bringup_notes"]), 1)

    def test_new_fixed_and_below_floor(self):
        self.write("cap-smi.jsonl", control(1, "00") + control(2, "ff"))
        self.write("baseline.txt", PERF.replace("3724.2", "3599"))
        result = self.report(1)
        self.assertEqual(result["control"]["new"], [{"cmd": 2, "request": "abcd"}])
        self.assertEqual(result["control"]["fixed"], [{"cmd": 1, "request": "abcd"}])
        self.assertTrue(any("below floor" in error for error in result["regressions"]))

    def test_no_capture_or_unmatched_keys_are_not_fixed(self):
        result = self.report(0)
        self.assertFalse(result["control"]["available"])
        self.assertEqual(result["control"]["fixed"], [])
        self.write("cap-smi.jsonl", control(2, "00"))
        result = self.report(0)
        self.assertEqual(result["control"]["fixed"], [])

    def test_host_anomalies_and_incomplete_steps(self):
        self.write("host.txt", HOST.replace("taint_after=14336", "taint_after=14337")
                   .replace("vm_exit=0", "vm_exit=124").replace("host_after=ok", "host_after=CHECK")
                   .replace("0000:01:00.1 driver=vfio-pci\n", ""))
        self.write("lab.log", "LAB start arm=rust kernel=test\nLAB begin insmod\n")
        result = self.report(1)
        self.assertEqual(len(result["host"]["anomalies"]), 4)
        self.assertEqual(result["guest"]["first_failure"], {"step": "insmod", "rc": None})

    def test_successful_baseline_step_cannot_hide_missing_metrics(self):
        self.write("baseline.txt", "kernel_copy_GBps 16.4\nresult ok\n")
        result = self.report(1)
        self.assertIn("baseline.txt: missing fp32_fma_GFLOPS", result["regressions"])

    def test_stock_self_comparison_does_not_claim_rust_fixes(self):
        self.write("host.txt", HOST.replace("arm=rust", "arm=stock"))
        self.write("lab.log", LOG.replace("arm=rust", "arm=stock"))
        self.write("cap-smi.jsonl", (self.stock / "cap-smi.jsonl").read_text())
        result = self.report(0)
        self.assertEqual(result["control"]["common"], 2)
        self.assertEqual(result["control"]["fixed"], [])

    def test_guest_expected_sampler_stop_and_real_failure(self):
        self.write("lab.log", LOG.replace("LAB done", "LAB step smi-under-load rc=143\nLAB done"))
        self.report(0)
        self.write("lab.log", LOG.replace("LAB done", "LAB step vbios rc=rom-enable-failed\nLAB done"))
        self.assertEqual(self.report(1)["guest"]["first_failure"],
                         {"step": "vbios", "rc": "rom-enable-failed"})

    def test_parallel_bandwidth_is_informational(self):
        self.write("host.txt", HOST.replace("arm=rust", "arm=stress"))
        self.write("LAB_STRESS", "cycles=1 minutes=1 processes=2\n")
        self.write("lab.log", "LAB start arm=stress kernel=test\nLAB step cycle-1-baseline rc=0\n"
                   "LAB step cycle-1-rmmod rc=0\nLAB step soak-1-baseline rc=0\n"
                   "LAB step parallel rc=0\nLAB done\n")
        self.write("cycle-1-baseline.txt", PERF)
        self.write("soak-1-baseline.txt", PERF.replace("16.4", "16.1"))
        self.write("parallel-1-baseline.txt", PERF.replace("16.4", "11.936"))
        self.write("parallel-2-baseline.txt", PERF.replace("16.4", "12.812"))
        result = self.report(0)
        self.assertEqual(result["performance"]["metrics"]["kernel_copy_GBps"], 16.1)
        parallel = result["stress"]["parallel_samples"]
        self.assertEqual(parallel["parallel-1-baseline.txt"]["kernel_copy_GBps"], 11.936)
        self.assertEqual(parallel["parallel-2-baseline.txt"]["kernel_copy_GBps"], 12.812)

    def test_stress_extends_floors_to_minimum(self):
        self.write("host.txt", HOST.replace("arm=rust", "arm=stress"))
        self.write("LAB_STRESS", "cycles=1 minutes=1 processes=1\n")
        self.write("lab.log", "LAB start arm=stress kernel=test\nLAB step cycle-1-baseline rc=0\n"
                   "LAB step cycle-1-rmmod rc=0\nLAB done\n")
        self.write("cycle-1-baseline.txt", PERF.replace("16.4", "14.9"))
        result = self.report(1)
        self.assertEqual(result["stress"]["cycles"], {"1": "pass"})
        self.assertEqual(result["performance"]["metrics"]["kernel_copy_GBps"], 14.9)


if __name__ == "__main__":
    unittest.main()
