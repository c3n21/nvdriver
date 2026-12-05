# M6A: REA of NVIDIA 580.178.04 GP106 Performance-State and Clock Design

Target: NVIDIA GeForce GTX 1060 6GB (`10de:1c03`, subsystem `1458:3716`), GP106 (chip HAL `0x20`).
Reference binary: `nv-kernel.o_binary` 580.178.04 (SHA-256 `5269a23f…6f4b`).
Board VBIOS: `20261205-130530-rust-m5-vbios-c/vbios-prom.rom` (`0x3c800` bytes, VBIOS `86.06.0E.00.6D`).
Offline analysis only: no hardware, no `/dev/nvidia*`, no module loading.

Evidence tags:
- **[D]** static disassembly (`nvk580.dis` of `nv-kernel.o_binary`)
- **[E]** original 580.178.04 instructions executed under Unicorn (`tools/gp106/clock_perf_hal_diff.py`, `reports/gp106/m6a-clock-perf-hal-diff.json`)
- **[A]** call-site / control-flow order derived from disassembly
- **[O]** observed stock 580.178.04 behaviour (`20261204-212934-stock580178`, `20261204-221741-stock-capture`) or decoded board VBIOS bytes
- **[I]** inference (explicitly marked)

---

## 1. Clock/Perf HAL Bindings (Chip `0x20` vs `0x21` and `0x1e`) and Programming Model

### 1.1 HAL Binding Comparison `[E]`

`tools/gp106/clock_perf_hal_diff.py` executes the 580.178.04 HAL and property binders under Unicorn for chip HAL `0x1e` (GP102), `0x20` (GP106), and `0x21` (GP107) (`--check` verified).

- **`Therm` (69 slots), `OBJVOLT` (5 slots), `Fan` (3 slots), `Lpwr` (33 slots):** **0 differences** across GP102, GP106, and GP107 `[E]`.
- **`ClockManager` (214 slots):** only **5 slots** differ across the three chips `[E]`:

| Slot | GP102 (`0x1e`) | GP106 (`0x20`) | GP107 (`0x21`) | Role / Disassembly `[D]` |
|---|---|---|---|---|
| `+0x378` | `_nv020721rm` (`0x23e6a0`) | `_nv020721rm` (`0x23e6a0`) | `_nv020722rm` (`0x244d60`) | Reads `0x205e4` bit 0; if clear or `[GPU+0x4de4] != 0`, writes `0xe9f8 = 3` on GP102/GP106. |
| `+0x4b8` | `_nv019853rm` (`0x228390`) | `_nv019853rm` (`0x228390`) | `_nv019854rm` (`0x244e80`) | Clock frequency calculation helper (`[r13+0x20] & 4`). GP102/GP106 zero `[r13+0x4c]`/`+0x50`; GP107 supports `+0x4c`/`+0x50` offset. |
| `+0x590` | `_nv021117rm` (`0xb3b700`) | `_nv021117rm` (`0xb3b700`) | `_nv021119rm` (`0x244dc0`) | Stub (`xor eax,eax; ret`) on GP102/GP106; GP107 adjusts NAFLL LUT/divider bounds. |
| `+0x668` | `_nv019804rm` (`0xb3b7b0`) | `_nv019804rm` (`0xb3b7b0`) | `_nv019808rm` (`0x2423c0`) | Stub (`xor eax,eax; ret`) on GP102/GP106; GP107 reads NAFLL status registers (`0x136e14`, `0x136414`, `0x1e0214..0x1e1614`, `0x132a14`) bits `[2:1] == 1`. |
| `+0x6f0` | `_nv019999rm` (`0x23f350`) | `_nv020001rm` (`0x23eb60`) | `_nv020001rm` (`0x23eb60`) | Board PCI-ID WAR via `_nv060129rm`. |

- **`Perf` (63 slots):** **5 slots** differ `[E]`:

| Slot | GP102 (`0x1e`) | GP106 (`0x20`) | GP107 (`0x21`) | Role / Disassembly `[D]` |
|---|---|---|---|---|
| `+0x1f0` | `_nv050682rm` (`0x8f2c00`) | `_nv050677rm` (`0xc6cbe0`) | `_nv050677rm` (`0xc6cbe0`) | Stub (`xor eax,eax; ret`) on GP106/GP107. |
| `+0x208` | `_nv050694rm` (`0xc6cc10`) | `_nv050694rm` (`0xc6cc10`) | `_nv050703rm` (`0x8f3730`) | Stub (`xor eax,eax; ret`) on GP102/GP106; GP107 runs board PCI-ID WAR. |
| `+0x220` | `_nv050635rm` (`0x8f2b70`) | `_nv050633rm` (`0xc6cc40`) | `_nv050633rm` (`0xc6cc40`) | Stub (`xor eax,eax; ret`) on GP106/GP107. |
| `+0x250` | `_nv050453rm` (`0x8f1470`) | `_nv050453rm` (`0x8f1470`) | `_nv050455rm` (`0x8f37e0`) | Flag mapper: `edx & 0x100 -> 0x20000`, plus `edx & 0x800 -> \| 0x400000` on GP102/GP106. |
| `+0x260` | `_nv051023rm` (`0xc6cc50`) | `_nv051029rm` (`0x8f3550`) | `_nv051030rm` (`0x8f3800`) | Board PCI-ID WARs patching VFE/P-state entries. |

- **`Pmgr` (38 slots):** **2 slots** differ (`+0x248` `_nv051690rm` at `0x99a5b0` and `+0x258` `_nv051721rm` at `0x99a310` on GP106) `[E]`, both board PCI-ID WARs `[D]`.

**Key correction to M4 (`m4-pmu-rea.md` §1.2):** `ClockManager+0x668` (`_nv019808rm`) is **not** the function that drives NAFLL/FLLs on Pascal; it is a GP107-only status check, and both GP102 (`0x1e`) and GP106 (`0x20`) bind the `_nv019804rm` stub there `[E]`, `[D]`. Every core `ClockManager` programming slot (`+0x140`, `+0x1f8`, `+0x200`, `+0x208`, `+0x220`) is **identical** across GP102, GP106, and GP107 `[E]`.

### 1.2 Clock-Domain Programming Model on GP106 `[O]`, `[D]`, `[E]`

The GP106 board VBIOS (`vbios-prom.rom`) defines 9 clock domains (`C+0x08` @ `0x7625`), 4 active FLL/NAFLL controllers (`C+0x10` @ `0x743c`), 4 active VINs (`C+0x14` @ `0x74c9`), and 9 disabled frequency controllers (`C+0x18` @ `0x74ed`, all `00 ff ...`) `[O]`:

| Domain | Controller / Source on GP106 | Who Programs It in 580 |
|---|---|---|
| **GPC2CLK** (`0x001000`) | NAFLL/FLL IDs `3` (GPC0, VIN 0) and `4` (GPC1, VIN 1), ref 405 MHz `[O]` | **PMU** (`CLK` unit `0x0d`, `VFE` unit `0x13`) evaluates VF curve & programs NAFLL LUT/DVCO; **RM** triggers via change sequence (`_nv021137rm` / `CLK_LOAD` `0x0d/0x0a`) `[D]`, `[A]`. |
| **XBAR2CLK** (`0x004000`) | NAFLL/FLL ID `2` (VIN 3), ref 405 MHz `[O]` | **PMU** (`CLK`/`VFE` NAFLL) `[O]`, `[D]`. |
| **SYS2CLK** (`0x008000`) | NAFLL/FLL ID `0` (VIN 3), ref 405 MHz `[O]` | **PMU** (`CLK`/`VFE` NAFLL) `[O]`, `[D]`. |
| **LTC2CLK / HUB2CLK** (`0x010000` / `0x200000`) | Slave domains in `C+0x08` (`type=0x02`) derived from master clocks `[O]` | Derived/slaved with master clock domains `[O]`, `[I]`. |
| **MCLK** (`0x000010`, index `5`) | REFMPLL (`0x1373f4` bypass mux), DRAMPLL (`0x132000`/`0x132004`), FBPA (`0x9a0e00..0x9a0e24`) `[D]` | **RM builds script, PMU executes it** via `OBJSEQ` (`unit 0x02`, `cmd 0x00`, super-surface `0x206f60`) `[D]`, `[A]`. |

Note: GP106 and GP107 load the **exact same PMU LS image** (`_nv052098rm`, bundle `0x1143768`) `[E]`, so all PMU-side super-surface offsets, unit IDs, and command IDs are identical.

---

## 2. P-State Change Sequence on GP106

### 2.1 Change-Sequence Version Selection `[E]`, `[D]`

In `_nv050321rm` (`0x8569e0`), 580 checks `Perf+0x358 & 0xffff00` and `Perf+0x35b` `[D]`. On GP106 (`0x20`), `Perf+0x358..0x35b` = `01 00 00 00` `[E]`, so 580 selects **`_nv050319rm` (`0x894dd0`) -> `_nv050293rm` (`pChangeSeq` v1, RM-driven)** rather than `_nv050320rm` (v4, PMU-offloaded) `[D]`, `[E]`.

### 2.2 VBIOS Tables Loaded into the PMU Before P-State Changes `[D]`, `[O]`

Before `pChangeSeq` runs, 580 uploads the board object groups to the PMU super-surface (`_nv012207rm` envelope) and issues load RPCs `[D]`:
1. **VOLT (`unit 0x0e`):** `_nv060941rm` (device class `0x13`, `0x1e4b50`), `_nv060968rm` (rail class `0x12`, `0x1e5770`), `_nv060945rm` (policy class `0x14`, `0x1e5360`), then `VOLT_LOAD` (`unit 0x0e, cmd 0x01`) `[D]`.
2. **CLK (`unit 0x0d`):** clock domains (`class 0x01`), clock programming, FLL (`C+0x10`), VIN (`C+0x14`), then `CLK_LOAD` (`_nv020698rm` at `0x1c5f90`: `unit 0x0d, cmd 0x0a, size 0x20`, `[rbp+0x10] = 6`) `[D]`.
   - Note: `C+0x18` (Frequency Controllers) has all 9 entries disabled (`00 ff ...`) on this GP106 VBIOS `[O]`.
3. **PERF / VFE (`unit 0x13`):** VFE variables & equations (`P+0x20` @ `0x2c145`), then `_nv050799rm` (`0x8675e0`: `unit 0x13, cmd 0x02` `VFE_LOAD`, `size 0x14`, `[rbp+0x10] = enabled`) `[D]`.
4. **THERM (`unit 0x05`) & PMGR (`unit 0x18`):** thermal devices/channels/policies (`P+0x14/48/50`) and power topology/policies (`P+0x28/2c`) via `_nv051631rm` (`0x94f4a4`: `unit 0x18, cmd 0x03`, `size 0x10`) `[D]`.

### 2.3 P-State Change Execution Order (`_nv050280rm` at `0x894ed0`) `[D]`, `[A]`

When a P-state change is queued via `_nv014838rm` (`0x8963c0`, `pChangeSeq+0x348`), `_nv050280rm` (`0x894ed0`) executes:
1. **Voltage pre-raise (`0x8953d2`):** calls `_nv060973rm` (`0x9c6060`) -> PMU RPC `unit 0x0e, cmd 0x05` (`VOLT_SET_VOLTAGE`, `size 0xd8`, `[rbp+0x10] = clientId`, `[rbp+0x14] = numRails`, `[rbp+0x18..] = 0x18`-byte rail entries) `[D]`.
2. **LPWR / Clock pre-change (Step 3, `0x895d70`):** calls `LPWR+0x10a0(1)` and `ClockManager+0x790` (`_nv021155rm`) `[D]`.
3. **Clock programming (Step 4, `0x895148`):** calls `_nv021137rm` (`0x189c20`) -> `ClockManager+0x208` (`_nv021141rm` at `0x1d8300`) -> `_nv021133rm` (`0x1d7b70`):
   - Calls `ClockManager+0x200` (`_nv020084rm` at `0x1d73b0`) to configure target frequencies.
   - Splits `MCLK` (`domain 5` = `0x10`) into its own phase (`0x1d8524`) and calls each domain's `clkProgram` (`[domain+0x0]+0x10`) `[D]`.
   - Calls `ClockManager+0x1f8` (`_nv020470rm` at `0x1d6fc0`) to read back programmed frequencies `[D]`.
4. **Noise-aware / Voltage post-step (Step 6, `0x89570b`):** calls `_nv060790rm` (`0x9c9ea0`) `[D]`.
5. **PCIe Link Speed (Step 7, `0x895d18`):** if `Perf+0x33f != 0`, reads P-state's PCIe gen via `_nv050429rm` and calls `OBJBIF+0x468` (`_nv017755rm`) `[D]`.
6. **PCIe ASPM / LTR (Steps 8–9, `0x89562a`, `0x895c10`):** updates `OBJBIF+0x4a0/+0x4a8/+0x538` `[D]`.

Stock `cap-smi.jsonl` confirms 580 answers perf controls `0x2080a618` (seq 62), `0x2080a612` (seq 63), `0x2080a61f` (seq 65), and `0x2080a097` (seq 72) with status `0x0` `[O]`.

---

## 3. Memory Clock (P8 → P0 on GDDR5) `[D]`, `[O]`

- **Path in 580:** On GP106, `ClockManager` programs MCLK (`domain 5`) using **PMU sequencer scripts (`OBJSEQ`, PMU unit `0x02`)** built on the RM CPU:
  - `_nv020830rm` (`0x2271f0`) programs DRAMPLL (`0x132000`/`0x132004`) via `_nv056272rm` (`0xa49560`, inserts `NV_PMU_SEQ_WRITE_REG_OPC = 0x21`) `[D]`.
  - `_nv012781rm` (`0x220c00`) switches the REFMPLL bypass mux (`0x1373f4`) via `_nv056272rm` `[D]`.
  - `_nv020145rm` (`0x21a080`) manages FBPA/REFMPLL/DRAMPLL registers (`0x137190`, `0x137294`, `0x1373f4`, `0x137304`, `0x9a0e00..0x9a0e24`) `[D]`.
  - `_nv056274rm` (`0xa48de0`) -> `_nv016035rm` (`0xa45ef4`) copies the script to PMU super-surface `0x206f60` and submits `unit 0x02, cmd 0x00` (`SEQ_RUN`, `size 0x20`) via `_nv052461rm` `[D]`.
- **VBIOS tables required (`vbios-prom.rom` `[O]`):**
  - `P+0x00` (`0x2a955`): P-state MCLK targets (P8 = 405 MHz, P5 = 810 MHz, P2 = 3802 MHz, P0 = 4004 MHz).
  - `P+0x04` (`0x2acc8`): Memory Clock Table (v1.1, 11 entries).
  - `P+0x08` (`0x2b00a`): Memory Timing Table (v2.0).
  - `M` token (`0x2d5`, v2): Memory strap/init/reset/training pointers (`M+0x01 = 0x04`).
- **Implication:** GP102's `gp10x_mclk_p0.rs` (GDDR5X, 6 FBPs, MRS14) must **not** be used on GDDR5 GP106; only the `SEQ` RPC envelope (`unit 0x02` at `0x206f60`) and fail-closed state machine are reusable `[I]`.

---

## 4. Voltage Control on This Board `[O]`, `[D]`

- **VBIOS configuration (`vbios-prom.rom` `[O]`):**
  - **Rail (`P+0x68` @ `0x4e25`):** 1 LOGIC rail (`type 0x00`, VFE index `0x35`).
  - **Device (`P+0x6c` @ `0x4d61`):** 1 active device `[0]` of type `0x02` (**PWM_VID**, not I2C), LOGIC rail `0`, delay `128 µs`, requested freq `675,000 Hz`, source `0` -> PTHERM VID PWM (`108 MHz / 675 kHz = 160` period, registers `0x20340`/`0x20344`), `min_uv = 300,000 µV`, `max_uv = 1,300,000 µV`, `base_uv = 300,000 µV`, `scale_uv = 1,000,000 µV` (`6,250 µV/step`).
  - **DCB GPIO (`0x4c14` entry `[0]`):** `00 81 5d 80 4f` (pin 0, tag `0x81` Thermal VID PWM, mux `0x5d`).
  - **Policy (`P+0x70` @ `0x4e35`):** 1 `SINGLE_RAIL` policy (`01 00 00 ...`).
- **580 sequence before raising clocks:** `OBJVOLT` is identical across GP102/GP106/GP107 `[E]`. Before raising clocks in `_nv050280rm`, 580 uploads the `0x13`/`0x12`/`0x14` groups, runs `VOLT_LOAD` (`0x0e/0x01`), and calls `_nv060973rm` (`VOLT_SET_VOLTAGE` `0x0e/0x05`) `[D]`.

---

## 5. Thermal and Power Protection `[O]`, `[D]`

- **Thermal (`vbios-prom.rom` `[O]`):**
  - `P+0x14` (`0x2dab5`): 1 thermal device (`01 00 00`).
  - `P+0x48` (`0x2dac5`): 2 thermal channels (channel 0 -> provider 0 -> `0x20460`).
  - `P+0x50` (`0x2da3f`): Thermal Policy `[2]` target/rated = `83 °C` (`0x0a60 / 32`, matches `smi_q.txt` `GPU Target Temperature: 83 C`), min `60 °C` (`0x0780 / 32`), max `92 °C` (`0x0b80 / 32`).
  - Stock `smi_q.txt` also reports `Slowdown Temp: 99 C` and `Shutdown Temp: 102 C` `[O]`.
- **Power (`vbios-prom.rom` `[O]`):**
  - `P+0x28` (`0x2d03d`): Power Topology (1 I2C sensor `[0]` + 2 summations `[5]`, `[6]`).
  - `P+0x2c` (`0x2d42b`): Power Policy `[2]` min = `80,000 mW` (80 W), default = `180,000 mW` (180 W), max = `200,000 mW` (200 W) — exact match to `smi_q.txt` `[O]`.
- **What must exist for a safe M6:**
  1. VBIOS-derived thermal guard (reading `0x20460`, never hardcoded GP102 84/90/91 °C thresholds) and fail-closed step-down on fault.
  2. PMU `VOLT_LOAD` + `THERM` + `PMGR` (`0x18/0x03`) or bounded voltage/clock ceiling from the GP106 VBIOS before raising core clocks.

---

## 6. Reusability of Existing `nvdriver` Code

| Module | Reusable for GP106? | Required Changes / Notes |
|---|---|---|
| `pmu_fbq.rs` | **Yes (as-is)** `[E]` | Identical PMU image (`0x1143768`) and PMU HAL. |
| `gp107_voltage.rs` | **Yes (with PROM)** `[O]` | `pwm_device` and `has_thermal_vid_pwm` match GP106 `vbios-prom.rom` (`0x4d61`, `0x4c14`) verbatim. Needs `0x4e25`/`0x4d61`/`0x4e35` (all `< 0xf000`). |
| `gp107_clock_thermal.rs` | **Yes (done in M5)** | `from_rom_translated` already handles `124c`/`1250` expansion. |
| `gp107_clock_domains.rs` | **Mostly** `[O]` | 9-slot `HAL` matches `C+0x08` (`rcnt=9`); needs translated BIT pointer helper. |
| `gp107_clock_fll.rs` | **Mostly** `[O]` | `C+0x10` matches 4 active FLLs (SYS=0, XBAR=2, GPC0=3, GPC1=4); verify `C+0x10` stride `15` and `405 MHz` ref handling. |
| `gp107_clock_vfe.rs` | **With translation** `[O]` | `P+0x20` (`0x2c145`) has 9 variables (`<= MAX_VARIABLES=9`), needs `124c`/`1250` translation. |
| `gp107_clock_pstate.rs` | **Needs header fix** `[O]` | `P+0x38` (`0x2aa43`) has `header_len = 0x10` (vs GP107 `0x12`), plus `124c`/`1250` translation. |
| `gp107_clock_control.rs` | **No (as-is)** `[O]` | Hardcodes stride `42` and requires `>= 1` active controller; GP106 `C+0x18` has stride `34 (0x22)` and **0** active controllers. |
| `gp107_pmu.rs` | **Split** `[E]`, `[D]` | PMU session, `upload_group`, `load_voltage`, `set_vfe_active`, `read_clock_curve`, `set_verified_voltage` are reusable; `read_clock_state` / `gp107_clock_transition` need GP106 FLL/VBIOS wiring and thermal guard. |

---

## 7. Smallest Safe M6 Implementation Slice

**Slice M6-core (core/NAFLL boost to P0, MCLK stays at P8 405 MHz):**
1. **Prerequisites:** M4 (`gp106_pmu=1`) and M5 (`gp106_vbios_prom=1`) working on hardware; `gp107_clock_{domains,vfe,pstate,control}` generalized for `124c`/`1250` translation, `0x10` VPState header, and 0-controller `C+0x18` (stride 34).
2. **Sequence (behind `gp106_boost=1`, default 0):**
   - Upload `VOLT` (`0x13/0x12/0x14`) + `VOLT_LOAD` (`0x0e/0x01`).
   - Upload `CLK` domains (`0x0d/0x01`), `FLL`, `VIN` (skip disabled `C+0x18`), `VFE` (`0x13`), `THERM` (`0x05`).
   - Activate `VFE` (`0x13/0x02`), read evaluated VF curve (`0x0d/0x05`), raise core voltage via `VOLT_SET_VOLTAGE` (`0x0e/0x05`) and verify `0x20340`/`0x20344`, then program core/GPC/XBAR/SYS NAFLLs to the stock P0 point (leaving MCLK at 405 MHz P8).
   - Arm VBIOS-derived thermal guard (`0x20460`, target 83 °C / trip 92 °C) with fail-closed step-down on fault or teardown.
3. **Bring-up notes to add:** `0x4c47_018b..019e` (already in `gp107_pmu.rs`) plus `0x4c47_01f0..01f3` (GP106 core clock target MHz, verified VID mV, thermal guard trip/restore).
4. **Expected observables vs stock:**
   - `clock_khz`: rises from boot (~139–600 MHz) toward stock **1,809,500 kHz** (1809.5 MHz); `fp32_fma_GFLOPS` rises from 1510 toward ~4800 GFLOPS `[I]`.
   - `mem_clock_khz`: remains at boot **405,000 kHz** (P8) and DRAM bandwidth remains ~16.5 GB/s until a separate M7 GDDR5 MCLK slice.
5. **Risks:** Uncalibrated NAFLL/VF point if VFE or FLL table parsing diverges; mitigated by fail-closed `set_verified_voltage`, thermal guard, and disposable VFIO VM execution.

---

## 8. Explicit Unknowns

1. **Exact `99 °C` slowdown / `102 °C` shutdown source:** `P+0x50` (`0x2da3f`) encodes `83 °C` target / `60 °C` min / `92 °C` max, not `99`/`102 °C`; the exact VBIOS field or `0x204xx` fuse/default for `99`/`102 °C` was not located.
2. **GDDR5 MCLK `SEQ` script register sequence:** The exact FBPA/FBIO/DRAMPLL register sequence (`0x9a0xxx`, `0x1373f4`, `0x132000`) and GDDR5 training steps that `_nv020145rm` / `_nv020830rm` emit for GP106 P8 ↔ P0 were not traced end-to-end (M7 scope).
3. **`NVDEC` / `PMGR` live power telemetry (`0x2080a613`):** The exact `PMGR` (`unit 0x18`) query command layout for board power (`11.81 W` in `smi_q.txt`) was not traced.
4. **`Perf+0x33f` (PCIe gen switching) default:** Still unverified in static REA (`m3-pcie-rea.md` §2.1); P-state-driven gen switching is deferred until P-state transitions are wired.
