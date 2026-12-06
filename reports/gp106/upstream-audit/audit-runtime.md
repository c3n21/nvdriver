# Upstream runtime PR audit for the GP106 fork, plus the fp32 gap

Date 2026-12-06. Fork `gp106/dev` = `be8e0adc` (merge base with upstream master `5879d3b3`; master is now `5875efd7`, 107 commits ahead).
Analysis only: no file changes in the repository, no hardware, no REA calls. **None of the derivation claims below were checked against the 580 binary in this task.** AGENTS.md §1 still requires that check before anything is imported.

Tags: **[D]** read directly from git objects, PR text and review threads, lab result files or our reports. **[I]** my inference.

## 0. Method and a caveat on "novel"

- [D] Novel commits: `git log --cherry-pick --right-only gp106/dev...refs/upstream-pr/N ^refs/upstream-pr/master`. Counts: #332 111, #545 42, #568 17, #611 4, #549 1, #674 307. #524 has no local ref, so its 7 commits come from `gh api` (head `ec70dc85`).
- [D] The fork took an **older** #332/#545 stack, which upstream has since rebased. Patch-ids therefore differ, so some "novel" commits are rewrites of commits we already carry. Matching on subject finds 8 of the #332 list and 14 of the #545 list in the fork (marked F in §1.6). Everything else really is new upstream work from 2026-12-03 to 12-06.
- [D] `owner->gp107` is set for PMC impl `0x132/0x134/0x136/0x137` (`kernel-open/nvidia/gpu_owner.c:1269-1276`), so it includes GP106 (`0x136`). Upstream lifecycle code named "GP107" runs on GP106 as well, because GP106 uses `serve_gp107_runtime`.

## 1. Per-PR tables

### 1.1 #545: GP102 runtime on #332 (head `9217ed4c`, OPEN draft, CodeRabbit skipped because it is a draft, 0 review threads)

[D] It stacks on #332. 37 of its 42 novel commits are also in #332's novel list. Five are #545-only:

| Commit | Subject | Files | Decision | Reason |
|---|---|---|---|---|
| `1b970cf6` | gp102: engine non-stall RM events and GR stall service on MSI vector (`gp102_events`) | `k/gp102_events.rs` (+613), `c/gpu/gp102_nonstall.rs` (+270, tests +233), `k/adapter_start.rs`, `k/rmapi_node.rs`, `ko/gpu_owner.c/.h`, `k/lib.rs` | **ADAPT (top M2 item)** | [D] Its stated cause is eight 1 s `MC_SERVICE_INTERRUPTS` (`0x20801702`) polls during CUDA start, which is exactly our 8 extra `0x20801702` (m2h). On GP102 CUDA start went from 8.5 s to 0.35 s (PR body, line 97; `gp102_events=0` gives 8.85 s). [D] It is gated on `ChipId::Gp102` (`adapter_start.rs` hunk). [D] Provenance: adapted from dcr000's GP100 fix `c32b2ccf`, not REA. [I] To use it, extend the gate to GP106, then derive the PMC stall/non-stall routes, the leaf acknowledges and the MSI rearm (`0x88704=0`) from 580 and the stock trace, as m2h §4–5 requires. |
| `9217ed4c` (= #549 `93ca52fc`, same patch-id) | Normalize disabled Pascal WPR bounds after ACR unload | `k/gp107_firmware.rs` (+6) | **SKIP (superseded)** | See §1.4. |
| `d7401849` | place the USERD array in BAR1 apertures > 512 MiB | `k/gp107_firmware.rs`, `c/gpu/gp107_userd.rs`, `c/gpu.rs` | Not needed | [D] Our BAR1 is 256 MiB (`lspci.txt` of regress-0806, Region 1). [I] It matters only with Resizable BAR. |
| `186b9510` | PROM byte bound as strict comparison | `c/rmapi/nvml_ctrl.rs` | Reusable (trivial) | Clippy hygiene |
| `21f58c34` | FB geometry in EDU register fixture | `tests/vm/edu_adapter_test.c` | Reusable if we take master #633 | Fixture only |

- Context-buffer sizing [D]: `c0c5d932` ("derive golden buffer capacity and mappings from GR topology") and `99a3195b` are already in the fork by subject. `channel_image.rs` (the `0x20801218` sum) is byte-identical between the fork and #332/#545. **Nothing upstream changes `0x20801218`.**
- Hardware evidence [D]: GTX 1080 Ti (randomchaos7800-hub, gdevenyi) and Tesla P40 (greg-a-atkinson).
  - With the GP102 feature stack (`boost3=1 mclk_p0=3`, not in #545) the suite is within about 3 % of stock: FP32 GEMM 8.56 against 8.82 TFLOPS.
  - #545 at defaults: FP32 2.67 TFLOPS at boot clocks, clean teardown (`4c470035 1`).
  - [D] PR text: "Not silicon-tested: GP104, GP106 and GP107 on this head."
- Unresolved findings [D]: none recorded, because CodeRabbit never reviewed it (draft). It cannot be merged under AGENTS.md §3.

### 1.2 #568: GPU-cacheable sysmem plus L2 evict on unmap/free (head `d7af127d`, OPEN, CHANGES_REQUESTED by ehartford 12-06)

| Commits (17, all novel) | Files | Decision | Reason |
|---|---|---|---|
| `0bc7a849` honor `GPU_CACHEABLE` on external sysmem PTEs; `6386a6d0` evict L2 on map/unmap/free/teardown/`0x2080130e`; then 15 follow-ups: `efa695ac` decode `FB_FLUSH_GPU_CACHE` flags with the 580 layout, `65551157`/`7311ff82`/`14944e54`/`eba13996` propagate eviction failure and retain backing, `d00e69f9` evict on bridge unmap, `4ad386d4` before freeing semaphore-pool pages, `b1465744` generation counter, `83c081da` multi-GPU teardown quarantine, `bc5b53ee` fail closed with no live node, `d7af127d` per-handle cached-GPU bitmask, plus 4 style/counter commits | `c/mmu/l2_flush.rs` (+331, new), `ko/rmapi_node.c` (+192), `k/uvm_node.rs`, `k/uvm_interface_ffi.rs`, `k/rmapi_memory.rs`, `c/uvm/interface_dispatch.rs` (+202), `c/uvm/mmu_v2.rs`, `c/uvm/va_space.rs`, `c/rmapi/memory.rs`, `c/rmapi/gpu.rs`, `ko/pci_driver.c`, `ko/platform_driver.c`, `ko/uvm_node.c` (26 files, +1540/−97) | **ADAPT, import as one unit** | [D] The fork records `gpu_cacheable` (`rmapi/memory.rs:1431`) but has no `l2_flush.rs`, and passes `false` to `decode_external_attrs` (`uvm_node.rs:521`), so this PR is absent. [I] Never take the cacheability half without the eviction half: that would be a host-memory integrity hazard. [D] Evidence class is a stock GP102 mmiotrace (`0x70000`/`0x70010`/`0x70004`, poll `(R&3)==0`) plus open-gpu `nvGpuOpsGetExternalAllocVolatility`; "No NVIDIA binary was disassembled". [I] The flush register sequence and the flag decode must be REA-derived before import. |

- Unresolved findings [D]:
  - 5 open review threads. 2 are current: `uvm_interface_ffi.rs:1610` "cached external mappings can leave GPU L2 lines behind at process exit" and `rmapi_node.c:3821` "a PRI error read can complete a GPU L2 flush".
  - The latest CodeRabbit review (`d7af127d`) lists 2 architecture minors: a retried external unmap can acknowledge success without the eviction, and a close that fails eviction skips per-GPU PD unset/VA-space destroy.
  - Known limit from the PR body: `RM_FREE` while a cached mapping is live can return pages under a live PTE. Pinning the backing (dcr000, #488) is still a follow-up.
- Hardware evidence [D]:
  - GTX 1080 Ti: tiny-kernel launch 1.69 to 0.98 µs (stock 1.00), 50-node graph 117 to 104 µs, 10-min host-canary stress with 0 corruptions over 3,129 GiB, 32 `kill -9` with 0 errors.
  - P100 ×2 (dcr000) and P40 (greg-a-atkinson) confirm it.
  - Not tested on GP106.

### 1.3 #611: Maxwell/Pascal TLB invalidate waits for PRI_FIFO_EMPTY (head `3137d719`, OPEN, CHANGES_REQUESTED)

| Commit | Subject | Files | Decision | Reason |
|---|---|---|---|---|
| `16c5d59b` | wait for `PRI_FIFO_EMPTY` (`0x100c80` bit 15) to be **set** | `c/gpu/legacy_hal.rs` | **IMPORT after a REA check** | [D] The fork has the bug: `legacy_hal.rs:729-730` (mmu_v1) and `:1226-1227` (mmu_v2_pascal) poll `mask 1<<15, expect 0`. `exec_legacy_mmio` spins 10,000 reads (`rmapi_engine.rs:3061`), then `flush_tlb` returns false (`:2972-2976`). [D] On GP102 there were 690,001 reads of `0x100c80` per CUDA start before and 73 after, and CUDA start went from 391 to 370 ms. [I] A transient bit-15=0 read straight after the trigger can also end the poll before the invalidate has drained, which is a correctness race and not only wasted time. [D] Upstream derived this from `dev_fb.h` and nouveau. Our doc comment cites `_nv040663rm`, whose poll polarity must be read with REA. |
| `de4822a7` | reject PRI-error readbacks and failed bus flush in `flush_tlb` | `k/rmapi_engine.rs`, `c/gpu/legacy_hal.rs` | Import | Fail-closed hygiene |
| `3ddf1795` | check PCI access status in `flush_bus_checked` | `k/rmapi_engine.rs` | Import | Same |
| `3137d719` | unwind and fail when UVM page or GPFIFO mapping fails | `k/uvm_interface_ffi.rs` (+343/−82) | ADAPT | [D] It overlaps master's #575 `bf1ca92a` ("roll back partial host-page and channel-resource PTEs on map failure"), which the fork also lacks. Take #575 first. |

- Unresolved findings [D]: 4 open threads, all on current code. Two may already be fixed by `de4822a7`/`3ddf1795` but were never marked resolved. The latest review still has 2 actionable "heavy" items:
  - `uvm_interface_ffi.rs:407` "failed sysmem mapping can leave GPU PTEs pointing at freed pages".
  - `:751` "failed GPFIFO mapping can free pages the GPU still maps".
  - Its architecture notes add two more: require a successful trigger write before accepting an idle FIFO, and retain mapping ownership after a post-invalidate bus-flush failure.
- Maintainer [D]: "address the CodeRabbit PTE rollback findings".
- Hardware evidence [D]: GTX 1080 Ti only, with kprobe counts. Launch latency and throughput unchanged.

### 1.4 #549: Pascal WPR teardown (head `93ca52fc`, OPEN draft, stacks on #545, not reviewed)

| Commit | Files | Decision | Reason |
|---|---|---|---|
| `93ca52fc` Normalize disabled Pascal WPR bounds after ACR unload (folded into #545 as `9217ed4c`) | `k/gp107_firmware.rs` `wpr_bounds()` +6: inverted `hi<lo` becomes `(0,0)` | **SKIP; our m2f fix supersedes it** | See the comparison below. |

Comparison with our m2f fix [D] (`gp107_firmware.rs:942-1021, 2800-2860`; m2f-wpr-unload.md):

| Topic | #549 | Ours |
|---|---|---|
| Disabled-range rule | normalizes inside `wpr_bounds` | `wpr_is_active()` treats `hi<lo` as inactive and does not rewrite the bounds |
| SEC2 in `PMC_ENABLE` during `ucode_unload` | not changed | kept enabled until after `unload_protection`; `ucode_unload` touches `0x087a48/0x087a4c` [D] |
| Mailbox `0x1d` | not changed | accepted (`run_falcon_bootloader_any`) |
| Bring-up notes | none | `4c47_0036..0039` added |
| Hardware | 1080 Ti: `4c47003f` no longer trips, 3 unbind/reload cycles | GP106: `rmmod` rc 0 on both paths [HW-own] (hw-log 12-05 22:46/22:47) |

[I] Taking `93ca52fc` on top of ours would change the logged bounds (notes `0036..0039` would show `0/0`) and add nothing. The one useful idea is the reviewer's note: unit-test the rule through the pure helper `decode_wpr_bounds` (`legacy_hal.rs:1406`). That is worth doing for `wpr_is_active`.

### 1.5 #524: pre-GSP XP link retrain (head `ec70dc85`, OPEN, CHANGES_REQUESTED, merge conflicts with master)

| Commits (7) | Files | Decision | Reason |
|---|---|---|---|
| `634ef591` switch XP link speed via `NV_XP_PL_LINK_CONFIG_0`; `a3f50f5a`, `e4a98f8e` two CodeRabbit rounds on failure paths; `dc5f4c73` serialize recovery fixtures; `b5d3db50` require original lane width for recovery; `5087c155` clippy; `ec70dc85` align fixture | `c/gpu/pcie_bif.rs` (+1301), `k/adapter_start.rs` (+479/−119), `ko/gpu_owner.c`, `ko/gpu_bridge.h`, `Makefile`, `README.md`, `tests/test_pcie_bridge_recovery.py`, `tools/test_xp_recovery.sh` | **INCOMPATIBLE as code; borrow ideas** | Details below. |

- Ours [D]: `src/nvidia/src/gpu/xp_link.rs` (376 lines) is the 580 OBJBIF path (`_nv017755rm`/`_nv017105rm`/`_nv017318rm`/`_nv017323rm`), checked against a Unicorn oracle (`xp_link_vectors.rs`, `tools/gp106/xp_link_oracle.py`). It is opt-in through `pascal_link_train`, and on our card it trained Gen1 to Gen3 at 9.8/9.0 GB/s [HW-own] (README M3).
- #524 [D] is nouveau-derived ("No NVIDIA binary or firmware was disassembled"), reworks `force_pcie_gen` semantics, and changes the upstream bridge `LNKCTL2.TLS`.
- Ideas worth keeping [I], each to be REA-checked first:
  - restore the link speed at teardown and unbind (check what 580 does at unload);
  - keep the saved lane width;
  - roll back on failure;
  - the recovery test fixture.
- Unresolved findings [D]: 11 open threads, 10 of them on current code. Examples: "do not treat a missing XP baseline as a successful rollback", "orderly unbind discards an unrestored GDDR5X baseline", "restore temporary XP controls only after XP is idle", "request the saved lane width during recovery". The maintainer also asks for a rebase.
- Hardware evidence [D]: 1080 Ti Gen1 to Gen3, H2D 3.34 to 12.84 GB/s; gdevenyi reproduced it.
- Related [D]: master's #516 (`3e1bf7b8`, "roll back PCIe target on retrain failure") is not in the fork either.

### 1.6 #332: shared Pascal runtime and lifecycle (head `e5b1af7c`, OPEN, CHANGES_REQUESTED)

[D] 111 novel commits; 8 are already in the fork by subject (F): `284bf077`, `eadb7727`, `48620710`, `4ee0d052`, `4ec34a9b`, `c61e07a0`, `7d08435a`, `b9d4e2ba`. The other 103 group as follows (`c/` = `src/nvidia/src`, `k/` = `src/nvidia/kernel`, `ko/` = `kernel-open/nvidia`):

| Group | Commits | Files | Decision | Reason |
|---|---|---|---|---|
| PMU transport robustness | `e5b1af7c`, `d32663a7`, `53816aa0`, `3cb6ffbc`, `da59b21b`, `a13769a8`, `afda4a43` | `c/gpu/pmu_fbq.rs`, `pmu_unload.rs`, `gp107_pmu_init.rs`, `k/gp107_pmu.rs` | ADAPT (M10) | Our `gp106_pmu=1`/boost path uses the same FBQ transport. [D] `e5b1af7c` carries an open CodeRabbit finding (HALT is lost after a payload-read retry): wait for its fix. |
| Channel retirement, preemption, runlist | `7ec80021`, `83de1c8a`, `e9462f96`, `ddc85310`, `f57cf84c`, `40abf771`, `0170d731`, `9331c7f5`, `65f46e3e`, `1839c017`, `370283d9`, `9c17264a`, `836de23a`, `1b92c5e4`, `54dac4ea`, `cf7a6b37`, `cb876c5a`, `e0a76e18`, `94a96dc4`, `72194d02`, `ae07e8ed`, `bdd75497`, `62cc1fdf` | `c/rmapi/channel.rs`, `k/rmapi_engine.rs`, `k/rmapi_node.rs` | ADAPT (M10 core) | Shared Pascal FIFO path; expect conflicts with our older cherry-picks. |
| DMA fence, PCI loss, suspend, recovery | `eae6548f`, `0724c408`, `8a97433e`, `64d422a8`, `5667e5bf`, `45e2b47b`, `97d7e059`, `2e9ab4f9`, `e537e604`, `0358545c`, `e1719590`, `d241b4e6`, `62fa270f` | `ko/rmapi_node.c`, `ko/uvm_node.c`, `ko/pci_driver.c`, `ko/gpu_owner.c` | REUSABLE (owner->gp107 covers 0x136) | Memory integrity on unbind and recovery. |
| Firmware quarantine and module pin | `6a07cb8e`, `557ae22f`, `a04e619d`, `a1898000`, `2359a539`, `f9c59b5c`, `373014e9`, `be83d0ea`, `f27637f9`, `ece45368`, `0c518664` | `k/gp107_firmware.rs`, `k/adapter_start.rs`, `ko/gpu_owner.c` | ADAPT | They touch the same functions as our m2f fix (`restore_acr_transaction`). Merge by hand and keep our SEC2 ordering. |
| PRI-error rejection before writes | `6803d02c`, `e3ff1f1e`, `416a65de`, `2773fa82`, `a9b526e7`, `73b426c0`, `559a1daa`, `18e40414` | `k/gp107_gr.rs`, `k/gp107_firmware.rs`, `k/rmapi_engine.rs`, `c/gpu/gp107_clock_vin.rs` | REUSABLE | Fail-closed checks; low risk. |
| UVM bridge and VA space | `cc599645`, `8395f132`, `68102a43`, `6da3dcc2`, `e4079fc3`, `c89daf89`, `74772d6a`, `3ad87e53`, `c12f9126`, `be8d658c` | `k/uvm_interface_ffi.rs`, `k/uvm_node.rs`, `c/uvm/va_space.rs` | REUSABLE | Owner/GPU checks, PRAMIN serialization, lock order. |
| USERD ownership | `92483d1a`, `d05c3618`, `731aeec4`, `937c97ef`, `cc753fea` | `c/rmapi/channel.rs`, `c/rmapi/gpu.rs`, `c/rmapi/memory.rs` | REUSABLE | |
| Firmware image validators | `15d91201`, `f36a2df3`, `9237b1aa` | `c/gpu/gp107_wpr.rs`, `gp107_acr.rs`, `gp107_sec2.rs` | REUSABLE | [D] An open finding on `gp107_wpr.rs:157` says the bootloader ignores `code_off`. |
| GP107 clock/boost rollback | `1d6bd6ff`, `81e20cae`, `036161b8`, `69d94b8b`, `291c8875`, `25ed122e`, `22e22bf6`, `c3f30b5c`, `ed2a698d`, `9d567741`, `75c93797` | `k/gp107_pmu.rs`, `c/gpu/gp107_boost.rs`, `gp107_clock_programs.rs`, `ko/gpu_owner.c` | ADAPT selectively | Only where our `gp106_boost` path calls the same function. GP106 has its own `verify_clock_state_gp106`. |
| Perf: golden ctx host shadow, PRAMIN batching | `ba011d3e`, `1af7d0a3` | `k/rmapi_engine.rs`, `c/gpu/pramin_plan.rs`, `k/adapter_start.rs` | ADAPT (M8) | Faster context creation; does not affect kernel throughput [I]. |
| PES-aware SM order and `0x2080121b` | `98aff677`, `812a4f84` | `c/gpu/pascal_sm_order.rs`, `k/gp107_gr.rs` | **Do not import; compare** | [D] Ours programs `0x405b60`/`0x405ba0` from REA (`m2-gr-rea.md:31` [D], `gp107_gr.rs:571-653`). Upstream's is nouveau-derived. [I] Check it against the stock trace's `0x405b60..` writes instead. |
| GP107-only VRAM-cap fallback, NVENC reject | `41d3a073`, `b37f4ca5` | `k/adapter_start.rs`, `k/rmapi_engine.rs` | Review | `41d3a073` may matter for the heap (M2G2). |
| DRM fbdev | `f92b7b06`, `f972dfa6`, `ef81eb98` | `kernel-open/nvidia-drm/nvidia_rs_drm.c` | Keep for M9 | |
| Hardware test tooling | `063329c9`, `816ab5fd`, `126d636a` | `tests/hardware/gp107_cuda_controls.py` | Reuse in T-M10A | Bounded CUDA cleanup and stale-evidence invalidation. |

- Unresolved findings [D]: 1 open thread (outdated; GP107 removal can block without a timeout). The latest CodeRabbit review on `e5b1af7c` posts **25 actionable comments** (PMU HALT after retry, `code_off`, and more). The maintainer requires 0 findings before merge.
- Hardware evidence [D]: GP107 (P2000/1050 Ti) CUDA and boost by the contributors; the GP102 tests ran on #545 on top of it. Not tested on GP106.

### 1.7 #674: Pascal P100/P104 follow-up (head `9b010477`, CLOSED 2026-12-06 07:21 by ehartford: "unreviewable 86K-line / 261-file conflicting monolith. Please split")

- Successor [D]: none. `gh pr list --search "geometry RAM type Pascal"` returns only #674, and Selten23 has opened no PR after it. The only related merged change is master #633 `42ec7949` (pre-GSP FB/L2/bus-width probe from BAR0, VPSTATE MCLK above P8), which the fork lacks. #633's MCLK part only changes the reply; it does not program memory.

| Commit(s) | Content | Decision | Reason |
|---|---|---|---|
| `ed038cc3` (+`3c9396d9`) | `tools/check_root_object_pins.py`: every `-u` pin is defined, every C-facing `nv_rs_*` is pinned, checked before modpost | **REUSABLE (tooling)** | [D] ORCHESTRATION shows repeated late link and gate fixes. This catches stale pins early. |
| `6a981b36` | `FbGeometry` answered per index, so one dead platform keeps the rest | ADAPT (needs master #633 first) | Robustness |
| `480d6c5b` | sourced per-chip geometry fallback incl. GP106 | **Do not import as is** | [D] The GP106 row says "192-bit, 1.5 MiB L2, 10 LTC / 20 LTS". [I] 10 LTC is implausible for a 192-bit part and looks like the 10-SM count. Our values are read live and equal stock [HW-own]. |
| `ba4c2d9e` | DDR-mode nibble decoded per architecture (GP100 `0xb` is HBM2) | Irrelevant to GP106 (GDDR5) | |
| `649b6f39` | TLB ACK bit set, not cleared | Duplicate of #611 | Take #611 instead |
| `a3c16976`, `cc0f39ba`, `50bfbd6b`, `ea5b939e` | `uvm_sysmem_gpu_cache` (cached sysmem PTEs) and map rollback | Duplicate of #568 | |
| `bbc52b7f` | WPR normalize (= #549) | Skip | §1.4 |
| `8fe6ffb8`, `58f9873e` | pin the module while the worker exists; quarantine forgotten at unload | Compare with #332 `6a07cb8e`/`557ae22f` | |
| GP100 core clock (`9b010477`, `8b7d389b`, …), GP104 retained-WPR series, P100 campaign | GP100 NAFLL direct-write, HBM2, GP104 FECS | **INCOMPATIBLE** | Different chip, and a non-PMU clock path. [D] Useful as evidence: on P100, raising GPC from 400 to 1325 MHz with XBAR 750→1300 and SYS 812.5→1187.5 took FMA from 1530.7 to 4198.8 GFLOP/s, and the request words matched stock captures. |

- Unresolved findings [D]: 1 open thread (`gp100_core_clock.rs:294`); the PR is closed.

## 2. M2 mapping: 17 remaining control diffs (regress-0806)

[D] hw-log regress-0806 names 9 differing controls. With the 8 extra `0x20801702` from m2h that gives 17 [I] (this reconstruction assumes the 8 extra calls count as 8 pairs).

| # | Control | Diff | Upstream that closes it | Note |
|---|---|---|---|---|
| 1 | `0x20800406` | live CPU/PTIMER timestamps | none (expected) | [I] Exclude from the parity count. |
| 2 | `0x20801823` +0x28 | `0x453d03` vs stock `0x454d03` | none | [I] Bits 14:12 of LNKCAP differ (L0s exit latency 3 vs 4). #524 does not touch it. Small REA task: the XVE capability mirror and stock's override. |
| 3 | `0x20801218` | `0x31f000` vs `0x98d000` | none | [D] `channel_image.rs` is identical in #332/#545. T-M2K stays parked until a stock `0x20801219` reply is captured. |
| 4 | `0x20801303` heap | heap split | none directly | [D] #674 reports the same over-reservation class (578 MiB vs stock 98 MiB on 1080 Ti) without fixing it. #332 `41d3a073` only adds a VRAM-cap fallback. T-M2G2 stays ours. |
| 5–9 | `0x2080852e`, `0x2080a097`, `0x2080a612`, `0x2080a618`, `0x2080a61f` | power/perf/fan | none in scope | M5/M7. The GP102 power stack (#476/#483/#530) is outside these PRs and its limits are GP102-specific (README §4). |
| 10–17 | 8 × extra `0x20801702` | stall-service fallback polls | **#545 `1b970cf6` (`gp102_events`), adapted to GP106** | [D] Same symptom and count as on GP102. [I] It should take stock's count to 0 and cut the roughly 8 s CUDA start. REA-gate it (m2h §4–5) and make it default-on only after a hardware A/B. |

**Upstream can close at most 8 of 17, and all 8 come from one adapted commit.** The other 8 actionable diffs stay ours: 1 LNKCAP REA, 1 parked, 1 heap, 5 power. [I]

## 3. M10 import list (before production validation), in order

1. **#611 `16c5d59b` + `de4822a7` + `3ddf1795`**, with master **#575 `bf1ca92a`** before `3137d719`.
   - First, REA the poll polarity in `_nv040663rm`/`_nv040941rm`.
   - Fixes a TLB-flush race and false failure on every UVM map/unmap. Small, and high value. [D]/[I]
2. **#568 as a unit, after REA** of the 580 L2/FB flush sequence and the `FB_FLUSH_GPU_CACHE` flag layout.
   - Resolve the 2 current CodeRabbit items.
   - Add backing pins for free-while-mapped.
   - Gives memory integrity once cacheable mappings exist, and about 0.7 µs per launch.
3. **`gp102_events` (#545 `1b970cf6`) extended to GP106**: an MSI owner, PMC routes from the stock trace, the storm guard, and the existing `0x20801702` fallback kept.
4. **#332 lifecycle subset** (§1.6), in this order:
   - DMA fence/PCI loss/suspend/recovery;
   - channel retirement and preemption;
   - firmware quarantine and module pin (merged by hand with m2f);
   - PMU transport;
   - PRI-error rejection;
   - UVM bridge checks;
   - USERD ownership;
   - firmware validators.
   [I] Cherry-pick by file and range-diff, not by rebasing onto #332: patch-ids diverge from our older picks. Wait for, or fold in, fixes for its 25 open findings, especially `e5b1af7c` and `gp107_wpr.rs` `code_off`.
5. **Rebase onto current master** (107 commits). Relevant pieces: #575, #516 (PCIe rollback), #513 (`rmmod` refcount; m2e rejected the PR text, but it is merged now and needs reconciling), #590 (`0x2080183c`), #644 (DMA lookup batching), #633/#646 (geometry).
6. **Tooling**: #674 `ed038cc3` pin gate; #332 `063329c9`/`816ab5fd`/`126d636a` CUDA-control capture hardening, for T-M10A.
7. **Not imported**:
   - #549/`9217ed4c`: our m2f fix supersedes it.
   - #524 code: ours is REA-derived; port only its teardown-restore and rollback ideas after REA.
   - #674 GP100/GP104 code, its GP106 fallback row, and #332 `98aff677`.

## 4. Performance analysis: fp32_fma 3735.8 vs 4803.7 GFLOPS

### 4.1 What the benchmark measures [D] (`tools/gp106/vfio-lab/gp106_baseline.cu:28-36, 119-130`)

- Grid: `blocks = SMs*64 = 640`, `threads = 256`, so 163,840 threads.
- Each thread runs 4 independent `fmaf` chains × 4096 iterations, which is 32,768 FLOP, and makes **one** 4-byte store.
- Per launch: 5.369 GFLOP against 655 KB written, about 8,192 FLOP/byte. No loads.
- [I] **It is entirely compute-bound** (register-resident FMA). DRAM clock, L2 and cacheability have no first-order effect.
- Timing: 1 warm-up launch, then `reps=20` launches between two `cudaEvent`s. Kernel time is about 1.44 ms (ours) and 1.12 ms (stock) per launch.
- Occupancy [I]: 8 resident 256-thread blocks per SM give 64 warps × 4 ILP, enough to cover FMA latency. 640 blocks = 8 full waves over 80 slots, so there is no tail imbalance.

### 4.2 Clock-normalized throughput

Peak = 10 SM × 128 lanes × 2 FLOP = **2,560 FLOP/clk**, which is 0.256 GFLOPS/MHz/SM.

| Case | Clock assumed | GFLOPS/MHz/SM | % of peak |
|---|---|---|---|
| ours, reported clock | 1708.5 | 0.2187 | 85.4 % |
| ours, **programmed clock** | **1506** | **0.2481** | **96.9 %** |
| ours, boot clock (base545 run, 1510.3 GFLOPS) | ~607.5 [I] | 0.2486 | 97.1 % |
| stock, CUDA attribute | 1809.5 | 0.2655 | **103.7 % (impossible)** |
| stock, VBIOS max | 1999 [D] (`smi_q.txt` Max Clocks) | 0.2403 | 93.9 % |

Findings:

1. **[D] Our core is programmed to 1506 MHz, not 1708.5.**
   - hw-log M6 shows `01f1` = 3,012,000 kHz GPC2CLK, which is 1506 MHz core.
   - T-M2D changed only the **reported** `clock_khz` to the VBIOS VP[2] 1708.5.
   - Likewise `mem_clock_khz` 4004000 is a reported value; DRAM actually runs at P8 405 MHz.
2. **[D]/[I] Stock runs above 1809.5.**
   - 1809.5 is the static `cudaDevAttrClockRate`. No under-load clock sample exists: both `smi_clocks.txt` files are idle (139 MHz).
   - 4803.7 GFLOPS needs at least 1876 MHz at 100 % efficiency.
   - At our measured ~97 % per-clock efficiency, stock's effective clock is about **1936 MHz**, inside the VBIOS max of 1999 MHz.
3. **[I] Per-clock efficiency is the same in our boot and boost runs (97 %).**
   - 1506/1936 = 0.778, which matches the measured 77.8 % ratio.
   - **The whole fp32 gap is core clock.** Nothing is left over for the driver's runtime path.
4. [I] Even if we really ran at 1708.5, we would get about 4238 GFLOPS (88 % of stock). Parity needs Boost 3.0 to about 1.9 GHz (VF curve, voltage, power controller: M6/M5B3).

DRAM [D]/[I]:

- kernel_copy ratio 16.4/152.7 = 0.107, against MCLK ratio 405/4004 = 0.101. **That gap is all MCLK (M7).**
- Stock kernel_copy is 79.5 % of 192 GB/s.
- H2D 3.1 GB/s is the known Gen1 x16 ceiling (`pascal_link_train` was off). This also cross-checks that our PTIMER-based event timing is sane.

### 4.3 Hypotheses for the gap, ranked, and the measurement that separates them

| Hypothesis | Expected effect on fp32_fma | Status | Measurement that decides it |
|---|---|---|---|
| H1: actual GPC clock is 1506, not 1708.5 | explains about 100 % of the gap together with H2 | [D] programmed 1506 | Add an in-kernel probe to the benchmark: `clock64()` delta over a `%globaltimer` delta (and over host `clock_gettime` around `cudaDeviceSynchronize`). That gives the actual SM MHz independently of the driver. Also log the GPC0/GPC1 NAFLL readback (FLL ids 3/4) note after the run. |
| H2: stock boosts to ~1.9 GHz (Boost 3.0) | same | [I] arithmetic | The same probe in the stock arm, plus `nvidia-smi --query-gpu=clocks.sm,clocks.mem,power.draw,temperature.gpu,clocks_event_reasons.active --format=csv -lms 50` during a 10 s FMA loop (`reps=10000`). |
| H3: XBAR/SYS clock domains left low | ~0 for this kernel (no memory traffic); matters for copies and launch | [D] the M6 slice programs GPC+XBAR+SYS through `0x0d/0x0b` (m6b2:39) | FLL readback for ids 2 (XBAR) and 0 (SYS) in our run. Compare kernel_copy with MCLK held fixed. |
| H4: power/thermal capping | ours has no Boost, so no capping; it could only lower stock | [D] stock clock-event counters are 0 at idle | `clocks_event_reasons` under load (stock). Board power in ours once PMGR (M5B3) reads. |
| H5: L2/cacheable sysmem (#568) | about 0.7 µs × 20 launches, around 0.05 % of 28.7 ms | [I] negligible here | Toggle with #568 imported: fp32 unchanged, while a launch-latency microbenchmark (200k tiny kernels) improves. |
| H6: TLB invalidate stalls (#611) | none in the timed region (allocations happen before `e0`) | [I] | Count `0x100c80` reads inside versus outside the timed window (bring-up counter or trace). Expect CUDA start time to drop, fp32 unchanged. |
| H7: launch overhead and gaps | a few µs per 1.4 ms launch, under 0.5 % | [I] | Run `reps=20` against `reps=2000`, and 4096 against 65536 inner iterations. GFLOPS should not change. |
| H8: PTIMER/event timing miscalibration | would scale every number | [I] unlikely (the Gen1 copy ceiling matches) | Host wall time against `cudaEventElapsedTime` for the same loop. |
| H9: SM work distribution (distributor/PES tables, SM count) | would cost about 10 % per idle SM | [I] ruled out by the 97 % efficiency | A `%smid` histogram kernel; diff stock trace `0x405b60..0x405bdc` against ours. |
| H10: GR stall-service latency (`0x20801702`) | context setup only, outside the timed region | [I] | Time `cuInit`/`cuCtxCreate` (expect about 8 s now, from the GP102 analogue). With gp102_events adapted, fp32 stays unchanged. |

## 5. Revised M2/M10 estimates [I]

- **M2 (control parity at boot clocks).**
  - Now: 16 actionable diffs plus 1 expected.
  - After adapting `gp102_events`: 8 diffs and much faster CUDA start. Cost: 1 REA+implementation round, 2 hardware runs (opt-in A/B, then default).
  - LNKCAP `0x20801823`: 1 REA round.
  - Heap `0x20801303`: T-M2G2, 2+ rounds plus 1 hardware run.
  - `0x20801218`: parked; needs 1 stock capture with `0x20801219`.
  - The 5 power/perf/fan controls depend on M5/M7, which are several rounds each.
  - Without M5/M7, the realistic M2 end state is **3 to 4 remaining diffs**: `0x20801218`, the heap if T-M2G2 stalls, and the power family. Count about 6 to 8 worker rounds and 4 to 5 hardware runs.
- **M10 (lifecycle, integrity, recovery).**
  - Step 1 (#611 + #575): 1 round, 1 hardware run.
  - Step 2 (#568 with REA): 2 rounds, 2 runs including the canary stress.
  - Step 4 (#332 subset, about 90 commits by hand against our tree): 3 to 5 integration rounds, the biggest cost and with high conflict risk in `gp107_firmware.rs` and `channel.rs`.
  - Master rebase: 1 to 2 rounds.
  - T-M10A harness (in progress, paused).
  - Total about 8 to 11 rounds plus the T-M10A soak. It is blocked by upstream churn: #332 posted 25 new findings today, so import after it settles or fold the fixes in.
- **Performance.** The fp32 gap needs no M10 work. It is M6 Boost 3.0 to about 1.9 GHz (with M5 power and thermal), and DRAM is M7 MCLK P0. #568 and #611 help launch latency and CUDA start, not throughput.
