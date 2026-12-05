# GP106 orchestration state

The persistent state of the multi-worker development loop. Status and roadmap: [README.md](README.md). Hardware runs: [hw-log.md](hw-log.md).
Update this file at every checkpoint.

## Execution mode

`DELEGATING`. The orchestrator (Claude) does planning, review, validation, integration and hardware runs. External workers run through Orca (`$ORCA_CLI_COMMAND orchestration worker-start --environment local --agent <id>`).

## Workers

| Worker | Orca agent id | Availability | Notes |
|---|---|---|---|
| Antigravity (Hydrogen) | `antigravity` | BUSY (T-M2C; model gemini-4-hydrogen) | CLI at /etc/profiles/per-user/zhifan/bin/antigravity. Quota is not exposed by `orca account list` |
| pi (ChatGPT Plus) | `pi` | BUSY (T-M5B3 follow-up; model openai-codex/gpt-6.2-sol) | CLI at /etc/profiles/per-user/zhifan/bin/pi. Quota is not exposed |
| Claude (orchestrator) | — | AVAILABLE | 2026-12-05 ~13:30: 5 h window 31 % used (resets 17:29 Europe/Rome), weekly 50 % (resets Mon 23:59). In-session Claude subagents hit the 5 h limit twice on 2026-12-05 (resumed with SendMessage after reset) |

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
| 12-05 | T-M6B1 GP106 clock/perf parsers | antigravity | REA + impl | parsers correct (board-image test passed); stopped twice mid-validation; worker stopped, finished in-house | medium: 5 broken unit tests (BIT at offset 0), 1 wrong expected status, 1 clippy item fixed by the orchestrator |
| 12-05 | T-M6A GP106 perf/clock REA (report + Unicorn HAL diff) | antigravity | REA analysis | done in 1 pass, merged (cdbca13b) | low; two key addresses/layouts spot-checked against the disassembly (_nv050280rm/_nv050319rm addresses, VOLT_SET_VOLTAGE cmd 5 size 0xd8), both correct |

## Decisions

- 2026-12-05 board power: no "monitor-only" PMGR subset (580 never sends one, and its safety could only be argued from missing evidence). Replicate stock's complete PMGR load with the board's VBIOS policy limits (180 W default) and handle PMU events fail-safe.

## Routing lessons

- antigravity: strong at REA analysis and producing a large code change in one pass. It twice ended its turn while a long-running build or test was still running (T-M6B1), and it never ran its own new unit tests, so 5 of them were broken: hand-built BIT headers at offset 0, which is the not-found sentinel. For tasks that end in long validation, either tell it to finish validation in the foreground before reporting, or plan to validate in-house.
- pi: careful REA. It stops at the evidence gate instead of guessing (T-M5B).

## Active tasks

| Id | Objective | Worker | Branch / worktree | Status |
|---|---|---|---|---|
| T-M5B3 | Board power, parity route: REA of stock's complete PMGR load (all groups incl. policies with board VBIOS limits, exact wire order), full a613 header, fail-safe PMU event handling; implement behind gp106_pmu_power | pi | follow-up of ctx_348e1801bb50, worktree ~/orca/workspaces/nvdriver/gp106-m5b-power | sent 2026-12-05 |


| T-M2C | Class list 0x00800292, ECC status 0x2080012f, 0x2080014b status as 580 answers them (RM-side only) | antigravity | worktree ~/orca/workspaces/nvdriver/gp106-m2c-controls (from gp106/dev 313c8901) | dispatched 2026-12-05 |

## Next actionable steps (after the active tasks)

1. Review T-M5B, merge, and run it on hardware (`gp106_pmu=1`) against stock's 0x2080a613 reply and ~11.8 W idle.
2. T-M6B2 (next, after T-M5B2 releases the PMU files): wire the M6-core slice from m6a-clock-rea.md §7 (VOLT/CLK/VFE/THERM upload, a core-only P0 NAFLL point, VBIOS thermal guard; MCLK stays at P8), opt-in `gp106_boost`, offline first.
3. M2 leftovers: 0x2080012f / 0x2080014b statuses, class list 0x800292, the heap-layout redesign.
4. Long-run stability tests (repeated load/unload, which needs the rmmod refcount fix from #491/#513).
