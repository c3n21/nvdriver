Task T-M2G2: stock's GP106 heap split from real inputs (follows T-M2G, reports/gp106/m2g-heap-layout.md).

## Facts
trace1-stock.md's checklist table has stock's real register values: 0x100ce0=0x307 (6 GiB), 0x12006c=6, 0x17e3f4=0x221b000c, 0x2a78=0x1200, 0x2008=0x1000, 0x104028=0x7, 0x9a0590=0x3000204, 0x9a0204=0x266a000, and the VPR/WPR words. 0x100a0c/0x100e34/0x100e48 are not read on GP106. The m2g oracle (tools/check_gpu_memory_placement_binary.py STAGES) used synthetic values.

## Work
1. Rerun the GP106 placement stages with these inputs. Derive the remaining software inputs (GR attribute descriptor size, fault buffer budget, display ISO, PMA flags) from 580 + trace (FECS method replies are visible in trace 1). Reproduce stock's HEAP_SIZE 0x5ec740 KiB and determine the internal/reserved split.
2. Update the ownership-map plan in m2g-heap-layout.md with the real split. Implement only if the full map is established and the capacity proof from m2g holds.

## Deliverables
reports/gp106/m2g2-heap-split.md (and code and tests if implemented), committed.

## Rules (all tasks)
- Orca worktree branched from gp106/dev. Commit on your branch, stage explicit paths only, never push. Do not end your turn while a command is running; wait for every command in the foreground. Finish with worker_done (commit id, results, open items).
- AGENTS.md and CLAUDE.md are binding: REA-derived only; tag claims [D]/[E]/[A]/[O]/[T]/[I]; cite 580 addresses; never present a simplification as derived. Trace data is an oracle, never bytes to hard-code into the driver.
- SAFETY: offline only. No hardware, no /dev/nvidia*, no module loading, no sudo. Do not read ~/gp106-private-fw or ~/Downloads/github/open-1060. Never commit VBIOS bytes, trace excerpts or captured scripts.
- Kernel constraints for nv_rs_core/nv_rs_kernel: stack frames ≤ 1024 B (no large by-value structs or returns), no memcpy/memset (zeroed arrays as [core::hint::black_box(0u8); N]), no floating point. Channel Engine test mocks start from channel::NoEngine. Generated *_vectors.rs carry #[rustfmt::skip] on their tables. Run `nix develop ./reports/gp106/devshell -c cargo test -p nv-rs-core <filter>`, clippy and fmt before committing; ignored board tests too when you add them (env-var paths below).
- Inputs: 580 object /home/zhifan/nvdriver-ref/stock-580.178.04/nv-kernel.o_binary (NV_KERNEL_O_BINARY / NV_RS_580_BINARY for the Unicorn tools); disassembly /tmp/claude-1000/-home-zhifan-Downloads-github-nvdriver/acc6ee33-f0ed-4976-87b2-6d33f546d416/scratchpad/nvk580.dis; board VBIOS (read only) /home/zhifan/nvdriver-ref/lab-results/20261205-130530-rust-m5-vbios-c/vbios-prom.rom; stock traces ~/nvdriver-ref/lab-results/20261206-010146-trace-stock-trace-1/ (init, power, CUDA; BAR0 0x81000000) and ~/nvdriver-ref/lab-results/20261206-010556-trace-stock-trace-2-modeset/ (display; BAR0 0x80000000). Start by reading reports/gp106/trace1-stock.md.
