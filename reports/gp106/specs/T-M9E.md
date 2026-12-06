Task T-M9E: decode stock's GP106 display bring-up (trace 2, DP-2 at 3440x1440) and fix nvdriver's GP106 DP AUX path.

## Facts (reports/gp106/trace1-stock.md, m9a/m9b/m9c reports)
- 0x610018 = 0x02080000 (EVO v02_08). DP-2 = DCB paths 3/4, I2C 8 / AUX port 2 (CCB entry 0x10000048).
- Stock's AUX block is 0xd940 + port*0x50: data +0x00..0x0f, address +0x10, control +0x14, status +0x18, plus +0x24/+0x28/+0x2c/+0x30/+0x3c. 580: _nv026138rm (reads data at port_off+0xd940..0xd94c), _nv026154rm, _nv026160rm, _nv026402rm, _nv013216rm. nvdriver's src/nvidia/src/gpu/dp_aux.rs uses 0xe400 / stride 0x80 (wrong for GP106).

## Work
1. REA the GP10x AUX functions: exact control/status bits, length encoding, reply codes, retries/timeouts, pad power-up (+0x30), the HAL split between this block and the 0xe400 block. Fix dp_aux.rs for Pascal (gated by family), with unit tests and an AUX transcript decoder (tools/gp106/) checked against trace 2.
2. Decode trace 2's AUX traffic into DPCD/EDID transactions: DPCD caps, LTTPR, the EDID, and link training (lane count, rate, voltage swing/pre-emphasis steps). Record the decoded sequence, without raw EDID bytes in the repo (they identify the monitor).
3. Decode the EVO side: SOR/head/PLL register writes (0x61xxxx), the core channel setup, and the supervisor interrupt handling sequence. Answer m9a's unknowns (SUPERVISOR VPLL/SOR order, VRAM vs sysmem scanout).
4. Plan the first live GP106 modeset slice (opt-in) from these sequences.

## Deliverables
reports/gp106/m9e-display-trace.md, the dp_aux.rs fix with tests, and the decoder, committed.

## Rules (all tasks)
- Orca worktree branched from gp106/dev. Commit on your branch, stage explicit paths only, never push. Do not end your turn while a command is running; wait for every command in the foreground. Finish with worker_done (commit id, results, open items).
- AGENTS.md and CLAUDE.md are binding: REA-derived only; tag claims [D]/[E]/[A]/[O]/[T]/[I]; cite 580 addresses; never present a simplification as derived. Trace data is an oracle, never bytes to hard-code into the driver.
- SAFETY: offline only. No hardware, no /dev/nvidia*, no module loading, no sudo. Do not read ~/gp106-private-fw or ~/Downloads/github/open-1060. Never commit VBIOS bytes, trace excerpts or captured scripts.
- Kernel constraints for nv_rs_core/nv_rs_kernel: stack frames ≤ 1024 B (no large by-value structs or returns), no memcpy/memset (zeroed arrays as [core::hint::black_box(0u8); N]), no floating point. Channel Engine test mocks start from channel::NoEngine. Generated *_vectors.rs carry #[rustfmt::skip] on their tables. Run `nix develop ./reports/gp106/devshell -c cargo test -p nv-rs-core <filter>`, clippy and fmt before committing; ignored board tests too when you add them (env-var paths below).
- Inputs: 580 object /home/zhifan/nvdriver-ref/stock-580.178.04/nv-kernel.o_binary (NV_KERNEL_O_BINARY / NV_RS_580_BINARY for the Unicorn tools); disassembly /tmp/claude-1000/-home-zhifan-Downloads-github-nvdriver/acc6ee33-f0ed-4976-87b2-6d33f546d416/scratchpad/nvk580.dis; board VBIOS (read only) /home/zhifan/nvdriver-ref/lab-results/20261205-130530-rust-m5-vbios-c/vbios-prom.rom; stock traces ~/nvdriver-ref/lab-results/20261206-010146-trace-stock-trace-1/ (init, power, CUDA; BAR0 0x81000000) and ~/nvdriver-ref/lab-results/20261206-010556-trace-stock-trace-2-modeset/ (display; BAR0 0x80000000). Start by reading reports/gp106/trace1-stock.md.
