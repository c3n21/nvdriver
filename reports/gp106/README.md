# GP106 (GTX 1060 6GB) workstream: status, roadmap, blockers

Snapshot 2026-12-04. Branch `gp106/dev`. This file is the single entry point. Detailed evidence:

| File | Content |
|---|---|
| [upstream-inventory.md](upstream-inventory.md) | Every Pascal PR/issue: state, claims, evidence class, unresolved review threads (with URLs) |
| [gp106-source-inventory.md](gp106-source-inventory.md) | Source-level map of the GP106 path in #545, with file:line refs; #545 vs #456 vs #358 |
| [gp102-power-reuse.md](gp102-power-reuse.md) | #476/#483/#530 (MCLK, fan, Boost 3.0) per-commit analysis, GP102-only constants, cherry-pick trial onto #545 |
| [machine-inventory.md](machine-inventory.md) | Target machine facts and the NixOS build recipe |

Evidence tags used throughout: **[HW-own]** verified on this project's GTX 1060, **[HW-contrib]** upstream contributor hardware report, **[emu]** Unicorn/QEMU, **[offline]** host tests, **[static]** source reading, **[hyp]** hypothesis.
There are no [HW-own] results for nvdriver yet.

## 1. Repository status

- `upstream/master` = `5879d3b3`. No Pascal CUDA runtime is merged. Merged Pascal-related work: #183 (GP106 REA core memory/BAR2/WPR/SEC2 modules, not wired into a runtime), #286 (Maxwell/Pascal CE caps), #432 (GP102 0xc0b5 copy class), #454 (GP106 oracle steps in `validate_all.sh`). [static]
- All Pascal runtime PRs are open drafts without CodeRabbit review, so none can be merged under AGENTS.md §3 as they stand.

## 2. Verified dependency graph (git ancestry, 2026-12-04)

```text
master 5879d3b3
 └─ 7d7a8869 (master~6)
     └─ #332 9cae9f97  GP107 runtime + signed-PMU boost (21 commits)
         └─ #545 fcfd7944  GP104/GP106/GP102 runtime ported onto #332 (+10 commits)   <- baseline

8fc01286 (708 commits behind master)            stale stack, superseded for runtime by #545
 └─ #358 38e29d9f → #411 da62fb6d → #476 3e7121e6 → #483 fb3870c7 → #530 f4719d0b
    (each is a strict ancestor of the next; verified with merge-base --is-ancestor)

independent of the above, based on master: #524 d370814e (PCIe XP retrain, conflicts with #545),
#541 97c91a46 (nvidia-drm on kernel 7.3; merges cleanly), #506, #482 (merge cleanly on #545)
```

`range-diff` shows that none of the 25 #476/#483/#530-only commits has an equivalent in #545. The upstream PR text claims #545 replaces #411's runtime, and git agrees: its 10 commits are re-applications of #358/#411 work plus new shared fixes.

## 3. Baseline decision

**`gp106/dev` = #545 (`fcfd7944`) rebased onto master `5879d3b3`**, 31 commits. Every commit range-diffs `=` against #545. The source diff to #545 is limited to master's docs and repo-rename commits.

Reasons:
1. It is the only Pascal runtime on a current base. The #530 stack is 708 commits behind, and its kernel glue conflicts with #545's restructured runtime-clock path in 16 of 25 commits (see gp102-power-reuse.md §4).
2. It contains the shared Pascal fixes GP106 needs: BAR1 USERD admission for 0x136 (`400ea577`), CILP→CTA fallback (`fcfd7944`), teardown preemption (`2049a768`), per-adapter firmware selection (`2dce9a69`), VPR scrub (`b2e9681d`).
3. The maintainer comment calls #332, its base, the primary Pascal runtime candidate (upstream-inventory.md §4).

What this baseline does **not** have: GP106 clocks/boost (boost is GP107-only, `adapter_start.rs:2454`), MCLK, fan/thermal policy, PCIe retrain, cold POST.

## 4. Reuse matrix (summary; details and file:line in the two inventories)

| Subsystem | Class | Notes |
|---|---|---|
| Device discovery / admission (PMC_BOOT impl 6 → GP106) | 1 reusable | Admitted in #545 [static] |
| FB/memory sizing, PRAMIN, BAR1/BAR2 | 1 reusable | Shared Pascal path. #183's REA modules are unused by the runtime |
| WPR/ACR/SEC2 secure boot (linux-firmware gp106) | 1 + 5 HW validation | Firmware present on host. ACR/SEC2/scrubber/netlist identical to GP104 [static] |
| FECS/GPCCS signed load | 1 + 5 | GP106-specific fecs/gpccs blobs from linux-firmware |
| **Golden context** | **3 GP106 fix candidate + 5** | Hangs on P106-100 and P2200 [HW-contrib]. Unfixed in #545 (§6) |
| GR topology / buffer sizing | 1 | Read from hardware. GP106 shares GP104 GR constants |
| FIFO/runlist/channels, USERD | 1 | Shared |
| CE routing / RM class list | 2 generalize + 5 | Class list is GV100 DB remapped. No stock GP106 transcript |
| UVM | 1 + 5 | Shared |
| VPR scrub | 1 | Shared |
| VBIOS parsing (clocks/VFE/VIN/pstate) | 2 generalize | GP102 widening helps. PROM fallback needed (no ACPI _ROM on desktop) |
| Signed-PMU boost (GP107 path) | 2 + 3 | Locked to GP107 and P2000 VBIOS. GP102 port relies on Nouveau, not REA |
| Boost 3.0 governor | 2 policy, 4 limits | GP102 limits (125–350 W, 1.06875 V, 1961 MHz) must not be reused |
| Thermal guard / fan curve | 2 + 4 | 84/90/91 °C and PWM constants are 1080 Ti specific |
| Memory reclock | 3 + 6 | GDDR5X scripts only. No GDDR5 basis yet |
| PCIe link speed | 2 (#524) + 5 | #524 conflicts with #545 |
| NVML telemetry/identity | 2 | 1080 Ti clock defaults, V100 power limits, generic name [static] |
| Teardown/rmmod | 2 | rmmod "in use" after CUDA (#491/#513) [HW-contrib] |
| Cold POST (#488) | 6 blocked | Not needed while VBIOS POSTs the card (desktop card is POSTed by the system firmware) [hyp] |
| Graphics/DRM/modeset | 6 | Not started for Pascal. DRM shim build on 7.3 needs #541 |

## 5. Board-specific facts (this machine)

GTX 1060 6GB 10de:1c03, subsystem 1458:3716 (Gigabyte). PCIe link 8 GT/s x16 as left by firmware/vfio. Secondary GPU (boot_vga=0), bound to vfio-pci, desktop on i915. See machine-inventory.md. VBIOS version has not been re-read; reading the ROM touches the device, so it waits for approval.

## 6. Known GP106 initialization blocker

- **[HW-contrib]** P106-100 (1c07) on #332+#358, and Quadro P2200 (1c31) on #411: after ACR and FECS start, golden-context generation stalls after the first GO_IDLE bundle (`0x40060c` stays 1, `-110` after 2 s). Links are in upstream-inventory.md §3.
- **[HW-contrib]** Root cause and fix on P2200 (issuecomment-7395611155), found by comparison with a Nouveau mmiotrace, not REA:
  - Starting FECS/GPCCS clears `0x400500`; it has to be re-armed (`0x10001`) at the start of golden init.
  - The zcull map loop must write 4 registers instead of 8.
  - With both changes, CUDA ran and llama.cpp perplexity matched stock exactly.
- **[static]** Confirmed in `gp106/dev`:
  - `FIFO_ACCESS = 0x400500` is written only in `NonContextInit::program` (`src/nvidia/kernel/gp107_gr.rs:112`).
  - `GoldenInit::program` (`gp107_gr.rs:194`) runs after `start_graphics_falcons` and never re-arms it.
  - The zcull loop is `0..8` (`gp107_gr.rs:448`).
- **[hyp]** GTX 1070 and 1080 Ti pass with the same code, so the stall may only appear on some boards or timings. The retail GTX 1060 is untested.
- **[D]/[E] REA of 580.178.04 (2026-12-04, [golden-context-rea.md](golden-context-rea.md)):**
  - Nothing on 580's FECS-start or golden path writes `0x400500`.
  - 580's GR stall service (`_nv033485rm` → `_nv032696rm`) clears `0x10001` on entry and sets it again on every exit (`_nv033529rm`).
  - #545 acknowledges the GP106 FECS boot interrupt by hand, without that exit.
  - 580's zcull writer `_nv033418rm` (HAL slot +0xea8) writes exactly four registers, `0x418980..0x41898c`. GP102, GP104, GP106 and GP107 all bind the same bodies for every slot involved; only GV100 differs.
- **Implemented (M1-T1, offline-verified):**
  - `nv_rs_core::gpu::gp10x_gr_parity` gives the FECS boot-interrupt acknowledge 580's service bracket and limits the zcull map to four registers, with 7 write-sequence tests.
  - It runs only when the interrupt is pending, so GP104/GP107 behaviour is unchanged.
  - Remaining parity items from the REA diff are deferred, so the first hardware run changes one variable class: missing wait-for-idle calls, FECS method 0x21 data `0x3fffffff`, the TPC +0x484 update, and dropping `0x40802c`/`0x419a3c`/`0x408840`.

## 7. Blockers needing a human

| # | Blocker | Evidence | Minimum human action |
|---|---|---|---|
| B1 (resolved 2026-12-04) | **REA MCP tools are not connected in this environment.** AGENTS.md §1 forbids implementing driver logic (register sequences, RM controls, firmware protocols) that hasn't been derived from the 580 binaries with REA. | Only `anki` and `plane` MCP servers are configured. No `.mcp.json` in the repo | Connect the REA MCP server, **or** state explicitly that Nouveau/contributor-trace-derived fixes are acceptable on the Pascal path (which #332/#545 already rely on) |
| B2 | Userspace version: the Nix store has NVIDIA 580.196.07; the project targets 580.178.04 | `/nix/store/*nvidia-x11-580.196.07*` | Decide whether to pin nixpkgs' NVIDIA package to 580.178.04 for the baseline |
| B3 | Any hardware step (VBIOS read, stock baseline in a VFIO VM, first nvdriver load) | AGENTS.md §2 / mission §9 | Explicit approval per experiment |
| B4 | Git identity is not configured on ciel; commits on this branch use environment variables | `git config user.email` empty | Optional: set an identity for this repo |

## 8. Roadmap (priority order)

| M | Goal | Status | Next step |
|---|---|---|---|
| M0 | Reproducible baseline on NixOS | **mostly done**: branch, pinned devshell, NixOS VFIO lab (`tools/gp106/vfio-lab`, stock and nvdriver arms), stock 580.178.04 baseline recorded ([hw-log.md](hw-log.md)); the gate's two root-only steps are outstanding | Turn the devshell into an in-repo `flake.nix` (reuse #113) once #113's direction is clear; record the stock-driver VFIO recovery procedure |
| M1 | GP106 init to golden context on GTX 1060 | **done [HW-own] 2026-12-04**: golden note 4c4700bd and verified CUDA in the VFIO guest, both with plain #545 and with M1-T1 (hw-log.md) | Cold boot / repeated load and the rmmod refcount (#491/#513) |
| M2 | Functional CUDA at boot clocks | **in progress** [HW-own]: CUDA verified; name, FB info (bus width, L2, FBP/LTC), SM order, GR caps, CE caps, engine list now equal stock (25 of 88 controls still differ, `m2-transcript/`) | Heap size (needs a 580-sized internal heap), short name (PMU-keyed), 0x2080012f/014b, class list 0x800292; concurrency, UVM, graphs, llama.cpp |
| M3 | PCIe | **done (opt-in)** [HW-own]: 580 XP speed-change sequence (REA + Unicorn oracle) trains Gen1 -> Gen3 x16; H2D/D2H 9.8/9.0 GB/s vs stock 6.1/8.0 (`pascal_link_train=3`, default off) | Gen1-at-idle needs P-state gen switching (M6); decide default-on |
| M4 | Signed PMU on GP106 | **in progress** (offline): GP106 PMU/ACR images from the 580 package, gap analysis of the GP107 signed-PMU path | PMU boot + telemetry behind an opt-in parameter, then hardware run |
| M5 | Thermal/fan | not started | Parse GP106 VBIOS thermal/fan tables. Thermal guard needs a per-chip check (gp102-power-reuse.md risk 1) |
| M6 | Core-clock boost | **first slice works (opt-in)** [HW-own 2026-12-05]: `gp106_boost=1` raises core to the VBIOS boost point (1506 MHz) through 580's PMU sequence; fp32 3723 GFLOPS = 77.5 % of stock; thermal guard armed (VBIOS-identity gated) | Boost 3.0 to stock's 1809.5 MHz needs a power controller (board power, M5B3); NVML clock reporting |
| M7 | GDDR5 MCLK | not started, highest risk | Research nvgpu `gp106/mclk_gp106.c` + Nouveau ramgp100 for GDDR5. Leave P8 until there is evidence |
| M8–M10 | Performance, graphics, daily-driver | not started | — |

## 9. First actionable implementation task (M1-T1)

**Re-arm `0x400500` at golden-context start and limit the zcull map to the registers the TPC count needs, for Pascal GR.**

- Hypothesis: on GP106 the FECS/GPCCS start clears GR FIFO access, so the first golden bundle never drains. Separately, writing zcull map registers past `ALIGN(tpc_total, 32)/8` programs stale entries.
- Change:
  - In `GoldenInit::program`, write `FIFO_ACCESS_ENABLE` to `FIFO_ACCESS` before the context records.
  - Make the zcull loop count depend on the TPC total (4 registers for ≤32 TPCs).
  - Keep GP102/GP104/GP107 behaviour identical unless REA shows stock does the same on all of them.
- Acceptance:
  1. REA of the 580 GR golden-init path confirms both writes and their order (B1).
  2. A host test records the register write sequence for a 10-TPC/2-GPC topology.
  3. `validate_all.sh --offline` passes.
  4. With approval, a VFIO-guest run on the GTX 1060 reaches the golden-context completion note `0x4c4700bd`.
- Pre-work that is possible now: none without B1. The test scaffolding for the write sequence can be written as soon as the expected sequence is known.

## 10. Validation of this baseline [offline]

`gp106/dev` at #545-rebased + #541 (`b7a03345`), on ciel with the devshell in `devshell/`, running `tools/validate_all.sh --offline` (2026-12-04): **29 PASS / 1 FAIL / 6 SKIP of 36.**

- PASS:
  - fmt, clippy, `cargo test` (1,468 passed, 0 failed), every C↔Rust host fixture, and the kernel-module gate tests.
  - `make modules`: all four `.ko` files built for 7.3.5-zen1. The kernel-object gate passed with IBT enforced: 0 GOT relocations, no SIMD, largest frame 1,016 bytes of the 1,024 allowed.
  - audit/native codegen, `guest_build`, result_gate.
- FAIL `initramfs`: `tools/vm/build_initramfs.sh:80` runs `sudo -n mknod …/dev/console`, and there is no passwordless sudo. `guest` and `guest_iommu` are skipped because of it.
- SKIP, inputs not on this host:
  - `test_native_compute` needs the open-gpu-doc compute headers.
  - `gsp_620_headers` needs the 620.70.06 open-gpu-kernel-modules tree.
  - `gp106_oracles` needs the 580.178.04 `nv-kernel.o_binary` (`NV_RS_580_BINARY`).
- SKIP `live`: skipped on purpose by `--offline`.
- Without #541, `make modules` fails on kernel 7.3 (`drm_atomic_state` → `drm_atomic_commit`). That is why #541 is cherry-picked here.
- `nvidia_rs.ko` sha256: `2bc3b04d946bf70cd8030868ead88349a4cefc0afb21bfaf3a8a4d67d6a12f0d`.

AGENTS.md §1.4 requires 36/36 before any hardware run. Closing the gap needs:
1. One `sudo` step for the initramfs, or a rootless change to the tool.
2. The 580.178.04 package extracted locally, which supplies both the oracle binary and the PMU firmware source.
3. The two reference source trees.

## Under-load clock measurements (T-M10B)

After the usual GP106 VFIO lab preflight and hardware approval, run the stock
and Rust arms sequentially from the repo root, using the intended Rust clock
policy (for example, `gp106_boost=1` to measure the VBIOS boost point):

```sh
tools/gp106/vfio-lab/run.sh stock m10b-clock
LAB_MODPARAMS='gp106_boost=1' tools/gp106/vfio-lab/run.sh rust m10b-clock
python3 tools/gp106/clock_summary.py /path/to/stock-results
python3 tools/gp106/clock_summary.py /path/to/rust-results
```

- `baseline.txt` appends `sm_clock_mhz_min`, `sm_clock_mhz_median`,
  `sm_clock_mhz_max`, and `probe_ms` after the existing benchmark output.
  The probe measures cycles from `clock64()` against `%globaltimer` nanoseconds
  over a register-only FP32 FMA window (~500 ms), after a warm-up window. It
  combines blocks on the same SM and requires a valid sample from every SM.
  `probe_ms` is the median SM measurement duration, not total runtime.
- `clock-load.txt` reports the last window of `gp106_baseline --clock-load`,
  which queues twenty ~500 ms windows (~10 s of compute). The guest samples
  SM/memory clocks, power, temperature and active throttle masks via `nvidia-smi`
  every 50 ms during this run. `smi-under-load.csv` can include startup/ramp
  samples and is not synchronized to the final CUDA window.
- Use the CUDA probe for the measured core clock, not the static `clock_khz`
  attribute. The JSON summary keeps the two CUDA windows separate and reports
  CSV counts and min/median/max for available fields plus counts by throttle
  mask. Missing telemetry (especially in the Rust arm) is not zero; inspect
  `smi-under-load.err` and step statuses in `lab.log` if evidence is missing.
  The trace and stress arms skip this probe and sampling.

## Stability runs

The `stress` arm uses the same zen guest kernel, firmware share and driver
node mappings as `rust`. Use the usual lab preflight and hardware approval;
`run.sh` still refuses to start unless both functions are on vfio-pci, no QEMU
is running, and no NVIDIA/QEMU/VFIO task is in D state. From the repo root:

```sh
LAB_STRESS='cycles=10 minutes=30 processes=2' LAB_TIMEOUT=10800 LAB_MODPARAMS='pascal_link_train=3' tools/gp106/vfio-lab/run.sh stress m10-smoke
python3 tools/gp106/stress_summary.py /path/to/results-directory
```

Unset `LAB_STRESS` defaults to `cycles=3 minutes=5 processes=2`. Use positive
integers without leading zeros in the displayed order (cycles/minutes up to
9999, processes up to 99); the settings are saved verbatim as `LAB_STRESS` in
the printed results directory. Each parallel process allocates hundreds of
MiB of guest RAM and VRAM, so keep concurrency within both memory budgets.
`LAB_TIMEOUT` is the whole-VM timeout in seconds (default 900); allow time for
boot, all cycles, the soak, the parallel run and shutdown. Individual steps
have their own timeout regardless of this setting.

Each cycle loads and binds the module, runs `nvidia-smi -q` and a verified
CUDA baseline, then unbinds and unloads it. A final load runs the baseline
repeatedly for at least the requested soak duration (the last iteration may
finish after the deadline), followed by concurrent baselines and teardown.
The guest stops on the first failure, including a timeout or detected kernel
fault, and does not attempt another driver operation after that failure.
`lab.log` records step starts and exits; per-step `.txt`, `.dmesg` and `.notes`
files contain command output, the kernel log delta and bring-up notes.
Parallel baselines also get separate output files. If the guest hangs or
panics before collecting a delta, consult `serial.log` and `host.txt`.

The JSON summary reports cycle status, min/median/max for each GB/s and GFLOPS
metric from successful verified baselines, matching error lines, and the
first failed or interrupted step. Judge the run by `first_failure`, not the VM
launcher exit code alone: a guest can power off cleanly after a test failure.

## Batch runs

Preview the [stock/Rust clock probe and MSI A/B plan](../../tools/gp106/vfio-lab/clock-msi.plan)
from the repo root. Dry-run validates every line and prints both commands
per run, without building a VM, checking the host, or writing results:

```sh
tools/gp106/vfio-lab/batch.sh --dry-run tools/gp106/vfio-lab/clock-msi.plan
```

Only after the usual lab preflight and hardware approval for **every** row,
run the same command without `--dry-run`. Do not launch another lab run or
batch on the host concurrently. Record hardware work in [hw-log.md](hw-log.md)
by hand; the batch doesn't edit the tracked log.

Each non-blank line is `<arm> <label> [KEY=VALUE ...]`. Arms are `stock`,
`rust`, `trace`, and `stress`. Labels start with an ASCII letter or digit
and may also contain `.`, `_`, and `-`. Quote values with spaces, for example
`LAB_STRESS="cycles=10 minutes=30 processes=2"`. An unquoted `#` starts a
comment; shell substitutions and expansions are never evaluated. Only
`LAB_MODPARAMS`, `LAB_STRESS` (stress arm only), and `LAB_TIMEOUT` (positive
whole seconds) are accepted, once per row. Omitted values use the runner's
defaults, not the caller's environment or the previous row's settings.
The example uses `pascal_link_train=3`: this unsigned parameter requests a
PCIe generation (`0` disables the request); it is not a boolean.

The batch prints its log path under `LAB_ROOT` (default
`~/nvdriver-ref/lab-results`). Each row has a `run-NNNN/runner.log` and, on
successful launcher return with a results directory, `lab-report.md` and
`lab-report.json` in that directory. Stock reports compare their captures to
themselves; the other arms use the reporter's default stock reference. The
batch log contains one JSON entry per attempted row with the results path,
verdict, available performance and clock numbers, and any stop reason.
`run.sh` retains its existing safety checks. A refusal, VM or guest failure,
post-run host anomaly, missing results, or report regression stops the batch
with a nonzero exit; failed rows are never retried automatically.

## Trace analysis

Run from the checkout with Python 3; all inputs are offline files. Keep the
GP106 guest `lspci.txt` beside each `mmiotrace.txt`, or pass `--lspci`
(`--lspci-b` for the second file in `diff`). Without it the tool requires a
unique 16 MiB MAP base and leaves non-BAR0 addresses unattributed.

```sh
python3 tools/gp106/mmiotrace_analyze.py phases results/mmiotrace.txt
python3 tools/gp106/mmiotrace_analyze.py pmu results/mmiotrace.txt
python3 tools/gp106/mmiotrace_analyze.py regs results/mmiotrace.txt --range 610000-610fff --phase modeset
python3 tools/gp106/mmiotrace_analyze.py checklist results/mmiotrace.txt
python3 tools/gp106/mmiotrace_analyze.py diff stock/mmiotrace.txt rust/mmiotrace.txt --range 132000-1373ff
```

Ranges are inclusive hexadecimal BAR0 offsets. `regs` compresses consecutive
identical reads in the selected stream (`xN`); `diff` compares ordered writes
by offset, width and value, not guest address or timestamp. `checklist` cites the
reports and retains write order and read value changes; use `regs` for the full
selected sequence and poll counts.

`pmu` reports little-endian DMEM transfers and queue cursor accesses, labeling a
packet only when a fully observed direct-DMEM frame matches the cursor advance.
Framebuffer-queue slot indices are not DMEM pointers; the analyzer does not
attribute framebuffer surface traffic to specific queues, recover unseen DMA,
or infer the base of a wrapped direct ring. Similarly, a host MMIO log alone
cannot prove PMU-executed SEQ writes, scanout backing, or userspace wait state.
Check stderr for kernel `Lost … events` markers; `not seen` is not proof that
stock did not access a register or execute an operation.
