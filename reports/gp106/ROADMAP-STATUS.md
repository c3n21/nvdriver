# GP106 roadmap status (read first)

Updated 2026-12-08 by the orchestrator. Branch `gp106/dev`; full history in ORCHESTRATION.md and hw-log.md.

## Verified on the card [HW]
- CUDA verified; Boost core to the VBIOS VPState point (**programmed 1506 MHz**; 1708.5 MHz is only stock's static clock
  attribute); fp32 3724-3736 GFLOPS (78 % of stock: stock likely ~1.94 GHz under load); PCIe Gen3 (pascal_link_train);
  full VBIOS read; WPR teardown and rmmod; 17 of 162 control replies still differ from stock (hw-log regress-0806).
- #611 TLB-invalidate fix (wait for 0x100c80 bit 15 set, as 580's _nv040663rm) runs clean (hw-log tlb611).

## Offline-complete, merged
- Stock 580 traces (trace1-stock.md): PMU FBQ transport, PMGR order + group data, SEQ scripts (memory clock), DP-2 display.
- Display: DCB topology producer = 580 on the real board; NV0073 layout controls; Pascal AUX block fixed (dp_aux.rs).
- Short-name lookup (equal to stock on hardware); live-value controls; #515 DMA-BUF guard.

## Upstream reuse (upstream-reuse-matrix.md)
- Adapt: MSI events (f166cc5c / 1b970cf6) for the 8 extra 0x20801702; #530 PMGR 0x2a serializer + VBIOS input map
  (explains 8 of 30 PMGR bytes) and its governor loop (GP106 constants); #554 MCLK execution framework (no data);
  #332 lifecycle subset, #568 (after REA).
- Reject: #658, #659 (no Pascal EVO hardware), #525, #554 trace data, #524 code.

## Since 2026-12-06
- M7: the stock builder oracle reproduces capture 13 (P8 -> P0) **byte for byte** (tools/gp106/mclk_switch_oracle.py, m7b report). Next: the Rust builder + ignored board test, then capture 14 and submission via the T-M7C framework.
- MSI verified (0 polls; CUDA ioctl sequence equal to stock). Stock under load: SM ~1993 MHz, memory 3802 MHz (P2), ~78 W.
- Power telemetry (gp106_pmu_power=1): serializers byte-exact, but the PMU halts on the 0x26 SET (missing prerequisites; T-M5F report-only). Do not enable.
- Upstream sync (T-M10E/T-M10F): candidate branch gp106-upstream-sync, being finished.

## M7 plan after the 2026-12-08 audit
See upstream-reuse-matrix.md (incremental audit): no other board's data imported; 580-builder oracle extended to captures 14/15/16 next (orchestrator REA), then the Rust builder.

## Open by milestone
- M7 memory clock (largest gap: DRAM 11 % of stock): builder REA (T-M7B, round 4 pending) + framework (T-M7C).
- M5 power telemetry (T-M5C), then M6 Boost 3.0 to ~1.9 GHz (fp32 gap).
- M2: MSI (T-M2M), heap (0x800 KiB off), ctx-buffer size, LNKCAP bit.
- M9: Pascal EVO channels, dispInstMem/DPU, SUPERVISOR, DP training, scanout.
- M10: stability harness (T-M10A), lifecycle imports, long soak.
