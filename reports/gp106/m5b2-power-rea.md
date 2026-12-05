# M5B2: GP106 PMGR constructors and rich status, offline

**No runtime implementation.** Original host instructions reproduce the
stock info masks and rich channel status records with a synthetic PMU. They
do not prove that the signed GP106 PMU can be armed without applying power
policy or otherwise changing how the GPU runs. This is the remaining gate.

580.178.04 `nv-kernel.o_binary` and board PROM are the same inputs as
[M5B](m5b-power-rea.md). Addresses are ELF `.text` offsets. [D] disassembly,
[A] call-site order, [E] Unicorn original host instructions, [O] capture,
[I] inference. None of the following accessed hardware.

## Constructors and class IDs

- [E] `_nv006035rm` binds PMU `+0x330` to `_nv052502rm` @ `0xa10d50` on
  chip `0x20`; executing that property initializer sets `+0x7ef=1`, leaves
  `+0x814=0` and sets `+0x836=1`. Binding alone did not set those bytes.
- [E] The original `_nv000066rm` @ `0x24d740` decodes DCB `0x5401` (ROM
  word at `0x36`) and returns its external-device pointer at output `+0x20`:
  `0x557d`. [A] `_nv000057rm` uses that output through `rbp+0xb4` as the
  pointer argument to `_nv059935rm` @ `0x25fb70`, which calls
  `_nv060134rm` @ `0x25a5f0`. [E] The latter constructs external device
  index 0, type `0x4e`; fixture supplies bus-route arguments, no physical bus.
- [A]/[E] `_nv051675rm` @ `0x9544d0` initializes the equation group, then
  `_nv051664rm` @ `0x952bf0` → `_nv053437rm` @ `0x953a50` → `_nv053438rm`
  @ `0x954300` → `_nv000252rm` @ `0x29d1b0` parses the `BIT P+0x28` sensor
  table **into Pmgr `+0x590`**, not the monitor topology. The real parser
  selects the original subclasses; object types are `0x4e` at 0 and `0x07`
  at 5 and 6. The I²C object at index 0 is looked up by the v2 parser at
  `0x299970`. `_nv053405rm` calls an optional `GPU+0x2078` registration
  callback at `0x9736f9`; the fixture returns the explicitly accepted `0x56`
  there instead of doing hardware registration.
- [E] `_nv051697rm` @ `0x955250` runs the real `BIT P+0x3c` v2 topology
  parser and builds channel indices `0,1,7` (type `1`) and `3,4,6,10,11`
  (type `3`), plus relationships `0,1,2,5,6` (object first byte `0`). It
  selects the rich path (`Pmgr+0xb30=0`). The original `_nv058589rm`
  returns masks `0xcdb / 1 / 0x67` from these constructed objects, matching
  stock [O]. Pmgr `+0x5a1` is marked ready by the fixture, not by firmware.
- [D] Correcting M5B's labels: class `0x27` is the sensor object group;
  class `0x28` is the monitor topology (channels **and** relationships).
  Class `0x29` at `0x1bcf0` is **policy**, not a separate monitoring
  channel table: `_nv053485rm` calls `_nv053486rm` → `_nv000255rm`, which
  follows `BIT P+0x2c`. Do not upload class `0x29` for a monitoring-only path.

[E] The original SET callbacks serialize the following complete, zeroed
regions from constructed objects; the fixture records the region digests.
These are independent serializer exercises, not a proven stock wire order or
proof that the firmware can initialize with just these classes. The test
uses an empty emulated GPIO object, so it is not a stock wire-byte capture.

| Class | Contents | Surface / size | SHA-256 prefix in fixture |
|---|---|---|---|
| `0x2a` | DCB external devices | `0x1b6e0 / 0x210` | `94ee4a713c5d` |
| `0x27` | Sensor objects | `0x132b0 / 0x7e20` | `2f5a01fc8e98` |
| `0x28` | Monitor topology | `0x203b0 / 0x3240` | `b45a2a7f5fa7` |

## Rich status and transport

[A]/[E] `_nv058590rm` → `_nv051683rm` → monitor `+0x38` = `_nv015433rm`.
The original `_nv015591rm` checks the mask; then monitor `+0x108` resolves to
`_nv017936rm` @ `0x941ef0`. It calls `+0xf8` = `_nv053371rm` to build the
class `0x28` status request, then `_nv012207rm` @ `0x941c80`. With the GP106
`+0x814=0` branch, the original code requests:

1. Transfer to PMU surface offset `0x38690`, length `0xe20`. The header begins
   `01 ff 28 00 0c 00 00 00 db 0c 00 00`; the bit mask is `0xcdb`, not
   a contiguous 12-bit mask.
2. Synchronous `0x14`-byte RPC, unit `0x18`, operation `0`, class `0x28` at
   `+0x10`, copy-out flag `1` at `+0x11`. The original dispatcher
   `_nv052461rm` sets header `+0x4=0x1b` before the virtual submit at `+0x30`.
3. Transfer back from the same surface on command success.
4. Monitor `+0x110` = `_nv053367rm` @ `0x950e60` reads the result using
   `_nv017917rm` @ `0x9408b0`, then the relationship serializer. Slot
   `_nv053372rm` selects `surface+0x10+0x60*i`; `_nv053389rm` @ `0x9517e0`
   copies the five words from each of record `+0xc` and record `+0x20` to
   the two public samples (stride `0x204`, first sample at `0x10+0x204*i`).
   `_nv051683rm` sums the first word of the second sample for bits of
   `Pmgr+0xde0`. For this board mask `1`, and the instantaneous/second
   sample is equal to the first in the stock capture [O].

[E] `pmgr_rich_status_oracle.py` asserts both samples of all eight channels
and untouched holes; deterministic channel 0 yields `10000` mW total. An
injected transport error `0x40` is returned unchanged. The driver clears the
aggregate before dispatch but does not read back the surface or overwrite
sentinel channel records on that error. This validates the stock channel
record shape, not the entire 16916-byte buffer: e.g. fixture header dword
`+0xc` is `1`, versus `0x101` in the stock capture [O].

The fixture executes the host dispatcher and board-object logic; its stubs
supply the surface object/permission state, the transport's virtual submit,
DMA transfers (`_nv052565rm` boundary) and a synthetic clock. It does not
execute real FBQ wait/ISR, or decode a real PMU DMA result. These boundaries
are separate from the verified host request sequence and copyback.

## Why a monitor-only load is not established

- [A] `_nv051664rm` registers `_nv015516rm` @ `0x952680` and
  `_nv051697rm` registers `_nv015590rm` @ `0x954ed0` on the same readiness
  notification `0x1e`. The former walks sensor callbacks at `+0x80`.
  The latter calls Pmgr `+0x250`, which is `_nv051693rm`, a success stub on
  this GP106 binding. Hence these two registrations alone do **not** show
  which later callback sets the monitor group or when.
- [D] `_nv051629rm` @ `0x94ee00` sets `Pmgr+0x5a0` and hold count `+0x5a2`
  after PMU support/enable checks. `_nv051739rm` @ `0x958160` can call
  `_nv051626rm` @ `0x94f310`, which decrements the hold count before entering
  `_nv051627rm` @ `0x94ea90` on zero. `_nv051619rm` @ `0x94fbe0` also decrements
  that count and can enter the same load path, e.g. from `_nv015224rm`
  and `_nv015226rm` on their true branches. Neither of those events
  demonstrates a monitor-only firmware mode.
- [D] `_nv051627rm` passes a patch mask to PMGR func `2`; no separate
  monitor-only flag is established. Success reaches `_nv051709rm`, which
  can enter a distinct state-changing path. Omitting that host follow-up
  would not prove func `2` itself safe. The original host constructs policy
  separately, and the existing GV100 fixture's recorded group order includes
  `0x29`; neither establishes necessary or sufficient GP106 monitor-only
  groups and wire order. Likewise the oracle's 0x2a/0x27/0x28 call order is
  chosen for the fixture, not observed on stock.
- **Next:** resolve the real notifier-to-SET call path (including class `0x26`
  applicability), identify the signed GP106 firmware unit `0x18` handlers
  and prove which calls arm sampling, what tables they require, and what
  side effects are reachable with policy absent. Separately recover the
  missing rich header fields and compare full response buffers. Do not send
  any trial command or enable this runtime feature without that evidence.

## Validation

From the worktree root, with the supplied reference paths in `NV_RS_580_BINARY`
and `NV_RS_GP106_VBIOS`:

- `nix develop ./reports/gp106/devshell -c python3 tools/gp106/pmgr_rich_status_oracle.py`:
  `a612 masks: 0xcdb 0x1 0x67`; `a613 copy-out: 8 indexed channels, first two samples per channel, total=10000 mW`;
  `a613 failed RPC: zero total, no DMA read and no channel copyback`.
- `nix develop ./reports/gp106/devshell -c cargo fmt --all -- --check` and
  `… -c cargo clippy --workspace --all-targets -- -D warnings`: exit 0.
- `… -c cargo test --workspace`: 1504 passed, 0 failed, 168 ignored (summed).
- `… -c make modules`: exit 0; gate `"passed": true`,
  `"largest_stack": 1016`, `"ibt_gate_enforced": true`,
  `"unresolved_code_targets": 0`. Restored the generated gate JSON.
- No driver source, clock parser, firmware, or hardware state changed.
