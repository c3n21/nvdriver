# GP106 upstream audit, 2026-12-08 (10 PRs)

Scope: nvdriver/nvdriver PRs #786, #727, #612, #568, #857, #836, #787, #777, #841 and #758, checked against our fork
`gp106/dev` (`e3a19d30`, forked from upstream `5879d3b3`) and the sync worktree `gp106-upstream-sync`
(`7ffdb939`; merge `0ca9b425` brought in upstream master **`8f8bb184` (#695)**, 99 commits behind
`refs/upstream-pr/master` `fe8b8325`). This was analysis only: no repo files changed, no hardware touched.

Tags: **[D]** read in git, code, PR metadata or disassembly. **[I]** inference. **[O]** observed in our recorded
stock transcript. "Applies" below means a `git merge-tree` trial of the PR's own commits (base = the PR's
merge-base) onto the named tree. The sync result uses the committed `HEAD` only, without the worktree's uncommitted
#566 lock fix.

## Summary table

| PR | Head (gh) | State | In fork / sync? | Applies to dev / sync | Decision |
|---|---|---|---|---|---|
| #786 Pascal VBIOS clock rating | `509ef85c` | open, CONFLICTING with master, no human review (CodeRabbit: 0 actionable) | no / no (parser itself only in sync) | conflict / clean | **reject for GP106 now; reference** |
| #727 Pascal TLB ack | `93b74f93` | open, 1 CodeRabbit actionable, author offers to close for #332 `3253bfbe` | duplicate of our #611 import | conflict / conflict (`legacy_hal.rs`) | **reject (duplicate); REA one detail** |
| #612 gpu-nice worker | `8fba22be` | open, CHANGES_REQUESTED (ehartford @`04240364`, not re-reviewed); 0 unresolved threads | no / no | conflict / **clean** | **import into sync branch** |
| #568 cacheable sysmem + L2 evict | `1f412f30` (local ref `d7af127d` is stale) | open, CHANGES_REQUESTED, **7 unresolved current + 3 outdated** threads | no / no | 9 conflicts / 1 (`gpu.rs`) | **hold; adapt after REA** |
| #857 Blackwell C9+/CA7D core | `ee0ae4d5` | open, 1 unresolved Major | no / no | conflict / clean | **reject (Blackwell-only); reference the trace param** |
| #836 EDID established timings | `74f49cd1` | open, 1 unresolved Minor | no / no (`modes.rs` not in fork) | conflict / conflict (needs #787) | **defer; take with a later master sync** |
| #787 NVKMS mode enumeration (merged `7c5777b4`) | `de1f8ae3` | merged 2026-12-07 | no / no (after `8f8bb184`) | conflict / clean | **take via the next master sync** |
| #777 suspend-aware PCI/DMA (merged `2f380a06`) | `5c66d384` | merged 2026-12-08, 36/36 threads resolved | no / no | 21 / 18 conflicted files | **take via master sync, not cherry-pick; review lifecycle interplay** |
| #841 Semaphore Surface 0x00da | `0b3b2c0f` | open, 0 unresolved threads, no approval | no / no | 6 / 6 conflicts | **reject for now (not on GP106's CUDA path)** |
| #758 GP104 WPR composition | `aab894d7` | open, CONFLICTING, 0 unresolved | no / no | 2 / 1 conflicts | **defer; requires a GP106 WPR byte-equality gate** |

License: none of the PRs adds a new file with its own licence header. The new files are #568 `src/nvidia/src/mmu/l2_flush.rs`,
#857 `tests/modeset/test_c9_core_defaults.py`, #787 `tools/bench_nvkms_mode_select.py` and its test, and #841
`src/nvidia/src/rmapi/semsurf_tests.rs`. They fall under the repository's MIT LICENSE [D]. #857 and #568 also draw on
open-gpu-kernel-modules (MIT) headers and nvkms. #727 and #568 draw on nouveau (MIT). No GPL text was found [D].

---

## #786: rmapi: fix Pascal VBIOS clock reporting

| Field | Value |
|---|---|
| Head / base | `509ef85ccf` (1 commit) on master `900e2cf1` [D] |
| Files | `src/nvidia/src/rmapi/nvml_ctrl.rs` only: `read_prom_vbios_p0_clocks` and its test (+103/-38) [D] |
| Review | no human review; CodeRabbit "no actionable comments"; gh `mergeable=CONFLICTING` [D] |
| Provenance | PR body cites `_nv013055rm` (VPstate 2.0 parser: byte 3 = entry count, byte 5 = stride), `_nv058431rm` and `_nv051077rm` (request `0x400` maps to semantic `0x12` TURBO_BOOST) [D]. Partly REA, plus [O] a Tesla P40 capture |
| Hardware results (others) | P40: `CLOCK_RATE` and `MEMORY_CLOCK_RATE` equal stock. 1080 Ti: 1582000 vs stock **1607000**, so it is still not stock there [D, PR comments] |

Findings:
- **It does not explain or fix the 139 MHz `clocks.sm`.** [D] #786 changes only the static P0 and boost *ratings*
  (`VbiosP0Clocks`, which `perf_get_virtual_pstate_info_body` consumes, and the CUDA `CLOCK_RATE`). nvidia-smi
  `clocks.sm` comes from `0x20809004` CLK_GET_INFO_V2, which reads `live_gpc_khz` (`gpu.rs:8506/8512` in the fork).
  #786 does not touch that.
- **Likely cause of the 139 MHz [I, from code; verify with one raw `0x132a58` sample under load]:**
  `apply_vbios_clocks` seeds `live_gpc_khz = boot_gpc_khz`, the boot P-state minimum, which is 139 MHz
  (`gpu.rs:3029`). `update_live_telemetry` overwrites it only when `nafll_coeff_to_1x_khz` returns `Some`
  (`rmapi_node.rs:1987`). The T-M2O GP106 branch returns `None` whenever `pldiv = (raw>>2)&3 != 0`
  (`gp107_clock_fll.rs:57`). Before T-M2O the same raw word was accepted (`119*7500` gave 892 MHz). So under load
  the word most likely has a nonzero pldiv field, the new branch rejects it, and the boot value stays. The fit
  `ndiv*405/32 = 1506` suggests that "pldiv=1" encodes the 2x-to-1x halving that the formula already applies. That
  still has to be settled by REA of `_nv020636rm` and PMU `0x23811`, not guessed.
- **1708.5 MHz:** our value comes from the fork-only `parse_gp106_vbios_clocks` (max VP nominal: VP[2] = 3417/2).
  It is not produced by `read_prom_vbios_p0_clocks`. That function does not exist in `gp106/dev` at all. It
  exists in the sync branch (from #636) [D].
- **Conflict with T-M2O:** none in code. T-M2O touches `gp107_clock_fll.rs`, `rmapi_node.rs` and the LNKCAP path.
  #786 touches `nvml_ctrl.rs`. In the sync branch, `perf_get_virtual_pstate_info_body` prefers `gpu.vbios_clocks`
  (the GP106 PROM path) over `vbios_p0_clocks` (`gpu.rs:3766-3776` of sync) [D]. With `gp106_vbios_prom=1` #786 is
  therefore inert on GP106. **Risk:** with `gp106_vbios_prom=0`, GP106 (clocksHAL 0/1, so `gpc_div2`, and VP v0x20)
  falls into `pascal_vpstate` and switches from the BOOST row to the TURBO_BOOST row. That could move a value that
  M2D matched to stock [I].
- **Decision: reject for GP106 now; keep as reference.** It is GP102/P40 data. The 1080 Ti result shows TURBO_BOOST is
  not the whole stock rule. If taken with a sync, add a GP106 test that pins our values with `gp106_vbios_prom=0`.

## #727: Pascal TLB invalidate waits for PRI_FIFO_EMPTY set (`pascal_tlb_ack`)

| Field | Value |
|---|---|
| Head / base | `93b74f93b5` (1 commit) on `d52a8d19` [D] |
| Files | `gpu_owner.c/.h` (new modparam `pascal_tlb_ack`, default 1), `rmapi_engine.rs` (`LiveEngine::flush_tlb` Pascal arm, `poll_mmu_ctrl`), `legacy_hal.rs` (`invalidate_space`, `invalidate_done`, masks) [D] |
| Review | CodeRabbit, 1 actionable: on the new path the unchecked `flush_bus()` result is dropped and the function returns true. dcr000 offers to close it in favour of #332 `3253bfbe` [D] |
| Provenance | nouveau `gf100_vmm_invalidate` plus P100 register snapshots. **No 580 address cited** [D] |

Comparison with our #611 import (`16c5d59b`/`de4822a7`/`3ddf1795`, as `eb79682c`/`e88a4a46`/`6f6c726d` in the fork):
- **Same register semantics for completion:** both wait for `0x100c80` bit 15 (PRI_FIFO_EMPTY) **set** after the
  `0x100cbc` trigger. 580 `_nv040663rm` (`0x5afe90`) [D, objdump]: it writes `0x100cbc` (`_nv053912rm`), then
  loops `_nv053907rm(0x100c80)` until `test $0x80,%ah` (bit 15 set). Timeout comes from `_nv059505rm(…, 0xdd)`,
  and it returns `0x0f` or `0x10` on its lost or in-reset state checks.
- **What #727 adds:** a **pre-trigger wait for PRI_FIFO_SPACE** (`0x100c80[23:16] != 0`, as nouveau does). 580's
  trigger does not poll space inline. It makes an indirect HAL call `[rsi+0x170]` before the write, unless flag bit
  1 of `[rdx+0x10]` is set. Whether that call is the space wait is **not determined** [D/I]. One REA question
  remains open: what `[rsi+0x170]` resolves to on GP106.
- **What #727 lacks compared with ours:** it changes only the Pascal arm. Our import also fixes the Maxwell
  `mmu_v1` encoder. Ours rejects PRI error readbacks and checks the bus flush and PCI access status (`de4822a7`,
  `3ddf1795`), which is exactly #727's open CodeRabbit finding. #727 also keeps a `pascal_tlb_ack=0` mode that
  restores the known-broken poll.
- **Decision: reject as a duplicate.** It conflicts in `legacy_hal.rs` on both trees. Our version is
  hardware-verified (hw-log `tlb611`). Only the space pre-wait is worth an REA check. If `[rsi+0x170]` is the space
  wait, add it to our encoder as an `MmioOp::Poll32`, not through a modparam.

## #612: stop the 250 ms gpu-nice worker spinning on `nv_rs_rmapi_lock`

| Field | Value |
|---|---|
| Head / base | `8fba22be` (2 commits: `0cedfc94`, `8fba22be`) on **`8f8bb184`**, the sync branch's upstream base [D] |
| Files | `kernel-open/nvidia/rmapi_node.c` (`nv_rs_gpu_nice_work_fn`: `mutex_trylock`, 50 ms contention retry, 20 ms continuation, budget 8; new unbound workqueue `nv_rs_gpu_nice`, created and destroyed in node init/exit); `src/nvidia/kernel/rmapi_node.rs` (`nv_rs_gpu_nice_drain(node, tick_backoff, max_actions) -> bool`); `src/nvidia/src/gpu_nice.rs` (bounded scan continuation and timeout rotation) [D] |
| Review | ehartford CHANGES_REQUESTED @`04240364` (2 findings, both fixed in `8fba22be`, threads resolved; the review was not dismissed). CodeRabbit @`8fba22be`: 1 non-blocking architecture note (a trylock worker can starve under sustained contention). gh `MERGEABLE` [D] |

- **The GP106 path uses the worker [D/I]:** `gpu_nice_auto=1` by default, and the worker is armed whenever TSGs are
  tracked (any CUDA process), independent of chip. It takes `nv_rs_rmapi_lock`, which the Pascal native paths hold
  across long MMIO or busy waits. Those include PRAMIN context copy and teardown, and the pre-#611 10,000-read TLB
  polls. The "hogged CPU" notices on GP102 runs were attributed to it (#568 thread).
- **Locking safety [D]:** it changes only the worker's `mutex_lock` to `mutex_trylock` and reschedules under the
  existing `nv_rs_gpu_nice_sched_lock` spinlock. It adds no lock and no new ordering. The disjoint
  `nv_rs_rmapi_alloc_lock` is untouched, so it is independent of the sync worktree's uncommitted #566 self-deadlock
  fix (`nv_rs_rmapi_dma_map_destroy_locked`). Exit order is `cancel_delayed_work_sync` then `destroy_workqueue`, and
  the `stopping` flag blocks requeue. `gpu_nice.rs` is byte-identical in the fork, the sync branch and the PR's base.
- **Behaviour change:** `/proc` `gpu_prio` writes still take the lock blocking and drain without limit (`max_actions=0`).
- **Applies cleanly to the sync HEAD**; it conflicts on `gp106/dev` (`rmapi_node.c`).
- **Decision: import into the sync branch** (pure infrastructure, not driver logic). Risks: an upstream merge may
  still change it because the review is formally open, and starvation under contention means delayed nice
  application, not a correctness issue. Validate with a CUDA multi-process run plus `dmesg` checks for
  "hogged CPU" and workqueue lockups.

## #568: honor GPU_CACHEABLE sysmem and evict L2 (pre-GSP launch stall)

| Field | Value |
|---|---|
| Head | **`1f412f30`** (gh). Our `refs/upstream-pr/568` = `d7af127d` is the pre-rebase head; refetch it. 17 commits rebased onto `8f8bb184` [D] |
| Files | 25 files, +1541/-96: new `mmu/l2_flush.rs` (`flush_regs`, `NV_UFLUSH_*` `0x70000/0x70010/0x70004`, FB_FLUSH_GPU_CACHE `0x2080130e` decode); `uvm_node.rs`, `uvm_interface_ffi.rs`, `uvm/va_space.rs`, `uvm/mmu_v2.rs`, `uvm/interface_dispatch.rs`; `rmapi_node.c` (eviction before page release, ledger); `rmapi/memory.rs`; `pci_driver.c`, `platform_driver.c` [D] |
| Provenance | "Verified by MMIO trace on GP102 … stock 580.178.04 and open-gpu-kernel-modules `dev_flush.h`, `kern_mem_sys_gm107.c`". **No 580 function addresses** [D]. Under our rule, trace and open-RM derived logic needs REA before it becomes logic |

Since the previous audit (`d7af127d`, "2 open findings"):
- **The two findings then open are resolved** per the author at `1f412f30` [D]. They were the 580 flag-layout decode
  (`efa695ac`) and the PROM bounds commit (dropped as already in master). Two threads are still marked unresolved
  but outdated (`l2_flush.rs` flag decode and `uvm_node.rs` discarded eviction results); their code changed.
- **New: CodeRabbit's re-review of `1f412f30` opened 7 current Major findings** [D]:
  1. `uvm_interface_ffi.rs:1634`: cached external mappings on a peer GPU are not evicted at exit
     (`bNeedL2InvalidateAtUnmap=0`).
  2. `uvm_interface_ffi.rs:1183`: `FreeDupedHandle` drops failed eviction targets, so a retry is impossible.
  3. `uvm_node.rs:1184`: a failed flush in the `map_external` rollback loses the peer eviction obligation.
  4. `uvm_node.rs:1217`: a failed eviction leaves the VA resolvable through `external_object`, so a retry reports
     false success.
  5. `memory.rs:4041`: the release evicts only the owning GPU.
  6. **`rmapi_node.c:2325`: pages leaked after a failed eviction drop out of the admission budget (`total_pages`).**
  7. **`va_space.rs:2577`: the first eviction error aborts `remove_gpu_va_space` teardown for that GPU.**

  The author asks to defer the multi-GPU family. ehartford's CHANGES_REQUESTED stands.
- **GP106 relevance:** items 1-5 are multi-GPU (we have one GP106). **Items 6 and 7 apply to a single GPU** whenever
  an eviction fails (timeout or lost GPU). Item 6 touches the same charge ledger that the sync worktree's
  uncommitted #566 fix reorganises, so a text and semantic conflict is likely there.
- It applies to the sync HEAD with a single conflict (`gpu.rs`); onto `gp106/dev` it gives 9 conflicts, including a
  modify/delete of `platform_driver.c`.
- **Decision: hold, then adapt as one unit after REA.** First REA 580's FB_FLUSH_GPU_CACHE handler and the
  map/unmap/free L2 sequence. Import only on the sync branch after #612, with fixes for items 6 and 7. The gain is
  launch latency only (no fp32 effect). Taking cacheability without eviction risks host-memory corruption.

## #857: Blackwell C9+/CA7D core-channel state and VRAM-0 scanout

| Field | Value |
|---|---|
| Head | `ee0ae4d5` (1 commit); `kernel-open/nvidia-modeset/nvidia_rs_modeset.c` plus a new test [D] |
| Review | 1 unresolved CodeRabbit Major (`nvidia_rs_modeset.c:3105`): allowing VRAM offset 0 lets an unresolved UserPages import with `is_vidmem` set scan out from VRAM 0 [D] |
| Provenance | `clca7d.h`, nvkms-evo3/evo4.c (MIT, 620.85.02) plus GB203 GSP Xid 56 logs [D] |

- Everything that changes method values is gated by `core_channel_class >= 0xc97d` (`nvdisp_core_is_c9plus`) on the
  NvDisplay (C37D+) push path. Pascal EVO (`0x9470`/`0x9570` classes on v02_08) never reaches it [D].
- Generic parts: the `trace` modparam with `KMS_TRACE` lines around alloc, SOR assignment, OR_GET_INFO and head
  commits. It is useful as a diagnostic idea for M9, but our Pascal EVO path is separate. The VRAM-0 scanout change is
  generic, but it carries the open Major finding.
- **Decision: reject (Blackwell-only). Reference** the trace-logging pattern only.

## #836 / #787: EDID and mode enumeration (`src/nvidia/src/nvkms/modes.rs`)

| Field | #836 | #787 |
|---|---|---|
| Head | `74f49cd1` (1 commit, +196/-10) | `de1f8ae3`, merged as `7c5777b4` 2026-12-07 [D] |
| Change | enumerates the EDID base-block established-timings bitmap (DMT 1.0 r13 rasters); accepts zero vfront for interlaced DMT 0Fh | stops enumeration at the selected index; rejects impossible indices early; bench tool [D] |
| Review | 1 unresolved Minor: `parse_dtd` truncates the interlaced pixel clock (87.064 vs 86.957 Hz) [D] | 1 thread, resolved [D] |

- `modes.rs` is a clean-room EDID 1.4 / CTA-861 parser for `NVKMS_IOCTL_VALIDATE_MODE_INDEX`/`VALIDATE_MODE`.
  It arrived with #608 (`c777e5cc`). It is **absent from `gp106/dev`** and **present in the sync branch** [D]. It is
  chip-agnostic, so it is usable on GP106 once NVKMS runs on our display path (M9).
- For the DP-2 3440x1440 monitor: the parser handles base DTDs, CTA extension DTDs and VICs, and standard timings.
  It has **no DisplayID (ext tag 0x70) support** [D]. Ultrawide monitors often carry their high-refresh modes only
  there [I]. Check our monitor's EDID: if 3440x1440 is a base DTD, it is enumerated today. Established timings
  (#836) only add legacy modes ≤1280x1024, which is irrelevant to the native mode.
- #787 applies cleanly to the sync HEAD. #836 conflicts there until #787 is present.
- **Decision:** #787: take via the next master sync. #836: defer until it is merged upstream (the open Minor is a
  wrong refresh report, harmless for us). Neither is on the critical path until M9 has scanout.

## #777 (merged): suspend-aware DMA revocation, checked MMIO/SHM writes, Bus Master resume gating, gpu_owner locks

| Field | Value |
|---|---|
| Head / merge | `5c66d384` (14 commits), squash `2f380a06` on master 2026-12-08 [D] |
| Files | 34 files, +3610/-561: `pci_driver.c` (+693: PM prepare/suspend/resume/runtime PM/AER `slot_reset`), `pci_adapter.c` (+487: `nv_rs_pci_write32_unless_suspend_revoked`, Bus Master control), `gpu_owner.c` (+255: owner locks, stop/retire), `irq_adapter.c`, `dma_adapter.c`, `kernel/gpu.rs` (+514: PM flags, `begin_/finish_runtime_resume`, `fail_resume`; cites 580 `rm_transition_dynamic_power` `0x6ee4ee0`), `gsp_bringup.rs`, `ga10x*.rs`, `adapter_start.rs`, `bar1_bringup.rs`, mocks and fixtures [D] |
| Review | 36 threads, all resolved. GrowDev1 left 5 non-blocking questions; notably **`open_gpu` now returns `-EBUSY` when the diagnostic trylock fails** (previously it waited) [D] |
| Pre-GSP check (others) | GP102 1080 Ti bind/attach/unbind clean; suspend/resume and lost-device paths **not** exercised on pre-GSP [D] |

- **M10 relevance:** the PM state machine, Bus Master gating and revoke-checked writes sit in the shared PCI and
  `gpu_owner` layer, so they reach GP106. The `NV_RS_PM_QUARANTINE_*` states (NONE, PERMANENT, BOOT_IN_PROGRESS)
  are GSP and GA10x session states. Pascal native workers have no producer for them [D/I].
- **Conflict with our GP10x retirement/quarantine protocol:** the fork carries GP107-style worker retirement
  (`667811ec` retire without BAR after PCI loss, `a08d9597` lost suspend after DMA fenced, `1b91cf94` retire frozen
  workers before recovery). It also carries m2f WPR unload, the sync branch's remove-time DMA quiesce/quarantine, and
  `7ffdb939` (unpinned worker retirement). #777 rewrites the same functions (`gpu_owner.c` stop path, `pci_driver.c`
  suspend/remove/AER). As a cherry-pick it conflicts in **21 files on dev and 18 on sync** [D]. The semantic risks
  [I]:
  1. Two retirement models could race on suspend: our retire-then-fence path and #777's Bus Master revoke.
  2. A WPR teardown that writes after a suspend revoke would now be refused by the revoke-checked writes. That is
     m2f's sequence.
  3. The `-EBUSY` on contended diagnostic open changes lab-tool behaviour.
- **Decision: take via the next full master merge (T-M10 follow-up), not by cherry-pick.** Reconcile it with the fork
  retirement protocol in one reviewed change. Gate it with a GP106 run: rmmod with WPR teardown, unload/reload,
  forced lost device in VFIO, and S3 only if the user approves a suspend experiment.

## #841: Semaphore Surface (0x00da) core

| Field | Value |
|---|---|
| Head / base | `0b3b2c0f` (9 commits incl. merge `ae73a461`) on `76ebb249`; part 3/4 of closed #729, after merged #775 [D] |
| Files | +14857/-581: `rmapi/gpu.rs` (+3940), new `semsurf_tests.rs` (10,334 lines), `rmapi/node.rs`, `channel.rs`, `memory.rs`, `kernel/ga10x.rs`, `ga10x_events.rs`, `gsp_route.rs`, `rmapi_memory.rs` [D] |
| Review | 18 threads, all resolved; no approval yet [D] |
| Provenance | the body cites stock 580.178.04 bind-handler behaviour; only 9 REA/580 mentions in the `gpu.rs` diff [D] |

- **Not on our CUDA path:** in our stock golden transcript (`m2-transcript/golden-stock580-gp106.json`),
  `cuda_basic`, `smi` and `smi_L` contain **no alloc of class 0xda (218) and no `0x00da_xxxx` or `0x2080_1352`
  control** [O]. The fork already handles 0x00da (`sync_timeline.rs`, `ctrl_ext10.rs` 0x00da0001..6) for
  explicit-sync and dma-fence users.
- Kernel-side delivery is GA10x/GSP IRQ routing (`ga10x_events.rs`, `gsp_route.rs`). Pascal would need its own
  non-stall routing, which is our MSI event path [I].
- **Decision: reject for now.** Very high churn in `gpu.rs` (6 conflicting files on both trees) for no GP106 CUDA
  benefit. Revisit if a workload (Vulkan timeline semaphores, CUDA external semaphores) shows 0x00da in a stock trace.

## #758: compose the five-client GP104 WPR image

| Field | Value |
|---|---|
| Head / base | `aab894d7` (7 commits incl. merge `a6f7a098`) on `900e2cf1`; gh `CONFLICTING` [D] |
| Files | `src/nvidia/src/gpu/wpr_blob.rs` (+400), `wpr_blob_tests.rs`, `tools/extract_gv100_firmware.py`, offline test [D] |
| Review | CodeRabbit, 1 thread, resolved [D] |
| Provenance | REA: `_nv043236rm`/`_nv043182rm` (OBJLSFM init), `_nv043215rm` (WPR writer), `_nv028571rm` (image copy); SHA-256 comparison against the original writer [D] |

- **Shared code that GP106 uses:** `gp106_wpr.rs` calls `wpr_blob::compose_into` and `dmem_bytes` (`gp106_wpr.rs:13,
  128, 158`). #758 refactors `compose_into` into a wrapper over a new `compose_with_region` [D]:
  - The region base is now computed by a closure after sizing.
  - Output goes through an `ImageBuffer` trait (`storage(bytes)`).
  - `Gv100Inputs` becomes `Inputs`, a `Firmware` enum is added, and the NVDEC alternate records are no longer
    rejected.

  For `compose_into` the closure returns the fixed `region_base`, so the GP106 bytes *should* be unchanged [I].
  No GP106 authentication input (signatures, LSB headers, BL descriptors, the region address) is changed by design.
- `wpr_blob.rs` is unmodified in the fork since `5879d3b3` [D]. The fork's +210-line `extract_gv100_firmware.py`
  (GP106 extraction) conflicts with #758's extractor change on both trees.
- **Decision: defer (GP104-only feature).** If it arrives through a master sync, gate it on our GP106 WPR image
  equality checks (`gp106_wpr` tests and `tools/check_gpu_wpr_blob_binary.py` or the equivalent oracle) before any
  hardware run. Do not accept any change to GP106 records or ACR inputs.

---

## Integration order (sync branch `gp106-upstream-sync`)

1. Finish the worktree's uncommitted #566 alloc-lock fix, then **#612** (cherry-pick `0cedfc94`, `8fba22be`; clean).
2. Next master merge (`8f8bb184` → current master): brings in #787 and #777, plus #758 and #786 if they merge
   upstream. Reconcile #777 with the GP10x retirement protocol and WPR unload in one change; re-run the GP106 WPR
   byte checks and pin the GP106 clock-rating values.
3. #568 only after REA of 580's L2 flush/evict and fixes for its single-GPU findings 6 and 7.
4. Not imported: #727 (duplicate), #857 (Blackwell), #841 (not on our path), #836 (wait for upstream).

## Follow-up REA / lab items

- `clocks.sm` 139 MHz: log the raw `0x132a58` word under load, then REA the pldiv encoding (`_nv020636rm`, PMU
  `0x23811`). Expected: pldiv is nonzero under load and is rejected by `nafll_coeff_to_1x_khz` [I].
- `_nv040663rm` `[rsi+0x170]`: determine whether 580 waits for PRI_FIFO_SPACE before the TLB trigger (the extra in
  #727).
- Refetch `refs/upstream-pr/568` (head `1f412f30`).
