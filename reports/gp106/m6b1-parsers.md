# M6B1: GP106 VBIOS Clock & Perf Table Parsers

Target: NVIDIA GeForce GTX 1060 6GB (`10de:1c03`, subsystem `1458:3716`), GP106 (chip HAL `0x20`).
Reference binary: `nv-kernel.o_binary` 580.178.04 (`nvk580.dis`).
Board VBIOS: `20261205-130530-rust-m5-vbios-c/vbios-prom.rom` (`0x3c800` bytes, VBIOS `86.06.0E.00.6D`).
Offline analysis and host tests only: no hardware, no `/dev/nvidia*`, no module loading.

Evidence tags:
- **[D]** static disassembly (`nvk580.dis` of `nv-kernel.o_binary`)
- **[E]** original 580.178.04 instructions executed under Unicorn (`reports/gp106/m6a-clock-rea.md`)
- **[A]** call-site / control-flow order derived from disassembly
- **[O]** decoded board VBIOS bytes (`vbios-prom.rom`)

---

## 1. Summary of Changes

All five legacy clock/perf parsers in `nv_rs_core::gpu` now accept GP106 tables through explicit parameters while keeping GP107 defaults byte-identical:

1. **Expansion-image pointer translation (`124c`/`1250`):** Every OBJVBIOS table getter in 580 (`_nv059988rm`, `_nv060093rm`, `_nv059994rm`, `_nv060047rm`, `_nv060072rm`, `_nv060104rm`) translates pointers `p > OBJVBIOS+1250` by `p + OBJVBIOS+124c` `[D]`. On `vbios-prom.rom`, `124c = 0x11000` and `1250 = 0xf000` `[O]`.
2. **Typed outputs:** Each module exposes `from_rom_translated` (and `ClockFlls` / `ClockControllers` typed wrappers) without changing `from_rom` / `serialize_group` GP107 behaviour.

---

## 2. Per-Table Layout & 580 Source Mapping

| Module | BIT Table | 580 Source Function(s) | GP106 Board Values `[O]` | Change Made |
|---|---|---|---|---|
| `gp107_clock_domains.rs` | `C+0x08` (`0x7625`) | `_nv013024rm` (`0x270170`), `_nv059905rm`, `_nv021164rm` `[D]` | 9 domains, HAL 2, `sampling_period_ms = 1000`, `programmable_mask = 0x19f` | Added `from_rom_translated`, `count()`, `sampling_period_ms()` |
| `gp107_clock_fll.rs` | `C+0x10` (`0x743c`) | `_nv000181rm` (`0x277b10`), `_nv059967rm`, `_nv020616rm` (`0x1cd640`: `0x6ddd0` = 450 mV, `0xc3500` / step = 80 pts) `[D]` | Stride 15, 4 active FLLs (`id` 3=GPC0, 4=GPC1, 0=SYS, 2=XBAR), `reference_mhz = 405`, `input_divider = 16`, `dvco_1x = true`, `record[8] = 0xff` | Added `FllTableFormat::{GP107, GP106}`, `FllEntry`, `ClockFlls::from_rom_translated`, `serialize_group_translated` |
| `gp107_clock_vfe.rs` | `P+0x20` (`0x2c145`, from `0x1b145 + 0x11000`) | `_nv000251rm` (`0x2a64d0`, VFE `0x30` @ `0x2a69e0`), `_nv060104rm`, `_nv060933rm`, `_nv060918rm` `[D]` | Version `0x30`, 9 variables, 150 equations (75 active), `polling_period_ms = 200` | Added `VfeVariable`, `VfeEquation`, `from_rom_translated` (also translates `Virtual` token pointers), accessors |
| `gp107_clock_pstate.rs` | `P+0x00` (`0x2a955`), `P+0x38` (`0x2aa43`) | `_nv000271rm` (`0x282a20`) -> `_nv013055rm` (`0x27ea40`, via `_nv060072rm`) `[D]` | `P+0x00`: `initial_id = P8`, 4 P-states, MCLK `P8=405`, `P5=810`, `P2=3802`, `P0=4004` MHz. `P+0x38`: `header_len = 0x10`, `boost_index = 0` (`P0` 3012 MHz), `[2]` (`P0` 3417 MHz) | Added `VpstateHeaderVersion::{Len0x10, Len0x12}`, `from_rom_translated`, `pstates()`, `count()`, `vpstate_domain_bounds()` |
| `gp107_clock_control.rs` | `C+0x18` (`0x74ed`) | `_nv000184rm` (`0x273d70`, via `_nv059994rm`), `_nv019994rm` (`0x1c6d90`) `[D]` | Version `0x10`, stride `34 (0x22)`, 9 disabled entries (`00 ff ...`), `sampling_period_ms = 100` | Added `ControllerTableFormat::{GP107, GP106}`, `ClockController`, `ClockControllers::from_rom_translated`, `serialize_group_translated` |

### Key 580 Disassembly Details `[D]`

1. **`_nv013055rm` (`0x27ea40`, VPState `P+0x38` v2.0):**
   - `27eb4d..27eb8a`: accepts `header_len` in `0x0c..=0x16`.
   - `27f0f7`: `cmp DWORD PTR [rbp+0x58], 0x11; jbe ...` skips the trailing two header bytes (`rbp+0x94`, `rbp+0x98`) when `header_len <= 0x11` (GP106 uses `0x10`; GP107 uses `0x12`).
   - `27ec5b..27ec69`, `27edc0..27edef`: reads `domain_size = 4` (header byte 4) and `domain_count = 10` (header byte 5); each 4-byte domain slot packs two 14-bit frequencies (`nominal = u32 & 0x3fff`, `min = (u32 >> 14) & 0x3fff`).
2. **`_nv000184rm` (`0x273d70`, Frequency Controllers `C+0x18` v1.0) & `_nv019994rm` (`0x1c6d90`):**
   - `273ed2..273efb`: accepts entry stride `0x22` (34), `0x26` (38), and `0x2a` (42).
   - `273f8d..273f93`: skips entries where `record[0] & 0xf == 0` and returns `NV_OK` (`0`) when all entries are disabled (`mask == 0`).
   - `_nv019994rm` (`1c6ec1..1c6ee1`): uploads an empty `BOARDOBJGRP_E32` (`class = 6, slots = 0, mask = 0`).
