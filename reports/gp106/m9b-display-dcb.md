# M9B — GP106 EVO display: offline DCB and NV0073

This slice separates VBIOS decoding, the RM topology producer, and NV0073
query serialization. The first and last run offline; the topology producer
that turns this board's DCB into stock-style initialized display objects is not
complete. No live dispatch or PROM acquisition policy changed.

## Control table and callers

[D] In the supplied 580.178.04 `nv-kernel.o_binary`, identify each descriptor by
its ID/size at `.rodata + entry + 0x10`, then identify the target by the
`R_X86_64_64` relocation at `entry` in `.rela.rodata`. All four disputed
commands are real and have distinct descriptors; in particular, neither
`0109` nor `0116` is an alias of the earlier command.

| NV0073 ID | `.rodata` entry | Parameter bytes | RM handler (`.text`) | nvidia-modeset use [D] |
|---|---:|---:|---|---|
| `00730102` | `4d98500` | 12 | `_nv025644rm` `32ef00` | `_nv003169kms:64aff`, obtains head count during display initialization, with flag word zero |
| `00730107` | `4d985a0` | 12 | `_nv025654rm` `32f0f0` | `_nv003169kms:64d45`, obtains supported display IDs; iterates bits from the returned mask |
| `00730108` | `4d985c0` | 16 | `_nv025610rm` `32f1c0` | `_nv003196kms:60578`, obtains connected outputs; uses the result at +8 and retry delay at +12 |
| `00730109` | `4d985e0` | 24 | `_nv025632rm` `336a70` | No immediate-call site found in this modeset object; RM reads a separate saved display state at `OBJDISP+1f00` and filters its masks (including non-boot/unsupported state). This is not the live connection query. |
| `00730116` | `4d986e0` | 12 | `_nv025640rm` `304440` | `_nv003208kms:66a6b`, internal-display/backlight discovery; iterates result +8, queries `00730291`, and calls `nvkms_register_backlight` |
| `00730240` | `4d98e80` | 12 | `_nv025511rm` `32f680` | `_nv003169kms:656a9`, stores the per-display CRT/DFP type from +8 |
| `00730250` | `4d98f00` | 72 | `_nv025483rm` `330180` | `_nv003169kms:654cc`, obtains per-display connector descriptions; consumes count +16 and records at +20 |
| `00730287` | `4d99060` | 8 | `_nv025477rm` `331300` | `_nv003169kms:64bad`, obtains the all-head mask at +4 during initialization; also issued by `_nv001258kms` and `_nv001257kms` |

[D] `0116` (`_nv025640rm` `304440`) returns `OBJDISP[2b54] & supported` at +4 and the result of
`_nv023216rm` (`2e97e0`) at +8. It is not the enumeration control. `[A]` Corrected the
`display_channels::ctrl` names for `0107`/`0108` without remapping existing
runtime behavior at `0116`. Neither `0108` nor `0245` is handled by the new
Pascal EVO query projection.

## Board port map

[O] Offline observation on the supplied read-only PROM dump
`20261205-130530-rust-m5-vbios-c/vbios-prom.rom`. Ran the ignored
`gp106_dcb_dump` Rust test: `rom_dcb_factory::legacy_offset` selects the DCB,
and `BoardOutputs::enumerate` gives eight device paths and five distinct
connector indices. These are decoded fields, not VBIOS bytes. The indices in
the left column are parser ordinals, **not RM display IDs**.

| Path | Device type | Location | DCB I2C/AUX index | Head mask | OR mask | Connector index | Decoded connector type |
|--:|---|--:|--:|--:|--:|--:|---|
| 0 | TMDS | 0 | 4 | `f` | `1` | 0 | `31` DVI-D |
| 1 | DP | 0 | 9 | `f` | `4` | 1 | `46` external DP |
| 2 | TMDS | 0 | 9 | `f` | `4` | 1 | `46` external DP |
| 3 | DP | 0 | 8 | `f` | `4` | 2 | `46` external DP |
| 4 | TMDS | 0 | 8 | `f` | `4` | 2 | `46` external DP |
| 5 | TMDS | 0 | 6 | `f` | `2` | 3 | `61` HDMI-A |
| 6 | DP | 0 | 7 | `f` | `2` | 4 | `46` external DP |
| 7 | TMDS | 0 | 7 | `f` | `2` | 4 | `46` external DP |

[A] Connector labels correspond to the existing `NV0073_CONN_TYPE_*` constants
in `kernel-open/nvidia-modeset/nvidia_rs_modeset.c`. A repeated connector index
associates two paths with one connector; it does not identify which jack is
plugged in or which SOR link or transport is active.

## Stock query derivation and boundary

[E] Running `_nv005960rm` (`b71610`) with chip HAL `0x20` and display IP index `7`
resolves `OBJDISP+1c0` to `_nv022923rm` (`3596f0`), `+438` to `_nv024227rm` (`36e670`), and `+d78`
to `_nv023211rm` (`359c50`). This used synthetic object memory, not silicon.

- [D] `0107` (`_nv025654rm` `32f0f0`): resolve the device/subdevice first. The selected visibility
  function `_nv023211rm` (`359c50`) masks the initialized ID allocation at `OBJDISP+2b0c`
  by `_nv021809rm` (`254af0`)'s DCB filter (bits selected by DCB `+a9c` eliminate masks
  from its `+188` array), with a separate virtualized-GPU mask branch (`_nv030705rm` `5d9900`). At +4
  return the visible mask unchanged. At +8 return only its bits with a
  corresponding display object and object `+c0 <= 0xe`. `_nv023483rm` (`2e06d0`) resolves
  IDs by exact lookup, not by indexing a connector array.
- [D] `0240` (`_nv025511rm` `32f680`): look up the object from display ID (+4) via `_nv023483rm` (`2e06d0`); no match is `0x1f`
  without writing +8. An object cast (`_nv005245rm` `b039a0`) to `_nv003090rm` (`.rodata` `5dbc660`) yields CRT (`1`), then
  `_nv003093rm` (`.rodata` `5dbc920`) yields DFP (`2`); if neither, write zero and return `0x1f`.
  `_nv021797rm` (`24fc60`) constructs the backing DCB devices; the offline GP106 projection
  uses the parsed CRT/TMDS/DP path types for these cases. No general object
  subclass model or LVDS/internal-panel support is asserted here.
- [D] `0250` (`_nv025483rm` `330180`): reject a multi-bit ID, an ID not visible via `+d78`, or a missing
  object (`0x1f`). Zero also fails the visibility test. On success, write
  flags +8 and the routing intersection at +12 (`_nv049121rm` `2f74f0`: object +1a8
  AND `_nv023303rm` `2e4730`). If `OBJDISP+2bdc` is not `0xffffffff`, set flag bit 0,
  return the version at +68, then read the object's initialized connector
  base and count (`_nv049117rm` `2f5ba0`, `_nv049116rm` `2f5bb0`). Return at most four
  12-byte records: consecutive connector index, normalized type (`_nv049120rm` `2f5bc0`), normalized
  location (`_nv049118rm` `2f5be0`). Type `0x71` is translated to `0xffffffff` under the ROM-property
  condition tested at `330255` (property low nibble `0xc`). Without a valid
  connector table, leave count, records, and version untouched. [E] The
  connector-version fixture confirms flags is `1`, not version OR `1`.
- [D] `0102` (`_nv025644rm` `32ef00`) and `0287` (`_nv025477rm` `331300`) are **not DCB-derived**. `0102` returns the number of
  head objects (`OBJDISP+1a20`) or counts flags at head `+3c1` (via `_nv023420rm` `2e0590`) when request
  `flags & 1`. `0287` builds a mask from a different flag, head `+3c0`.
  `_nv023755rm` (`365670`) obtains the count from `+438`; `_nv024227rm` (`36e670`) tests display
  presence and uses register `0x612018 & 0xf` on the applicable path. Do not
  infer head count/availability from the union of VBIOS path masks, or
  substitute configured scanout state for both flags.

[D] Upstream of the query leaf, `_nv000057rm` (`24db20`) invokes `_nv021849rm` (`24f350`) to assign
IDs and `_nv021797rm` (`24fc60`) consumes the assigned IDs to build interpretation-specific
physical objects. `_nv023469rm` (`2e2e30`) reserves the first available bit in
`OBJDISP+2b0c`, starting at bit 0 or bit 8 depending on class selector, and
wrapping modulo 32. `_nv021849rm` selects passes by I2C/AUX descriptor and has
special branches for pre-existing and paired routes. Connector construction is
separate: `_nv021848rm` (`251340`) reads the normalized connector table and records its
version, `_nv024771rm` (`2e0d30`) associates normalized records with objects by connector
index ranges, and `_nv049095rm` (`2f5ef0`) stores those records. These are not equivalent
to assigning IDs in DCB path order, returning the packed connector word, or
using DCB path head compatibility as the final routing result.

[A] `PascalEvoDcb::control` is a borrowed, out-of-line query implementation
for already-resolved Pascal EVO `0x0208xxxx` inputs. The synthetic DCB test
exercises the five controls, type lookup, buffer shape, invalid selectors, and
fall-through for non-EVO/untouched controls. [E] `display_dcb_oracle.py` checks
matching initialized-state cases on original instructions; device resolution,
class casts, ROM-property lookup and GPU routing are explicit fixture inputs.
This does **not** prove the board derives the fixture's IDs, masks, or
connector data: the offline producer of those initialized fields remains open.

## Wiring plan (not active in this change)

1. [A] `adapter_start.rs` calls `gp106_vbios::capture` on GP106 before the signed
   runtime path. In `gp106_vbios.rs::capture_inner`, the owned kernel allocation
   is still valid as `image = &data[..acquired.bytes]` after the register
   guard has dropped. Parse there, against the validated image (successful image
   walk, matching PCI identity, correct translated base and DCB selection).
   Do not assume the lab publication is validated: it can publish for analysis
   even when the image does not qualify as a driver VBIOS source.
2. [I] Derive and oracle-check the missing board initialization: the exact
   DCB/CCB normalization and ID reservation and object allocation order,
   connector association and routing mask, and head flag initialization. Use
   a host stock initialized-object capture or Unicorn against the actual
   producer with bounded fixture inputs before trusting any resulting ID map.
   Store parsed/normalized values in kernel-owned, per-GPU state keyed by
   GPU/device instance, not a slice into the temporary PROM buffer and not a
   global across cards. Retain the current per-GPU owner/lease through setup;
   publish only a completely built view and clear it on rollback, detach, or
   replacement. No PROM bytes are needed after parsing.
3. [I] At first-open control registration (`rmapi_node.rs` already calls
   `modeset_ffi::configure_live_display` under the RM API lock), check GP106,
   display presence and the actual EVO IP selector. Resolve the incoming
   `subDeviceInstance` under existing RM object/lock discipline before invoking
   the projected handler. Keep parsed topology immutable while published and
   update head flags under the same lock as display state. Retain existing
   routing for other families and when no validated GP106 topology is present.
4. [D] `0108` (`_nv025610rm` `32f1c0`) validates the request against the supported mask, calls
   `_nv023294rm` (`326bc0`), and can return a delay/retry condition. It needs real HPD and
   connection sense, not a static board mask. `0245` needs live DDC/I2C or
   DP AUX, plus EDID length and error behavior. Neither is supplied here; no
   attached monitor, EDID, or modeset observation was made by this worker.

## Reproduction

```sh
GP106_DCB_ROM=/path/to/vbios-prom.rom nix develop ./reports/gp106/devshell -c cargo test -p nv-rs-core --lib gp106_dcb_dump -- --ignored --nocapture
nix develop ./reports/gp106/devshell -c cargo test -p nv-rs-core --lib display_outputs
NV_KERNEL_O_BINARY=/path/to/nv-kernel.o_binary nix develop ./reports/gp106/devshell -c python tools/gp106/display_dcb_oracle.py
```

No kernel build, module load, `/dev/nvidia*` access, or full validation gate
was run. Kernel stack and object-code gate are therefore unverified.
