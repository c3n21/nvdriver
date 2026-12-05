# M3: GP106 PCIe link speed (REA of 580.178.04)

Target: GTX 1060 6GB, GP106 (chip HAL index 0x20), PCI 10de:1c03, pre-GSP.
Object: `nv-kernel.o_binary`, SHA-256 5269a23f…6f4b. Offline only; no GPU,
no `/dev/nvidia*`, no module load.

Evidence tags: [HW-own] our lab runs; [D] disassembly read by hand
(objdump listing of the object, the same tool REA's `inspect_with_objdump`
wraps); [E] original instructions executed in Unicorn; [A] static inference
from instructions; [I] interpretation that is not proven.

REA evidence records (`mcp__rea__inspect_with_objdump`, artifact SHA verified,
`artifact_changed: false`):

| function | evidence id | content |
|---|---|---|
| `_nv020861rm` | ev_dff390e8…1d76 (summary of ev_9a20c049…e8a3) | complete listing |
| `_nv017105rm` | ev_0a12f766…d3af | address anchor (prefix only) |
| `_nv017066rm` | ev_da636054…e8e0 | address anchor (prefix only) |
| `_nv057465rm` | ev_5d3dfa65…f33c | address anchor (prefix only) |
| `_nv058437rm` | ev_bef783ca…36e4 | address anchor (prefix only) |

The complete instruction text quoted below comes from the scratchpad listing of
the same object. It was not re-recorded through REA to keep the output size down.

## 0. Problem ([HW-own])

- Stock 580 (`lab-results/20261204-212934-stock580178`): `lspci` before the
  workload shows `LnkSta 2.5GT/s (downgraded), x16`, `LnkCtl2 Target 8GT/s`,
  `LnkSta2 EqualizationComplete+ Phase1+`. `nvidia-smi -q` reports
  `Performance State P5`, `PCIe Generation Current 3`. The pinned H2D/D2H rate is 6.1/8.0 GB/s.
- nvdriver (`20261205-014949-rust-m2-smorder`): 2.5 GT/s x16 before and after
  CUDA. H2D/D2H is 3.1/3.2 GB/s. `LnkCtl2 Target` is already 8GT/s in both runs. So
  the target-speed field is not what is missing. Nobody asks the GPU's XP block
  to change speed.

## 1. Which functions change the speed, and how

### 1.1 HAL binding is the same for GP106 and GV100 ([E])

The OBJBIF binders `_nv005948rm`, `_nv005949rm`, `_nv005950rm` and
`_nv005997rm` were executed in Unicorn for chip 0x20 and 0x23 (method of
`tools/gp106/gr_hal.py`). Of 251 bound slots, 7 differ. The differing slots
are +0x300, +0x358, +0x500, +0x510, +0x6d0, +0x6f8 and +0x718. The
link-speed path is identical for both chips:

| slot | GP106 = GV100 | role |
|---|---|---|
| +0x1d8 | `_nv017632rm` | OBJBIF StateLoad core |
| +0x2b8 | `_nv017282rm` -> `_nv017281rm` | power policy, publishes +0x954/+0x955 |
| +0x468 | `_nv017755rm` | link-speed wrapper |
| +0x470 | `_nv017105rm` | link-speed body |
| +0x528 / +0x530 | `_nv017318rm` / `_nv017323rm` | save/restore cfg 0x150 bits 7/8 |
| +0x4a0 / +0x4a8 | `_nv017290rm` / `_nv017297rm` | ASPM-control policy callbacks |
| +0x458 | `_nv017628rm` | link width change (not used here) |

The slots are also identical for 0x1d–0x22. The access validator hook GPU+0x2c8 is
chosen by `_nv005978rm`. Its group-1 masks 0x60000000 (`_nv031158rm`) and
0x9f8ffe0 (`_nv031160rm`) contain neither bit 0 (0x20) nor bit 3 (0x23). Both
chips therefore take the same branch. GV100's hook there is `_nv031157rm`
(`return 0`) [A].

The REA'd GV100 code in `gv100_link.rs` (reports/gpu-gv100-link.txt) is
therefore also the 580 primitive for GP106.

### 1.2 `_nv017755rm` (+0x468) wrapper ([D], [E])

1. `_nv031156rm(gpu,0,0)` access validator. A nonzero result is returned as is.
2. GPU+0x210 configuration read at offset 0x88 (BAR0 mirror 0x88088), speed =
   bits 19:16. A failure logs, asserts and returns 0xffff.
3. A request outside 1..3 is logged and normalized to 0.
4. If not (`BIF+0x9a8 < cur && BIF+0x9a8 != 0`) and `req == cur`, publish
   `9a8 = req` and return 0. Otherwise call +0x470 and ignore its status.
   Re-read 0x88, publish `9a8 = cur`, and return 0 if `cur == req`, else 0xffff.

### 1.3 `_nv017105rm` (+0x470) body ([D], [E])

- Mode 0 or >3, mode 2 without BIF+0x954, mode 3 without +0x955: return 0 with
  no access.
- +0x528: read cfg 0x150, store bit7 to BIF+0x12c8 and bit8 to BIF+0x12c9,
  then call +0x4a0(1) and +0x4a8(1). These are the ASPM-control masks for the duration
  of the change.
- Save 0x8b8c0 and write `saved|4`. If GPU+0x4de5, write 0x137450 = 3.
- Phase 1: one configured GPU timer (`_nv059509rm(GPU+0x1e08,t,0,0)`) is
  started. Each iteration first checks the timer (line 0x4fc), then reads 0x8c040.
  The loop ends when the low 5 bits clear or the timer expires. Expiry proceeds.
- Target = `(v & 0xfff3ffff) | {mode1:0x80000, mode2:0x40000, mode3:0}`
  (bits 19:18 = max link rate). The width comes from cfg 0x88 bits 25:20, mapped to
  bits 22:20: x1=7, x2=6, x4=5, x8=4, else 0.
- Phase 2, same timer: write target, read back, check the timer (0x549), until
  equal or expired.
- Phase 3: a new timer. Up to 11 attempts write the fixed command
  `(target & ~0xf) | 1` (directive 1 = change speed). Each attempt then polls
  timer 0x55b followed by a 0x8c040 read (via `_nv049698rm`) until the value is not
  0xffffffff and the low 5 bits are 0, or the timer expires (with a log and assert).
  It then reads cfg 0x88 speed and checks timer 0x57f. A speed equal to the mode is
  success. Otherwise expiry or 11 attempts is failure.
- On failure: read 0x8c040, rewrite its rate bits from the observed speed, add 1 to
  BIF+0x9ac and return 0xffff. On both outcomes, restore 0x8b8c0 and call
  +0x530, which calls +0x4a0(saved7) and +0x4a8(saved8).
- +0x4a0 `_nv017290rm`: `0x88150 bit7 = enable || pred424` (skipped if
  GPU+0x5420). +0x4a8 `_nv017297rm`: `sel = enable || pred430 ||
  !platform+0x55`. It writes `0x8b980[23:16] = sel ? 0 : 2` (+0x728), then
  `0x88150 bit8 = sel`. These come from existing GV100 REA and are unchanged.

Polling/timeouts: the GPU+0x1e08 configured default, an OS timer. The 580 Linux
default is 4,000,000 µs for non-vGPU with no compute refs (`timeout/config.rs`,
`_nv049687rm`). There is no fixed delay between polls.

### 1.4 Unicorn oracle ([E])

`tools/gp106/xp_link_oracle.py` runs the original `_nv017755rm`,
`_nv017105rm`, `_nv017318rm` and `_nv017323rm` instructions in Unicorn. Every
other callee is a recording stub backed by a scripted XP/XVE model. The tool
writes `src/nvidia/src/gpu/xp_link_vectors.rs` and has 10 scenarios:

- Gen1→Gen3 x16 with idle and busy polls and a lagging write
- Gen1→Gen2 x8 with GPU+0x4de5 set and saved controls
- Gen3→Gen1 x4
- success on the third attempt
- failure after 11 attempts
- failure on timer expiry
- mode 3 not allowed (no write)
- already at speed
- a stored lower speed forces a retrain
- an invalid request normalized to 0

`xp_link_tests.rs` replays the same model through the Rust core. It matches the
event order, the status, BIF+0x9a8/0x9ac and BIF+0x12c8/0x12c9 exactly. The
tool's `--check` was added to `make check`.

## 2. What triggers a speed change in 580

### 2.1 StateLoad, `_nv017632rm` ([D]; already in `gv100_load.rs`)

StateLoad runs the power policy (+0x2b8) first. That policy publishes
+0x954/+0x955 from straps 0x88610 bits 0/12, the registry `RMPcieLinkSpeed`
(BIF+0xa34/+0xa38), platform and device-ID vetoes, FUSE 0x21250 bit 0 and XP
capability 0x8c1c0[23:20]. It writes 0x2241c, 0x8841c, 0x880a8 (target speed),
0x8c1c0[19:16], 0x8c2c0 and finally 0x8c040 rate bits = current speed.

StateLoad then calls `select_link_mode(max)` only if `!Perf || !Perf+0x330 ||
!Perf+0x33f`. Perf is the object at GPU+0x2068. When Perf's PCIe gen switching is on, StateLoad does
not touch the speed.

- Perf+0x33f = PCIe gen switching. `_nv050986rm` (Perf init) reads
  `RmForceEnablePcieGenSwitching`. A nonzero value sets +0x33f = 1. Zero sets it to 0, and if VOLT+0x14e
  is also set it clears BIF+0x954/0x955 (word store). [D]
- `RMPcieLinkSpeed` bit 31 clears Perf+0x33f inside `_nv017281rm`
  (`gpu_2068_33f = false`). This is the registry way to pin a static gen at load.
  Its bits 1:0 and 3:2 force or deny Gen2 and Gen3. [D]
- The default value of Perf+0x33f was not found. It is not a HAL property of Perf
  (`_nv005850rm`) and is not set by `_nv050986rm` without the registry key.
  [open] The hardware behaviour (idle Gen1, Gen3 at P5/P0) shows that it is on for
  this board under stock. [I from HW-own]

### 2.2 P-state change ([D], [A])

The perf change-sequence step builder `_nv020095rm` is referenced only from
the .rodata step table at +0x4c47268. It reads the requested gen (1..6) and stores it at
step+0x50. It selects `_nv020861rm` as the step body unless the gen is already
current, in which case it selects the no-op `_nv020879rm`. `_nv020861rm` tail-calls
`GPU->OBJBIF(+0x1e88)->+0x468(gpu, bif, gen)` (complete REA listing
ev_dff390e8). P-state switches therefore drive the PCIe gen through the same
+0x468 wrapper. The per-pstate gen comes from the VBIOS perf tables through
Perf. The gen values in this board's P8/P5/P0 entries were not decoded. [open]

### 2.3 Other callers of +0x468

- `_nv057465rm` = control 0x20801805 (`NV2080_CTRL_CMD_BUS_SET_PCIE_SPEED`,
  4-byte parameters, table at .rodata+0x4daf7c0). It is gated by GPU+0x200 method == 3.
  It locks the perf change sequence (`_nv050291rm(…,6,1)`), calls +0x468(gen) and then
  unlocks. [D]
- `_nv058437rm` = control 0x2080a08b (1-byte parameter). This is a refcounted
  disable of gen switching. It saves Perf+0x33f and VOLT+0x14e, clears both, and
  sets Gen2 if BIF+0x954. Releasing restores them. [D]
- `_nv016550rm`/`_nv016549rm` (from ClockManager `_nv060652rm`/`_nv060651rm`)
  apply when VOLT+0x14e && +0x14a. They read the current gen through +0x4e0, drop to
  Gen1 and later restore it ("PEX link speed WAR"). `DisablePexLinkSpeedWAR` (in
  `_nv060807rm`) sets VOLT+0x14e: 1 → 0, 2 → 1. [D]
- `_nv039222rm` (KernelBif +0x2c0, Gen1 before +0x2a8) is not bound for
  0x1d–0x23. Those chips get `_nv039223rm`. [E]
- Pascal-only StateLoad child +0x6d0 = `_nv017066rm` (GV100 binds a no-op).
  If VBIOS(+0x20c8)+0x3c8 <= 0x14fc951, it reads the current gen (+0x4e0), drops to
  Gen1 if needed, writes 0x137434 = (v & ~3) | 1, and restores the gen. Its meaning
  is not established and it is not implemented. [D, open]
- Pascal +0x300 = `_nv017779rm` computes 0x8c040 rate bits from 0x954/0x955 and
  cfg 0xa8 LnkSta2 equalization bits (0x60000). GV100 binds the constant-0
  `_nv017778rm`. No OBJBIF caller was found. [open]

Registry keys seen in `_nv017157rm` (OBJBIF registry init):
`RMPcieLinkSpeed` (+0xa34/+0xa38), `RMPcieGenSwitchOnPmu` (+0x974 = key
present with value 0), `RMPcieStickyGenSpeed` (+0xbb6, default 1, cleared by
0). `EnablePCIeGen3` and a second `RMPcieLinkSpeed` reference are in
`_nv049808rm` and were not followed.

**Answer:** under stock, the Gen1-idle / Gen3-load behaviour is the Perf PCIe
gen switching path: P-state change → change-sequence step → `_nv020861rm` →
+0x468. With switching on, load-time StateLoad leaves the link alone. The P8
entry evidently asks for Gen1 [I]. Without Perf (nvdriver), 580's StateLoad
trains to the highest allowed gen at load.

## 3. Upstream bridge

On this path, `_nv017755rm`, `_nv017105rm`, `_nv017318rm`, `_nv017323rm`,
`_nv017290rm` and `_nv017297rm` call only BAR0 read/write, GPU+0x210
configuration read of the GPU itself, timer, log, the validator
`_nv031156rm` (read-only PCI lookup) and +0x728. There is no upstream config
write. 580 does not touch the root port to change speed. [D/A] (It does write the
upstream port for L1SS/ASPM in StateLoad. That is not part of this path.)

## 4. Implementation

- `src/nvidia/src/gpu/xp_link.rs` is the new chip-neutral core:
  `select_link_mode`, `train_link`, the `LinkIo` owner trait (timer and the
  +0x4a0/+0x4a8 callbacks), and the register effects `apply_control_80/100`.
  `read_speed_allowance` is the read-only part of +0x2b8 that decides
  +0x954/+0x955. `state_load_mode` is the StateLoad mode choice.
- `gv100_link.rs` now delegates to it. The GV100 owner adapter keeps the
  validator, configured BIF timer and policy-aware callbacks. `gv100_load.rs`
  `set_4a0/4a8` use `apply_control_*`. `gv100_access.rs` gains
  `validate_with` (the PCI lookup as a callback). GV100 behaviour is unchanged,
  and all existing GV100 link tests pass unchanged.
- Kernel: `pascal_xp_link_at_load` (adapter_start.rs) is called at the start of
  `boot_maxwell_pascal_pre_gsp_inner` and does nothing unless the module parameter
  **`pascal_link_train` (uint, 0444, default 0)** is 1..3. It applies only to
  GP102/GP104/GP106/GP107. Steps:
  1. Take the default timeout, GPU+0x4de4/+0x4de5 and the `_nv031156rm` inputs from
     the PF GPU object. If unavailable, refuse with note 0x584c0000=1.
  2. Run `validate_with`. If the PCI-lookup branch is needed, refuse with =2.
     A nonzero status refuses with =0x100|status.
  3. Read the allowance (0x88610, 0x21250 unless 4de4, 0x8c1c0).
  4. Set mode = min(param, StateLoad mode), then run `select_link_mode`.
  Notes: 0x584c0001 = cfg 0x88 before, 0x584c0002 = allowance (bit0 gen2, bit1 gen3) | 0x8c1c0[31:20],
  0x584c0003 = mode<<24 | fault<<23 | failures<<16 | status, 0x584c0004 = cfg 0x88 after.

Assumptions in the opt-in owner [I]: there is no `RMPcieLinkSpeed` registry, and
platform, chipset and device-ID vetoes of +0x954/+0x955 are absent. They can only clear
modes. BIF+0x956 is clear. For the callbacks, GPU+0x5420 is clear, pred424 and pred430
are false and platform+0x55 is set, so a restore writes back the bit that +0x528 saved.
The timer is a LinuxClock deadline of the configured default.
**Known gap:** the opt-in does not run 580's +0x2b8 power-policy writes (0x880a8,
0x8c1c0[19:16], 0x8841c, 0x8c2c0, 0x2241c, 0x8c300) that StateLoad performs
before training. If training fails on hardware, those are the first thing to
port. They are already implemented as `gv100::power::apply_power_policy`, but they need GP106
inputs.

## 5. #524 versus 580

| #524 | 580 |
|---|---|
| raises upstream bridge LnkCtl2.TLS, restores it on failure or teardown | no upstream write |
| capability from 0x8c1c0[17:16]/[21:20] + 0x2241c (Nouveau) | +0x954/+0x955 from straps 0x88610, registry, FUSE 0x21250, 0x8c1c0[23:20], vetoes |
| masks ASPM by ORing raw bits into 0x88150, restores the raw saved value | +0x4a0/+0x4a8 policy callbacks (0x88150 bits 7/8 and 0x8b980[23:16]); restore is `saved || predicate` |
| no 0x137450 write | 0x137450 = 3 when GPU+0x4de5 |
| waits for XP idle before each retry, with fixed 50 µs delays and 200/1000 iteration caps | one timer per phase (configured default, 4 s), no delays, phases 1/2 share a timer |
| on failure restores the full initial 0x8c040 | rewrites only the rate bits from the observed speed and counts BIF+0x9ac |
| forces Gen3 at load by default | Gen3 at load only when Perf gen switching is off; otherwise P-state driven |
| restores the original speed on unbind | no unload-time change found for 0x1d–0x23 (`_nv039222rm` unbound) [open: OBJBIF StateUnload not read] |

Agreements with 580: register 0x8c040 rate bits 19:18, width bits 22:20 with the
same lane table, directive 1, 11 attempts, and 0x8b8c0 |= 4 during the change.

## 6. Proposed hardware run (not run; user decision)

Run on one GP106 in the VFIO guest, with the AGENTS.md §2 health checks first.
Load with `pascal_link_train=3`. For a first, more conservative step, use
`pascal_link_train=2`.

Expected:
- `dmesg` notes 0x584c0002 with bits 0–1 = 3, and 0x584c0003 = 0x03000000 (mode 3,
  status 0).
- 0x584c0004 has bits 19:16 = 3.
- Guest `lspci` shows LnkSta 8GT/s x16.
- H2D/D2H rises toward stock (≥ 6/8 GB/s).

The link stays at Gen3 at idle, because there is no Perf to drop it.

Risks:
- A failed retrain may leave the link down. The host sees the device vanish in the guest,
  and recovery is a VM restart.
- The XP polls busy-wait for up to 4 s per phase with the register lock held.
- The skipped power-policy writes may make training fail. The expected result in that case is
  status 0xffff with the link unchanged at Gen1.
- The QEMU root port must advertise 8GT/s (pcie-root-port `x-speed=8`). A slower
  virtual port caps the result.

Future (not wired): bind the call to P-state changes, with the gen taken from the VBIOS
perf entry, once nvdriver has a Perf change sequence. That would match stock idle-Gen1.

## 7. Hardware run 1 and the Pascal owner inputs (2026-12-05)

[HW-own] `pascal_link_train=3` on the GTX 1060 (gp106/dev 50b4bd73, results
`lab-results/20261205-080359-rust-linktrain3`). Only note `584c0000 00000001` appeared. The
PF GPU object (`device_software`, Phase::Constructed) is never built on the
Pascal runtime path, so the lookup returned nothing. The link stayed at
2.5 GT/s. There was no AER and the host stayed clean.

What 580 has in those fields for GP10x at StateLoad:

- **GPU+0x4de4 / +0x4de5** [E+D]. The only writer is `_nv031028rm` (GPU construct,
  called from `_nv031364rm`). The virtualization mode comes from
  `_nv030705rm` = GPU HAL +0x478, with the OS query `_nv049679rm` as fallback.
  Mode 1 sets 4de5 and 4de2. Mode 2 sets 4de4 and 4de2. Mode 3 sets 4de2 and 4de3.
  The PMC_BOOT_1 (BAR0 0x4) [17:16] == 1 branch sets 4de4 or 4de5 from hypervisor
  data at GPU+0x5408. The GPU binders `_nv005978rm`/`_nv005980rm` were run in Unicorn
  (owners at obj+0x80 chip and +0x88 RM; harness reproduces the GV100 json:
  +0x478 `_nv030703rm`, +0x2c8 `_nv031157rm`, +0x2a8 `_nv030801rm`,
  +0x210 `_nv031094rm`). They bind +0x478 = `_nv030703rm` (`mov eax,-1; ret`)
  for 0x1e/0x1f/0x20/0x21 and 0x23 under RM variants 2 and 3. `_nv049679rm` is
  `xor eax,eax; ret`. The mode is therefore 0, and both flags are 0 unless PMC_BOOT_1[17:16] == 1
  (SR-IOV VF), which is refused.
- **Default timeout** [D]. `_nv049687rm`: if GPU+0x1e30 (compute refs) <= 0 and
  `_nv036619rm` (-> `os_is_vgx_hyper`, which is `NV_FALSE` unless built with
  `NV_VGX_HYPER`; open-gpu-kernel-modules os-interface.c) is false, it stores
  0x3d0900 = 4,000,000 µs with flags 8 (OS_TIMER) and scale 1. The scale is 0x3c only if
  GPU+0x90e (emulation) or +0x4de2 is set. The 30 s (compute refs) and 1.8 s / 4 s (VGX)
  branches do not apply at load. `_nv059507rm` keeps a registry override
  (`overridden`). None is set in the lab.
- **`_nv031156rm`** [D]. Its instruction structure matches the open-source
  `gpuSanityCheckRegisterAccess_IMPL` [I]:
  - +0x917/+0x918/+0x926 in reset → 0x10.
  - !+0x915 attached → 0xf.
  - GPU+0x2c8 VF register check (`_nv031157rm` = 0 on Pascal).
  - `_nv030927rm` full power = !(+0x909 standby || +0x90a hibernate) → OK.
  - Otherwise OK if GC6 entering/entered (+0x69e4 1/3 with PCI lookup), +0x963,
    HFRP (+0x2430→+0x100), +0x949 or +0x90c (PM resume); else 0x11.

  For a plain PCIe endpoint behind a root port, attached, at full power, not in reset or GC6,
  580 returns 0 without the PCI lookup. The kernel evaluates this through
  `validate_with` with `xp_link::pascal_access_inputs` (lookup callback refuses).

Change: when the PF object is absent, `pascal_xp_link_at_load` reads
PMC_BOOT_0/1 and uses `xp_link::pascal_owner_inputs` (4 s, 4de4 = 4de5 = 0).
It refuses with note 0x584c0000 = 4 if BOOT_0 reads all ones, = 5 for a VF, and = 1 if
the PCI BDF is unavailable. New note 0x584c0005 records the input source (0 = PF object, 1 =
Pascal-derived). GV100 is untouched. The oracle replay is unchanged and still matches.

Expected next run (`pascal_link_train=3`): `584c0005 1`, `584c0001` with bits
19:16 = 1, `584c0002` with bits 1:0 = 3 (if straps, FUSE and 0x8c1c0 allow Gen3),
`584c0003 03000000`, `584c0004` with bits 19:16 = 3, guest LnkSta 8GT/s.
