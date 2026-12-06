Task T-M5F: REA the two protocol questions behind the GP106 power-telemetry failure (gp106_pmu_power=1).

> Read reports/gp106/ROADMAP-STATUS.md, m5c-power-telemetry.md, m5d-power-failsafe.md and m5e-pmgr-upload.md first.

## Facts [HW]/[T]
- **New [HW] (hw-log m5g-power-only):** after the class 0x26 post the PMU falcon CPUCTL (0x10a100) reads 0x11 then 0x50 (bit 4 HALTED), while it read 0x40 during the healthy 0x2a exchange: the firmware most likely HALTS on the 0x26 SET. Raw notes: ~/nvdriver-ref/lab-results/*-rust-m5g-power-only/m5g-notes.txt (decoder in m5e-pmgr-upload.md). Read the falcon exception/mailbox state 580 reads after a halt, if any, to confirm.
- On hardware our first PMGR upload (class 0x2a) succeeds; the class 0x26 head write succeeds, then wait/IRQ processing
  fails before reply retirement (-5). Cleanup fails independently: the PMU IRQMASK stays 0x3871 after reset/mask although
  idle reads zero, so no plain-PMU retry is allowed and the runtime stays down (m5e).
- Our power-only path uploads PMGR without the VOLT/CLK/VFE tables that the boost path uploads. In stock trace 1 the unit
  0x13 and others (0x0c, 0x0d, 0x0e, 0x11, 0x12, 0x14) are posted around the PMGR commands (trace1-stock.md, fbq_decode).

## Questions (answer from 580.178.04 with addresses; check against trace 1)
1. Prerequisites: what must be loaded in the PMU before PMGR SET on HAL 0x20 (which units/tables, in which order, and
   what the firmware does with a PMGR SET that arrives without them — halt, error reply, or no reply)? Identify stock's
   full order of unit posts up to PMGR LOAD from trace 1 and map each unit id to its RM producer.
2. Quiescence: how does 580 recover or tear down the PMU transport after a failed/unanswered command (IRQMASK/IRQ
   handling, falcon reset/halt sequence, what makes IRQMASK read back cleared), so that a plain session can be retried?

## Work
Answer both in reports/gp106/m5f-pmgr-protocol.md. If (1) shows our power-only order is invalid, implement stock's
prerequisite order for gp106_pmu_power=1 (reusing the boost path's table uploads, keeping it opt-in). If (2) gives a
safe quiescence sequence, implement it in the cleanup path, keeping cleanup failure fatal when it cannot be verified.

## Rules (all tasks)
- Orca worktree branched from gp106/dev. Commit on your branch, stage explicit paths only, never push. Do not end your turn while a command is running; wait for every command in the foreground. Finish with worker_done (commit id, results, open items).
- AGENTS.md and CLAUDE.md are binding: REA-derived only; tag claims [D]/[E]/[A]/[O]/[T]/[I]; cite 580 addresses; never present a simplification as derived. Trace data is an oracle, never bytes to hard-code into the driver.
- SAFETY: offline only. No hardware, no /dev/nvidia*, no module loading, no sudo. Do not read ~/gp106-private-fw or ~/Downloads/github/open-1060. Never commit VBIOS bytes, trace excerpts or captured scripts.
- Kernel constraints for nv_rs_core/nv_rs_kernel: stack frames ≤ 1024 B (no large by-value structs or returns), no memcpy/memset (zeroed arrays as [core::hint::black_box(0u8); N]), no floating point. Channel Engine test mocks start from channel::NoEngine. Generated *_vectors.rs carry #[rustfmt::skip] on their tables. Run `nix develop ./reports/gp106/devshell -c cargo test -p nv-rs-core <filter>`, clippy and fmt before committing; ignored board tests too when you add them (env-var paths below).
- Inputs: 580 object /home/zhifan/nvdriver-ref/stock-580.178.04/nv-kernel.o_binary (NV_KERNEL_O_BINARY / NV_RS_580_BINARY for the Unicorn tools); disassembly /tmp/claude-1000/-home-zhifan-Downloads-github-nvdriver/acc6ee33-f0ed-4976-87b2-6d33f546d416/scratchpad/nvk580.dis; board VBIOS (read only) /home/zhifan/nvdriver-ref/lab-results/20261205-130530-rust-m5-vbios-c/vbios-prom.rom; stock traces ~/nvdriver-ref/lab-results/20261206-010146-trace-stock-trace-1/ (init, power, CUDA; BAR0 0x81000000) and ~/nvdriver-ref/lab-results/20261206-010556-trace-stock-trace-2-modeset/ (display; BAR0 0x80000000). Start by reading reports/gp106/trace1-stock.md.
