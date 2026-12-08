# M7B: GP106 GDDR5 MCLK SEQ — offline evidence and stop point

**No full script was rebuilt from VBIOS + live state.** The stock instruction oracle reproduces the WRITE_REG/poll records in all 21 captures from decoded emitter arguments, not from ROM or MMIO inputs. The capture does not establish that script 14 starts at P8; script 13 has already selected the high-side mux and DRAM timing family. Do not enable a driver path or treat script 14 as a P8→P0 fixture yet.

[D] stock object disassembly, [E] original instructions under Unicorn, [A] static/data-flow analysis, [O] local artifact inspection, [T] stock trace or workload observation, [I] inference or proposal. Addresses below are `.text` offsets in 580.178.04. No new hardware run or module load.

## Stock wire emitters

[T] The union of opcodes over capture 1's 21 scripts is `00 01 0b 13 14 15 16 20 21 22 2e 34`. In particular `02`, `23`, `35`, `41`, `42`, and `43` are not needed to decode these captures. [D] `_nv056244rm` (`0xa47820`, header at `0xa478a6`) writes the opcode from `ecx` and one argument from `edx`; `_nv056245rm` (`0xa47920`, header at `0xa479b7`) writes the opcode from `r8d`, then `edx`, then `ecx`. The count includes the header. Firmware semantics are only inferred when they do not follow from the host callers.

| Op | Emitter and host-derived argument semantics |
|---|---|
| `00`, `01`, `15` | [D] `_nv056263rm` (`0xa49830`) takes `(script, reg, mask, expected, timeout)`. At `0xa49855–0xa49887` it emits `00(expected)` if invalid or changed and caches it at `script+0x58` (`+0x5c` valid). At `0xa49890–0xa498bb` it does likewise for `01(reg)` at `+0x60` (`+0x64` valid). The tail call at `0xa498ea` always emits `15(mask, timeout × 1000)`; neither the register nor the expected value is inline in `15`. `0x01` and `0x02` at these call sites are also passed as **cache invalidation flags**, not both as opcodes. `_nv016028rm` (`0xa45a10`) implements those flags. `_nv020668rm` sets mask and expected to the same lock-bit value at `0x226308–0x226319`. |
| `0b`, `22` | [D][A] `_nv056264rm` (`0xa49540`) emits the register with flag 1 (invalidates expected-value state). `_nv056260rm` (`0xa49750`) emits an unsigned byte slot, choosing `22` when the third input byte is zero and `23` otherwise. It checks slot capacity and script flags before append. `_nv056234rm` at `0xa49a10–0xa49a2c` and `_nv056239rm` at `0xa49a90–0xa49aac` allocate result slots and emit the register/slot pairs for the display register banks. These call sites support interpreting `0b`/`22` together as register read/result capture. |
| `13`, `2e` | [D] `_nv056270rm` (`0xa49470`) passes argument through for `13`; `_nv056267rm` (`0xa49490`) emits `13` after multiplying by 1000. `_nv020814rm` passes a literal 300 to `_nv056270rm` at `0x22ff65`. `_nv056269rm` (`0xa494c0`) multiplies by 1000 for `2e`. [I] These are timing operations; the multiplication and matching literals do not independently establish each firmware timer's unit or the difference between the two waits. |
| `14` | [D] `_nv056268rm` (`0xa49350`) calls `_nv056280rm` to validate the selector, failing into the script error latch. `0xa493c4–0xa493f4` encodes `low16(selector) \| (arg & 1) << 16`, then a bound of either 500000000 or 45500000 selected by an object byte at `+0x90e`. `_nv056276rm` at `0xa48a63` passes selector `0x200` and flag `1` on the observed prepare form. [I] This is part of guard setup; the exact PMU-side operation is not proven. |
| `16` | [D] `_nv056265rm` (`0xa494f0`) emits a single **zero argument**; total count 2, not a header-only record. Called by the MCLK phase wrapper at `0x2245aa` before marking the script ready. |
| `20`, `34` | [D][A] `_nv056266rm` (`0xa49510`) emits `(unsigned flag byte, 0)`. `_nv056261rm` (`0xa49670`) checks the same slot/capacity conditions as `_nv056260rm` and emits slot opcode `34`/`35` based on the third input byte. Prepare `_nv056276rm` at `0xa48ae5/0xa48af2` emits `34` then `20(1,0)`; release `_nv056274rm` at `0xa48e36/0xa48e5d` emits `20(0,0)` then `34`. The uses establish guard bracketing and result slot linkage, not the exact firmware interlock implementation. |
| `21` | [D][E] `_nv056272rm` (`0xa49560`) emits little-endian address/value pairs, merging when the preceding opcode is `21` and its count is at most `0xfd` before append (`0xa495c4–0xa495cd`). Important for poll encoding: at `0xa495e9–0xa495f8` it sets **both** cached operands (`expected=value`, `reg=address`) after a write. A WRITE_REG followed by a poll is not equivalent to a fresh poll-only stream. |

[E] Existing `mclk_seq_oracle.py --check` passes: GP102/GP106 clock-slot bindings, WRITE_REG coalescing, and synthetic REFMPLL mux modes. In a separate synthetic test of `_nv056263rm`, independently varying register, value and mask over three calls gave exact `00`, `01`, and `15` encoding and a three-count increment at `script+0x70`. The synthetic builder needed zeroed descriptor storage at `script+0x30` for `_nv016028rm`'s flag-4 bookkeeping, not a stub of that function. [E/T] For all 21 scripts I filtered to `00/01/15/21`, used the decoded arguments (tracking both cached operands across writes) to call the original two emitters, preserved write-list boundaries when skipping other opcodes, and compared the resulting bytes against the corresponding capture projection. **21/21 projections match, 89 poll calls.** Simply filtering to poll records and ignoring intervening writes matches only 16/21; in the others a write changed the cached address. This is a wire test, not a script-construction oracle. No complete capture is reproduced.

## Classifying the episodes

[T] In every episode there are **three** posts before the user observation/workload and **two** later posts, plus the single extra CUDA post. Number the groups by their positions excluding the extra CUDA post:

| Family | Capture ordinals | Evidence and provisional identity |
|---|---|---|
| First | 1, 6, 11, 17 | [T] 0x288 or 0x2d8, three polls, no DRAMPLL coefficient write. [I] Early low-side setup, not an observed return from the CUDA clock. |
| Second | 2, 7, 12, 18 | [T] 0x2c4, three polls; not byte-identical across inits, and distinct from the final family even though the lengths coincide. [I] Second low-side setup; precise reason unknown. |
| Third | 3, 8, 13, 19 | [T] 0x488–0x498, eight polls; selects the high-side mux and changes DRAM state to the same timing/MRS family later used by 14. Even the no-CUDA SMI episodes report P0 and 4006 MHz memory before their final two posts. [I] This family, not 14, is the candidate initial low→high transition. No proof of the initial clock's P-state label. |
| Extra CUDA | 14 only | [T] 0x31c, five polls; stock readback before 14 has the high-side mux, the high-side MRS value and the DRAMPLL control enabled. 14 modifies the REFMPLL and DRAMPLL coefficients and retains the high-side timing family. CUDA reports 4004 MHz and 152.504 GB/s in this capture; the earlier 152.7 GB/s figure belongs to the prior baseline. [I] Treat 14 as a CUDA-associated high-side retune unless the upstream requested/measured states prove otherwise. |
| Fourth | 4, 9, 15, 20 | [T] 0x404 and all four byte-identical. 15 follows 14 and switches to the low-side mux and low-side MRS/timing family; the readback before 16 sees that low-side state. [I] Strong return-to-low candidate, shared with the non-CUDA cases, not yet proven to be P0→P8 (no measured post-return frequency). |
| Fifth | 5, 10, 16, 21 | [T] 0x2c4 and all four byte-identical; starts and finishes in the low-side mux/MRS family. [I] Low-side follow-up; don't replace the return transition with this script. |

[T][A] To check attribution, compare the last script writes and the host reads **inside the CUDA episode** around each post, not the next `nvidia-smi` episode (which repeats the init). In particular track the `0x1373f4` mux, `0x132000/04` DRAMPLL and `0x9a0200` mode word across 13→14→15→16. Family 3 need not write the DRAMPLL coefficient when it is already set; ordinal 13 omits that write while some other copies of family 3 include it. This agrees with `_nv020830rm`'s old/new comparison and cautions against interpreting an absent coefficient write as an unused PLL. The exact requested state and measured source/target frequencies are still open.

## ROM and source-state gap

[O] The trace-run ROM dump is a byte-for-byte prefix of the 247808-byte PROM image, but only 131072 bytes long. The translated P-state, memory clock and timing tables lie outside that prefix. Use the full PROM for the builder fixture; don't treat the two dumps as independent confirmation of the high-offset tables. [D][A] `_nv020830rm` uses three already-computed coefficient fields (see M7A), not raw memory-clock row bytes. `_nv012781rm` takes a mode and a saved mux word, not a P-state. Also `_nv020821rm` at `0x223d93–0x223df7` walks an active partition mask and reads selector `0x974` through `ClockManager+0x6d0`, checking low result bits; `_nv040627rm` at `0x725dcc–0x725df2` confirms the per-partition `0x900974 + (i << 14)` addressing on its diagnostic path. Neither call site proves the training/poll emission path on its own.

[A] Still missing: trace-backed selection of the populated domain-5 object and phase-6 branch; ROM P+0x04/P+0x08/M getter/strap/row/subrow mapping into the live ClockManager fields; source lookup for the target PLL coefficients, timing words, refresh and MR masks, and training parameters; and separation of target bytes from saved input bits. Host MMIO trace provides some pre-state, but not the RM allocations, virtual dispatch trail, or internal fields derived before the capture window. No mandatory REA MCP interface was exposed in this worker; this report uses the supplied disassembly and existing Unicorn tooling for partial analysis, not a replacement for the required full REA development gate.

[I] Next offline discriminator: build strict ROM-read and MMIO-read hooks with separate result/transport stubs, stop on a missing read or unmodelled direct write, and run `_nv020825rm` through finalization on **both** family 3 and the CUDA retune. Record target request plus measured source state with each fixture. For the reverse, start from the high-side snapshot immediately before family 4 and verify family 5 separately. Use the scripts only for byte comparison. A Rust pure builder should accept parsed ROM and a typed source snapshot plus partition mask, target, and guard context, write into caller-owned scratch, and publish neither length nor output on failure. Only once the stock algorithm is proven should a Rust board test accept local ROM and captured `.bin` paths plus the pre-state fixture; synthetic tests should vary strap/row, effective partition count, cached poll state, unchanged PLL, and insufficient buffer capacity.

## Follow-up: stock ROM parsers and GP106 phase selection

[E] `tools/gp106/mclk_rom_oracle.py` executes the 580 BIT dispatcher `_nv037435rm`, actual GP106 OBJVBIOS and fuse binders, memory-topology/strap readers, and clock, timing and training readers. It needs `NV_RS_580_BINARY`, `NV_RS_GP106_VBIOS` (full PROM) and `NV_RS_GP106_TRACE` (capture-1 `mmiotrace.txt`), and runs with `nix develop ./reports/gp106/devshell -c python3 tools/gp106/mclk_rom_oracle.py`. The input adapter exposes stable **host reads** only and fails on unprovided MMIO. It does not open the captured scripts. Fixtures narrow the BIT dispatch to the real M and P descriptors, use M6B1's expansion translation and an admitted image, and leave virtual fuse overrides disabled. This is not a full RM object startup.

| ROM source | 580 consumer and result |
|---|---|
| `P+0x00` | [D/E] OBJVBIOS `+0x3b4`, `_nv060069rm` (`0x25c370`) -> `0x2a955`. The four nominal P-state frequency queries below come from M6B1; this run covers the getter, not full P-state parsing or a captured request. |
| `P+0x04`, Memory Clock | [D/E] OBJVBIOS `+0x3f4`, `_nv060038rm` (`0x25cc70`) -> `0x2acc8`. `_nv013082rm` (`0x279720`) reads v1.1 header with 11 clock rows and 6 subrows per row. `_nv000234rm` (`0x27aa00`) parses the row and uses `_nv013081rm` (`0x278e60`) for a strap-resolved subrow. At `0x278f84–0x278fb0` the row stride is entry size plus subrow size times subrow count; the parser adds the runtime-selected subrow to the row's subrow base. On topology 0, stock `_nv000234rm` accepts rows 0–5 and returns `0xffff` for 6–10. |
| `P+0x08`, Memory Timing | [D/E] OBJVBIOS `+0x3f0`, `_nv060042rm` (`0x25cc20`) -> `0x2b00a`. `_nv000234rm` calls `_nv000298rm` at `0x27ae65` for a non-`0xff` timing index. `_nv000298rm` forms the v2.0 row position at `0x2791c0–0x2791e0` and writes the parsed timing block into the same output (`+0x64..+0x98` at `0x2791f0–0x27924d`, excluding any later optional fields). [E] Hooking the actual timing-read call site shows that accepted clock rows 0–5 reference timing rows 0–5 respectively. All 12 physical timing rows can be parsed independently. |
| `M`, memory map and strap | [O/D/E] The M v2 descriptor is **25 bytes**; the P descriptor data starts immediately after it. The last three apparent M-token dwords in M7A §2 are therefore P fields, not part of M. `_nv037435rm` at `0x261c20–0x261c6c` fills OBJVBIOS `+0x3cc` (strap-subrow bound), `+0x3d0` (fallback strap mapping), `+0x3dc` (memory configuration), and the M-table pointer block. GM/GP HAL differences matter: GP106 binds `_nv060177rm` (`0x2bdfe0`), and `_nv000354rm(...,5,0,0)` derives strap 0 from `0x10ebb0 & 0x1f` on the board host reads. `_nv030402rm` and the real fuse HAL derive FBP mask `0x7` from captured `0x2243c` and `0x21c14`. `_nv000299rm` (`0x279900`, map getter at `0x27998f`) parses the M pointer at OBJVBIOS `+0x3e0` and yields topology count 1, index 0 at MemorySystem `+0x8a80/+0x8a84`. `_nv000237rm` (`0x266b90`) calls `_nv000180rm` to populate memory config records at `+0x89b0` and returns the topology's strap-subrow index; if that parser fails, it can read `OBJVBIOS+0x3d0` indexed by raw strap instead. |
| `M`, training | [D/E] `_nv000269rm` (`0x27b590`) uses getters `_nv060041rm`/`_nv060040rm` (`0x25d170`/`0x25d1c0`, OBJVBIOS `+0x3e4/+0x3e8`) for the training table pair, calls `_nv000237rm` at `0x27b614`, and returns 1150000 on the supplied board PROM/strap selection. `_nv045419rm` can store that result at MemorySystem `+0x16c0` and set `+0x8aa8/+0x8aac` to `2/1` at `0x4f1a63–0x4f1a7c`. The parser output is not proof this lifecycle branch was taken at a given post. |

[D/A] `_nv045883rm` stores combined `0xe0`-byte rows at `MemorySystem+0x43a0`, in banks of 16 per topology (`0x472de0–0x472e42`) and performs later postprocessing. `_nv045096rm` (`0x4f7550`) finds the first threshold greater than `requested_khz - 1000` or returns the last row in the bank. `_nv020087rm` uses the requested kHz at `request+0x14` in this lookup (`0x22bad5–0x22bae7`); e.g. it turns row `+0x0a` bits 6/7 into clock request flags, and reads row `+0xc4/+0xc8` (`0x22baff–0x22bb25`). `_nv045732rm` also looks up the row and performs memory-controller programming, rather than passing ROM bytes directly into a SEQ write. [E] Calling the actual lookup on the parser's pre-postprocessing bank selects clock/timing rows `0/0`, `1/1`, `5/5`, `5/5` for 405000, 810000, 3802000, 4004000 kHz, respectively. The two high points sharing a timing row is consistent with the earlier capture attribution but cannot identify which kHz request caused a given script.

[D/E] GP106 `MemorySystem+0x888` binds `_nv045288rm` (`0x4944e0`, via `_nv045287rm` and `_nv045286rm`). Running it on the captured FBPA type read and `_nv045275rm` (`0x47bb70`) on the real M configuration gives `MemorySystem+0x4384 = 8`. `_nv020825rm` tests that value against `0x51c100` at `0x224490`, so **the ordinary GP106 phase-6 branch is `ClockManager+0x258` → `_nv020814rm`, not `+0x250` → `_nv020817rm`**. This does not prove that every captured post came from ordinary phase 6: `_nv020825rm` tests a separate software configuration field at `0x224261–0x22426d` before that branch and can emit a different sequence at `0x2244c0`.

[A] **Stop before an end-to-end script call.** The trace has host register state but no per-post domain-5 RM request or ClockManager snapshots. The specific unqualified inputs are: (1) the two descriptors passed by `_nv020819rm` to `_nv020825rm` at `0x2362ba–0x2362bd`, including the requested domain/source/flag words (`+0x00/+0x04/+0x10/+0x13`), and the second descriptor's optional `+0x80` parent (`_nv020814rm` at `0x22d950`); (2) the resolved ClockManager subobject returned by `_nv029329rm(ClockManager+0x800,0x100)` and its runtime `+0x63c/+0x640` flags (entry reads at `0x224265`, `0x22d7eb` and `0x231c60`), which are not ROM row fields; (3) the pre-post MemorySystem training state `+0x8aa8/+0x8aac`, not just the ROM training-parser result (`_nv020814rm` branches on `+0x8aa8` at `0x22d8fb`). In addition, the computed target PLL descriptor used by `_nv020853rm` and `_nv020830rm` needs a qualified call of the upstream clock solvers; table bounds and MMIO describe the regime and current coefficients, but do not supply the target descriptor for 13, 14 or 15. Those internal fields are not directly recorded by mmiotrace and their exact producers/snapshots have not been reconstructed here. Do not initialize them to zero, infer them from the output, or claim that the nominal 4004 MHz query above is the missing descriptor. To close this gap offline, reach `_nv020819rm` through the real request-preparation and phase transitions under Unicorn, or supply an independently obtained stock software snapshot; only then compare emitted bytes to each capture. Neither switch direction was run in Unicorn and no Rust builder or ignored board test was added.

## Round 3: construct ClockManager and initialize training in 580

- [D/E] The oracle now calls `_nv006448rm` (`0xb42f50`) on GP106 HAL `0x20`, using the harness's cast adapter for the two real selector owners. Stock allocates/zeros the `0x1ec8` object, runs `_nv005674rm` and the three HAL binders, builds its base objects, and applies `_nv005774rm`. The oracle attaches the returned object to `GPU+0x2058` and calls the bound EngState-derived `+0xd8` initializer (`_nv020141rm`, `0x1cbd80`). Its `_nv020553rm` → `_nv020552rm` → `_nv020551rm` path allocates the real `+0x800` keyed subobject list, including entry `0x100`. On the no-registry-override fixture and captured `0x1078` host read, the stock lookup `_nv029329rm` returns entry `0x100` with `+0x63c=0`, `+0x640=0x20`. These are **initial** values, not a per-post snapshot: `_nv020551rm` has registry-driven alternatives, and `_nv021128rm` (`0x221105–0x221111`) can subsequently change the flags.
- [D/E] The same oracle constructs the real GP106 OBJBUS through `_nv006625rm` (`0xb2d750`), supplies trace-backed reads for `_nv020176rm` (the `0x137f20/24/28` group) and the OBJBUS fuse path, and enters the original pre-load `_nv021153rm` (`0x1877d0`). **It reaches but does not execute** `_nv052999rm` at `_nv019963rm:0x193261`: stock wants the event dispatcher at `GPU+0x4118` to register `_nv012582rm`, not an MMIO value that could be copied from mmiotrace. No successful registration, callback, or status is fabricated. A separate direct-load diagnostic through `_nv003461rm` → `_nv021154rm` hit the earlier missing prerequisite at `_nv020626rm:0x1cd2b6` (`ClockManager+0x1670`, allocated by `_nv019811rm` during pre-load at `0x18786f`), confirming that skipping pre-load is not a valid way to recover the domain object. `GPU+0x1f48` also needs a real OBJSEQ owner for script allocation during load (`0x186518–0x1865d8`).
- [D/E] The training setup call is in MemorySystem initialization (`_nv045895rm:0x4812c2` → `_nv045419rm`), not a direct call at every `_nv020814rm` entry. With the constructed ClockManager, real ROM parser, trace-backed strap/type and no override, stock sets `(MemorySystem+0x8aa8, +0x8aac)=(2,1)` and caches the result at `+0x16c0`; running the setup call again leaves that pair intact. The direct switch-time decision is separate: `_nv020814rm` calls `_nv045447rm` **only** on state 2 (`0x22d8fb–0x22d905` → `0x230450–0x230466`), rereads the state, and later has an independent `state != 1` test before the MemorySystem `+0x650` callback at `0x22f3b9–0x22f3e0`. `_nv014107rm` (`0x4f1c70`) writes state 3 after its successful type-8 host programming loop (`0x4f1f97`). The observed later polls alone cannot distinguish the one-time setup from the switch-time callback.
- [T/A] In CUDA there is a direct host burst to the broadcast `0x9a0918/1c/20/24/68/6c` training data/select registers **before post 11**, not between posts 11 and 16. The four data addresses have 96 writes apiece and the two select addresses 304 apiece across the CUDA episode, all before 11. `_nv014107rm` uses these selectors in its host programming loop at `0x4f1d6f–0x4f1f81`; the trace is consistent with the training data being programmed early, not reloaded at post 14. Attribution of every write and exact pre-14 training state is still unverified; the trace does not contain snapshots of `+0x8aa8/+0x8aac`. The high-side register evidence preceding 14 from round 1 still holds; treating 14 as the first **CUDA-workload** post does not establish a P8 source.

[A] **Remaining boundary:** no event dispatcher/OBJSEQ initialization, populated domain-5 request/parent descriptor, or per-post training/clock snapshot was reached in this run. The first actionable dependency is the callback dispatcher and event registration at `0x193261`, then the rest of `_nv021153rm`/`_nv021154rm` before tracing the request preparation. This is a missing emulator dependency, not proof that the data are irrecoverable without firmware emulation. Any later dependency on actual PMU completion/results needs its own trace-backed reconstruction; this probe did not reach such a read. `_nv020814rm` was not run with a qualified descriptor; no full capture matched and no Rust builder or ignored board test was added.

## Proposed opt-in M7 path (not implemented)

- [I] Default off, only GP106/GDDR5 with a matched ROM/strap/topology and a verified signed PMU session. Reuse the GP106 `gp107_pmu::Session`'s transport and surface ownership. The existing GV100 SEQ example in `src/nvidia/kernel/pmu_bringup.rs` is a transport precedent, **not** the GP106 wire template. [D/T] For GP106 confirm the existing FBQ path sends the `0x20`-byte selector-0 SEQ request with unit 0x02, command type 1, little-endian script length at `+0x18`, and `+0x1c = 0x38`; stage the script at `+0x206f60`, synchronize before the doorbell, and verify result ownership and reads at `+0x207660` against `_nv016035rm` and `_nv016027rm`. Serialize against other users of the staging area and session teardown. Distinguish RPC acceptance, matching completion/status, and successful memory-clock readback.
- [I] Require a measured, known source state, thermal/voltage guards, no active display and GPU-wide exclusion against new memory work; prove the stock quiesce/flush/interlock order before sending anything. Keep voltage at the necessary floor through both clock moves and readback. Initially perform one qualified up/down pair only, not adaptive cycling.
- [I] Before the doorbell, stop without changing the existing memory state if admission/build/staging fails. After posting, classify a timeout or unknown execution point as indeterminate; latch failure, block work, preserve voltage and diagnostics, and do not replay, reset, or blindly send a reverse script. Reverse only from a known verified state with a separately byte-verified reverse builder and a readback check. Script completion or host-side cleanup alone does not certify DRAM integrity.
- [I] In a separately approved VFIO-guest run after the project gate: record pre/post measured MCLK (not requested clocks), SEQ length/digest, transport/PMU status, training or readback errors, and reverse result. Compare verified GPU memory copies and workload digests, including after reverse. Target 4004000 kHz and `kernel_copy` near 152.7 GB/s against the same stock workload; verify the low clock and integrity before teardown. Stop at the first discrepancy and return to REA.

Verification in this worker was offline: stock emitter probes and trace/ROM comparisons; the existing `gp106_translated_pstates_and_0x10_vpstate_header` test (1 passed), `cargo clippy -p nv-rs-core --lib -- -D warnings`, and `cargo fmt --all -- --check` all ran in `./reports/gp106/devshell`. No `nv_rs_core` change, ignored board test, full builder parity, kernel build, gate run, or live validation.

## Round 4: end-to-end `_nv021141rm` -> `_nv020814rm` execution and remaining byte-exact gaps

- [D/E] Closed the Round 3 pre-load/load blockers in `tools/gp106/mclk_switch_oracle.py`:
  1. Event dispatcher at `GPU+0x4118`: `_nv031220rm` (`0x5d7b83`) constructs it via `_nv006750rm(GPU+0x4118, GPU, 0, GPU)` (`0xc02b90`), with `portMemAlloc` (`_nv015312rm`, `0xaf8240`) backed by the harness heap.
  2. `MemorySystem` (`_nv045288rm`, `_nv045275rm`, `_nv045883rm` at `0x472d30`, `_nv045419rm`) must be initialized **before** `ClockManager` `StatePreLoad` (`_nv021153rm`); otherwise `_nv020173rm` (`0x23dbd0`) reads `DRAM type == 0` from `_nv045098rm` and clears bit `0x20` (`MCLK`) from `ClockManager+0x14a0`.
  3. Full VBIOS BIT table (including token `C` for PLL info, not only `M`/`P`), `_nv030597rm` -> `_nv020545rm` (`0x224900`, setting `ClockManager+0x1488 = 27_000_000` Hz XTAL), and `_nv020549rm` (`0x2237d0`, setting `ClockManager+0x1300 = 0xfa00` = `64000` ns settle timeout) are required so `_nv019852rm` solves `REFMPLL` and `DRAMPLL` and `_nv020668rm` emits `0xfa00` poll timeouts.
  4. `ClockManager+0x138` (`_nv020155rm`, `0x1d6a00`), `_nv021153rm` (`0x1877d0`), `OBJSEQ` (`GPU+0x1f48` with `+0x11c=0x2000`, `+0x120=0x100`, `+0x124=0x200`, `+0x108=_nv056234rm`, `+0x110=_nv056239rm`), and `_nv021154rm` (`0x186500`) all return `0` (`NV_OK`).
- [E/T] Executing `_nv021141rm` (`0x1d8300`) -> `_nv021140rm` -> `_nv021134rm` -> `_nv020828rm` -> `_nv020819rm` -> `_nv020825rm` -> `_nv020814rm` -> `_nv056274rm` -> `_nv056265rm` -> `_nv056258rm` sequentially with trace-backed registers (`t <= 34.539951` then `t <= 36.272545`) identifies the two CUDA transitions:
  - **Capture 13** (`seq-13-cuda-34.539951.bin`, `0x488` B, 56 records) corresponds to **`4004000` kHz** (P0, `REFMPLL` `0x00053401`, `DRAMPLL` `N=14`, timing row 5 `0x9a0248..0x9a02a8`), and transitions `MemorySystem+0x8aa8` from `2` to `3` via `_nv014107rm`. Our oracle emits `0x448` B (53 records), matching all PLL, timing, MRS, training, poll, and interlock records except the gaps below.
  - **Capture 14** (`seq-14-cuda-36.272545.bin`, `0x31c` B, 45 records) corresponds to **`3802000` kHz** (CUDA P2, `REFMPLL` `0x00053501`, `DRAMPLL` `0x00010d01` `N=13`) executed **after** capture 13 (`MemorySystem+0x8aa8 == 3`). Our oracle emits `0x300` B (44 records), matching all PLL, MRS, poll, and interlock records except the gaps below.
- [A] **Exact remaining evidence gaps before byte-for-byte parity (no Rust implementation started):**
  1. **Both 13 and 14 — missing `0x14 0x10200 0x2b5f070` at offset `0x0000`:** `_nv056276rm` (`0xa48a20..0xa48a63`) calls `[disp+0x1a8]` (`_nv025885rm`, `ret`) and `[disp+0x2c8]` (`_nv023006rm`, `ret`), leaving `[rbp+0x33]` unpopulated/non-zero because `OBJDISP` (`GPU+0x1f70`) was only HAL-bound, not constructed/initialized.
  2. **Both 13 and 14 — `0x9a065c` value (`0x00000000` vs stock `0x00000022`):** `_nv020814rm` (`0x22f541`) reads `subobject+0x65c`, populated during `StatePreLoad` (`0x22354c`) from `0x9a065c` (which was `0` after `16.218322` in the trace).
  3. **Both 13 and 14 — `0x2e` delay (`0x3e8` vs stock `0x7d0` at `0x22f036`):** `MEMSYS+0x590` (`_nv045015rm`, `0x4bb160`) reads `[MEMSYS+0x8a78]+0x10/+0x14`, which is `0` because `_nv000237rm`/`_nv000180rm` (`MEMSYS+0x89b0` memory config record populator) was not executed.
  4. **Capture 13 only — `0x00d638=0x00006000`, `0x00d604=0x00000001`, `0x2e 0x4e20`, `0x9a0d40=0x0001e020`, `0x100750=0x04000009/0x04000001`:** `0x00d638/0x00d604` come from unconstructed `OBJISOHUB` (`GPU+0x20d8`, stubbed in `_nv029988rm`/`_nv030022rm`); `0x100750` comes from `_nv045800rm` (`0x4f5468`) under `MemorySystem` `StateInit`/`StateLoad` (`_nv045895rm`, blocked on unbound `MEMSYS` HALs); `0x9a0d40` was omitted because `regs[0x9a0d40]` already matched the computed value.
  5. **Harness stubs still present in `mclk_switch_oracle.py`:** `_nv020681rm` (timer delay), `_nv029988rm`/`_nv030022rm` (`OBJISOHUB`), `_nv023865rm`/`_nv023420rm` (`OBJDISP` active-head/VGA-base queries).

Verification in round 4: `tools/gp106/mclk_rom_oracle.py` passed; `tools/gp106/mclk_switch_oracle.py` ran and compared `0x448` B / `0x300` B against `seq-13` (`0x488` B) and `seq-14` (`0x31c` B) (`exact=False`). No `nv_rs_core` changes, no hardware, no commits.

## Round 5: root-cause attribution of all remaining record diffs and harness status

- [A] **Target frequencies remain candidate requests (`4004000` kHz / `3802000` kHz):** Neither frequency is independently established from an upstream P-state/workload snapshot; both are treated as candidate requests until `OBJPERF`/P-state request preparation is reconstructed.
- [D/E] **Exact record-level diff and 580 root cause for every mismatch** (oracle `0x448` B / 53 recs vs `seq-13` `0x488` B / 56 recs; oracle `0x300` B / 44 recs vs `seq-14` `0x31c` B / 45 recs):
  1. **Both 13 & 14 — missing `0x14 0x10200 0x2b5f070` at `0x0000`:** `_nv056276rm` (`0xa48880`, `0xa48b08`, `0xa48a00..0xa48cee`) skips `_nv056268rm(seq, 0x200, 1)` when `[rbp+0x8] == 0` (active heads). Because `_nv023865rm` (`0x34b800`, reading `0x61000c = 0x280` in trace) is stubbed to `0`, `[rbp+0x8]` is `0`; additionally `[disp+0x1ed8]+0x1b0` (`_nv006669rm`, `0x638`-byte object) must populate `[rbp+0x33] == 0`.
  2. **Both 13 & 14 — `0x00d638=0x00006000`, `0x00d604=0x00000001`, `0x2e 0x4e20` (13 only) and `[rbp+0x58]`:** `GPU+0x20d8` is **`OBJVOLT`** (`_nv006646rm` at `0xc883d0`, `0x39a8` B; `_nv029904rm` at `0x9e1700`), not `OBJISOHUB`. Stubbing `_nv029988rm` (`0x9e2510`) to `0x56` and `_nv030022rm` (`0x9e46c0`) to `0` suppresses the voltage transition at `_nv020814rm:0x22de76 -> 0x22ef68` (`0x9e7668` emits `0xd604`/`0xd638`) and forces `[rbp+0x58] = 0` at `0x22fb3b -> 0x230240` instead of `1` (`0x22fc0b`).
  3. **Both 13 & 14 — missing `0x100750=0x04000009/0x04000001`:** `_nv021152rm` (`0x186410`, ClockManager `StateInit`) calls `_nv000235rm(GPU, clock)` (`0x2752b0`) at `0x186450`, setting `MEMSYS+0x8bf8 = 1` and `ClockManager+0x1518 = 0x40`. `MEMSYS+0x8bf8 = 1` enables `_nv045557rm` (`MEMSYS+0x7e0`, `0x4fafa0`) at `0x22e9ee` to emit `0x100750`, and enables `_nv044710rm` (`MEMSYS+0x7e8`, `0x4faf30`, reading uncaptured `0x9a0ed4`) at `0x22ebad` **only** when `[rbp+0x58] == 0` (blocked by stubbing `OBJVOLT` above).
  4. **Both 13 & 14 — `0x9a065c=0x00000000` vs `0x00000022`, and `0x9a0d40=0x0001e020` (13 only):**
     - `0x9a065c` is emitted at `_nv020814rm:0x22ea42` via `MEMSYS+0x648` (`_nv045816rm`, `0x4f1690`), which packs `(sub+0x1cc << 4) | sub+0x1cc` (`0x22` when `sub+0x1cc == 2`).
     - `_nv044293rm` (`0x4f0564`, `0x4f0667`, `0x4f0cc0`) copies `MEMSYS+0x4388 -> sub+0x188`, `row+0x60 -> sub+0x1dc`, and `row+0x50 -> sub+0x1cc`.
     - `0x9a0d40=0x0001e020` (`regs[0x9a0d40] == 0x1e000` at `t=34.535247`) is gated at `0x22e7e2..0x230176` on `sub+0x18f & 0x10` (`MEMSYS+0x4388` bit `0x3c`, set by `_nv045883rm` at `0x472f7c` iff `row+0x60 != 0`) and `sub+0x1dc == 1`.
     - In `_nv000234rm` (`0x27b33a..0x27b357`), `row+0x60` is populated iff `OBJVBIOS+0x2c9 != 0` or `([rbp+0x50] & 1) != 0`; in the current fixture both are `0`, leaving `row+0x50 = 0`, `row+0x60 = 0`, `sub+0x1cc = 0`, `sub+0x1dc = 0`, and `MEMSYS+0x4388` bit `0x3c = 0`.
  5. **Both 13 & 14 — `0x2e 0x3e8` vs `0x2e 0x7d0`:** `MEMSYS+0x590` (`_nv045015rm`, `0x4bb160`) computes `(entry[+0x14] * 1000 + clk - 1) / clk` from `[MEMSYS+0x8a78] + topo * 0x28`, and `_nv020814rm:0x22f036..0x22f04c` adds `1` and multiplies by `1000`. With `entry[+0x14] == 0`, `_nv045015rm` returns `0` -> `0x3e8` instead of `1` -> `0x7d0`.
  6. **14 only — virtual register slots `0x18..0x1b` vs `0xa..0xd`:** `mclk_switch_oracle.py` resets `seq` pointers between `s13` and `s14` without freeing/resetting the `objseq` slot allocator (`_nv056257rm`, `0xa499e0`).
- [E] **Oracle stub & stock call inventory (`tools/gp106/mclk_switch_oracle.py`):**
  - Stock calls executed and returning `0`: `_nv006018rm`, `_nv037435rm`, `_nv005974rm`, `_nv006448rm`, `_nv020141rm`, `_nv006625rm`, `_nv006750rm`, `_nv000299rm`, `_nv045288rm`, `_nv045275rm`, `_nv045883rm`, `_nv045419rm`, `_nv030597rm`, `_nv020549rm`, `_nv020155rm`, `_nv021153rm`, `_nv021154rm`, `_nv021141rm` (twice, candidate requests `4004000` / `3802000` kHz).
  - Active stubs: `_nv015312rm` (heap alloc), `_nv005245rm` (object cast adapter), `_nv020681rm` (delay -> `0`), `_nv029988rm`/`_nv030022rm` (`OBJVOLT` `GPU+0x20d8` -> `0x56`/`0`), `_nv023865rm`/`_nv023420rm` (`OBJDISP` active-head/VGA queries -> `0` / dummy VGA), `_nv053912rm` (register writeback to trace dict).
  - Parity-check mode in `tools/gp106/mclk_switch_oracle.py` now exits nonzero (`1`) whenever `NV_RS_GP106_SEQ13` or `NV_RS_GP106_SEQ14` is supplied and `exact=False`.

Verification in round 5: `tools/gp106/mclk_switch_oracle.py` ran in foreground with `NV_RS_GP106_SEQ13` and `NV_RS_GP106_SEQ14` set, printed `exact=False` for both (`0x448` B vs `0x488` B; `0x300` B vs `0x31c` B), and exited with status `1`. No `nv_rs_core` changes, no hardware, no commits.

## Round 6: stock `OBJSEQ` slot lifecycle (`_nv056251rm`) and `_nv021141rm` return audit

- [D/E] **Stock `OBJSEQ` script & virtual-register slot lifecycle:**
  1. `ClockManager` `StateLoad` (`_nv021154rm:0x1865d8`) calls `_nv056228rm(objseq, clock + 0x1658)` (`0xa48170`), which allocates the `0xd0`-byte `seq` struct, sets `seq+0x68 = 0x100`, `seq+0x38 = 0x600000000`, `seq+0x28 = 0`, and calls `_nv016032rm(objseq, seq)` (`0xa47240` -> `_nv056224rm` `0xa47180`).
  2. `_nv020825rm:0x22442e` calls `_nv056277rm(seq)` -> `_nv056281rm` (`0xa46900`, verifying `seq+0x3c` is `0` or `6`), then `_nv056273rm` (`0xa48360`) sets `seq+0x3c = 1` and calls `_nv056256rm(seq, ..., 10)` (`0xa47470`) to allocate virtual-register slots `0..9` (`seq+0x28` becomes `0xa`). `_nv056234rm` (`0xa499e0`), `_nv056239rm`, `_nv056276rm`, and `_nv056274rm` call `_nv056257rm` (`0xa475f0`, tail-calling `_nv056256rm(..., 1)`), allocating slots `0xa, 0xb, 0xc, 0xd` (`seq+0x28` becomes `0xe`), and `_nv056258rm` (`0xa48590`) closes the script (`seq+0x3c = 2`).
  3. At the end of `_nv020819rm`, `_nv020823rm` (`0x2364b0`) checks `BYTE PTR [objseq+0x118] != 0` (`0x2364cf`) and calls `_nv056275rm(seq, 0x2710)` (`0xa486f0`) -> `_nv056252rm` (`0xa46b80`) -> `_nv016031rm` (`0xa469f0`) to submit to PMU (`seq+0x3c = 5`, `objseq+0x340 = seq`, returning `0x10005`).
  4. Upon PMU completion, `_nv056248rm` (`0xa46d00..0xa46d8d`) or `_nv056223rm` (`0xa468a8..0xa468ed`) calls **`_nv056251rm(GPU, objseq, seq)`** (`0xa46610`), which requires `(seq+0x3c & ~4) == 2` and `objseq+0x340 != seq`, and resets `seq+0x28 = 0`, `seq+0x3c = 0`, `seq+0x40 = buf`, `seq+0x50 = buf`, `seq+0x58/0x60/0x6c/0x70 = 0`.
- [E] **Replay & before/after comparison:** Replaced the manual `seq` field reset in `tools/gp106/mclk_switch_oracle.py` with `assert h.call('_nv056251rm', h.GPU, objseq, seq) == 0`.
  - **Before:** `seq-14` allocated virtual-register slots `0x18, 0x19, 0x1a, 0x1b` (`seq+0x28` continued from `0xe`), `0x300` B (44 recs), `exact=False`.
  - **After:** `seq-14` allocates `0xa, 0xb, 0xc, 0xd`, matching capture 14's slot IDs (`0x300` B, 44 recs, `exact=False`; `seq-13` unchanged at `0x448` B, 53 recs, `exact=False`). Remaining diffs are only the four non-slot gaps documented in Round 5 (`0x14 0x10200`, `0x00d638/0x00d604/0x2e 0x4e20`/`0x100750`/`0x9a0d40`, `0x9a065c`, `0x2e 0x7d0`).
- [E] **`_nv021141rm` and unchecked-call return audit:**
  - Both `_nv021141rm` invocations return **`0x56` (`86`, `NV_ERR_NOT_SUPPORTED`)** (previously discarded by the harness). Tracing all callees shows `_nv020823rm:0x2364cf` fails with `0x56` because `objseq+0x118 == 0` (the manually allocated `objseq` fixture skips `OBJSEQ` `StateInit`/`StateLoad`), propagating `0x56` through `_nv020825rm -> _nv020819rm -> _nv020828rm -> _nv021140rm -> _nv021134rm -> _nv021141rm`.
  - Previously unchecked calls in `tools/gp106/mclk_switch_oracle.py`: `_nv006018rm`, `_nv005974rm`, `_nv045419rm`, `_nv030597rm`, and `_nv020549rm` all return `0`; `_nv045288rm` (`0xe0000000d`), `_nv020155rm` (`0x400429f0`), and `_nv005958rm.._nv005961rm` are void functions whose `rax` is caller/scratch garbage.

Verification in round 6: `tools/gp106/mclk_switch_oracle.py` ran in foreground with `NV_RS_GP106_SEQ13` and `NV_RS_GP106_SEQ14` set, printed `_nv021141rm returns: seq-13=0x56 (86), seq-14=0x56 (86)`, `exact=False` for both (`0x448` B vs `0x488` B; `0x300` B vs `0x31c` B), and exited with status `1`. Uncommitted; no `nv_rs_core` changes, no hardware.

## Round 7: real `OBJSEQ` construction (`_nv006690rm`) and `_nv016035rm` PMU transport boundary

- [D/E] **Stock `OBJSEQ` construction & `objseq+0x118` admission:**
  - `OBJSEQ` (`GPU+0x1f48`) is constructed by `_nv006690rm` (`0xc9b560`, `0x350` bytes), which calls `_nv006012rm` (`0xc9b380`, binding `+0x108 = _nv056234rm` and `+0x110 = _nv056239rm`) and `_nv005841rm` (`0xc9b4b0`). For GP106 (`CHIP+0x10 == 0x20`), `_nv005841rm:0xc9b4f0..0xc9b513` sets **`objseq+0x118 = 1`** and **`objseq+0x119 = 1`** without any override.
  - `OBJSEQ` `ConstructLocked`/`StateInit`/`StateLoad` vtable entries (`_nv008842rm` at `vt8+0xd8`, `_nv008848rm` at `vt0+0x100`, `_nv008849rm` at `vt0+0x108`) all return `0`. `_nv056226rm` (`0xa46210`) zeroes `objseq+0x11c/+0x120/+0x124`; because `OBJPMU` (`GPU+0x2120`) is absent in this fixture, `+0x11c = 0x2000`, `+0x120 = 0x100`, `+0x124 = 0x200` remain supplied as PMU-capability constants.
- [E] **Transport boundary & preparation vs submission:**
  - With `objseq+0x118 == 1`, `_nv021141rm(seq-13)` completes script preparation (`_nv056258rm` -> `0x448` B, 53 recs, `exact=False`) and enters `_nv020823rm` (`0x2364b0`) -> `_nv056275rm` (`0xa486f0`) -> `_nv056252rm` (`0xa46b80`) -> `_nv016031rm` (`0xa469f0`) -> **`_nv016035rm`** (`0xa45a70`, PMU SEQ submission).
  - Unhooked, `_nv016035rm:0xa45a95` faults (`UC_ERR_READ_UNMAPPED`) reading `OBJPMU+0xf68` because `GPU+0x2120 == 0x0`. With the emulator-boundary stop hook at `_nv016035rm`: `caller=0xa46a51` (`_nv016031rm`), `GPU+0x2120=0x0`, `seq+0x3c=4` (`SUBMITTING`), `objseq+0x340=seq` (`0x4007ad80`), `objseq+0x260=0`.
  - `seq-14` is not run because `seq-13` has not completed PMU submission (no faked completion).

Verification in round 7: `tools/gp106/mclk_switch_oracle.py` ran in foreground with `NV_RS_GP106_SEQ13` and `NV_RS_GP106_SEQ14` set, stopped at `_nv016035rm` (`caller=0xa46a51`, `GPU+0x2120=0x0`, `seq+0x3c=4`), reported `seq-13` `0x448` B (`exact=False`) and `seq-14` not run (`exact=False`), and exited with status `1`. Uncommitted; no `nv_rs_core` changes, no hardware.

### Round 8: Stock `OBJDISP` Construction & Active-Head Derivation (Uncommitted)

Replaced the manual `OBJDISP` allocation (`disp = allocate(0x4000)`, manual `_nv005958rm.._nv005961rm` HAL binding) and display interlock stubs (`_nv023865rm`, `_nv023420rm`) in `tools/gp106/mclk_switch_oracle.py` with stock 580 initializers and trace-backed MMIO aperture state (`t <= 34.539951`):
- **580 `OBJDISP` / `OBJKERNEL_DISPLAY` init path**:
  - `GPU+0x1d30` (`IoAperture` source) + `GPU+0x915=1` / `GPU+0x2c8` (`_nv020596rm`) + `_nv049612rm` (32-bit BAR0 register readback from `regs`) + `SYSTEM+0x210` (`OBJOS` for `_nv023747rm`) + `_nv031521rm` (`intrRegisterEngine` no-op since `OBJINTR` is absent) + `_nv003100rm` cast -> `0` in `_nv005245rm`.
  - `_nv006549rm(GPU+0x1f58, GPU, 1)` + `_nv040082rm(GPU, kdisp, 0)` constructs `OBJKERNEL_DISPLAY` (`kdisp`).
  - `_nv006634rm(GPU+0x1f70, GPU, 1)` + `_nv022921rm(GPU, disp)` constructs `OBJDISP` (`disp`) -> `_nv022924rm` (`_nv006535rm` -> `disp+0x3d38` `IoAperture`), `_nv030825rm` (reads `0x610018 = 0x2080000`, binds GP106 `OBJDISP` HALs `_nv023865rm` at `+0x1f8` and `_nv023208rm` at `+0xd98`), `_nv023747rm` (`numHeads=4`, `numVga=3`), and `_nv022970rm` (creates `OBJHEAD[0..3]`, `OBJVGA[0..2]`, and `disp+0x1ed8` via `_nv006669rm`).
- **Trace-backed display guard/active-head behavior**:
  - In `mmiotrace.txt` (`t <= 34.539951`), `0x61000c = 0x280` and `0x616308 = 0x0` (`0x616b08`, `0x617308`, `0x617b08` unread/absent).
  - Running unmodified `_nv023865rm(0)` returns `0`, unmodified `_nv023208rm` returns `active_mask = 0x0`, and unmodified `_nv023420rm` indexes real `OBJHEAD` objects.
  - Because `active_mask == 0` under the trace-backed fixture, `_nv056276rm` (`0xa487a0`) skips the `0x14 0x10200 0x2b5f070` guard (`0xa48b08 -> 0xa48a87`). However, the absent display guard remains **unresolved**: `0x616b08`, `0x617308`, and `0x617b08` (heads 1–3) are unread/absent in `mmiotrace.txt`, which is not proof of a zero active mask on stock.
- **Transport stop label**: renamed `call_ret` to `emulator_stop_ret=0x0 (stop artifact)` in `tools/gp106/mclk_switch_oracle.py`.

Verification in round 8: `tools/gp106/mclk_switch_oracle.py` ran in foreground with `NV_RS_580_BINARY`, `NV_RS_GP106_VBIOS`, `NV_RS_GP106_TRACE`, `NV_RS_GP106_SEQ13`, and `NV_RS_GP106_SEQ14` set; stopped at `_nv016035rm` (`caller=0xa46a51 (_nv016031rm)`, `GPU+0x2120=0x0`, `seq+0x3c=4`, `objseq+0x340=0x4007ad80`, `objseq+0x260=0`, `emulator_stop_ret=0x0 (stop artifact)`), reported `seq-13: got 0x448 B (53 recs) vs ref 0x488 B (56 recs), exact=False` and `seq-14: not run (blocked at _nv016035rm transport boundary for seq-13), exact=False`, and exited with status `1`. Uncommitted; no `nv_rs_core` changes, no hardware.

### Round 9: Stock `MEMSYS+0x8a78` `entry+0x14` Delay Derivation (Uncommitted)

Derived `MEMSYS+0x8a78` `entry+0x10/+0x14/+0x18/+0x1c` from stock 580 initializers and trace-backed FBPA registers instead of leaving the `0x28`-byte topology entry zeroed after `_nv000299rm`:
- **Stock 580 derivation path (`_nv044233rm` at `0x484a90`)**:
  - `MEMSYS+0x8d8` (`_nv044233rm`, called from `_nv045885rm` at `0x480fd2`) loops over `MEMSYS+0x8a80` topologies and populates each `entry` (`MEMSYS+0x8a78 + idx * 0x28`) via `_nv044206rm` (`0x4b9040`), `_nv044205rm` (`0x4b92a0`), and `_nv045559rm` (`0x484ae0..0x484b47`).
  - `_nv044206rm` reads FBPA register `+0x254` via `MEMSYS+0x6d0` (`_nv045584rm` -> `0x9a0254`) and `_nv045028rm` (`subp=2` -> `0x984254`). In `mmiotrace.txt` (`t <= 34.539951`), `regs[0x984254] = 0x30190a`, yielding `entry+0x14 = ((0x30190a << 2) & 0x100) | ((0x30190a >> 8) & 0xff) = 0x19` (`25`) and `entry+0x10 = (0x30190a >> 16) | ((0x30190a << 9) & 0x10000) = 0x30` (`48`).
  - `_nv044205rm` reads `0x9842fc` (`regs[0x9842fc] = 0x0`) -> `entry+0x18 = 0`, and `_nv045559rm` returns `0x10` -> `entry+0x1c = 0x10`.
  - `_nv044233rm` itself is not invoked directly because it also gates on `GPU+0x1ea0` (`OBJTHERM`) and calls `MEMSYS+0x8b8` (`_nv044235rm`); calling `_nv044206rm`/`_nv044205rm`/`_nv045559rm` directly in `tools/gp106/mclk_switch_oracle.py` executes the exact `0x484ae0..0x484b47` population without stubbing `OBJTHERM` or `_nv044235rm`.
- **Before/after comparison on `seq-13`**:
  - **Before (`entry+0x14 == 0`)**: `_nv045015rm` (`0x4bb160`) returned `0`, so `_nv020814rm` emitted `0x2e 0x3e8` at the fourth `0x2e` delay record (`seq-13` `0x448` B, 53 recs, `exact=False`).
  - **After (`entry+0x14 == 25`)**: `_nv045015rm` returns `1`, so `_nv020814rm` emits `0x2e 0x7d0` (matching capture 13's `0x2e 0x7d0` delay). Total size remains `0x448` B (53 recs) vs ref `0x488` B (56 recs), `exact=False`, due to the unresolved display guard (`0x14 0x10200 0x2b5f070`) and `OBJVOLT`/`MEMSYS` row-delay items (`0x00d638`/`0x00d604`/`0x2e 0x4e20`/`0x100750`/`0x9a0d40`, `0x9a065c`).

Verification in round 9: `tools/gp106/mclk_switch_oracle.py` ran in foreground with `NV_RS_580_BINARY`, `NV_RS_GP106_VBIOS`, `NV_RS_GP106_TRACE`, `NV_RS_GP106_SEQ13`, and `NV_RS_GP106_SEQ14` set; stopped at `_nv016035rm` (`caller=0xa46a51 (_nv016031rm)`, `GPU+0x2120=0x0`, `seq+0x3c=4`, `objseq+0x340=0x4007adc0`, `objseq+0x260=0`, `emulator_stop_ret=0x0 (stop artifact)`), reported `seq-13: got 0x448 B (53 recs) vs ref 0x488 B (56 recs), exact=False` and `seq-14: not run (blocked at _nv016035rm transport boundary for seq-13), exact=False`, and exited with status `1`. Uncommitted; no `nv_rs_core` changes, no hardware.

### Round 10: `OBJVBIOS+0x2c9` Producer (`_nv005846rm`) & `0x9a0d40=0x1e020` Derivation (Uncommitted)

Traced the producers of `OBJVBIOS+0x2c9` and the `_nv000234rm` flag governing `row+0x60`:
- **Legitimate `OBJVBIOS+0x2c9` producers and `_nv000234rm` gating**:
  - In `_nv000234rm` (`0x27b33a..0x27b357`), `row+0x60` is set to `1` (when `row+0x0a & 0x40 != 0`; row 5 has `0xdf`) or `2` iff `OBJVBIOS+0x2c9 != 0` or `(VBIOS_MemClock_Header[0x18] & 1) != 0` (local `[rbp+0x50]` populated by `0x27971c`, not a caller stack argument; `_nv045883rm` at `0x472e04` passes only 4 args).
  - `_nv005846rm` (`0xb46c50`, called by `OBJVBIOS` constructor `_nv006698rm` at `0xb475c2`) sets `OBJVBIOS+0x2c8 = 1` (`0xb46ce3`) and `OBJVBIOS+0x2c9 = 1` (`0xb46f80..0xb46f8e -> 0xb46d20`, testing `0xf9f8ffef` bit `0` for chip `0x20`, GP106). `prepare_full_bios` in `tools/gp106/mclk_switch_oracle.py` previously called only `_nv006018rm` (HAL binder) without `_nv005846rm`.
  - (The other `0x2c9` write at `0x2b8da9` in `_nv060036rm` targets an MXM info struct `rdx+0x2c9` when `GPU+0x98b != 0` and BIT token `'x'` is present, not desktop `OBJVBIOS`.)
- **Reproducing `row+0x60 = 1` and comparing `0x9a0d40` / `0x9a065c` before vs after**:
  - Added `h.call('_nv005846rm', bios, h.CHIP, h.RM)` in `prepare_full_bios` and per-record operand logging (`seq-13 key operands`) in `tools/gp106/mclk_switch_oracle.py`.
  - **Before (`OBJVBIOS+0x2c9 == 0`, `row 5 +0x60 == 0`)**: `s13` was `0x448` B (53 recs), `fbpa=['0x9a065c=0x0']` (`0x9a0d40` absent).
  - **After (`OBJVBIOS+0x2c9 == 1`, `row 5 +0x60 == 1`)**: `s13` is `0x450` B (53 recs), `fbpa=['0x9a0d40=0x1e020', '0x9a065c=0x0']` — matching capture 13's `0x9a0d40=0x1e020` write (`delays_0x2e=['0x3e8', '0x3e8', '0x3e8', '0x7d0', '0x3e8', '0x3e8', '0x3e8', '0x3e8']`). `0x9a065c` remains `0x0` vs capture 13's `0x22`, and `0x14 0x10200 0x2b5f070` / `OBJVOLT` (`0x00d638`/`0x00d604`/`0x2e 0x4e20`/`0x100750`) remain unresolved.

Verification in round 10: `tools/gp106/mclk_switch_oracle.py` ran in foreground with `NV_RS_580_BINARY`, `NV_RS_GP106_VBIOS`, `NV_RS_GP106_TRACE`, `NV_RS_GP106_SEQ13`, and `NV_RS_GP106_SEQ14` set; stopped at `_nv016035rm` (`caller=0xa46a51 (_nv016031rm)`, `GPU+0x2120=0x0`, `seq+0x3c=4`, `objseq+0x340=0x4007adc0`, `objseq+0x260=0`, `emulator_stop_ret=0x0 (stop artifact)`), printed `seq-13 key operands: fbpa=['0x9a0d40=0x1e020', '0x9a065c=0x0'], delays_0x2e=['0x3e8', '0x3e8', '0x3e8', '0x7d0', '0x3e8', '0x3e8', '0x3e8', '0x3e8']`, reported `seq-13: got 0x450 B (53 recs) vs ref 0x488 B (56 recs), exact=False` and `seq-14: not run (blocked at _nv016035rm transport boundary for seq-13), exact=False`, and exited with status `1`. `git diff --check` exited `0`. Uncommitted; no `nv_rs_core` changes, no hardware.

### Round 11: `row+0x50` / `subobject+0x1cc` Producer (`MEMSYS+0x6b0` -> `_nv045445rm`) & `0x9a065c=0x22` Derivation (Uncommitted)

Derived the legitimate stock producer of `MEMSYS+0x43a0` `row+0x50`, `subobject+0x1cc`, and `0x9a065c=0x22`:
- **Stock `row+0x50` -> `subobject+0x1cc` -> `0x9a065c` chain**:
  - `MEMSYS` `StateLoad` (`_nv045885rm:0x480fa1..0x480fbf`) checks `MEMSYS+0x8cf1 != 0` and invokes `MEMSYS+0x6b0` (`_nv045446rm` at `0x4fb450`, `rdx = [MEMSYS+0x8ac8]`).
  - `_nv045446rm` verifies `MEMSYS+0x4384` (`8` or `0x10`), `ClockManager+0x1498/+0x14a0 & 0x20`, `MEMSYS+0x8cd2 != 0`, and `MEMSYS+0x8cf1 != 0`, and tail-calls `_nv045445rm` (`0x4f5660`) at `0x4fb601`.
  - `_nv045445rm` reads `0x9a065c` bits `[7:4]` (`0` initially), queries `ClockManager+0x198` (`_nv021004rm` -> `405000` kHz), looks up the active row via `_nv045096rm`, caches `row+0x54` (`0xc539`) in slot `0`, and iterates over `MEMSYS+0x4394` (`6`) rows (`lea rbx, [r12+0x43f4]`, stride `0xe0`, `row+0x54`). For each distinct `row+0x54` key, it allocates slot `0`, `1`, or `2` (`0xc539` -> `0` for row 0; `0x79d7` -> `1` for row 1; `0x7ccc` -> `2` for rows 2–5), calls `_nv045816rm` (`MEMSYS+0x648`) and `_nv000303rm` (`0x26aef0`) on new slot allocations, and writes `row+0x50` via `mov BYTE PTR [rbx-0x4], r8b` at `0x4f5858` (matching `mmiotrace.txt` `0x9a065c` writes `0x10`, `0x20`, `0x0` at `t=31.392234..31.392749`), before restoring `0x9a065c` to slot `0`.
  - `_nv044293rm` (`0x4f0cc0..0x4f0cc5`) copies `row 5 +0x50` (`2`) to `[subobject+0x120+0xac]` (`subobject+0x1cc`), and `_nv020814rm` (`0x22ea31..0x22ea42`) passes `subobject+0x1cc == 2` to `_nv045816rm` (`MEMSYS+0x648`, `r9d = 1`), emitting `0x9a065c=0x22`.
- **Before/after comparison on `seq-13`**:
  - Added `assert h.call(h.q(h.MEMSYS + 0x6b0), h.GPU, h.MEMSYS, h.q(h.MEMSYS + 0x8ac8)) == 0` in `tools/gp106/mclk_switch_oracle.py`.
  - **Before (`MEMSYS+0x6b0` not called, `row 5 +0x50 == 0`, `subobject+0x1cc == 0`)**: `s13` `0x450` B (53 recs), `fbpa=['0x9a0d40=0x1e020', '0x9a065c=0x0']`, `exact=False`.
  - **After (`MEMSYS+0x6b0` called, `row 5 +0x50 == 2`, `subobject+0x1cc == 2`)**: `s13` `0x450` B (53 recs), `fbpa=['0x9a0d40=0x1e020', '0x9a065c=0x22']` (matching capture 13's `0x9a065c=0x22` write; `delays_0x2e=['0x3e8', '0x3e8', '0x3e8', '0x7d0', '0x3e8', '0x3e8', '0x3e8', '0x3e8']`), `exact=False`.
  - **Remaining blockers**: `0x14 0x10200 0x2b5f070` display guard, `OBJVOLT` (`0x00d638`/`0x00d604`/`0x2e 0x4e20`/`0x100750`), and the `_nv016035rm` PMU transport boundary (which also blocks `seq-14`).

Verification in round 11: `tools/gp106/mclk_switch_oracle.py` ran in foreground with `NV_RS_580_BINARY`, `NV_RS_GP106_VBIOS`, `NV_RS_GP106_TRACE`, `NV_RS_GP106_SEQ13`, and `NV_RS_GP106_SEQ14` set; stopped at `_nv016035rm` (`caller=0xa46a51 (_nv016031rm)`, `GPU+0x2120=0x0`, `seq+0x3c=4`, `objseq+0x340=0x4007adc0`, `objseq+0x260=0`, `emulator_stop_ret=0x0 (stop artifact)`), printed `seq-13 key operands: fbpa=['0x9a0d40=0x1e020', '0x9a065c=0x22'], delays_0x2e=['0x3e8', '0x3e8', '0x3e8', '0x7d0', '0x3e8', '0x3e8', '0x3e8', '0x3e8']`, reported `seq-13: got 0x450 B (53 recs) vs ref 0x488 B (56 recs), exact=False` and `seq-14: not run (blocked at _nv016035rm transport boundary for seq-13), exact=False`, and exited with status `1`. `git diff --check` exited `0`. Uncommitted; no `nv_rs_core` changes, no hardware.


### Round 12: Stock `OBJGPIO` / `OBJVOLT` Construction & DCB GPIO 4.1 Derivation (`0xd638=0x6000`, `0xd604=0x1`, `0x2e 0x4e20`) (Uncommitted)

Derived the legitimate stock GP106 `OBJGPIO`/`OBJVOLT` construction and DCB GPIO 4.1 calibration path, and removed both `_nv029988rm` and `_nv030022rm` stubs from `tools/gp106/mclk_switch_oracle.py`:
- **Stock `OBJGPIO` (`GPU+0x20d0`) + `OBJVOLT` (`GPU+0x20d8`) construction & DCB GPIO 4.1 population**:
  - `OBJGPIO` is constructed by `_nv006252rm` (`0xb44ea0`, `0xb58` B); `OBJVOLT` is constructed by `_nv006646rm` (`0xc883d0`, `0x39a8` B) -> `_nv003367rm` (`0xc881f0`) -> `_nv005823rm` (`0xc88120`, setting `volt+0x31c=1` for chip `0x20`), binding GP106 HALs `volt+0x268 = _nv029979rm` (`0x9e9240`), `volt+0x270 = _nv029986rm` (`0x9e93e0`), `volt+0x278 = _nv029972rm` (`0x9e7740`), and `volt+0x2e0 = _nv030001rm` (`0xc88100`).
  - `_nv029904rm` (`0x9e1700`, `OBJVOLT` `ConstructLocked`) initializes `volt+0x360`, `volt+0x75c`, `volt+0x399c=1`, `volt+0x330=1`, and `volt+0x25dc=32`.
  - Because GP106's BIT lacks token `0x6e` (`'n'`), `_nv059940rm` (`0x25b740`) normally fetches the DCB pointer via `gpio+0x100` (`_nv021800rm` `0x255bd0` -> `bios+0x514 = 0x5401`) and sets `bios+0x510 = gpio+0x17c = 0x41` via `_nv000055rm` (`0x24e560`) (`_nv059940rm` itself is not called directly because `_nv060181rm` and `_nv000059rm -> _nv036784rm` touch unconstructed thermal/backlight objects).
  - With `bios+0x510 = 0x41` and `_nv003109rm -> h.GPU` in `cast`, `_nv060106rm(GPU, bios, 0)` (`0x25e760`) -> `_nv059910rm` (`0x2b6ab0`, `0x41` branch at `0x2b6d50`) -> `_nv059995rm` (`0x2b6940`) parses the VBIOS DCB GPIO 4.1 table at `0x4c14` (32 entries, stride 5) and populates `volt+0x360` / `volt+0x75c` via `_nv030006rm` (`0x9e1aa0`). Entry `[8]` (`pin=8`, `vbios_func=0x18`) maps to `rm_func=0x19` (`0xd630`), and entry `[10]` (`pin=10`, `vbios_func=0x2e`, `0x8a2e00001f`) maps to `rm_func=0x3f` (`0xd638`). `_nv029995rm(volt)` (`0x9e7750`, `StateInit`) returns `0x0`.
- **Voltage request & operand behavior in `_nv020814rm` (`t <= 34.539951` MMIO `regs[0xd604]=0x0`, `regs[0xd630]=0x7000`, `regs[0xd638]=0x7000`)**:
  - `_nv029988rm` (`0x9e2510`) -> `_nv029986rm` (`0x9e93e0`) returns `0` with `reg=0xd604`, `and_mask=0xfffffffe`, `or_mask=0x1`, setting `[rbp+0xbc] = 0x1` (`0x22ef68`).
  - `_nv030022rm(volt, 0x19)` returns `1`; `_nv029982rm(volt, 0x19)` -> `_nv029979rm` yields `0xd630` (`0x7000` unchanged, skipped at `0x22fbc2`), and sets `[rbp+0x58] = 1` (`0x22fc0b`) and `[rbp+0x8c] = [clock+0x1518]` (`0x14` -> `0x2e 0x4e20` at `0x22efa6`).
  - `_nv030022rm(volt, 0x3f)` (`0x22ffbc`) returns `1`; `_nv029982rm(volt, 0x3f)` -> `_nv029979rm` yields `0xd638`, transforming `0x7000` -> `0x6000` (`0xd638=0x6000`, then `0xd604=0x1` at `0x22fc27`).
- **Before/after comparison on `seq-13`**:
  - **Before (`_nv029988rm -> 0x56`, `_nv030022rm -> 0` stubs)**: `s13` `0x450` B (53 recs), `volt=[]`, `fbpa=['0x9a0d40=0x1e020', '0x9a065c=0x22']`, `delays_0x2e=['0x3e8', '0x3e8', '0x3e8', '0x7d0', '0x3e8', '0x3e8', '0x3e8', '0x3e8']`, `exact=False`.
  - **After (real `OBJGPIO`/`OBJVOLT`, no voltage stubs)**: `s13` `0x46c` B (55 recs), `volt=['0xd638=0x6000', '0xd604=0x1']`, `fbpa=['0x9a0d40=0x1e020', '0x9a065c=0x22']`, `delays_0x2e=['0x4e20', '0x3e8', '0x3e8', '0x3e8', '0x7d0', '0x3e8', '0x3e8', '0x3e8', '0x3e8']`, `exact=False`.
  - **Remaining blockers**: `0x14 0x10200 0x2b5f070` display guard (12 B, 1 rec), `0x100750=0x04000009/0x04000001` (`MEMSYS+0x8bf8`, 16 B merged in `0x21`), and the `_nv016035rm` PMU transport boundary (which also blocks `seq-14`).

Verification in round 12: `tools/gp106/mclk_switch_oracle.py` ran in foreground with `NV_RS_580_BINARY`, `NV_RS_GP106_VBIOS`, `NV_RS_GP106_TRACE`, `NV_RS_GP106_SEQ13`, and `NV_RS_GP106_SEQ14` set; stopped at `_nv016035rm` (`caller=0xa46a51 (_nv016031rm)`, `GPU+0x2120=0x0`, `seq+0x3c=4`, `objseq+0x340=0x4007adc0`, `objseq+0x260=0`, `emulator_stop_ret=0x0 (stop artifact)`), printed `seq-13 key operands: volt=['0xd638=0x6000', '0xd604=0x1'], fbpa=['0x9a0d40=0x1e020', '0x9a065c=0x22'], delays_0x2e=['0x4e20', '0x3e8', '0x3e8', '0x3e8', '0x7d0', '0x3e8', '0x3e8', '0x3e8', '0x3e8']`, reported `seq-13: got 0x46c B (55 recs) vs ref 0x488 B (56 recs), exact=False` and `seq-14: not run (blocked at _nv016035rm transport boundary for seq-13), exact=False`, and exited with status `1`. `git diff --check` exited `0`. Uncommitted; no `nv_rs_core` changes, no hardware.


### Round 13: Stock `MEMSYS+0x8bf8` Producer (`_nv021152rm` -> `_nv000235rm` -> `_nv000297rm`) & `0x100750` Writes (Uncommitted)

Derived the legitimate stock producer of `MEMSYS+0x8bf8`, `clock+0x1518`, `clock+0x1ea8`, and the `0x100750=0x4000009`/`0x4000001` writes:
- **`_nv021152rm` preconditions and `_nv000235rm` / `_nv000297rm` derivation**:
  - `ClockManager StateInit` (`_nv021152rm` at `0x186410`) first checks `_nv054113rm` (`0x171d0`, `rmDeviceGpuLocksIsOwner` reading `.bss+0x224` and `_nv049648rm`), returning `0x2f` (`NV_ERR_INVALID_LOCK_STATE`) when RM locks are not acquired; immediately afterward (`0x186443..0x186462`), it zeroes `clock+0x1518`, calls `_nv000235rm(GPU, clock)` (`0x2752b0`), and calls `[clock+0x138]` (`_nv020155rm`).
  - `_nv000235rm` calls `_nv000297rm(GPU, bios, out, 0)` (`0x27a880` -> `_nv013082rm` at `0x27971c` on VBIOS Memory Clock Table v1.1 header `P+0x04`). On the GP106 PROM, `_nv000297rm` returns `0x0` with `out+0x18 = 0x6` and `out+0x1c = 0x40`. Because `(0x6 & 0x2) != 0` and `(0x6 & 0x4) != 0`, `_nv000235rm` sets `clock+0x1ea8 = 1`, `MEMSYS+0x8bf8 = 1`, and `clock+0x1518 = 0x40`.
  - In `tools/gp106/mclk_switch_oracle.py`, `_nv021152rm` itself is skipped at `_nv054113rm` (RM GPU lock state not initialized), and `clock+0x1518 = 0` + `_nv000235rm(GPU, clock)` are invoked directly before `[clock+0x138]` (`_nv020155rm`).
- **Branch behavior and `0x100750` operands in `_nv020814rm` (`t <= 34.539951` `regs[0x100750] = 0x4000001`)**:
  - `MEMSYS+0x8bf8 == 1` enables `MEMSYS+0x7e0` (`_nv045557rm` at `0x4fafa0`) at `_nv020814rm:0x22e9ee`, which reads `regs[0x100750]` (`0x4000001`) and emits `0x100750 = (val | 0x8) = 0x4000009` followed by `0x100750 = (val & ~0x8) = 0x4000001` (merged into the `op=0x21` write list).
  - `MEMSYS+0x7e8` (`_nv044710rm` at `0x4faf30`, reading uncaptured `0x9a0ed4`) at `0x22ebad` is skipped because `[rbp+0x58] == 1` (set at `0x22fc0b` by the Round 12 `OBJVOLT` `0x19` path).
- **Before/after comparison on `seq-13`**:
  - **Before (`_nv000235rm` not called, `MEMSYS+0x8bf8 == 0`)**: `s13` `0x46c` B (55 recs), `memsys=[]`, `volt=['0xd638=0x6000', '0xd604=0x1']`, `fbpa=['0x9a0d40=0x1e020', '0x9a065c=0x22']`, `delays_0x2e=['0x4e20', '0x3e8', '0x3e8', '0x3e8', '0x7d0', '0x3e8', '0x3e8', '0x3e8', '0x3e8']`, `exact=False`.
  - **After (`_nv000235rm` called, `MEMSYS+0x8bf8 == 1`)**: `s13` `0x47c` B (55 recs), `memsys=['0x100750=0x4000009', '0x100750=0x4000001']` (matching capture 13's `0x100750` operands), `volt=['0xd638=0x6000', '0xd604=0x1']`, `fbpa=['0x9a0d40=0x1e020', '0x9a065c=0x22']`, `delays_0x2e=['0x4e20', '0x3e8', '0x3e8', '0x3e8', '0x7d0', '0x3e8', '0x3e8', '0x3e8', '0x3e8']`, `exact=False`.
  - **Remaining blockers**: only the `0x14 0x10200 0x2b5f070` display guard (12 B, 1 rec) in `seq-13`, plus the `_nv016035rm` PMU transport boundary (which also blocks `seq-14`).

Verification in round 13: `tools/gp106/mclk_switch_oracle.py` ran in foreground with `NV_RS_580_BINARY`, `NV_RS_GP106_VBIOS`, `NV_RS_GP106_TRACE`, `NV_RS_GP106_SEQ13`, and `NV_RS_GP106_SEQ14` set; stopped at `_nv016035rm` (`caller=0xa46a51 (_nv016031rm)`, `GPU+0x2120=0x0`, `seq+0x3c=4`, `objseq+0x340=0x4007adc0`, `objseq+0x260=0`, `emulator_stop_ret=0x0 (stop artifact)`), printed `seq-13 key operands: volt=['0xd638=0x6000', '0xd604=0x1'], memsys=['0x100750=0x4000009', '0x100750=0x4000001'], fbpa=['0x9a0d40=0x1e020', '0x9a065c=0x22'], delays_0x2e=['0x4e20', '0x3e8', '0x3e8', '0x3e8', '0x7d0', '0x3e8', '0x3e8', '0x3e8', '0x3e8']`, reported `seq-13: got 0x47c B (55 recs) vs ref 0x488 B (56 recs), exact=False` and `seq-14: not run (blocked at _nv016035rm transport boundary for seq-13), exact=False`, and exited with status `1`. `git diff --check` exited `0`. Uncommitted; no `nv_rs_core` changes, no hardware.


### Round 14: Exact `seq-13` Byte Comparison & `OBJDISP` Guard Eligibility / Missing Snapshot (Uncommitted)

Established that the 12-byte display guard is the sole remaining byte difference in `seq-13` and traced the exact stock guard eligibility and missing display software snapshot:
- **Exact record/byte comparison (`s13` vs `seq-13`)**:
  - `s13` (`0x47c` B, 55 records) is **byte-for-byte identical** to `ref[0x0c:]` (`seq-13-cuda-34.539951.bin` bytes `0x0c..0x488`: `got == ref[12:]: True`).
  - The sole difference is `ref[:0x0c]` (`140003000002010070f0b502`, decoded `op=0x14 cnt=3 args=['0x10200', '0x2b5f070']`).
- **Stock guard eligibility (`_nv056276rm` at `0xa487a0`) & `mmiotrace.txt` corroboration**:
  - `_nv056276rm` emits `0x14 0x10200 0x2b5f070` at `0xa48a63` iff `OBJDISP` (`GPU+0x1f70`) is enabled (`[disp+0x190a] == 0`), `_nv023208rm` (`disp+0xd98`, `0x359d70`) returns `activeCount > 0` (`[rbp+0x8] > 0` at `0xa48b08`), caller flag `0x10` is set with `[rbp+0x1f] == 0` (`0xa48b2c..0xa48b9b`), and `[disp+0x1ed8]+0x1a8` (`_nv038799rm`, `0x386bf0`) / `+0x2c8` (`_nv038796rm`, `0x3856f0`) leave `[rbp+0x33] == 0` (`0xa48a49`).
  - In `mmiotrace.txt` (`34.535554..34.535958`, 4 ms before `seq-13` at `34.539951`), stock 580 reads `0x61000c = 0x280` four times (`34.535554..34.535784`), reads `0x616308 = 0x0` twice (`34.535880..34.535888`, `_nv024342rm` at `0xa488d2`/`0xa4896d` for **Head 0** only; Heads 1–3 `0x616b08`/`0x617308`/`0x617b08` are unread), reads `0x62c03c = 0x0` (`34.535896`), and executes `0x625260`/`0x62525c`/`0x62522c=0xe0000000`/`0x625a2c=0x0`/`0x62622c=0x0`/`0x626a2c=0x0`/`0x625008=0x0 -> 0x2` (`34.535904..34.535958`, `_nv038799rm` / `_nv039047rm`). This corroborates `headActive[0] == 1` (`activeCount == 1`) in the live stock run.
- **Exact missing software snapshot**:
  - In our offline oracle, `_nv023865rm` (`0x34b800`, `disp+0x1f8`) reads `0x61000c = 0x280` but checks `disp+0x19d8` subobject `0xf` (`sub_f+0x60 == 0`, never populated because `OBJDISP` `StateInit`/`StateLoad` and display-channel `RmAlloc`/`_nv057600rm` at `0x3364b0` were not run), returning `0`.
  - `_nv024194rm` (`0x3687d0`, `disp+0xd90`) also gates on `[disp+0x10d8]` (`r14 + head*0x178 + 0x120/0x124`) and `_nv023303rm` (`0x2e4730`, `disp+0x2b24/+0x2b28`), which are unpopulated software display-channel/mode snapshots not directly recorded in `mmiotrace.txt`.
  - Neither `sub_f+0x60` nor `[disp+0x10d8]` is forced; `mclk_switch_oracle.py` continues to stop at `_nv016035rm` without fabricating completion.

Verification in round 14: `tools/gp106/mclk_switch_oracle.py` ran in foreground with `NV_RS_580_BINARY`, `NV_RS_GP106_VBIOS`, `NV_RS_GP106_TRACE`, `NV_RS_GP106_SEQ13`, and `NV_RS_GP106_SEQ14` set; stopped at `_nv016035rm` (`caller=0xa46a51 (_nv016031rm)`, `GPU+0x2120=0x0`, `seq+0x3c=4`, `objseq+0x340=0x4007adc0`, `objseq+0x260=0`, `emulator_stop_ret=0x0 (stop artifact)`), reported `seq-13: got 0x47c B (55 recs) vs ref 0x488 B (56 recs), exact=False` (`got == ref[12:]: True` verified separately) and `seq-14: not run (blocked at _nv016035rm transport boundary for seq-13), exact=False`, and exited with status `1`. `git diff --check` exited `0`. Uncommitted; no `nv_rs_core` changes, no hardware.


### Round 15: Capture-14 Isolation Feasibility & State Carry-Over Contract (Uncommitted)

Evaluated whether `seq-14` (`3802000` kHz, `t = 36.272545`) can be built in an isolated pre-submission fixture without pretending `seq-13` PMU completed or forcing missing software fields:
- **MMIO & ROM/Clock/Voltage inputs**: `mmiotrace.txt` (`34.54 < t <= 36.272545`) independently supplies all post-13 hardware registers (`0x132024=0x53401`, `0x132030=0x10000004`, `0x132034=0x9381000`, `0x1373f0=0x2`, `0x1373f4=0x12`, `0x137390=0x3030003`, `0x9a0200=0x28f1000`, `0x9a065c=0x22`, `0x9a0d40=0x1e020`, `0xd604=0x0`, `0xd638=0x2000`, `0x100750=0x4000001`). With `regs[0xd638]=0x2000`, `OBJVOLT` naturally leaves `0xd638` unchanged and omits `0xd638`/`0xd604`/`0x2e 0x4e20` just as in `seq-14`.
- **State carry-over contract across `seq-13 -> seq-14`**:
  1. **Script ownership (`objseq` / `seq`)**: In an isolated fresh fixture, `seq+0x3c=0`, `seq+0x28=0`, `objseq+0x340=0` allocates slots `0xa..0xd` identically to post-`_nv056251rm` release; in a sequential session, `seq-14` remains blocked on PMU completion + `_nv056251rm` release of `seq-13`.
  2. **Training state (`MEMSYS+0x8aa8`) — blocking carry-over**: On an isolated fresh fixture, `_nv045419rm` sets `MEMSYS+0x8aa8 = 2`. Running `_nv021141rm(3802000)` with `MEMSYS+0x8aa8 == 2` and `regs(t <= 36.272545)` emits an extra `0x70`-byte initial-training block (`0x9a0294=0x25278299`, `0x9a0910/14=0xa4010000`, three `0x90x974` polls, `0x2e 0x3e8`, `0x9a0294=0x29278299`), yielding **`0x380` B** vs `ref14` `0x31c` B (`got == ref14[12:]: False`). `MEMSYS+0x8aa8 == 3` is a pure software carry-over from `seq-13`'s `_nv045447rm` -> `_nv014107rm` execution and has no independent MMIO/ROM producer in `34.54..36.272545`.
  3. **Display software snapshot (`OBJDISP`)**: Same missing snapshot as `seq-13` (`sub_f+0x60`, `[disp+0x10d8]`, `disp+0x2b24/+0x2b28`), omitting the `0x14 0x10200 0x2b5f070` guard (`12 B`).
- **Decision**: Because `MEMSYS+0x8aa8 == 3` cannot be independently sourced without either completing `seq-13` or forcing a software field, no isolated `seq-14` fixture is added to `tools/gp106/mclk_switch_oracle.py`; `seq-14` remains `not run` behind the `_nv016035rm` PMU transport boundary.

Verification in round 15: `tools/gp106/mclk_switch_oracle.py` ran in foreground with `NV_RS_580_BINARY`, `NV_RS_GP106_VBIOS`, `NV_RS_GP106_TRACE`, `NV_RS_GP106_SEQ13`, and `NV_RS_GP106_SEQ14` set; stopped at `_nv016035rm` (`caller=0xa46a51 (_nv016031rm)`, `GPU+0x2120=0x0`, `seq+0x3c=4`, `objseq+0x340=0x4007adc0`, `objseq+0x260=0`, `emulator_stop_ret=0x0 (stop artifact)`), reported `seq-13: got 0x47c B (55 recs) vs ref 0x488 B (56 recs), exact=False` and `seq-14: not run (blocked at _nv016035rm transport boundary for seq-13), exact=False`, and exited with status `1`. `git diff --check` exited `0`. Uncommitted; no `nv_rs_core` changes, no hardware.


### Round 16: Reconciling Round 6 vs Round 15 on `MEMSYS+0x8aa8` & Pre-Submission Host Producer Instrumentation (Uncommitted)

Reconciled Round 6 (host write to `MEMSYS+0x8aa8` before PMU submission) with Round 15 (which used a fresh isolated fixture skipping `seq-13` and therefore treated `MEMSYS+0x8aa8 == 3` as unavailable without PMU completion):
- **Instrumented real host producer in `tools/gp106/mclk_switch_oracle.py`**:
  - **Entry snapshot** (before `_nv021141rm(seq-13)`): `MEMSYS+0x8aa8=2, +0x8aac=1, +0x8cd6=0, +0x16c0=1150000, +0x16c4=7, seq+0x3c=0, seq+0x28=0, objseq+0x340=0x0 (seq=0x4007adc0), objseq+0x260=0`.
  - **Host producer trace** during `_nv021141rm(seq-13)`: `_nv020814rm:0x23045f` -> `_nv045447rm` (`MEMSYS+0x8aa8=2, +0x8aac=1`, sets `MEMSYS+0x8cd6=1` at `0x4f26a0`) -> `_nv045447rm:0x4f2742` -> `_nv014107rm` (`MEMSYS+0x8aa8=2, +0x8aac=1`) executes `480` `_nv053912rm` register writes, then executes `0x4f1f97` (`mov DWORD PTR [r14+0x8aa8], 0x3`, `MEMSYS+0x8aa8_before=2`) on the host **before** `_nv056258rm` closes the script and **before** `_nv016035rm` is reached.
  - **Stop snapshot** (at pre-submission `_nv016035rm` boundary): `MEMSYS+0x8aa8=3, +0x8aac=1, +0x8cd6=1, +0x16c0=1150000, +0x16c4=7, seq+0x3c=4, seq+0x28=14, objseq+0x340=0x4007adc0 (seq=0x4007adc0), objseq+0x260=0`.
- **What this proves vs what remains blocked**:
  - **Proved**: `MEMSYS+0x8aa8 == 3` and `MEMSYS+0x8cd6 == 1` are pre-submission host-side state produced by `seq-13`'s `_nv045447rm -> _nv014107rm` path; they do **not** require PMU completion of `seq-13`. Round 15 observed `MEMSYS+0x8aa8 == 2` only because it ran a fresh isolated fixture that omitted `seq-13`.
  - **Still blocked on PMU response & script ownership**: At the `_nv016035rm` stop, `seq+0x3c=4` (`SUBMITTING`) and `objseq+0x340=seq`. Stock `_nv020825rm -> _nv056277rm -> _nv056281rm` (`0xa46900`) requires `seq+0x3c` to be `0` or `6`. Legitimate release requires PMU completion of `seq-13` (`_nv056248rm`/`_nv056223rm` -> `_nv056251rm`). Calling `_nv056251rm` directly without PMU completion hits the `(seq+0x3c & ~4) != 2` assert at `0xa467b0` (and only clears `objseq+0x340`/`seq+0x3c` in the emulator because asserts are non-halting).
  - **Still blocked on subsequent trace-backed state & stock display state**: Between `t=34.539951` and `t=36.272545`, `mmiotrace.txt` records `4596` BAR0 reads and `12006` BAR0 writes (`733` unique registers) from live post-13 execution that never occurred on the unexecuted PMU; additionally, `seq-14` (`0x31c` B) requires the same unpopulated `OBJDISP` software snapshot (`sub_f+0x60`, `[disp+0x10d8]`, `disp+0x2b24/+0x2b28`) for its `12`-byte `0x14 0x10200 0x2b5f070` guard.
- **Decision**: No separate `seq-14` pre-submission diagnostic is added (doing so would require faking script release past `0xa467b0` or faking script ownership); `seq-14` remains `not run` behind the `_nv016035rm` transport boundary and the two-reference check continues to exit `1` (`exact=False`).

Verification in round 16: `tools/gp106/mclk_switch_oracle.py` ran in foreground with `NV_RS_580_BINARY`, `NV_RS_GP106_VBIOS`, `NV_RS_GP106_TRACE`, `NV_RS_GP106_SEQ13`, and `NV_RS_GP106_SEQ14` set; printed `Entry training state (before _nv021141rm seq-13): MEMSYS+0x8aa8=2, +0x8aac=1, +0x8cd6=0, +0x16c0=1150000, +0x16c4=7, seq+0x3c=0, seq+0x28=0, objseq+0x340=0x0 (seq=0x4007adc0), objseq+0x260=0`, `Host training producer trace: _nv045447rm=['caller=0x23045f (_nv020814rm), MEMSYS+0x8aa8=2, +0x8aac=1'], _nv014107rm=['caller=0x4f2742 (_nv045447rm), MEMSYS+0x8aa8=2, +0x8aac=1'], state3_store=['pc=0x4f1f97, MEMSYS+0x8aa8_before=2, +0x8aac=1, reg_writes=480']`, `Stop training state (at _nv016035rm boundary): MEMSYS+0x8aa8=3, +0x8aac=1, +0x8cd6=1, +0x16c0=1150000, +0x16c4=7, seq+0x3c=4, seq+0x28=14, objseq+0x340=0x4007adc0 (seq=0x4007adc0), objseq+0x260=0`, `_nv056251rm(seq-13) without PMU completion: ret=0x0, assert_0xa467b0_hits=['0xa467b0']; seq-14 not run`, reported `seq-13: got 0x47c B (55 recs) vs ref 0x488 B (56 recs), exact=False` and `seq-14: not run (blocked at _nv016035rm transport boundary for seq-13), exact=False`, and exited with status `1`. `git diff --check` exited `0`. Uncommitted; no `nv_rs_core` changes, no hardware.


### Round 17: Capture-13 PMU Post/Reply Trace Mapping & Completion/Ownership Boundary (Uncommitted)

Mapped the stock capture-13 FBQ/MSGQ trace events (`mmiotrace.txt`, `t = 34.539951..34.587891`, super-surface base `0x701000a000`) to 580's `_nv016031rm` -> `_nv016035rm` -> `_nv016027rm` -> `_nv056248rm` -> `_nv056251rm` state machine (`report-only`; no completion injected, no ownership forced):
- **1. Observed post (`34.539951 [cuda]`, `tools/gp106/fbq_decode.py`)**:
  - `W 0x10a4a0 = 0x7` (`Q0` `head=7`, `elem=6` at `ss+0x3200`).
  - Command header (`ss+0x3208..0x3213`): `02 0c 01 1a 00 01 00 00 14 00 00 00` (`unit=0x02`, `size=0x0c`, `ctrl=0x01`, `seq=0x1a=26`, `offset=0x14`).
  - Request payload (`ss+0x3214..0x3233`, `0x20` B): `cmdType=1`, `unitId=2`, `payload+0x04 = 0x1b` (`STATUS_PRESET`), `payload+0x18 = 0x488` (script length), `payload+0x1c = 0x38`.
  - **What this proves**: Only that RM posted `seq=0x1a` (`0x488` B) to `Q0` `elem=6`.
- **2. Observed matching reply (`34.587042..34.587891`)**:
  - `34.587042..34.587161`: `R 0x10a4c8 = 0xc` (`MSGQ_HEAD`), `R 0x10a4cc = 0xb` (`MSGQ_TAIL`) -> slot `11` (`ss+0x104c0..0x104f8`).
  - `34.587192..34.587379`: RM reads `64` B (`8 x R8`) from `ss+0x104c0..0x104f8`: `ss+0x104c0 = 0x00040f000000180f` (`unit=0x0f`, `size=0x18`, `[5..7]=[0x0f, 0x04]` reply frame), `ss+0x104c8 = 0x8b27005b00140000`, `ss+0x104d0 = 0x0000011a3dfd0e40` (byte `0x14 = 0x1a` matching posted `seq=0x1a`; byte `0x15 = 0x01` with `flags & 2 == 0`, selecting full `0x20`-byte payload readback).
  - `34.587440`: `W 0x10a4cc = 0xc` (RM advances `MSGQ_TAIL`, consuming slot `11`).
  - `34.587472..34.587552`: RM reads the updated `0x20`-byte command payload at `ss+0x3214..0x322c`: `msg+0x00..+0x07 = 0x0000000600000201` (`msg+0x04` changed `0x1b -> 0x6`), `msg+0x08..+0x0f = 0x02b8d4a000000000` (`msg+0x0c = 0x02b8d4a0`), `msg+0x10..+0x17 = 0x0000010001200000` (`msg+0x14 = 0x100`), `msg+0x18..+0x1f = 0x0000003800000488` (`msg+0x18 = 0x488`, `msg+0x1c = 0x38`).
  - `34.587591..34.587891`: RM reads `ss+0x207688..0x207694` (`0x0`, `0x0`, `0x3dfa6800`, `0x3dfcf5e0`), which are virtual-register slots `0xa..0xd` (`ss+0x207660 + slot*4`, matching `seq+0x28 = 0xe`).
  - **What this proves**: PMU returned a reply matching `seq=0x1a`, RM consumed MSGQ slot `11`, and RM read back the updated `0x20`-byte payload and result slots `0xa..0xd`.
- **3. Mapping to 580 completion & script ownership (`_nv016027rm` -> `_nv056248rm` -> `_nv056251rm`)**:
  - In Path B (`[OBJPMU+0x8eb] == 0`, `_nv016035rm:0xa45ce0..0xa45fd3`), `_nv016035rm` passes `_nv016027rm` (`0xa46dc0`) as the async callback; `_nv016031rm:0xa46aa2..0xa46ab1` transitions `seq+0x3c` `4 -> 5` (`SUBMITTED`) and `objseq+0x260 = 1`.
  - `_nv016027rm(GPU, msg, status)` requires `objseq+0x340 != 0` and `seq+0x3c == 5` (`0xa46e76`), checks `msg+0x1c != 0` (`0x38`, `0xa46e82`) to sync `ss+0x207660` and copy slots `0..seq+0x28-1` (`0xa46ef8..0xa46f15`), stores `msg+0x14` (`0x100`) -> `seq+0x74` and `seq+0x78 = 1` (`0xa46f17..0xa46f20`), checks `status == 0` (`0xa46f25`), and tail-calls `_nv056248rm(GPU, objseq, seq)` (`0xa46d00`).
  - `_nv056248rm` transitions `seq+0x3c` `5 -> 6` (`COMPLETED`, `0xa46d21`) and, with `(seq+0x38 & 8) == 0`, calls `_nv056251rm(GPU, objseq, seq)` (`0xa46610`), which verifies `(seq+0x3c & ~4) == 2`, clears `objseq+0x340 = 0`, resets `seq+0x3c = 0` (`IDLE`) and `seq+0x28 = 0`, and sets `objseq+0x260 = 2`.
- **4. Why the trace still does not qualify `seq-14` replay in the oracle (missing witness)**:
  - **Distinction**: An observed post (`34.539951`) proves submission only; a matching reply (`34.587042..34.587891`) proves PMU replied to `seq=0x1a` and RM read `ss+0x3214..0x322c` + `ss+0x207688..0x207694`; neither alone proves `seq-13` executed cleanly inside PMU firmware or qualifies `seq-14` replay without an `OBJPMU`/FBQ transport model (`GPU+0x2120 == 0` in `mclk_switch_oracle.py`, so `_nv016031rm` never sets `seq+0x3c=5` and `_nv016027rm` never receives `status`). Additionally, `msg+0x04 = 0x6` / `msg+0x14 = 0x100` PMU-SEQ internal status semantics are not decoded from the trace alone, `seq-13` itself still lacks the `OBJDISP` software snapshot (`exact=False`, `0x47c` vs `0x488` B), and `seq-14` also lacks that `OBJDISP` snapshot plus post-13 PMU execution.

Verification in round 17: `python3 tools/gp106/fbq_decode.py /home/zhifan/nvdriver-ref/lab-results/20261206-010146-trace-stock-trace-1/mmiotrace.txt 0x81000000 0x7010012200 0x701000a200 | grep -E 'unit=0x02|34\.53|36\.27'` exited `0` (21 unit-0x02 posts including `34.539951` `seq=26` `0x488` B); trace readback check on `34.539900..36.272550` exited `0` (`359` MSGQ/CMDQ events, `516` BAR3 reads); `tools/gp106/mclk_switch_oracle.py` and `git diff --check` re-verified in foreground below. Uncommitted; no `nv_rs_core` changes, no hardware.


### Round 18: Stock Host Completion Consumption of Capture-13 Reply & Status Fields (Report Only)

Derived the exact stock host completion path from `_nv052433rm` (`0xa073a0`) through `_nv028473rm` (`0x56e630`), `_nv016027rm` (`0xa46dc0`), `_nv056248rm` (`0xa46d00`), and `_nv056251rm` (`0xa46610`) on the observed capture-13 reply (`t = 34.587042..34.587891`):
- **1. Exact host consumption of the observed MSGQ + FBQ payload bytes**:
  - **MSGQ frame (`ss+0x104c0..0x104f8`)**: `_nv052433rm` (`0xa075c5`) reads slot `11` via `_nv028644rm`. At `0xa075ef..0xa07615`, `(msg_buf[4..7] & 0xffff00) == 0x40f00` (`[0x0f, 0x04]` from `0x00040f00`) selects the command-reply branch; `0xa07644` looks up the pending entry by `msg_buf[0x14] = 0x1a` (`26`, matching `Q0 elem=6`); `0xa0782c..0xa07849` checks `(msg_buf[0x15] & 2) == 0` (`0x01 & 2 == 0`) and `0xa07b60 -> 0xa07868` copies the `0x20`-byte updated payload from `ss+0x3214..0x3233` into `msg`.
  - **Payload status byte (`msg[5]`, NOT `msg[4]`)**: At `0xa078e8..0xa078ec`, `_nv052433rm` reads **`BYTE PTR [rax+0x5]`** (`msg[5]`, not `msg[4]`) and passes it to `_nv028473rm` (`0x56e630`). In the observed `ss+0x3214` qword `0x0000000600000201` (`01 02 00 00 06 00 00 00`), `msg[4] = 0x06` (changed from `STATUS_PRESET = 0x1b`) and **`msg[5] = 0x00`**. `_nv028473rm(0x00)` returns **`0` (`NV_OK`)** (`0x56e6e8..0x56e6ed`).
  - **Callback & result readback**: At `0xa0790f..0xa07939`, `(msg_buf[0x15] & 3) == 1` (`0x01 == 0x01`) invokes `_nv016027rm(GPU, msg, status=0)` (`0xa46dc0`). `_nv016027rm` verifies `objseq+0x340 != 0` and `seq+0x3c == 5` (`0xa46e76`), sees `msg+0x1c = 0x38 != 0` and `status = 0 != 0x40`, syncs `ss+0x207660` (`_nv052565rm`) and reads slots `0..seq+0x28-1` (slots `0xa..0xd` observed at `34.587591..34.587891`: `0x0`, `0x0`, `0x3dfa6800`, `0x3dfcf5e0`), stores `msg+0x14` (`0x100`) -> `seq+0x74` and `seq+0x78 = 1` (`0xa46f17..0xa46f20`), passes `status == 0` (`0xa46f25`, skipping the `0x1f81` error log at `0xa46f5e`), and tail-calls `_nv056248rm(GPU, objseq, seq)` (`0xa46d00`).
  - **Ownership release**: `_nv056248rm` transitions `seq+0x3c` `5 -> 6` (`COMPLETED`, `0xa46d21`) and, with `(seq+0x38 & 8) == 0`, calls `_nv056251rm(GPU, objseq, seq)` (`0xa46610`), which verifies `(seq+0x3c & ~4) == 2`, clears `objseq+0x340 = 0`, resets `seq+0x3c = 0` (`IDLE`) and `seq+0x28 = 0`, and sets `objseq+0x260 = 2`.
- **2. Host acceptance vs physical firmware success, and first missing witness**:
  - **Observed frame reaches successful release**: Under the stock host rules above, the observed capture-13 frame reaches the **successful release path** (`_nv028473rm(0x00) == 0` -> `_nv016027rm(..., 0)` -> `_nv056248rm` -> `_nv056251rm`), not an error path.
  - **Host acceptance != proof of physical firmware success**: `_nv016027rm` only checks `status == 0` (from `msg[5] == 0x00`), copies `msg+0x14` (`0x100`) to `seq+0x74`, and copies `ss+0x207660` slot values; it does not verify DRAM/PLL hardware state or decode `msg[4] = 0x06` / `msg+0x14 = 0x100` internal PMU-SEQ status. Physical execution is only corroborated by post-13 MMIO registers and CUDA workload metrics.
  - **First missing witness in `tools/gp106/mclk_switch_oracle.py`**: `GPU+0x2120` (`OBJPMU`) is `0x0`, so `_nv016035rm` stops before `_nv016031rm` sets `seq+0x3c = 5` or assigns FBQ `seq`/`elem`, and `_nv052433rm` / `_nv016027rm` never run. No code was modified in this round.

Verification in round 18: `git diff --check` exited `0`; `git status --short` shows only `M reports/gp106/m7b-mclk-builder.md` and `?? tools/gp106/mclk_switch_oracle.py`; `tools/gp106/mclk_switch_oracle.py` re-run in foreground below (no code changes, no hardware).


### Round 19: Feasibility of Stand-Alone Captured-Reply Replay Diagnostic (Report Only — Not Implemented)

Evaluated whether a stand-alone offline diagnostic can replay the captured capture-13 FBQ reply (`ss+0x104c0..0x104f8`, `ss+0x3214..0x3233`, `ss+0x207688..0x207694`) through `_nv052433rm` -> `_nv016027rm` -> `_nv056248rm` -> `_nv056251rm` using independently derived ownership and sequence inputs:
- **Result: Not feasible without forcing ownership/sequence or building full `OBJPMU` + PMU INIT + sequence history; no diagnostic implemented.**
- **First missing witnesses (in dependency order)**:
  1. **First missing object (`OBJPMU`, `GPU+0x2120 == 0`)**: `_nv016035rm` (`0xa45a80..0xa45aa8`) requires `OBJPMU` and `OBJPMU+0xf68` (`_nv003228rm`), `_nv052433rm` (`0xa073ca..0xa07418`) requires `OBJPMU+0x9c8` (queue/reply state) and `OBJPMU+0x9d8` (PMU aperture/FBQ state), and `_nv016027rm` (`0xa46de8`) requires `[OBJPMU+0x00]+0x410` (super-surface memory descriptor for `ss+0x207660`).
  2. **Missing PMU INIT / ready status**: `_nv016035rm` (`0xa45aca..0xa45b18`) requires `[OBJPMU+0xb08]+0x60` ready, `[[OBJPMU+0xb08]+0x50]+0x583 != 0`, and `[OBJPMU+0xb08]+0x48 == 0`, which are populated only after PMU bootstrap and `UNIT_INIT` (`0x0f`) message processing (`_nv051847rm`).
  3. **Missing sequence & ownership state (`seq = 0x1a`, `seq+0x3c = 5`, `objseq+0x340 = seq`)**: `_nv052433rm` (`0xa07644..0xa0768c`) looks up `msg_buf[0x14] = 0x1a` (`26`) in the PMU pending sequence table (`status == 2`), and `_nv016027rm` (`0xa46e76`) requires `objseq+0x340 != 0` and `seq+0x3c == 5` (`SUBMITTED`). Reaching `seq = 0x1a` legitimately requires replaying the `25` prior PMU commands in `cuda` before capture 13 (otherwise a fresh submission allocates `seq = 0` and `_nv052433rm` rejects `0x1a` as an unknown/inactive sequence), and obtaining `seq+0x3c == 5` / `objseq+0x340 == seq` without forcing ownership requires running `_nv016031rm` -> `_nv016035rm` -> `_nv052461rm` on a non-incomplete script.
- **Boundary preserved**: Neither `tools/gp106/mclk_switch_oracle.py` nor the strict two-reference check was modified; no reply was injected, no ownership was forced, and no firmware/hardware success is claimed.

Verification in round 19: `git diff --check` exited `0`; `git status --short` shows only `M reports/gp106/m7b-mclk-builder.md` and `?? tools/gp106/mclk_switch_oracle.py`; `tools/gp106/mclk_switch_oracle.py` re-verified in foreground below (no code changes, no hardware).


### Round 20: Stock `OBJDISP` Software-Field Producers & Trace 1 / Trace 2 Qualification (Report Only)

Traced the stock 580 constructors, writers, and updaters for the `OBJDISP` software fields identified in Round 14 (`disp+0x19d8` subobject `0xf` `sub_f+0x60`, `[disp+0x10d8]` `r14 + head*0x178 + 0x120/+0x124`, `OBJHEAD+0x3c1`, and `disp+0x2b24/+0x2b28`), and checked whether Trace 1, userspace transcripts, or Trace 2 can independently qualify them for capture 13:
- **1. Stock constructors / writers / updaters**:
  - **`disp+0x19d8` subobject `0xf` (`sub_f+0x60` & `sub_f+0x54[]`)**: `_nv022965rm` (`0x3592e0`) allocates `0x4a40` bytes at key `0xf`; **`_nv022703rm`** (`0x359820`) reads `0x610000`, `0x610004`, `0x610008`, appends each non-zero `(val & 0xffff)` to `sub_f+0x54[]`, and writes the count to `sub_f+0x60` (`0x35988f`). `_nv023865rm` (`0x34b800`, `disp+0x1f8`) reads `0x61000c` and checks `(0x61000c & 0xffff)` against `sub_f+0x54[0..sub_f+0x60-1]`.
  - **`[disp+0x10d8]` (`r14 + head*0x178 + 0x120/+0x124`) & `OBJHEAD+0x3c1`**: `_nv020153rm` (`0x21125f`) binds `disp+0x10d8` (stubbed to `_nv021335rm+0x34` in `mclk_switch_oracle.py`, returning zeroed `r14`). `_nv024194rm` (`0x3687d0`, `disp+0xd90`) calls `[disp+0x10d8]()` -> `r14`, gates on `_nv023865rm`, and ORs `r14 + head*0x178 + 0x120 | r14 + head*0x178 + 0x124` masked with `_nv023303rm(disp, 0)`. `_nv023208rm` (`0x359d70`, `disp+0xd98`) loops over heads calling `_nv024194rm` and checks `OBJHEAD+0x3c1` (`_nv023420rm`).
  - **`disp+0x2b24` / `+0x2b28`**: `_nv022921rm` (`0x2e00b6..0x2e00c0`) already initializes `disp+0x2b24 = 0xffffffff` and `disp+0x2b28 = 0xffffffffffffffff` in `mclk_switch_oracle.py`; `_nv021848rm` (`0x2517f3`, `0x25188b`) only clears bits for disabled/unconnected ORs.
- **2. Trace 1, userspace transcript, and Trace 2 qualification**:
  - **Trace 1 (`mmiotrace.txt`, `cuda` init `29.324788..34.539951`)**: Records `0x610000 = 0x987d0280` (`29.324788`), `0x610004 = 0x0`, `0x610008 = 0x0`, and `0x61000c = 0x280` (`34.535554..34.535784`), which are the exact MMIO inputs for `_nv022703rm` to populate `sub_f+0x54[0] = 0x0280`, `sub_f+0x60 = 1`, and `_nv023865rm() == 1`. However, Trace 1 (`modeset=0`) and userspace transcripts do **not** record the internal software `r14 + head*0x178 + 0x120/+0x124` or `OBJHEAD+0x3c1` state populated during `OBJDISP` `StateLoad` / display-channel setup (`34.311..34.318` shows `0x612508=0x803`, `0x627010..0x627624`).
  - **Trace 2 (`20261206-010556-trace-stock-trace-2-modeset`)**: Separate `modeset=1` run (`BAR0=0x80000000`, `DP-2 3440x1440`); corroborates the 580 display code paths but cannot substitute its display state for Trace 1's capture-13 (`modeset=0`, `BAR0=0x81000000`) episode.
- **3. Exact minimum missing witness**:
  - The stock `OBJDISP` `StateInit`/`StateLoad` + display-channel/supervisor producer that populates `[disp+0x10d8]` (`r14 + head*0x178 + 0x120/+0x124`) and `OBJHEAD+0x3c1` for `Head 0` in the capture-13 (`modeset=0`) environment (along with running `_nv022703rm` on `0x610000..0x610008` for `sub_f+0x60 = 1`). No oracle or gate files were modified.

Verification in round 20: Trace 1 display check (`0x610000..0x61000c` and `33.0..34.539951` `0x610000..0x630000`) exited `0` (`0x610000=0x987d0280` x3, `0x610004=0` x3, `0x610008=0` x3, `0x61000c=0x280` x311; `110` writes, `54` unique reads); `git diff --check` and `tools/gp106/mclk_switch_oracle.py` re-verified in foreground below (no code changes, no hardware).

### Capture 13 bit-exact (orchestrator, 2026-12-08)

[D] The 12 bytes the builder candidate lacked are the script-open header written by the prepare helper:
`_nv056276rm` (`0xa48a56`) calls `_nv056268rm(script, 0x200, 1)`, which emits `op 0x14, n=3` with word 1 =
`(1 << 16) | 0x200` = `0x10200` and word 2 = `GPU+0x90e ? 0x1dcd6500 : 0x02b5f070`
(`cmp [gpu+0x90e],1 / sbb / and 0xe4e88b70 / add 0x1dcd6500`, `0xa493a0..0xa493b4`); `GPU+0x90e == 0` on this board.
[E] With that header, `tools/gp106/mclk_switch_oracle.py` reproduces stock capture 13 (P8 -> P0, 4004 MHz request)
**byte for byte**: `seq-13: got 0x488 B (56 recs) vs ref 0x488 B (56 recs), exact=True`. Capture 14 (P0 -> P2) is still
not run: the harness stops at the `_nv016035rm` PMU transport boundary after capture 13.
Next: a Rust builder for GP106 (`_nv020814rm` path, including this header) with an ignored board test that compares
against capture 13, then capture 14 and the submission through the T-M7C framework.

## Captures 14-16 (round 21)

Scope: offline Unicorn emulation of stock 580.178.04 only (no hardware, no `/dev/nvidia*`).
`tools/gp106/mclk_switch_oracle.py` now completes the host transaction after each post and issues the next request.
It exits 0 only when every capture is exact.

### Result per capture

Each comparison is the emulated header plus script against the trace capture, byte for byte. The script-open record
(op 0x14: `0x10200, 0x2b5f070`) is still prepended, for the reason given in "Capture 13 bit-exact".

| capture | request to `_nv021141rm` (domain 5) | size / records | exact | diffs |
|---|---|---|---|---|
| 13 | 4004000 kHz | 0x488 B / 56 | True | none |
| 14 | 3802000 kHz | 0x31c B / 45 | True | none |
| 15 | 405000 kHz, first `_nv020814rm` call | 0x404 B / 40 | True | none |
| 16 | 405000 kHz, second `_nv020814rm` call | 0x2c4 B / 36 | True | none |

Posted payloads:
- [E]/[T] The 0x20-byte FBQ payload matches the trace payload once the 12 header bytes are added to `+0x18`
  (len 0x47c/0x310/0x3f8/0x2b8 vs 0x488/0x31c/0x404/0x2c4). `+0x1c` is 0x38 in all four.

Completion:
- [E] Every reply (from the trace, `msg[5]=0`, status 0) runs through stock `_nv016027rm` ->
  `_nv056248rm` -> `_nv056251rm`.
- [E] The script ends idle: `seq+0x3c=0`, `objseq+0x340=0`, `objseq+0x260=2`.
- [E] Every `_nv021141rm` call returns 0.

### How the requests were identified

- [E]/[I] Capture 14 = 3802000 kHz. It is the exact request that reproduces the capture. That it is also stock's
  target is an inference.
- [D]/[E] Captures 15 and 16 are a single 405000 kHz request (VBIOS P8). 580 itself calls `_nv020814rm` twice within
  one `_nv021141rm`:
  - The first call has request flag `+0x13` bit 2 set (`+0x10` = 0x04000400). It skips the FBVDD GPIO change. This is
    capture 15.
  - The second call has `+0x10` = 0x400. It switches GPIO d630 (`_nv029982rm` func 0x19), gated by `[rbx+0x18a]&0x20`
    and `[rbx+0x19c]>>3&3`, with `and [rbx+0x19c],~0x18` at 22e009 when `entry+0x13&4`. It also changes the
    0x9a0604/0x9a0614/0x100778 timing. This is capture 16.
- [E] 810000 kHz is ruled out: it gives REFMPLL 0x23b01, but the stock capture has 0x43b01.
- [I] The values were found by trying requests, not by tuning script fields. No script byte is patched.

### Stubs and shims (each replaces only transport or OS services)

`_nv016035rm` itself runs stock, path B (`OBJPMU+0x8eb=0`, `+0x8ec!=0`). The following are provided or replaced:

- **OBJPMU shell** at `GPU+0x2120`:
  - `vt+0x410` returns a surface descriptor whose memdesc maps a shadow super-surface (0x210000 B at 0x60000000).
  - `+0xf68` is the queue handle.
  - `+0xb08` is a "ready" object: `vt+0x60` returns 1, and the sub-object has `+0x583=1`.
  - These replace PMU state that StateInit/firmware boot would build.
- **`_nv052565rm`** (super-surface FB sync):
  - Direction 0 at 0x206f60 copies out the script.
  - Direction 1 at 0x207660 writes the trace result slots for the current capture.
- **`_nv052461rm`** (FBQ post): writes `cmd+0xc=0` and `cmd+4=0x1b`, as stock does [D], then records the payload and
  script.
- **`_nv052478rm`** (interrupt service: OBJINTR -> PMU ISR -> `_nv052433rm`) is replaced by the trace reply:
  - It writes the 4 reply qwords read by stock from the queue element into `cmd`.
  - It loads trace register reads up to the next post's time.
  - It then enters stock `_nv016027rm(GPU, cmd, status)`.
- **OBJTMR shim** at `GPU+0x1f60`: `+0x180` is a no-op delay (`_nv020714rm` 23e81c, 1000 ns).
- The existing harness stubs are unchanged.

Harness fixes:
- `write_reg` used the wrong argument indices. It now takes `(GPU+0x4120, 0, 0, off, val)`.
- Writes are applied to the register model only during a transition. Setup-time writes would otherwise overwrite trace
  state; capture 13 diverged at d630/d638 until this was fixed.

Result slots 0xa..0xd per capture [T]. Slots 0xa and 0xb are 0 in all four captures.

| capture | slot 0xc | slot 0xd |
|---|---|---|
| 13 | 0x3dfa6800 | 0x3dfcf5e0 |
| 14 | 0xa53fcf80 | 0xa5417d60 |
| 15 | 0xfda8cb20 | 0xfdaadc00 |
| 16 | 0xaecf80 | 0xb0dc40 |

### Host register envelope vs trace 1 (34.39-37.81 s)

Matches:
- [E]/[T] The 0x9a0468/420/400/410/440/444 groups match.
- [E]/[T] `0x625008=0` after the reply matches.

Divergences, each traced to its input:
- [E]/[D] **0x137300**: emulation writes 0x20000003, stock writes 0x20000103.
  - Call path: `_nv020814rm` 22e121 -> `clock+0x4e0` (`_nv020785rm`) -> `clock+0x410` (`_nv021116rm`).
  - `_nv021116rm` reads the per-domain source table `clock+0x1524+8*d`, which is 0. That raises A:4819 and falls back
    to source 5 (`_nv020079rm` 2255e8: `and ah,0xfe; or 3`) instead of stock's source 6 (`|0x103`).
  - The table is filled by `_nv020546rm` (`clock+0x408`, StateInit `_nv021152rm`), but only for domains in
    `clock+0x14a0`, which is 0 in the harness.
  - `clock+0x14a0` is set by the binders `_nv020150/152/153rm` (bound at `clock+0x140` by `_nv005865rm`) or by
    `_nv020311rm`/`_nv019963rm`. Running 548/388/408 did not fill it.
  - This does not affect the script.
- [I] **0x132000** 0x98010002 -> 0x98010000 before capture 13: the write is missing because the trace overlay up to
  t_post already includes stock's read after that write (34.536099). This comes from the method, not from the driver.
- [E]/[D] **0x625008=2 arm and the display writes 0x6252xx/0x625248/625a48/626248/626a48** are missing.
  - The writes are dropped by the IoAperture bounds assert A:7b2 in `_nv049615rm`, 4 times per build.
  - Same root as the missing script-open header: the emulated OBJDISP has no active head.
- [E] **0x900050/904050/908050 RMW**: the `_nv021141rm` call chain does not produce it. Its producer is unknown.
- [E] A:334 at the first submission: `objseq+0x260` was 0 rather than 2, because the harness does not run
  `_nv056279rm` from StateInit.
- [T] The capture 14 build window contains about 12000 unrelated trace writes (CUDA init). The envelope compare there
  covers only the key registers.

### Remaining unknowns

1. Contents of the `clock+0x14a0` domain mask and the source table at stock StateInit. Needed for 0x137300 bit 8.
2. The producer of the 0x900050/904050/908050 RMW around each switch.
3. Display state (active head, IoAperture size). Needed to emit the op 0x14 header and the 0x6252xx writes without
   prepending them.
4. Stock's actual target for capture 14. 3802000 kHz reproduces it exactly [E], but the caller's request was not
   observed [I].

Next: the Rust GP106 builder can now be checked against all four captures (13-16) with this oracle.
