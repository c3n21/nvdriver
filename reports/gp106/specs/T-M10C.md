Task T-M10C: one-command lab report with regression detection (tooling only).

> Read reports/gp106/ROADMAP-STATUS.md first.

## Why
After every VFIO lab run the orchestrator hand-runs several tools: tools/ioctl_capture/payload_diff.py (control replies vs
stock), tools/ioctl_capture/replay_diff.py (step sequence), tools/gp106/stress_summary.py, tools/gp106/clock_summary.py, and
reads lab.log, host.txt, baseline.txt and the bring-up notes in dmesg. Make that one command with a pass/fail verdict.

## Work
1. tools/gp106/lab_report.py RESULTS_DIR [--stock STOCK_CAPTURE_DIR] [--baseline FILE] [--json OUT]:
   - host safety: taint before/after equal, vm_exit, host_after=ok, both functions back on vfio-pci (host.txt);
   - guest steps and first failure (lab.log); arm, modparams, module sha, git rev;
   - performance (baseline.txt: fp32, bandwidths) and, if present, the stress and clock summaries (import the existing
     modules, do not duplicate them);
   - control replies vs stock (default stock capture: ~/nvdriver-ref/lab-results/20261204-221741-stock-capture), reusing
     payload_diff's logic as a function: a list of (cmd, request) differences;
   - bring-up notes (0x4c47xxxx) found in dmesg files.
2. A regression baseline file (JSON, committed under reports/gp106/lab-baselines/) listing the accepted state: known
   control differences, performance floors. The report marks NEW control differences, newly fixed ones, performance
   below floor, and any host-safety anomaly; exit status non-zero on regression. Seed the baseline from the run
   ~/nvdriver-ref/lab-results/*-rust-tlb611 (17 known differences; fp32 >= 3600, kernel_copy >= 15 GB/s).
3. Markdown output suitable to paste into reports/gp106/hw-log.md (short), plus --json.
4. Unit tests on synthetic result directories (tests/gp106/). Run it on the existing results directories as a check
   (read-only), including the m10-smoke stress run and a stock run.

## Rules
- Orca worktree branched from gp106/dev. Commit on your branch, explicit paths, never push. Do not end a turn while a
  command is running.
- Read-only on ~/nvdriver-ref/lab-results. No VM runs, no hardware, no /dev/nvidia*, no sudo.
- Finish with worker_done (commit id, how to run it, what the seeded baseline contains).
