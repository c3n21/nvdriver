Task T-M9F: decode stock's display bring-up from trace capture 2 into an ordered, readable sequence (tooling and data analysis only).

> Read reports/gp106/ROADMAP-STATUS.md, reports/gp106/m9e-display-trace.md and reports/gp106/trace1-stock.md first.

## Input
~/nvdriver-ref/lab-results/20261206-010556-trace-stock-trace-2-modeset/mmiotrace.txt (BAR0 at 0x80000000 in that guest; the
modeset phase is between MARK modeset and MARK modeset_settled). Stock lit a DP monitor on DP-2 at 3440x1440.

## Work (no NVIDIA-binary reverse engineering: decode the recorded register traffic only)
1. tools/gp106/display_trace.py TRACE [--phase modeset]: an ordered event log of the display bring-up, grouped and labelled
   by block (PDISP 0x61xxxx: core/head/SOR/PIOR/DAC/VPLL ranges; EVO channel control and USER areas; DPU/falcon at its
   range; the AUX block 0xd940 + port*0x50 using tools/gp106/dp_aux_decode.py; interrupt status/ack registers). Use the
   register ranges and meanings already established in m9a/m9e reports and our display code (cite the source of every
   label; unknown registers stay labelled unknown). Collapse polls (value repeated N times).
2. Reconstruct the EVO channel activity visible in the trace: channel allocation/enable writes, PUT/GET pointer updates,
   and, where the push buffer lives in BAR1/BAR3-visible memory, the pushbuffer method stream (method offset, data) between
   PUT updates. Report clearly what can and cannot be recovered from MMIO alone.
3. Emit a Markdown summary: the phases of the bring-up in order (DPU boot, core channel, SUPERVISOR interrupts 1/2/3 with
   their register work, VPLL/SOR programming, DP link training, head timing, scanout surface), with timestamps and counts.
4. Unit tests on synthetic trace snippets (tests/gp106/).

## Rules
Worktree from gp106/dev; explicit-path commits on your branch approved; never push. Read-only on lab results. No hardware,
VMs, /dev/nvidia*, sudo. Do not read ~/gp106-private-fw or ~/Downloads/github/open-1060. Do not end a turn while a command
is running. worker_done with the commit id and the summary's location.
