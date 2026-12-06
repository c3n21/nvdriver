Task T-M10B: measure the real GPU clocks under load in the VFIO lab, on both the stock and rust arms (tooling only).

> Read reports/gp106/ROADMAP-STATUS.md first.

## Why
upstream-reuse-matrix.md: our fp32 is 78 % of stock. Our core is programmed to 1506 MHz; 1708.5 MHz is only the static
CUDA clock attribute. [I] Stock is assumed to run near 1.94 GHz under load, but no under-load clock sample exists (both
recorded stock nvidia-smi reads are idle). This measurement decides how much M6 Boost 3.0 must deliver.

## Work
1. Extend tools/gp106/vfio-lab/gp106_baseline.cu with a clock probe: a kernel that measures elapsed SM cycles
   (clock64()) against elapsed nanoseconds (%globaltimer, read with inline PTX) across a long, purely compute-bound FMA
   loop (several hundred ms), on every SM. Print `sm_clock_mhz_min/median/max` and `probe_ms`. Keep the existing output
   lines and their order unchanged; add new lines after them.
2. In guest-test.sh's stock arm (and the trace arm's CUDA phase if it is trivial), sample `nvidia-smi --query-gpu=
   clocks.sm,clocks.mem,power.draw,temperature.gpu,clocks_throttle_reasons.active --format=csv -lms 50` in the background
   during a 10 s FMA run (a new `gp106_baseline` mode or argument), save it as smi-under-load.csv, and stop the sampler
   cleanly. In the rust arm, run the same probe (nvidia-smi may not report everything there; save what it gives).
3. Extend tools/gp106/stress_summary.py or add tools/gp106/clock_summary.py to summarise the probe lines and the csv;
   unit tests on synthetic inputs (tests/gp106/).
4. Document usage in reports/gp106/README.md.

## Rules
- Orca worktree branched from gp106/dev. Commit on your branch, explicit paths, never push. Do not end a turn while a
  command is running.
- No VM runs, no hardware, no /dev/nvidia*, no sudo; the orchestrator runs it. You may build the closures only with:
  `nix build .#stock-vm .#rust-vm --no-link -j0 --builders 'ssh-ng://kenjy.home.arpa x86_64-linux,aarch64-linux,i686-linux - 3 8 nixos-test,big-parallel,kvm - -'`
  (from tools/gp106/vfio-lab) to check that the CUDA code compiles (nvcc runs in the baseline derivation).
- Keep run.sh's host refusal checks unchanged.
- Finish with worker_done (commit id, how to run it).
