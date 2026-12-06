# Upstream power/clock PR audit for the GP106 fork (#554, #530, #525, #483)

Scope: analysis only, 2026-12-06. Repo `nvdriver-gp106`, branch `gp106/dev` (= #545 `fcfd7944` rebased on master
`5879d3b3`, plus the GP106 work). Upstream heads are the local refs `refs/upstream-pr/<N>`. No hardware, no module
loads, no file changes outside this report.

Tags: **[D]** read in code, a diff, a PR body or review thread, or a trace/script file (path given). **[I]** inference.
Trace references are to the GP106 stock capture 1 in `~/nvdriver-ref/lab-results/20261206-010146-trace-stock-trace-1/`
(`mmiotrace.txt` plus the `seq-NN-*.bin` scripts that `tools/gp106/seq_dump.py` extracted). Script comparisons used a
throwaway decoder (`scratchpad/upstream/tools/seqcmp.py`): it strips each GP106 script to the "headless" form #554 uses,
then diffs the decoded records against `gp104_mclk.rs`'s arrays.

## 0. Heads and stacking (verified)

| PR | Head SHA | State / review | Stack | Novel vs `gp106/dev` (cherry-pick) |
|---|---|---|---|---|
| #554 | `abae3075630d0c0157b52b6a6dd1e822d3d1eaae` | open, CHANGES_REQUESTED (ehartford 12-06: merge conflicts, +37.8K-line stack, "split / wait for base"). CodeRabbit last reviewed `7f73543d`; its major finding there (PRI-error words accepted as clean training) is fixed in `abae3075`, which CodeRabbit **has not reviewed** [D] | 10 commits on `f9591725` (tip of `randomchaos7800-hub:gp102-1080ti`, 92 commits over master: a rebased #332/#545 + #476/#483/#530 + later fixes). The PR body says "nine"; there are 10 [D] | all 10 top commits are novel. 75 of the 92 base commits are also absent from our fork |
| #530 | `f4719d0bbfcdef29d52e90c90b872314ef3448f0` | draft, no reviews, no inline threads [D] | #358→#411→#476→#483→#530 on the stale `8fc01286` | 32, of which 7 are #358/#411 base commits that #545 supersedes. New: `325b2a63`, `f4719d0b` (+ #476/#483 below) |
| #483 | `fb3870c7c685b9894762acd3549f9cb05e443aad` | draft, no reviews [D] | strict ancestor of #530 | fan/thermal: `9bbf2f30 b505f9ff dea30e2f a26aa79a d3a12669 fb3870c7`. MCLK (really #476): `a4c30874`…`3e7121e6` |
| #525 | `9208166f0980182a817f7e90dafa76a8b2432148` | open, CHANGES_REQUESTED (merge conflicts). One CodeRabbit Minor still open: "clear cached power bounds before the invalid-snapshot return" (`rmapi/gpu.rs:2676`), with no follow-up commit [D] | single commit on master `5879d3b3` | 1 |

Later fixes to #530/#483 exist only on `gp102-1080ti` (#554's base), not on the #530 head [D]: `e89ba127` (per-GPU
isolation of Boost 3.0 caches/params, which addresses the "module-global params" risk in gp102-power-reuse.md §6),
`5d850849`, `dfc53fba` (MCLK re-raise after thermal cooldown), `3e91834a` (`verify_clock_state` compares FLL ndiv/mode),
`ffc278a4`, `c6aab536` (async PERF_BOOST), `f9591725` (runtime_clock_control applies to every Pascal chip), and
**`f166cc5c` (gp102_events MSI service)**. For any port, take these from `gp102-1080ti`, not from the #530 head.

Per-commit detail for #483/#530 is in `reports/gp106/gp102-power-reuse.md` §1. It is still accurate and not repeated
here. The tables below give the reuse decision for GP106.

## 1. Per-PR decisions

### #554 (GP104 GTX 1070 Ti, 10 novel commits)

| Commit | Files | Decision | Reason |
|---|---|---|---|
| `161cb870` GR FIFO re-enable after the FECS boot-interrupt ack | `kernel/gp107_firmware.rs` (+7) | **reject (already covered)** | Our fork already brackets the ack with stock's `_nv033529rm` disable/enable RMW (`src/nvidia/src/gpu/gp10x_gr_parity.rs:26-67`, called at `kernel/gp107_firmware.rs:1106-1111`). That is REA-derived (`golden-context-rea.md:38,106`). #554 instead writes a blind `0x400500 = 0x00010001` taken from a Nouveau trace [D] |
| `95be503e` FLL clock-program data (bytes 5..13) exported to PMU row +0x50 | `gp107_clock_programs.rs` | **adapt (conditional import)** | REA-cited (`_nv013019rm`, `_nv020765rm`, `_nv020771rm`, `_nv019795rm` LUT step) [D]. Our parser still rejects nonzero bytes 5..13 (`gp107_clock_programs.rs:103`). GP106 boost already loads on hardware (hw-log 12-05), so [I] this board's FLL masters carry zeros there. Import only if a GP106 VBIOS record has nonzero bytes, after checking the `_nv020765rm` path on HAL 0x20 |
| `1a6c7539` `gp104_runtime_boost` opt-in, board id `0x1b82_10de`, 4-GPC FLL | `adapter_start.rs`, `gp107_firmware.rs`, `gp107_pmu.rs`, `rmapi_engine.rs`, `gpu_owner.c/h` | **reject** | Our GP106 core boost is a separate, working path (`gp106_boost`, m6b2). `gpc_fll_count()` returns 4 for chip 0x134 and **6 for everything else**, which is wrong for GP106's 2 GPC FLLs (`gp107_clock_fll.rs:11-17` @554) [D]. That is a chip-id hack, not table- or fuse-derived |
| `c6895dec` GDDR5 MCLK P8↔P0 (warm + cold) + Boost 3.0 admission | **new** `gpu/gp104_mclk.rs` (980), `gp107_pmu.rs` (+~190), `gp10x_boost3.rs`, `gp10x_mclk_p0.rs`, `rmapi_node.rs` | **reference-only (oracle and execution model), do not import the data** | Every script, table and host step is mmiotrace replay of **580.196.07**, not REA (`gp104_mclk.rs:1-15`: "No NVIDIA binary or firmware was disassembled") [D]. Its tables are GP104-board specific (4 FBPs, 1b82, strap 0, exact entry PLL words). The *step model* and guards are worth porting; see §2 |
| `bd0f5924` gp102_events MSI on GP104 | `adapter_start.rs`, `gp102_events.rs`, `gpu_owner.c` (+9/−3) | **adapt (via `f166cc5c`)** | The commit only widens a gate. The mechanism is `f166cc5c` (base): 613-line `kernel/gp102_events.rs` + `gpu/gp102_nonstall.rs`. Directly relevant to the 8 `0x20801702` polls, see §5 |
| `51f1719b` host tests | 8 files | adapt alongside whatever is ported | moves gate logic into `nv_rs_core` |
| `d81f3cf9`, `ec074083`, `7f73543d`, `abae3075` review fixes | `gp104_mclk.rs`, `gp107_pmu.rs`, `gp10x_mclk_p0.rs` | **import the patterns** | Chip-agnostic fail-closed rules: GP104 never replays the down script from an intermediate state (`teardown_retries_mclk`); training must read clean on every FBP before a latched teardown restores core and voltage; PRI-error words (`0xbad.....`, `0xffffffff`) are rejected as training status (`training_status_ok`, `gp104_mclk.rs:247-258`) [D] |

Hardware claimed [D, PR body]: GTX 1070 Ti 10de:1b82 GDDR5 4 FBPs, kernel 7.0.0-44, userspace 580.196.07. Stock 782/38.6
tok/s, boot clocks 211/4.7, opt-ins 765.8–773.6/39.5–40.8, 1835–1847 MHz core, 4006 MHz MCLK, 216.5 GB/s VRAM. Cold boot
straight into nvidia_rs (run 50, note `0x4c470243=2`). Soak: 5 × ~18 min, 805 iterations, 0 failures, peak 64 °C /
243.8 W. CUDA init+ctx+PTX 90 ms with MSI vs 8.3 s without. gdevenyi reports no regression on an ASUS 1080 Ti. The PR
discloses a safety deviation: both stock traces spanned a CUDA workload under mmiotrace.

### #530 (GP102 Boost 3.0 governor: `325b2a63`, `f4719d0b`; latest form `06fb8ee4`/`64185722` + `e89ba127`/`5d850849` on gp102-1080ti)

| Component | File:line (#530 head) | Decision | Reason |
|---|---|---|---|
| PMGR 0x2a I2C_DEVICE serializer | `gp10x_boost3.rs:607-624` | **adapt (as the oracle's input target)** | Reproduces GP106 stock's populated 0x2a bytes exactly (§4) [D]. But its group size `0x610` (`:63`) differs from the m5b3 REA size `0x210` (`m5b3-power-rea.md:56`). Size and layout must come from `_nv017934rm` |
| PMGR 0x27 PWR_DEVICE serializer | `:626-653` | **reference-only** | Slot-0 INA3221 layout matches GP106 stock. Stock GP106 also populates slots 5 and 6 (type 7) and header +0x0c/+0x10, which #530 never writes (§4) |
| PMGR 0x28 PWR_CHANNEL serializer | `:655-703` | **reject for GP106** | 3 sensor channels and an empty relationship group. GP106 stock sends mask `0xcdb` (12 slots, types 1/3, rails f5/f6/ff/fa/f1…) and relationships. Our m5b3 oracle is already bit-exact with stock |
| No 0x26 / 0x29 serializer; PMGR_LOAD after 0x2a/0x27/0x28 only | `kernel/gp107_pmu.rs:1109-1185` (#530) | **reference-only (design point)** | Monitor-only PMGR. GP106 stock sends 0x2a,0x26,0x27,0x28,0x29, op 4, op 2, 0x128, op 3 (`trace1-stock.md:35-45`). On 1080 Ti and 1070 Ti hardware, monitor-only LOAD + GET_STATUS still gave working telemetry [D, PR bodies] |
| VBIOS INA3221 discovery (DCB 4.1 I2C + EXTDEV 0x4e + BIT P+0x28 ICCSENSE) | `:427-517` | **adapt (map for the input producer)** | Nouveau-derived. It names exactly the inputs our oracle lacks (§4). Rejects shunt values >20 mΩ or fractional ones. GP106 stock uses 5/5/2 mΩ, which passes [D trace] |
| Power-policy parse (BIT P+0x2c type 0x21) + bounds | `:367-396`, `:88-90` | **reject constants, keep structure** | GP102 floor 125 W, #554 GP104 floor 90 W. GP106 VBIOS has 80/180/200 W (`m5b3-power-rea.md:62-64`, hw-log). That fails both allowlists. Use our REA `_nv013040rm` v3 parser |
| CLK_LOAD sub 4 + factory delta (BIT P+0x98), VFE_EQU_MONITOR_SET/GET (`rel_vfe`) | `:547-605` | **adapt after REA** | Unit/function IDs and sizes are trace-observed (`0x0d/0x0a`, `0x13/0x0d` 0x214 B, `0x13/0x0e` 0x54 B). These are PMU-image interfaces. Confirm on GP106's PMU (m6b2 says the LS image is identical to GP107's) and against the 580 senders before reuse |
| Governor + VF ladder + fail-closed step-down | `:784-1180`, `:196-262` | **adapt (policy shell), re-derive parameters** | Host-side power/thermal governor ("the host decides clocks", PR body). Not REA; stock's perf loop is `_nv050280rm` (m6a). The state machine (`execute_fail_closed_step_down`, refresh rated point from the live curve, latch after N failures, ENODATA for stale hwmon) is chip-agnostic. Constants are 1080 Ti: 1.06875 V, 3974 MHz, 84 °C, 125/250/350 W |
| Fault injection `gp10x_boost3_inject_fault` | `gpu_owner.c:145-149` | import pattern | test-only, useful for our fail-closed verification |

Hardware claimed [D, PR body]: EVGA 1080 Ti 1b06 reached a 1974 MHz peak (stock 1987), 239–251 W sustained, a 6-minute
output-validated stress with 0 mismatches, and ×3 clean unload/reload. On a second board (ASUS 1043:85f1) the PMGR read
returned `0xffff`, the step-down got RPC `0x56`, and the card stayed at 1873 MHz / 1050 mV for ~15 s. Fixed in `f4719d0b`.
Known race on the old stack (`pr554.txt:284`): the boost tick moves PRAMIN `0x1700` without the RM node lock. The #332
base takes the lock.

### #483 (GP102 PMU fan curve + MCLK thermal safety net)

| Component | Decision | Reason |
|---|---|---|
| `gp10x_fan.rs` unit-0x12 payloads from BIT P+0x58/+0x5c (`b505f9ff`, `d3a12669`, `fb3870c7`) | **adapt (M5 fan), gated by REA** | GP106 matches the structural gates: stock reads `0x10eb10 = 0x190003e8` and `0x204b0 = 0x60` [D trace]. These equal `EXPECTED_PWM_CONFIG`/`EXPECTED_THERM_REF` (gp102-power-reuse.md §3). GP106 stock writes fan class 0x16 at super-surface +0x10650 [D trace, 18.660 s], the same offset #483 uses. Only the 1b06 allowlist (`gp10x_fan.rs:143-145`) and trace-derived payload semantics block it. REA the 0x16/0x17 serializers on HAL 0x20 before use |
| Read-only hwmon `pwm1` (`9bbf2f30`) | **adapt** | decode needs period 0x3e8, which GP106 has. Replace the GP102 `impl==2` gate |
| 1 Hz thermal net 84/90/91 °C (`dea30e2f`) | **reject constants, keep the state machine** | Our `gp106_therm.rs:126-128` already uses REA'd VBIOS P+0x50 values 83/60/92 °C, identity-gated. The `ThermalGuard` hysteresis and re-raise logic (`dfc53fba`) are reusable |
| MCLK (#476 part, `a4c30874`…`3e7121e6`) | **reject data / reference framework** | GDDR5X, 6 FBPs, `0x3e` subp, MRS14, 96-entry pattern RAM, P5 hop. The framework is the same one #554 extends (see §2) |

### #525 (InfoROM PWR validation + VBIOS power-table marker scan)

| Component | Files | Decision | Reason |
|---|---|---|---|
| `parse_inforom_pwr` requires `min != 0 && min <= rated <= max` | `gpu/inforom_spi.rs` | **reference-only** | Good generic validation. Whether GTX 1060 boards have an InfoROM PWR object is unverified [I] |
| `scan_vbios_power_table_with_scratch` (marker heuristics `u16 0x0021` / `0x0001` / `u8 0x04` over the 1 MiB PROM window) | `gpu/vbios_devinit.rs` | **reject** | Byte-pattern search tuned on three P102/P104 dumps, not REA. Our fork reaches the same triple through the REA'd BIT P+0x2c v3 parser `_nv013040rm`, which yields 80000/200000/180000 mW (`m5b3-power-rea.md:38-64`) |
| `GpuProps::checked_power_limit_mw` (`0x56` none / `0x1f` out of range, never clamps) | `rmapi/gpu.rs` | **reference-only** | Status codes need REA against stock's power-limit control. The CodeRabbit cache-clear finding is unresolved |

No hardware evidence beyond "triples match nvidia-smi on three mining cards" [D].

## 2. M7: how #554's GP104 MCLK switch works, and whether it can host GP106

**Mechanism [D] (`gp104_mclk.rs`, `kernel/gp107_pmu.rs` @554):**
- Script source: **hard-coded arrays captured from stock 580.196.07 mmiotrace** (`SEQ_P8_RETRAIN`, `SEQ_P8_TO_P0`,
  `SEQ_P0_TO_P2`, `SEQ_P2_TO_P5_A/B`, `SEQ_P5_TO_P8`, `SEQ_COLD_LOAD_A/B`, `SEQ_COLD_P8_TO_P0`), plus `COLD_FB_INIT`
  (66 pairs), `PATTERN_A/B` training RAM, and `FBPA_04XX_{SAFE,P0,P5}`. The scripts were extracted by an out-of-tree
  `gen_gp104_mclk.py` with trace line numbers. There is **no VBIOS-driven builder**.
- The scripts are **edited** before use. The "headless rule" drops everything before `FB_STOP(1)` (op 0x20 arg 1),
  every op 0x34, and display-range writes (`gp104_mclk.rs:9-10`). That is a trace transformation, not REA. On GP106
  the dropped parts are exactly the display interlock: op 0x14, op 0x0b/0x22 saves of `0x62c040`/`0x616340`, op 0x34,
  and `0x62c000=0x0f0f0f00` at the end (seq-14). Our m7b ties ops 0x34/0x20 to the prepare/release helpers
  `_nv056276rm`/`_nv056274rm` that walk display children (`m7b-mclk-builder.md:24`, `m7a §3`). [I] Headless replay is only
  defensible with no active EVO head. Our M9 work lights DP-2, so GP106 would need the REA'd display bracket.
- Execution model (`run_gp104_steps`, `gp107_pmu.rs` @554 ~L3037-3108). A transition is a `[Step]` list:
  `Fbpa050(rmw 0x900050+fbp*0x4000 bits 15:8 = 0x04/0x10)`, `Pairs(0x9a04xx set)`, `Write(0x137300=0x20000103)`,
  `Seq(script, note)`, `CheckTraining` (`0x900974+fbp*0x4000 & 0xf == 0` on all FBPs, PRI errors rejected), `WriteIf`,
  `TrainingPatterns`.
- SEQ submission: the script is copied to the super-surface at `+0x206f60` (max `0x207a00-0x206f60`). Then
  `build_seq_rpc` sends a 0x20-byte RPC on `Queue::High` (`gp10x_mclk_p0.rs:243-250`; `run_seq_words_in`, ~L2959) and
  checks status. Bring-up notes `0x4c470205/0206/01dc`.
- Preconditions: board scope = chip 0x134, PCI ID 1b82, strap 0, 4 FBPs, no subp fused (`gp104_gddr5_scope`). Entry
  state = **exact** `0x132000`/`0x132024` words and counter 395–415 MHz. Warm entry is `0x98010002/0x00043b01`
  ("stock left it here"); cold entry is `0x18010000` plus `cold_prewrite_state_ok` on the three `WriteIf` registers. Any
  other state leaves MCLK alone (note `0x4c470243=1/3`). Voltage is raised and core FLLs programmed before MCLK, and
  core and voltage are restored if MCLK fails untouched (`raise()`, ~L2030-2110).
- Rollback and failure: `settle_mclk_operation` latches `mclk_restore_failed` once a write happened. Restore order is
  memory → core → voltage. A latched GP104 teardown does **not** replay the down script (`ec074083`) and lowers the
  rail only after a P8 readback **and** clean training on all FBPs (`7f73543d`).
- Training validation: per-FBP status after every `Seq` step. There is no DRAM content check beyond the workload.
- Warm vs cold: two distinct traced sequences, selected by the entry-state guard. Run 36/44 shows replaying the warm
  steps from power-on state fails (training 0x0a, broken CUDA context) [D, comments in `gp104_mclk.rs:103-112,209-214`].

**Comparison with our decoded GP106 scripts [D, seqcmp.py on capture 1]:**

| GP106 script (family, m7b) | Best GP104 match | Similarity (headless records) | Differences |
|---|---|---|---|
| seq-12 (family 2) | `SEQ_P8_RETRAIN` | 0.99 | **only the 4th-FBP poll** (`01 90c974 / 15 f 7a120`) |
| seq-13 (family 3, "candidate low→high", 1160 B) | `SEQ_COLD_P8_TO_P0` 0.91 / `SEQ_P8_TO_P0` 0.90 | — | REFMPLL mux `0x1373f4` low bits (`00011111` vs `00010111`); GP106 omits the `0x132004` coefficient write (already set, cf. `_nv020830rm`); timing words `0x9a029c` (`2300414c` vs `230040ec`), `0x9a024c` (`190521f3` vs `19052635`); GP106 writes `0x9a02a4`, GP104 writes `0x9a02cc`/`0x9a0250`/`0x9a0344`; 3 vs 4 FBP polls. GP106 also has GP104-cold's mid-script training poll |
| seq-14 (extra CUDA, 0x31c) | `SEQ_P0_TO_P2` | 0.99 | **only the 4th-FBP poll**. Identical REFMPLL `0x132030=15551009/0x132034=0e671555/0x132024=00053501` and DRAMPLL `0x132004=00010d01` |
| seq-15 (family 4, return) | `SEQ_P2_TO_P5_A` | 0.81 | different timing family and REFMPLL; GP106 returns in 2 scripts (15, 16), GP104 in 3 via P5 |
| seq-16 (family 5) | `SEQ_P8_RETRAIN` 0.92 / `SEQ_P2_TO_P5_B` 0.83 | — | `0x9a0604/0614/0610/100778` values, `0xd630` |

Host-side steps also match [D, mmiotrace]. Around seq-11..16 GP106 stock writes `0x9a0468/0420/0400/0410/0440/0444`
with **exactly** GP104's `FBPA_04XX_SAFE` (`39c01005/142/1707/30018707/22444f40/0466001f`) and `FBPA_04XX_P0`
(`39c40040/143/171f/30018507/22e4ff40/0466443f`) values. It also RMWs `0x900050/4050/8050` bits 15:8 between `0x04`
and `0x10`, writes `0x137300=0x20000103` before each script, and writes `0x132000=0x98010000` before seq-13.

**Conclusions:**
1. [I] GP104 and GP106 run the same 580 builder (both HALs bind `_nv020814rm` at `ClockManager+0x258`, m7a §1.2) with
   nearly the same GDDR5 timing data. #554's step model and SEQ envelope can host GP106 data: FBP count 3, mask from fuses,
   GP106 entry-state words, GP106 scripts. The P8→P0→P2 host shape is the same (GP106: 12→13→14 = GP104 retrain →
   P8_TO_P0 → P0_TO_P2).
2. [I] That also settles part of m7b's open attribution. Under #554's labelling, GP106 family 3 is the P8→P0 move and
   seq-14 is the P0→P2 move (4004 → 3802 MHz CUDA memory clock; P2 3802 and P0 4004 share timing row 5, m7b). #554's
   GP104 UP path **stops at P0 and skips stock's P2 step**, so its CUDA steady state already deviates from stock. This
   remains [T]/[I]: no measured post-switch frequency on GP106.
3. **Provenance problem [D].** #554's logic is trace-derived, from a different driver build (580.196.07), and the traces
   were taken across a workload. AGENTS.md §1 forbids implementing these sequences without REA. Use #554 as (a) an
   execution-framework template and (b) cross-board corroboration of the m7b oracle targets, not as a source of bytes.
4. **SEQ envelope discrepancy to resolve before reuse [D].** `build_seq_rpc` sets byte 0 = `0x00` and leaves `+0x1c = 0`.
   GP106 stock posts payload `01 02 00 00 1b …` with `+0x1c = 0x38` (`trace1-stock.md:87-88`). m7a §1.5 reads
   `_nv016035rm` as writing word `0x0201` at `+0x00` and fields at `+0x18/+0x1c`. Our `pmu_fbq::execute_with_scratch`
   treats `request[0] & 3 == 1` as NO_CALLBACK (`pmu_fbq.rs` @554 L669-672), so stock's envelope cannot pass through
   unchanged. #476/#554 report OK status on GP102/GP104 with their envelope, so [I] the PMU may ignore these fields.
   REA `_nv016035rm`/`_nv016027rm` (result copy at `+0x207660`) before choosing.
5. Gaps #554 does not cover for GP106: the display interlock, P2 (CUDA) state, and our VFIO guests' entry state (no stock
   load first, so only #554's "cold" analogue applies, with unknown GP106 power-on words). It also has no DRAM-integrity
   check beyond training status.

## 3. M5: does #530 explain the 30 differing PMGR bytes?

Stock GP106 PMGR super-surface writes, read from the mmiotrace (first init, 18.48–18.53 s) [D]:
- **0x2a @+0x1b6e0:** header `01 ff 2a`, `+0x04 u16 = 1`, `+0x06 = 0`, `+0x08 u32 = 1`; entry `+0x10 = 0x4e`,
  `+0x15 = 0`, `+0x16 u16 = 0x80`, `+0x18 u32 = 0x0c28`, `+0x1c = 2`.
  #530's `serialize_pmgr_i2c_device_group` writes exactly these (`gp10x_boost3.rs:612-623`: header,
  `+4=1`, `+8=1`, `0x4e`, `addr8 0x80`, `0x0c28`, `port 2`). **All 7 differing 0x2a bytes are explained.** The INA3221
  sits at I2C port 2, 7-bit 0x40, as on the 1080 Ti and 1070 Ti.
- **0x27 @+0x132b0:** header `+0x04 u16 = 7` slots, `+0x08 = 0x61` (slots 0, 5, 6), `+0x0c = 1`, `+0x10 = 0x1a5e0`.
  Slot 0 = INA3221 (`0x4e`, corr `0x1000`, idx 0, shunts `0x05000001/0x05000001/0x02000001` = **5/5/2 mΩ**, cfg
  `0x7407`, `+0x40 maskEnable = 2`, `0x1000`). Slots 5 and 6 = type 7, `+0x14 = 0xb0000008` / `0xb0000017`.
  #530 writes slot 0 with the same layout, which explains the `+0x40` byte. It writes neither the header +0x0c..+0x12
  nor slots 5/6. Those are the oracle's `+0x0c..+0x12` and `+0x13e4..+0x13e7` (`08 00 00 b0` = stock's `0xb0000008`),
  `+0x13f1`, `+0x17d4..+0x17d7`, `+0x17e1` differences. **1 of 13 explained.**
- **0x29 policy:** #530 has no 0x29 serializer, so the `0x0194` words and the byte-2-vs-1 fields are **not explained (0/10)**.
- 0x26 and 0x28: already bit-exact in our oracle. #530's 0x28 (3 channels, rails ff/fc/fa, empty relationships) does
  **not** match GP106 stock (mask `0xcdb`, 12 slots, rails f5/f6/ff/fa/f1…).

**Input producers:** #530's `parse_ina3221_vbios` (`:427-517`, DCB 4.1 I2C table +0x04 → CCB drive port, EXTDEV +0x12
type `0x4e`, BIT P+0x28 ICCSENSE v2.0 shunts) is the missing input for the oracle's 0x2a/0x27 slot 0. [I] T-M5B4 should
feed the REA'd EXTDEV/ICCSENSE constructors (580 path behind `_nv036642rm`/`_nv015486rm`) with this board's tables, not
#530's parser. #530 shows which tables and fields matter. The type-7 slots 5/6 and the 0x29 fields still need REA of the
GP106 sensor/policy constructors (m5b3 `_nv053438rm`, `_nv051734rm` → `_nv013040rm`). **Total explained: 8 of 30 bytes.**

Design data point [D, PR bodies]: monitor-only PMGR (0x2a/0x27/0x28 + LOAD + 0x28 GET_STATUS at `+0x38690`) gives working
board-power telemetry on two GP102 boards and one GP104. GP106 stock uses the same offsets (`trace1-stock.md:52-59`).
[I] That supports a staged M5: monitor-only telemetry first, with policy (0x26/0x29) withheld per the m5b3 recommendation.

## 4. M6: can #530's Boost 3.0 governor be adapted for GP106?

Inputs the governor needs, and GP106 status:

| Input | #530 source | GP106 status |
|---|---|---|
| Board power | PMGR GET_STATUS, INA3221 3 ch, 9–15 V bus sanity, 5–500 W | Same sensor/port/address on GP106 [D trace]. Shunts 5/5/2 mΩ (vs 5/5/5 on 1080 Ti, 5/2/2 on 1070 Ti). Needs the M5 monitor-only slice |
| Power limits | BIT P+0x2c type 0x21, GP102/GP104 allowlisted bounds | 80/180/200 W from the REA'd parser. Both allowlists refuse it. Re-derive bounds from VBIOS, no allowlist constants |
| VF curve / ladder | `read_clock_curve` + VFE, ladder anchored at the VPState rated point | Present in our fork (`gp106_boost`: VFE activate, curve read, `gp106_boost_operating_point`, m6b2 §2) |
| `V_rel(T)` voltage ceiling | VFE_EQU_MONITOR_SET/GET on `rel_vfe` (BIT P+0x68) | Parsers exist (`gp107_voltage`). The monitor RPC must be confirmed against 580's sender on GP106 |
| Factory OC delta | BIT P+0x98 → CLK_01 dom0+0x24, CLK_LOAD sub 4 | Unknown on GP106 VBIOS (no entry in m6b1). Trace-check CLK_LOAD sub 4 in capture 1 (unit 0x0d on queue 0x10a4a4 is present, `trace1-stock.md:30-31`) |
| Thermal | 84 °C target (1080 Ti) | 83/60/92 °C from P+0x50 (`gp106_therm.rs:126-128`) |

Verdict: **adapt**. Port the governor/ladder/fail-closed shell (latest form `06fb8ee4`+`64185722`+`5d850849`+`e89ba127`)
into the `gp106_boost` path, replacing every constant with VBIOS-derived GP106 values. Label it clearly as a host
policy that stock does not run in this form. [I] Stock's actual Boost 3.0 is the RM perf loop (`_nv050280rm`) plus the
PMU PERF/PMGR policy (m6a). For parity, REA that loop afterwards. The governor reached stock-level clocks on three boards,
which makes it a reasonable interim (1809.5 MHz target vs our 1708.5 MHz VP[2]).

## 5. MSI (#554 `bd0f5924` / base `f166cc5c`) vs our 8 extra `0x20801702` polls

- [D] `f166cc5c`'s commit message: on GP102, CUDA context creation took ~8.4 s because no PCI vector was armed. libcuda
  waited for GR stall interrupts (SW-method traps) that were only serviced when it called `0x20801702`, once per second,
  **8 × 1 s**. With gp102_events, #554 reports CUDA init+ctx+PTX at **90 ms vs 8.3 s**. That matches our replacement-only
  8 × `0x20801702` (`m2h-interrupt-latency.md` §1, sequences 338–345, stock 0) and m2h's leading hypothesis, "stall
  progress serviced only by these ioctls" (§4.1).
- [D] Its top half matches m2h's stock leaf evidence: GR non-stall `0x400120` bit 1 W1C, LCE `0x104410+0x80*i` bit 1 W1C,
  PMC enables `0x160/0x164`, and MSI re-arm `0x88704 = 0` (m2h §2: `_nv041045rm` → `_nv033323rm`, `_nv039825rm`,
  `_nv039231rm`'s `0x88704` write). The provenance is a contributor's GP100 fix plus Nouveau, not REA
  (`gp102_nonstall.rs:6-16` @f9591725).
- Reuse: **adapt**. Import `gpu/gp102_nonstall.rs`(+tests) and `kernel/gp102_events.rs`, and gate GP106 the way
  `bd0f5924` gates GP104. The IRQ/event plumbing they call already exists in our fork (`kernel/irq.rs`,
  `nv_rs_rmapi_engine_events[_later]` in `ga10x_events.rs`). Verify GP106's PTOP rows and LCE present mask (#554 assumes
  `0x0f`), then validate against m2h's Unicorn MC fixture at chip 0x20 before a hardware A/B (target 0 polls, as stock).

## 6. Revised effort after integration [I]

Assumptions: the REA gate stays as AGENTS.md requires; one engineer/agent-day ≈ one worker round plus orchestrator
review; hardware rounds in the VFIO lab.

| Milestone | Before this audit | After integration | What changes |
|---|---|---|---|
| **M7 GDDR5 MCLK** | open-ended. Builder REA stopped at the ClockManager runtime-state boundary (m7b) | **Framework port: 3–4 d** (Step model, SEQ runner, latch/teardown rules from #476/#554, rewritten against our `gp106_boost` ClockHardware). **REA builder to bit-exact family 2/3/14/4/5: still 1.5–3 wk.** #554 removes the open question of host pre/post steps (identical on GP106) and shows families 2 and 14 are board-invariant apart from FBP count. Remaining REA: timing words, mux bits, entry state, the display bracket, the SEQ envelope (§2.4). **Plus 2–4 hardware rounds** | A trace-replay shortcut (GP106 seq-12/13/14 + host steps, like #554) would take ~1 wk to first hardware, but violates AGENTS.md §1 unless the user explicitly accepts trace-derived logic (README B1 precedent) |
| **M5 board power** | T-M5B4: 30 bytes unexplained, inputs unknown | **4–6 d offline + 1 hardware round** for monitor-only telemetry. 0x2a solved (inputs = EXTDEV INA3221 @ port 2/0x40); 0x27 slot 0 understood. 23 bytes still need REA (0x27 header and type-7 slots 5/6, 0x29 ×10) | Policy upload (0x26/0x29) stays out until the cap contract is REA'd (m5b3) |
| **M6 Boost 3.0** | blocked on M5 | **5–8 d after M5 monitor-only** (governor shell port + GP106 parameters + rel_vfe monitor confirmation) **+ 2–3 hardware rounds** (soak, thermal-net trip test, fault injection). REA of stock's perf loop for parity: +1–2 wk, separate | — |
| **MSI / 0x20801702** (M2) | m2h proposed a proven-leaf opt-in | **2–3 d + 1 hardware A/B** | Highest value per effort in this audit |
