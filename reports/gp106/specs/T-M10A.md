Task T-M10A: long-run stability harness for the GP106 VFIO lab (tooling only; no driver reverse engineering).

## Why
Daily-driver quality (M10) needs repeatable long-run tests of nvidia_rs.ko on the GTX 1060 in the disposable VFIO guest: repeated load/unload, long CUDA loops, multi-process use, with results the orchestrator can compare between runs.

## Work
1. Add a `stress` arm to tools/gp106/vfio-lab: flake.nix (a guest like the rust arm), guest-test.sh (a new case) and run.sh (which already handles arms generically; keep its host safety checks unchanged). Parameters come from LAB_MODPARAMS plus a new LAB_STRESS file in the results directory (cycles, minutes, processes). The guest loop, every step with its own timeout:
   - N cycles of insmod (the same parameters and node bindings as the rust arm), nvidia-smi -q, gp106_baseline, then unbind and rmmod;
   - a timed CUDA soak: gp106_baseline in a loop for M minutes, recording each result line;
   - P concurrent gp106_baseline processes.
   After each step: save dmesg deltas and the bring-up notes; stop at the first failure and record it.
2. Write tools/gp106/stress_summary.py to turn a results directory into a JSON summary: per-cycle pass/fail, bandwidth/GFLOPS min/median/max, error lines, and the first failure. Add unit tests on synthetic result directories (tests/gp106/).
3. Document usage in reports/gp106/README.md ("Stability runs").

## Rules
- Orca worktree branched from gp106/dev. Commit on your branch, stage explicit paths only, never push. Do not end a turn while a command is running.
- Do not run the VM, touch hardware, use /dev/nvidia* or sudo; the orchestrator runs the harness. You may build the VM closure only with: `nix build .#stress-vm --no-link -j0 --builders 'ssh-ng://kenjy.home.arpa x86_64-linux,aarch64-linux,i686-linux - 3 8 nixos-test,big-parallel,kvm - -'` (from tools/gp106/vfio-lab).
- Keep run.sh's refusal checks (vfio-pci binding, no QEMU running, no D-state tasks) exactly as they are.
- Finish with worker_done (commit id, how to run it).
