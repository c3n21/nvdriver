# Upstream reuse matrix for the GP106 fork (2026-12-06)

Audit of nvdriver/nvdriver PRs against `gp106/dev` (at `597e0e16`; the fork lags upstream `master` `5875efd7` by
107 commits). Heads are pinned as local refs `refs/upstream-pr/<N>`. Novelty excludes commits already in the fork by
patch-equivalence and commits in upstream master. The detailed audits, with file:line evidence, are in
`upstream-audit/audit-power.md`, `audit-display.md` and `audit-runtime.md`; this page is the decision summary.
Evidence tags: [D] read in code or git, [I] inference, [HW] hardware-verified on our card.

Principle (AGENTS.md): upstream code is imported only where it is REA-derived or pure infrastructure. Trace-replay
logic (scripts or tables copied from mmiotraces) is reference material, never a logic source. Firmware
authentication, hardware protections and the board's own limits (VBIOS 80/180/200 W, 83/92 °C) are kept.

## Matrix

| PR | Head | State / review | Novel vs fork | Key commits | Decision | Why |
|---|---|---|---|---|---|---|
| #554 GP104 MCLK, Boost 3.0, MSI | `abae3075` | open, CHANGES_REQUESTED, head not reviewed | 10 on `f9591725` (#332/#545 base) | `c6895dec` MCLK + Boost; `bd0f5924` MSI gate; review fixes; `95be503e` FLL data; `161cb870` GR FIFO | **template for M7 execution only; no data import** | [D] its GDDR5 scripts and tables are hard-coded from mmiotraces of stock 580.196.07 (a different build), with no VBIOS builder, and it strips stock's display interlock. GP104 vs GP106 scripts are about 90 % identical (our capture 12 = its retrain, capture 14 = its P0->P2), so its framework structure fits. Import its fail-closed review rules. Reject `161cb870` (our REA GR FIFO path is more faithful) and its GP104 boost opt-in (its GPC count helper returns 6 for GP106) |
| (#554 base) MSI events | `f166cc5c` | on `gp102-1080ti` | — | `gp102: engine non-stall RM events and GR stall service on MSI vector` | **adapt (first integration)** | [D] explains our 8 extra `0x20801702` polls (8 x 1 s CUDA setup stall without an armed vector; 8.3 s -> 90 ms reported on GP102); its acknowledgements match m2h's stock evidence. Same change as #545 `1b970cf6`. Needs GP106 engine-table / CE-mask REA before gating GP106 |
| #530 GP102 Boost 3.0, PMGR, telemetry | `f4719d0b` | open, contains #483 | 32 | PMGR serializers, I2C-device producers, governor, recovery | **adapt** (M5 serializer for 0x2a and its VBIOS input map; M6 governor loop) | [D] its 0x2a serializer reproduces GP106 stock's record 7/7 bytes (INA3221 at I2C port 2, addr 0x40); explains 1/13 of 0x27, 0/10 of 0x29; its 0x28 does not match GP106 (our oracle already does). Governor: keep the loop, VF ladder and fail-closed step-down; replace every constant (its 125/90 W floors reject our 80/180/200 W). Later fixes live on `gp102-1080ti`, take them from there |
| #483 GP102 fan curve, mclk thermal net | `fb3870c7` | open, under #530 | 30 | fan curve, thermal safety | **reference** | [D] GP106 stock reads the same fan registers/surface; blocked by its 1080 Ti allowlist and trace-derived payload meaning; needs REA of the fan payload builders on GP106 |
| #525 InfoROM/VBIOS power-policy validation | `9208166f` | open, CHANGES_REQUESTED, 1 open finding | 1 | byte-pattern power-table search | **reject** | [D] our REA parser already yields the same values; the pattern search is not REA |
| #658 emulated NVC67D display model | `f5027b1a` | open, CHANGES_REQUESTED | 3 | NvDisplay 0xc67d software model | **reject** (keep EVO notifier constants as reference) | [D] a Volta+ software model that advances GET to PUT with no hardware; not Pascal EVO. It moves Pascal `0x9571` SF_USER to 0x690000 where our M9A REA derived 0x640000: settle in REA before mapping |
| #659 full open DRM/NVKMS | `9421edbc` | open, CHANGES_REQUESTED | 3 | DRM/NVKMS rewrite, 620.85.02, O(1) index | **reject** | [D] rewrites our DRM/NVKMS from old stubs; mode-set/flip are bookkeeping only; review found a load-time oops; its O(1) index is already ours (`HandleIndex`) |
| #513 modeset lifecycle (merged as `6435d651`) | `9c735642` | merged, 1 open CodeRabbit finding | 8 | modeset RM ops, kthread module pin, put_task_struct | **adapt a subset** | [D] take the modeset RM-ops handshake and the kthread no-module-pin change; reject `put_task_struct` (rejected with reasons in m2e-rea.md; our rmmod issue was WPR, fixed `d98e5db2`) |
| #515 DMA-BUF guards (merged as `72543d1e`) | `2c5c5a47` | merged | 1 | contiguity check before cached-kms_mem scanout | **import** | [D] fixes a real gap at our `nvidia_rs_drm.c:2276`; applies cleanly |
| #545 GP102 CUDA runtime on #332 | `9217ed4c` | open draft, never reviewed | 59 (42 after patch-equiv) | `1b970cf6` gp102_events | **adapt `1b970cf6` (= `f166cc5c`)**; rest already in fork or GP102-only | see MSI row |
| #549 Pascal WPR teardown | `93ca52fc` | open, on #545 | 33 (1 after patch-equiv) | — | **skip** | [HW] our m2f fix covers it and is verified on our card |
| #568 GPU-cacheable sysmem + L2 evict | `d7af127d` | open, CHANGES_REQUESTED, 2 open findings | 17 | cacheability + eviction | **import as one unit, after REA** | [D] taking cacheability without eviction risks host memory; known free-while-mapped hole open. Launch-latency only, no fp32 effect |
| #611 Maxwell/Pascal MMU invalidate | `3137d719` | open, CHANGES_REQUESTED, 2 open findings | 4 | `16c5d59b`, `de4822a7`, `3ddf1795`, `3137d719` | **import `16c5d59b`, `de4822a7`, `3ddf1795`** | [D] our `legacy_hal.rs:729` and `:1226` poll `NV_PFB_PRI_MMU_CTRL` bit 15 for **clear**; the fix waits for PRI_FIFO_EMPTY **set** — every TLB flush on our path currently spins out or returns early (verified by the orchestrator) |
| #674 Pascal geometry/RAM type (closed) | `9b010477` | closed, no successor | 410 | `ed038cc3` root-object pin checker | **take `ed038cc3` only** | [I] its GP106 fallback row (10 LTC / 20 LTS) looks wrong; monolith closed upstream |
| #332 shared Pascal runtime/lifecycle | `e5b1af7c` | open, CHANGES_REQUESTED, 25 open findings | 125 (111 after patch-equiv; 103 lifecycle) | lifecycle hardening by file group | **cherry-pick by file group (M10)** | [D] applies to GP106 (the "GP107" flag covers 0x1c03); our earlier picks have different patch-ids, so rebasing does not work; still changing |
| #524 pre-GSP XP link retrain (newer) | `ec70dc85` | open, 11 findings, conflicts | — | — | **reference only** | nouveau-derived; our `xp_link.rs` is REA + oracle. Borrow the ideas: restore link speed at teardown, roll back on failure |

## Milestones after selective integration

- **fp32 gap (78 % of stock):** [D] compute-bound kernel; our core is **programmed to 1506 MHz** (VBIOS VPState boost
  point, hw-log.md:118), 1708.5 MHz is only the reported value; per-clock efficiency is 96.9 % of peak, as at boot
  clocks. [I] Stock under load runs near 1.94 GHz (VBIOS max 1999 MHz), which matches 77.8 % exactly. None of the PRs
  changes fp32: it needs Boost 3.0 (M6, with M5 power). The reported 1708.5 MHz is not a bug: it is the static clock
  attribute stock 580 also reports (M2D matched it to stock), so it must not be changed to the programmed value; it simply
  is not a measurement of the running clock. Discriminating measurement: `clock64()` vs `%globaltimer` inside the kernel on
  both arms, and `nvidia-smi -lms 50` during a 10 s FMA loop on stock.
- **DRAM gap (11 %):** exactly the 405 vs 4004 MHz memory clock: M7.
- **M7:** port #554's execution framework (3-4 days) + REA builder bit-exact against our captures (1.5-3 weeks)
  + 2-4 hardware rounds. Before reuse: REA the GP106 SEQ command header (stock `01 02`, +0x1c = 0x38 vs #554's `00 02`,
  0) and keep stock's display interlock (DP-2 is lit by M9). A trace-replay shortcut (~1 week) would need the user's
  explicit acceptance of trace-derived logic.
- **M5:** monitor-only telemetry (sensor classes + LOAD, policy withheld): 4-6 days + 1 hardware round, using #530's
  0x2a serializer and VBIOS input map (8/30 bytes explained); 0x27 sensors 5/6 and the 0x29 policy remain REA.
- **M6:** #530 governor adapted with GP106 constants: 5-8 days after M5 + 2-3 hardware rounds (interim host policy);
  stock-parity boost loop REA: separate 1-2 weeks.
- **M9:** no reduction. #515 import + #513 subset: ~1 day. The Pascal EVO work (channels, dispInstMem/DPU, SUPERVISOR
  1/2/3 with VPLL/SOR, DP training, BAR1 scanout, a client) is ~5 REA+implementation tasks + 1 lab task.
- **M2:** upstream can close at most 8 of the 17 diffs, all via the adapted MSI events; nothing upstream touches
  0x20801218, the heap, LNKCAP or the power controls. Realistic end state 3-4 diffs, ~6-8 worker rounds.
- **M10:** import order #611 (+ master's #575) -> #568 -> MSI events -> #332 subset -> rebase onto master (brings
  #513/#516/#590); ~8-11 rounds + the long-run soak (T-M10A harness).

## Integration order (value / cost)

1. **#611 TLB invalidate fix** — real bug on every flush, 3 small commits. (in progress)
2. **MSI events** (`f166cc5c`/`1b970cf6`) for GP106 — removes the 8 one-second polls; REA the GP106 engine table first.
3. **#515** DMA-BUF guard.
4. ~~Clock reporting~~: withdrawn — 1708.5 MHz is stock's own static clock attribute (M2D parity), not the running clock.
5. M5 sensor-only telemetry with #530's 0x2a serializer; then M6; M7 framework port in parallel with the builder REA.


## Incremental audit, 2026-12-08

Upstream master `fe8b8325` (fork behind by 235). Details: `upstream-audit/audit-1208.md` (PRs) and
`upstream-audit/m7-fourway.md` (M7). Preserved: #554 (source repository deleted) as `refs/preserved/pr-554` and
`~/nvdriver-ref/upstream-preserved/pr-554-abae3075.bundle`; volh GP107 commit as `refs/preserved/volh-365376dd`; nvgpu
`mclk_gp106.c/.h` (OE4T linux-tegra-4.9 @30a11c940a50, MIT, sha256 `dc010e74…`) in `~/nvdriver-ref/upstream-preserved/`.

| Candidate | Head / state | Decision | Why |
|---|---|---|---|
| volh `365376dd` (GP107 bidirectional GDDR5, d2d 4.8 -> 49.4 GB/s) | commit, MIT via repo | **reference (infrastructure template)** | [D] mmiotrace replay of 580.196.07 on another board, not a builder; drops display steps. Confirms the SEQ path works bidirectionally on Pascal GDDR5 |
| nvgpu `mclk_gp106.c` (NVIDIA, MIT) | public source | **reference + semantic oracle; no data import** | [D] hard-coded SEQ scripts for boards pg418/pg419/pg419_8606580012 (LOW/MID/HIGH) in the same record format as ours; names `0x9a065c` as the FBIO shadow-bank selector; training-pattern upload is host-side once at init. Its scripts, pattern table and coefficients belong to other boards |
| #554 GP104 (closed, repo deleted) | `abae3075` preserved | as before: framework template only | already ported in T-M7C; GP104 finding: switching after a cold boot needs one-time FB init and pattern programming first (applies: nvidia_rs always starts cold) |
| #786 Pascal VBIOS clock reporting | `509ef85c` open, conflicting | **reject (reference)** | only static clock ratings; does not explain our 139 MHz clocks.sm |
| #727 Pascal TLB ack | `93b74f93` open | **reject (duplicate)** | same wait as our #611 import (verified on hardware), without our error handling |
| #612 RM worker lock contention | `8fba22be` open, CHANGES_REQUESTED | **import into the sync branch** | the gpu-nice worker runs on GP106; try-lock + own workqueue |
| #568 cacheable sysmem + L2 | real head `1f412f30` | **hold** | 7 new Major review findings (2 apply single-GPU); not 580-derived |
| #857 Blackwell display | `ee0ae4d5` | **reject** | Hopper/Blackwell-gated; Pascal EVO untouched |
| #787 (merged `7c5777b4`) / #836 EDID modes | | **#787 with the next master sync; defer #836** | generic EDID parser; check the 3440x1440 mode is in a base-block timing |
| #777 suspend-aware PCI/DMA (merged `2f380a06`) | | **only through a full master merge** | shared code reaching GP106; conflicts with our GP10x retirement/WPR unload in ~20 files |
| #841 Semaphore Surface | `0b3b2c0f` | **reject for now** | stock CUDA on GP106 never uses class 0x00da |
| #758 GP104 WPR composition | `aab894d7` | **defer** | refactors wpr_blob::compose_into used by our GP106 composer; require GP106 WPR byte-equality first |

### M7 verdict (m7-fourway.md)
The references do **not** replace the 580 builder: every board's scripts differ in PLL coefficients, timings, MRS values and
per-FBP addressing. They do shrink the remaining work: script format, polls and timeouts are byte-identical; capture 13 = low->high
(with first-switch training), 14 = P0 -> P2 (PLL-only; stock's CUDA 3802 MHz point), 15 = high->low, 16/11/12 = low-side retunes;
host pre/post register steps match GP104/GP107/nvgpu. Two framework differences from stock to fix: queue (stock: HPQ 0x10a4a0;
ours LPQ, gp106_mclk.rs:370) and request flag byte (stock 0x01 async; ours 0x00 sync, gp106_mclk.rs:193). Shortest path:
(1) oracle completion step (stub transport with the captured reply, run stock _nv016027rm) so captures 14/15/16 run byte-exact;
(2) log host pre/post register steps vs the trace; (3) oracle through the one-time init steps (shadow scripts, pattern RAM,
initial training); (4) Rust port of this board's builder branch with byte tests; (5) queue/flag fix; (6) VFIO up/down run.
