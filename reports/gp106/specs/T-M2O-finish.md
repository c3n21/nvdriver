Task T-M2O finish: narrow and complete the T-M2O control fixes (worktree gp106-m2o-controls, 12 uncommitted files).

> Read reports/gp106/ROADMAP-STATUS.md, specs/T-M2O.md, reports/gp106/m2o-controls.md (if present in this worktree), and the
> T-M2O review notes in reports/gp106/ORCHESTRATION.md (pi's Dec 6-7 notes) first.

## Work (no NVIDIA-binary reverse engineering; the derivations are already in the worktree)
1. Review the uncommitted diff. The earlier review found the patch applies the GP106 board clock scale and NVD omission to
   all non-GP100 Pascal GPUs and eagerly reads some values: restrict every GP106-specific behaviour to ChipId::Gp106 (other
   chips keep today's behaviour exactly), keep the live LNKCAP read general only where the existing derivation says 580
   does it for all Pascal.
2. git merge gp106/dev, then run in the foreground: fmt, clippy -D warnings, cargo test --workspace, the C PCI fixtures the
   change touches, make modules + python3 tools/check_kernel_module.py.
3. Commit (explicit paths) and state the hardware observables: 0x20801823 index 3 = 0x454d03 at Gen3 (pascal_link_train=3);
   nvidia-smi clocks.sm within a few MHz of the clock probe under load.

## Rules
Explicit-path commits on this branch approved; never push. No hardware, VMs, /dev/nvidia*, sudo. Do not end a turn while a
command is running. worker_done with the commit id.
