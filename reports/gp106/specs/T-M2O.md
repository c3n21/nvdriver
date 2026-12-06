Task T-M2O: two control fixes from the 2026-12-06 hardware batch: live LNKCAP, and the current SM clock reported under load.

> Read reports/gp106/ROADMAP-STATUS.md and the batch-0806 entries in reports/gp106/hw-log.md first.

## Facts [HW]
1. 0x20801823 index 3 (GPU PCI_EXP_LNKCAP): ours 0x453d03, stock 0x454d03, even with the link trained to Gen3. Our value
   is read once in kernel-open/nvidia/rmapi_node.c nv_rs_rmapi_node_gpu_add (probe time, link still Gen1) and cached in
   GpuFacts; stock reads it when the control is called (reports/gp106/m2j-live-controls.md, m2n-lnkcap.md:
   _nv039144rm 0x122ee0). The L0s exit-latency field changes with link speed.
2. Under a CUDA load our nvidia-smi reports clocks.sm = 892 MHz while the in-kernel probe measures 1505.8 MHz on every
   SM (batch run *-rust-clock-probe, smi-under-load.csv; stock reports 1999 with the probe at 1993).

## Work
1. LNKCAP: REA exactly what and when _nv039144rm (and _nv019472rm for index 6) reads on HAL 0x20 (config space vs the
   BAR0 0x88088 mirror; cached or live). Implement the same: a live read at control time through the existing C PCI
   adapter (keep user copies and buffer ownership in C), with a host test.
2. Current SM clock: find which RM control(s) nvidia-smi uses for clocks.sm on this driver (the ioctl captures in
   ~/nvdriver-ref/lab-results have them), REA how 580 computes the current GPC/SM clock on HAL 0x20 (which counters or
   NAFLL/PLL registers, and how it converts them), and implement it. Our current value 892 likely comes from a static
   or wrong-domain source: find it. Verify against the probe value by reasoning on the register values in the trace
   (trace 1 cuda phase) where possible.
3. Tests, and the hardware observable for the orchestrator: index 3 = 0x454d03 at Gen3; clocks.sm within a few MHz of
   the probe under load.

## Deliverables
reports/gp106/m2o-controls.md, code and tests, committed. make modules + check_kernel_module.py must pass.

## Rules (all tasks)
- Orca worktree branched from gp106/dev. Commit on your branch, stage explicit paths only, never push. Do not end your turn while a command is running; wait for every command in the foreground. Finish with worker_done (commit id, results, open items).
- AGENTS.md and CLAUDE.md are binding: REA-derived only; tag claims [D]/[E]/[A]/[O]/[T]/[I]; cite 580 addresses; never present a simplification as derived. Trace data is an oracle, never bytes to hard-code into the driver.
- SAFETY: offline only. No hardware, no /dev/nvidia*, no module loading, no sudo. Do not read ~/gp106-private-fw or ~/Downloads/github/open-1060. Never commit VBIOS bytes, trace excerpts or captured scripts.
- Kernel constraints for nv_rs_core/nv_rs_kernel: stack frames ≤ 1024 B (no large by-value structs or returns), no memcpy/memset (zeroed arrays as [core::hint::black_box(0u8); N]), no floating point. Channel Engine test mocks start from channel::NoEngine. Generated *_vectors.rs carry #[rustfmt::skip] on their tables. Run `nix develop ./reports/gp106/devshell -c cargo test -p nv-rs-core <filter>`, clippy and fmt before committing; ignored board tests too when you add them (env-var paths below).
- Inputs: 580 object /home/zhifan/nvdriver-ref/stock-580.178.04/nv-kernel.o_binary (NV_KERNEL_O_BINARY / NV_RS_580_BINARY for the Unicorn tools); disassembly /tmp/claude-1000/-home-zhifan-Downloads-github-nvdriver/acc6ee33-f0ed-4976-87b2-6d33f546d416/scratchpad/nvk580.dis; board VBIOS (read only) /home/zhifan/nvdriver-ref/lab-results/20261205-130530-rust-m5-vbios-c/vbios-prom.rom; stock traces ~/nvdriver-ref/lab-results/20261206-010146-trace-stock-trace-1/ (init, power, CUDA; BAR0 0x81000000) and ~/nvdriver-ref/lab-results/20261206-010556-trace-stock-trace-2-modeset/ (display; BAR0 0x80000000). Start by reading reports/gp106/trace1-stock.md.
