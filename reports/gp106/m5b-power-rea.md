# M5B: GP106 board power monitoring, offline REA

Follow-up: [M5B2](m5b2-power-rea.md) reproduces the constructor masks and
rich status copy-out offline, and corrects the class `0x28` / `0x29` labels
below. It does not establish a safe monitor-only load sequence.

**Disposition: no runtime implementation.** The compact status RPC is real but
cannot account for stock's GP106 reply. The stock host load path includes work
outside monitoring; the minimum monitor-only command sequence and the rich
status serializers are not yet proven. Do not send a guessed subset, reuse the
GV100 sample tables, or enable the GP107 clock path.

Reference: `nv-kernel.o_binary` 580.178.04, SHA-256
`5269a23ffba19a17fe16f076463e7ad4151254659441d1711bee6c6221ff6f4b`.
Addresses are ELF `.text` offsets in the supplied relocated disassembly listing.
[D] disassembly, [A] call-site order, [E] original instructions in Unicorn,
[O] observed stock capture, [I] inference. No device or excluded input was used.

## Query: two paths, not one

- [A] `_nv058590rm` @ `0x956080` tail-calls `_nv051683rm` @ `0x955d50`, with
  `GPU+0x22e8` as Pmgr. The latter resolves monitor object index 1 using
  the group at Pmgr `+0x890`. Missing object returns `0x40`; absent monitor
  capability (object `+0xa1`) or Pmgr-ready byte `+0x5a1` returns `0x56`.
  It then clears output dword `+0x8` and tests Pmgr `+0xb30`.
- [D] `+0xb30 != 0`: `_nv015591rm` @ `0x954f30` validates the request mask
  at `+0x4` against the known and allowed channel masks and derives a PMU
  query mask. When a refresh is needed it calls `_nv051622rm` @ `0x94efd0`.
  That requires Pmgr `+0x5a0`, PMU presence and PMU `+0x850`; otherwise it
  returns `0x56`. `_nv052461rm` @ `0xa06450` is synchronous PMU RPC dispatch
  here, not another RM control dispatch. The wrapper supplies a `0x294`-byte
  buffer: `00 18 08 00` at `+0`, mask dword at `+0x10`, then 32 records of
  `0x14` bytes at `+0x14`. On success it copies the whole `0x280` record region.
  The dispatcher writes `+0x4 = 0x1b` and clears `+0xc` before virtual transport
  dispatch; synchronous completion converts the firmware status byte at `+5`.
- [D] Compact copyback sums record dword `+0` over Pmgr `+0xde0` into
  ioctl `+0x8`, but **sets the second and third dwords of each requested ioctl
  record to zero** (writes at `0x955f2b` and `0x955f32`), then duplicates the
  first 20 bytes at record `+0x14`. Ioctl records have base `0x10`, stride
  `0x204`, 32 slots. Do not interpret the middle words as zero on all boards.
- [D] `+0xb30 == 0`: index 0 from the monitor group, then its `+0x38`
  callback, installed as `_nv015433rm` @ `0x9550d0` by `_nv051697rm`.
  It uses the same `_nv015591rm`, then calls the monitor's `+0x108` and
  `+0x110` callbacks in order. `+0x110` is installed as `_nv053367rm` @
  `0x950e60`; its object iteration uses `_nv017917rm` and individual result
  callbacks. The rich path sums dword `+0x24+0x204*i` for bits in Pmgr
  `+0xde0`. PMGR device copy-out machinery exists on this object as well:
  `+0x100` is `_nv053370rm` @ `0x950980` (calls `_nv017944rm`); `+0xf8`
  is `_nv053371rm` @ `0x950a80` (calls `_nv017945rm`, then a relationship
  group `+0xf8` callback). This is not yet a full resolution of the rich
  path to PMU transfers and copyback (see open items).
- [O] `step_of` on `20261204-221741-stock-capture/cap-smi.jsonl`: `a612`
  returned status `0`, 11680 bytes, ready byte `1`, channel mask `0x0cdb`
  at `+0x8`, total mask `1` at `+0xc`, relationship mask `0x67` at `+0x279c`.
  `a613` returned status `0`, 16916 bytes, requested mask `0x0cdb` unchanged
  at `+4`, total `30505` mW at `+8`. Channel 0's first five dwords were
  `0x7729, 0x09ec, 0x00b74210, 0x0ab2, 0`, repeated at record `+0x14`.
  [I] This rules out the compact success serializer for that capture: it
  explicitly zeros the `0x09ec` and `0x00b74210` fields. The separate stock
  idle `smi_q.txt` observation is 11.81 W, not the capture's 30.505 W sample.
- [O] Replacement `20261205-130530-rust-m5-vbios-c` reports `a612` mask
  `0x83` and `a613` status `0x56`. Ignore nonzero data in that failed reply.
- [D] `_nv058589rm` @ `0x9559b0` gets info from host objects, not a PMU
  status query. After the same capability/ready checks, it writes ready
  `+0`, channel mask `+8`, total mask `+0xc`, indexed channel info at
  `+0x1c+0x13c*i`, relationship mask at `+0x279c` and relationship records at
  `+0x27a0+0x30*i`. `a612` is how the recorded caller obtains the mask it
  asks for in `a613`; it is not shown to be a firmware prerequisite.

## Board image and construction

[E] Running `_nv037435rm` @ `0x2610e0` with only the real BIT `P` v2 descriptor
and contents exposed gives the following. BIT is at `0x1e0`; `P` data is at
`0x2ee`, length `0x9c`. Each original getter adds `OBJVBIOS+0x124c` when the
raw pointer exceeds `+0x1250`. The existing host ROM test independently
reports six images and `124c=0x11000`, `1250=0xf000` for this image.

| Role | P v2 offset | VBIOS slot and getter | Raw → image address; first 4 bytes |
|---|---:|---|---|
| Power devices | `0x28` | `+0x3fc`, `_nv060083rm` @ `0x25bab0` | `0x1c03d → 0x2d03d`; `20 08 15 07` |
| Power policy (out of scope) | `0x2c` | `+0x400`, `_nv060081rm` @ `0x25bb70` | `0x1c42b → 0x2d42b`; `30 25 2e 14` |
| Power monitor topology | `0x3c` | `+0x410`, `_nv060084rm` @ `0x25bb10` | `0x1c0d8 → 0x2d0d8`; `20 06 16 14` |

[D] `_nv000252rm` @ `0x29d1b0` dispatches the device format by its version.
`_nv051697rm` @ `0x955250` constructs the monitor/device objects and starts
Pmgr `+0xb30` at 1. Its `_nv000257rm` @ `0x29d2c0` call gets the topology
pointer and dispatches v2 to `_nv013045rm` @ `0x28e160`. The v2 parser clears
`+0xb30` at `0x28e431` on the admitted layout; it can also set the total
mask based on the total channel (`0x28e2d7`, `0x28fc7b`). This is consistent
with the rich stock reply. No claim is made that the end-to-end constructor
or per-sensor data conversion has executed in the oracle.

## Load: identified groups, wire envelopes and unresolved order

[A] `_nv051782rm` @ `0x94cf20` zeros Pmgr `+0x29c8` then calls
`_nv051533rm`, `_nv051675rm`, `_nv051664rm` (includes policy construction),
`_nv051697rm`, `_nv051579rm`, `_nv051734rm` and `_nv051679rm` in that order
(among other initialization). Load callback `_nv051783rm` @ `0x94d640` calls
`_nv051502rm` (stub), `_nv051534rm`, `_nv051665rm`, `_nv051735rm`,
`_nv051680rm`, `_nv051744rm` in order. `_nv051734rm` and `_nv051680rm`
include notifications with IDs `0x2a` and `0x2b`, respectively; those call
sites alone do not prove the wire order or a safe reduced set of uploads.

[D] The constructors pass these geometry tuples to `_nv017931rm`. The byte
sizes below are arguments to that function, **not** a packed ROM record size
or proof that all objects are valid through the nominal 32-slot capacity.

| Class / direction | Constructor | Super-surface offset | Header / entry / transfer (hex) |
|---|---|---:|---|
| `0x28` monitor topology SET | `_nv051697rm` | `0x203b0` | `30 / 150 / 3240` |
| `0x28` monitor copy-out descriptor, non-extended branch | `_nv051697rm` | `0x38690` | `10 / 60 / e20` |
| `0x28` alternate monitor copy-out descriptor (PMU `+0x814`) | `_nv051697rm` | `0x52bf70` | `10 / 200 / 4220` |
| `0x29` policy SET (out of scope) | `_nv053485rm` @ `0x95bc20` | `0x1bcf0` | `a0 / 1e0 / 46c0` |
| `0x2a` I²C-device group SET | `_nv060134rm` @ `0x25a5f0` | `0x1b6e0` | `10 / 10 / 210` |

[D] `_nv012207rm` @ `0x941c80` constructs a `0x14`-byte board-object RPC:
`+0=0`, `+1=unit`, `+2=operation` from group `+0xa2`, `+0x10=class`,
`+0x11=copy-out`. For PMGR unit `0x18`, BOARDOBJ_GRP_CMD operation is `0`.
It stages the selected descriptor's region, calls `_nv052461rm`, and on
successful copy-out transfers data back. The two PMU `+0x410` lookup branches
need to be bound to the exact GP106 transport state; no layout table above is
a verified sensor serializer.

[D]/[E] `_nv051627rm` @ `0x94ea90` checks the pair of counts at
`[Pmgr+0x5b0]+8/+0xc`, returning `0x56` on mismatch; otherwise it emits
unit `0x18`, func `2`, length `0x14`, dword `+0x10=Pmgr+0x29c8`.
On successful RPC it sets Pmgr `+0x5a1`, then calls `_nv051709rm` @
`0x957480`. The latter can enter a separate state-changing path via
`_nv050945rm` @ `0x86a8f0`; it is **not** a monitor-only compatibility helper.
No claim that PMU func `2` with a zero patch mask is monitor-only or starts
working with policy objects omitted. The Unicorn dispatcher just returns success.

## What must be proven before implementation or a hardware trial

1. Offline, run the real device and topology constructors on the captured
   ROM with allocation, I²C and PMU boundary stubs. Resolve the actual
   GP106 device/relationship/channel subclasses and their serializers;
   record complete regions and initialized bytes with sentinel checks.
   Reproduce the `a612` channel, total and relationship masks from that ROM,
   including the DCB/I²C routing needed for the sensor objects.
2. Follow the notifier callbacks and monitor vtable `+0x108`/`+0x110` through
   exact PMU transport and DMA completion, including the PMU's extended
   layout flag. Replay deterministic device readings under Unicorn and
   compare full `a613` outputs, mask errors and no-copy-on-error behaviour.
   Confirm lock/lifetime ordering with the existing signed PMU session;
   do not assume waiting for an RPC is legal on the ioctl path as it stands.
3. Resolve the signed PMU's monitor-only enable path offline before sending
   any command. Specifically prove which non-policy groups must be staged,
   their wire order, and whether a load command can initialize sampling
   without applying power policies or modifying clocks, voltage, fan,
   limits or power-management state. If firmware evidence cannot establish
   this, keep the feature disabled; do not use a trial command to find out.
4. Only after that, add the default-off `gp106_pmu_power` gate under
   `gp106_pmu=1` and a validated PROM, serializer/ROM tests, bounded PMU
   transactions, and proper state cleanup. A separately approved trial in
   the disposable GP106 VFIO guest should compare identical workloads with
   the gate off/on and stock. Expect ready `a612`, masks `0xcdb/1/0x67`,
   successful `a613` with index-0 mW equal to total on this board, and idle
   near 11.81 W **under comparable conditions**, not an exact fixed value.
   Verify unchanged clocks, voltages, fan, limits and existing PMU/CUDA
   bring-up; capture reject/timeout as a stop signal, not a reason to retry.

## Reproduction and verification

- `NV_RS_580_BINARY=… NV_RS_GP106_VBIOS=… nix develop ./reports/gp106/devshell -c python3 tools/gp106/pmgr_power_oracle.py`: exit 0. [E] Wrapper inputs
  `0x14: 00 18 02 00 … 34 12 00 00` (synthetic mask) and
  `0x294: 00 18 08 00 … db 0c 00 00`; `0x280 reply bytes copied exactly;
  PMGR_LOAD success set Pmgr+0x5a1`. The tool also executes the original
  BIT parser and three translation getters and asserts the exact table
  pointers above. The board ROM and reference binary stay outside Git.
- `nix develop ./reports/gp106/devshell -c cargo fmt --all -- --check`: exit 0.
- `nix develop ./reports/gp106/devshell -c cargo clippy --workspace --all-targets -- -D warnings`: exit 0.
- `nix develop ./reports/gp106/devshell -c cargo test --workspace`: 1504 passed,
  0 failed, 168 ignored (summed across test binaries). Board image test with
  `NV_RS_GP106_VBIOS` and `cargo test -p nv-rs-core --test gp106_vbios -- --nocapture`:
  `1 passed; 0 failed`.
- `nix develop ./reports/gp106/devshell -c make modules`: exit 0; gate
  `"passed": true`, `"largest_stack": 1016`, `"ibt_gate_enforced": true`,
  `"unresolved_code_targets": 0`. Objtool warned about several long symbol
  names; the generated gate JSON was restored after verification.
- No driver code changed; these are baseline checks, not hardware parity.
  `validate_all.sh` was not run and no module was loaded.
