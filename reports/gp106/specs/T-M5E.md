Task T-M5E: why the PMGR class 0x26 upload fails on hardware (-5), and why the cleanup after it reports INVALID_STATE.

> Read reports/gp106/ROADMAP-STATUS.md, reports/gp106/m5d-power-failsafe.md and the batch-m5d entry in hw-log.md first.

## Facts [HW] (run ~/nvdriver-ref/lab-results/batch-20261206-143434-nn8dw454/run-0001/*m5d-power-only; dmesg files there)
Notes: 0268=1, 0270=0 (first upload, class 0x2a, ok), 0278=0, 0279=0x610 (0x26 size, correct), 027a=4fdf6fb3, 027b=0x40,
027d=0, 027e=1, 027f=-5; 00d3=0x40 (cleanup INVALID_STATE), 00d4=0x3871, 00d5=0, 0035=0. The serialized 0x26 bytes match
stock's offline (hash test). Stock's trace 1 shows 0x26 posted right after 0x2a on the 0x10a4a4 queue (seq 6, total 0x58,
payload `00 18 00 00 1b … 26`), with the group data written to super-surface +0x1b0d0 first.

## Work (analysis of our code, our notes and the stock trace; no NVIDIA-binary reverse engineering)
1. Map each note to the exact code path in your T-M5D/T-M5C code. Say precisely which call returned -5 and which
   condition produced 027b=0x40 and 00d3=0x40 (INVALID_STATE where: our transport state machine? a sequence/queue state
   left by the failed post?).
2. Compare our 0x26 post with stock's, field by field (tools/gp106/fbq_decode.py on trace 1: element header, total size,
   ctrl, seq, request offset, payload; the super-surface write before it), and our queue/head/tail handling between the
   0x2a reply and the 0x26 post (message retirement, sequence numbers, the element index used).
3. Fix what is ours with evidence (wrong size/offset, a state not reset after the 0x2a reply, element reuse before
   retirement, …). Make the cleanup after a failed post bring the transport back to a state from which the plain
   PMU session can be retried, if that is possible by our own code; keep cleanup failure fatal otherwise.
4. If the answer needs 580's PMU/PMGR protocol knowledge, stop and write the exact question (function or behaviour) for
   an REA worker.
5. Checks in the foreground: fmt, clippy -D warnings, cargo test --workspace, the VBIOS hash test, make modules +
   check_kernel_module.py. Tell the orchestrator what to run on hardware.

## Rules
- Worktree from gp106/dev; explicit-path commits on your branch approved; never push. No hardware, VMs, /dev/nvidia*, sudo.
  Do not read ~/gp106-private-fw or ~/Downloads/github/open-1060. Do not end a turn while a command is running.
  worker_done with the commit id, the cause, and the hardware check.
