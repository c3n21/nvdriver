Task T-M5B4: GP106 board power: make the m5b3 PMGR oracle reproduce stock's group data exactly, then plan the gp106_pmu_power slice.

## Facts (reports/gp106/trace1-stock.md, m5b3-power-rea.md)
- Stock's PMGR (unit 0x18) post-boot order: op 0 classes 0x2a, 0x26, 0x27, 0x28, 0x29; op 4; op 2; op 0 0x28 (word 0x128); op 3. Super-surface offsets match the REA.
- The oracle tools/gp106/pmgr_rich_status_oracle.py (--policy-fixture) is bit-exact with stock for 0x26 and 0x28. It differs for 0x2a (7 bytes), 0x27 (13) and 0x29 (10); the exact offsets and values are in the report. Those fields are fed by dry fixtures: GPIO (gpu+0x20D8 empty), I2C bus registration (_nv051531rm returns 0x56), route args to _nv060134rm (0, 1), policy fixture. [I] 0x2a's stock record looks like a populated I2C power-sensor device (type 0x4e, address byte 0x80).
- Stock's bytes: rebuild them from trace 1 (tools/gp106/pmgr_regions.py and fbq_decode.py; group region = super-surface base BAR3 0x701000a000 + offset, at the post time).

## Work
1. Derive each differing input from 580 + VBIOS (GPIO table, I2C/CCB, ext-device table at DCB+0x20 = 0x557d, policy table): the device registration path, the route selection, and the policy fields. Extend the oracle with these real inputs (no synthetic fixture where 580 has a real source) until all five classes match stock bit for bit.
2. Decode op 4, op 2, op 3 payloads (trace) against the REA (PMGR_LOAD, power-monitor start, 0x2080a613).
3. Write the implementation plan for gp106_pmu_power (opt-in, after gp106_pmu): command order, data producers, failure handling, observables (power.draw ≈ stock's ~11.8 W idle, 0x2080a613 reply). Implement only if the oracle matches for all classes.

## Deliverables
reports/gp106/m5b4-pmgr-parity.md, the oracle changes, and any code and tests, committed.

## Rules (all tasks)
- Orca worktree branched from gp106/dev. Commit on your branch, stage explicit paths only, never push. Do not end your turn while a command is running; wait for every command in the foreground. Finish with worker_done (commit id, results, open items).
- AGENTS.md and CLAUDE.md are binding: REA-derived only; tag claims [D]/[E]/[A]/[O]/[T]/[I]; cite 580 addresses; never present a simplification as derived. Trace data is an oracle, never bytes to hard-code into the driver.
- SAFETY: offline only. No hardware, no /dev/nvidia*, no module loading, no sudo. Do not read ~/gp106-private-fw or ~/Downloads/github/open-1060. Never commit VBIOS bytes, trace excerpts or captured scripts.
- Kernel constraints for nv_rs_core/nv_rs_kernel: stack frames ≤ 1024 B (no large by-value structs or returns), no memcpy/memset (zeroed arrays as [core::hint::black_box(0u8); N]), no floating point. Channel Engine test mocks start from channel::NoEngine. Generated *_vectors.rs carry #[rustfmt::skip] on their tables. Run `nix develop ./reports/gp106/devshell -c cargo test -p nv-rs-core <filter>`, clippy and fmt before committing; ignored board tests too when you add them (env-var paths below).
- Inputs: 580 object /home/zhifan/nvdriver-ref/stock-580.178.04/nv-kernel.o_binary (NV_KERNEL_O_BINARY / NV_RS_580_BINARY for the Unicorn tools); disassembly /tmp/claude-1000/-home-zhifan-Downloads-github-nvdriver/acc6ee33-f0ed-4976-87b2-6d33f546d416/scratchpad/nvk580.dis; board VBIOS (read only) /home/zhifan/nvdriver-ref/lab-results/20261205-130530-rust-m5-vbios-c/vbios-prom.rom; stock traces ~/nvdriver-ref/lab-results/20261206-010146-trace-stock-trace-1/ (init, power, CUDA; BAR0 0x81000000) and ~/nvdriver-ref/lab-results/20261206-010556-trace-stock-trace-2-modeset/ (display; BAR0 0x80000000). Start by reading reports/gp106/trace1-stock.md.
