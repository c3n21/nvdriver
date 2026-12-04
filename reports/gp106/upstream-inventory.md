# Upstream research: nvdriver/nvdriver Pascal / GP106 (snapshot 2026-12-04 ~19:30 UTC)

Method: `gh pr view --comments`, `gh api .../pulls/<n>/comments`, GraphQL `reviewThreads{isResolved,isOutdated}`, `gh issue view --comments`, `gh search issues --include-prs`. Read-only; nothing posted. Local refs `pr/<n>` used for a few static checks (tagged [static analysis]).
Raw dumps: `.../scratchpad/raw/*.json`, readable text `.../scratchpad/txt/*.md`.

Tags: [HW] = contributor-reported hardware, [offline] = offline test, [emu] = emulation/Unicorn, [static] = static analysis (theirs or mine, stated), [hyp] = hypothesis.

De facto maintainers (by who merges): ehartford (19 of last 60 merges), JoshyDo (16), morebrackets (25). None of them has posted a merge decision on #332/#358/#411/#545.

---

## 1. Per PR / issue

### #332 Enable GP107 CUDA runtime and automatic boost (mstsirkin). OPEN, not draft, MERGEABLE, no approval, no CI checks listed
- Changes: 21 commits. Pascal USERD pool, PTOP, RAMFC for GP107; signed GP107 GR firmware (FECS/GPCCS via SEC2 ACR, golden context); compute preemption; signed-PMU CUDA boost using ACPI `_ROM`; many teardown/PCI-loss hardening commits. Head `9cae9f97` (rebased on master 2026-12-04 04:28).
- Hardware: Quadro P2000 Mobile `10de:1cba`. 12 CUDA clock runs return 42, 1177–1178 MHz vs stock 1179.4 MHz; teardown + stock rebind OK [HW] (PR body; https://github.com/nvdriver/nvdriver/pull/332#issuecomment-7401256774). 1,454 workspace tests, emulated PCI runs [offline]. "PCI faults were not injected on the physical card."
- Successors: #358 (GP104/GP106), #545 (GP102 + #358 replay), dcr000 GP100 branches.
- Third-party HW on this branch:
  - festeraeb: GTX 1070 works (via #358); "P106-100 (`10de:1c07`) gets through ACR and FECS, then GR never goes idle after the first GO_IDLE bundle." [HW] https://github.com/nvdriver/nvdriver/pull/332#issuecomment-7360844249
  - JoelLinn: 332@18343fea cherry-picks onto master; GTX 1070 CUDA OK with #358 ported; un-POSTed card → `-19` with no note [HW] https://github.com/nvdriver/nvdriver/pull/332#issuecomment-7396587160 (mstsirkin added note `4c470026` in `fd7843b0`/`6e470e11`, and sm_61 clock probe in `30d70fea`).
  - mcanteri: GTX 1050 Mobile `10de:1c8d` (3D controller, no display) on `18343fe`: `cuCtxCreate` hangs; runlist 0 PENDING (`4c4700de 00000000`, `4c4700df 00100008`) [HW] https://github.com/nvdriver/nvdriver/pull/332#issuecomment-7418770399 — unanswered.
  - randomchaos7800-hub: shared-Pascal bugs found on GP102 on top of 9cae9f97: (a) CILP preemption with no CILP buffer hangs overlapping CUDA processes (`FECS_CTXSW_STATUS_1 = 0x342`), fix `fcfd7944`; (b) `userd_block_available` gets a PID but C side compares owner pointer [static]; (c) first unbind after cold boot trips WPR equality check `4c47003f 00000001` (GP102, maybe GP102-only) [HW] https://github.com/nvdriver/nvdriver/pull/332#issuecomment-7420476737 — not yet answered by mstsirkin.
- Maintainer: ehartford "clearly our primary Pascal runtime candidate"; asked to rebase, trim `nv_rs_gp107_*_probe` params + `gp107_pmu_probe.rs`, split into 2–3 PRs, rerun validate_all https://github.com/nvdriver/nvdriver/pull/332#issuecomment-7353538119. morebrackets nudged re 41 unresolved threads https://github.com/nvdriver/nvdriver/pull/332#issuecomment-7363683525.

### #358 Extend the Pascal CUDA runtime to GP104 and GP106 (festeraeb). OPEN draft, conflicting
- Changes (one commit 38e29d9): accept GP104/GP106, firmware dir `nvidia/gp104|gp106`, per-chip GR table (Nouveau values) + GPC/TPC/PPC topology read from chip, larger scratch (GP104 main ctx 0xb8b00), ack FECS host interrupt "seen on P106-100", `GR_GET_TPC_MASK` past active GPCs → OK+0 (not REA-checked), boost kept GP107-only.
- HW: GTX 1070 `10de:1b81` CUDA works at boot clocks (triad 18.3 vs 207.8 GB/s) [HW]. "**Not working yet:** P106-100 (`10de:1c07`). Secure boot and FECS come up. After the first GO_IDLE bundle, both GPCs stay busy, so the golden context never saves." [HW] https://github.com/nvdriver/nvdriver/pull/358
- Stock RM replies on GP106 (P106-100) under stock 580.178.04 [HW]: CE_GET_ALL_CAPS present 0x0f, CE0..3 `0x03e3 0x03e3 0x03e0 0x03e0` (= P2000 table); `GET_ENGINES_V2` (0x20800170) GP106 = `1 9 a b c 22 26` (no 0x13, 0x1b; P2000 list differs); `0x2080012f` → 0x56 https://github.com/nvdriver/nvdriver/pull/358#issuecomment-7362497258
- Scottcjn offline review [static]: global `CHIP_DIR` race across GPUs; P2000 RM facts (`GP107GL-A` short name, P2000 engine list) leak to GP104/GP106/non-P2000 GP107; gp107_gr rewrite has no host tests; computed 10-TPC GP106 golden = 0x22ac00. Says "I have GTX 1060 cards and will post a GP106 result separately" — no such result found yet. https://github.com/nvdriver/nvdriver/pull/358#issuecomment-7387937104
- JoelLinn ported 38e29d9 onto #332 (`e6d7a2f3`), second GTX 1070 (Gigabyte 1458:3703) CUDA + cuBLAS OK [HW]; kept P2000 RM replies keyed to 0x1cba deliberately https://github.com/nvdriver/nvdriver/pull/358#issuecomment-7396543921
- yossigorbov ran #358 on Quadro P2200 (GP106): no bring-up notes at all, nvidia-smi "No devices were found" [HW] https://github.com/nvdriver/nvdriver/pull/456#issuecomment-7393417189
- randomchaos7800-hub: restacking GP102 directly on #332, carrying 38e29d9f with festeraeb as author; offers festeraeb to take it back https://github.com/nvdriver/nvdriver/pull/358#issuecomment-7419644887. festeraeb has not replied.

### #411 Pascal CUDA runtime on GP102 / GTX 1080 Ti (randomchaos7800-hub). OPEN draft, conflicting (15 files per JoshyDo)
- Changes: 3 commits on #358: GP102 GR sizing, NVDEC VPR scrubber, channel-id preempt at teardown. Sources Nouveau + open-gpu-kernel-modules; "nothing was checked against the original handlers in REA."
- HW: GTX 1080 Ti CUDA, llama.cpp [HW]; gdevenyi second 1080 Ti: sha256 of copies/kernels identical to stock, `cuCtxCreate_v2` ~8.5 s vs 0.17 s stock [HW] https://github.com/nvdriver/nvdriver/pull/411#issuecomment-7380114905
- **GP106 fix (key):** yossigorbov, Quadro P2200 `10de:1c31` (GDDR5X 5 GB, VBIOS 86.06.77.00.03, VFIO guest): before fix golden context hangs on first GO_IDLE bundle (18th record, 0x1e100), `0x40060c` stays 1, transfer -110 after 2 s, notes `0x4c47005b ffffff92`, `0x5e 1`, `0xa6 0x2640=0x90021002`. Cause: PGRAPH_FIFO `0x400500` = 0 at hang; written 0x10001 by NonContextInit, cleared by FECS/GPCCS start (`0x41a130`/`0x409130 = 2`); Nouveau rewrites it after ctxsw boot (mmiotrace of nouveau on same card). Manual write `0x400500=0x10001` on hung card → GR idle <1 ms. Fix: write FIFO_ACCESS at start of `GoldenInit::program`. Second fix: zcull map loop 8 → 4 regs (0x418990..0x41899c raise priv errors `0x128120` addr 0x41899c stat 0x18408223). After: nvidia-smi, CUDA, llama perplexity identical to stock (9.0436 ± 0.30293) [HW]. Still open on GP106: boot clocks (GPC 555 / MEM 877 MHz), `rmmod` refuses "in use" after CUDA. https://github.com/nvdriver/nvdriver/pull/411#issuecomment-7395611155
- JoshyDo (maintainer): rebase or "I'll close it as superseded" https://github.com/nvdriver/nvdriver/pull/411#issuecomment-7380703999. Author: will move GP102 to master in small PRs, keep #411 open as reference https://github.com/nvdriver/nvdriver/pull/411#issuecomment-7380913059; later: runtime now lives on #545, #411 kept open until #545 lands https://github.com/nvdriver/nvdriver/pull/411#issuecomment-7421472923
- greg-a-atkinson: 30-TPC GP102 (P40) overflows `GOLDEN_BUFFER_BYTES` 0x610000 (needs 0x63a400) [static]; fixed by `29e2b102` in #545.
- dcr000 GP100 PMU/clock research posted here (VOLT_LOAD halts PMU unless PMGR func 4 GPIO table sent first, etc.) [HW] — GP100-specific.

### #545 GP102: CUDA runtime on #332 (replaces #411's #358 stack) (randomchaos7800-hub). OPEN draft, created 2026-12-04 19:09
- Changes: 10 commits on #332 `9cae9f97`: `0f175d8c` (festeraeb's #358 replayed: GP104/GP106 generalisation), GP102 accept + GR sizing, VPR scrubber, implicit-TSG preempt test, golden buffer from topology, per-adapter CHIP_DIR (fixes Scottcjn race), topology notes moved to `0x4c4700f0..f5`, GP102 engine list from #371 (580.196.07), `400ea577` admit GP102 **and GP106** to BAR1 USERD runtime (said `cuCtxCreate` failed on both before), `fcfd7944` CILP→CTA fallback.
- Boost/mclk/fan/PCIe for GP102 explicitly not included ("separate follow-ups"). Clocks at boot values on GP102/GP104/GP106.
- HW: EVGA GTX 1080 Ti only (alloc/copy/kernels, cuDNN, llama.cpp, concurrency, unbind ×3) [HW]. "**Not silicon-tested:** GP104, GP106 and GP107 on this head". `GR_GET_TPC_MASK` OK+0 workaround "stock parity is unverified". "No cold POST" (see #488). Evidence: Nouveau v6.8 + stock RM replies; "No NVIDIA binary was disassembled or decompiled."
- Gates claimed: 1468 tests [offline]; validate_all `--offline` 32 pass/4 skip at `3bca772a`.
- Draft → CodeRabbit not run.
- **[static, mine]** #545 does NOT contain yossigorbov's GP106 golden-context fix: in `pr/545:src/nvidia/kernel/gp107_gr.rs` FIFO_ACCESS is written only at the end of `NonContextInit::program` (line 113); sequence in `gp107_firmware.rs:2617-2624` is `graphics.initialize()` → `start_graphics_falcons()` → `verify_context_transfer()`; `GoldenInit::program` (line 194) has no 0x400500 write; zcull loop still `for reg in 0..8u32` (line 448). Same in #332, #411, #530. So on GP106 #545 should still reproduce the GO_IDLE hang reported on P106-100 and P2200 [hyp, consistent with the two HW reports]. dcr000's GP100 branch does carry the fix (item 6 in https://github.com/nvdriver/nvdriver/issues/141#issuecomment-7407978212).
- [static, mine] P2000 RM facts in #545 stay keyed to `0x1cba_10de` (`gpu.rs:2846`), i.e. JoelLinn's approach, not 38e29d9's widening.

### #476 → #483 → #530 (randomchaos7800-hub), OPEN drafts, GP102-only, stacked on #411
- #476: GP102 signed-PMU boost (from closed #425) + GDDR5X MCLK P0 5505 MHz (opt-in `gp10x_mclk_p0=3`), scoped to `10de:1b06`, GDDR5X strap 0, `active_subp0 0x3e`. [HW] one EVGA board + gdevenyi ASUS board. GP104/GP106/GP107 untested.
- #483: read-only hwmon pwm1, opt-in PMU fan curve replayed byte-exact for VBIOS 86.02.39.00.90 only, 1 Hz thermal net. Also found Gen1 PCIe cap → spun off #524.
- #530: GPU Boost 3.0 to 1961 MHz; gdevenyi found fail-closed bug (power read fails `4c470274 0000ffff`, step-down refused `4c47026f 00000056`, held 1873 MHz/1050 mV 15 s) https://github.com/nvdriver/nvdriver/pull/530#issuecomment-7414873495; author fix `f4719d0b` verified only on author's card via fault injection [HW] https://github.com/nvdriver/nvdriver/pull/530#issuecomment-7416157751. Not re-verified by gdevenyi yet.
- All rely on INA3221 / board-specific VBIOS data; none applies to GP106 as-is.

### #524 pcie: retrain pre-GSP links via XP block (randomchaos7800-hub). OPEN (draft per CodeRabbit flow), against master
- XP PL link-speed switch `0x8c040`, auto Gen3 on Pascal by default, restore on teardown. [HW] two GP102 boards (EVGA, ASUS): 2.5GT/s → 8GT/s, H2D 3.3 → 12.8 GB/s. gdevenyi: stock idles at Gen1 and raises under load https://github.com/nvdriver/nvdriver/pull/524#issuecomment-7414215306. Relevant to any GP106 (Gen1-at-idle likely common) [hyp].

### #456 gp106: wire GP106 kernel runtime, ACR/BAR2/SEC2 + gp106-acr.fw (LN-NG). CLOSED unmerged 2026-12-03
- REA-derived GP106 SEC2 ACR execution path (follows #183). All verification offline [offline][emu]. Closed: "continuing GP106 runtime/PMU bring-up locally… will be split into smaller, focused PRs" https://github.com/nvdriver/nvdriver/pull/456#issuecomment-7390884580. No follow-up PRs from LN-NG found.
- HW (yossigorbov, P2200, head 06769fe): notes chip 0x20, stage 1 → 0x10, `4c470009` POST 0x2, `4c47000a` 0x1400 (5120 MiB), `4c47000b` 0x4300; nothing after stage 0x10, no SEC2 launch; nvidia-smi lists card with placeholder facts; CUDA init error; RM errors: `RM_ALLOC class=0x73 0x56`, `0x20810110 0x56`×2, `0x20810111 0x56`, `0x2080014b 0x57`×2, `0x20801357/0x2080852f/0x2080a613/0x208f1105 0x56`, `UVM 0x4b rmStatus=0x10006`, `UVM 0x25 rmStatus=0x12`; `rmmod` refused refcount 2, guest reboot needed. GDDR5X data: P2200 reads `FBIO_BROADCAST[3:0]=8`, `CONFIG3 0x2200194a`, `CONFIG4 0xd3618032`; enabling GP106 in `gddr5x_timings.rs` would loosen it [HW] https://github.com/nvdriver/nvdriver/pull/456#issuecomment-7393417189

### #183 gp106: REA core memory, BAR2, WPR, SEC2 modules (LN-NG). MERGED 2026-12-02 by ehartford
- `nv-rs-core` only: `vram::read_usable_bytes` (0x100ce0), GP106 region table/placement, BAR2 without flush pointer, chip-key dispatch `(0x13,6,0,0) => 0x20`, GP106 ACR/WPR image, SEC2 HS bootstrap. [static] REA of 580.178.04 + [emu] Unicorn oracles, "no physical GP106 hardware executed". #454 (merged) added `gp106_oracles` optional step to validate_all.

### #453 Pascal bring-up follow-up (Selten23). OPEN
- P100/P104 experimental code (opt-in devinit, GP104 SEC2, PRAMIN, USERD pool). [HW] P100 + P104-100 in VFIO: `cuDevicePrimaryCtxRetain` 801, `RM_ALLOC 0xc06f = 0x56`; warm P100: hang in `MC_SERVICE_INTERRUPTS` polling. Its DEVINIT parser/sequencer/PMU PIO backend reused by dcr000's GP100 cold POST. dcr000: `0x2350+8*rl` is not a runlist status register on P100; real pending bit is `0x2284+8*rl` bit 20 [HW] https://github.com/nvdriver/nvdriver/pull/453#issuecomment-7406750313. Parallel/alternative to #332 for Pascal; not GP106.

### #433 gp10x NVDEC VPR scrubber (randomchaos7800-hub). OPEN, against master; CodeRabbit threads resolved
- GP102..GP108 gate; no-op unless VPR_INFO idx2 bit4 set. [HW] GP102 locked case (author) and clear case (gdevenyi). Included in #545 as `b2e9681d`.

### #286 (MERGED) CE topology / CE_GET_ALL_CAPS for Maxwell/Pascal. dcr000: GP100 reply wrong vs stock [HW]. GP106 stock reply later measured on P106-100 = master's P2000/GP10x table (see #358).
### #432 (MERGED) `0xc0b5` PASCAL_DMA_COPY_A + PTOP CE routing on GP102..GP108.
### #479 rmapi `0x2080012f` → NOT_SUPPORTED when VBIOS ECC gate clear (Scottcjn). OPEN; [static] REA of `_nv031075rm` with objdump excerpts; [HW] gdevenyi GP102. Stock P106-100 also returns 0x56 for 0x2080012f (#358 comment), so relevant to GP106.
### #482 bench: validate copy destinations (ThingsCouldGetDicey). OPEN, tooling only.
### #506 NixOS tooling portability (bismigel). OPEN, no comments/reviews.
### #513 rmmod refcnt leak (#491), modeset RM ops (#466) (morebrackets). OPEN. Relevant: P2200 and 1080 Ti saw `rmmod` "in use" after CUDA.
### #515 DRM DMA-BUF export (morebrackets). OPEN.
### #541 nvidia-drm build on kernels with `drm_atomic_commit` rename (gdevenyi). OPEN. Master 5879d3b3 does not build `nvidia_rs_drm.c` on 7.2.15/7.3 without it (#533, #542); others build with `CONFIG_DRM=`.
### #113 NixOS flake (nouritsu). OPEN; 3 unresolved threads (module.nix:104/106/156). No driver code.

### Issue #57 Field report (gloom1984). OPEN
- GP106 here is **CMP P106-090 `10de:1c09`**, not GTX 1060. Astra 1.8 kernel 6.6.28, manual insmod `bringup=3`: `4c470001 00000020`, `4c470002 1`, `4c470003 00087000`, `4c470004 badf1201` (NOTE_LEGACY_FECS_SZ sentinel), `4c470002 2`; with `runtime_engines=1` stage 3, OPEN_OK, rmmod clean [HW]. This is the old master "legacy stage" (no ACR/FECS run, no CUDA). No maintainer answer on `badf1201`. Nouveau unbind from live GP106 wedged card until reboot (6.6 kernel). Not a CUDA result.

### Issue #488 Pascal: runtime cannot start on un-POSTed GPU (JoelLinn). OPEN
- GTX 1070 on coreboot: `0x100ce0 = 0`, `0x2240c = 0` → `try_gp107_signed_runtime()` returns `-19`, `cuInit` 101 [HW]. Cold POST exists only for GV100 (`devinit_bringup::cold_post_if_needed` reachable only from `run_pre_init`) [static]. Workaround: let stock POST first. dcr000 has opt-in GP100 cold POST (`gp100_cold_post=1`, branch `gp100-cold`, uses #453 DEVINIT parser), claims parser/sequencer should carry to GP104 [HW for GP100; hyp for others] https://github.com/nvdriver/nvdriver/issues/488#issuecomment-7413374544. No maintainer reply.

### Issue #489 `driver_version=auto` → 620.73.04 on pre-GSP → cuInit 803 (JoelLinn). OPEN
- Workaround `driver_version=580.178.04` [HW GP104]; Scottcjn confirms on GV100 [HW]. No fix PR found.

---

## 2. Unresolved review findings

### #332 (head 9cae9f97)
- Last completed CodeRabbit review is on `fd7843b0` (2026-12-04 00:49). After the 04:28 rebase, "@coderabbitai full review" (04:37) has no completed review on `9cae9f97` in the reviews list → head not reviewed. AGENTS.md §3 gate not met.
- 8 unresolved threads, all outdated (code moved), never resolved/replied:
  - Failed lock reacquire skips PMU/clock cleanup https://github.com/nvdriver/nvdriver/pull/332#discussion_r4774475052
  - Do not re-enable channels UVM stopped https://github.com/nvdriver/nvdriver/pull/332#discussion_r4774475166
  - System-wide atomics report enabled while managed pages atomic-capable https://github.com/nvdriver/nvdriver/pull/332#discussion_r4774475205
  - Keep PMU session when clock restore fails https://github.com/nvdriver/nvdriver/pull/332#discussion_r4774687357
  - Debugger mask not applied to exception routing https://github.com/nvdriver/nvdriver/pull/332#discussion_r4774687442
  - Keep caller USERD backing reserved https://github.com/nvdriver/nvdriver/pull/332#discussion_r4774687458
  - Device-parented channels free instance before work stops https://github.com/nvdriver/nvdriver/pull/332#discussion_r4774979707
  - Removal blocks without timeout after runtime stop timeout https://github.com/nvdriver/nvdriver/pull/332#discussion_r4790281291 (PR body itself says this "remains open")
  Outdated ≠ fixed; nobody marked them addressed.
- Outside-diff finding in the fd7843b0 review: `rmapi_engine.rs:4464` enable path uses unchecked `self.wr32(reg, cur | 0x400)`, returns OK on PCI write failure. [static, mine] Still present at `pr/332:src/nvidia/kernel/rmapi_engine.rs:4464`.
- fd7843b0 review inline items on `gpu_owner.c:1030` (lost-GPU suspend with DMA fence) and `pci_driver.c:395` (frozen PCI I/O) — author claims addressed by `6d17ac29`, `9cae9f97`; not re-reviewed.
- Human items not answered: mcanteri GTX 1050M runlist-pending hang (7418770399); randomchaos CILP hang + USERD PID/owner mismatch + WPR quarantine (7420476737).

### #545 / #358 / #411 / #476 / #483 / #530
- All drafts → no CodeRabbit review at all (0 inline threads). Only human review: Scottcjn's #358 offline review (CHIP_DIR race fixed in #545 `2dce9a69`; P2000 facts leak avoided in #545; `GR_GET_TPC_MASK` not REA-checked — still open; gp107_gr has no host tests — still open as far as stated).
- #530: gdevenyi's fail-closed bug, fix `f4719d0b` claimed, not independently re-verified.
- #476: refusal-after-voltage-raise bug fixed per author (`40a7f47..3e7121e`); gdevenyi notes out-of-scope refusal / latch / teardown last-resort paths not exercised on HW https://github.com/nvdriver/nvdriver/pull/476#issuecomment-7395056298.

### #524 (head d370814e, reviewed by CodeRabbit on d370814e)
- Latest review lists 4 actionable items (no-touch setting vetoes rollback; unbind discards saved XP/upstream values without final restore; retirement clears GDDR5X recovery baseline; diagnostic open admission race vs runtime start). 2 non-outdated unresolved threads: GSP rollback when TLS readback fails https://github.com/nvdriver/nvdriver/pull/524#discussion_r4798466659 ; restore bridge TLS before setter failure returns https://github.com/nvdriver/nvdriver/pull/524#discussion_r4798466677 ; plus outdated Gen6 decode https://github.com/nvdriver/nvdriver/pull/524#discussion_r4798466645 (author says fixed in d370814e).

### #456 (closed; head 06769fe3)
- 17 unresolved threads, 9 not outdated, incl. Major: aperture handoff reported when kernel helper is a stub (pci_adapter.c:332) https://github.com/nvdriver/nvdriver/pull/456#discussion_r4790776600 ; retire retained GP106 resources on device removal https://github.com/nvdriver/nvdriver/pull/456#discussion_r4790776635 ; unfinished SEC2 run blocks after power transition https://github.com/nvdriver/nvdriver/pull/456#discussion_r4790776649 ; track SEC2 stop obligation before VM publication https://github.com/nvdriver/nvdriver/pull/456#discussion_r4790776657 ; resumed GP106 worker reports ready without restoring WPR https://github.com/nvdriver/nvdriver/pull/456#discussion_r4789706078 ; Minor: preserve GP106 PCIe link-speed override (adapter_start.rs:1722) https://github.com/nvdriver/nvdriver/pull/456#discussion_r4790776623 ; BAR2 retire while SEC2 disable pending; two fixture test items.

### #183 (merged with open items)
- 4 non-outdated unresolved Minor threads: native success vs early Rust error (bar2_setup_tests.rs:1070) https://github.com/nvdriver/nvdriver/pull/183#discussion_r4764844654 ; single-area GP106 checks can validate outdated ACR firmware (tools/gp106/check.sh:66) https://github.com/nvdriver/nvdriver/pull/183#discussion_r4764844661 ; PTE policy comparison skipped / python interpreter (reports/gp106-core-validation.md:23,32) — partly addressed later by #454.

### #453 (head 65d5453c; last review on 94e50702)
- 8 unresolved (4 not outdated): retain PRAMIN selector fault on SEC2 failure (gp104_sec2.rs:397); legacy Devinit replay on a board a failed attempt left running (pascal_devinit.rs:221) https://github.com/nvdriver/nvdriver/pull/453#discussion_r4797276856 ; reserve fixed USERD span in RM video allocator (rmapi_engine.rs:994); PRAMIN PTE store errors dropped (rmapi_engine.rs:1361). Latest review adds: USERD base-vs-full-range below arena floor; `unmap_rm_default_vram` unchecked PTE clear (rmapi_engine.rs:1517).

### #479 — latest review: "Preserve the documented Greptile fallback", "Preserve the simulation exceptions in the gate check" (threads marked resolved). #433, #286 — no unresolved threads. #113 — 3 unresolved (see above).

---

## 3. Everything known about GP106

| Card | PCI ID | Memory | Reporter / thread | Tree | Furthest point | Failure |
|---|---|---|---|---|---|---|
| CMP P106-090 | 10de:1c09 | GDDR5 [hyp: mining SKU] | gloom1984 #57 | old master (2026-12-01) legacy stages | stage 3 / OPEN_OK (no FECS, no CUDA attempted) | `4c470004 badf1201` FECS size sentinel |
| P106-100 | 10de:1c07 | GDDR5 [hyp] | festeraeb #358, #332 | #332 + 38e29d9 | ACR + FECS up | "After the first GO_IDLE bundle, both GPCs stay busy, so the golden context never saves" |
| Quadro P2200 | 10de:1c31 | GDDR5X 5 GB | yossigorbov #81 | master a7b1cad (2026-12-02) | legacy stage 3 (ACR HS ran, `4c470004 00180000`) | nvidia-smi "No devices were found", `RM_CONTROL 0x205/0x216 status=0x1f` |
| Quadro P2200 | 10de:1c31 | GDDR5X | yossigorbov #456 | #456 06769fe | stage 0x10 (memory ownership); no SEC2 | CUDA init error; RM errors listed in §1; rmmod refcount 2 |
| Quadro P2200 | 10de:1c31 | GDDR5X | yossigorbov #456 | #358 38e29d9 | no notes at all | nvidia-smi "No devices were found" |
| Quadro P2200 | 10de:1c31 | GDDR5X | yossigorbov #411 | #411 da62fb6 | ACR/SEC2, FECS, GPCCS boot | golden ctx hang at first GO_IDLE (record 18, 0x1e100); `0x40060c`=1; -110 after 2 s; notes `0x4c47005b ffffff92`, `0x5e 1`, `0xa6 0x2640=0x90021002` |
| Quadro P2200 | 10de:1c31 | GDDR5X | yossigorbov #411 | #411 da62fb6 + 6-line fix | **CUDA works**, llama perplexity = stock | boot clocks (GPC 555 / MEM 877), triad 11.2 GB/s (stock 171.8), H2D 1.59 (VFIO guest); rmmod refuses "in use" |

- No GTX 1060 (1c02/1c03/1c06) hardware result exists anywhere in the repo's issues/PRs. Scottcjn owns GTX 1060s and promised a GP106 result (#358, #381) — not posted as of this snapshot. Searches for `1c03`, `1c02`, `1060` found no 1060 field reports (only product-table/generic hits).
- Root cause of GO_IDLE hang (P2200, [HW]): `0x400500` (PGRAPH_FIFO access) cleared by FECS/GPCCS start, never re-enabled before sw_ctx/bundles. Fix: re-write `0x400500 = 0x10001` at start of `GoldenInit::program`; plus zcull 4 regs not 8. Source: Nouveau mmiotrace comparison, not REA of 580 [static/HW]. It matches the P106-100 symptom ("GPCs stay busy after first GO_IDLE") [hyp that it is the same cause].
- Fix status: not in #332, #358, #411, #476, #483, #530, #545 [static, mine]; present in dcr000's GP100 branch `gp100-runtime`/`gp100-next` (not a PR). No upstream PR carries it.
- Other GP106-relevant open items:
  - Boost/clock: signed-PMU boost is GP107-only (#332) / GP102 in #476; GP106 runs at boot clocks everywhere.
  - Memory type: GTX 1060 6GB is GDDR5 [general knowledge]; `gddr5x_timings.rs` (#202 merged) excludes GP106; P2200 is GDDR5X — don't enable GP106 there without per-board data (#456 comment).
  - RM facts: stock GP106 (P106-100) `GET_ENGINES_V2 = 1 9 a b c 22 26`; CE caps = P2000 table; `0x2080012f` → 0x56 (#479 addresses generically).
  - Cold POST: none for Pascal except dcr000 GP100 opt-in (#488). A GTX 1060 as boot VGA under normal UEFI/BIOS will be POSTed by firmware [hyp]; as secondary on some hosts it will not.
  - `driver_version=580.178.04` must be set explicitly (#489).
  - PCIe Gen1 at idle → #524.
  - rmmod refcount leak after CUDA (P2200, #491/#513).
  - Placeholder telemetry: hwmon `mem_clock_mhz=877` (V100 value) on Pascal; nvidia-smi name "NVIDIA Pascal GP10x", VBIOS 88.00.43.00.03 placeholder (#81, #456).
- REA-derived GP106 code (#183 merged, #456 closed) covers the SEC2 ACR path from the 580 binary; the CUDA-capable path in #332/#545 instead uses linux-firmware signed images (`nvidia/gp106/{acr,gr,sec2,nvdec}`) and Nouveau-derived GR tables. The two GP106 tracks are not integrated.

---

## 4. Maintainer statements / canonical stack

- ehartford: #332 "clearly our primary Pascal runtime candidate" (2026-12-02) https://github.com/nvdriver/nvdriver/pull/332#issuecomment-7353538119. No later maintainer statement on #332 merge timing.
- JoshyDo on #411/#425: rebase or close as superseded https://github.com/nvdriver/nvdriver/pull/411#issuecomment-7380703999 , https://github.com/nvdriver/nvdriver/pull/425#issuecomment-7380703334
- No maintainer comment on #358, #545, #476, #483, #530, #524, #488, #489, #57 (GP106 part).
- Contributor plan (randomchaos7800-hub, not a maintainer): canonical GP102 base is now #545 on #332; #411 kept as reference then closed; #358's commit carried in #545 unless festeraeb wants it back. mclk/fan/boost3 (#476/#483/#530) and PCIe (#524) are "separate follow-ups"; no statement yet that #476/#483/#530 will be rebased onto #545 — #545 body says "Memory clock, fan, PCIe and boost for GP102 are separate follow-ups." #524 is already against master.
- dcr000 asked ehartford/mstsirkin how to deliver GP100 (stack on #332 once it lands?) https://github.com/nvdriver/nvdriver/issues/141#issuecomment-7407978212 — unanswered.
- Net: canonical Pascal baseline by consensus = #332 (+ #545 for GP102/GP104/GP106 generalisation). Nothing is merged; #332 head not CodeRabbit-reviewed.

---

## 5. Relevant items not in the given list

- #81 (OPEN) GP102 field report; contains yossigorbov's first P2200 (GP106) report https://github.com/nvdriver/nvdriver/issues/81#issuecomment-7359589296
- #141 (OPEN) P100 field report; dcr000 GP100 CUDA branch on #411 stack incl. `0x400500` fix; runlist pending register analysis https://github.com/nvdriver/nvdriver/issues/141#issuecomment-7407978212
- #454 (MERGED 2026-12-03) `gp106_oracles` optional step in validate_all.
- #425 (CLOSED) GP102 boost; cites nvgpu `gp106` fuse/bios headers; "GP104/GP106 stay at boot clocks until verified on hardware".
- #381 (OPEN) ehartford systematic port plan; Scottcjn offers per-chip `0x800292` class-list oracle using GTX 1080 / GTX 1060 transcripts https://github.com/nvdriver/nvdriver/issues/381#issuecomment-7391136220
- #371 (OPEN) GP102 RM control replies vs stock (gdevenyi) — template for GP106 recording.
- #406 (OPEN) Tesla P40 801 report.
- #172 (OPEN) / #196 (MERGED) headless mining-card 3D/PRIME class mapping incl. P106-100.
- #168 (CLOSED via #199 merged) PCIe gen override; P106 listed; #524 supersedes for Pascal.
- #202 (MERGED) opt-in GDDR5X timing controller GP102/GP104 (GP106 excluded).
- #491 (OPEN) rmmod refs after CUDA; #528 (OPEN) drm/modeset ref leak; #513 fixes #491.
- #533 / #542 (OPEN) master build failure on 7.2.15/7.3 in `nvidia_rs_drm.c`; fix #541.
- #428 (OPEN) "Recover the shared PMU transport after RPC timeouts" (CodeRabbit-opened follow-up).
- #345 (OPEN) GTX 1050 Ti / GP107 `0x800292 → 0x56` on v0.2.0.
- dcr000 branches (not PRs): `gp100-runtime`, `gp100-next`, `gp100-cold`, `gp100-all`, `gp100-pmu` on github.com/dcr000/nvdriver. JoelLinn port of #358 onto #332 (`e6d7a2f3`, local, not pushed as PR).
- Nothing newer than #545 (19:09) that touches Pascal; #546 (eGPU hotplug) is unrelated.
