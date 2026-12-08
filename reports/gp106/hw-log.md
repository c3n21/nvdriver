# GP106 hardware run log (ciel, GTX 1060 0000:01:00.0)

Each entry is written before the run and completed after it.

**2026-12-06 takeover hold (no hardware run):** The user prohibited GPU resets and rebinds. The VFIO baseline below records a slot reset at guest start/stop, so the lab regression is on hold. No GPU or driver health probe was run at takeover.

## 2026-12-04T21:29:34+01:00 — stock 580.178.04 baseline in VFIO guest
- Purpose: VBIOS dump, stock nvidia-smi/clock/PCIe facts, verified CUDA baseline (tools/gp106/vfio-lab, arm=stock).
- Host before: taint=10240, GPU+audio on vfio-pci, no NVIDIA D-state tasks, no QEMU running.
- Risk: VFIO bus reset of the slot at VM start/stop; host never loads nvidia. Outer timeout 600 s.
- Results: /home/zhifan/nvdriver-ref/lab-results/20261204-212934-stock580178
- **Outcome [HW-own, stock]:** clean. VM exit 0; host taint unchanged (10240); GPU+audio back on vfio-pci; VFIO reset done at start and stop (~1-2 s each); no AER messages.
- VBIOS 86.06.0E.00.6D (128 KiB ROM BAR image, sha256 04a71d62…909a). Default/min/max power limit 180/80/200 W. Slowdown 99 C, shutdown 102 C. Idle P5 at 139/810 MHz, 11.8 W, 43 C.
- Link: LnkCap 8 GT/s x16; idle LnkSta 2.5 GT/s (downgraded); nvidia-smi reports Gen3 x16 current.
- gp106_baseline (CUDA 12.9 runtime, driver 13000, 20 reps, all results verified): max core 1809.5 MHz, mem 4004 MHz, 192-bit, 10 SMs,
  h2d_pinned 6.098 GB/s, d2h_pinned 8.031 GB/s, d2d_memcpy 151.2 GB/s, kernel_copy 152.7 GB/s, fp32_fma 4803.7 GFLOPS, result ok.
- Caveat: inside a q35 VFIO guest; the same harness will be used for nvdriver, so comparisons are like for like.

## 2026-12-04T22:09:17+01:00 — first nvdriver run (gp106/dev + M1-T1) in VFIO guest
- Purpose: does GP106 init reach golden-context completion and run verified CUDA? Compare with the stock baseline above.
- Module: kernel-open/nvidia_rs.ko sha256 b1a222897065ff0e…, insmod pci_target=<guest bdf> runtime_engines=1 driver_version=580.178.04.
- Gate: 36/36 (32 in the user's run; initramfs/guest/guest_iommu after the build_initramfs cp -f fix; live by the user, passed).
- Host before: taint=14336 (O from the live step's insmod/rmmod), GPU+audio on vfio-pci, no NVIDIA D-state tasks, no QEMU.
- Risk: guest-only driver; the guest panics on oops (panic_on_oops=1, panic=10). Outer timeout 900 s.
- Results: /home/zhifan/nvdriver-ref/lab-results/20261204-220917-rust-m1t1

## 2026-12-04T22:12:34+01:00 — A/B control: gp106/dev at 4e9b89ec WITHOUT M1-T1
- Purpose: does the retail GTX 1060 reach golden context on plain #545 (+#541)? Separates the fix's effect from board differences.
- Module sha256 b287193fc5f3039e…; same VM harness, now with guest oops=panic. Host before: taint=14336, GPU on vfio-pci, no QEMU.
- Results: /home/zhifan/nvdriver-ref/lab-results/20261204-221234-rust-base545
- **Outcome [HW-own]:** identical to the M1-T1 run: insmod ok, golden note 4c4700bd present, CUDA baseline verified (fp32 1510.3 GFLOPS, kernel_copy 16.48 GB/s, result ok), rmmod "in use". Host clean (taint 14336 unchanged, GPU back on vfio-pci).
- **Conclusion:** the golden-context stall seen on P106-100 / Quadro P2200 does not reproduce on this retail GTX 1060 (no FECS boot interrupt: note 4c470224 absent in both runs). M1-T1 stays as a 580-parity change; it is not what made this card work.

### Result of the first nvdriver run (M1-T1 build, recorded 2026-12-04 22:09)
- **Outcome [HW-own]:** VM exit 0; host taint unchanged; GPU+audio back on vfio-pci.
- insmod 0; golden-context completion note 4c4700bd 0x600; FECS boot interrupt did not fire (no 4c470224).
- CUDA baseline verified (all checks ok): fp32 1510.6 GFLOPS (31 % of stock), kernel_copy 16.48 GB/s (11 %), d2d 16.53 GB/s (11 %), h2d 3.10 (51 %), d2h 3.16 GB/s (39 %).
- Identity/NVML placeholders: name "NVIDIA Pascal GP10x", bus_width 4096, L2 6 MiB, clock 1582 / mem 1251 MHz reported, total mem 5.906 GB (stock 6.360 GB).
- rmmod: "Module nvidia_rs is in use" after CUDA (upstream #491/#513).
- Lab defect found: guest `panic_on_oops=1` is not a 7.3 boot parameter; replaced by `oops=panic` for later runs.

## 2026-12-04T22:17:34+01:00 — ioctl transcript capture, stock then nvdriver (M2)
- Purpose: record nvidia-smi -L, nvidia-smi and cuda_basic.py through tools/ioctl_capture's LD_PRELOAD shim in both arms, then diff with replay_diff.py.
- nvdriver module: gp106/dev at 6f2636d9 (kernel-open/nvidia_rs.ko). Runs via tools/gp106/vfio-lab/run.sh (host checks before and after).
- **Outcome [HW-own]:** both runs clean (host taint 14336 unchanged, GPU back on vfio-pci, host_after=ok).
  Stock: smi_L 40, smi 99, cuda_basic 608 ioctls. nvdriver: 40 / 137 / 625. Golden transcript and diffs in
  `m2-transcript/` (`replay_diff.py` step diff; `tools/ioctl_capture/payload_diff.py` reply-content diff:
  32 of 88 common controls return different content).

## 2026-12-05T01:43:45+01:00 — nvdriver after the M2 identity/GR merge (a938fc19)
- Purpose: confirm init and verified CUDA still hold with the 580 SM-id programming order, re-capture
  transcripts to check the fixed controls (name, FB info, SM order, GR caps, CE caps), record lspci after load (M3).
- Risk: changes GR bring-up register programming (SM ids); guest-only, oops=panic. Via run.sh.
- Found: first-open attach overwrote the runtime topology (no PPC masks) -> SM order fell back; fixed in 4e57a872, re-run below.
- **Outcome [HW-own], runs 20261205-014359 (merge) and 20261205-014949 (with 4e57a872):** both clean (taint unchanged,
  host_after=ok), CUDA baseline verified (fp32 1509 GFLOPS, kernel_copy 16.5 GB/s, result ok; unchanged).
  - Now equal to stock: name "NVIDIA GeForce GTX 1060 6GB", FB_GET_INFO_V2 bus width 192 / RAM type / FBP count+mask /
    L2 1.5 MiB / LTC / LTS counts (from the card's own registers), GR_GET_CAPS_V2, CE_GET_ALL_CAPS, and (after 4e57a872)
    GR_GET_GLOBAL_SM_ORDER — confirms the inferred PPC masks {0x9,0x12,0x4} and the 580 SM-id programming order.
  - Content diffs 32 -> 26 of 88 common controls (`m2-transcript/payload-after-m2.txt`). Still open: heap size
    (0x5ec740 vs 0x580000 KiB), short name ("GP106-A"), GET_ENGINES_V2, 0x2080012f/014b statuses, perf/clock tables
    (0x2080a612/a618/a61f), 0x20803002, 0x2080852e, 0x20809064.
  - PCIe [M3]: LnkSta after the CUDA run is 2.5 GT/s (downgraded) x16 — nvdriver leaves the link at Gen1.

## 2026-12-05T08:02:33+01:00 — engine list + PCIe link training (gp106/dev 50b4bd73)
- Run A (defaults): regression check of the merged M2b/M3 build; engine list vs stock.
- Run B (LAB_MODPARAMS="pascal_link_train=3"): first use of the 580 XP speed-change sequence on this card.
  Expect notes 0x584c0003 = 0x03000000 and 0x584c0004 speed 3, LnkSta 8 GT/s, H2D/D2H near stock 6.1/8.0 GB/s.
  Risk: failed retrain drops the link inside the guest (VM restart); up to 4 s busy-wait per poll phase.
- **Outcome [HW-own]:** both runs clean (taint 14336 unchanged, host_after=ok, no AER), CUDA verified in both.
  - Run A (20261205-080247): GET_ENGINES_V2 now equals stock; content diffs 26 -> 25 of 88.
  - Run B (20261205-080359): pascal_link_train=3 refused before touching the link — note 584c0000=1 (GPU-object
    inputs unavailable: the GV100 device-software object is not constructed on the Pascal runtime path).
    LnkSta stayed 2.5 GT/s; H2D/D2H 3.11/3.13 GB/s. Follow-up: derive the Pascal inputs (GPU+0x4de4/5, default
    timeout, access validation) by REA instead of borrowing the GV100 object.
- Rerun with derived Pascal inputs (8f0aa8e8), pascal_link_train=3:
- **Outcome [HW-own] (20261205-081756):** clean (taint unchanged, host_after=ok, no AER). Notes: 584c0005=1 (Pascal-derived
  inputs), 584c0001=0x11010040 (before: speed 1), 584c0002=3 (Gen2+Gen3 allowed), 584c0003=0x03000000 (OK),
  584c0004=0x11030040 (after: speed 3), ~0.4 ms. LnkSta after CUDA: 8 GT/s x16.
  H2D/D2H pinned 9.81/9.00 GB/s (stock 6.10/8.03; nvdriver at Gen1 3.11/3.13). CUDA verified.
  Caveat: the link now stays at Gen3 when idle; stock drops to Gen1 via Perf P-state gen switching (needs M4-M6).
  [hyp] stock's lower H2D reflects its gen ramp during the timed copy; not measured.

## 2026-12-05T08:59:15+01:00 — first signed-PMU boot on GP106 (gp106_pmu=1, 02c281b4)
- Packs: gp106-pmu.fw e08acb26…, gp106-acr.fw 23baa97d… (from the 580 package), via firmware_class.path=/labfw.
- Expect notes 4c4701d1=1, 4c4700d1 PMU INIT, 4c470185=0 / 4c470186=0, 4c470189/018a=0; golden + CUDA as before; clocks unchanged.
- Risk: HS ACR may reject the WPR (DPU display-IP index assumed 7) -> fallback note 4c4701d0 or a fatal SEC2 error; PMU INIT
  timeout. Guest-only; no clock/voltage path exists in this mode.
- Runs 20261205-085923 and -090102: packs not found (note 4c4701d0=-2) -> clean fallback to the linux-firmware SEC2 path,
  CUDA verified. Cause: NixOS sets firmware_class.path itself, overriding the kernel parameter. Fixed in the lab script
  (guest builds /run/labfw with nvidia/ + nvidia-rs/ and points firmware_class.path at it).
- **Outcome [HW-own] run 20261205-090228 (gp106_pmu=1):** clean (taint unchanged, host_after=ok). 580's signed PMU booted on
  GP106: 4c4701d1=1 (session), 4c4700d1=0x1c24 (PMU INIT), 4c470185=0 (WPR region), 4c470186=0 (SEC2 via PMU),
  4c470187=0x50, 4c470188=0x7021, 4c470189=0 / 4c47018a=0 (FECS/GPCCS via PMU-managed ACR), golden 4c4700bd.
  CUDA verified, clocks unchanged (fp32 1508.8 GFLOPS). rmmod still "in use" (#491).

## 2026-12-05T12:50:05+01:00 — read-only full VBIOS via PROM + 580 temperature source (gp106_vbios_prom=1, 81f79ee0)
- Adds only BAR0 reads of 0x300000+. Expect notes 4c4701e0=0, e1 in 0x20000..0x40000, e4=1, e7 provider, TSENSE ready;
  nvidia-smi temperature within +-1 C of stock. Image kept in lab-results only (vendor binary, not committed).
- Run 20261205-125018: clean, CUDA ok, temperature 43 C (fallback 0x20400); PROM copy failed with note 4c4701e0=-5 (rom_prom::Error, detail hidden). Added note 4c4701ec with the variant; re-run:
- Note 4c4701ec = 0x05000000 (Capacity: more than 4 images). Fixed in 748df4ca (streamed walk, no limit as in 580); re-run:
- **Outcome [HW-own] run 20261205-130530 (gp106_vbios_prom=1):** clean (taint unchanged, host_after=ok), CUDA verified.
  Full VBIOS read through the PROM window with reads only: 0x3c800 bytes (247808), 6 images (types 0/3/e0/e0/...),
  PCI id match, 580 validator status 0, 124c=0x11000, 1250=0xf000. First 128 KiB identical to the option-ROM BAR dump.
  Image sha256 24b22f08…8438, kept in lab-results only (vendor binary).
  Tables found (offline parse): P-state 0x2a955, thermal device 0x2dab5, VFE/CVB 0x2c145, base clock 0x2aa43,
  thermal channel 0x2dac5, voltage rail/device/policy 0x4e25/0x4d61/0x4e35, clock C-token tables.
  Temperature: thermal channel -> provider 0 -> 0x20460, TSENSE ready (bits 30:29=1); nvidia-smi 43 C = stock 43 C.

## 2026-12-05T14:28:33+01:00 — RM controls after T-M2C (9d1bc019)
- Purpose: check class list 0x00800292, ECC status 0x2080012f, 0x2080014b against stock; regression check (CUDA).
- **Outcome [HW-own] (20261205-142841-rust-m2c):** clean (taint unchanged, host_after=ok), CUDA verified. 0x00800292 class list and
  0x2080012f ECC status now equal stock. 0x2080014b still differs: stock 0x57 (object not found) for "EEN" and "PBL", nvdriver
  OK. CUDA allocation order now matches stock except one extra 0x503c alloc, which shifts later handles (so the
  0x906f0101 rows in payload-after-m2c.txt are handle-pairing artefacts). cuda_basic step divergences 21 -> 14: extra 0x503c
  (+0x503c0102/0104/0105), 8x extra 0x20801702, 0x2080200a stock 0 vs ours 0x56.

## 2026-12-05T14:55:34+01:00 — FIRST core-clock boost on GP106 (gp106_boost=1, 1bfce793)
- Params: gp106_pmu=1 gp106_vbios_prom=1 gp106_boost=1 pascal_link_train=3. Changes logic-rail voltage (PMU VOLT validate+set,
  PWM_VID readback) and GPC/XBAR/SYS NAFLL clocks to the VBIOS VPState boost point (P0, GPC2CLK 3012 MHz = 1506 MHz core).
  MCLK untouched (P8). Thermal guard 92 C (board-identity gated). Short workload (~20 reps per test).
- Expected: notes 01f0=1, 01f1~1506000 kHz-class target, 01f2 mV within 300..1300, 01f3=1; fp32 well above 1510 GFLOPS
  (core 1506 vs stock peak 1809.5 MHz); DRAM bandwidth unchanged (~16.5 GB/s, MCLK still P8).
- Risk: wrong voltage/clock -> guest hang or GPU fault; recovery = VM restart (host GPU stays on vfio-pci, VFIO bus reset).
- **Outcome [HW-own] (20261205-145542):** host clean (taint unchanged, host_after=ok, VM exit 0). Boost FAILED CLOSED in the guest:
  PMU session up; operating point computed (01f1 = 3,012,000 kHz GPC2CLK = 1506 MHz core, 01f2 = 762 mV); a later step of
  configure_runtime_clock failed (exact step unknown); cleanup disabled VFE (019c=0) but verify_clock_state vs the baseline
  failed (01b6=0x40) -> StartError::Stop -> no FECS/golden, no device (nvidia-smi "No devices were found", CUDA 100).
  Safety finding: something (voltage pre-raise and/or a partial clock change) was applied and not restored before Stop; inside
  the lab the VFIO bus reset clears it. Sent back: per-step notes + full baseline restore in reverse order on failure.

## 2026-12-05T15:02:36+01:00 — core-clock boost, attempt 2 (c60e0c60: minimum_uv fix, per-step notes 01f6..01fe, baseline restore 01ff)
- Same params as attempt 1. Expect 01f3=1 (guard armed), clocks at the 1506 MHz core target, CUDA verified, higher fp32.
- **Outcome [HW-own] (20261205-150245):** host clean. Boost failed closed again, now localized: 01f8=0x40 (read_fll_requests),
  01b5=-5 (original error now logged first), 01ff=0 (baseline restore SUCCEEDED, so the safety gap is closed), 01b6=0x40
  (verify_clock_state fails even after a successful restore, so its GP107 register expectations are likely wrong for GP106).
  Sent back: REA of 580's GP106 NAFLL read path (FLL ids 0/2/3/4).
- Attempt 3 (2d486670): 01f8 sub-codes + verify_clock_state_gp106:
- **Outcome [HW-own] (20261205-150835):** host clean. verify_clock_state_gp106 now passes (no 01b6). Failing check: 01f8=0x02300001,
  the GP107 "FLL lock enabled" precondition on FLL id 3 (GPC0), whose control reads 0x1. After the clean failure the GPU still
  did not register (no fallback to the non-boost runtime). Sent back: REA of 580's GP106 NAFLL state precondition + clean fallback.
- Attempt 4 (e9d79f1c): GP106 NAFLL bit-0 check, clean fallback:
- **Outcome [HW-own] (20261205-151547):** host clean. The boost runtime ARMED on GP106 (01f3=1, guard armed), golden OK, CUDA
  verified, nvidia-smi OK, 43 C. Clocks did not rise (fp32 1510): CUDA's PERF_BOOST 0x2080200a was refused by
  gp107_cuda_boost (GP107-only gate), so no demand reached the runtime. Fixed by routing GP106 too (orchestrator).
- Attempt 5 (1d9d1df1): PERF_BOOST routed to the GP106 runtime:
- **Outcome [HW-own] (20261205-151837): CORE-CLOCK BOOST WORKS.** Host clean (taint unchanged, host_after=ok). PMU uploads +
  VFE (0197..019e), operating point 01f1=3,012,000 kHz GPC2CLK (1506 MHz core) / 01f2=762 mV, guard armed (01f3=1), golden OK.
  CUDA verified: fp32 3723.3 GFLOPS (2.47x boot clocks; 77.5 % of stock 4803.7), h2d/d2h 11.16/8.91 GB/s (Gen3),
  kernel_copy 16.42 GB/s (MCLK at P8 by design), 43 C. CUDA-reported clock_khz 1582000 is still a placeholder (NVML clocks).
  Remaining gap to stock fp32: target is the VBIOS VPState base boost point 1506 MHz vs stock Boost 3.0 peak 1809.5 MHz.

## 2026-12-05T17:38:39+01:00 — T-M2D on hardware (48d26906), boost on
- Check clock reporting (CUDA clock_khz / mem_clock_khz vs stock 1809500 / 4004000), 0x2080200a, 0x503c, 0x20801702, 0x2080014b.
- **Outcome [HW-own] (20261205-173847-rust-m2d):** clean (taint unchanged, host_after=ok), CUDA verified, fp32 3715 GFLOPS (boost on).
  CUDA now reports clock_khz 1708500 (VBIOS VP[2] boost; stock 1809500 = VFE-evaluated Boost 3.0 peak, still open) and
  mem_clock_khz 4004000 (= stock). cuda_basic divergences 14 -> 8: the extra 0x503c alloc and 0x2080200a are fixed; only
  8x extra 0x20801702 remain.

## 2026-12-05 — WPR teardown at unload (T-M2F, gp106-m2e 5fb4dfe5, tested before merge)
- Check WPR notes 0036..0039 (bounds before/after), absence of 4c47003f, and rmmod rc after CUDA, on the plain and the boosted path.
- **Outcome [HW-own] (20261205-224626 plain, 20261205-224743 boost):** both clean (taint unchanged, host_after=ok), CUDA
  verified, **rmmod rc=0 on both paths** (before: "in use" in every run). Unload mailbox 4c470033=0x1d; WPR before
  (0036/0037) = 0x1ffffe/0, after (0038/0039) = 0xfffe/0 (inactive); no 4c47003f. Merged.

## 2026-12-05 — decision: in-guest mmiotrace of stock 580 approved by the user
- Scope: the disposable VFIO guest only (the host never loads the stock driver). Captures module load + PMU boot, nvidia-smi
  (PMGR power-monitor start, 0x2080a613) and a short CUDA load (memory P8 -> P0, SEQ scripts), with trace markers between
  phases. Lab-only guest kernel with CONFIG_MMIOTRACE (nixpkgs `linux` + MMIOTRACE=y).
- 2026-12-05: the user attached a DisplayPort monitor to the GTX 1060. The `trace` arm adds a modeset phase
  (nvidia-modeset, nvidia-drm modeset=1 fbdev=1, connectors/EDID saved) between the MARKs `modeset` and `modeset_settled`.

## 2026-12-06 — stock 580.178.04 under in-guest mmiotrace (trace arm), label stock-trace-1
- Approval: user, 2026-12-05 ("Yes"), in-guest only. The host never loads the stock driver.
- Pre-checks: taint 14336 (same as all 22 earlier lab runs), no D-state NVIDIA/QEMU/VFIO tasks, 01:00.0 and 01:00.1 on
  vfio-pci, no QEMU running, no nvidia module on the host. Guest kernel: nixpkgs linux 6.18.64 + CONFIG_MMIOTRACE
  (built on kenjy), VM /nix/store/h9irr68qrnv18vymhmhkdwb4flz5h0hw-nixos-vm.
- Phases (trace MARKs): modprobe, smi_q, smi_power, cuda (gp106_baseline 2), smi_after, modeset (nvidia-drm modeset=1
  fbdev=1, DP monitor attached), modeset_settled, end. LAB_TIMEOUT=3600.
- Result stock-trace-1 (20261206-010146): all steps rc=0, vm_exit=0, 3,919,421 trace lines, no lost events; taint
  14336 before and after, both functions on vfio-pci, host_after=ok. The modeset phase captured nothing (nvidia-drm
  auto-loaded without modeset=1). Analysis: reports/gp106/trace1-stock.md.

## 2026-12-06 — stock-trace-2-modeset (trace arm, LAB_MODPARAMS="phases=modeset")
- Trace arm fixed: nvidia_drm/nvidia_modeset blacklisted for auto-load, `-vga none`. Same pre-checks as above.
- Result (20261206-010556): all steps rc=0, 2,561,361 lines, no overrun or dropped events. Stock drives the DP
  monitor on card0-DP-2 at 3440x1440; fbcon on nvidia-drmdrmfb. Host after: see host.txt in the results directory.

## 2026-12-06 — regression run of gp106/dev a2b7430d (rust arm), label regress-0806
- Contents since the last hardware run: T-M2I/M2J live controls, T-M2L2 short-name lookup (gp106_pmu keys), T-M9B/M9C/M9D
  display topology + NV0073 routing (gp106_vbios_prom=1), T-M9E Pascal dp_aux layout, rom_dcb fixed-size reads.
- Modparams: gp106_pmu=1 gp106_vbios_prom=1 gp106_boost=1. Pre-checks: taint 14336 (unchanged), no
  D-state tasks, both functions on vfio-pci. Kernel gate passed on this tree (largest stack 1016).
- Result (20261206-082847-rust-regress-0806): all steps rc=0, vm_exit=0, taint 14336 before/after, host_after=ok. CUDA
  verified, fp32 3735.8 GFLOPS, clock 1708.5 / mem 4004 MHz reported, rmmod rc 0, PROM read 247808 bytes. PCIe copies
  3.1 GB/s (pascal_link_train not set this run). Control replies vs stock: 23 -> 17 differing pairs. Now equal to
  stock [HW-own]: 0x20800111 short name (T-M2L2 lookup with the PMU build keys), 0x00800289 passthru, 0x1f0, 0x202,
  0x205, 0x208f1105. Remaining: 0x20800406 (live timestamps, expected), 0x20801823 +0x28 0x453d03 vs stock 0x454d03
  (one bit, live LNKCAP; to explain), 0x20801218 (T-M2K), 0x20801303 heap (T-M2G2), 0x2080852e/a097/a612/a618/a61f
  (power/perf/fan, M5/M7).

## 2026-12-06 — #611 TLB invalidate fix on hardware (rust arm), label tlb611
- gp106/dev 6f6c726d: upstream #611 16c5d59b/de4822a7/3ddf1795 cherry-picked (wait for 0x100c80 bit 15
  PRI_FIFO_EMPTY set, as 580's _nv040663rm does: test ah,0x80 / je loop). Same modparams as regress-0806. Pre-checks:
  taint 14336, no D-state tasks; kernel gate passed (1016).
- Result tlb611: all steps rc=0, vm_exit=0, taint 14336 before/after, host_after=ok. CUDA verified, fp32 3724.2 GFLOPS
  (regress-0806: 3735.8, noise), DRAM 16.42 GB/s, rmmod rc 0; cuda_basic transcript unchanged in size (616 lines).
  No regression from #611. Its effect on CUDA start latency is not measurable from this capture (no timestamps).

## 2026-12-06 — T-M10A stress-arm smoke (stress arm), label m10-smoke
- gp106/dev 4c119a30 (stress harness merged 4c119a30). LAB_STRESS="cycles=2 minutes=3 processes=2",
  modparams gp106_pmu=1 gp106_vbios_prom=1 gp106_boost=1. Pre-checks: taint 14336, no D-state tasks. Purpose: validate the
  harness and the refactored rust load/bind functions before a long soak.
- Result m10-smoke: vm_exit=0, taint 14336 before/after, host_after=ok, both functions on vfio-pci. 2/2 load-use-unload
  cycles pass, 12 soak runs + 2 parallel processes pass, final unbind + rmmod rc 0. fp32 median 3731.7 GFLOPS
  (3722.2-3741.9); lower minimums (h2d 1.5, d2d 7.9 GB/s) are the 2-process parallel step sharing the GPU. The
  summarizer flagged lspci/nvidia-smi -q headings as errors: fixed (descriptive dumps are no longer scanned).
  Harness validated; the long soak (LAB_STRESS="cycles=10 minutes=30 processes=2") can follow.

## 2026-12-06 — first long soak (stress arm), label m10-soak-1
- gp106/dev ed6a36ea. LAB_STRESS="cycles=10 minutes=30 processes=2", modparams gp106_pmu=1
  gp106_vbios_prom=1 gp106_boost=1, LAB_TIMEOUT=10800. Pre-checks: taint 14336, no D-state tasks. M10 stability baseline
  before MSI/power telemetry land.
- Result m10-soak-1 (20261206-131621): PASS (tools/gp106/lab_report.py). vm_exit=0, taint 14336 -> 14336, host_after=ok.
  10/10 load-use-unload cycles, 30-minute CUDA soak, 2-process parallel step, 192 steps, 0 flagged diagnostics.
  Single-process minima: fp32 3705.7 GFLOPS, kernel_copy 16.413 GB/s, d2d 16.504, h2d 3.03, d2h 3.05 GB/s (Gen1;
  no link training in this run). First M10 stability baseline for gp106/dev 3e8589a2.

## 2026-12-06 — batch-0806 (tools/gp106/vfio-lab/batch.sh, plan batch-0806.plan), gp106/dev 270a67da
- Runs in order, stop on first failure: stock clock-probe; rust clock-probe; rust msi-off; rust msi-on; rust power-on
  (first hardware run of gp106_msi=1 and gp106_pmu_power=1). All rust runs with pascal_link_train=3 (also tests the
  T-M2N LNKCAP prediction). Pre-checks by run.sh per run; taint 14336, no D-state tasks at start.
- Result batch-0806 (lab-results/batch-20261206-135713-pg38padt): 5/5 runs PASS, host unchanged each run.
  - **Clocks under load [HW]**: stock SM 1993 MHz median (probe; 1987-2000; nvidia-smi 1999), memory 3802 MHz (P2, not
    P0), board power ~78 W, 58 °C. Ours SM 1505.8 MHz (probe), memory 405 MHz. The fp32 gap is the core clock: stock
    boosts to ~2.0 GHz, ours sits at the 1506 MHz VBIOS point. Our nvidia-smi reports 892 MHz under load while the probe
    measures 1506 MHz: NVML clock reporting bug (new). Stock fp32 in this run 3948 GFLOPS (short benchmark includes the
    clock ramp from 139 MHz idle; earlier stock runs 4804).
  - **MSI [HW]**: cuda_basic 0x20801702 polls 8 (gp106_msi=0) -> 0 (gp106_msi=1). T-M2M confirmed.
  - **Gen3 [HW]**: link 8 GT/s x16, h2d ~11.1 GB/s. LNKCAP index 3 still 0x453d03 at Gen3: our value is read once at
    probe (Gen1) and never refreshed; stock reads it live. Fix: read at control time (T-M2N follow-up).
  - **Power telemetry**: not exercised. With gp106_boost=1 the boost branch returns before gp106_power_admitted, and the
    boost runtime passes no power context, so power.draw is N/A (limits shown are the GV100 template 300/150 W).
- Follow-up run power-only (gp106_pmu=1 gp106_vbios_prom=1 pascal_link_train=3 gp106_pmu_power=1, no boost): host clean
  (taint 14336 -> 14336, host_after=ok), but the guest FAILED: notes 4c470268=1 (admitted), 4c470270=0 (first upload
  ok), 4c47027f=0xfffffffb (-5), 4c4700d3=0x40; the runtime never came up: nvidia-smi rc=6, cuda_basic rc=1, baseline
  rc=2, rmmod rc=1. Two defects: the power path fails (cause open), and its failure is not fail-safe (no fallback to
  the plain PMU session). Do not use gp106_pmu_power=1 until fixed (T-M5D).

## 2026-12-06 — batch-m5d (T-M5D power fallback), gp106/dev 72bf8123
- Runs: m5d-power-only (gp106_pmu_power=1 without boost), then m5d-power-boost (+gp106_boost=1). Pass criteria: CUDA and
  rmmod work in both (a power failure must fall back to the plain PMU session); capture notes 0x4c470268..027f, 0269,
  01d1, 0035, 00d3..00d5. Pre-checks: taint 14336, no D-state tasks.
- Result m5d-power-only: host clean (taint 14336 -> 14336, host_after=ok); guest FAIL as before: smi_q rc=6, baseline rc=2,
  rmmod rc=1. Notes: 0268=1, 0270=0, 0278=0, 0279=0x610 (0x26 size correct), 027a=4fdf6fb3, 027b=0x40, 027d=0, 027e=1,
  027f=-5; 00d3=0x40 (cleanup INVALID_STATE), 00d4=0x3871, 00d5=0, 0035=0. The 0x26 upload fails in transport, and the
  cleanup that would allow the plain-PMU retry also fails, so by design (cleanup failure = fatal) no fallback happens and
  the runtime stays down. gp106_pmu_power=1 remains unusable; power+boost run not attempted (batch stopped).

## 2026-12-06 — regress-m5d (rust, boost + MSI + Gen3, no power telemetry): PASS
- Lab report PASS: host clean, CUDA verified, fp32 3725 GFLOPS (SM probe 1506.0 MHz), Gen3 h2d 11.16 / d2h 8.84 GB/s,
  kernel_copy 16.418 GB/s, control replies 17/162 (all known, 0 new). **cuda_basic ioctl sequence: 0 step differences
  from stock** (MSI removed the 8 polls, the last CUDA-path divergence). T-M5D's reworked boost path does not regress the
  standard configuration; only gp106_pmu_power=1 is broken (T-M5E).

## 2026-12-06 — m5g-power-only (instrumented power-only run), gp106/dev 129339cb
- Purpose: capture the T-M5G notes (4c470287..028e, 4c4702a6/a7) at the PMGR 0x26 failure and in rollback. Expected guest
  failure (power path); host safety via run.sh. Pre-checks: taint 14336, no D-state tasks.
- Result m5g-power-only (20261206-150828-rust-m5g-power-only): host clean (taint 14336 -> 14336, host_after=ok); guest power failure as before
  (smi_q/baseline/rmmod fail). New notes saved as m5g-notes.txt in the results dir. Class 0x2a: post 0x203, normal
  reply (falcon CPUCTL 0x10a100 = 0x40). Class 0x26: post 0x304, step status 0x40 after 0xa6 wait iterations, then CPUCTL
  reads **0x11 and 0x50** [I: bit 4 HALTED] -> the PMU firmware most likely halts on the 0x26 SET rather than refusing or not
  replying. Supports the missing-prerequisite hypothesis (stock posts unit 0x13 x4 and others before PMGR; our power-only
  path uploads PMGR without the VOLT/CLK/VFE tables): handed to T-M5F (antigravity) as hardware evidence.

**2026-12-08: hardware hold lifted (user decision).** VFIO lab runs are allowed again, including vfio-pci's own slot reset at
guest start/stop (as in every lab run since 2026-12-05). The prohibition stands for resets we would trigger ourselves (sysfs
reset/remove, setpci bridge resets), per AGENTS.md §2.

## 2026-12-08 — regress-1208 (rust, standard config), gp106/dev cb234356
- First run after the hardware hold. Host now on 7.3.6-zen1 (rebooted since 12-06): baseline taint **10240** (bits 11 and 13;
  bit 12 "out-of-tree module" no longer set; no oops/warn bits), was 14336. No D-state tasks, both functions on vfio-pci,
  kernel gate passed (1016). Modparams gp106_pmu=1 gp106_vbios_prom=1 gp106_boost=1 pascal_link_train=3 gp106_msi=1.
- Result regress-1208: **PASS** (lab_report). taint 10240 -> 10240, host_after=ok. CUDA verified, fp32 3726.7 GFLOPS, SM probe
  1506.0 MHz, Gen3 h2d 11.08 / d2h 8.99 GB/s, kernel_copy 16.42 GB/s, 17/162 known control diffs (0 new), cuda_basic
  ioctl sequence equal to stock. Hardware validation resumed.

## 2026-12-08 — m2o-check (rust, standard config), gp106/dev 3cda21eb (T-M2O merged)
- Lab report PASS; taint 10240 -> 10240, host_after=ok. **0x20801823 index 3 now equals stock at Gen3** (control diffs
  17 -> 16, the LNKCAP pair reported FIXED). **clocks.sm still wrong:** nvidia-smi now reports a constant 139 MHz (stock's
  idle value) for all 202 samples under load, while the SM probe measures 1506 MHz (before T-M2O: 892 MHz). The GP106 board
  clock conversion reads a source that does not follow the running GPC clock. Needs REA of 580's current-clock path
  (queued for antigravity / orchestrator). fp32 3724.8 GFLOPS, Gen3 h2d 9.98 / d2h 8.42 GB/s (within run-to-run spread).

## 2026-12-08 T-M10F teardown candidate (gp106-upstream-sync 1a164125, module fb861517, vermagic 7.3.5-zen1)
- Before: taint 10240, no D-state nvidia/qemu/vfio tasks, 01:00.0/.1 on vfio-pci. Gate: handoff section 4 passed on this commit (pi). Plan: rust arm with the standard regression modparams, then stress cycles=3 minutes=5 processes=2 with LAB_RMMOD_BUSY=1.
- Run 1 `20261208-141539-rust-m10f-regress` (1a164125, module fb861517): PASS on host health and CUDA, but 1 NEW control diff vs the tlb611 baseline: GPU_GET_INFO_V2 index 0x3d (DMABUF_CAPABILITY) 0 -> 1. Cause: the upstream merge hard-codes 1. 580 `_nv029324rm` 0x5c8210 returns `os_dma_buf_enabled && !_nv030868rm(gpu)`; the proprietary module (the only one that runs Pascal) sets `os_dma_buf_enabled = NV_FALSE` [D], and the stock capture shows 0 [O]. Fixed in aedfe138 (0 on Pascal non-GP100; other GPUs unchanged) with a regression test.
- Run 2 `20261208-142235-rust-m10f-regress2` (aedfe138, module ead2e43e): PASS, 16/162 known diffs, 0 new, 0x20801823 fixed; perf d2d 16.50 GB/s, kernel_copy 16.42 GB/s, fp32 3737 GFLOPS, h2d 10.96, d2h 9.41 GB/s.
- Run 3 `20261208-142339-stress-m10f-stress` (aedfe138, LAB_STRESS cycles=3 minutes=5 processes=2, LAB_RMMOD_BUSY=1): PASS. 3/3 unbind+rmmod cycles; busy check: CUDA before and after passed, `rmmod` refused ("in use"), raw delete_module errno=11 (EWOULDBLOCK), binding and module unchanged; hint "GP10x runtime prevents module unload; unbind or use prepare_remove first" logged once per bind; clean final unbind+rmmod.
- After: taint 10240, no D-state tasks.

## 2026-12-08 T-M10G A+B (gp106-upstream-sync 43955d61, vermagic 7.3.5-zen1)
- Before: taint 10240, no D-state tasks. Gate: section 4 (pi) + module check passed (stack 1016). Plan: rust regression, then stress 3x5 with LAB_RMMOD_BUSY=1.
- Run `20261208-150031-rust-m10g-regress` (43955d61): PASS, 16/162 known diffs, 0 new; perf d2d 16.51, kernel_copy 16.42 GB/s, fp32 3736 GFLOPS, h2d 11.95, d2h 9.64 GB/s.
- Run `20261208-150126-stress-m10g-stress` (LAB_RMMOD_BUSY=1): PASS, 3/3 unbind+rmmod cycles, busy refusal errno=11 with CUDA passing before and after, clean final unload.
- After: taint 10240, no D-state tasks.
