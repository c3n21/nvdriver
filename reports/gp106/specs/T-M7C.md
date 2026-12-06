Task T-M7C: port the memory-clock execution framework from upstream #554 for GP106, without its trace-derived data.

> Before anything else, read reports/gp106/ROADMAP-STATUS.md (current status) and reports/gp106/upstream-reuse-matrix.md.

## Facts
- reports/gp106/upstream-reuse-matrix.md, upstream-audit/audit-power.md §2-3, m7b-mclk-builder.md, trace1-stock.md (§SEQ).
- #554 (refs/upstream-pr/554, head abae3075; novel commit c6895dec plus its review fixes) runs GP104 GDDR5 P8<->P0 through the signed PMU's SEQ unit, warm and cold boot. Its scripts and tables are hard-coded from mmiotraces of stock 580.196.07: never import them (AGENTS.md). Keep its execution model and its fail-closed review rules: no replay from an intermediate state, clean memory training required before restoring core clock/voltage, PRI-error words never count as clean training.
- GP106 differences to resolve first, by REA of the 580 SEQ sender functions: the command header stock sends (payload 01 02, +0x1c = 0x38; #554 sends 00 02 and 0) and why our pmu_fbq code would reject it; stock's display interlock (the 0x62c040/0x616340 save, 0x34/0x20 records), which #554 strips but we must keep (DP-2 can be lit).
- Script identity: capture 13 is P8->P0 and capture 14 is P0->P2 (per the GP104 comparison). The builder that produces scripts (T-M7B, rounds 1-3 merged) is separate work.

## Work
1. REA the GP106 SEQ submission path (header, envelope, completion and error handling, interlock) and write the framework: submit a script, wait for completion, validate training (the per-FBP poll results), roll back on failure. Accept scripts only from a builder interface; no embedded script bytes.
2. Preconditions and guards: GP106 board identity (VBIOS id as in gp106_boost), PMU session up, current state known (refuse from an intermediate state), display interlock kept.
3. Tests with synthetic scripts and a mock PMU transport (channel Engine mocks from channel::NoEngine). Gate behind gp106_mclk=1, default off. Do not run it on hardware.

## Deliverables
reports/gp106/m7c-mclk-framework.md, code and tests, committed. make modules + check_kernel_module.py must pass.

## Rules (all tasks)
- Orca worktree branched from gp106/dev. Commit on your branch, stage explicit paths only, never push. Do not end your turn while a command is running; wait for every command in the foreground. Finish with worker_done (commit id, results, open items).
- AGENTS.md and CLAUDE.md are binding: REA-derived only; tag claims [D]/[E]/[A]/[O]/[T]/[I]; cite 580 addresses; never present a simplification as derived. Trace data is an oracle, never bytes to hard-code into the driver.
- SAFETY: offline only. No hardware, no /dev/nvidia*, no module loading, no sudo. Do not read ~/gp106-private-fw or ~/Downloads/github/open-1060. Never commit VBIOS bytes, trace excerpts or captured scripts.
- Kernel constraints for nv_rs_core/nv_rs_kernel: stack frames ≤ 1024 B (no large by-value structs or returns), no memcpy/memset (zeroed arrays as [core::hint::black_box(0u8); N]), no floating point. Channel Engine test mocks start from channel::NoEngine. Generated *_vectors.rs carry #[rustfmt::skip] on their tables. Run `nix develop ./reports/gp106/devshell -c cargo test -p nv-rs-core <filter>`, clippy and fmt before committing; ignored board tests too when you add them (env-var paths below).
- Inputs: 580 object /home/zhifan/nvdriver-ref/stock-580.178.04/nv-kernel.o_binary (NV_KERNEL_O_BINARY / NV_RS_580_BINARY for the Unicorn tools); disassembly /tmp/claude-1000/-home-zhifan-Downloads-github-nvdriver/acc6ee33-f0ed-4976-87b2-6d33f546d416/scratchpad/nvk580.dis; board VBIOS (read only) /home/zhifan/nvdriver-ref/lab-results/20261205-130530-rust-m5-vbios-c/vbios-prom.rom; stock traces ~/nvdriver-ref/lab-results/20261206-010146-trace-stock-trace-1/ (init, power, CUDA; BAR0 0x81000000) and ~/nvdriver-ref/lab-results/20261206-010556-trace-stock-trace-2-modeset/ (display; BAR0 0x80000000). Start by reading reports/gp106/trace1-stock.md.
