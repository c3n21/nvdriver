Task T-M2M: adapt upstream's GP102 MSI event service (gp102_events) to GP106, so CUDA stops polling 0x20801702.

> Before anything else, read reports/gp106/ROADMAP-STATUS.md (current status) and reports/gp106/upstream-reuse-matrix.md.

## Why
reports/gp106/upstream-reuse-matrix.md and upstream-audit/audit-power.md §5: upstream commit f166cc5c ("gp102: engine non-stall RM events and GR stall service on MSI vector (gp102_events)", on the gp102-1080ti base of #554; the same change as #545's 1b970cf6). It fixes the GP102 symptom we have on GP106: without an armed PCI vector, libcuda falls back to 8 x 1 s MC_SERVICE_INTERRUPTS polls (0x20801702). Upstream reports CUDA init+ctx+PTX 90 ms vs 8.3 s. reports/gp106/m2h-interrupt-latency.md has the stock 580 evidence; stock-trace capture 1 (cuda phase) shows stock's interrupt-leaf accesses.

## Work
1. Read f166cc5c and 1b970cf6 (`git show f166cc5c`; refs/upstream-pr/554 and /545 are fetched). Map every register, mask and acknowledgement to 580.178.04 for chip HAL 0x20: the GP106 engine table (PTOP), the non-stall/stall leaf routing, the CE masks, and the order of acknowledgement. Cite 580 addresses; check each against the stock trace's cuda phase (`tools/gp106/mmiotrace_analyze.py regs` on the PMC/PFIFO/CE/GR interrupt registers). Upstream's version is a GP100 contributor fix, not REA: anything not confirmed by 580 stays out.
2. Port gpu/gp102_nonstall.rs (+tests) and kernel/gp102_events.rs, gated to GP106 behind an opt-in module parameter (gp106_msi=1). Reuse our existing interrupt plumbing (kernel-open/nvidia/irq_adapter.c). Keep MSI teardown clean on rmmod and on every failure path.
3. Tests: host tests for the routing and acknowledgement logic against the REA'd tables. Note the hardware A/B to run: cuda_basic transcript 0x20801702 count (expect 8 -> 0) and CUDA start latency.

## Deliverables
reports/gp106/m2m-msi.md (REA map, port decisions), code and tests, committed. make modules + tools/check_kernel_module.py must pass (largest_stack <= 1024, no GOT): run them in the foreground and wait.
## Rules (all tasks)
- Orca worktree branched from gp106/dev. Commit on your branch, stage explicit paths only, never push. Do not end your turn while a command is running; wait for every command in the foreground. Finish with worker_done (commit id, results, open items).
- AGENTS.md and CLAUDE.md are binding: REA-derived only; tag claims [D]/[E]/[A]/[O]/[T]/[I]; cite 580 addresses; never present a simplification as derived. Trace data is an oracle, never bytes to hard-code into the driver.
- SAFETY: offline only. No hardware, no /dev/nvidia*, no module loading, no sudo. Do not read ~/gp106-private-fw or ~/Downloads/github/open-1060. Never commit VBIOS bytes, trace excerpts or captured scripts.
- Kernel constraints for nv_rs_core/nv_rs_kernel: stack frames ≤ 1024 B (no large by-value structs or returns), no memcpy/memset (zeroed arrays as [core::hint::black_box(0u8); N]), no floating point. Channel Engine test mocks start from channel::NoEngine. Generated *_vectors.rs carry #[rustfmt::skip] on their tables. Run `nix develop ./reports/gp106/devshell -c cargo test -p nv-rs-core <filter>`, clippy and fmt before committing; ignored board tests too when you add them (env-var paths below).
- Inputs: 580 object /home/zhifan/nvdriver-ref/stock-580.178.04/nv-kernel.o_binary (NV_KERNEL_O_BINARY / NV_RS_580_BINARY for the Unicorn tools); disassembly /tmp/claude-1000/-home-zhifan-Downloads-github-nvdriver/acc6ee33-f0ed-4976-87b2-6d33f546d416/scratchpad/nvk580.dis; board VBIOS (read only) /home/zhifan/nvdriver-ref/lab-results/20261205-130530-rust-m5-vbios-c/vbios-prom.rom; stock traces ~/nvdriver-ref/lab-results/20261206-010146-trace-stock-trace-1/ (init, power, CUDA; BAR0 0x81000000) and ~/nvdriver-ref/lab-results/20261206-010556-trace-stock-trace-2-modeset/ (display; BAR0 0x80000000). Start by reading reports/gp106/trace1-stock.md.
