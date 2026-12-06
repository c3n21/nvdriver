Task T-M10E: bring upstream master into the GP106 fork on a separate integration branch (code integration; no NVIDIA-binary RE).

> Read reports/gp106/ROADMAP-STATUS.md and reports/gp106/upstream-reuse-matrix.md first.

## Why
gp106/dev lags upstream nvdriver/nvdriver master (local ref refs/upstream-pr/master; fetched) by ~100+ commits, including
#513 (modeset lifecycle), #516, #590 and #575 (MMU, pairs with our #611 import). Later imports (#332 subset, #568) and any
upstreaming need this sync. Our fork already contains some upstream commits by cherry-pick (#611's 16c5d59b, de4822a7,
3ddf1795; #515's 72543d1e), so expect duplicates.

## Work
1. Create branch gp106-upstream-sync from gp106/dev and merge refs/upstream-pr/master into it (a merge, not a rebase).
2. Resolve conflicts preserving every verified GP106 behaviour (hw-log.md lists what is verified on hardware): GP106 paths,
   module parameters (gp106_pmu, gp106_vbios_prom, gp106_boost, gp106_msi, gp106_pmu_power, gp106_mclk,
   pascal_link_train), the WPR teardown fix (m2f), the #611 TLB fix, MSI events, the display topology, PMGR serializers,
   generated files (regenerate with their generators, never hand-edit). Where upstream changed the same logic differently,
   keep ours if it is hardware-verified and record the conflict and decision.
3. Run in the foreground: cargo fmt --check, clippy -D warnings, cargo test --workspace, the board tests
   (GP106_DCB_ROM / NV_RS_GP106_VBIOS = /home/zhifan/nvdriver-ref/lab-results/20261205-130530-rust-m5-vbios-c/vbios-prom.rom:
   gp106_board_topology_matches_oracle --ignored, gp106_pmgr_vbios_serializers_match_stock_hashes),
   make modules + python3 tools/check_kernel_module.py, python3 -m unittest discover -s tests/gp106.
4. Write reports/gp106/m10e-upstream-sync.md: every conflict (file, upstream commit, decision, reason), behaviour changes
   upstream brings to GP106 paths, and anything that needs an REA check or a hardware run before it can go into gp106/dev.

## Rules
- Do NOT merge into gp106/dev; the orchestrator reviews and merges. Commit on gp106-upstream-sync (explicit paths; the merge
  commit itself is approved); never push. No hardware, VMs, /dev/nvidia*, sudo. Do not read ~/gp106-private-fw or
  ~/Downloads/github/open-1060. Do not end a turn while a command is running.
- Finish with worker_done: commit id, conflict count, check results, and the items needing REA or hardware.
