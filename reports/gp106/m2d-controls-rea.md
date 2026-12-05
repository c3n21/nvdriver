# GP106 M2d: Clock Reporting & Remaining CUDA/SMI RM Controls (580.178.04 REA)

Board: GTX 1060 6GB, `10de:1c03`, subsystem `1458:3716`, chip HAL `0x20` (`boot0 = 0x1360_00a1`).
Binary: `/home/zhifan/nvdriver-ref/stock-580.178.04/nv-kernel.o_binary`; addresses are `.text` offsets from `nm` / `objdump`.
Tags: `[O]` stock behaviour observed on this card (`cap-{cuda_basic,smi}.jsonl`, `baseline.txt`, `smi_q.txt`), `[D]` static disassembly, `[I]` inference.

## 1. Clock Reporting (`0x20809001`, `0x20809004`, `0x20809064`, `0x2080a026`)

- `[O]` Stock `baseline.txt`: `clock_khz 1809500`, `mem_clock_khz 4004000`. nvdriver previously reported `1582000` / `1251000` from hardcoded `GpuFacts::arch_clock_defaults` (`(1_480_500, 1_582_000, 1_251_000)`).
- `[O]` Stock `cap-smi.jsonl` (`0x20809064` `NV2080_CTRL_CMD_CLK_GET_PUBLIC_DOMAIN_INFO`):
  - `0x1` (GRAPHICS) -> `clkDomain = 0x1000` (`GPC2CLK`), `flags = 1`, `freqPct = 50` (nvdriver returned `0x1`, `1`, `100`).
  - `0x4` (MEMORY) -> `clkDomain = 0x10` (`MCLK`), `flags = 1`, `freqPct = 100`.
  - `0x8` (VIDEO) -> `clkDomain = 0x8000` (`SYS2CLK`), `flags = 0`, `freqPct = 50` (nvdriver returned `0x100000`, `1`, `100`).
- `[O]` Captured PROM VBIOS (`vbios-prom.rom`) BIT `P` v2 (`0x2ee`) + `P+0x00` P-state (`0x2a955`) + `P+0x38` VPState (`0x2aa43`, `0x10`-byte header) tables:
  - Boot P-state `P8` (`initial_level = 7`): `GPC2CLK` min `278` MHz (`139` MHz 1x, matches stock `smi_q.txt` `139 MHz`), `MCLK` `405` MHz.
  - `P0`: `GPC2CLK` max `3822` MHz (`1911` MHz 1x), `MCLK` `4004` MHz (`4_004_000` kHz, matches stock `baseline.txt` `4004000`).
  - `VP[0]` (`base`): `GPC2CLK = 3012` MHz (`1506` MHz 1x), `MCLK = 4004` MHz. `VP[2]` (`boost`): `GPC2CLK = 3417` MHz (`1708.5` MHz 1x).
  - Note `[I]`: stock `1809500` kHz (`3619` MHz `GPC2CLK / 2`) reflects GPU Boost 3.0 VF-curve evaluation above `VP[2]` (`3417` MHz); without VFE curve evaluation in `0x2080a026`, `parse_gp106_vbios_clocks` derives `1708500` kHz (`VP[2]`) and `4004000` kHz (`P0` MCLK) directly from the board's VBIOS tables.
- Implementation:
  - `gpu::parse_gp106_vbios_clocks` + `VbiosClockInfo` + `GpuFacts::apply_vbios_clocks` in `src/nvidia/src/rmapi/gpu.rs`.
  - `kernel/gp106_vbios.rs` parses and caches `VbiosClockInfo` during `capture()`, and `kernel/rmapi_node.rs` applies it to `GpuFacts` before live NAFLL register reads (`0x13_2a58`, etc.) overwrite `live_*_khz` (so boot vs `gp106_boost` state is reflected).
  - `CMD_CLK_GET_DOMAINS` (`0x20809001`), `CMD_CLK_GET_INFO_V2` (`0x20809004`, adding `0x1000`/`0x4000`/`0x8000`/`0x10000`/`0x40`), `CMD_CLK_GET_PUBLIC_DOMAIN_INFO` (`0x20809064`), and `CMD_PERF_GET_VIRTUAL_PSTATE_INFO` (`0x2080a026`) updated for Pascal `is_pascal_non_gp100()` while keeping GV100 unchanged.

## 2. `0x2080200a` (`NV2080_CTRL_CMD_PERF_BOOST`)

- `[O]` Stock `cap-cuda_basic.jsonl`: seq 338 `(0x12, 0xffffffff)` -> status `0`; seq 465 `(0x10, 0)` -> status `0`. nvdriver returned `0x56` (`NV_ERR_NOT_SUPPORTED`) when no `gp106_boost` runtime clock was active.
- `[D]` `_nv058095rm` (`0x8736b0`): validates `flags & 0x10` (`0x12` acquire with `duration == 0xffffffff` or `1..=3600`; `0x10` clear; `1`/`3` -> `0x1f` `NV_ERR_INVALID_ARGUMENT`).
- Implementation: `perf_boost_non_runtime` in `src/nvidia/src/rmapi/gpu.rs` runs when `self.engine.gp107_cuda_boost(...)` returns `status::NOT_SUPPORTED`, leaving `kernel/rmapi_engine.rs::gp107_cuda_boost` untouched so active `gp106_boost` runtimes still receive the request.

## 3. Extra `0x503c` (`NV50_THIRD_PARTY_P2P`) + `0x503c0102/0104/0105`

- `[O]` Stock `cap-cuda_basic.jsonl` seq 76 (`0x13a` `NV0000_CTRL_CMD_SYSTEM_GET_P2P_CAPS_MATRIX`): `p2pCaps[0][0]` (`+0x48`) is `0x0`; nvdriver returned `0x67` (loopback).
- `[D]` `_nv019705rm` (`0x95150`) -> `_nv000117rm` (`0x91210`) -> `_nv049874rm` (`0x75ad0`): `_nv049874rm` initializes `p2pCaps = 0` and only enables PCIe/loopback P2P caps when `_nv054349rm` (Quadro, prop `0x23`), `_nv054348rm` (Tesla, prop `0x25`), or NVLink (`GPU+0x1e90`) is present. On GeForce GTX 1060 (`10de:1c03`), `p2pCaps[0][0]` is `0`.
- Implementation: `SystemView::p2p_loopback_supported` in `src/nvidia/src/rmapi/client.rs` (default `true`), implemented in `GpuTable` (`src/nvidia/src/rmapi/system.rs`) as `false` when `facts.is_pascal_non_gp100() && facts.active_nvlink_mask == 0`.

## 4. `8x 0x20801702` + `0x20800102` index `0x11` & `0x20803002`

- `[O]` Stock `cap-cuda_basic.jsonl` seq 43 (`0x20800102` `GPU_GET_INFO_V2`): index `0x11` (`+0x8`) is `0`; nvdriver returned `1`. Stock seq 79 (`0x20803002` `NVLINK_GET_NVLINK_STATUS`): all zeros; nvdriver returned `0x3f` (6 GV100 NVLinks).
- `[D]` `_nv029324rm` (`0x5c79e0`, at `0x5c7c48`): index `0x11` reads `0x5420(%r13)` and `_nv030607rm` (`0xee0f0`), returning `0` on GeForce GP106 and `1` on GV100.
- `[I]` Both `0x20800102` index `0x11` and `0x20803002` are fixed to match stock; whether fixing them eliminates the `8x 0x20801702` (`MC_SERVICE_INTERRUPTS`) polling sequence after `uvm nr=33` (`UVM_MAP_EXTERNAL_ALLOCATION`) or whether `0x20801702` is runtime-timing/notifier driven cannot be verified offline without a live CUDA run.

## 5. `0x2080014b` InfoROM Objects (`"EEN"`, `"PBL"`)

- `[O]` Stock `cap-smi.jsonl`: `"OBD"` -> `OK` (`1.1`), `"PWR"`/`"CFG"`/`"EEN"`/`"PBL"` -> `0x57` (`NV_ERR_OBJECT_NOT_FOUND`). Stock `0x20800157` (`VALIDATE_INFOROM`) -> `0x56` (`NV_ERR_NOT_SUPPORTED`).
- `[D]` `_nv057822rm` (`0x5feec0`) returns `0x56` when `GPU+0x2080` is absent; `_nv037095rm` (`0x773c40`) returns `0x57` for missing InfoROM objects. In `vbios-prom.rom`, the `ROM\x01\x01` block at `0x37690` is not 256-byte aligned and has a non-zero byte sum (`133`), so `inforom_spi::find_prom_dir_base_with_buf` leaves `inforom_valid = false`, causing `gpu.rs` to fall back to `nvml_ctrl::gpu_inforom_object_version` (which hardcoded GV100's `OBD`/`ECC`/`EEN`/`PBL`).
- Implementation: `nvml_ctrl::gpu_inforom_object_version_geforce` in `src/nvidia/src/rmapi/nvml_ctrl.rs`, called in `gpu.rs` when `!gpu.props.inforom_valid && gpu.is_pascal_non_gp100()`, returning `OBD` (`1.1`) and `0x57` for all other tags.
