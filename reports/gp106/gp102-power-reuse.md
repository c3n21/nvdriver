# GP102 power/clock/thermal stack (#476/#483/#530): reuse for GP106 GTX 1060 6GB

Scope: analysis only. No hardware, no `/dev/nvidia*`, no build, no `validate_all.sh`.
All line numbers are in the #530 worktree
`<worktree of pr/530>`
(HEAD f4719d0b) unless prefixed `pr545:`. Paths below are relative to that worktree.

## 0. Headline findings

- **Evidence base is not REA.** Every GP102 commit (2a23f9d5..f4719d0b) cites Linux v6.8 Nouveau,
  nvgpu@1ae0167 (`gp106/*`), open-gpu-doc, envytools, live observation on one EVGA 1080 Ti
  (VBIOS 86.02.39.00.90), and an *owner-approved mmiotrace of stock 580.178.04*
  (`reports/original-mmiotrace-gp102-mclk-p0-summary.json`, raw 122/442 MB traces not committed).
  Module headers state explicitly "No NVIDIA binary or firmware was disassembled or decompiled"
  (`src/nvidia/src/gpu/gp10x_mclk_p0.rs:12-17`, `gp10x_boost3.rs:11-13`). By contrast the #332 GP107
  boost (e17583e9) is REA-derived (`_nv058095rm`, `_nv013024rm`, `_nv000184rm` … in
  `pr545:src/nvidia/src/gpu/gp107_boost.rs:3-5`, `gp107_clock_domains.rs:3-5`, `gp107_clock_control.rs:14`).
  Under AGENTS.md §1 any GP106 port must first redo the REA step; the GP102 stack is a map, not parity evidence.
- **No equivalents in #545.** `git range-diff 8fc01286..pr/530 master~6..pr/545`: commits 8–32 of the
  530 stack (2a23f9d5 … f4719d0b) have no counterpart; 562c8863 ≈ e17583e9 (#332, modified), 38e29d9f ≈ 0f175d8c,
  2ee66a21 ≈ 61fa80e0, 53d66d65 ≈ b2e9681d, da62fb6d dropped (superseded by 2049a768). Grep of pr545 confirms
  none of `decode_nafll_khz`, `restore_clock_and_voltage`, `assemble_prom_image`, `turbo_boost_clock`,
  `poll_legacy_hwmon_locked`, VIN 0x21658.. exist; `pr545:gp107_clock_vfe.rs:9` still has `MAX_VARIABLES = 9`.
- **#545 runs signed-PMU boost on GP107 only.** `pr545:src/nvidia/kernel/adapter_start.rs:2454`
  (`profile.id == Gp107 && try_gp107_runtime_clock(..)`), and `pr545:src/nvidia/kernel/gp107_firmware.rs:1999-2016`
  `prepare_runtime_clock()` hard-codes `prepare_image(ChipId::Gp107, ..)` and ACPI `_ROM` only
  (`BoardGroups::from_acpi`). GP106 currently stays at boot clocks.

## 1. Per-commit inventory

Legend: Gate = how the code is scoped; Val = validation recorded in the commit / code.

| Commit | Adds | Files | Params | Gate | Val |
|---|---|---|---|---|---|
| **e17583e9** (#332, pr545) | Full GP107 signed-PMU CUDA boost: VFE/FLL/VIN/voltage/pstate/thermal from board VBIOS, clock tick, rollback | 35 files, +8315; core `gp107_clock_*.rs`, `gp107_voltage.rs`, `gp107_boost.rs`, kernel `gp107_pmu.rs` (+1885), `gp107_firmware.rs` | `gp107_pmu_runtime_clock_control` (bool, default true, `pr545:kernel-open/nvidia/gpu_owner.c:94-97`) | `ChipId::Gp107` (`pr545:adapter_start.rs:2454`); ACPI `_ROM` | REA (`_nvXXXXXXrm` refs), host tests (`gp107_pmu_wpr_tests.rs`, `pmu_fbq_tests.rs`), HW test `tests/hardware/gp107_cuda_controls.py`, `gp107_cuda_clock.c` |
| **2a23f9d5** | VBIOS shape widening: VIN GPC2..5 fuses (0x21658..0x21664, IDs 5..8), 34-byte FCT (0x22) beside 42-byte, VFE `MAX_VARIABLES` 9→15, VPState 2.0 16-byte header, `assemble_prom_image()` (PCIR/NPDS/NPDE walk, 0xe0 image after image 0, skip UEFI 0x03) | `gp107_clock_{vin,control,vfe,pstate}.rs`, `gp107_voltage.rs` (+287), `kernel/gp107_pmu.rs` | none | shape-based (accepts both GP102 and GP107 layouts), no chip check | Nouveau/nvgpu/open-gpu-doc; observed GP102 VBIOS only; 6 host tests + ignored live PROM test; `cargo test` 1120 pass |
| **5040aa4e** | `BoardGroups::from_prom()` BAR0 PROM 0x300000..0x340000 fallback; ACPI PCIR check relaxed from DID 0x1cba to vendor 0x10de/type 0; 8-entry FLL tracking (GPC0..5 0x1e0200+0x400·i, XBAR 0x136400, SYS 0x136e00); **drops** "boot P8 voltage ≥ P0 MCLK/video floor" check; enables `prepare_runtime_boost` for Gp102 | `kernel/adapter_start.rs`, `gp107_firmware.rs`, `gp107_pmu.rs` | none | `ChipId::Gp102 | Gp107` (`adapter_start.rs:1855-1880`; comment "GP104/GP106 remain at boot clocks until verified on hardware") | Observed GP102 only (FLL bases, ctrl bit16 clear, P8 0.700 V); fmt/clippy/test only |
| **3bc05482** | `ClockPstates::turbo_boost_clock()` reads VPState header byte 7 (factory boost row) when `header_len == 0x10`; transition prefers it | `gp107_clock_pstate.rs:14,122-138,214`, `gp107_clock_transition.rs:186`, `gp107_voltage.rs` | none | header length 0x10 (GP102 shape); GP107 0x12 unaffected | Observed GP102 VBIOS (row 2 = 3164 MHz GPC2CLK); unit tests |
| **39ca8836** | `decode_nafll_khz()` GP10x scale ndiv·405000/32 kHz vs GP100/GV100 ndiv·7500; non-GA10x hwmon poll → `poll_legacy_hwmon_locked` | `gp107_clock_fll.rs:44-60`, `kernel/ga10x.rs`, `kernel/rmapi_node.rs:1004` | none | `boot0_arch==0x130 && impl!=0` (all GP10x incl. GP106) | VBIOS FLL table ref=405 MHz mdiv=16 on 1080 Ti; cross-checked `%clock64`; 1 unit test |
| **229cce87** | `restore_clock_and_voltage()`: always attempt voltage restore after FLL restore failure; first error kept | `gp107_clock_transition.rs:237`, `kernel/gp107_pmu.rs` | none | generic | 2 host tests |
| **a4c30874** | `gp10x_mclk_p0.rs` (1079 lines): SEQ1..SEQ4 builders, 96-entry GDDR5X training pattern RAM, FBIO shadow bank preload, FBPA timing tables, REFMPLL/DRAMPLL decode + digest JSON | `src/nvidia/src/gpu/gp10x_mclk_p0.rs`, `gpu.rs`, `reports/original-mmiotrace-gp102-mclk-p0-summary.json` | none | module only | mmiotrace of stock 580 on 1b06, strap 0; host tests bit-identical to trace Cycle 1 |
| **8cf2f3b2** | Wire P8(405)↔P0(5508) switch into raise/restore via PMU unit SEQ (0x02); hwmon MCLK | `gpu_owner.c/.h`, `kernel/gp107_pmu.rs` (+380), `rmapi_node.rs` | **`gp10x_mclk_p0`** 0..3 (default 0, 0644, `gpu_owner.c:109-131`) | param + later scope guard | mmiotrace; nvgpu `gp106/clk_gp106.c:146-225` for decode |
| **9ae54a39** | Cold-boot FBPA/DRAMPLL/THERM/LTC writes (0x0206b8, 0x9a0000, 0x9a0280, 0x17e3a0, DRAMPLL_COEFF 0x132004=0x00011401, PAD_CAL 0x9a0b00=0x22222206, MRS14 0x9a035c=0x00e00000) + per-FBP training check 0x900974+fbp·0x4000 | `gp10x_mclk_p0.rs:37-51,521`, `gp107_pmu.rs` | — | inside mclk path | mmiotrace line refs; observed failure (ILLEGAL_INSTR) without them |
| **894224c9** | Fail-closed latch `mclk_restore_failed`; memory→core→voltage restore order | `gp10x_mclk_p0.rs`, `gp107_pmu.rs` | — | mclk path | host tests |
| **66b0b658** | Rate-limited pre-ack GR/FIFO/MMU/PMU fault capture; SEQ/boost notes | `rmapi_engine.rs:3279`, `gp107_pmu.rs` | — | later gated to Pascal + param≠0 (153ce984) | diagnostics only |
| **40a7f471** | Scope check before voltage raise; `mclk_touched` / `settle_mclk_operation` | `gp107_pmu.rs`, `gp10x_mclk_p0.rs:1024-1050` | — | — | host tests |
| **49a591ec** | Scope guard `gp102_strap0_scope()`: chip 0x132, **PCI ID 0x1b06_10de** via BAR0 mirror 0x088000, strap 0, 6 FBPs, fuse 0x021c00 sanity | `gp10x_mclk_p0.rs:970-1022`, `gp107_pmu.rs:2418-2440` | — | **10de:1b06 allowlist** | host tests; note: no positive GDDR5X check exists |
| **153ce984** | Make `gp10x_mclk_p0=0` behaviour identical to boost series (VFE deactivate, transport gate only while P0, telemetry reads gated to GP102+param) | `gp107_pmu.rs`, `rmapi_engine.rs`, `rmapi_node.rs`, `gp10x_mclk_p0.rs` | — | GP102 + param≠0 | host test |
| **a88a0353** | Infallible MCLK snapshot; 0x132128 counter restore on every exit | `gp107_pmu.rs`, `gpu_owner.c` | — | — | review fix |
| **48f5a0c7** | Judge training right after SEQ2 (before P0 post-writes); bounds/alignment hardening; static tables | `gp107_pmu.rs`, `rmapi_engine.rs`, `gp10x_mclk_p0.rs:193-230` | — | — | host tests |
| **d2ae605f** | Refuse any layout ≠ `TRACED_ACTIVE_SUBP0 = 0x3e` | `gp10x_mclk_p0.rs:981,1017-1020` | — | board-specific fuse layout | — |
| **3e7121e6** | Teardown last resort: replay SEQ3/4, require P8 readback (≤405 MHz+1%) before lowering rail | `gp10x_mclk_p0.rs:1125-1227`, `gp107_pmu.rs:2277` | — | latch set | host tests |
| **9bbf2f30** | Read-only hwmon `pwm1`; `decode_gm107_pwm_255` requires period 0x3e8; tach decode; DCB PWM inversion; host PTHERM PWM writes guarded off | `fan_cooler.rs:20-67,185`, `hwmon_adapter.c/.h`, `rmapi_node.rs`, `rmapi/gpu.rs` | — | `boot0_arch==0x130 && impl==0x2` (rmapi_node.rs ~1385) | no message; observed GP102 values (POST 0x3a7, load 0x328) |
| **b505f9ff** | PMU fan curve upload/unload via unit 0x12 (classes 0x16 cooler, 0x17 policy) | `gp10x_fan.rs` (new, 387), `gpu_owner.c`, `gp107_pmu.rs` | **`gp10x_fan_pmu`** 0/1/2 (`gpu_owner.c:133-136`) | param + `is_supported_device` = 1b06 (`gp10x_fan.rs:143-145`) | mmiotrace L779229-L780690, L1110730-L1110995 |
| **dea30e2f** | 1 Hz thermal safety net reading 0x20460; 84/90/91 C; publishes hwmon temp max/crit 84/91 | `gp10x_mclk_p0.rs:1229-1300`, `gp107_pmu.rs:2731-2790`, `rmapi_node.rs:1407`, `gpu_owner.c` | **`gp10x_thermal_trip_c`** (0=90 C, `gpu_owner.c:137-140`) | guard runs when `gp10x_mclk_p0≠0 || gp10x_boost3≠0` (module-global!, no chip check in `service_thermal_guard`); hwmon limits gated on GP102 impl | mmiotrace THERM class 0x24 L778169 |
| **a26aa79a** | clippy | — | — | — | — |
| **d3a12669** | Build unit-0x12 payloads from VBIOS BIT P+0x58/+0x5c tables with structural gates | `gp10x_fan.rs` (+1046/-307) | — | 1b06 + register match | host tests |
| **fb3870c7** | Gate on live SCI PWM period (540..2700) instead of table ratio; fan dry-run mode | `gp10x_fan.rs:32-43,147-158`, `gpu_owner.c`, `gp107_pmu.rs` | `gp10x_fan_pmu=2` | `EXPECTED_PWM_CONFIG` flags + `EXPECTED_THERM_REF 0x60` | host tests |
| **325b2a63** | Boost 3.0 governor: PMU CLK_LOAD (0x0d/0x0a), PERF VFE monitor (0x13/0x0d,0x0e), PMGR INA3221 (0x18), VF ladder, factory OC delta (BIT P+0x98) | `gp10x_boost3.rs` (new, 1374), `gp107_pmu.rs` (+738), `gp107_clock_domains.rs`, `rmapi_node.rs`, `gpu_owner.c` | **`gp10x_boost3`** 0/1 (0444, `gpu_owner.c:141-144`) | `gp102_boost3_in_scope` = 1b06 + arch 0x130 impl 2 (`gp10x_boost3.rs:310-316`) | mmiotrace L753760-L809692; stock `nvidia-smi` observations |
| **f4719d0b** | Real fail-closed step-down; fault/recovery policy; live VID PWM 0x20340/0x20344 for in0; -ENODATA on stale data | `gp10x_boost3.rs` (+691), `gp107_pmu.rs` (+484), `rmapi_node.rs`, `hwmon_adapter.c`, `gp107_voltage.rs` | **`gp10x_boost3_inject_fault`** 0..5 (test-only, `gpu_owner.c:145-149`) | same | Bug seen on 2nd 1080 Ti (ASUS 1043:85f1): PMGR 0xffff + RPC 0x56 → stuck at 1873 MHz/1050 mV; unit tests |

## 2. Component classification for GP106

| Component | Class | Justification |
|---|---|---|
| VBIOS table parsing: VIN 6-GPC fuses, FCT 34/42-byte, VFE ≤15 vars, VPState 16/18-byte, PROM assembly (2a23f9d5) | **(1) directly reusable** (+5 validation of GP106 VBIOS shapes) | Shape-driven, no chip check; fuse addresses come from nvgpu `fuse_gp106.c` itself. PROM fallback is *required* for a desktop GTX 1060 (no ACPI `_ROM`). Must still dump the Gigabyte 1458:3716 VBIOS and confirm header lengths / record strides fall in the accepted set. |
| `turbo_boost_clock` VPState byte 7 (3bc05482) | **(2) generalize + (5)** | Keyed on header length 0x10 = "GP102". Byte-7 semantics are inferred from one VBIOS, not REA. GP106 VBIOS may use 0x10 too; verify byte 6/7 rows map to base/boost (GTX 1060 6GB ref 1506/1708 MHz; Gigabyte OC differs). |
| Signed-PMU boost enablement (5040aa4e) | **(2) generalize** | Re-port onto pr545's `try_gp107_runtime_clock` (`pr545:adapter_start.rs:2375-2405,2454`) and `prepare_runtime_clock` (`pr545:gp107_firmware.rs:1999-2016`, hard-coded `ChipId::Gp107`, ACPI only). Needs chip-parameterized firmware selection (GP106 signed PMU/ACR images, SEC2 path already in pr545 `gp106_*`), PROM fallback. The dropped "boot V ≥ P0 floor" check is a global relaxation that also affects GP107 — re-justify via REA. |
| NAFLL/FLL (5040aa4e FLL list, 39ca8836 decode) | **(2) generalize + (5)** | FLL list is filtered by VBIOS FLL group (`kernel/gp107_pmu.rs:73-80,820-829`) so a 2-GPC GP106 reads only IDs 3/4 if its table says so; fallback default `index<2 || >=6` is GP107-shaped. Bases 0x1e0a00.. observed on GP102 only. 405 MHz/32 scale assumes VBIOS FLL ref 405 MHz/mdiv 16 — decode should read ref/mdiv from the table rather than constants. Validate GP106 GPC count (2 on 1060 6GB) and control-bit behaviour. |
| Voltage restore ordering (229cce87), fail-closed latch logic (894224c9, 40a7f471, 3e7121e6 structure) | **(1) reusable** | Pure control-flow, chip-agnostic, host-tested. |
| Signed PMU RPC transport / super-surface offsets (SEQ 0x206f60, fan 0x10650/0x11060, PMGR 0x1b6e0/0x132b0/0x203b0/0x38690) | **(6) unknown** | Offsets are layout of the *PMU firmware image's* super-surface; SEQ offset "verified on gp107-pmu.fw", the rest observed on GP102 trace. GP106 PMU ucode layout unknown → REA of 580 GP106 PMU descriptor required. |
| GDDR5X MCLK SEQ1..4 (a4c30874, 8cf2f3b2) | **(3) GP106-specific** | Entirely trace replay for GDDR5X 1b06 strap 0 (training pattern RAM, FBIO shadow bank, FBPA timings, DRAMPLL coeff for 5508 MHz, 6 FBPs). GDDR5 (1060: 8 Gbps = 2002 MHz WCK/4004 MHz CK-ish, 192-bit, 3 FBPs) needs entirely different scripts. Only the framework (script builder, SEQ RPC `build_seq_rpc`, scope guard, latch) carries over. |
| FBPA/DRAMPLL cold init (9ae54a39) | **(3) + (4)** | Values are VBIOS/strap/board derived for this card (PAD_CAL, MRS14 are DRAM-vendor/type specific). |
| Training verification (0x900974 + fbp·0x4000, `training_status_mask`) | **(2) generalize + (5)** | Register stride likely common to GP10x FBPA, but mask derives from 6 FBPs/`0x3e`; GP106 has 3 FBPs and a different subp layout. |
| MCLK readback/decode (`refmpll_khz`, `drampll_khz`, `mclk_reads_p8`) | **(2) + (5)** | From nvgpu `gp106/clk_gp106.c` — actually GP106-native open source; P8=405 MHz constant may hold but must be read on the 1060. |
| hwmon telemetry (39ca8836, f4719d0b, 9bbf2f30) | **(2) generalize** | Temp 0x20400/0x20460 and NAFLL decode are GP10x-generic; pwm1 decode requires period 0x3e8 (`fan_cooler.rs:20,41`) and GP102 impl gate; hwmon limits 84/91 are GP102-only gated. Replace constants by VBIOS-derived values. |
| PMU fan curve unit 0x12 (b505f9ff, d3a12669, fb3870c7) | **(2) + (4) + (5)** | Payload builder reads VBIOS BIT P+0x58/+0x5c (generic) but gates on 1b06 and `EXPECTED_PWM_CONFIG 0x190003e8`/`THERM_REF 0x60` observed on one board; surface offsets PMU-image dependent (6). Gigabyte Windforce 1060 has a different cooler, zero-RPM policy and possibly PWM period. |
| Thermal safety net 0x20460 (dea30e2f) | **(2) + (4)** | Sensor decode generic Pascal; 84/90/91 C thresholds are 1080 Ti VBIOS THERM policy values. GTX 1060 limits come from its own BIT P+0x50 table — must be parsed, not copied. **Hazard:** `service_thermal_guard` (`gp107_pmu.rs:2731-2745`) has no chip check; params are module-global. |
| Boost 3.0 governor (325b2a63, f4719d0b) | **(3) + (4) + (5)** | Hard 1b06 gate; INA3221 topology, power limits (125–350 W window, 250 W rated), 1.06875 V ceiling, 3974 MHz ceiling are 1080 Ti. GTX 1060 6GB is 120 W TDP (below `MIN_POWER_LIMIT_MW`), its power sensing topology on the Gigabyte board is unknown. Governor state machine and fail-closed policy (`execute_fail_closed_step_down`, `gp10x_boost3.rs:196`) are reusable after generalization. |
| GR fault capture (66b0b658) | **(1)** | Diagnostics; gated to Pascal + param. |

## 3. Hardcoded GP102 / 1080 Ti-board constants (do NOT transplant)

Frequencies / voltages / power
- `gp10x_mclk_p0.rs:1` 405 MHz P8 / 5508 MHz P0 GDDR5X; `:511`, `:705` (P5 810 MHz); `:1125` `MCLK_P8_KHZ=405_000`; `:1398` 5_508_000; `:521` `DRAMPLL_COEFF_P0=0x00011401` (275.4 MHz×20); `gpu_owner.c:125` param description.
- `gp10x_boost3.rs:82` `MAX_BOOST3_VOLTAGE_UV=1_068_750`; `:83` `MIN_BOOST3_VREL_UV=900_000`; `:85` `MAX_BOOST3_GPC2_MHZ=3974` (1987 MHz SM); `:86` `MAX_FACTORY_DELTA_KHZ=200_000`; `:88-90` power 125/250/350 W; `:91-92` thermal target 84 C / min 65 C; header `:21-23` 1961/1936/1847 MHz observations; `:840` rated 1582 MHz @ 843.75 mV; tests `:1495,1534,1567-1603` 3_164_000 kHz, 843_750/1_050_000 uV.
- `gp107_clock_pstate.rs:341,360` and `gp107_voltage.rs:736` test fixtures 3164 MHz (1582 SM); `gp107_clock_fll.rs:249` 1_582_031.
- 5040aa4e message: boot P8 0.700 V, P0 floor 0.78125 V, boost ≥0.800 V (observations behind the dropped check).
- `gpu_owner.c:143` param text "rated 1582MHz".

Thermal
- `gp10x_mclk_p0.rs:1236-1238` 84 / 90 / 91 C; `:1239-1241` 3 / 30 samples, 1 s; `rmapi_node.rs:1407-1412` publishes 84/91 to hwmon; `gpu_owner.c:139` default 90 C.

Memory topology / identity
- `gp10x_mclk_p0.rs:26` `FBP_COUNT=6`; `:28` `FBP_MASK`; `:973` `PCI_ID_GTX_1080_TI=0x1b06_10de`; `:981` `TRACED_ACTIVE_SUBP0=0x3e`; `:1007-1013` chip 0x132, strap 0; `:37-51` `FBPA_CG_INIT`, `PAD_CAL_CFG_STOCK 0x22222206`, `MRS14_STOCK 0x00e00000`; `:55` `FBIO_SHADOW_BANK_INIT` (72 writes); `:137` `TRAINING_PATTERN_BYTES` (96, GDDR5X); `:148,159,170` `FBPA_04XX_{SAFE,P0,P5}`; all SEQ builders `:439,523,711,870`.

Fan / PWM
- `gp10x_fan.rs:32-43` `PWM_CONFIG_REG 0x10eb10`, `EXPECTED_PWM_CONFIG 0x190003e8`, period bounds 540..2700 (27 MHz XTAL assumption), `THERM_REF_REG 0x204b0`, `EXPECTED_THERM_REF 0x60`; `:143-145` 1b06 allowlist; `fan_cooler.rs:20` `GP102_EXPECTED_PWM_PERIOD 0x3e8`, `:41` hard check.

Clock topology
- `kernel/gp107_pmu.rs:37-49` 6-GPC FLL bases 0x1e0200..0x1e1600, XBAR 0x136400, SYS 0x136e00 (GPC2..5 "observed on GP102 only"); `:813` "ctrl bit 16 stays clear on GP102"; `:242-245` VIN GPC2..5 fuse reads 0x21658..0x21664; `gp107_clock_fll.rs:56-57` 405 MHz/32 scale.

PMU firmware-image layout (may differ per chip ucode)
- `gp10x_mclk_p0.rs:21-25` SEQ surface 0x206f60..0x207a00, unit 0x02; `gp10x_fan.rs:14-30` unit 0x12, surfaces 0x10650/0x11060; `gp10x_boost3.rs:41-78` CLK 0x0d/0x0a, PERF 0x13/0x0d/0x0e (0x214/0x54 B), PMGR 0x18 + surface offsets 0x1b6e0, 0x132b0, 0x203b0, 0x38690; INA3221 at I2C port 2 addr 0x40, 5 mΩ shunts (header `:19-20`).

Scope gates that assume 1080 Ti
- `gp10x_boost3.rs:310-316`, `gp10x_mclk_p0.rs:1005-1022`, `gp10x_fan.rs:143`, `rmapi_node.rs` GP102 impl gate for hwmon limits/pwm (`boot0_impl == 0x2`), `adapter_start.rs:1855-1880` (Gp102|Gp107 boost).

## 4. Cherry-pick trial onto #545

Worktree: `<trial worktree: pr/545 + cherry-picks, not kept>`
(`git worktree add --detach … pr/545`, then `cherry-pick -x` of 2a23f9d5..f4719d0b in order).
Method: plain cherry-pick; on conflict record files/hunks, abort, redo with `-X theirs` so later
commits could be tested. **Left in place, detached at beb24a18, 25 commits on top of pr/545, clean tree, no markers.**
It is a *textual* hybrid only: not compiled (no cargo/rustup on this host's PATH; not attempted via nix) and
known semantically broken (see below). Nothing pushed; main checkout and other worktrees untouched.

| Commit | Result | Conflicting files (hunks, conflict-diff lines) |
|---|---|---|
| 2a23f9d5 | clean | — |
| 5040aa4e | **conflict** | adapter_start.rs (1, 70), gp107_firmware.rs (1, 43), kernel/gp107_pmu.rs (9, 335) |
| 3bc05482 | clean | — |
| 39ca8836 | conflict | kernel/ga10x.rs (1, 31) |
| 229cce87 | conflict | gp107_pmu.rs (1, 76) |
| a4c30874 | conflict (trivial) | src/nvidia/src/gpu.rs (1, 13) — module list |
| 8cf2f3b2 | **conflict** | gp107_pmu.rs (4, 192) |
| 9ae54a39 | clean | — |
| 894224c9 | conflict | gp107_pmu.rs (3, 158) |
| 66b0b658 | conflict | gp107_pmu.rs (1, 73) |
| 40a7f471 | conflict | gp107_pmu.rs (1, 53) |
| 49a591ec, 153ce984, a88a0353, 48f5a0c7, d2ae605f, 3e7121e6 | clean* | — |
| 9bbf2f30 | conflict | hwmon_adapter.c (2, 76), hwmon_adapter.h (1, 16), fan_cooler.rs (3, 137) |
| b505f9ff | **conflict** | gp107_pmu.rs (6, 288) |
| dea30e2f | conflict | gp107_pmu.rs (1, 51) |
| a26aa79a, d3a12669, fb3870c7 | clean* | — |
| 325b2a63 | **conflict** | gpu_owner.c (3, 89), gpu_owner.h (1, 17), gp107_pmu.rs (4, 488) |
| f4719d0b | conflict | hwmon_adapter.c (3, 77), gp107_pmu.rs (2, 97) |

\* clean only because earlier conflicts were force-resolved toward #530; on a real port they may conflict too.

Severity
- **Core (`src/nvidia/src/gpu/*`) ports almost cleanly**: 2a23f9d5, 3bc05482, gp10x_mclk_p0.rs, gp10x_fan.rs, gp10x_boost3.rs
  are new or lightly touched files. Only `fan_cooler.rs` (9bbf2f30) and `gpu.rs` mod list conflict.
- **Kernel glue is a rewrite, not a merge**: `kernel/gp107_pmu.rs` conflicts in 13 of 25 commits (~1,800 conflict lines).
  #545 restructured the runtime clock path (#332's final form: `prepare_runtime_clock` / `run_runtime_with_clock` /
  `RuntimeClockControl`, `pr545:gp107_firmware.rs:1999-2111`, `adapter_start.rs:2375-2470`), while #530 uses the older
  `prepare_runtime_boost` / `prepare_board` / `set_chip_dir` API. The hybrid references `set_chip_dir`
  (`trial530:src/nvidia/kernel/adapter_start.rs:2517`) and `prepare_runtime_boost` (`:2535`), neither of which exists in
  #545, and duplicates the Pascal runtime branch after `try_gp107_signed_runtime` (`:2495`).
- C shim: `gpu_owner.c/.h` param block and `hwmon_adapter.c` diverged (moderate, mechanical).
- Recommended route: port core modules as-is (behind existing gates), then re-implement 5040aa4e + param wiring + tick
  services against #545's `RuntimeClockControl`, chip-parameterizing `prepare_runtime_clock` instead of reviving `prepare_runtime_boost`.

## 5. GDDR5X-specific vs memory-type-agnostic

GDDR5X / 1080 Ti-specific (must not be used on GDDR5 GP106):
- All of `gp10x_mclk_p0.rs` script content: SEQ1..SEQ4 builders, `TRAINING_PATTERN_BYTES` (96-entry GDDR5X pattern RAM), `FBIO_SHADOW_BANK_INIT`, `FBPA_04XX_*` timing tables, `DRAMPLL_COEFF_P0`, `PAD_CAL_CFG_STOCK`, `MRS14_STOCK` (MRS14 is a GDDR5X mode register), P5 810 MHz intermediate step, `TRACED_ACTIVE_SUBP0`, `FBP_COUNT=6`.
- Scope guard explicitly states no positive GDDR5X detection exists; exclusion relies on the 1b06 PCI ID (`gp10x_mclk_p0.rs:996-1001`). Nouveau reads memory type from VBIOS M0203 table indexed by strap (`nvkm_fb_bios_memtype()`); a GP106 port should add that positive check.

Memory-type-agnostic (reusable framework):
- SEQ RPC envelope `build_seq_rpc` (`:243`), PMU unit 0x02 path, script word builder/writer, alignment checks.
- `refmpll_khz`/`drampll_khz`/`mclk_khz`/`mclk_reads_p8` decoders (`:252-290,1133`) — sourced from nvgpu `gp106/clk_gp106.c`, i.e. GP106-native open source.
- Fail-closed state machine: `settle_mclk_operation`, `mclk_scope_decision`, `restore_mclk_clock_and_voltage`, `teardown_last_resort` (`:1024-1227`).
- Thermal guard state machine (`ThermalGuard`, `:1266`), with thresholds parameterized.
- Per-FBP training-status poll pattern (stride 0x4000) — mask must be derived from GP106 FBP/subp fuses.

Evidence relied on (none is REA of the 580 binary)
- Nouveau v6.8: `bios/{pcir,npde,image,base,vpstate,shadowrom,extdev,i2c,iccsense,fan,gpio}.c`, `therm/{g84,gm107,gp100}.c`, `pci/nv40.c`, `pmu/gp102.c`, `acr/gp102.c`.
- nvgpu@1ae0167 (CTCaer switch-l4t fork): `hw_fuse_gp106.h`, `fuse_gp106.c`, `ctrlclkavfs.h`, `bios.h`, `clk_freq_controller.c`, `vfe_var.c`, `bios_gp106.c`, `clk_gp106.c`, `mclk_gp106.c`, `hw_trim_gv100.h`, `gpmuifboardobj.h`. Note nvgpu's `gp106/mclk_gp106.c` is the obvious open-source lead for a GP106 *GDDR5* MCLK switch (nvgpu targeted GP106 dGPUs); verify its memory type and use only as a map for REA.
- open-gpu-doc BIT / Virtual P-state table docs; envytools `docs/nvrm/pmu/seq.rst`.
- Original-driver mmiotrace on 1b06 (owner-approved, per digest `owner_approved: true`); AGENTS.md §2 says any mmiotrace needs explicit user confirmation, and a GP106 trace would be a new experiment requiring it.
- Live observations on two 1080 Tis (EVGA 1b06 / ASUS 1043:85f1) and stock `nvidia-smi`.

## 6. Top risks for a GP106 port

1. Module-global params: `gp10x_mclk_p0`, `gp10x_boost3` enable the thermal guard on every Pascal GPU with GP102 84/90/91 C thresholds (`gp107_pmu.rs:2737-2745`); a mixed 1080 Ti + 1060 host gets GP102 policy on the 1060.
2. Super-surface offsets / PMU unit layouts are firmware-image specific; an off-by-layout upload to GP106 PMU is silent corruption of PMU state → REA of GP106 PMU descriptors before any RPC.
3. The 5040aa4e relaxation of the boot-voltage ≥ P0-floor check is global and unproven by REA.
4. Boost3 power window (125–350 W) and INA3221 topology refuse or mis-model a 120 W 1060; do not just widen limits.
5. GDDR5 MCLK switch has no trace/REA basis yet; without it a GP106 stays at P8 405 MHz MCLK (functional but slow) — prefer that over guessing.
6. The kernel glue must be rewritten against #545's runtime-clock API; textual cherry-pick yields non-compiling code.
