Task T-M2N: explain the 0x20801823 (BUS_GET_INFO_V2) index-3 difference: ours 0x453d03, stock 0x454d03 (analysis only).

> Read reports/gp106/ROADMAP-STATUS.md first.

## Facts
- reports/gp106/m2j-live-controls.md: index 3 is the GPU's own PCI_EXP_LNKCAP, read live and returned unmodified (as 580 does).
  Ours (lab run *-rust-tlb611) reports 0x00453d03; stock (capture ~/nvdriver-ref/lab-results/20261204-221741-stock-capture)
  0x00454d03. The difference is bits 14:12 (L0s exit latency field): 3 vs 4.
- Both runs are in the VFIO guest; each results directory has lspci.txt (and the rust runs lspci_after.txt).

## Work (no reverse engineering of the NVIDIA binary; config-space and data analysis only)
1. Decode both LnkCap words field by field and compare them with each run's lspci.txt / lspci_after.txt (before and after
   the driver loads). Establish when the field changes, and whether it differs between the guest's view at boot and
   after load in each arm.
2. Check our code path (kernel-open/nvidia/rmapi_node.c nv_rs_rmapi_node_gpu_add, src/nvidia/src/gpu/xp_link.rs): when is
   LNKCAP read relative to link training (pascal_link_train) and any XP programming that could change the advertised
   L0s exit latency? Compare with when stock's reply was captured.
3. Conclude: hardware/firmware state difference (e.g. link state or XP programming at the time of reading), a timing
   difference in when we read it, or a capture/environment difference. Propose the smallest fix if it is ours, with
   the evidence. If it needs 580 behaviour knowledge, say exactly what question remains for an REA worker.

## Rules
- Read-only on ~/nvdriver-ref/lab-results; no VM runs, no hardware, no /dev/nvidia*, no sudo. Do not read
  ~/gp106-private-fw or ~/Downloads/github/open-1060.
- Deliverable: reports/gp106/m2n-lnkcap.md, committed (explicit paths, never push). Do not end a turn while a command is
  running. Finish with worker_done.
