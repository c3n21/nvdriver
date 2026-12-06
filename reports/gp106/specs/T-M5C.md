Task T-M5C: GP106 board-power telemetry, monitor-only (sensor classes + PMGR LOAD, no policy), reusing upstream #530's PMGR infrastructure.

> Before anything else, read reports/gp106/ROADMAP-STATUS.md (current status) and reports/gp106/upstream-reuse-matrix.md.

## Facts
- reports/gp106/upstream-reuse-matrix.md, upstream-audit/audit-power.md §3-4, trace1-stock.md (PMGR wire order and group diffs).
- #530 (refs/upstream-pr/530, head f4719d0b; later fixes on #554's base gp102-1080ti) has PMGR serializers, the I2C-device producers and the VBIOS sensor-table parse. Its 0x2a serializer reproduces GP106 stock's record 7/7 (INA3221 at I2C port 2, address 0x40). Board shunts per its parse: 5/5/2 mOhm.
- Our oracle (tools/gp106/pmgr_rich_status_oracle.py) matches stock bit for bit for 0x26 and 0x28. 0x27 differs in 13 bytes (two extra GP106 sensor objects in slots 5/6, among others). 0x29 policy is withheld by design: upstream got telemetry on three boards with sensor classes + LOAD only, and m5b3 says to withhold policy until the cap behaviour is REA'd.

## Work
1. Port #530's 0x2a serializer and the input producers it needs, adapted to GP106. Verify against stock's 0x2a bytes (trace 1).
2. REA the 0x27 producer differences (GP106 sensor objects 5/6 and the other differing fields) from 580 + VBIOS until the oracle matches stock's 0x27 bit for bit.
3. Implement gp106_pmu_power=1 (opt-in, after gp106_pmu): upload 0x2a, 0x26, 0x27, 0x28 in stock's order, then PMGR LOAD as stock sends it (decode op 4/2/3 from trace 1 with tools/gp106/fbq_decode.py). No 0x29 policy and no power capping. Serve 0x2080a613 (power reading) from the PMU reply.
4. Tests: host tests on the serialized bytes against the stock values (as hashes or field asserts, never raw trace bytes). Plan the hardware observable: power.draw near stock's ~11.8 W idle and plausible under load.

## Deliverables
reports/gp106/m5c-power-telemetry.md, code and tests, committed. make modules + check_kernel_module.py must pass.

## Rules (all tasks)
- Orca worktree branched from gp106/dev. Commit on your branch, stage explicit paths only, never push. Do not end your turn while a command is running; wait for every command in the foreground. Finish with worker_done (commit id, results, open items).
- AGENTS.md and CLAUDE.md are binding: REA-derived only; tag claims [D]/[E]/[A]/[O]/[T]/[I]; cite 580 addresses; never present a simplification as derived. Trace data is an oracle, never bytes to hard-code into the driver.
- SAFETY: offline only. No hardware, no /dev/nvidia*, no module loading, no sudo. Do not read ~/gp106-private-fw or ~/Downloads/github/open-1060. Never commit VBIOS bytes, trace excerpts or captured scripts.
- Kernel constraints for nv_rs_core/nv_rs_kernel: stack frames ≤ 1024 B (no large by-value structs or returns), no memcpy/memset (zeroed arrays as [core::hint::black_box(0u8); N]), no floating point. Channel Engine test mocks start from channel::NoEngine. Generated *_vectors.rs carry #[rustfmt::skip] on their tables. Run `nix develop ./reports/gp106/devshell -c cargo test -p nv-rs-core <filter>`, clippy and fmt before committing; ignored board tests too when you add them (env-var paths below).
- Inputs: 580 object /home/zhifan/nvdriver-ref/stock-580.178.04/nv-kernel.o_binary (NV_KERNEL_O_BINARY / NV_RS_580_BINARY for the Unicorn tools); disassembly /tmp/claude-1000/-home-zhifan-Downloads-github-nvdriver/acc6ee33-f0ed-4976-87b2-6d33f546d416/scratchpad/nvk580.dis; board VBIOS (read only) /home/zhifan/nvdriver-ref/lab-results/20261205-130530-rust-m5-vbios-c/vbios-prom.rom; stock traces ~/nvdriver-ref/lab-results/20261206-010146-trace-stock-trace-1/ (init, power, CUDA; BAR0 0x81000000) and ~/nvdriver-ref/lab-results/20261206-010556-trace-stock-trace-2-modeset/ (display; BAR0 0x80000000). Start by reading reports/gp106/trace1-stock.md.
