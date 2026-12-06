# Upstream display PR audit for the GP106 fork (#658, #659, #513, #515)

Date 2026-12-06. Analysis only: no files changed in the repo, no hardware touched.
Repo: `/home/zhifan/Downloads/github/nvdriver-gp106`. Fork tip `gp106/dev` = `be8e0adc`. Upstream master = `5875efd7`. Merge base = `5879d3b3`. The fork lags master by 107 commits and has 204 fork-only commits.

Tags: **[D]** derived directly from git objects, `gh` API output or code read in this audit. **[I]** inference or judgment.

Evidence categories quoted from PR bodies keep the PR's own labels. None of the four PRs carries physical-silicon display evidence (see §5).

---

## 0. Patch-equivalence summary

| PR | State | Head SHA | Upstream base of head | In `gp106/dev`? |
|---|---|---|---|---|
| #658 | OPEN, CHANGES_REQUESTED | `f5027b1a75ac3cdab797823ef0ff2f869ddce9f9` | `40b15f12` (master; 91 commits past fork) | **No** [D] |
| #659 | OPEN, CHANGES_REQUESTED | `9421edbc52cf41b1a638a9c8bfa1be71d6dd9bb3` | `afd40e82` (2026-12-03, **already an ancestor of the fork**) | **No** [D] |
| #513 | MERGED 2026-12-05T03:48Z (squash `6435d651`) | `9c735642656d52f2b5b3db3827f523000d878705` | `0d9fa023` | **No**. `git cherry gp106/dev master` marks `6435d651` `+` [D] |
| #515 | MERGED 2026-12-05T01:03Z (squash `72543d1e`) | `2c5c5a470ba8c477a54ea79019553dffd5059435` | `06e61c33` | **No**. `git cherry` marks `72543d1e` `+` [D] |

Upstream squash-merged #513 and #515, so the PR-head commits are not ancestors of master. The suggested `--cherry-pick --right-only ... ^master` query therefore lists every head commit as novel. The squash commits `6435d651` and `72543d1e` are the real master content, and neither is in the fork [D].

Trial merges (`git merge-tree`, nothing written) [D]:
- #515 (`72543d1e`) applies cleanly to `gp106/dev`.
- #513 (`6435d651`) conflicts in `install.sh`, `kernel-open/nvidia/gpu_owner.c`, `gpu_owner.h` and `pci_driver.c`. Fork-only commits touch those files: GP107/GP106 worker retirement, signed PMU boot, XP link-speed change, M6 boost. The modeset hunk auto-merges.
- #658 conflicts in its only file, `src/nvidia/src/gpu/display_channels.rs`. The fork added EVO routing there (`handle_nv0073_ctrl_with_evo`, M9C/M9D).
- #659 conflicts in 8 code files: `nvidia_rs_drm.c`, `nvidia_rs_modeset.c`, `modeset_iface_exports.c`, `rmapi_node.c`, `src/nvidia/Makefile`, `modeset_ffi.rs`, `rmapi_node.rs` and `rmapi/server.rs`. It also conflicts in VM/capture tooling.

---

## 1. PR #658 — emulated NVC67D display engine model (series part 1/3)

Author `packysauce`. Hardware evidence: none. The body says "builds clean, kernel-module gate green". There are 34 host tests [D].

| Commit | Files | Decision | Reason |
|---|---|---|---|
| `a9a90d23` feat(display): emulated NVC67D engine model (core) | `src/nvidia/src/gpu/display_channels.rs` (+2311/−103 across the series) | **reference** (selected constants only); **reject** the engine model | This is a software model of the NvDisplay (Volta+/Turing `0xc67d`/`0xc67e`) channel engine. `engine_progress`/`channel_put` advance GET to PUT and `disp_notify_publish` writes DONE into notifier surfaces with no hardware behind them [D]. On GP106 that fabricates completion for EVO channels that were never programmed [I]. |
| `088b103e` fix(display): resolve all open CodeRabbit findings | same | **reference** | Its correctness fixes (client-scoped handle lookup, sticky power bit, connect-state masking, NOTIFY returning `NOT_SUPPORTED`) only matter if we adopt the model [I]. |
| `f5027b1a` style: cargo fmt | same | n/a | — |

Useful EVO-relevant content to cross-check, not to import blindly [D]:
- `DISP_NOTIFY_EVO_DONE = 1`, plus EVO notifier word offsets `0x1000` (word 0, `_nv000393kms`) and `0x1010` (word 4, `_nv000197kms`), selected for `Maxwell1|Maxwell2|Pascal`. These are NVKMS-side EVO completion-notifier facts. They are relevant if stock `nvidia-modeset.ko` runs over our RM (the M9A strategy) and must be REA-verified first [I].
- `disp_channel_mem_size`/`init_display_caps_page` treat `0x917a/0x917b/0x917e/0x927c` as EVO-numbered on every family.

**Conflicts with our REA. Do not import these** [D]:
- `disp_sf_user_area(Pascal)` moves from `0x640000` (fork, M9A: `0x9571` at BAR0 `0x640000`, size `0x40000`, `_nv023584rm` **[D]/[E]**) to `0x690000` (#658 cites `_nv040108rm`). #658 also moves Volta–Hopper SF_USER from `0x690000` to `0x6f0000`.
  - The two REA claims are unresolved. `_nv040108rm` vs `_nv023584rm` must be arbitrated in REA before any `0x9571` map on GP106 [I].
- The `regs` names keep NvDisplay semantics at offsets that mean something else on EVO:
  - `0x610010` is `NV_PDISP_FE_PBCLIENT_CONFIG` in #658, but on GP106 it is `FE_INST_MEM0`; stock wrote `0x17ffe09` (M9E [T]).
  - `0x610018` is `FE_HW_SYS_CAP` in #658, but on GP106 it is `FE_IP_VER = 0x02080000` (T-M9E, observed).
  - Already the same in the fork, but nothing on the GP106 path must consume these names [I].
- The NV0073 handler answers routing, connector and head queries from a fixed emulated board (the routing map assigns displays to head 0, per CodeRabbit's walkthrough). It runs whenever `has_live_gsp_display()` is false, which is exactly GP106 [D, CodeRabbit walkthrough + code].
  - Merged under our `PascalEvoDcb` dispatch, it would answer every command the EVO store does not claim with synthetic data. The M9D fall-through design assumes the reverse [I].

**Review state** [D] (GraphQL `reviewThreads`):
- 11 CodeRabbit threads. 4 resolved, 7 unresolved.
- 1 unresolved thread is current: "Publish completion only after consuming the corresponding push" (`display_channels.rs:2009`, Major, anchored at head `f5027b1a`).
- 6 unresolved threads are outdated (code moved): client identity for PUT/idle, allocation owner on free, capability bits, connected-only mask, window assignment.
  - Commit `088b103e` claims fixes for all 6, but they are not marked resolved.
- `ehartford` CHANGES_REQUESTED (on `a9a90d23`): "resolve the remaining open CodeRabbit review finding(s) … ensure `tools/validate_all.sh --offline` passes".
- No CodeRabbit review has completed on `f5027b1a`. Parts 2/3 (RM glue, modeset FFI, bridge, GSP-native wiring) are not opened yet.

---

## 2. PR #659 — full open DRM/NVKMS stack, 620.85.02, O(1) RM resource index

Author `s-b-repo`. Hardware evidence: none. The PR body says "No hardware was touched … live display-scanout validation was not possible here". Its offline claim is `validate_all --offline` 35 PASS / 2 SKIP [D].

| Commit | Files | Decision | Reason |
|---|---|---|---|
| `06b2c6cb` Wire EDU slab backing and harden capture and VFIO tooling | 14 files: `tools/ioctl_capture/*`, `tools/vm/run_vfio_guest.py`, `build_initramfs.sh`, tests | **reference** (cherry-pick individual tool fixes only after review) | Not display. The `/dev/console` initramfs fix may be worth taking for the VFIO lab, but our `tools/gp106/vfio-lab` is a separate harness [I]. |
| `47fe992a` feat: full open DRM/NVKMS stack, 620.85.02, O(1) RM resource index | 77 files, +11.2K/−3.2K | **reject** as a unit | Detailed below. |
| `9421edbc` refactor(drm): drop dead per-head teardown loop | `nvidia_rs_drm.c` | reject (depends on `47fe992a`) | — |

Why #659 is rejected for the fork:
- **It is based on a stale tree** [D]. Its base `afd40e82` (2026-12-03) has a 355-line `nvidia_rs_drm.c` and a 275-line `nvidia_rs_modeset.c`.
  - The fork already has 3253 and 3406 lines (master 3434 and 7092).
  - About 30 already-merged upstream commits in the fork (#446, #458, #471, #472, #485, PR #383 rounds, NVKMS validators) implement GEM, PRIME, semsurf, the NVKMS param table and the surface registry differently.
  - #659 rewrites the same files from the stub. Taking it would replace that work with a parallel implementation [I].
- **Its display "pipeline" is bookkeeping only** [D].
  - In `drm.rs::set_mode`/`flip`, `nv_rs_drm_set_mode`/`nv_rs_drm_flip` update head and surface fields and bump `commit_count`.
  - `nv_rs_kms_set_mode`/`nv_rs_kms_flip` return 0 on that status.
  - CodeRabbit's open finding "NVKMS mode and flip report success without programming the display" confirms that no display-hardware call is reachable.
  - The fork's `nvidia_rs_modeset.c::kms_hw_commit_head` at least emits real NvDisplay pushbuffer methods [D].
- **It removes `DispIrqCallback`/`DispIrqEventKind`/`MAX_DISP_IRQ_CALLBACKS`** from `display_channels.rs`, replacing them with an RG-line-only table [D]. The fork's `modeset_ffi.rs` (lines 12, 65, 186, 434–478) uses that registry for hotplug/vblank dispatch [D]. GP106 needs vblank/hotplug for EVO [I].
- **The O(1) RM resource index is already superseded** [D]. The fork already has `HandleIndex` in `rmapi/server.rs` (upstream `fdc8b7d0`, an ancestor of `gp106/dev`). #659's open-addressed index conflicts with it.
- **620.85.02/R620 GSP support is irrelevant**: GP106 is pre-GSP and targets 580 parity [I].
- Some pieces remain reusable as **reference**:
  - `_Static_assert` pins of DRM UAPI structs.
  - CTA-861 VSDB OUI HDMI-vs-DP classification.
  - VESA fallback modes.
  - `reports/nv0073-rg-line-callback-original-580.md` (RG-line callback REA; check that it applies to EVO v02_08 before use) [I].

**Review state** [D]:
- 3 unresolved inline threads, all current:
  - `drm_driver.date` compat guard removed. This breaks the build on Linux ≥6.14 and violates `docs/KERNEL_COMPAT.md`.
  - **DRM planes are used before they are allocated**: `drm_universal_plane_init` on a NULL/zeroed pointer means an oops at module load on a display-capable GPU. On geodd03 with `panic_on_oops=1` that panics and restarts the machine [I].
  - **Unchecked `memory_size` page rounding** (CWE-190; a kernel panic reachable from userspace).
- The review body lists about 26 more findings, among them:
  - DRM-master/permission authorization bypass.
  - Syncfd reference leak and NULL dereference.
  - Missing CRTC mask.
  - Disable submitted as a shallow mode update.
  - The display registry is not populated before DRM enumerates, so a cold boot registers 0 heads.
  - FFI tests that never run.
- `ehartford` CHANGES_REQUESTED: the PR has merge conflicts and spans 77 files. It must be split into small PRs rebased on master.

---

## 3. PR #513 — rmmod refcount, modeset RM ops, runtime-stop hardening (merged as `6435d651`)

Author `morebrackets`. Evidence per the PR: static REA/ABI and offline host fixtures. QEMU and physical silicon are unchecked [D].

| Commit (PR head series; squashed into `6435d651`) | Files | Decision | Reason |
|---|---|---|---|
| `68ca4cea` R620 control translation, rmmod refcnt, modeset RM ops (#504/#491/#466/#501) | `nvidia_rs_modeset.c`, `src/nvidia/kernel/gpu.rs`, `thread_state.rs`, `diagnostic.c`, `install.sh`, `ga10x_events.rs` | **adapt** (only the modeset RM-ops handshake and the `GpuLease` runtime-kthread no-pin change, after review); reject the R620/GA10x and `install.sh` GSP hunks | The modeset hunk replaces `(void)nv_rs_modeset_get_rm_ops` with a real `nvidia_get_rm_ops`-layout handshake at `nvidia_rs_modeset` init. This is generic NVKMS↔RM plumbing; it auto-merges [D]. The `GpuLease` change skips `try_module_get` on the runtime kthread [D]. |
| `0bdfb37f` drop gsp_route R620 hunk | — | n/a | Not in the squash. |
| `360481b1` balance get/put_task_struct after kthread_stop | `gpu_owner.c` | **reject** | Already reviewed and rejected in `reports/gp106/m2e-rea.md` §1 [D]. The fork's `gpu_owner.c` no longer uses `kthread_stop`. The GP106 rmmod cause was WPR teardown, fixed separately (`d98e5db2` "WPR teardown verified on hardware; rmmod works after CUDA") [D]. |
| `da3ad58c`, `363b0eaf`, `1a8f61ff`, `0e0356c6`, `9c735642` runtime-worker join, INTx disable on forced IRQ close, bounded AER/shutdown/PM stop, BME ordering | `gpu_owner.c/.h`, `irq_adapter.c`, `pci_driver.c`, `tests/irq-mock/*` | **reference / adapt selectively** | These conflict with the fork's GP107/GP106 retirement and quarantine code [D]. The ideas (bounded stop in `shutdown`/AER, `PCI_ERS_RESULT_DISCONNECT` on timeout, `pci_intx(0)` on forced teardown) are machine-safety relevant. They should be re-derived against the fork's `stop_runtime_locked`/`wait_for_completion_timeout` design, not merged [I]. |

Display relevance [I]: only the modeset RM-ops handshake touches display. It is a precondition for the clean-room NVKMS, or a stock `nvidia-modeset.ko` via `modeset_bridge`, to call RM. It programs no display hardware.

**Review state** [D]:
- CodeRabbit last reviewed `0e0356c6`, not the merged head `9c735642`. No approval.
- 5 threads unresolved at merge. The current one is `irq_adapter.c:110`, "A failed IRQ close can leave runtime-owned handlers without a module pin".
- Outdated unresolved threads: worker outliving the module past the 10 s deadline; GSP unload after BME clear; aborted suspend leaving engines stopped; worker active during AER reset.
- The merge does not appear to meet AGENTS.md §3 (CodeRabbit approval on the latest head) [I].

---

## 4. PR #515 — DMA-BUF scanout and export guards (merged as `72543d1e`)

Author `morebrackets`. Evidence: offline only [D].

| Commit | Files | Decision | Reason |
|---|---|---|---|
| `2c5c5a47` harden DMABUF scanout/export guards (23/24 DRM) | `kernel-open/nvidia-drm/nvidia_rs_drm.c` (+18/−10), `docs/PARITY_LEDGER.md`, `tools/build_parity_ledger.py` | **import** (cherry-pick `72543d1e`; applies cleanly) | It fixes a real safety bug in code the fork carries, at `nvidia_rs_drm.c:2276` (`… && !plane_gem->kms_mem`) [D]. Once an imported DMA-BUF GEM has cached `kms_mem`, `fb_create` skips the single-segment/length check. `atomic_flush` then takes the `kms_mem` branch, so scanout reads `primary_dma_addr = 0 + fb_offset` (CodeRabbit's analysis, matching the code) [D]. |

Notes [D]:
- The `EXPORT_DMABUF_MEMORY → -EOPNOTSUPP` hunk was later superseded upstream by `f3862b63` (#587, 24/24). That commit is also not in the fork.
- Importing #515 alone leaves export unsupported, which is the honest state. Taking #587 is a separate decision.
- The ledger hunk may need regenerating with `tools/build_parity_ledger.py` rather than a hand merge.
- Review state: CodeRabbit last reviewed `53d385db`, not the head `2c5c5a47`. 4 threads unresolved but outdated (security misconfiguration, cached `kms_mem`, exported import outliving its DMA mapping, export returning the wrong memory).
  - The head's diff addresses the `kms_mem` and export-wrong-memory issues by refusing export [I].
- Display relevance: it applies to the NvDisplay/sysmem DMA-BUF scanout path. GP106 stock scans out from VRAM via BAR1 (M9E [T]), so #515 is hygiene, not a GP106 enabler [I].

---

## 5. Findings: what would and would not light a GP106 monitor

### (a) Reusable software infrastructure (DRM/NVKMS/KMS, channel modelling)
- **Import now**: #515. It is a small, clean safety fix in DRM code the fork already builds [D].
- **Adapt**: the #513 modeset RM-ops handshake and the `GpuLease` runtime-kthread no-pin change. Re-review both against the fork's runtime worker first [I].
- **Reference only**:
  - #658 EVO notifier constants (`DONE = 1`, words at `+0x1000`/`+0x1010`).
  - #659 UAPI static asserts, EDID/HDMI classification and the RG-line REA note.
  - #513 bounded-stop and AER ideas.
- **Reject**:
  - The #658 engine model. It fakes GET/PUT progress and notifier completion on the non-GSP path, which is the GP106 path.
  - #659 as a whole: a stale-base rewrite, bookkeeping-only set_mode/flip, removal of the vblank/hotplug registry, an oops-at-load bug, and a superseded RM index.

### (b) Pascal EVO hardware programming: none of the four PRs provides any of it
Checked against the M9A/M9E needs [D for "absent in the diffs", I for the overall judgment]:
- **EVO channel classes and pushbuffers.** No allocation, mapping or method encoding for core `0x987d`, base `0x927c` or overlay `0x917e/0x917b/0x917a`. No EVO pushbuffer in VRAM or sysmem, and no ctxdma binding.
  - #658 only treats `0x917x/0x927c` as EVO-numbered slots in a software table.
  - The fork's `nvidia_rs_modeset.c` and upstream master (incl. #608) program NvDisplay window channels (`0xc37e+`) only.
- **Display engine init.** No `dispInstMem` (`0x610010`), no FE/interrupt init and no DPU (`0x627000`) boot.
- **SUPERVISOR 1/2/3** (`0x6100ac`) service: none.
- **Clocks and output.** No head VPLL (`0x615940…`), RG (`0x613300`), SOR (`0x617e00`, `0x61d1xx` padctl/TPG) or SF programming.
- **DP.** No link training (CR/EQ, HBR2 x4) and no AUX on GP10x `0xd940 + port*0x50`. The fork's `dp_aux.rs` (M9E fix) is the only GP10x AUX code.
- **Scanout.** No BAR1 VRAM scanout surface.

Successful KMS registration (from #659 or the fork's existing DRM) or an emulated NVC67D engine would produce a `/dev/dri/card*` with connectors and modes. Neither produces photons on a Pascal board [I].

### What remains for a first physical GP106 modeset (unchanged by these PRs) [I]
Taken from M9E §4, still open after M9D (topology wired into NV0073 at first open, opt-in `gp106_vbios_prom=1`):
1. Wire `dp_aux.rs` (GP10x `0xd940` block) into NV0073 for connect state `0x0108`, EDID `0x0245` and `DP_CTRL` `0x1343`.
2. Display init:
   - 128 KiB `dispInstMem` in VRAM: `0x610010 = 0x17ffe09`-style encoding, at the top of VRAM as stock does.
   - PDISP FE and interrupt enable.
   - DPU boot, which stock performs. Whether it is needed for plain DP is still open.
3. EVO RM objects: `0x9870`, `0x9571` (resolve the SF_USER base conflict, `0x640000` vs `0x690000`, first), `0x987d`, `0x927c`, `0x917a`. Also the ctxdma/notifier binding and `RmMapMemory` of `0x640000 + ch*0x1000`.
4. SUPERVISOR 1/2/3 handlers in the stock order, programming head-3 VPLL, RG, SOR2/DP link, SF and IMP/mempool, as decoded in M9E.
5. DP link training for SOR2 / AUX port 2 (HBR2 x4, TPS1→TPS4) with lane drive and padctl.
6. A BAR1 VRAM scanout surface.
7. A client. Either:
   - (i) stock `nvidia-modeset.ko` through `modeset_bridge`, with RM serving EVO allocations, controls and vblank (the M9A strategy), or
   - (ii) an EVO back end in the clean-room `nvidia_rs_modeset.c`, which would also need EVO method encoding (`0x987d` head base `0x400 + head*0x300`, `0x927c` surface methods).
8. An opt-in `gp106_display=1` gate, offline oracles, then a disposable VFIO guest run per AGENTS.md §2.

---

## 6. Revised M9 estimate after integration [I]

| Item | Effect of integrating these PRs |
|---|---|
| Import #515 | About 0.5 h plus a gate run. No M9 progress, just a safety fix. |
| Adapt the #513 modeset handshake and runtime no-pin | About 0.5–1 day with review against the fork's `gpu_owner.c`. Marginal M9 benefit: it is only a prerequisite for the clean-room NVKMS calling RM, and unneeded for the stock-`nvidia-modeset` route. |
| #658 / #659 | No reduction. Adopting either would add work: undoing fake-completion paths, re-merging DRM, restoring the IRQ registry. |

**Net: M9 scope stays as it was before this audit.** The remaining work is entirely items 1–8 in §5, all in the Pascal EVO hardware layer. In the task terms of the orchestration log that is about five REA+implementation tasks of the M9C/M9E size (AUX→NV0073; disp init + instmem + DPU; EVO objects/channels/map; SUPERVISOR + VPLL/SOR/SF; DP link training), plus one integration and VFIO lab task.

The DRM/KMS layer is not the bottleneck: the fork already has a larger DRM/NVKMS surface than #659 provides. The first physical GP106 scanout depends on EVO channel, SUPERVISOR and link-training work that no upstream PR has started.
