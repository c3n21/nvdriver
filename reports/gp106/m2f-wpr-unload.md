# GP106 M2f: ACR Unload / WPR Teardown Analysis & Fix

Tags: `[D]` static disassembly of `nv-kernel.o_binary` (580.178.04) and `gp102/acr/ucode_unload.bin`, `[O]` observed VFIO guest `dmesg.txt` / `gp106-acr.fw`, `[A]` static code analysis, `[I]` inference.

## 1. 580.178.04 GP106 (Chip HAL `0x20`) ACR Unload REA

- `[D]` `OBJACR+0x108` (`acrStateUnload`, `_nv016733rm` at `0xc98080`): `xor %eax, %eax; ret` (no-op returning `NV_OK`).
- `[D]` `OBJACR+0x128` (`_nv016962rm` at `0xa3b4f0`) -> `OBJACR+0x130` (`_nv016972rm` at `0xa3f470`):
  - Checks `OBJACR+0x391` (`0` on HAL `0x20` via `_nv005809rm` at `0xc9a770`), `PMU+0x9a2`, `OBJACR+0x150` (`_nv016745rm` at `0xa400c0`, region 1), then calls `OBJACR+0x1f0` (`_nv016905rm` at `0xa3cd60`) with image type `6` (ACR unload).
  - In `_nv016905rm` (`0xa3d53b`), for chip HAL `0x20`: `OBJACR+0x383`, `+0x384`, `+0x379`, `+0x378` are clear and `OBJACR+0x2d0..0x2f8` (`_nv016852rm`, `_nv016837rm`, `_nv016843rm`, `_nv016835rm`, `_nv016832rm`, `_nv016830rm`) all return `NULL` (`0`).
- `[O]` `gp106-acr.fw` (`reports/gp106/gp106-acr-firmware.json`) contains bundles `0x1143150` (HS ACR load), `0x11401d8` (ACR bootloader), `0x1143768` (PMU), and `0x11404c8` (SEC2); it has no HS ACR unload ucode.
- `[D]` 580's `OBJACR+0x150` (`_nv016745rm`, `src/nvidia/src/gpu/acr_wpr_region.rs`) reads `NV_PFB_PRI_MMU_WPR_INFO` (`0x100cd4`) indices `2..5` (`(val >> 4) << 12`) and treats `end < start` (`hi < lo`) as disabled/empty (`start = 0`; e.g. `100cd4=fffe02,3` in `acr_unload_tests.rs`), rather than requiring `(0, 0)`.
- `[D]` 580's `OBJACR+0x158` (`_nv016730rm` at `0xa40fb0`) reads `MAILBOX0` (`+0x40`) and returns `NV_OK` (`0`) only when `MAILBOX0 == 0`; any non-zero `MAILBOX0` is an error code.
- `[A]` Summary of 580 on GP106: 580 does not ship an HS ACR unload binary for GP106 and keeps WPR until GPU reset. `nvdriver` (`src/nvidia/kernel/gp107_firmware.rs`) runs `linux-firmware` `gp102/acr/ucode_unload.bin` + `gp102/acr/unload_bl.bin` on `PMU` so the GPU can be unbound and `rmmod`ed without a reset.

## 2. Divergence in `nvdriver` (`src/nvidia/kernel/gp107_firmware.rs`)

- `[O]` Both the `gp106_pmu=1` path and the plain `linux-firmware` path share `ActiveAcrCycle::prepare`, `ActiveAcrCycle::stop`, `restore_acr_transaction`, and `unload_protection` in `src/nvidia/kernel/gp107_firmware.rs`, and both log `4c470033 = 0x1d`, `4c47003f = 1`, `4c4701bf = 0xfffffffb` (`-5`) on `unbind`.
- `[D]` Inspecting `gp102/acr/ucode_unload.bin` (`3328` bytes; `ns_code=0..0x100`, `sec_code=0x100..0xa00`, `dmem=0xa00..0xb00`):
  - It accesses `0x100cd8` (`0x213..0x23a`), `0x021254` (`0x24d`), `0x100cd4` (`0x262..0x26c`), `0x087a4c` (`SEC2 + 0xa4c` at `0x2c1`), `0x087a48` (`SEC2 + 0xa48` at `0x2df`), and `0x10e5f8` (`0x33b..0x365`).
  - At `0x29b` (Falcon `0x0f 0x1d`), `$r15 = 0x1d` is an early-error return code, and `gp107_firmware.rs:997` previously expected `0x1d` rather than `0` (and rejected `0`).
- `[A]` Two unload-path bugs in `gp107_firmware.rs`:
  1. `restore_acr_transaction` disabled `SEC2` in `PMC_ENABLE` (`masked_write(PMC_ENABLE, sec2_mask, 0)`) **before** calling `unload_protection`, making `SEC2` PRI registers (`0x087a48` / `0x087a4c`) unreachable while `ucode_unload` runs on `PMU`.
  2. `restore_acr_transaction` checked `wpr_bounds(aperture.guard)? != before` instead of checking `!wpr_is_active(&after)`. Because `prepare` allows `before` to be either `(0, 0)` or `hi < lo` (disabled), clearing WPR to `lo > hi` (such as `0xfffe02, 3`) when `before` was `(0, 0)` fails `!= before` even when WPR is disabled.

## 3. Fix Applied (`src/nvidia/kernel/gp107_firmware.rs`)

- Moved `PMC_ENABLE` disable of `sec2_mask` in `restore_acr_transaction` to **after** `unload_protection` (while still calling `reset_falcon(aperture.guard, SEC2)` before `unload_protection`).
- Extracted `wpr_is_active` (used in both `prepare` and `restore_acr_transaction`) so post-unload verification checks `!wpr_is_active(&after)` — preserving fail-closed behaviour if any WPR region remains active (`hi >= lo && (hi != 0 || lo != 0)`).
- Added `run_falcon_bootloader_any` so `unload_protection` accepts `0` (`NV_OK`) or `0x1d` while still logging `0x4c47_0033` and failing closed on any other mailbox or if `wpr_is_active(&after)` is true.
- Added bring-up notes `0x4c47_0036..0x4c47_0039` in `restore_acr_transaction` logging `(before[0].0 >> 16)`, `(before[0].1 >> 16)`, `(after[0].0 >> 16)`, and `(after[0].1 >> 16)` so the next hardware run shows the WPR1 bounds before ACR load and after `unload_protection`.
