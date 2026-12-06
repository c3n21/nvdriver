# GP106 orchestration state

The persistent state of the multi-worker development loop. Status and roadmap: [README.md](README.md). Hardware runs: [hw-log.md](hw-log.md).
Update this file at every checkpoint.

## Execution mode

`DELEGATING` (again since 2026-12-05 22:35): the orchestrator (Claude) does planning, review, validation, integration and hardware runs. External workers run through Orca (`$ORCA_CLI_COMMAND orchestration worker-start --environment local --agent <id>`).

## Workers

| Worker | Orca agent id | Availability | Notes |
|---|---|---|---|
| Antigravity (Hydrogen) | `antigravity` | UNAVAILABLE 2026-12-06 00:57 ('Individual quota reached', resets ~03:51). T-M9D not started (worktree gp106-m9d-wiring clean); retry task_319af85074cc after the reset | CLI at /etc/profiles/per-user/zhifan/bin/antigravity; hits an 'Individual quota reached' limit (~40 min reset seen 17:49) |
| pi (ChatGPT Plus) | `pi` | UNAVAILABLE since 2026-12-06 ~00:00 (Codex usage limit; user: resets ~03:30). T-M7B queued for it (worktree gp106-m7b-mclk-builder). Dispatch ctx_d463a6853861 stopped, worktree kept | CLI at /etc/profiles/per-user/zhifan/bin/pi; ChatGPT Plus limit hit 14:27 (~4 h reset) |
| Claude (orchestrator) | — | AVAILABLE (17:39: new 5 h window, 4 % used, resets 22:30; weekly 61 %) | 2026-12-05 14:47: 5 h window 63 % used (resets 17:30 Europe/Rome), weekly 56 % (resets Mon 23:59). Remaining quota is reserved for review, validation and hardware runs. In-session Claude subagents hit the 5 h limit twice on 2026-12-05 (resumed with SendMessage after reset) |

Rules: do not re-dispatch to a worker that is RATE_LIMITED or QUOTA_EXHAUSTED before its reset time. When both external workers are unavailable, switch to SELF_EXECUTION and keep working.

## Worker performance log

| Date | Task | Worker | Category | Outcome | Review effort / defects |
|---|---|---|---|---|---|
| 12-04 | Upstream PR/issue research | Claude subagent | research | done | low |
| 12-04 | GP106 source inventory | Claude subagent | research | done | low |
| 12-04 | GP102 power-stack analysis + cherry-pick trial | Claude subagent | research | done | low |
| 12-04 | Golden-context REA (GR HAL under Unicorn) | Claude subagent | REA | done | low; findings spot-checked in the disassembly |
| 12-04 | M2 name + FB info | Claude subagent | REA + impl | done (1 rate-limit resume) | medium; subsystem-id argument order checked |
| 12-04 | M2 SM order / GR caps / CE caps | Claude subagent | REA + impl | done (1 rate-limit resume) | medium; merge conflict fixed by hand; hardware exposed a first-open overwrite bug the orchestrator fixed |
| 12-05 | M2b engine list / heap analysis | Claude subagent | REA + impl | done | low |
| 12-05 | M3 PCIe XP link REA + impl | Claude subagent | REA + impl | done, 2nd round needed | medium; first hardware run refused (GV100-only inputs), worker fixed it |
| 12-05 | M4 GP106 PMU firmware + opt-in boot | Claude subagent | REA + impl | done | low; the lab firmware path (NixOS) was fixed by the orchestrator |
| 12-05 | M5 VBIOS PROM + temperature | Claude subagent | REA + impl | done (1 rate-limit resume) | medium; image limit of 4 was too small on hardware; orchestrator rewrote it as a streamed walk |
| 12-05 | T-M5B2 PMGR constructors + rich status | pi | REA | stopped at the gate again; reproduced stock a612 masks and a613 channel records under Unicorn (e872270e) | low |
| 12-05 | T-M5B board power REA (+ Unicorn oracle) | pi | REA | stopped correctly at the REA gate (no guessed PMU commands); evidence merged (d58c328b) | low; oracle reproduced locally; the reasoning (stock reply rules out the compact serializer) is sound |
| 12-05 | T-M2F WPR teardown fix | antigravity (no-long-commands) | REA + impl | works on hardware first try (rmmod rc 0, both paths) | low: validated clean first pass |
| 12-05 | T-M7A MCLK REA | pi | REA | partial, gate correctly not met | low |
| 12-05 | T-M2I offline control replies | antigravity (no-long-commands) | REA + impl | 5 replies fixed; 2 test bugs (missing import; control sent to the subdevice instead of a 0x208f object) fixed by the orchestrator | medium |
| 12-05 | T-M2J live controls | antigravity (no-long-commands) | REA + impl | PCIe + timer correct; passthru approximated first, exact on the 2nd round (Hyper-V condition verified); C did not compile on 7.3 (cpuid), test mock used non-existent Engine methods: fixed by the orchestrator | high: 2 rounds + 2 build fixes |
| 12-06 | T-M2L2 short-name implementation | antigravity (no-long-commands) | impl | oracle/generator correct; did not compile or pass the gate (5 fixes by the orchestrator, incl. a stack overrun from a by-value Option field) | high |
| 12-06 | T-M9C display topology | antigravity | REA + impl | oracle correct; Rust matched only pre-normalised synthetic inputs, failed on the real board (orchestrator ran the ignored board test); std/clippy fixes | high: claimed board parity that the Rust did not have |
| 12-06 | T-M9B display DCB slice | pi (limit) -> antigravity | REA + impl | antigravity continued pi's draft cleanly; built and passed the gate first time | low |
| 12-05 | T-TRA mmiotrace analyser | pi | tool | done in 1 pass, tests green; asked a scoped design question first | low |
| 12-05 | T-M2K GR ctx-buffer REA | pi | REA | partial; gate correctly not met; Unicorn reproduction of our value | low |
| 12-05 | T-M2H interrupt latency REA | pi | REA | done, careful; gate correctly not met offline | low |
| 12-05 | T-M9A display REA | antigravity | REA | done in 1 pass; 4 addresses spot-checked against the disassembly, correct | low |
| 12-05 | T-M2G heap layout REA + plan | pi | REA | report only, gate correctly not met; Unicorn cases show the split is ambiguous offline | low |
| 12-05 | T-M5B3 PMGR load parity REA | pi | REA | gate not met (3rd round); a613 fully replayed; evidence merged; task parked | low |
| 12-05 | T-M2E rmmod root cause + #513 review | antigravity | analysis | done, correct (orchestrator confirmed 4c47003f/4c4701bf in 3 runs) | low |
| 12-05 | T-M2D clock reporting + CUDA-path diffs | antigravity (no-long-commands) + orchestrator | REA + impl | merged 48d26906; on hardware mem clock = stock, core 1708.5 (VP boost), cuda_basic divergences 14 -> 8 | medium: test helpers/sizes and 1 type error fixed by the orchestrator; kernel build and gate passed first time |
| 12-05 | T-M6B2 GP106 core-clock boost | antigravity (no-long-commands) + orchestrator validation/hardware | REA + impl | WORKS on hardware after 5 hardware rounds (e9d79f1c + orchestrator 1d9d1df1); fp32 3723 GFLOPS | high but productive: compile errors, GP107 domain indices, minimum_uv, GP107 lock precondition, missing fallback, PERF_BOOST GP107-only gate (found and fixed by orchestrator) |
| 12-05 | T-M2C class list / ECC / 0x2080014b | antigravity (no-long-commands) + orchestrator validation | REA + impl | merged (9d1bc019); class list + ECC equal stock on hardware; 0x2080014b still differs | high: grew the control dispatcher frame to 1112 B (gate fail), 3 tests with a broken setup, 2 clippy items. All fixed by the orchestrator |
| 12-05 | T-M6B1 GP106 clock/perf parsers | antigravity | REA + impl | parsers correct (board-image test passed); stopped twice mid-validation; worker stopped, finished in-house | medium: 5 broken unit tests (BIT at offset 0), 1 wrong expected status, 1 clippy item fixed by the orchestrator |
| 12-05 | T-M6A GP106 perf/clock REA (report + Unicorn HAL diff) | antigravity | REA analysis | done in 1 pass, merged (cdbca13b) | low; two key addresses/layouts spot-checked against the disassembly (_nv050280rm/_nv050319rm addresses, VOLT_SET_VOLTAGE cmd 5 size 0xd8), both correct |

## Decisions

- 2026-12-05 board power: no "monitor-only" PMGR subset (580 never sends one, and its safety could only be argued from missing evidence). Replicate stock's complete PMGR load with the board's VBIOS policy limits (180 W default) and handle PMU events fail-safe.

## Routing lessons

- Session-only CronCreate reminders fire only while the orchestrator session is idle; the 18:33/18:37 resumes on 2026-12-05 never fired, and both workers sat idle until 22:30. Check worker state at every wake-up rather than relying on reminders.
- A pi dispatch whose last turn failed on a rate limit does not take `send` messages ("delivery waits until a person continues the chat"). worker-stop it (the worktree is kept), then `worker-start --task <task> --retry-of <dispatch> --worktree path:<worktree>`, then send the resume note to the new dispatch.

- antigravity: strong at REA analysis and producing a large code change in one pass. It twice ended its turn while a long-running build or test was still running (T-M6B1), and it never ran its own new unit tests, so 5 of them were broken: hand-built BIT headers at offset 0, which is the not-found sentinel. For tasks that end in long validation, either tell it to finish validation in the foreground before reporting, or plan to validate in-house.
- antigravity, no-long-commands mode (writes code/tests/report, orchestrator runs every build): works, but its code is not compiled when it reports, so expect gate/test fixes (T-M2C needed 4, T-M2I 2, T-M2J 2). It invents trait methods in test mocks: tell it to base mocks on channel::NoEngine. It may present a simplification as derived (T-M2J passthru): spot-check every claimed derivation against the disassembly. Its oracle results can be right while its Rust is not (T-M9C): always run the Rust against the real input (ignored board tests) before accepting a parity claim.
- pi: careful REA. It stops at the evidence gate instead of guessing (T-M5B). Asks scoped design/permission questions before starting (answer them: it waits).
- Handoff after a provider limit works: worker-stop the failed dispatch, then `worker-start --task <task> --retry-of <dispatch> --agent <other> --worktree path:<same worktree>`, then a send telling the new agent to continue the uncommitted work (T-M9B).
- Generated *_vectors.rs must carry #[rustfmt::skip] on their tables (or be emitted rustfmt-clean); otherwise `cargo fmt` rewrites them and the generator --check fails. Never run `cargo fmt --all` over a tree with a fresh generator output without checking.
- Unicorn tools find the 580 object through NV_KERNEL_O_BINARY (tools/rmapi_binary_emulator.py) or NV_RS_580_BINARY (tools/gp106 power oracles); validate_all's gp106_oracles step SKIPs on this machine unless NV_RS_580_BINARY is set.

## Active tasks

| Id | Objective | Worker | Branch / worktree | Status |
|---|---|---|---|---|
| T-M5B3 | PARKED after 3 offline rounds (evidence merged 24a7e41f: a613 fully replayed, groups serialized with 80/180/200 W, PMGR event 0 mutates a policy limit). Missing: stock's post-boot PMGR wire order, the remaining group initialisation, the firmware cap-enforcement contract. Static REA has stopped converging; the next step needs runtime evidence from stock (e.g. observing stock's PMU command traffic in the VFIO guest), which needs an explicit decision because it means tracing the original driver | pi | — | parked 2026-12-05 |


| T-M2E | DONE: 0x20801702 = CUDA wait loop (timing); rmmod 'in use' = deliberate fail-safe, because the WPR is not torn down at unload (4c47003f=1 in every run); PR #513 rejected with reasons (m2e-rea.md, merged 9790d47d) | antigravity | — | done |
| T-M2F | DONE: WPR teardown at unload fixed (SEC2 kept enabled during ucode_unload; check WPR inactive). rmmod works after CUDA on both paths [HW-own] (merged 8660934a) | antigravity | — | done |
| T-M7A | PARTIAL (evidence merged c1d68f89): stock SEQ path verified; board-instantiated up/down scripts, strap/P0 inputs, timing/MRS/training, interlocks and rollback unresolved offline. Like T-M5B3, needs runtime evidence from stock | pi | — | parked pending the user's tracing decision |
| T-M9A | DONE (report, merged 19b57012): 580 binds EVO v02_08 (DispIpHal 7; 0x9870/0x987d/0x927c/0x917x); nvdriver's modeset only drives NvDisplay (0xc370+) and stubs display on non-GSP GPUs; two NV0073 ids differ from 580 (0x00730107/0108). Next: EVO slice; unknowns need the lab (0x610018 value, SUPERVISOR/VPLL/SOR sequence, DCB port map) and a monitor | antigravity | — | done |
| T-M2I | DONE (merged 624d7b39 + orchestrator test fixes 03b3c5ca): 0x1f0, 0x202, 0x205, 0x208f1105, 0x2080a097 +0x488 now match stock; others blocked or moved to T-M2J/T-M2K (m2i-controls.md) | antigravity | — | done (offline; not yet on hardware) |
| T-M2J | DONE (merged 59f2081d + orchestrator build fixes e0a1d977): 0x20801823 idx 3/6 live LNKCAP, 0x20800406 live CPU/PTIMER pairs, 0x00800289 via 580's 4-entry CPUID signature table (Xen/VMware/Hyper-V/KVM). Gap: GPU+0x4de7 gate not modelled. Offline only so far | antigravity | — | done |
| T-M2L | DONE (report, merged 975da305): short name = HMAC-SHA256-authenticated AES-128-ECB lookup in 580 .rodata tables, keyed by a tag+key the PMU firmware writes to the super-surface at UNIT_INIT (+0x10624/+0x10634; nvdriver's Receipt.build). Not derivable offline; chain spot-checked | antigravity | — | done |
| T-M2L2 | DONE (merged c90c5ac7 + orchestrator gate fixes 1895491f): generator + Unicorn oracle (synthetic keys) + HMAC-SHA256/AES-128 lookup; keys pass from the PMU session to activation via a per-GPU stash cleared after the runtime callback. Needed: test fixes, clippy, memset/memcpy removal, stack (Option field in Gp107RuntimeResources -> 1096 B). Not yet on hardware | antigravity | — | done (offline) |
| T-M2H | DONE (report, merged ef08a08f): the 8 polls come from CUDA's scoped stall-service fallback; nvdriver has no GP106 async completion IRQ owner; the stock trace decides | pi | — | done |
| T-M2K | PARTIAL (report, merged 36178247): 0x20801218 is a sorted descriptor-span estimate incl. shared globals, not per-channel VRAM; stock code reproduces our 0x31f000 from our inputs; stock's GP106 descriptor list unresolved offline (a stock 0x20801219 reply on the same channel would settle it). Low priority: reporting only | pi | — | parked |
| T-TRA | DONE (merged 4870a593): tools/gp106/mmiotrace_analyze.py (phases, pmu, regs, checklist, diff), 8 tests; PMU decoder labels only fully observed DMEM frames, FBQ payloads not attributed | pi | — | done (not yet run on a real trace) |
| T-M9B | DONE (merged 4f819a43): NV0073 0102/0107/0108/0109/0116/0240/0250/0287 handlers and nvkms call sites mapped (4 addresses spot-checked); board DCB = 8 paths / 5 connectors (DVI-D, HDMI-A, 3x DP); PascalEvoDcb query projection + display_dcb_oracle (8 stock cases pass). Started by pi, finished by antigravity after pi's usage limit | pi -> antigravity | — | done (offline) |
| T-M9C | DONE (merged 2f7cb6b9 + 004a33cb): CCB 4.1+ port descriptors (bits 4:0 I2C, 9:5 AUX; `_nv021849rm` 0x24f451->0x24fa20, 0x24f5ae->0x24f9c8); Rust producer matches 580 on the real board (supported 0xff00, ids [0x100,0x4000,0x8000,0x1000,0x2000,0x200,0x400,0x800]) — ignored board test run by the orchestrator. Vectors now #[rustfmt::skip] | antigravity | — | done (offline) |
| T-M9D | Wire topology into GP106 capture + NV0073 routing at first open (gp106_vbios_prom=1) | antigravity | worktree gp106-m9d-wiring | queued: antigravity quota (retry after ~03:51) |
| T-M2G | DONE (report only, merged 8efea895): stock user heap end 0x17b1d0000 on the contiguous branch; internal/reserved split not unique offline (two synthetic Unicorn cases); our signed shadow at 0x178000000 sits inside stock's user heap, so only a single ownership map can fix it. Implementation blocked on board inputs (the m2g lab checklist: mostly visible in the stock mmiotrace) and a capacity proof for dynamic VRAM | pi | — | done |

## Mode

- 2026-12-06 15:20: **orchestrator handed to pi** at the user's request (reports/gp106/ORCHESTRATOR-HANDOFF.md). Workers for pi-orchestrator: antigravity only (no pi, no claude). Claude stops dispatching until the user wakes it.

- 2026-12-06 15:05: wake-ups armed (session background timers, each < 2 h): ~15:35 antigravity reset -> dispatch T-M7B resume + T-M5F, T-M2O next; pi (ChatGPT Plus) reset ~18:10 per the user -> two chained legs; if T-M5G (ctx_4811b6824a00) stopped on the limit, resume it in worktree gp106-m5g-instrument with --retry-of. Timers die with the session; a new session must re-check worker state first.

- 2026-12-06 ~14:35: merged T-M7C (c89035a4) and T-M5D (power fallback + combined session). antigravity (new account) quota reached again, reset ~15:30: T-M7B round 4 (task_f45518fb0252, worktree gp106-m7b-builder-2) and T-M2O (task_2dc0a9bb7bd5, worktree gp106-m2o-controls) stopped; resume both after the reset. pi free.

- 2026-12-06: user switched the Antigravity account. antigravity: T-M7C resumed (ctx_b0e210c7934e) and T-M7B round 4 (ctx_c3f4eed26ace). T-M5B4 retired: T-M5C (merged 270a67da) matches all four uploaded PMGR classes; only the 0x29 policy class remains, withheld by design. Merged T-M5C after resolving conflicts with T-M2M. m10-soak-1 PASS. batch-0806 running (clock probe, MSI A/B, power telemetry).

- 2026-12-06 ~15:15: antigravity 'Individual quota reached' again (resets ~19:30) during T-M5C and T-M7C. T-M5C handed to pi for build/gate completion only (ctx_31708c3f26a1, worktree gp106-m5c-power; no new REA). T-M7C stopped with 8 uncommitted files (worktree gp106-m7c-mclk-framework; retry task_e053bbb93f9d with antigravity after the reset). Merged T-M10C lab report (cda9e530), T-M2N LNKCAP analysis (e7d3384f), T-M10D batch runner (e31c0173).

- 2026-12-06 afternoon: merged T-M10A stress harness (4c119a30; smoke passed on the card, summarizer fix ed6a36ea), T-M10B clock probe (3e8589a2; hardware runs queued after the soak), T-M2M MSI (834102e4, gp106_msi=1; gate green; CE status&enable per _nv039825rm spot-checked; hardware A/B queued). T-M10C lab report back to pi for a floor fix (ctx_af3b636b3f06). antigravity: T-M5C (ctx_50d53df1048b) and T-M7C (ctx_932dd671fc6f). Card: m10-soak-1 running; then clock probe (stock + rust), then MSI A/B.

- 2026-12-06 13:05: back to DELEGATION. antigravity: T-M2M MSI (ctx_8e5a925be7fc, gp106-m2m-msi), T-M5C power telemetry (ctx_50d53df1048b, gp106-m5c-power). pi: T-M10A resumed (ctx_a517b6d5df36, gp106-m10a-stress). Next for antigravity when one frees: T-M7C, then T-M7B round 4 (task_f45518fb0252). Workers read ROADMAP-STATUS.md first. Policy now follows the orcastrate skill (~/.agents/skills/orcastrate): max 2 dispatches per provider.

- 2026-12-06 ~09:00: pi hit its usage limit again during T-M10A (ctx_33199463d9f9 stopped; worktree gp106-m10a-stress kept; retry task_128cff0bcac6 after the reset). Both workers now at provider limits: antigravity until ~13:00, pi unknown (earlier reset took ~3.5 h).

- 2026-12-06: user decision: do NOT apply for OpenAI Daybreak. pi gets tooling/analysis tasks only (no 580 reverse engineering); REA-heavy work goes to antigravity or the orchestrator.

- 2026-12-06 ~08:45: antigravity 'Individual quota reached' (resets ~13:00) during T-M7B round 4 (ctx_26c4b12697c3 stopped; worktree gp106-m7b-builder-2 kept; retry task_f45518fb0252 after the reset). T-M5B4 (ctx_95bc0cab826b) also stopped on the quota with nothing committed; retry task_c9e653e700c8 in worktree gp106-m5b4-pmgr-parity after the reset. pi: blocked for REA-heavy work by its provider's content filter pending the user's decision.

- 2026-12-06: pi's T-M7B round 4 was stopped by OpenAI's content filter ('flagged for possible cybersecurity risk'; suggests applying for Daybreak access — the user's decision). Not rephrased to evade the filter. Round 4 handed to antigravity (ctx_26c4b12697c3, same worktree). pi's remaining eligibility for REA-heavy tasks is uncertain until the user decides.

- 2026-12-06 08:20 status: T-M7B round 1 merged (49fb01ea: SEQ wire format confirmed on all 21 captures; builder open) and round 2 sent to pi (ROM->ClockManager mapping, complete family-3/4 scripts). T-M2G2 merged (23e67b54: 0x30000 top reservation resolved; replay 0x880/0x800 KiB off stock, GR attribute/PMA/console inputs open). T-M9D + T-M9E merged (f02960c6, ebbe5c35; Pascal dp_aux fixed, 293 AUX transactions decoded, HBR2 x4, SUPERVISOR 1/2/3 sequence) + orchestrator build fix a4ec8217; kernel gate FAILS on T-M9D's dispatch_evo_control (1,400 B frame, memcpy) and enumerate_into (memcpy): sent back to antigravity (ctx_580fba3490e5). gp106/dev does not pass the kernel gate until that lands. T-M5B4 running (antigravity ctx_95bc0cab826b).

- 2026-12-06 07:57: the detached scheduler had died before 03:32 (no log; it did not survive the session's process group). Dispatched by hand instead: pi T-M7B ctx_4e6bf08ccd8a, pi T-M2G2 ctx_87596ae834cb, antigravity T-M5B4 ctx_95bc0cab826b, T-M9E ctx_ec9496bae4b1, T-M9D ctx_580fba3490e5. Back to delegation. Lesson: a background scheduler started from the agent shell is not durable; use a systemd user timer if one is needed again.

- 2026-12-06 01:35: orchestrator usage nearly exhausted (user: 20% left). Self-dispatching scheduler started: reports/gp106/specs/dispatch-when-ready.sh (detached; log .git/gp106-dispatch.log) starts pi on T-M7B + T-M2G2 at 03:32 and antigravity on T-M5B4 + T-M9E + T-M9D at 03:53, from the specs in reports/gp106/specs/. Results land on their branches (gp106-m7b-builder-2, gp106-m2g2-heap-split, gp106-m5b4-pmgr-parity, gp106-m9e-display-trace, gp106-m9d-wiring-2); a later orchestrator session must review, build (make modules + kernel gate + ignored board tests) and merge them.

- 2026-12-06 00:57: SELF_EXECUTION (both workers unavailable: pi usage limit since ~00:00, antigravity quota until ~03:51). Orchestrator runs the stock trace capture and its analysis. Return to delegation when a worker recovers. User (01:20): keep working on the workers' behalf until they return; pi resets ~03:30.

## Pending user decision

- APPROVED by the user on 2026-12-05 ("Yes"): trace stock 580 inside the disposable VFIO guest (in-guest mmiotrace) to close T-M5B3 (PMGR load order) and T-M7A (board MCLK scripts). Lab: `trace` arm (tools/gp106/vfio-lab; lab-only guest kernel with CONFIG_MMIOTRACE, since no stock nixpkgs kernel has it), run with `LAB_TIMEOUT=2400 tools/gp106/vfio-lab/run.sh trace <label>`.
- RESOLVED 2026-12-05: a monitor is attached to the GTX 1060 over DisplayPort. The stock trace now includes a modeset phase (nvidia-drm modeset=1 fbdev=1) to record stock's EVO/DP bring-up for M9.

## Queued

After the upstream audit (upstream-reuse-matrix.md), antigravity at its reset (~13:00), in order: T-M2M (MSI events, specs/T-M2M.md), T-M5C (power telemetry, specs/T-M5C.md), T-M7C (MCLK framework, specs/T-M7C.md); then resume T-M7B round 4 (task_f45518fb0252) and T-M5B4 (task_c9e653e700c8; partly superseded by T-M5C). pi (tooling only): resume T-M10A (task_128cff0bcac6).

Trace-driven (captures 1 and 2 done 2026-12-06, reports/gp106/trace1-stock.md; traces in ~/nvdriver-ref/lab-results/20261206-010146-trace-stock-trace-1 and -010556-trace-stock-trace-2-modeset):
- T-M7B (pi preferred; started by the orchestrator: every opcode's 580 emitter identified, P8->P0 script fully decoded with tools/gp106/seq_decode.py; builders _nv020814rm/_nv020817rm): implement the GP106 memory-clock SEQ script builder from m7a-mclk-rea.md and verify it bit-for-bit against stock's captured P8->P0 script (seq/seq-14-cuda-*.bin, 0x31c bytes) and the four per-init scripts; confirm every opcode against the 580 builder functions. Then the opt-in M7 switch.
- T-M5B4 (target now exact, trace1-stock.md: 0x26/0x28 bit-exact with the m5b3 oracle; 0x2a/0x27/0x29 differ in 7/13/10 bytes from dry GPIO/I2C/route/policy fixtures — derive the real inputs until the oracle reproduces stock): attribute the super-surface data behind stock's PMGR (unit 0x18) commands (op 0 groups 0x2a/0x26/0x27/0x28/0x29, op 4, op 2, op 0 0x128, op 3) and decode it against m5b/m5b2/m5b3; produce the stock PMGR wire order + group contents as the oracle for gp106_pmu_power.
- T-M9E (started by the orchestrator: 0x610018=0x02080000 confirmed; DP-2 uses AUX port 2; GP106 AUX block 0xd940+port*0x50 is 580's _nv026138rm family, not dp_aux.rs's 0xe400 layout): decode capture 2 (EVO core/head/SOR channel methods, DP AUX DPCD/EDID, link training, PLL/SOR registers) for DP-2 3440x1440; feed m9a's unknowns (0x610018 value, SUPERVISOR sequence, DCB port map vs DP-2).
- T-M9D: retry (antigravity quota).
- T-M2G2: rerun check_gpu_memory_placement_binary's GP106 stages with stock's real register inputs (trace1-stock.md checklist table) instead of the synthetic fixture; the GR attribute/fault software inputs still need deriving. Goal: stock's internal/reserved split, i.e. the heap size fix.
- T-M2H checklist: read the interrupt-leaf accesses in the cuda phase against m2h §5.

- T-M7A: DISPATCHED to pi 2026-12-05 (ctx_098690a6cc91, worktree gp106-m7a-mclk-rea). Was: REA of 580's GP106 GDDR5 memory-clock switch (P8 -> P0, 405 -> 4004 MHz): the RM-built PMU SEQ scripts (_nv020145rm, _nv020830rm, _nv012781rm, _nv056272rm, _nv056274rm -> SEQ unit 0x02 at super-surface 0x206f60, per m6a-clock-rea.md §3), VBIOS memory clock/timing tables (P+0x04/P+0x08, M token), GDDR5 training. Analysis and plan first, as T-M6A was. Memory bandwidth is 11 % of stock, the largest remaining performance gap.
- Interrupt latency: DISPATCHED as T-M2H.

## Next actionable steps (after the active tasks)

1. Review T-M5B, merge, and run it on hardware (`gp106_pmu=1`) against stock's 0x2080a613 reply and ~11.8 W idle.
2. DONE 2026-12-05: T-M6B2 M6-core slice works on hardware. Next M6 work: Boost 3.0 toward 1809.5 MHz needs a power controller (depends on M5B3 board power); NVML clock reporting; a long-run thermal test once power is monitored. Was: wire the M6-core slice from m6a-clock-rea.md §7 (VOLT/CLK/VFE/THERM upload, a core-only P0 NAFLL point, VBIOS thermal guard; MCLK stays at P8), opt-in `gp106_boost`, offline first.
3. M2 leftovers (T-M2D): extra 0x503c alloc + its controls, 8x extra 0x20801702, 0x2080200a (stock OK vs ours 0x56), 0x2080014b (stock 0x57 for EEN/PBL); the heap-layout redesign.
5. When pi is available again (~18:31): send it 'continue T-M5B3' (merge gp106/dev first) to dispatch ctx_c43487b06868. A session-only CronCreate reminder is set for 2026-12-05 18:37; it is lost if the orchestrator session ends, so a new session must do this step by hand.
4. Long-run stability tests (repeated load/unload, which needs the rmmod refcount fix from #491/#513).

## Build infrastructure

- Nix builds use the remote builder kenjy (user instruction 2026-12-05): `-j0 --builders 'ssh-ng://kenjy.home.arpa x86_64-linux,aarch64-linux,i686-linux - 3 8 nixos-test,big-parallel,kvm - -'`. Prebuild lab VMs with it before run.sh.

## Known upstream issues (not GP106 work)

- `make check` fails in tools/generate_hardware.py on master: upstream 9f70f560 (repository rename) edited the hash-pinned abi/hardware/product-matrix.json without updating provenance.json (now 1dd424c2…, pinned 23204dec…). Verified 2026-12-05: fmt, clippy -D warnings, lib tests, kernel-module-gate cases (28) and symbol conformance pass; the maintainer oracles (after the failing step, need NV_RS_ANALYSIS_ROOT) were not run. Report upstream; do not re-pin from the GP106 branch.
