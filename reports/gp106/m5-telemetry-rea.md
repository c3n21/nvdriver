# GP106 M5 step 1: full VBIOS through PROM, and GPU temperature (read-only)

Card: GTX 1060 6GB, GP106 (10de:1c03, 1458:3716), VBIOS 86.06.0E.00.6D, no ACPI `_ROM`.
Reference: `nv-kernel.o_binary` 580.178.04, sha256 5269a23f…6f4b.
Evidence classes: **[A]** static disassembly (objdump of the reference object),
**[E]** original instructions under Unicorn (`tools/gp106/vbios_therm_hal.py`),
**[O]** stock behaviour on this card (lab transcripts), **[H]** host tests of the Rust.
Nothing here has run on hardware yet.

## 1. How 580 acquires the VBIOS on GP106

| Item | 580 on chip HAL 0x20 (RM HAL 2) | Class |
|---|---|---|
| Constructor | `_nv059933rm`, source 3 = PROM branch, the same function GV100 uses (already modelled by `rom_acquire::prom_stage`) | A |
| Capacity | OBJVBIOS+0x158 = `_nv059974rm` → **0x40000** (GV100: `_nv059975rm` → 0x80000) | E, A |
| PROM eligibility | GPU+20f0 +0x198 = `_nv057325rm` → true (same as GV100; `reports/gpu-pf-illumination-bindings.json` row chip 32) | E |
| Prehook | GPU+2120 (OBJPMU) +0x300 = `_nv052404rm` → `xor eax,eax; ret` | E, A |
| Read path | `_nv054392rm` case 3: `_nv053907rm` (BAR0 read) of `0x300000 + (off & ~3)` and `+4`. No write. | A |
| Byte tail | `_nv049612rm` (dword) / `_nv049610rm` (byte) at `0x300000 + base + i` | A |
| ROM enable / shadow | **None.** No immediate 0x88050/0x88054 anywhere in the object; 0x1850/0x1854 only appear as struct offsets; prehook is a no-op. 580 does not toggle NV_PBUS_PCI_NV_20 or any ROM shadow for PROM. | A |
| Size discovery | `_nv060125rm` image walk (PCIR + NPDE; NPDE length ≥ 0xb overrides PCIR "last"); bytes = last image offset + length; walk failure (0x25) → whole capacity | A (via existing `rom_prom::Reader`) |
| IFR/NVGI | `_nv059939rm` (+0x118, same binder on 0x20/0x21/0x23): NVGI v1/2 base at `(hdr>>16 & 0x7fff)+4`, v3 via RFRD | E, A |
| Validation | `rom_validate::validate(..., flags 0x21, platform 92b)` | A |
| Pointer translation | Every OBJVBIOS table getter (≈85 functions, e.g. `_nv059988rm` +0x438, `_nv060093rm` +0x420): `p > OBJVBIOS+1250 ? p + OBJVBIOS+124c : p`; +1250 = length of first code-type-0 image, +124c = 0xe0 image offset − that length (`gr_level::vbios_expansion`) | A |

The 128 KiB option-ROM BAR dump (`20261204-212934-stock580178/vbios.rom`) walks as
image0 @0 (type 0, 0x78 blocks, NPDE last=0) and image1 @0xf000 (EFI, PCIR last=0x80 but
NPDE last=0): the chain continues at **0x20000**, past the end of the BAR. That third image
(expected type 0xe0) is where Perf-token pointers such as 0x19955 land after translation
(+124c ≈ 0x11000 if image2 is at 0x20000 → 0x2a955). [A on the dump]

Perf token ('P' v2) fields used: +0x00 P-state, +0x14 thermal device, +0x20 VFE/CVB,
+0x38 base clock, +0x48 thermal channel (OBJVBIOS+0x420 ↔ token +0x48, since +0x438 ↔ +0x60),
+0x68/+0x6c/+0x70 voltage rail/device/policy; Clock token 'C' for clock/VF tables. PMGR
(power) table pointers were not located in this step.

## 2. GPU temperature on GP106

THERM HAL is identical on 0x20 and 0x21 [E]. Path for `NV2080_CTRL_CMD_THERMAL_SYSTEM_EXECUTE_V2`
(0x20800513) opcode 0x1500 (sensor reading) [A]:

1. `_nv058657rm` → `_nv059402rm`: arg = index among the provider bits of Therm+0x7088
   (Therm+0x35b = 1 [E]); bit 0 → provider id 1 → `_nv059407rm`.
2. `_nv059407rm`: **requires GPU+2120 (OBJPMU) and its +0x99b byte**; without them it returns
   0 °C if GPU+0x90e/0x4de2, else NOT_SUPPORTED. Provider 1 → channel type 0 →
   `_nv059422rm`: Therm+0x7190 +0x880[type] = thermal channel header byte `4 + type`.
3. `_nv059421rm`: Therm+0x362 = 1 [E] → RM-side channel object, vtable +0x50.
4. Device channel `_nv016168rm` (constructed by `_nv058864rm` from `_nv000263rm`, the
   v0x10/0x20 channel table parser): reads device(+0xb0) with provider(+0xb1), then
   `t = scale(+0x26, 8.8) * r`, `t>>8` rounded away from zero if bit 7, `+ offset(+0x28)`,
   clamp to `[+0x34, +0x38]`.
5. GPU device `_nv016221rm`/`_nv016222rm` → `_nv059099rm` → Therm+0x1b0 = `_nv059302rm`:
   provider < `_nv058971rm()` = 4, read **`0x20460 + 4*provider`**, bits 30:29 = 0 →
   0x40 (retried until timeout via GPU+1e08), = 2 → log only; value = sign-extended bits 16:3,
   `<<3` → 24.8 °C.
6. Provider range Therm+0x1b8 `_nv059294rm`: provider 0 −40..135 °C, 1..3 −256..255.97 °C.
7. Result `>> 8` (arithmetic) → whole °C.

For the five-byte v0x10 channel format (the only one the existing GP107 parser admits),
scale 1.0, offset 0 and the provider range are what the GP107 PMU group serializer writes
and what stock 580 produced on the GP107 board [O, `gp107_clock_thermal` test].

[O] Stock on this card: 0x1500 arg 0 → **43 °C** (`cap-smi.jsonl`), opcodes 0x100 → 1 target,
0x101 → type 1. Rust (m4-pmu-c) answered 44 °C from `0x20400`, a register 580's chip-0x20
THERM never reads.

**Board power:** `0x2080a613` → `_nv058590rm` → `_nv051683rm` → `_nv051622rm` →
`_nv052461rm` (internal control dispatch) [A]; the end of that path (PMGR monitor status,
PMU-produced on GP10x) was not traced. Not implemented; stock answers it, Rust returns 0x56.
Needs: PMGR power device/channel tables from the PROM image and the PMU PMGR query path
(a PMU command), i.e. not a pure register read.

## 3. Implementation (all behind defaults that keep current behaviour)

- `gpu/rom.rs`: `PromSelection::select(0x13, 6, PfMonolithic)` → 0x40000 (GP106 only; GV100 unchanged).
- `gpu/gp106_vbios.rs`: `acquire()` = walk / byte count / copy base / aligned copy (reads only),
  returns image count, code types, PCI-id match, (124c, 1250); `validate()` = 580's PROM
  validator (CPU only); `perf_table()`/`token_table()` with 580's translation.
- `gpu/gp106_therm.rs`: `_nv059302rm`, `_nv059294rm`, `_nv016168rm`, `_nv059407rm` as pure functions.
- `gpu/gp107_clock_thermal.rs`: `from_rom_translated()` and `priority_provider(type)`;
  `from_rom` is the `(0, 0)` case (unchanged for GP107).
- Kernel `gp106_vbios.rs`: at GP106 first open, if module param **`gp106_vbios_prom=1`**
  (default 0), copy the image, log notes `0x4c4701e0..eb` (result, bytes, base, images, PCI
  match, 124c, 1250, provider, raw TSENSE 0x20460..0x2046c), record the channel-type-0
  provider, and publish a private copy to the C shim.
- C: `rom_buffer.c` lab store (8 slots, kvmalloc, freed at module exit);
  `/proc/driver/nvidia/gpus/<bdf>/vbios` (0400) only when the param is set.
- `rmapi_node.rs::update_live_telemetry`: on GP106 **with** a recorded provider, temperature =
  `gp106_therm::gpu_channel_celsius(provider, read(0x20460+4p))`; otherwise the old 0x20400 read.
- Host test `tests/gp106_vbios.rs`: runs with `NV_RS_GP106_VBIOS=<image>`, skips otherwise.
- `tools/gp106/vfio-lab/guest-test.sh`: copies the image to `$R/vbios-prom.rom` and the notes.

Register writes added: **none**. Reads added: PROM window 0x300000..0x33ffff, 0x88000,
0x20460..0x2046c.

Differences from 580, deliberate: the in-kernel step gates the temperature path on a
successful (checksummed) image walk plus first-PCIR PCI-id match instead of the full
`rom_validate` pass (its 0x58-byte diagnostics copy needs memcpy in the kernel object;
the full validator runs in the host test on the dump); image list storage is 4 entries
(a fifth image fails closed); the telemetry tick samples once instead of polling a
not-ready sensor; the 580 OBJPMU+0x99b gate of step 2 is not modelled.

## 4. Verification

fmt --check ok; clippy -D warnings ok; `cargo test --workspace` 0 failed (core lib 1483
passed); `tools/test_rom_capture_bridge.sh` 7 passed; `make modules` gate `"passed": true`,
largest stack 1016 (unchanged), no GOT/memcpy. Not verified: anything on hardware, the
real image layout (IFR presence, image2 type), the 0x7088 provider mask contents.

## 5. Next hardware run

`LAB_MODPARAMS="gp106_vbios_prom=1" tools/gp106/vfio-lab/run.sh rust m5-vbios-prom`
(host health checks from AGENTS.md §2 before and after). Collect `vbios-prom.rom`,
`vbios-prom-notes.txt`, `smi_q.txt`, `cap-smi.jsonl`. Expect: note e0 = 0, e1 ≥ 0x20000 and
≤ 0x40000, e3 = 0x03e00300-style (3 images, types 0/3/0xe0), e4 = 1, e7 ∈ 0..3, TSENSE
words with bits 30:29 ≠ 0 and bits 16:8 ≈ 40–50; nvidia-smi temperature within ±1 °C of stock
43 °C. Then offline: `NV_RS_GP106_VBIOS=…/vbios-prom.rom cargo test -p nv-rs-core --test gp106_vbios -- --nocapture`.
Risk: a wrong PROM window read (e.g. if a shadow is active) yields no signature → e0 = −61,
nothing published, temperature stays on 0x20400. Reads only; a hung BAR0 read is the
failure mode of any BAR0 read.
