Task T-M5G: instrument the GP106 power-telemetry failure path for the next hardware run (our code only, no NVIDIA-binary RE).

> Read reports/gp106/m5e-pmgr-upload.md (your analysis) first.

## Work
Add bring-up notes (reserve unused 0x4c47_02xx IDs; list them in the report) that pin down, for a failed PMGR post:
the IRQ/MSGQ sub-step that fails (PMU IRQSTAT and IRQMASK at each wait iteration's exit, falcon halt/exit status registers
read through the existing safe register path, MSGQ head/tail, whether any reply header was seen and its unit/seq/size),
and, in cleanup, every reset/mask step with its readback (before and after). Notes only: no behaviour change, no relaxed
gates. Host tests for the new note encoding if non-trivial. Checks in the foreground: fmt, clippy -D warnings, cargo test,
make modules + check_kernel_module.py. Output: the list of notes and how to read them, appended to m5e-pmgr-upload.md.

## Rules
Worktree from gp106/dev; explicit-path commits on your branch approved; never push. No hardware, VMs, /dev/nvidia*, sudo.
Do not end a turn while a command is running. worker_done with the commit id and the note list.
