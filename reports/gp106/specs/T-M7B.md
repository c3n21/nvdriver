Task T-M7B: GP106 GDDR5 memory-clock switch: derive and implement NVIDIA 580.178.04's PMU SEQ script builder for GP106, and verify it bit-for-bit against the scripts stock actually sent on this board. Offline; no hardware.

## Why
Memory stays at P8 under nvdriver: DRAM bandwidth is 16.4 GB/s against stock's 152.7 GB/s. It is the largest performance gap. Your T-M7A report (reports/gp106/m7a-mclk-rea.md) mapped the 580 path (_nv050280rm clock step, ClockManager MCLK phase 0x1d8524, builders _nv020145rm/_nv020830rm/_nv012781rm/_nv056272rm, submission _nv056274rm -> _nv016035rm, SEQ unit 0x02). It stopped because the board-instantiated scripts could not be established offline. They are now captured.

## New evidence [T] (reports/gp106/trace1-stock.md, merged in gp106/dev)
- Stock 580 under in-guest mmiotrace on this board (user-approved). Each init posts five unit-0x02 commands (payload `01 02 00 00 1b …`; dword +0x18 is the script length, +0x1c = 0x38). The scripts are read from the super-surface (+0x206f60) at post time.
- Scripts: /home/zhifan/nvdriver-ref/lab-results/20261206-010146-trace-stock-trace-1/seq/seq-NN-<phase>-<ts>.bin (outside the repo; never commit them). seq-14-cuda-36.272545.bin (0x31c bytes) appears only during the CUDA load: [I] the P8 -> P0 switch. It contains 0x21 register-write lists (FBPA 0x9a0xxx timing/refresh and GDDR5 MRS via 0x9a0200, REFMPLL/DRAMPLL 0x1320xx, 0x1373xx), 0x2e delays, 0x15 polls (0x900974 + 0x4000*i), and others. The other four per-init scripts (0x288/0x2d8, 0x2c4, 0x488-0x498, 0x404, 0x2c4) are worth identifying too (P-state/boot scripts?).
- Full trace (for the register context around each script, and the FBPA/PLL state RM reads first): mmiotrace.txt in the same directory. Tools: tools/gp106/fbq_decode.py, tools/gp106/seq_dump.py, tools/gp106/mmiotrace_analyze.py.

## Work
1. Opcode semantics: confirm each SEQ opcode in the captured scripts (0x0b, 0x13, 0x14, 0x15, 0x16, 0x20, 0x21, 0x22, 0x2e, 0x34, …) against the 580 builder functions that emit them. Cite addresses.
2. Builder: derive how 580 constructs the P8->P0 script from this board's VBIOS (P-state table P+0x00, memory clock table P+0x04, timing table P+0x08, M token: strap, init and training) and the register reads RM does first (visible in the trace). Reproduce the captured script bit-for-bit, under Unicorn on the original builder where practical. Also identify the reverse P0->P8 script and the four per-init scripts.
3. Implement the builder in nv_rs_core as a pure function (VBIOS tables + read register state -> script bytes). Add an #[ignore] test that rebuilds the script from the board VBIOS (env var path) plus the recorded register inputs and compares it with the captured .bin (env var path). Add committed tests on synthetic tables. Do not commit VBIOS bytes, scripts or trace excerpts.
4. Plan the opt-in M7 switch (gp106_mclk=1): submission through the existing SEQ RPC envelope and PMU session, preconditions, failure and rollback, and the hardware observables (mem clock 4004 MHz; kernel_copy near 152.7 GB/s; data integrity).

## Rules
- Orca worktree branched from gp106/dev. Commit on your branch, stage explicit paths only, never push.
- AGENTS.md and CLAUDE.md are binding: REA-derived only, tag claims [D]/[E]/[A]/[O]/[T]/[I]. The captured script is an oracle, not a source: never hard-code its bytes into the driver.
- Kernel constraints for nv_rs_core: stack frames ≤ 1024 B, no memcpy/memset (zeroed arrays as [core::hint::black_box(0u8); N]), no floating point. Generated *_vectors.rs need #[rustfmt::skip] on their tables.
- SAFETY: offline only. No hardware, no /dev/nvidia*, no module loading, no sudo. Do not read ~/gp106-private-fw or ~/Downloads/github/open-1060.
- Inputs: 580 object /home/zhifan/nvdriver-ref/stock-580.178.04/nv-kernel.o_binary (NV_KERNEL_O_BINARY for tools/rmapi_binary_emulator.py); listing /tmp/claude-1000/-home-zhifan-Downloads-github-nvdriver/acc6ee33-f0ed-4976-87b2-6d33f546d416/scratchpad/nvk580.dis; board VBIOS (read only) /home/zhifan/nvdriver-ref/lab-results/20261205-130530-rust-m5-vbios-c/vbios-prom.rom.
- Short `cargo test -p nv-rs-core <filter>` and clippy runs are fine; the orchestrator runs make modules and the gate.

## Deliverables
reports/gp106/m7b-mclk-builder.md, plus code, tests and any harness, committed. Then worker_done with the commit id, which scripts are reproduced bit-for-bit, and what is still open.

## Rules (all tasks)
- Orca worktree branched from gp106/dev. Commit on your branch, stage explicit paths only, never push. Do not end your turn while a command is running; wait for every command in the foreground. Finish with worker_done (commit id, results, open items).
- AGENTS.md and CLAUDE.md are binding: REA-derived only; tag claims [D]/[E]/[A]/[O]/[T]/[I]; cite 580 addresses; never present a simplification as derived. Trace data is an oracle, never bytes to hard-code into the driver.
- SAFETY: offline only. No hardware, no /dev/nvidia*, no module loading, no sudo. Do not read ~/gp106-private-fw or ~/Downloads/github/open-1060. Never commit VBIOS bytes, trace excerpts or captured scripts.
- Kernel constraints for nv_rs_core/nv_rs_kernel: stack frames ≤ 1024 B (no large by-value structs or returns), no memcpy/memset (zeroed arrays as [core::hint::black_box(0u8); N]), no floating point. Channel Engine test mocks start from channel::NoEngine. Generated *_vectors.rs carry #[rustfmt::skip] on their tables. Run `nix develop ./reports/gp106/devshell -c cargo test -p nv-rs-core <filter>`, clippy and fmt before committing; ignored board tests too when you add them (env-var paths below).
- Inputs: 580 object /home/zhifan/nvdriver-ref/stock-580.178.04/nv-kernel.o_binary (NV_KERNEL_O_BINARY / NV_RS_580_BINARY for the Unicorn tools); disassembly /tmp/claude-1000/-home-zhifan-Downloads-github-nvdriver/acc6ee33-f0ed-4976-87b2-6d33f546d416/scratchpad/nvk580.dis; board VBIOS (read only) /home/zhifan/nvdriver-ref/lab-results/20261205-130530-rust-m5-vbios-c/vbios-prom.rom; stock traces ~/nvdriver-ref/lab-results/20261206-010146-trace-stock-trace-1/ (init, power, CUDA; BAR0 0x81000000) and ~/nvdriver-ref/lab-results/20261206-010556-trace-stock-trace-2-modeset/ (display; BAR0 0x80000000). Start by reading reports/gp106/trace1-stock.md.
