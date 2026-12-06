Task T-M10D: a sequential lab batch runner with per-run reports (tooling only).

> Read reports/gp106/ROADMAP-STATUS.md and reports/gp106/README.md (lab sections) first.

## Why
The orchestrator runs queues of VFIO lab runs one by one (e.g. clock probe stock, clock probe rust, MSI A/B with
gp106_msi=0 and 1, each with pascal_link_train). Each needs the host pre-checks, a hw-log entry, the run, then
tools/gp106/lab_report.py. Make that one command that stops on the first failure.

## Work
1. tools/gp106/vfio-lab/batch.sh PLAN_FILE: the plan is a small text file, one run per line:
   `<arm> <label> [KEY=VALUE ...]` (KEY in LAB_MODPARAMS, LAB_STRESS, LAB_TIMEOUT). For each line, in order:
   - run tools/gp106/vfio-lab/run.sh with those variables (run.sh keeps doing the host refusal checks; do not duplicate
     or weaken them);
   - run tools/gp106/lab_report.py on the new results directory (add --stock for stock-arm runs if that is how the
     report works);
   - append a short entry to a batch log (results dir, verdict, key numbers);
   - stop the whole batch on a run failure, a host-safety anomaly or a report regression, and print why.
   It never runs two VMs at once, and never reruns a failed run automatically.
2. A dry-run mode (`--dry-run`) that validates the plan and prints the commands without starting anything.
3. Docs in reports/gp106/README.md ("Batch runs"), and an example plan for: clock probe stock; clock probe rust
   (gp106_pmu=1 gp106_vbios_prom=1 gp106_boost=1 pascal_link_train=1); MSI A/B (same plus gp106_msi=0, then =1).
   Check how pascal_link_train takes its value in kernel-open (the module parameter's type and meaning) before writing
   the example.
4. Tests for the plan parser and the stop logic with a stubbed run.sh (tests/gp106/).

## Rules
- Orca worktree branched from gp106/dev; explicit-path commits on your branch are approved for this task; never push.
- No VM runs, no hardware, no /dev/nvidia*, no sudo (dry-run and stubbed tests only). Do not end a turn while a command
  is running. Finish with worker_done (commit id, usage).
