# M5C: GP106 board-power telemetry (monitor-only)

Branch: `gp106-m5c-power` (branched from `gp106/dev`).
Evidence tags: **[D]** static disassembly (`580.178.04 nv-kernel.o_binary`), **[E]** Unicorn emulation (`tools/gp106/pmgr_rich_status_oracle.py`), **[T]** stock trace 1 (`20261206-010146-trace-stock-trace-1`), **[H]** host unit/board-VBIOS tests. No hardware was touched and no module was loaded.

## 1. Upstream #530 reuse and GP106 adaptation

- **Class `0x2a` (`I2C_DEVICE`)**: Ported `#530`'s `parse_ina3221_vbios` (DCB 4.1 I2C + EXTDEV `0x4e` + `BIT 'P'+0x28` ICCSENSE v2.0 shunts) into [`gp106_pmgr.rs`](../../src/nvidia/src/gpu/gp106_pmgr.rs), using `gp106_vbios::perf_table` expansion translation (`+0x124c` above `+0x1250`).
- **Size adaptation [D]**: `#530` used `0x610` bytes; GP106 580 (`_nv017934rm` @ `0x941620`, `m5b3-power-rea.md:56`) uses `0x210` bytes at super-surface `+0x1b6e0` (header `0x10`, entry `0x10` x 32).
- **[H]/[T]**: On the board VBIOS, `parse_ina3221_vbios` yields `port = 2`, `addr_7bit = 0x40`, `gpio_func = 0xcb`, `shunt_mohm = [5, 5, 2]`, and `serialize_pmgr_i2c_device_group` reproduces stock's `0x2a` SHA-256 prefix `1b9b32fb5eab`.

## 2. REA of `0x27` (`PWR_DEVICE`) differences and oracle parity

All 13 differing bytes between the `m5b3` oracle (`2f5a01fc8e98`) and stock trace 1 (`034018d269b4`) were derived from 580 + VBIOS [D]/[E]:

1. **Header `+0x0c` (`1`) and `+0x10..+0x12` (`0x1a5e0`)**: `_nv051501rm` (`0x960940`) scans `Pmgr+0x590` for sensor types in mask `0x3d4` (which includes type `0x07`), sets `Pmgr+0x21c0 = 1`, and queries `OBJPERF+0x198(0x12)` (`_nv020520rm` @ `0x244360` -> `0x1a5e0` = `108_000` kHz) into `Pmgr+0x21d4`. `_nv053399rm` (`0x953e90`) writes `+0x21c0` to header `+0x0c` and `+0x21d4` to header `+0x10`.
2. **Slot 0 (`0x4e` INA3221) `+0x40` (`maskEnable = 2`)**: `_nv015503rm` (`0x97bb80`) calls `_nv059375rm` (`0xa6b370`) with `obj+0xd8` (`0xcb` from `BIT 'P'+0x28` entry 0 `+0x0f`). `_nv059995rm` (`0x2b6940`) maps `0xcb -> 0xdb`, matching `_nv016359rm(gpu, 0x200)` (`0xa6a250`) and `_nv030019rm` (`0x9e2bd0`) -> `2`.
3. **Slots 5 and 6 (`0x07` BA13HW) `+0x14` (`0xb0000008` / `0xb0000017`) and `+0x20` (`0x1000`)**: `_nv053405rm` (`0x973530`) calls `[GPU+0x2078]+0x188` = `_nv059273rm` (`0xa8a430`, `OBJTHERM` HAL), which writes `[rdx+0xec] = 0x1000` (giving `0x10` at `+0x13f1`/`+0x17e1`) and `[rdx+0xd4] = 0x8000_0000 | (c9 ? 1<<29 : 0) | (ca ? 1<<28 : 0) | d0` (`0xb0000008` for slot 5, `0xb0000017` for slot 6). `_nv053422rm` (`0x9732e0`) serializes `[r12+0xd4]` and `[r12+0xec]`.

`tools/gp106/pmgr_rich_status_oracle.py` was updated with these bindings and now passes both default and `--policy-fixture` modes with `0x27` SHA-256 `034018d269b4d0e1c8f0865bfe6214d98135eb5fbd72f21f162b66202e00b2e7` (bit-exact with stock trace 1).

## 3. `0x26`, `0x28`, and `gp106_pmu_power=1` runtime path

- **`0x26` (`PWR_EQUATION`, `0x1b0d0`, `0x610` B)** [D]/[H]: Parsed from `BIT 'P'+0x40` v1.0 (`_nv053445rm`, `_nv053458rm`, `_nv015562rm` @ `0x97c2a0`). Reproduces stock SHA-256 `eba430e30711`.
- **`0x28` (`PWR_CHANNEL` + `PWR_CHRELATIONSHIP`, `0x203b0`, `0x3240` B)** [D]/[H]: Parsed from `BIT 'P'+0x3c` v2.0 (`_nv053368rm` @ `0x9506c0`, `_nv013045rm` @ `0x28e160`), with transitive `dependentChMask` (`+0x20`) for summation channels. Reproduces stock SHA-256 `c6034bb0db97` (`chan_mask = 0x0cdb`, `total_mask = 1`).
- **PMGR upload & LOAD sequence (`gp106_pmu_power=1`, default 0)** [D]/[T]:
  - Gated by `gp106_power_admitted` (requires `gp106_pmu=1` and `gp106_vbios_prom=1` on `ChipId::Gp106`).
  - Uploads `0x2a`, `0x26`, `0x27`, `0x28` in stock's exact order on `Queue::Low`, then sends `op = 4` (`GPIO_INIT_CFG`, `0xd4` B, `_nv030065rm` @ `0x9e60b0`) from DCB 4.1 GPIO, then `op = 2` (`PMGR_LOAD`, `0x14` B, `patch_mask = 0`, `_nv051627rm` @ `0x94ea90`).
  - **Class `0x29` (`PWR_POLICY`) is withheld**; no power capping or clock/voltage control is enabled.
  - Telemetry polling uses `0x28` copy-out at `0x38690` (`0xe20` B, `op = 0, class = 0x28, bCopyOut = 1`, `_nv053371rm` / `_nv053367rm` / `_nv051683rm`), summing sample 2's first dword (`entry + 0x20`) over `total_mask` into `live_power_mw`, served by `0x2080a613` (`nvml_ctrl::pmgr_pwr_monitor_status_with_mw`, lower clamp lowered to `1_000` mW so ~11.8 W idle is not clamped to 25 W).
  - Teardown sends `op = 3` (`PMGR_UNLOAD`, `0x10` B, `_nv051631rm` @ `0x94f370`) before PMU detach.

## 4. Planned hardware observable (not yet run)

```sh
LAB_MODPARAMS="gp106_pmu=1 gp106_vbios_prom=1 gp106_pmu_power=1" tools/gp106/vfio-lab/run.sh rust m5c-power
```

- Expect `0x4c47_0268 = 1`, `0x4c47_0270..0275 = 0` (all uploads, `GPIO_INIT_CFG`, and `PMGR_LOAD` succeed), `0x4c47_0276` near `~11800` mW idle, and `nvidia-smi --query-gpu=power.draw` near stock's ~11.8 W idle and increasing plausibly under load, with `0x4c47_0277 = 0` (`PMGR_UNLOAD`) on rmmod.

## 5. Verification

- [A] The initial module gate rejected `PreparedFirmware::run_runtime_inner` at 1,048 B. The staging and owned copy of `ActiveAcrCycle` now use a separate non-inlined helper, as does serving the runtime callback. This preserves preparation, ownership transfer, and teardown order without changing PMGR logic.
- [A] `make modules` and standalone `python3 tools/check_kernel_module.py` passed in the GP106 devshell with its kernel config. Largest frame: **1,016 B**; IBT enforced; no GOT or Rust memory-intrinsic relocations. The kernel-gate fixture suite passed 12 tests (1 skipped: no `modinfo` in a standard administration directory).
- [H] `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` passed (1,542 passed, 170 ignored). `NV_RS_GP106_VBIOS` was set, so the four stock serializer digest checks actually ran. The focused `gp106_pmgr` filter passed all four tests.
- [E] The existing PMGR Unicorn oracle passed in both default and `--policy-fixture` modes; both produced the stock `0x27` digest. The policy fixture is an offline oracle only; the Rust runtime never uploads `0x29`.
- [A] The live total is wired into the existing NVML response formatter; its other fields still use the existing template, not the GP106 per-channel reply. This does not establish parity for the full `0x2080a613` response. The clock path takes precedence if both GP106 boost and power opt-ins are set; the monitor-only hardware observable should use boost off.
- No new REA was required for the build fix. No module was loaded, and neither the live step of `tools/validate_all.sh` nor hardware validation was run.
