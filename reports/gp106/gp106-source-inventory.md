# GP106 (GTX 1060 6GB, 10de:1c03, sub 1458:3716) source inventory

Scope: read-only source and git analysis. No hardware, no module builds, no `validate_all.sh`.
Path prefixes:
- `545:` = `scratchpad/wt/pr545` (HEAD `fcfd7944`, merge-base with master `7d7a8869`)
- `456:` = `scratchpad/wt/pr456` (HEAD `06769fe3`)
- `358:` = `git show pr/358:<path>` in the main repo (GP106 commit `38e29d9f`)
- `master:` = main repo `master` (`5879d3b3`)

Evidence tags: **[contributor hardware]** (a contributor's run on silicon, quoted from a commit or doc), **[offline]** (Rust or C unit/fixture tests), **[emulation]** (Unicorn replay of 580.178.04 instructions), **[static]** (read from source or firmware files). **[inferred]** marks my own reasoning.

Headline: #545 runs GP106 through a runtime that was **ported from Nouveau and uses linux-firmware blobs**. Its code comments cite Linux v6.8 Nouveau files throughout, for example `545:src/nvidia/kernel/gp107_firmware.rs:692,920,1063` and `545:src/nvidia/src/gpu/gp10x_gr_buffers.rs:23-27`. It is not the REA-derived 580.178.04 path that AGENTS.md §1 requires. The GP106 code that was REA-derived from the 580 driver (#183: memory, BAR2, WPR, SEC2) is in `nv_rs_core` but is **not called by the #545 kernel runtime**. Only #456, which was closed, wires it in, and #456 stops at ACR.

---

## 1. How the Pascal runtime in #545 is organized

### 1.1 Entry points (call chain)

1. **PCI probe.** `545:kernel-open/nvidia/pci_driver.c:444-446` matches any `10de` display-class device. `pci_driver.c:79-80` then applies the `pci_target` filter and calls `nv_rs_pci_admitted`.
   - `545:src/nvidia/src/hardware.rs:161-180` (`pci_admitted`) accepts class 3, subclass 0 or 2, vendor 10de, and any device not on the LEGACY branch list. 10de:1c03 is admitted.
   - The product table lists 1c03 as "NVIDIA GeForce GTX 1060 6GB", `Route::Proprietary` (`545:src/nvidia/src/hardware/generated.rs:190`). The subsystem ID 1458:3716 is not used anywhere [static].
2. **Owner creation.** `545:kernel-open/nvidia/gpu_owner.c:1253-1261` sets `owner->gp107 = true` when `(boot0>>20)&0x1ff` is 0x132, 0x134, 0x136 or 0x137. That flag enables the signed-runtime lifecycle: quarantine, stop/remove, AER, and the `prepare_remove` sysfs attribute (`pci_driver.c:395,417,474`).
3. **First open dispatch.** `545:src/nvidia/kernel/adapter_start.rs:3079-3102` sends Maxwell and Pascal to `boot_maxwell_pascal_pre_gsp` (`:1903`), which goes on to `boot_maxwell_pascal_pre_gsp_inner` (`:2473`).
4. **Signed runtime gate.** `adapter_start.rs:2494-2497`: `if runtime && matches!(profile.id, Gp102|Gp104|Gp106|Gp107) && try_gp107_signed_runtime(...)`.
5. **`try_gp107_signed_runtime`** (`adapter_start.rs:2415-2471`):
   - reads usable VRAM from 0x100ce0 and the debug fuse from `0x87408 bit20`;
   - requires more than 512 MiB of VRAM;
   - runs the VPR scrubber;
   - places the shadow WPR at `fb-128MiB` and the protected WPR 0x40000 above it;
   - loads `gp107_gr::NonContextInit` (sw_nonctx, sw_ctx, bundle, method);
   - takes the **PMU clock path only for `ChipId::Gp107`** (`:2454-2457`);
   - otherwise calls `gp107_firmware::prepare(profile.id, …)` and then `run_runtime`.

   A missing firmware file (-2) returns `Ok(false)`. The code then falls through to the legacy `gp10x.fw` path (`:2449-2452`, `:2459-2462`).
6. **RM and engine side.**
   - `545:src/nvidia/kernel/rmapi_engine.rs:3530` (`init_pascal_userd_bar1`), `:4190` (CE runlist from PTOP), `:4217` (`uses_gp107_ramfc`) and `:4397` (`pascal_userd_slot`) all list `Gp106`.
   - `:4223` (`gp107_cuda_boost`) is **GP107 only**.
   - C side: `545:kernel-open/nvidia/rmapi_node.c:4416-4421` sets `pascal_userd_gpu` for 0x130, 0x132, 0x134, 0x136 and 0x137. 0x132 and 0x136 were added by `400ea577`.

### 1.2 Every chip guard that mentions GP10x (in #545)

| Location | Guard | GP106 effect |
|---|---|---|
| `src/nvidia/src/gpu/legacy_hal_data.rs:391-411` | Profile `Gp106`: hal_index 0x20, arch 0x13, impl 0x06, MMU V2, ACR on SEC2, gr 0xc197, compute 0xc1c0, copy 0xc1b5, gpfifo 0xc06f, fault 0xb069 | Chip identification |
| `src/nvidia/src/gpu/legacy_hal.rs:136,169,181` | `ChipId::Gp106`; `firmware_pack_name` → `gp10x.fw`; ACR bundles `(0x1143150, 0x1143150)` | Legacy fallback path |
| `src/nvidia/src/gpu/gpu_arch.rs:68` | `(0x13,6,0,0) => 0x20 // GP106` | #183 REA architecture constructor |
| `kernel-open/nvidia/gpu_owner.c:1254-1261` | 0x132/0x134/0x136/0x137 → `owner->gp107` | Signed-runtime lifecycle |
| `kernel-open/nvidia/rmapi_node.c:4417-4421` | 0x130/0x132/0x134/0x136/0x137 → `pascal_userd_gpu` | BAR1 USERD mmap, blocks dma-buf export |
| `src/nvidia/kernel/adapter_start.rs:2494` | Gp102/Gp104/Gp106/Gp107 → signed runtime | Admitted |
| `src/nvidia/kernel/adapter_start.rs:2454` | `== Gp107` → PMU clock and boost path | **Not for GP106** |
| `src/nvidia/kernel/rmapi_engine.rs:3530, 4190, 4217, 4397` | Gp100/102/104/106/107 | USERD, CE runlists, RAMFC variant |
| `src/nvidia/kernel/rmapi_engine.rs:4223` | `Pascal(Gp107)` only | PERF_BOOST returns NOT_SUPPORTED on GP106 |
| `src/nvidia/src/gpu/gp10x_gr_buffers.rs:6-21` | Firmware directory macro: gp102/gp104/gp106, otherwise gp107 | `nvidia/gp106/*.bin` |
| `src/nvidia/src/gpu/gp10x_gr_buffers.rs:68-74` | `Gp104 \| Gp106 => GP104_GR` | GR constants shared with GP104 |
| `src/nvidia/src/rmapi/gpu.rs:8248-8249` | `arch[0]==0x130 && arch[1] in 2,4,6` → TPC mask 0 + OK for an inactive GPC | "original-handler parity is unverified" |
| `src/nvidia/src/rmapi/gpu.rs:8391-8404` | `pci==0x1b06_10de && [0x130,2,_]` → recorded GTX 1080 Ti engine list; `0x1cba` → P2000 Mobile | GP106 gets the generic `kernel_ce::engines(stage)` (`providers/kernel_ce.rs:313`) |
| `src/nvidia/src/rmapi/gpu.rs:2846` | `is_quadro_p2000_mobile` (1cba, impl 7) | Not GP106 |
| `src/nvidia/kernel/gp107_pmu.rs:310-313` | VBIOS PCIR must be `10de:1cba` | GP107 clock tables are P2000 Mobile only |
| `src/nvidia/src/gpu/gddr5x_timings.rs:267,691` | GDDR5X silicon only; test `BOOT0_GP106_A1 = 0x1360_00a1` must be rejected | GP106 GDDR5 is excluded |
| `src/nvidia/src/rmapi/providers/class_db.rs:146` | `arch[0]==0x130 && arch[1]!=0` → also exposes 0xc0b5 | Applies to GP106 |
| `src/nvidia/src/uvm/interface_abi.rs:355-356` | 0x131..=0x13f → `0xc1b5/0xc1c0` | Applies to GP106 |
| `kernel-open/nvidia/pci_driver.c` (#545) | None. **No GP106 device-ID list in #545** | Admission is by PMC_BOOT_0 only |

There are no guards on 1c03, 1b06 or 1c82 apart from those listed above. 1b06 appears only in the GTX 1080 Ti engine list. 1c03 and 1c82 appear only as test vectors in `src/nvidia/src/rmapi/gpu_tests.rs:8241-8300`, where 1c03 expects the generic engine list [static].

### 1.3 Chip-generic vs chip-specific in the #545 runtime

- **Generic GP10x:**
  - GPC, TPC and PPC topology is read from hardware (`545:src/nvidia/kernel/gp107_gr.rs:310-360`: 0x409604, 0x12006c, `0x500000+gpc*0x8000+0x2608/0x0c30`).
  - Zcull, raster and ROP setup comes from that topology (`gp107_gr.rs:441-478`).
  - The golden buffer is sized from topology (`gp10x_gr_buffers.rs:81-100`).
  - Also generic: TOP-table reset bits (`gp107_firmware.rs:692-713`), the SEC2 bind and falcon loader, the PRAMIN window, the BAR1 block, the flush page (`gp107_firmware.rs:442-575`), USERD and RAMFC, runlists, CE runlists from PTOP, and the VPR scrubber.
- **Per chip:**
  - firmware directory (`gp10x_gr_buffers.rs:6-21`);
  - `ChipGr` constants (`gp10x_gr_buffers.rs:41-74`);
  - the GP102 `r408840` hook (`gp107_gr.rs:223-226`).
- **GP107 or board specific (not used by GP106):**
  - the PMU, clock, voltage and boost modules (`src/nvidia/src/gpu/gp107_clock_*.rs`, `gp107_boost.rs`, `gp107_voltage.rs`, `kernel/gp107_pmu.rs`);
  - the `gp107-acr.fw` / `gp107-pmu.fw` packs (`gp107_firmware.rs:304,358`).

---

## 2. GP106-specific code that exists today

| Item | #545 runtime (kernel) | #183 REA core (`nv_rs_core`, offline only in #545 and master) |
|---|---|---|
| Chip id | `ChipId::Gp106`, impl 0x06 (`legacy_hal_data.rs:391-411`) | `gpu_arch.rs:68` HAL 0x20; PF metadata `gpu/gp106_pf_metadata.rs` ("Original005722/005825; GP106 arch13/impl6") |
| GR topology | Read from HW. The only GP106 number is in a test: `attribute_bytes(…, 2 GPCs, 3 PPC, 10 TPCs, ppc_tpc_max 2) + bundle + pagepool == 0x22ac00` (`gp10x_gr_buffers.rs:142-148`). #358 labels it "measured … 10-TPC GP106 0x22ac00" (`358:src/nvidia/kernel/gp107_gr.rs`, comment above `GOLDEN_BUFFER_BYTES`) [contributor hardware, P106-100] | — |
| GR constants | `GP104_GR`: gpc_nr 6, tpc_nr 5, ppc_nr 3, alpha 0x800/0xc00, beta 0x320, gfxp 0xba8, token 0x900 (`gp10x_gr_buffers.rs:52-62`). Source: Nouveau, which "drives GP106 with gp104_gr" (`:24`) | — |
| Firmware | linux-firmware `nvidia/gp106/{gr/fecs_*,gr/gpccs_*,gr/sw_*,sec2/{desc,image,sig}-1,acr/{bl,ucode_load,ucode_unload,unload_bl},nvdec/scrubber}.bin` (`gp107_firmware.rs:221-287`, `gp107_gr.rs:34,146-148`, `gp107_firmware.rs:899`) | 580-extracted `gp106-acr.fw` (#456 only; see §5) |
| ACR / WPR / SEC2 | WPR shadow = FECS + GPCCS + SEC2-LS (`src/nvidia/src/gpu/gp107_wpr.rs:337-374`), region exactly 0x40000 (`gp107_firmware.rs:27,267`). ACR HS is linux-firmware `acr/ucode_load` (`LoadUcode::Linux`, `:270-271`) | `gpu/gp106_acr.rs`, `gp106_wpr.rs` (PMU + SEC2 only), `gp106_sec2_{boot,control,inputs,run,tlb}.rs`, `gp106_upload.rs`, `mmu/gp106_sec2*.rs` |
| Memory init | None. Relies on a POSTed board. Usable VRAM is read from 0x100ce0 (`src/nvidia/src/mmu/vram.rs:51`). There is no devinit check in the signed runtime (the grep for `devinit\|0x2240c` in `gp107_*.rs` is empty) | `mmu/gp106.rs` (regions, heaps, placement; synthetic 6 GiB case `mmu/gp106_tests.rs:469-494`), `mmu/gp106_bootstrap.rs` |
| BAR1 / BAR2 | BAR1 USERD in its own root (`rmapi_engine.rs:3523+`) plus a scratch BAR1 block (`gp107_firmware.rs:479,1226,1428`). **No BAR2** (VRAM goes through the PRAMIN window) | `mmu/gp106_bar2_tables.rs`, `mmu/bar2_setup.rs` GP106 plan (`bar2_setup_tests.rs:722-1094`) |
| Golden context | Host-generated Nouveau gf100/gp104 `grctx` sequence from `sw_ctx/sw_bundle_init/sw_method_init` (`gp107_gr.rs:136-280`). FECS sizes are queried (`gp107_firmware.rs:1065+`). GP106 has its own FECS boot-interrupt acknowledgement (`gp107_firmware.rs:1067-1075`: "A P106-100 (GP106) FECS raises its host interrupt during boot (ucode code 0x18 in mailbox 6)") | — |
| CE / PCE-LCE | Generic: `kernel_ce::engines(stage)` (`providers/kernel_ce.rs:313`); `ce_all_caps_for_arch` 0x130 branch with max_lce 4 for impl ≤ 6 (`rmapi/gpu.rs:3806-3850`); CE runlists from PTOP (`rmapi_engine.rs:4186-4200`) | — |
| Class list | GV100 descriptor DB remapped per architecture (`class_db.rs:99-130`, plus 0xc0b5 at `:138-154`); test row `[0x130,6,0xa1] → 0xc197/0xc1c0 // GP106 (P106-100)` (`class_db.rs:240`) | — |
| VBIOS | Not parsed for GP106. The GP107 parser is gated to 1cba (`gp107_pmu.rs:310`) | PF/ROM constructor oracles (`gpu/pf_construct.rs`, `tools/gp106/pf_cpu.py`) |

Local fact about **this** machine (not geodd03) [static, checked]: `/run/current-system/firmware/nvidia/gp106/` has every file #545 requests, stored as `.zst`. They resolve into the `linux-firmware-20261019` store path through the gp102 directory. I compared SHA-256 of the decompressed files:

- GP106 and GP104 have identical `acr/*`, `sec2/*`, `nvdec/scrubber`, `gr/sw_{ctx,nonctx,bundle_init,method_init}`, `gr/fecs_bl`, `gr/gpccs_bl` and `gr/gpccs_inst`.
- GP106 differs from GP104 only in `fecs_inst`, `fecs_data`, `fecs_sig`, `gpccs_data` and `gpccs_sig`.

[inferred] So the netlist inputs to golden-context generation are byte-identical between GP106 and the GTX 1070 that was shown working.

---

## 3. Status of each subsystem for GP106

Classes: (1) directly reusable, (2) reusable after generalization, (3) needs a GP106-specific implementation, (4) board-specific config, (5) needs hardware validation, (6) unknown or blocked.

| Subsystem | Class | Justification |
|---|---|---|
| Device discovery / PCI admission | **1** | Generic class match plus `pci_admitted` (`hardware.rs:161-180`). The ChipId comes from PMC_BOOT_0 (`legacy_hal_data.rs:391`). 1c03 is in `generated.rs:190`. |
| FB / memory init | **5 / 6** | No devinit and no memory training in the signed runtime. It needs a VBIOS-POSTed card. An unPOSTed secondary GTX 1060 is unhandled [inferred]. The INSTALL note says "A zero value can indicate that the platform firmware did not initialize the GPU" (`545:docs/INSTALL.md` diff). VRAM sizing through 0x100ce0 is generic. |
| BAR1 | **1 → 5** | The Pascal USERD BAR1 root admits 0x136 (`rmapi_node.c:4420`, `rmapi_engine.rs:3530`). It was proven on GTX 1070 and GTX 1080 Ti, never on GP106. |
| BAR2 | **1** (n/a) | #545 does not use BAR2. #183 has a REA BAR2 model, offline only. |
| WPR / ACR / SEC2 | **1 → 5** | The linux-firmware ACR images are identical for GP104 and GP106. WPR composition is generic. A P106-100 "gets through secure boot and FECS" (§7). This is **not** the 580 ACR blob (parity gap). |
| PMU signed firmware | **3** | The GP107 path is board-locked to P2000 Mobile (`gp107_pmu.rs:310`) and chip-locked (`adapter_start.rs:2454`). GP106 runs with no driver PMU: boot clocks only. |
| FECS / GPCCS | **1 → 5** | gp106 linux-firmware plus the P106 interrupt acknowledgement (`gp107_firmware.rs:1067-1075`). FECS boots on a P106-100 [contributor hardware]. |
| Golden context | **5 (high risk)** | GP104 algorithm and constants, topology from HW. **The P106-100 golden context "does not go idle"** (§7), and P104-100 shows the same symptom, while the GTX 1070 works. No commit after #358 changes the GP106 path (`diff 358 vs 545 gp107_gr.rs` is refactoring plus the GP102 hook only). |
| FIFO / runlist / channels | **1 → 5** | Unified Pascal encoders, `uses_gp107_ramfc` includes Gp106 (`rmapi_engine.rs:4217`). The implicit-TSG preempt fix (`2049a768`) and the CILP→CTA fallback (`fcfd7944`, `rmapi_engine.rs:3190-3193`) are generic. |
| CE routing | **2 / 5** | The PTOP decode is generic. `ce_all_caps` and the engine list are generic, with only GTX 1080 Ti and P2000 Mobile recordings. There is no GP106 stock recording. |
| RM class list / controls | **2 / 5** | Remapped GV100 class DB (`class_db.rs:99-130`). Volta-only NVDEC/NVENC classes (`0xc3b0`/`0xc3b7`) pass through unmapped on Pascal [inferred]. The inactive-GPC TPC-mask exception is "unverified" (`gpu.rs:8249`). The name string returns "NVIDIA Pascal GP10x" (`gpu.rs:3058`) instead of the product name. |
| UVM | **2 / 5** | Pascal class split (`uvm/interface_abi.rs:355-356`), Pascal parent properties (`uvm/va_space.rs:117-130`). No Pascal UVM workload evidence in the reports [static]. |
| Clocks / boost | **3 / 4** | GP106 runs at boot clocks. The reported defaults are GP102-like (see §4). Boost needs VBIOS clock tables, a PMU pack and a board image for 1458:3716. |
| Thermal / fan | **6** | No driver PMU → no driver fan or thermal policy for GP106. Behaviour falls back to VBIOS/hardware defaults [inferred]. Power limits report GV100 values (`nvml_ctrl.rs:944-950`). |
| PCIe | **1 / 4** | The Gen-override opt-in is reached only on the non-runtime path (`adapter_start.rs:2530`). A retail 1060 needs nothing. |
| VPR scrub | **1 → 5** | `gp10x_vpr_scrub` is generic. `nvdec/scrubber.bin` exists for gp106 and is identical to gp104. Proven on 1080 Ti only. |
| Teardown / PCI removal | **1 → 5** | `owner->gp107` covers 0x136 (`gpu_owner.c:1257`): quarantine, `prepare_remove`, AER (`pci_driver.c:395,417,474`). Not exercised on GP106. |
| Console / efifb handoff | **4 / 6** | #545 has no `aperture_remove_conflicting_pci_devices`. #456 adds one for GP106 (`456:kernel-open/nvidia/pci_adapter.c:199`). If the 1060 drives the boot console this is unresolved [inferred]. |

---

## 4. Hardcoded values that depend on chip or board

- **Wrong for GP106 (GP102 / 1080 Ti / GV100 values):**
  - `545:src/nvidia/src/rmapi/gpu.rs:2698-2700`: `(0x130, _) => (1_480_500, 1_582_000, 1_251_000)` kHz is applied to **all GP102..GP108**. Those are GTX 1080 Ti / GDDR5X numbers. A GTX 1060 6GB is about 1506 MHz base, 1708 MHz boost and 8 Gbps GDDR5 [inferred from public specs]. RM and NVML clock queries would report wrong values.
  - `545:src/nvidia/src/rmapi/nvml_ctrl.rs:944-950`: `pwr_limits_for_arch` returns `GV100_PWR_LIMITS` for every non-GV11B GPU, so a 120 W card reports V100 limits.
  - `545:src/nvidia/src/rmapi/gpu.rs:3057-3058`: the name is "NVIDIA Pascal GP10x" for 0x131..0x13f, not "NVIDIA GeForce GTX 1060 6GB", even though `generated.rs:190` has the string.
  - `kernel_ce::gtx_1080_ti_engines` (`providers/kernel_ce.rs:351-366`) is correctly scoped to 1b06 plus impl 2 and does **not** apply to GP106 (test `gpu_tests.rs:8241`).
  - `gddr5x_timings` and `apply_opt_in_gddr5x_timings` refuse GP106 (`gddr5x_timings.rs:267,462-470,691`), which is correct.
- **Sized for GP102 but a safe superset:**
  - `CONTEXT_LIMIT = 0x2c0000` (`gp107_firmware.rs:462`);
  - `GOLDEN_BUFFER_BYTES = maximum_golden_bytes(GP102_GR)` (`gp107_gr.rs:131-133`), 0xb26000 (`gp10x_gr_buffers.rs:165-166`);
  - `USERD_CHANNELS = 4096`, `MMU_BUFFER_BYTES = 0x20000` (`gp107_firmware.rs:469-470`).
- **Layout constants:**
  - WPR region 0x40000 (`gp107_firmware.rs:27`), shadow `fb - 0x0800_0000` (`adapter_start.rs:2443`), VRAM floor 512 MiB (`:2435`).
  - [inferred] The GP106 FECS, GPCCS and SEC2-1 sizes (about 21 KB + 2 KB + 13 KB + 2 KB + 110 KB) fit in the 256 KiB WPR alignment, as GP107's do.
- **Topology:** nothing hardcoded for GP106 beyond the `GP104_GR` maxima (6×5×3). The real count is read from HW. The GP106 test assumes 2 GPCs and 10 TPCs (`gp10x_gr_buffers.rs:144`).
- **Voltages, VBIOS offsets and PCI IDs:**
  - The only VBIOS gate is GP107-specific (PCIR `10de:1cba`, `gp107_pmu.rs:310`).
  - #456 hardcodes the GP106 PCI ID list 1c00..1c70 (`456:kernel-open/nvidia/pci_driver.c:76-90`) and 580 bundle descriptors (`456:tools/extract_gv100_firmware.py:99-100`: `"gp106-acr": (0x1143150, 0x11401d8, 0x1143768, 0x11404c8)`; `456:src/nvidia/src/gpu/firmware_pack.rs:41`).
  - Nothing in any tree knows subsystem 1458:3716 [static].

---

## 5. GP106 init in #545 vs #456 vs #358

| Aspect | #358 (`38e29d9f`, old base) | #545 (`0f175d8c` replays 38e29d9f, plus 9 commits) | #456 (closed) |
|---|---|---|---|
| Goal | CUDA runtime on GP104/GP106 | Same, plus GP102, on the current #332 base | GP106 first-open ACR only |
| Chip selection | `chip_dir()` global (4 or 6) | Per-adapter `ChipId` (`2dce9a69`) | `profile.id == Gp106` branch before the legacy path (`456:adapter_start.rs:2363-2369`) plus PCI-ID takeover (`pci_driver.c:76-110`) |
| Firmware | linux-firmware `nvidia/gp106` | Same (`gp10x_firmware_file!`) | **580-extracted** `nvidia-rs/580.178.04/gp106-acr.fw`, 14 records: HS, SEC2 bootstrap, PMU LS, SEC2 LS (`456:src/nvidia/kernel/firmware_pack.rs:11,99-103`) |
| ACR blob | linux-firmware `acr/ucode_load` (Nouveau-signed release) | Same | 580's HS image (bundle 0x1143150), REA-checked loader |
| WPR contents | FECS + GPCCS + SEC2 | Same (`gp107_wpr.rs:337-374`) | **PMU + SEC2 only** (`tools/gp106/wpr.py:2,156`). **No FECS or GPCCS**, so GR cannot start |
| Memory / BAR2 | PRAMIN + BAR1 scratch | Same | REA memory discovery (`boot_gp106_memory`, `456:adapter_start.rs:1722-1790`), BAR2 commit (`gp106_bar2.rs`), DMA flush page (`gp106_flush.rs`), SEC2 exec with MAILBOX0/WPR-bounds acceptance (`gp106_sec2_exec.rs`) |
| FECS method sequence | Nouveau: FECS ready → method 0x21 size query, etc. (`gp107_firmware.rs:1065+`) | Identical for GP106. Adds the P106 boot-interrupt acknowledgement (also present in #358) | **None** (no fecs/gpccs/golden matches in `456:src/nvidia/kernel/gp106_*.rs`) |
| Golden context | Nouveau gp104 grctx generator, fixed 0x340000 buffer | Same algorithm. Buffer sized from topology (`29e2b102`). GP102-only `r408840`. **No GP106-specific change** | None |
| Console handoff | — | — | `aperture_remove_conflicting_pci_devices`, Linux ≥ 6.0 (`456:pci_adapter.c:199`; commit `4f7cdac0`) |
| PM | — | Signed-runtime retirement | Invalidates cached ACR acceptance on PM transitions (`nv_rs_gp106_power_transition`, `456:adapter_start.rs:3028`) |
| Hardware evidence | P106-100: secure boot and FECS OK, golden context not idle. GTX 1070: CUDA OK | No GP106 run ("Current validation is offline only", `0f175d8c` message) | None ("on-device execution are outside this validation", `456:reports/gp106-core-validation.md`) |

Assessment:

- **#545 is the only tree that gets anywhere near CUDA on GP106.** Its GP106 golden-context path is unchanged from #358, and that path is the one recorded failing on a P106-100. #456 is more parity-faithful (580 ACR blob, REA BAR2/SEC2, Unicorn-checked) but is a dead end for CUDA by itself: it has no GR, no FECS and no channels, and it is mutually exclusive with #545 because both claim GP106 before the legacy path.
- **What #456 has that #545 lacks:**
  1. 580-faithful ACR/WPR/SEC2 execution with acceptance checks;
  2. REA-derived VRAM region and heap layout for GP106;
  3. the efifb/simpledrm aperture handoff;
  4. PM-transition invalidation;
  5. `tests/gp106-runtime/*` fixtures (18 runtime + 5 flush tests, per `456:reports/gp106-core-validation.md`).

  Items 3 and 4 are directly portable [inferred].
- **Branch outside the brief:** the local branch `gp106/dev` (worktree `scratchpad/wt/dev`, HEAD `87a18a2b`) holds a rebased copy of the #545 Pascal commits (e.g. `948e7246` = `400ea577`). I did not analyze it.

---

## 6. Tests and oracles that cover GP106

All of these are offline. **None runs GP106 silicon or the #545 GP106 runtime end to end.**

- `545:src/nvidia/src/gpu/gp10x_gr_buffers.rs:106-149` [offline]
  - firmware path per chip (`nvidia/gp106/gr/fecs_inst.bin`);
  - GP106 → GP104 GR constants;
  - 2-GPC / 10-TPC golden size 0x22ac00 (checks the arithmetic against the P106 number).
- `545:src/nvidia/src/rmapi/gpu_tests.rs:8241-8300` [offline]: 1360_00a1 + 1c03 gets the generic CE engine list, not the 1080 Ti list.
- `545:src/nvidia/src/rmapi/providers/class_db.rs:240` [offline]: GP106 3D and compute class mapping.
- `545:src/nvidia/src/gpu/gddr5x_timings.rs:691-778` [offline]: GP106 rejected for GDDR5X tuning.
- `545:src/nvidia/src/rmapi/channel_tests.rs` (Pascal channel/preemption, generic) [offline].
- **`tools/gp106/check.sh all`**: areas `memory legacy layout regions heap-inputs acr wpr sec2 hs-wpr upload launch run unmap control inputs tlb pf-cpu pte-policy bar2` (`545:tools/gp106/check.sh:6`).
  - Each area runs a `tools/gp106/*.py` Unicorn replay of 580.178.04 instructions, then `--include-ignored` Rust comparisons in `mmu::gp106*`, `gpu::gp106_*` and `mmu::bar2_setup` [emulation].
  - It runs in `tools/validate_all.sh:59` as `optional_step gp106_oracles` and **SKIPs (exit 2)** without Unicorn, pyelftools and the 580 object (`check.sh:9-24`).
  - `tests/gp106/test_check_all.py` checks only that SKIP behaviour.
  - **These oracles cover the #183 REA modules, which the #545 kernel never calls.**
- `545:src/nvidia/src/mmu/bar2_setup_tests.rs:722-1094`: GP106 BAR2 plan and replay of the original traces [emulation + offline].
- `545:src/nvidia/src/mmu/gp106_tests.rs:469-494`: "Synthetic GP106 original-instruction case, not physical GPU evidence" for a 6 GiB layout [emulation].
- `tools/check_gpu_acr_wpr_region_binary.py --chip-hal 0x20` (`check.sh` layout area) [emulation].
- `456:tests/gp106-runtime/{fixture,execution,flush,pramin}.rs`, `456:tools/gp106/test_runtime.sh`: modeled-register ACR transaction [offline]. Not in #545.
- `tools/vm/*` QEMU EDU tests: generic PCI and DMA adapters only, no GP106 model [offline].

---

## 7. Recorded GP106 evidence

- **[contributor hardware, historical, P106-100 (GP106 mining SKU, 10de:1c07)]**
  - Commit `38e29d9f` (#358), replayed as `0f175d8c` in #545: *"P106-100 gets through secure boot and FECS but its golden context does not go idle."*
  - Same commit: *"Acknowledge a FECS host interrupt raised during boot; until it is cleared, GR_STATUS stays busy (seen on a P106-100, not on GP104)."*
  - Code comment `545:gp107_firmware.rs:1067`: *"A P106-100 (GP106) FECS raises its host interrupt during boot (ucode code 0x18 in mailbox 6)"*.
  - Measured golden size: *"10-TPC GP106 0x22ac00"* (#358 `gp107_gr.rs`).
- **[contributor hardware, GP104 retail, GTX 1070 10de:1b81]** `38e29d9f`: *"CUDA device discovery, allocation, copies and kernels work at boot clocks."* This is the closest chip that worked; it uses the same netlist files as GP106 (§2).
- **[contributor hardware, GP104 mining, P104-100 10de:1b87]** `545:docs/pascal-validation-2026-12-03/README.md:64-103` and `p104-pre-go-idle.md`:
  - GR goes busy after the first bundle record (0x1000 = 2) and never reaches GO_IDLE. GR_ACTIVITY is 0x00200001 / 0x00204001 and FIFO_ENGINE_STATUS 0x90071007; cuInit returns 100.
  - It persists after the privileged PTEs, BAR flush, deferred PFIFO and full-group submission diagnostics.
  - [inferred] This is very likely the same failure as the P106-100. Both mining SKUs fail where the retail GTX 1070 and 1080 Ti pass. The cause is undiagnosed.
- **[contributor hardware, GP102 GTX 1080 Ti 10de:1b06]** `61fa80e0`, `b2e9681d`, `2049a768`, `400ea577`, `fcfd7944`: cuInit through llama.cpp pass. The VBIOS left VPR locked, so the scrubber was needed. Context leaks needed the preempt fix, and CILP wedged FECS. All of these fixes are generic and reach GP106.
- **[emulation]** `545:reports/gp106-core-validation.md:43-52`: "18/18 groups, 87 Rust tests", "1,296 placement cases and 113 BAR2 cases… 1,122,188 accesses". Evidence boundary (`:76-81`): *"GP106 first-open, firmware execution on the device, and workload parity against the stock driver require a separate physical-device baseline and replay."*
- **[static]** `545:docs/PARITY_AND_UNLOCKS.md:17`: Pascal is "HAL + Unicorn-verified offline *(untested on physical silicon)*". `README.md:108-109` gives "18/18 GP106 offline core checks".
- **None:** no GTX 1060 (1c02, 1c03, 1c06) run, no stock-580 GP106 transcript or baseline, and no GP106 entry in `HANDOFF.md` (its Pascal lines are generic wave summaries, e.g. `HANDOFF.md:12,21,69-71`).
