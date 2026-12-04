# GP106 golden-context path: 580.178.04 vs #545 (REA, offline)

Scope: offline static analysis of `nv-kernel.o_binary` 580.178.04 (sha256 `5269a23f…6f4b`) plus
Unicorn execution of the original GR HAL setters. No hardware, no driver load. Nothing here is
verified on silicon.

Tags: **[D]** disassembly (objdump listing of the whole object, function bodies read completely),
**[E]** original instructions executed under Unicorn, **[A]** call-site order in the instruction
stream, **[I]** inference. "Region" = the BAR0 base returned by `_nv032754rm(gpu, gr, 0, &out,
{type,-1}, n)`; from GV100 transcript matches: type 1 = GPC broadcast `0x418000`, type 2 = TPC
broadcast `0x419800`, type 4 = PPC broadcast `0x41be00` [I, consistent with every GV100 row in
graphics.md §3.3/§3.6].

## Tooling and evidence

* `tools/gp106/gr_hal.py` → `target/gp106-reports/gp106-gr-hal-slots.json`. Runs the original
  `_nv005883rm` + `_nv005886..890rm` (same relocation/guard as `tools/inspect_native_gr_selection.py`)
  with chip HAL `0x20`. It first reruns chip `0x23` and asserts byte-identical agreement with
  `reports/native-gr-hal-selection.json` (633 slots). GP106: 633 slots, 198 differ from GV100.
  The selection is identical for runtime index 2 and 3 and for object fill 0x00/0xa5 [E].
  Run: `nix develop ./reports/gp106/devshell -c python3 tools/gp106/gr_hal.py` with
  `NV_RS_RM_OBJECT` pointing at the 580 object.
* REA `inspect_with_objdump` (operation `disassemble`, symbol scoped). The REA calls captured an
  output **prefix only** (budget 400–3000 bytes) to anchor the artifact digest and symbol; the full
  bodies were read from the local `objdump -d -r -M intel` listing of the same file.

| Function | Address (.text) | Role | REA evidence id |
|---|---|---|---|
| `_nv033418rm` | 0x632480 | GP106 zcull/tile map (+0xea8) | ev_cc1890714398cdcf49211e7b770f05b29b552b8db879f8b91dc4950abbc04870 |
| `_nv033420rm` | 0x69a960 | GV100 zcull/tile map (+0xea8) | ev_90f4e4ed8dd2932138f307a3511dbc12b1a801c4b5fdd72b711a4b7c93092ea2 |
| `_nv033643rm` | 0x63d680 | tile-map builder, calls +0xea8 | ev_fe8bf6b87c7607fb1944359dc815efe731f0058f4f7152949b8d4ebaff7210b6 |
| `_nv033275rm` | 0x645ad0 | golden creation | ev_05f1fce812bfb97dc02aa8ba4c45c9b0846784cd454dc9cc00225019633931db |
| `_nv033298rm` | 0x640390 | Load body (0x400500 write) | ev_788a3ed6e09a116e8253166b2e586f7fd2a5590373eef90de50c6a09b471de99 |
| `_nv031734rm` | 0x642250 | ctxsw reset wrapper (+0xf70) | ev_9dc8631bd282b7a260c38df6968c40c3ccbc40b78c06a316c1cb23ddebb370b7 |
| `_nv033330rm` | 0x63d150 | 0x409614 reset (+0x11a0) | ev_8ebacb60a378aea70209e8e82fbf20d6184c8a66337ffde2629e60bf0be00ba0 |
| `_nv033729rm` | 0x6306b0 | GR wait idle | ev_65fc671453f5e6b5d92e5aaa7bbcd2f1250ba738cecc455d44b2ee2f262289ef |
| `_nv032696rm` | 0x65c280 | GR stall interrupt service | ev_b26a503136310c63a698985afeb9832dc19b9cc909a23b3739b8df2d2723ec9f |
| `_nv033529rm` | 0x6321c0 | 0x400500 enable/disable | ev_c3438c5ecec09c9d62fab0e115b063f59d4fb795e9a7728ec2628a6d5ca9c3dd |
| `_nv031687rm` | 0x63f8d0 | GP106 +0xd48 | ev_fadbc3a5a0e86b9e3901ba862cce9adc55481313fdbfdcb362b332c80d6704fa |
| `_nv033490rm` | 0x67a030 | GV100 BLCG 0x400088 (+0x1248) | ev_33f97f92792a27656cf60ecf4b5d42d5335ab8f4998a9a65f3994452bdf3b17c |
| `_nv033527rm` | 0x63a5c0 | FECS method 0x21 (+0x1100) | ev_542351a0ed59fcbb60961166db6d681ccfa8c7a5126397850b5f44d0982f9878 |

## 1. GR HAL bindings, GP106 (chip 0x20) vs GV100 (0x23) [E]

Golden creation (`_nv033275rm`) and its callees:

| Slot | GP106 | GV100 | GP106 body effect [D] |
|---|---|---|---|
| +0xf70 | `_nv031734rm` | same | 0x404170=0x12, poll bit4 clear (timeout 0xc8), delay; +0x1240(1); +0x11a0(arg); +0x1240(0); 0x404170=0x10, poll bit4 clear |
| +0x11a0 | `_nv033330rm` | same | 0x409614 = arg ? arg : 0x70; tmr delay 3000 (OBJTMR+0x180); read; 0x409614 = 0x770; delay 3000; read |
| +0x1240 | `_nv031732rm` | `_nv031731rm` | **empty `ret`** (GV100 forces FECS/GPCCS clocks 0x40988c/0x41a88c/0x408a14) |
| +0x1248 | `_nv033491rm` | `_nv033490rm` | **empty `ret`** (GV100: 0x400088 bits 18:17 clear/set) |
| +0x10a0 / +0x10a8 | `_nv031749rm` / `_nv031742rm` | same | ctx header prep (CPU mapping) |
| +0xbb0 | `_nv033572rm` | `_nv033574rm` | same algorithm on TPC-broadcast **+0x484** (GV100 +0x3d8 = 0x419bd8): RMW bits 10:8 = {1→3, 2/3→1, 4→7} of Graphics+0xd7c |
| +0xbc0 | `_nv033550rm` | same | returns 0 |
| +0xd48 | `_nv031687rm` | `_nv031689rm` (+0xd50 `_nv031699rm`) | via `_nv033833rm`: 0x41980c\|=0x10, 0x41be08\|=4, if 3D: 0x4064c0\|=0x80000000, 0x405800\|=0x08000000; 0x418c6c\|=1, 0x419c00\|=8. GP106 does not call +0xd50 (`_nv031697rm` = `ret`) |
| +0xa48 | `_nv033196rm` | same | `_nv033195rm` (0x405870.., 0x406028.., slots +0xe98/+0xeb8, 0x406500, 0x405b00), then +0xa78, +0xa80 |
| +0xa78 | `_nv033312rm` | `_nv033313rm` (`ret`) | writes 0x4041c4 (TPC mask) |
| +0xa80 | `_nv033309rm` | `_nv033310rm` | 0x405b60.. dist table, 0x405ba0.. GPC/SM ids |
| +0xe98 | `_nv033637rm` | `_nv033639rm` | ROP/tile mapping (0x418bb8/0x41bfd0 family, region offsets) — not decoded further |
| +0x1148 | `_nv033229rm` | `_nv033228rm` | **empty `ret`** (no VEID bundle on GP106) |
| +0x1238 | `_nv033227rm` | same | empty |
| +0x1140 | `_nv033556rm` | `_nv033557rm` | returns 0x56 (NOT_SUPPORTED), no write (GV100 writes 0x40448c/0x404488=0x8d06902d) |
| +0x1008 | `_nv031591rm` | same | dispatches +0x1010/+0x1018/+0xfe8/+0x1030/+0x1028 (not decoded) |
| +0x1428 | `_nv033733rm` | same | empty |
| +0xde8 (save) | `_nv031765rm` | `_nv031766rm` | main-buffer header words (different ctx-header layout) |
| +0x14d8 | `_nv032228rm` | same | only when GPU+0x99b |

FECS start / size discovery (`_nv033633rm`):

| Slot | GP106 | GV100 | Effect |
|---|---|---|---|
| +0x10e0 | `_nv031609rm` | same | FECS obj +0x80 then GPCCS obj +0x98 (Falcon-object HAL, not in this table: **not resolved for GP106**) |
| +0x10f8 / +0x1100 | `_nv033346rm` / `_nv033527rm` | same | 0x409800=0; method **0x21 data 0x3fffffff**, no wait |
| +0xbf0 | `_nv032221rm` | same | 0x409c24 = 0xe0002 |
| +0x1290 | `_nv032877rm` | same | three outputs = 0x100 |
| +0x1098 / +0x1130 / +0x1458 / +0x1460 / +0x1418 / +0xab0 | same as GV100 | | |

Every slot `_nv033298rm` (Load) calls [A]: +0xef8, +0x1350, (MemSys +0xaf0), +0xc78, +0xe88,
+0xce0, +0x10c0, (KGR +0x198), +0xc20, +0x1428 (only when arg4==0), +0x1438, +0xbf0, +0xf48,
+0x750, +0x770, +0x648, +0x7c0, +0x7d0, +0x7d8, +0x7e0, +0x7f8, +0x800, +0x808, +0x810, +0xc78,
+0x9f0, +0x270, +0xbc8 (Graphics-object vtable), +0xbb8, +0x4e0, +0x4e8, +0xe60, (MemSys +0xfa8),
+0xff0, +0x9e0, +0xd90, +0x1230, +0x1400, +0x1048, +0x1500, +0x10b0. Differences:

| Slot | GP106 | GV100 | GP106 effect [D] |
|---|---|---|---|
| +0xef8 | `_nv033076rm` | `_nv033078rm` | returns constant (3-insn); GV100 computes 2 |
| +0x750 | `_nv031913rm` | `_nv031914rm` (`ret`) | TPC +0x4c0 \|= 8, poll bit 3 (timeout 0x2ab); per-TPC +0x48c = 0xc0000000; +0x4c0 \|= 1 / \|= 7 |
| +0x770, +0x7c0, +0x7d0, +0x7d8, +0x7e0 | `ret` | GV100 bodies (0x419b54, 0x419b68, 0x419e20…) | none |
| +0x9f0 | `_nv031934rm` | `_nv031935rm` (`ret`) | per TPC +0x224 = 0xc0000000 |
| +0x270 | `_nv032401rm` | `_nv032403rm` | per TPC +0x430 = 0xc0000000 |
| +0xbc8 | `_nv033547rm` | `_nv033549rm` | per TPC +0x64c = 0x105 |
| +0xd90 | `_nv033073rm` | `_nv033075rm` | read-only TPC +0x69c query |
| +0x1230 | `_nv033718rm` (`ret`) | `_nv033717rm` | none (GV100: 0x4188a4 \|= 0x3000000) |
| +0xea8 (via +0xc20 → `_nv033643rm`) | `_nv033418rm` | `_nv033420rm` | zcull/tile map, see §3 |

All other Load slots in the list above have the same body on both chips (+0xc20 `_nv033278rm`,
+0xce0 `_nv033396rm`, +0xbb8 `_nv033185rm`, +0xf48 `_nv032226rm`, …).

## 2. Writes to the named registers

All immediate-operand writers in the whole object [D] (computed addresses excluded):

| Register | Writers | On GP106 Load/FECS/golden path? |
|---|---|---|
| 0x400500 | `_nv033664rm` (Load entry: `&= ~1`), `_nv033298rm` (Load, arg4≠0: `= 0x10001`, after `_nv051499rm`, before 0x400100/0x40013c), `_nv033529rm` (enable/disable 0x10001), `_nv032696rm` (`\|= 0x10000` on 0x400100 bit 4), `_nv032418rm` (debug dump: clear bit0, restore), `_nv033670rm` (`= 0`), `_nv032735/737rm` (GraphicsManager) | Load only. **Nothing in `_nv033633rm`, `_nv031609rm`, `_nv033275rm` or any GP106-bound slot it calls writes 0x400500.** The only writer between FECS start and the bundle loop is the GR stall ISR `_nv033485rm → _nv032696rm`: entry `_nv033529rm(gpu,gr,0)` → `0x400500 &= ~0x10001`; three exits `_nv033529rm(…,1)` → `\|= 0x10001` [D] |
| 0x418980.. | `_nv033418rm` (GP106), `_nv033420rm` (GV100) via GPC region + 0x980 | Load (+0xc20 → `_nv033643rm` → +0xea8); not in golden |
| 0x40060c | read only (`_nv033729rm`, `_nv032687rm`) | never written |
| 0x404170 | `_nv031734rm` only | golden (+0xf70) |
| 0x409614 | `_nv033330rm` (bound on both), `_nv033326/328rm` (other chips) | golden (+0xf70 → +0x11a0) |
| 0x400088 | `_nv033490rm` only (GV100 +0x1248) | **not on GP106** (+0x1248 empty) |
| 0x404154 | `_nv033275rm` (save/zero/restore), `_nv033538rm` | golden |
| 0x400208 | `_nv033275rm`, `_nv033032rm` | golden |
| 0x419a3c | none | — |
| 0x408840 | `_nv031579rm` only (not on this path) | — |

## 3. Zcull map 0x418980+ [D]

`_nv033643rm` builds a u32 array `map[i] = count[gpc(i)]++` over `i < numTiles`
(`gpc(i)` = byte `GRinfo+0x538[i]`) — i.e. the per-GPC running bank index, the same quantity
Nouveau's `bank[gpc]++` computes — then calls slot +0xea8(gpu, gr, map).

* **GP106 `_nv033418rm`**: exactly **4 writes**, unconditional: GPC-region+0x980/0x984/0x988/0x98c
  = for r in 0..3: `OR_{j=0..7} (map[8r+j] & 7) << 4j`. The bound is a constant 4 (32 entries),
  **independent of the TPC count**; entries ≥ numTiles are whatever `map` holds (zeroed buffer).
* **GV100 `_nv033420rm`**: `n = (gpu.prop(0x14) * gpu.prop(0x17) + 7) >> 3` registers starting at
  +0x980, same packing (loop stride 0x20 bytes of `map`). GPU+0x420 is the property getter; 0x14/0x17
  being max-GPC and max-TPC-per-GPC is [I]; for V100 6×7 → 6 registers, matching transcript
  0x418980..0x418994.
* **#545** writes 8 registers 0x418980..0x41899c (4-bit fields). Registers 0x418990..0x41899c are
  never written by 580 on GP106.

## 4. Step diff: 580 GP106 vs #545

Load (`_nv033664rm`/`_nv033298rm`) vs `NonContextInit::program/initialize`:

| # | 580 GP106 [A][D] | #545 | Difference |
|---|---|---|---|
| L1 | 0x400500 `&= ~1` (bit 0 only) | `&= ~0x10001` | #545 also clears bit 16 |
| L2 | GPC MMU, MMU buffers, sw_non_ctx, override pairs, wait idle | same intent | (not compared value-by-value) |
| L3 | +0xc20: 0x409044=0, 0x503018\|=1, tile map **4 regs**, per-GPC +0x914/+0x910/+0x918, 0x41bfd4, 0x4188ac, 0x41833c, 0x408850/0x408958, 0x4181d0 | same family but **8 zcull regs** | #545 writes 0x418990..0x41899c |
| L4 | 0x400500 = 0x10001, then 0x400100/0x40013c = ~0, 0x400124=2 if GPU+0x911, 0x409c24=0xe0002, … | same order | — |
| L5 | per-TPC: +0x48c, +0x224, +0x430 = 0xc0000000; +0x64c = 0x105; +0x508/+0x50c = ~0 | same values | #545 also writes TPC +0x084, +0x644=0xdffffe (580 GP106 source not located here) |
| L6 | GV100-only +0x1230 (0x4188a4) and +0x770.. bodies | not written | consistent |

FECS start (`_nv033633rm`) vs `start_graphics_falcons` + `verify_context_sizes`:

| # | 580 | #545 | Difference |
|---|---|---|---|
| F1 | FECS/GPCCS start through Falcon-object HAL (LS bootstrap request) | SEC2/PMU bootstrap, CPUCTL start, poll mailbox bit 0 | GP106 Falcon HAL not resolved here |
| F2 | wait mailbox0 **== 1** | `value & 1 != 0` | minor |
| F3 | 0x409800=0; method 0x21 data **0x3fffffff** | data **0x7fffffff** | value differs |
| F4 | 0x409c24 = 0xe0002 | (written earlier in exceptions) | order |
| F5 | size queries 0x10/0x16/0x25 (+0x1a) | 0x10/0x16/0x25 | — |
| F6 | any GR interrupt (0x400100) is serviced by the ISR, which ends with `0x400500 \|= 0x10001` | GP106 FECS host interrupt acked by hand (0x409c20, 0x409858, 0x400100=0x80000); **0x400500 not re-armed** | see §5 |

Golden (`_nv033275rm`) vs `verify_context_transfer` + `GoldenInit::program`:

| # | 580 GP106 [A] | #545 | Difference |
|---|---|---|---|
| G0 | (FIFO side) runlist disable / TSG preempt | 0x70000=1 flush | — |
| G1 | `_nv033729rm` wait idle | — | **#545 omits** |
| G2 | ctxsw reset: 0x404170=0x12 / poll bit4; (+0x1240 empty); 0x409614=0x70, 3 µs, =0x770, 3 µs; 0x404170=0x10 / poll | same, but RMW `\|0x700`, 10 µs, readback check | equivalent |
| G3 | — | 0x40802c = 1 | **#545-only write** (no 580 immediate writer) |
| G4 | bind: 0x409840 = 0x30 mask, method 3, ok 0x10 / fail 0x21 | clear 0x30, method 3, done 0x10 / fail 0x20 | fail value differs |
| G5 | ctx header prep, **wait idle**, sw_ctx loop (addr, value at +8) | sw_ctx loop **before** any wait; header +0x1c=1 | #545 omits wait idle before sw_ctx |
| G6 | +0xbb0: TPC +0x484 bits 10:8; +0xbc0 0 | — | **#545 omits** |
| G7 | override lists (`_nv033987rm` range 0x400000/0x200000) | — | none expected [I] |
| G8 | wait idle; read 0x404154 ×2; save; write 0 | wait 0x40060c; save; 0 | — |
| G9 | `_nv033774rm` global buffers (KGRCTX +0x168, not resolved for GP106) | `program_context_buffers` | values not compared |
| G10 | +0xd48 masks (0x418c6c, 0x41980c, 0x41be08, 0x4064c0, 0x405800, 0x419c00); +0xa48 SM tables, 0x4041c4, 0x405b60.., 0x405ba0.. | same set (Nouveau-derived) | matches by register set |
| G11 | **wait idle**; +0x1248(0) **empty** (no 0x400088); 0x400208 = 0x80000000 | wait 0x40060c; 0x400208 | BLCG: neither touches 0x400088 on GP106 — consistent |
| G12 | bundles: 0x400204 only on change, 0x400200=addr; addr==0xe100 → full `_nv033729rm`; else poll **0x400700 bit 2** (skipped if GPU+0x90e/+0x4de2) | same, but polls 0x40060c bit0 after 0xe100 **and** then 0x400700 bit 2 | wait idle in 580 also checks FIFO engine status, and only polls 0x40060c while 0x409b00 bit31 set and PMC 0x200 bit 12 set |
| G13 | +0x1148 empty; +0x1238 empty; 0x400208=0; **wait idle**; +0x1248(1) empty; 0x404154 = saved | 0x400208=0; restore | #545 omits wait idle before restore |
| G14 | method init (0x40448c on change, 0x404488 = 0x80000000\|addr, class-filtered) | same, unfiltered | — |
| G15 | +0x1140 → 0x56 (no write); +0x1008; +0x1428 empty; `_nv051498rm`; wait idle | 0x419a3c &= ~0x14, 0x408840 &= ~3 (if chip flag), wait | **#545-only** 0x419a3c / 0x408840 writes |
| G16 | save: method 9, mailbox ok 1 / fail 2 | same | — |

## 5. Why golden stalls on GP106 under #545 [I]

1. 580 never re-arms 0x400500 inside the golden path; the only place it writes 0x400500 after Load
   is the GR stall ISR, which first clears `0x10001` and ends by setting it again [D]. Nouveau's
   `gf100_gr_intr` also ends with `0x400500 = 0x10001`. #545 runs without a GR ISR.
2. #545's own comment records that a P106-100 FECS raises a host interrupt during boot (FECS
   mailbox 6 = 0x18), and `verify_context_sizes` acks it by hand without re-arming 0x400500. On
   580 that interrupt goes through `_nv032696rm` (0x400100 bit 19 path, then exit
   `_nv033529rm(…,1)`), so 0x400500 is 0x10001 again before the golden bundles.
3. The best-supported explanation is therefore: on GP106 the boot-time GR interrupt leaves PGRAPH
   FIFO access disabled (cleared by hardware on the interrupt, or by a path that 580's ISR
   reverses). #545 then issues the bundles with access off, and the first GO_IDLE never drains
   (0x40060c stays 1). Re-writing 0x400500 = 0x10001 restores what 580's ISR exit does. That the
   hardware clears 0x400500 on a GR interrupt is not shown here (no transcript of a GP106).
4. Zcull: 580 GP106 writes exactly 4 registers. The extra 0x418990..0x41899c writes in #545 are
   outside anything 580 writes on GP106. What those registers do on GP106 is unknown, so the
   4-register change is a parity fix, and its causal role in the stall is unproven.

Minimal change set to match 580 on this path:

* (a) After the FECS boot-interrupt acknowledgement in `verify_context_sizes` (or wherever a GR
  stall interrupt is acknowledged), do what the ISR exit does: `0x400500 |= 0x10001`. This is
  better than an unconditional write at golden start, and the contributor's write is equivalent
  when no interrupt is pending.
* (b) Zcull map: write 4 registers 0x418980..0x41898c on GP10x (`_nv033418rm`). Do not write
  0x418990+.
* (c) Ordering parity: `_nv033729rm`-style wait idle before ctxsw reset, before sw_ctx, before
  `0x400208 = 0x80000000`, and before restoring 0x404154. After a 0xe100 bundle use the wait-idle
  only, and after other bundles poll 0x400700 bit 2.
* (d) Values and extra writes: FECS method 0x21 data 0x3fffffff. Add the +0xbb0 TPC +0x484 bits
  10:8 RMW. Drop the 0x40802c, 0x419a3c and 0x408840 writes, which 580 has no immediate writer for
  on this path. Load entry should clear only bit 0 of 0x400500.

Not established: GP106 Falcon-object HAL (FECS +0x80/GPCCS +0x98), KGRCTX +0x168 (global
buffer register values), +0xe98 / +0x1008 sub-slots, and the GPU property identities behind
`gpu+0x420(0x14/0x17)`. None of this was executed beyond the HAL selection, and nothing ran on
hardware.
