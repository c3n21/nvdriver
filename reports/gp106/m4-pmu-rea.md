# M4: signed PMU on GP106 (GTX 1060 6GB): REA, gap analysis, admission

Snapshot 2026-12-05, branch `gp106/m4-pmu` (base `gp106/dev` 57fe8d30). Offline only: no GPU, no `/dev/nvidia*`, no module load.

Evidence tags:
- **[E]**: original 580.178.04 instructions executed under Unicorn (`tools/check_gpu_memory_placement_binary.py` harness).
- **[D]**: static disassembly of `nv-kernel.o_binary` (sha256 `5269a23f…6f4b`).
- **[offline]**: host tests.
- **[hyp]**: hypothesis.

No result here is [HW-own].

## 1. Firmware: what chip HAL 0x20 selects

### 1.1 Method

`tools/gp106/pmu_hal_diff.py` builds the harness template for chip HAL 0x1e/0x1f/0x20/0x21 (GP102/GP104/GP106/GP107, PMC_BOOT_0 `0x13{2,4,6,7}000a1`) and then does three things:

1. It runs every binder and property initialiser listed in `reports/gv100-engine-hal-bindings.json` for these classes: PMU, KernelPmu, OBJSEC2, OBJACR, OBJLSFM, OBJBSP, Perf, Therm, OBJVOLT, ClockManager, Pmgr, Fan, Lpwr. It also runs the Falcon binder `_nv005876rm` and the display binder `_nv005960rm`. The display binder runs for display-IP index 0..31 (RmHalspecOwner+0x12).
2. It records every object slot that holds a function, plus every other object byte, and diffs GP106 against GP107.
3. It executes the original firmware getters.

Output: `reports/gp106/m4-pmu-hal-diff.json`. The harness's property-byte diff is non-empty for GP106 against GP100 (0x1d), which shows the comparison is sensitive.

### 1.2 Results [E]

| Selection | GP106 (0x20) | GP107 (0x21) | GP102/GP104 |
|---|---|---|---|
| PMU LS image getter, PMU+0x318 | `_nv052098rm`, bundle **0x1143768** (0x12 0x114f680, 0x23 0x114f698) | same | same |
| PMU LS signature getter, PMU+0x378, via `_nv052142rm` | `_nv052124rm`, **0x114b120** | same | same |
| SEC2 LS getter, SEC2+0x2d8 | `_nv055720rm`, **0x11404c8** (0x23 0x1153af0, 0x12 0x1153b08, 0x27 0x1153b20) | same | same |
| HS ACR load getter, OBJACR+0x1f0 | `_nv016888rm`, **0x1143150** (0x23/0x18/0x3d/0x39/0x3b/0x3a) | same | same |
| SEC2 HS boot loader, SEC2+0x3a0 | `_nv055663rm`, **0x11401d8** | same | same |
| DPU LS getter, display+0x1548 | `_nv023245rm` (**0x1146300**) at display IP **7**; `_nv023249rm` (0x1146238) otherwise | `_nv023245rm` at display IP **8** | IP 7 |
| NVDEC LS image, OBJBSP+0x288 | `_nv018327rm` → **0x1147160** (0x38300 B) | `_nv018328rm` → 0x11471c0 | n/a |
| NVDEC LS descriptor, OBJBSP+0x2c8 | `_nv018301rm` → **0x1147130** (0x16c B) | `_nv018302rm` → 0x1147190 | n/a |
| NVDEC LS signature, OBJBSP+0x2e8 | `_nv018350rm` → **0x11475e0** (Falcon 4, v1) | `_nv018351rm` → 0x11475f8 | n/a |

GP106 and GP107 bind identical function slots **and** identical property bytes for PMU (91 slots), KernelPmu, OBJSEC2 (105), OBJACR (79), OBJLSFM (18), Falcon (104), Therm (69), OBJVOLT, Fan and Lpwr (33).

So these are the same for GP106 and GP107:
- the PMU image (super-surface layout, boot vector 0x5e00, OS word, queue layout);
- the PMU HAL used by the LS start, the FBQ transport and detach;
- the HS ACR, which runs on SEC2 for both.

This resolves the "GP106 PMU ucode layout unknown" item in `gp102-power-reuse.md` §2 for the PMU image itself.

The only slots that differ between GP106 and GP107:

| Class | Slots | Meaning |
|---|---|---|
| OBJBSP | 7 | Above, plus +0x200/+0x210. GP106 `_nv046977rm`/`_nv046967rm` against GP107 `_nv018388rm`/`_nv018376rm`, on the NVDEC HS path; not M4. |
| ClockManager | 4 | +0x378, +0x4b8, +0x590, +0x668. [D] GP107's +0x668 `_nv019808rm` touches the NAFLL/FLL controllers at 0x132a14, 0x1e0214…0x1e1614, 0x136414, 0x136e14. GP106 binds `_nv019804rm` = `xor eax,eax; ret`. +0x590 is also a stub on GP106 (`_nv021117rm`). |
| Perf | 3 | +0x208 (GP106 stub `_nv050694rm`), +0x250, +0x260. |
| Pmgr | 2 | +0x248, +0x258. |
| Display | 142 of 746 | At display IP 7. |

**Consequence:** the GP107 FLL/NAFLL clock model does not carry over to GP106 in 580. That rules out M5/M6 reuse, not M4.

### 1.3 Packs

Both packs use the `NVRSFW01` container. They are digest-pinned through manifests, and `--check` passes for all four packs.

- `tools/extract_gv100_firmware.py --gp106-pmu`:
  - Output: `target/firmware/nvidia-rs/580.178.04/gp106-pmu.fw`, 12 records, 359 336 B, sha256 **`e08acb26dc0ba78f4fe736d4647159873c3ab74bd8e9a5721c3362ceb11cca2e`**. Manifest: `reports/gp106/gp106-pmu-firmware.json`.
  - Same layout as `gp107-pmu.fw` (PMU 3, SEC2 3, DPU 3, NVDEC 3) with the GP106 NVDEC records.
- `tools/extract_gv100_firmware.py --gp106-acr`:
  - Output: `gp106-acr.fw`, 14 records, 224 888 B, sha256 **`23baa97d1f77385d49ab17b5013b534f8db623bf7ecfc48c7f29291e4f1eabcf`**. Manifest: `reports/gp106/gp106-acr-firmware.json`.
  - Records: the six HS ACR records, the SEC2 HS loader 0x11401d8, the PMU and SEC2 LS bundles, and the PMU signature.
  - It reproduces from static data, byte for byte, the container that `tools/gp106/acr_firmware.py` (#183) writes from Unicorn runs (`cmp` identical), so the existing `gp106_acr`/`gp106_wpr` oracle tests keep their input.
- `--family all` now also writes both GP106 packs. `install.sh` extracts them.
- Unchanged digests for reference:
  - `gp107-pmu.fw` `a5c3d210…4de4a`
  - `gp107-acr.fw` `c2384e47…7aa5d8`
- Signatures in `gp106-pmu.fw`: PMU Falcon 0 v2, SEC2 Falcon 7 v2, DPU Falcon 1 v1, NVDEC Falcon 4 v1.

## 2. Gap analysis of the GP107 signed-PMU path for GP106

Class key:
- **R**: reusable as is.
- **N**: needs GP106 data from 580.
- **B**: needs board VBIOS data.
- **U**: unknown.

The `gp107_firmware.rs` line numbers are after this change.

| # | Item (file:line) | GP107 | 580 for chip 0x20 | Class |
|---|---|---|---|---|
| 1 | PMU path gate `adapter_start.rs:2696` (`== Gp107` → `try_gp107_runtime_clock`) | Clock path | n/a | Now has a GP106 branch, `adapter_start.rs:2701` → `try_gp106_pmu_session` (`:2612`). |
| 2 | `prepare_runtime_clock` hardcodes `ChipId::Gp107` (`gp107_firmware.rs:2084`) | GP107 packs | Same LS/HS records except NVDEC (§1) | **R** after `gp10x_pmu_admission::firmware(chip)`. GP106 uses `prepare_pmu_session` (`:2035`). |
| 3 | Pack names `gp107-{acr,pmu}.fw` (`gp107_firmware.rs:307,354`) | gp107 | gp106 packs | **R** (chip-selected now). |
| 4 | NVDEC LS records 0x11471c0/0x1147190/0x11475f8 | GP107 getters | 0x1147160/0x1147130/0x11475e0 [E] | **N, done** (`gp10x_pmu_admission.rs`). |
| 5 | DPU LS 0x1146300 + signature 0x1147a60 | IP 8 | Same getter at IP 7 [E]. GP106's runtime display-IP index is not traced [hyp: 7, since 580 gives the Pascal DPU only to IP 7 on 0x1e..0x20]. The signature follows the image. | **R** [hyp] |
| 6 | WPR composition `gp107_wpr::compose_pmu_clients` (`gp107_wpr.rs:390`): NVDEC, GPCCS, FECS, DPU, PMU, SEC2, region 0x100000 | Yes | Same LSFM HAL [E]. GP106 composes to exactly 0x100000 with Linux gp106 FECS/GPCCS [offline] | **R** |
| 7 | GP106 WPR today: FECS/GPCCS/SEC2 from Linux firmware, 0x40000 (`gp107_wpr::compose`) | n/a | 580 puts PMU+SEC2 (+DPU/NVDEC) in WPR | The PMU session replaces it when `gp106_pmu=1`. |
| 8 | PMU/SEC2/DPU HWCFG (0x10a108, 0x87108, 0x627108) | Read at run | Same registers via same Falcon HAL [E]. DPU base for GP106 [hyp] | **R**. GP106 refuses 0/~0/0xbadXXXXX words and falls back. |
| 9 | PMU LS start (`pmu_ls_start.rs`): boot vector 0x5e00, OS word 0x02498436, `lpwr_gating`, GATING_* | PMU HAL | Identical PMU/Lpwr bindings and properties [E] | **R** |
| 10 | FBQ transport `Transport::for_gp107` (`pmu_fbq.rs:377`), HPQ 0x10a4a0 | PMU HAL | Identical [E] | **R** |
| 11 | PMU instance VA limit `pmu_bar2::VA_LIMIT` (`gp107_pmu.rs:125`, `_nv052304rm`) | GP107 | Same function bound [E]; its inputs are not separately traced | **R** [hyp] |
| 12 | Super-surface offsets (CLK/VFE/THERM/VOLT classes, `gp107_pmu.rs:225-292,780`) | PMU image | Same PMU image [E] | **R** (layout). The tables that fill them are not R. |
| 13 | `read_clock_state` FLL_BASES 0x1e0200/0x1e0600/0x136400/0x136e00 + VID 0x20340/4 (`gp107_pmu.rs:39`) | GP107 | ClockManager+0x668 is a stub on GP106 [D]. The NAFLL registers may not exist. | **U**. Not read in the session mode. |
| 14 | VBIOS via ACPI `_ROM` only (`gp107_pmu.rs:297,382`; `rom_acpi_adapter.c`) | P2000 laptop | Desktop card: no `_ROM` | **B**. Needs a PROM source; not used by M4. |
| 15 | Board identity gate PCIR 10de:1cba (`gp107_pmu.rs:311`) | P2000 | n/a | **B**. Never reached for GP106. |
| 16 | Clock domains (9 HAL domains), programs, FLL (pointer 0x10, stride 15, domains 0/1/3), VIN (v10, stride 3), controllers (pointer 0x18, stride **42**) | GP107 VBIOS | ROM image0: domains `10 07 09 09`, programs `10 08 0d 1e 03 04 02 01`, FLL `10 06 0f 09`, VIN `10 09 03 09`, controllers `10 06 22 09` (stride **0x22 = 34**). 580 uses stubs for the GP107 FLL slots. | **N+B** |
| 17 | Perf-token tables (pstate 0x00, thermal 0x14/0x48, CVB/VFE 0x20, base clock 0x38) | VBIOS | The option-ROM BAR dump (`vbios.rom`, 2 images, last = EFI) does **not** contain them; the pointers (0x19955…) land in the EFI image. They live in the extended image, which needs a full PROM read. | **B** |
| 18 | Voltage tables (Perf 0x68/0x6c/0x70) | rail stride 11, device 24, policy 9 | ROM: rail `10 05 0b 01`, device `10 04 18 08`, policy `10 05 09 01` (headers match). GPIO 0x81/PWM path not checked. | **B** (partly matching) |
| 19 | VOLT_LOAD / SET_VOLTAGE / FLL request / VFE active (`gp107_pmu.rs:629,688,801`; `gp107_clock_transition.rs:101`) | Writes clocks/voltage | ClockManager/Perf/Pmgr differ (§1.2) | **N**. Unreachable for GP106 (§3). |
| 20 | CUDA boost RPC gate `rmapi_engine.rs:4223` (`!= Gp107` → NOT_SUPPORTED) | GP107 | n/a | **R**. Keeps boost off on GP106. |
| 21 | Thermal: GP107 path sends thermal tables only; telemetry reads 0x20400 (`rmapi_node.rs:1942`) | Generic | Therm HAL identical [E] | **R** for the temperature read. Limits are B. |
| 22 | Telemetry "NAFLL" frequency reads 0x132a58/0x136458/0x136e58/0x136658 (`rmapi_node.rs` `update_live_telemetry`) | GP107 NAFLL | GP106 clock HAL differs (row 13) | **U**. Values on GP106 are not trustworthy until REA'd; pre-existing behaviour, unchanged. |
| 23 | NVDEC HS scrubber slots OBJBSP+0x200/+0x210 differ | — | GP106 real functions vs GP107 stubs | **U** (VPR scrub path, not M4). |

**Verdict:** the PMU boot, communication and ACR/WPR part is a small, data-only gap. It came down to the NVDEC records and the pack names, and everything else is identical HAL in 580. The clock, voltage and VBIOS part is a large gap: GP106 has a different 580 clock HAL, and the Perf-token tables are missing from the available ROM.

## 3. Implemented: PMU session only, `gp106_pmu=0` by default

- **Module parameter.** `kernel-open/nvidia/gpu_owner.c`: `gp106_pmu` (bool, 0400, default 0), accessor `nv_rs_gp106_pmu()`. It is a C function, so there is no `-u` entry.
- **`nv_rs_core::gpu::gp10x_pmu_admission`.**
  - `pmu_mode(chip, gp107_clock, gp106_pmu)` returns `RuntimeClock` only for GP107, `SessionOnly` only for GP106 with the parameter, and `Disabled` otherwise.
  - `firmware(chip)` returns the pack names and NVDEC records.
  - Record constants are shared by the kernel.
- **`gp107_firmware.rs`.**
  - `PmuRun::{Absent, Session, Clock(&board)}` replaces `Option<&RuntimeClockBoard>`.
  - `Session` starts the PMU (`Session::start`: LS start, INIT, ACR region, SEC2 bootstrap) and bootstraps FECS/GPCCS through it. It never calls `start_runtime_clock`. It never builds `BoardGroups`, so no VBIOS read happens and no VFE/VOLT/CLK/THERM command is sent. It reads no FLL/VID baseline. Teardown is `Session::stop` (detach, gating restore), then ACR unload.
  - `run_runtime_with_pmu_session` passes no `RuntimeClockControl`, so runtime event 4 (CUDA boost) completes with 0x56, and `rmapi_engine.rs:4223` rejects it before that.
  - The GP107 behaviour is unchanged: same packs, records and order. `Clock` is the old `Some(board)`.
- **`adapter_start.rs`.** `try_gp106_pmu_session` runs after the GP107 attempt.
  - Notes: `0x4c47_01d1`=1 when the session is chosen, `0x4c47_01d0`=errno on fallback.
  - A preparation or init failure falls back to the existing Linux SEC2 path.
- **Tests** [offline]:
  - 5 unit tests in `gp10x_pmu_admission`. GP106 can never reach `controls_clocks()`, defaults off, GP107 is unchanged, other chips are off, and the firmware names and records are checked.
  - The ignored integration test `src/nvidia/tests/gp106_pmu_firmware.rs` (needs `GP106_PMU_FIRMWARE_PACK` and `NV_RS_FIRMWARE_ROOT`). It decodes all 12 records, checks the Falcon IDs and composes the six-client WPR: exactly 0x100000, order 4,3,2,1,0,7.
- **Results:**

  | Check | Result |
  |---|---|
  | `cargo fmt --all -- --check` | 0 |
  | `cargo clippy --workspace --all-targets -D warnings` | 0 |
  | `cargo test --workspace` | 1496 passed, 0 failed, 168 ignored |
  | Pack test with env | 1 passed |
  | `make modules` | `"passed": true`, largest stack 1016 |
  | Rust object | 0 `memcpy`/`memset`/`memmove` refs |

  `reports/kernel-module-codegen-validation.json` was reverted afterwards.

Not verified: any hardware behaviour; the DPU display-IP hypothesis (row 5); whether the GP106 PMU firmware reaches INIT on silicon.

## 4. Next hardware run (needs explicit approval; VFIO lab only)

1. **Stage the packs.** Make the packs visible in the guest.
   - Stage `target/firmware/nvidia-rs/580.178.04/gp106-{pmu,acr}.fw` under the shared `kernel-open` dir (for example `kernel-open/fw/nvidia-rs/580.178.04/`).
   - Before `insmod`, have `guest-test.sh` write `/nvdriver/fw` to `/sys/module/firmware_class/parameters/path`.
   - `hardware.firmware` holds only linux-firmware today.
2. **Run.** `LAB_MODPARAMS="gp106_pmu=1" tools/gp106/vfio-lab/run.sh rust m4-pmu-session`, with the host health checks from AGENTS.md §2 before and after.
3. **Expected notes, in order:**

   | Note | Expected value |
   |---|---|
   | `0x4c47_01d1` | 1 |
   | `0x4c47_0010` | 0x100000 |
   | `0x4c47_0031` | — |
   | `0x4c47_0034` | WPR lo>>16 |
   | `0x4c47_00d1` | PMU INIT |
   | `0x4c47_0185` | 0 (ACR region) |
   | `0x4c47_0186` | 0 (SEC2 bootstrap) |
   | `0x4c47_0188` | sctl&3==1 |
   | `0x4c47_0189`/`018a` | 0 (FECS/GPCCS via PMU) |

   After those, the golden context and CUDA run as at M1/M2, with `nvidia-smi` clocks unchanged. At rmmod: `0x4c47_0182`=1 (PMU detach), then ACR unload.
4. **Risks:**
   - The DPU IP hypothesis or a GP106-specific HWCFG makes the HS ACR reject the WPR. The expected result is then a `0x4c47_01d0` fallback, or a fatal error if SEC2 protection is half-set.
   - The PMU INIT timeout (2 s) is handled by the existing stop path.
   - The PMU firmware may apply its own LPWR/ELPG behaviour on GP106 once booted. The gating tables are restored at stop.
   - Unknown NAFLL telemetry values (row 22).
   - Everything runs inside the disposable VM. A failure costs a VM restart, and the host card stays on vfio-pci.
5. **After M4 works (M5/M6 plan):**
   - Read the full PROM through BAR0 0x300000 with extended-image address translation (row 17).
   - Decompile the GP106 ClockManager/Perf/Pmgr slots in §1.2 to derive the GP106 clock model; it is not FLL-based like GP107.
   - Only then design any clock or voltage write, behind its own parameter.
