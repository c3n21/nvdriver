Task T-M10F: finish the upstream sync candidate (T-M10E, branch gp106-upstream-sync at 0ca9b425) so it can be promoted.

> Read reports/gp106/ROADMAP-STATUS.md and reports/gp106/m10e-upstream-sync.md (in this worktree) first.

## Work (no NVIDIA-binary reverse engineering)
1. Regenerate the parity ledger with the generator and its strict check, instead of the imported snapshot:
   `tools/build_parity_ledger.py --stock-dir ~/nvdriver-ref/stock-580.178.04/extracted/kernel` plus the libcuda/libnvml paths
   from ~/nvdriver-ref/stock-580.178.04/extracted (find the exact library files) and --open-gpu-root if a local checkout of
   NVIDIA's public open-gpu-kernel-modules exists (search; do not download). If an input is missing, report exactly which.
2. Review the new shared lifecycle paths on GP106 listed in the report (#513 modeset RM-ops and runtime helper pin,
   #566/#587 retirement and lock ordering, interrupt and clock worker lifetimes, DMA-BUF with an outstanding importer,
   lost/frozen GPU, AER). For each: the code path on GP106, the lock order, whether it can deadlock or use-after-free with
   our GP10x worker/quarantine protocol, and a host test where feasible. Fix real defects with evidence; list the rest.
3. Re-merge gp106/dev into the branch (it moved since b2e1ccf6: pi notes, specs) and rerun every check in the foreground:
   fmt, clippy -D warnings, cargo test --workspace, both board tests
   (GP106_DCB_ROM / NV_RS_GP106_VBIOS = /home/zhifan/nvdriver-ref/lab-results/20261205-130530-rust-m5-vbios-c/vbios-prom.rom),
   make modules + python3 tools/check_kernel_module.py, python3 -m unittest discover -s tests/gp106.
4. Update m10e-upstream-sync.md with the results and say whether it is ready for the orchestrator's hardware regression.

## Rules
Worktree gp106-upstream-sync; explicit-path commits (and the merge commit) on this branch are approved; never push; do not
merge into gp106/dev. No hardware, VMs, /dev/nvidia*, sudo. Do not read ~/gp106-private-fw or ~/Downloads/github/open-1060.
Do not end a turn while a command is running. worker_done with the commit id and the readiness verdict.
