# M6B2: GP106 M6-Core Boost Slice (Opt-In)

Target: NVIDIA GeForce GTX 1060 6GB (`10de:1c03`, subsystem `1458:3716`), GP106 (chip HAL `0x20`).
Reference binary: `nv-kernel.o_binary` 580.178.04 (`nvk580.dis`).
Implementation scope: offline code + host tests; no hardware, no `/dev/nvidia*`, no module loading.

Evidence tags:
- **[D]** static disassembly (`nvk580.dis` of `nv-kernel.o_binary`, documented in [m6a-clock-rea.md](m6a-clock-rea.md) & [m6b1-parsers.md](m6b1-parsers.md))
- **[E]** original 580.178.04 instructions executed under Unicorn (`tools/gp106/clock_perf_hal_diff.py`)
- **[A]** call-site / control-flow order derived from disassembly
- **[O]** observed stock 580.178.04 behaviour or decoded `vbios-prom.rom` (`86.06.0E.00.6D`)
- **[I]** inference

---

## 1. Admission & Prerequisites

- Module parameter `gp106_boost` (`bool`, mode `0400`, default `0`) in `kernel-open/nvidia/gpu_owner.c` / `gpu_owner.h`.
- Enforced by `nv_rs_core::gpu::gp10x_pmu_admission::gp106_boost_admitted`:
  - Requires `ChipId::Gp106`, `gp106_pmu=1`, and `gp106_vbios_prom=1`.
  - If `gp106_boost=1` without `gp106_pmu=1` and `gp106_vbios_prom=1`, refuses with bring-up note `0x4c47_01f0` (`1` = missing `gp106_pmu`, `2` = missing `gp106_vbios_prom`, `3` = missing both) and leaves clocks at boot defaults.
  - GP107 (`gp107_pmu_runtime_clock_control`) and GP102 behaviour are unchanged.

---

## 2. 580 Evidence for Payloads, Command IDs, Order & Registers

| Step | 580 Source / Evidence | Unit / Cmd / Surface / Register | GP106 Implementation |
|---|---|---|---|
| PMU LS image | `_nv052098rm` (`0x1143768`) `[E]` | Identical PMU LS image across GP106 and GP107 `[E]` | `gp10x_pmu_admission::GP106` + `gp107_pmu::Session` |
| PROM acquisition | `_nv059933rm` source 3 + `_nv059988rm` (`124c`/`1250`) `[D]` | `nv_rs_rom_lab_copy` + `prom_pointers` (`0x11000`, `0xf000` `[O]`) | `gp106_vbios::copy_prom_image` -> `BoardGroups::from_gp106_prom` |
| VFE upload | `P+0x20` (`_nv000251rm` / `_nv060933rm` / `_nv060918rm`) `[D]` | Unit `0x13`: class `0x19` (`0x1a23b0`), class `0x1a` (`0x15a2a0`) `[D]`, `[E]` | `ClockVfe::from_rom_translated` -> `VFE_GROUPS` |
| VOLT upload & load | `OBJVOLT` identical `[E]`; `_nv060941rm` / `_nv060968rm` / `_nv060945rm` `[D]` | Unit `0x0e`: `0x13` (`0x1e4b50`), `0x12` (`0x1e5770`), `0x14` (`0x1e5360`), `VOLT_LOAD` (`0x0e/0x01`), `VOLT_RAIL_GET_VOLTAGE` (`0x0e/0x03`) `[D]`, `[E]` | `gp107_voltage::serialize_groups` (`P+0x68/6c/70 < 0xf000` `[O]`) -> `BoardGroups::load_voltage` |
| THERM upload | `Therm` identical `[E]`; `P+0x14/48` (`_nv059422rm`) `[D]` | Unit `0x14`: `0x22` (`0x03c4b0`), `0x23` (`0x0394b0`) `[D]`, `[E]` | `ClockThermal::from_rom_translated` -> `THERMAL_GROUPS` |
| CLK upload & VIN load | `ClockManager` programming slots identical `[E]`; `C+0x08/0c/10/14/18` `[D]` | Unit `0x0d`: classes `1..=6` (`0x079d30`, `0x07f3f0`, `0x079500`, `0x07ebc0`, `0x08a370`, `0x07cfa0`), `CLK_LOAD` (`0x0d/0x0a`, subtype 2) `[D]`, `[E]` | `ClockDomains::from_rom_translated`, `ClockPrograms::from_rom_translated`, `gp107_clock_vin`, `gp107_clock_fll` (`FllTableFormat::GP106`), `gp107_clock_points`, `gp107_clock_control` (`ControllerTableFormat::GP106` -> empty `BOARDOBJGRP_E32`) |
| VFE activate & VF curve read | `_nv050799rm` (`0x8675e0`) `[D]` | `VFE_LOAD` (`0x13/0x02`, `size 0x14`, `[0x10]=1`), class `0x05` copy-out at `0x0b8c50` `[D]`, `[E]` | `BoardGroups::set_vfe_active(..., true)` -> `BoardGroups::read_clock_curve` |
| P0 target computation | `_nv000271rm` (`0x282a20`), `_nv013055rm` (`0x27ea40`, `P+0x38` `header_len=0x10`), `_nv021164rm` (`api_mask` domain resolution), `_nv020084rm` (`0x1d73b0`) `[D]` | `P+0x00` P0 bounds + `P+0x38` `boost_index` 14-bit `nominal` + `GPC2CLK`/`XBAR2CLK`/`SYS2CLK` resolved by `api_mask` + evaluated VF curve `[D]` | `gp107_clock_transition::gp106_boost_operating_point` (bounded by `P0.gpc.min_mhz..=P0.gpc.max_mhz`; logic-rail voltage from GPC VF point only; no MCLK/video VF lookup) |
| Voltage pre-raise & verify | `_nv050280rm` (`0x894ed0`) -> `_nv060973rm` (`0x9c6060`) `[D]`, `[A]` | `VOLT_SET_VOLTAGE` (`0x0e/0x05` validate + `0x0e/0x02` set, `size 0xd8`), verify PWM_VID `0x20340`/`0x20344` + `0x0e/0x03` `[D]`, `[O]` | `BoardGroups::set_verified_voltage` |
| Core-domain clock program & verify | `_nv050280rm` -> `_nv021137rm` -> `_nv021141rm` -> `_nv020470rm` `[D]`, `[A]` | `0x0d/0x0b` programs **only** `GPC2CLK` (`0x001000`), `XBAR2CLK` (`0x004000`), and `SYS2CLK` (`0x008000`); FLL readback `0x1e0200/0x1e0600/0x136400/0x136e00` (`+0x58`) `[D]`, `[E]` | `BoardGroups::request_fll` -> `BoardGroups::verify_fll` (MCLK `0x000010` stays at P8, no video/PCIe/fan/power writes) |
| Thermal guard | `_nv059302rm` (`0x20460 + 4*provider`), `_nv016168rm`, VBIOS `P+0x50` `[2]` `[D]`, `[O]` | Sample `0x20460`, target `83 °C` (`0x0a60/32`), max `92 °C` (`0x0b80/32`) `[O]` | `gp106_therm::ThermalGuard` sampled on every `service_runtime_clock`; trips & restores boot clocks/voltage above `92 °C` or on any PMU/sensor error |

---

## 3. Bring-Up Notes (`0x4c47_01f0..01f5`)

| Note | Meaning |
|---|---|
| `0x4c47_01f0` | `gp106_boost` admission: `1` = admitted; on refusal: `1` = missing `gp106_pmu`, `2` = missing `gp106_vbios_prom`, `3` = missing both |
| `0x4c47_01f1` | Computed GP106 target `GPC2CLK` in kHz |
| `0x4c47_01f2` | Verified target logic-rail voltage in mV |
| `0x4c47_01f3` | Thermal guard state: `1` = armed (`max=92 °C`), `2` = tripped on overtemperature, `3` = tripped on PMU/sensor fault, `0` = disarmed & restored at teardown |
| `0x4c47_01f4` | Thermal guard trip temperature (°C) or `NvStatus` on sensor read fault |
| `0x4c47_01f5` | GP106 boost failure or refusal reason (`0x5642_0001` = bad BIT `'B'`, `0x5642_0002` = VBIOS version != `86.06.0E.00.6D`, `0x5642_0003` = PCI subsystem != `1458:3716`, else `NvStatus` or negative errno) |
| `0x4c47_01f6` | `ThermalVid::from_groups` (`status`) or `expected_duty` (`0x0100_0000 \| status`) failure in `apply_runtime_clock` |
| `0x4c47_01f7` | `read_vid` failure (`status`) or `expected_duty(initial_uv) != duty` mismatch (`duty`) |
| `0x4c47_01f8` | `read_fll_requests_checked` failure: `(check << 24) \| (fll_id << 20) \| val` (`check=1` `frequency_scale`, `2` `control & FLL_LOCK_ENABLED != FLL_LOCK_ENABLED` with `control`, `3` `coefficient == 0` with `request`, `4` `(request >> 2) & 3` not in `1\|3` with `request`, `5` GPC0!=GPC1 `gpc1_khz`, `6`/`7` BAR0 PRI read error) |
| `0x4c47_01f9` | `read_logic_voltage` (`0x0e/0x03`) failure (`status`) |
| `0x4c47_01fa` | Baseline vs target check mismatch: observed `initial_uv` (µV) |
| `0x4c47_01fb` | Baseline vs target check mismatch: observed `initial.gpc_khz` (kHz) |
| `0x4c47_01fc` | `ClockPstates::from_rom_translated` failure (`status`) |
| `0x4c47_01fd` | `ThermalGuard::arm` / `therm_provider` failure (`status`) |
| `0x4c47_01fe` | `RuntimeClock::allocate` failure (`status`) |
| `0x4c47_01ff` | GP106 failure-path baseline restore: `0` = FLL + voltage restored, `0x0100_0000 \| status` = FLL restore failed, `0x0200_0000 \| status` = voltage restore failed, `2` = invalid baseline VID |

---

## 4. Proposed Hardware Run (VFIO Guest)

Command parameters (disposable VFIO VM only):
```text
gp106_pmu=1 gp106_vbios_prom=1 gp106_boost=1
```

Expected values vs stock 580.178.04:
- **Boot / idle:** core `139–600 MHz`, memory `405 MHz` (P8).
- **Under CUDA workload (M6-core):**
  - `clock_khz`: rises from boot to the VBIOS-bounded P0/VPState target (`>= 1,506,000 kHz` GPC/core, `<= P0.gpc.max_mhz`; stock Boost 3.0 peaks at `1,809,500 kHz` `[O]`).
  - `mem_clock_khz`: stays at `405,000 kHz` (P8) until M7 GDDR5 MCLK.
  - `0x20340`/`0x20344`: PWM_VID duty matches `target_uv` (within `300–1,300 mV`).
  - Teardown/unbind: `0x4c47_01f3 = 0`, FLLs and PWM_VID restored to boot baseline.

---

## 5. Risks & Open Uncertainties

1. **`P+0x50` binary parser not yet REA'd:** `m6a-clock-rea.md` §5 established the exact `P+0x50` policy `[2]` thresholds (`target=83 °C`, `min=60 °C`, `max=92 °C`) from `vbios-prom.rom`, but not the `P+0x50` table header/stride offsets. The guard uses those REA-verified constants directly rather than guessing unverified struct offsets.
2. **VPState `boost_index` (`3012 MHz` = 1506 MHz) vs Boost 3.0 peak (`1809.5 MHz`):** `gp106_boost_operating_point` follows `gp107_clock_transition::boost_operating_point` using `_nv013055rm`'s `boost_index` (`0` -> 1506 MHz base/boost floor on this VBIOS) rather than pushing to `P0.gpc.max_mhz` without a power-limit controller (`PMGR` `0x18`).
3. **Host validation pending:** Per task rules, `cargo`/`make`/`nix` were not executed in this worker session and must be run by the orchestrator (`NV_RS_GP106_VBIOS=<path>` for the board-image tests).
4. **First hardware run (`1bfce793`) root cause:** `gp106_boost_operating_point` set `LogicRail.minimum_uv = target_uv` (`762,500 uV`), making `apply_runtime_clock`'s `initial_uv < minimum_uv || initial_uv >= target_uv` check vacuously fail with `INVALID_STATE` (`0x40`).
5. **Second hardware run (`c60e0c60`) findings:**
   - `0x4c47_01f8 = 0x40`: `read_fll_requests` failed with `INVALID_STATE` (`0x40`). HAL diff (`m6a-clock-perf-hal-diff.json` `[E]`) confirms `ClockManager` `+0x1f8` (`_nv020470rm`), `+0x200` (`_nv020084rm`), and `+0x208` (`_nv021141rm`) are identical across GP106 (`0x20`) and GP107 (`0x21`), while `+0x668` is stubbed (`_nv019804rm`) on GP106/GP102 (`gp102-power-reuse.md:101` notes NAFLL `control` bit 16 stays clear on desktop Pascal). Added sub-codes to `0x4c47_01f8` so the next run pinpoints the exact failing check and register value.
   - `0x4c47_01b6 = 0x40`: `verify_clock_state` failed even after `restore_gp106_baseline` (`0x4c47_01ff = 0`) because `VOLT_LOAD`/`CLK_LOAD`/`VFE_LOAD` initialize NAFLL control/mode bits from pre-PMU boot state, and `restore_gp106_baseline` ran unconditionally even though `apply_runtime_clock` had not touched clocks/voltage. Added `verify_clock_state_gp106` (checking PWM_VID `0x20340`/`0x20344` and 9-bit NAFLL request coefficients `(reg >> 4) & 0x1ff`, logging `0x4c47_01b7`/`0x4c47_01b4` on mismatch) and gated `restore_gp106_baseline` on `hardware_touched`.
6. **Third hardware run (`2d486670`) findings:**
   - `0x4c47_01f8 = 0x02300001` (`check=2`, `fll_id=3` GPC0, `control & 0xfffff = 0x1`): confirmed on silicon `[O]` that GP106 NAFLL `control` has bit 0 (`ENABLE`) set and bit 16 clear (matching `ClockManager+0x668` stub `_nv019804rm` `[E]` and desktop Pascal GP102 `[O]`). Updated `read_fll_requests_checked` / `verify_fll` to require `control & 1 == 1` on GP106 (GP107 `0x0001_0001` unchanged).
   - `ActiveAcrCycle::restore` (`gp107_firmware.rs:2612`) was still calling GP107's `verify_clock_state`, turning `StartError::Init` into `Fatal` (`0x4c47_01b6 = 0x40`); updated it to call `verify_clock_state_gp106` on `ChipId::Gp106`.
   - Updated `try_gp106_pmu_session` so a clean boost fallback (`Fallback` / prep failure) logs `0x4c47_01f5` and falls back to the normal `gp106_pmu` session (or SEC2) so the GPU still registers. Only `Fatal` (failed restore/verify) stops the GPU.
