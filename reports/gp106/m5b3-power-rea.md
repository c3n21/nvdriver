# M5B3: GP106 PMGR policy, load and stock status replay

**No driver implementation.** This pass follows the stock full-load target,
not the monitor-only hypothesis from [M5B2](m5b2-power-rea.md). The oracle
now replays every byte of the captured status ioctl and runs the policy and
LOAD serializers; the stock notifier-to-wire order and cap enforcement
contract are not established. No GPU, module load or excluded input was used.

580.178.04 inputs as in [M5B](m5b-power-rea.md). Addresses are ELF `.text`
offsets. [D] disassembly, [A] call-site order, [E] Unicorn original host
instructions, [O] stock capture, [I] inference.

## Stock ioctl serialization (step 2)

- [D] `_nv017917rm` @ `0x9408b0` writes the monitor header byte `+0` from
  its group subtype (`+2`, `0xff` in this case). The first per-channel
  type pair begins at absolute `+0x0c`, not `+0x10`. For channel `i`, the
  record starts at `0x0c+0x204*i`; `_nv053389rm` @ `0x9517e0` writes object
  type to record `+0` through `_nv018075rm`, then copies firmware record
  `+0` to ioctl record `+1`. The missing byte in M5B2 was this *firmware
  type*: stock channel 0 has object type `1` and firmware type `1`.
- [D]/[E] `_nv053389rm` copies the firmware qword at `+4` to ioctl record
  `+0x2c`, and firmware `+0x0c..+0x33` to ioctl record `+4..+0x2b`, plus
  the firmware byte at `+0x34` to the same offset in the ioctl record.
  The relationship-group status at absolute `+0x408c` contributes `0xff`
  and otherwise zero in this captured call. Pmgr still calculates the total
  from channel 0's second sample, independently of the capture's total field.
- [E]/[O] With `NV_RS_GP106_STOCK_CAPTURE` set, the oracle runs the actual
  `_nv058590rm` on the captured request, with synthetic DMA containing only
  the per-channel response fields recovered by inverting the mapping above.
  The original host path independently recreates the header, total, sparse
  record placement, relationship group, reserved bytes and request fields:
  **all 16,916 bytes equal**. This is a replay of the host serializer, not an
  independent recreation of the firmware's measurements or timestamps.

## Board groups and PMGR_LOAD (partial step 1)

[E] The `--policy-fixture` adds `_nv051579rm` and `_nv051734rm` to the M5B2
constructor fixture. The latter follows `_nv053485rm` / `_nv053486rm` to
`_nv000255rm` and the real v3 parser `_nv013040rm` for `BIT P+0x2c`. The
zero-initialized Therm/GPIO/Perf fixtures are explicit: the v3 constructor
needs at least `GPU+0x20e0` (`_nv060947rm` at `0x9d48a0` reads its `+0x6a0`)
and `GPU+0x2058` (the group at `+0x14b8` is read by `_nv053559rm` at
`0x983bbe`). No real clock-domain objects or physical routes are supplied.

[E] All five host serializers ran through the real board-object wrapper and
PMU RPC dispatcher to a synthetic submit callback. The complete **fixture**
region bytes are checked by hashes; these are not asserted to be stock
post-boot bytes. The sequence of independent serializer calls is not a wire
ordering result. In particular class `0x28` differs from the M5B2
monitor-only fixture once policy is constructed; it is unsafe to substitute
that old fixture's bytes for the full PMGR setup.

| Class / contents | Surface / size | SET method → serializer | SHA-256 prefix |
|---|---|---|---|
| `0x2a` external/I²C | `0x1b6e0 / 0x210` | `_nv036642rm` → `_nv017934rm` | `94ee4a713c5d` |
| `0x26` equations | `0x1b0d0 / 0x610` | `_nv017944rm` → `_nv053444rm` | `eba430e30711` |
| `0x27` sensors | `0x132b0 / 0x7e20` | `_nv015486rm` → `_nv053398rm` | `2f5a01fc8e98` |
| `0x28` topology and relationships | `0x203b0 / 0x3240` | `_nv053370rm` → `_nv053368rm` | `c6034bb0db97` |
| `0x29` policy | `0x1bcf0 / 0x46c0` | `_nv015615rm` → `_nv053492rm` | `0ec65f0607a0` |

[E] Class `0x29` serializes the board limit words `80000`, `200000`,
`180000` mW at `+0x468`, `+0x46c`, `+0x470`. Those are the board's
min/max/default; this is not the GV100 limit template. Class `0x28` now
has `02 00 00 00` at `+0x0c` instead of `00 00 00 00` in M5B2.

[A]/[D] Constructor, hold and notification graph:

- `_nv051782rm` @ `0x94cf20` zeros `+0x29c8` and calls `_nv051533rm`,
  `_nv051675rm`, `_nv051664rm`, `_nv051697rm`, `_nv051579rm`, `_nv051734rm`,
  `_nv051679rm`, `_nv051743rm`, `_nv051501rm`, then `_nv051629rm`, stopping
  on errors. This is **constructor order**, not SET wire order. `_nv060134rm`
  installs the class `0x2a` SET callback; the relevant reference is a
  function-pointer store at `0x25a733`, not a call. Topology (`0x955303`),
  sensor (`0x95427a`) and policy (`0x95e183`) similarly install their SET
  methods at group `+0x100`.
- `_nv053438rm` calls the sensor patch method at Pmgr `+0x260` after ROM
  sensor parsing. Other chip variants OR bits `1/2/4/8` into `+0x29c8`
  through `_nv051662rm`/`_nv051658rm`/`_nv051660rm`/`_nv051659rm`. [E]
  The GP106 binder selects `_nv051656rm`, a return-OK no-op [D]; the
  oracle asserts this binding and a zero patch mask in the ROM fixture.
- `_nv051679rm` installs a separate `2|0x2b` notifier for `_nv015589rm`
  and builds a group from `_nv000254rm`. Neither that group path nor later
  constructors in `_nv051782rm` were exercised by this fixture. A complete
  trace must account for them rather than assuming the five serialized
  classes exhaust stock PMGR initialization.

- `_nv051629rm` @ `0x94ee00`: `_nv052305rm(gpu, pmu, 0)` tests PMU
  `+0xd8c == 0`; PMU `+0x44f` must be set. It marks Pmgr support `+0x5a0`
  and sets `+0x5a2..+0x5a3` to `01 00`, then applies a registry gate,
  dispatches `_nv051981rm` and registers `_nv015228rm` for event `0x2c`.
- `_nv051618rm` @ `0x967b50` constructs dependency masks (event `8`, plus
  conditional `7`, `2` or `0xc`, and `0x27`). `_nv051606rm` registers
  `_nv015224rm` @ `0x967c80`; `_nv051613rm` registers `_nv015226rm` @
  `0x9683c0` with an additional `0x36` bit. They use Pmgr `+0x5b0` for
  notifier registration. The true branches release through `_nv051619rm`
  @ `0x94fbe0`; false branches call `_nv051620rm` → `_nv051631rm`.
- `_nv051631rm` @ `0x94f370` calls `_nv051738rm`, only increments count
  on a requested hold, rejects saturation, and on the first hold of a
  loaded state submits func `3` (`0x10` bytes, `0x94f4d6` synchronous
  call). Ready clears only on that RPC's success.
- `_nv051626rm` @ `0x94f310`: no hold returns `0x56`; decrement without
  reaching zero returns OK; zero tail-calls `_nv051627rm`. `_nv051619rm`
  has an additional post-load `_nv015227rm` call, or sets deferred bit
  `+0x5a3=1` if another hold remains. `_nv051739rm` @ `0x958160` calls
  `_nv051626rm` if its flag is true, otherwise `_nv051709rm`. The visible
  `_nv051728rm` policy update call site at `0x95f2ef` takes the false branch
  *after* policy SET, not an unconditional initial-load release.
- `_nv051627rm` @ `0x94ea90` issues the synchronous `0x18/2` RPC only
  when the notifier object's counts at `+8/+0xc` match. Payload length
  `0x14`, patch mask at `+0x10` from Pmgr `+0x29c8`. Success sets ready
  `+0x5a1` before `_nv051709rm`; the deferred path calls `_nv015227rm`
  (PMU PMGR state and notification `9`, then clears `+0x5a3`). RPC failure
  is mapped to `0xffff`; count mismatch to `0x56` without RPC.
- [E] Synthetic matched notifier counts and two holds gave `2 → 1`
  without an RPC, then `1 → 0` with exactly one LOAD and ready set. The
  fixture mask was zero; **not** a stock mask claim (other constructors
  can OR bits into `+0x29c8`). Mismatched counts suppressed LOAD; injected
  transport failure returned `0xffff` and did not set ready.

**Unresolved:** actual GP106 post-boot delivery order, which registrations
fire (including post-load event `9`), true SET inputs from the rest of the
engine graph, and firmware completion behavior beyond the host wrappers.
Stock ioctl capture contains no PMU boot command transcript. GV100 SET
order and the synthetic call order above do not establish GP106 ordering.

## Events and fail-safe disposition (partial step 3)

- [D] The actual dispatcher `_nv052457rm` @ `0xa0f670` selects PMGR event
  cases `(0x18,0)` and `(0x18,1)` from outer bytes `5,6` and passes
  `message+4` as payload. These are **not** the synchronous PMU reply path.
- [D]/[E] Kind `0` → `_nv051625rm` @ `0x95abe0`: payload byte `+0x10`
  counts entries (up to 31); entries start at `+0x14` in strides of 8:
  public policy index, selector, padding, u32 value at entry `+4`.
  `_nv015619rm` looks up the object from Pmgr `+0xff8/+0xe08`. Selectors
  0–6 call **policy object** slot `+0x2a0`, with client `0xfd` and the
  incoming value; other selectors log. The constructed policy map in this
  fixture is public index `1 → 2` (`_nv015682rm`), `4 → 15` and `5 → 14`
  (`_nv053586rm`). `_nv015682rm` calls `_nv053586rm` and can forward to
  another policy method; `_nv053586rm` → `_nv053326rm` updates a limit
  client and recalculates the effective aggregate. A synthetic event for
  public index 4, selector 2, changed that object's `0xfd` limit client
  to `12345` and marked the policy dirty. This is **not** safe to classify
  as unconditionally diagnostic. The oracle delivers this event through the
  outer dispatcher with the timer read stubbed, not directly to the handler.
- [D] Kind `1` → `_nv051624rm` @ `0x962aa0`: payload `+0x10` selects
  PSHC diagnostics. `1` logs disengagement (payload `+0x14`: slowdown,
  timeout or zero lifetime), `2` reengagement, `3` low lifetime threshold,
  `4` zero lifetime. It calls logger `_nv046764rm` and returns OK; there
  is no clock, voltage or limit setter in this handler. [E] All six known
  cases passed through the outer dispatcher with the timer and log sink
  stubbed and left the tested limit block unchanged. Log or drop here.
- **Recommendation:** do not enable policy upload unless it is proven that
  dropped kind-0 cap updates cannot invalidate enforcement (or a strictly
  non-raising, cap-preserving contract is implemented and verified). The
  dry host fixture does not establish which events the signed firmware
  emits on this board or which PERF/clock unit events arise as a result.
  Low idle power is not evidence that a ceiling is enforced under load.
  No event path should be wired into the GP107 clock/voltage path.

## Verification

- Set `NV_RS_580_BINARY`, `NV_RS_GP106_VBIOS` and
  `NV_RS_GP106_STOCK_CAPTURE` to the supplied inputs, then run
  `nix develop ./reports/gp106/devshell -c python3 tools/gp106/pmgr_rich_status_oracle.py --policy-fixture`.
  Both with and without `--policy-fixture` exited 0 and printed
  `a613 capture replay: all 16916 bytes equal` and the no-copyback result.
- Rechecked after fast-forwarding to `gp106/dev` at `fc52f4a8`. Under the
  same devshell: `cargo fmt --all -- --check` and
  `cargo clippy --workspace --all-targets -- -D warnings` exited 0;
  `cargo test --workspace` reported 1525 passed, 0 failed, 168 ignored (summed).
  `make modules` exited 0 and gate reported `"passed": true`,
  `"largest_stack": 1016`, `"ibt_gate_enforced": true`,
  `"unresolved_code_targets": 0`. Restored the generated gate JSON.
  The full `tools/validate_all.sh` hardware-run gate was not run.
- No RM code, kernel code or hardware changed. Next work requires a faithful
  offline recreation of the notifier/PMU bootstrap state and a firmware-side
  cap analysis, not a trial load with guessed ordering or dropped requests.
