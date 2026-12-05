# GP106 M2: GR / CE / engine controls vs stock 580.178.04 (REA)

Scope: payload.txt rows `0x2080121b`, `0x20801227`, `0x20802a0a`, `0x20800170` (and the
`0x2080012f` / `0x2080014b` status rows). Offline only; nothing ran on hardware.

Tags: [D] disassembly read (objdump listing of nv-kernel.o_binary sha256 5269a23f…6f4b),
[E] original instructions executed under Unicorn, [O] GTX 1060 stock capture
(`lab-results/20261204-221741-stock-capture/cap-cuda_basic.jsonl`), [I] inference.

Unicorn harnesses used (scratch, not committed): the GR HAL setter run of
`tools/gp106/gr_hal.py` for chip HAL indexes 0x1d..0x23 (GP100..GV100; GV100 reproduces
`reports/native-gr-hal-selection.json`), the same `select()` started at other binders
(`_nv005954rm` OBJCE, `_nv005904rm` KernelCE: GV100 reproduces the bindings named in
`analysis/closed-driver-580/rmapi-implementation-notes.md`), and a leaf runner for the
property initializers `_nv005782rm` (Graphics) and `_nv005813rm` (OBJCE), fill 0x00 and 0xa5,
RM variants 2 and 3 (identical).

## 1. 0x2080121b GR_GET_GLOBAL_SM_ORDER

| Function | Address | Finding | Tag |
|---|---|---|---|
| `_nv058169rm` | 0x6b58a0 | kernel handler: copies KernelGraphics static info (+0x1c0): numSm `+0x1108` (> 0x200 -> 0x2e), numTpc `+0x110a`, 9 x u16 per SM from `+0x28` | [D] |
| `_nv057938rm` | 0x619940 | physical 0x20800a23 (0x8720 B = 8 x 0x10e4): non-MIG calls Graphics+0x10d0 | [D] |
| Graphics+0x10d0 `_nv032933rm` | 0x662cd0 | per GRinfo+578 record (0x24 B): w0 = +0, w1 = Graphics+a90(gpc, +4), w2 = +8, w3 = +c, w4 = +10, w5 = +14, w6 = +20, w7 = Graphics+a98(gpc), w8 = +4; count `_nv033069rm` = c90 x ef8; numTpc counts +8 == 0; stops at +10 == 0xff | [D] |
| Graphics+0xb18 | — | GP100..GP108 bind `_nv033219rm`, GV100 `_nv033220rm` (+0x10d0, +a90, +a98, +c90 identical) | [E] |
| `_nv033219rm` | 0x662290 | candidates = union of PPC masks of the first record+c units (`_nv032996rm`; GV100 uses +8); per round first best `_nv033477rm` score (`jle` skip), stores +0 gpc, +4 tpc, +8 = 0, +c = round, then a90 position; clears the kept bit | [D] |
| Graphics+a90 `_nv032985rm` | 0x662ed0 | position = TPCs of earlier PPC units + popcount(mask below bit) | [D] |
| Graphics+a98 `_nv033022rm` | 0xc10670 | `xor eax,eax; ret` | [D] |
| Graphics+ef8 `_nv033076rm` | 0x633b30 | returns 1 (one SM per TPC) | [D] |
| Graphics+a88 `_nv033407rm` (GP10x) | 0x6625d0 | writes TPC+698, GPC+c10+4*pos, TPC+088 = SM id at the **a90 position** | [D] |
| Graphics+a80 `_nv033309rm` (GP10x) | 0x66d1f0 | 0x405b60.. = ((gpc<<4)&0xff \| tpc&0xf) per SM from record +0/+4; 0x405ba0.. slot gpc + GPU+420(0x14)*((tpc>>2)&1), lane tpc&3 | [D] |

[O] stock: (gpc, local TPC, 0, SM, 0,0,0,0, record+4) = (0,0..0), (1,0..0), (0,2..1), (1,2..1),
(0,4..2), (1,4..2), (0,1..3), (1,1..3), (0,3..4), (1,3..4); numSm = numTpc = 10.
nvdriver before: round robin with local TPC = round index and word 8 = 0.

[I] The positions 0,2,4,1,3 for record+4 = 0..4 hold only for PPC masks {0x9, 0x12, 0x4}
with three units; this also shows GPU+420(0x1c) >= 3 on GP106. The PPC mask registers of this
board were not logged; the bring-up reads them (`Topology::read`, GPC+c30+4n).

Change: `gpu::gr_init::pascal_sm_ids` implements `_nv033219rm` with the existing
`_nv033477rm` / a90 code (refactored to a compact `Units` view; GV100 `sm_ids` unchanged and
its oracle test still passes). The rmapi Pascal answer uses the PPC masks the GR bring-up
read (new `GrFloorsweeping::ppc_masks`, 5 bits per unit packed per GPC to keep the bring-up
frame under 1 KiB); without them it keeps the old answer. The kernel GP10x context programming
(`program_context_topology`) now takes the same table, so hardware SM ids and the control
agree: TPC+698/+088 and GPC+c10 at the a90 position (was the round index), dist/GPC-id tables
from record +0/+4 (unchanged values on this board).

## 2. 0x20801227 GR_GET_CAPS_V2

| Function | Address | Finding | Tag |
|---|---|---|---|
| `_nv058160rm` -> `_nv041013rm` | 0x6b52f0 / 0x6b4650 | copies 0x17 bytes from static info +0x10; virtualization-only bit clears | [D] |
| `_nv057934rm` -> `_nv032908rm` | 0x617920 / 0x6175d0 | builder: +0..1 \|= 0x2b0; byte1 \|2, \|6 (Gr+1589), \|8 (+158a), \|0x20, \|0x60 (+158b); byte7 \|1; 0xb \|0x10; 0xc \|1 (+158f); 0xd \|8 (\|0x80 GPU+541e); 0xf, 0x10 = 0x10; 0x12 \|1 (541e) \|0x80 (541d); 0x13 \|0x10 (+159d); 0x14: 15a0 2, 15a1 8, Falcon+1b1 4, 15a9 1, 15aa 0x10, 15b7 0x20, 15be 0x40, 15bf 0x80; 0x15: 541f 8, 159b 0x80, 15b8 1, 15b9 2, 15ba..15bc; 0x16 15d7..15da, 18d4 | [D] |
| `_nv033663rm` | 0x61aa61 | GPU+541b set: Gr+1589 = +158a = 1; clear: Gr+158b = 1. GPU+5419 -> Gr+159d | [D] |
| `_nv005782rm` | 0xc11770 | per chip: GP100 15b7/15be/15bf; GP102/104/106 15b8+15b9; GP107/108 15b9; all Pascal 158f, 159b; GV100 none of 15b7..15bf | [E] |
| `_nv030821rm` | 0x601540 | GPU+541b/541c/541d/541e from fuse ids 0xff00001d/1e/21 and GPU HAL +5a0/+5a8; 5419 `_nv031103rm`; 541f GPU HAL +5b0 | [D], not resolved for Pascal |

[O] stock GP106: `b0 62 00 00 00 00 00 01 00 00 00 10 01 08 00 10 10 00 00 00 04 83 00` =
builder with GPU+541b/541d/541e/541f/5419 clear and Falcon+1b1 set.

Change: `gr_caps_v2_for_arch` for 0x130 builds the bytes from the [E] chip properties and the
SKU properties clear; GV100 keeps its table (which equals the builder with 541b and 541d set).

## 3. 0x20802a0a CE_GET_ALL_CAPS

| Function / slot | GP102..GP108 | GP100 | GV100 | Tag |
|---|---|---|---|---|
| OBJCE+278 | `_nv018881rm`: both BL outputs = 1 | same | `_nv018882rm` | [E] binder `_nv005954rm`, [D] body |
| OBJCE+2a0 | `_nv019004rm` (GRCE shared test) | `_nv019003rm` | `_nv019005rm` | [E] |
| OBJCE+2f0 | `_nv019012rm` returns 0 | same | same | [E], [D] |
| KernelCE+160 | `_nv039700rm` empty `ret` | `_nv039699rm` | `_nv039699rm` | [E] binder `_nv005904rm` |
| OBJCE+45b (BL > 64K) | 1 | 0 | 1 | [E] `_nv005813rm` |

Physical builder `_nv018962rm` (0x165ed0) [D]: byte0 = GRCE \| SHARED \| 0x60 \| (0x80 if +45b);
byte1 = 0x01/0x02 from +278, 0x04 from +462, 0x08 from +2f0. So GP102..GP108: GRCE 0x3e3/0x3e1,
other LCEs 0x3e0. [O] GP106: 0x3e3 0x3e3 0x3e0 0x3e0, present 0xf.

Change: the GP102..GP108 branch of `ce_all_caps_for_arch` (GP100 untouched). The earlier
Tesla P40 (#177) expectation 0x1e3/0x1e3/0x3e4/0x3e8 in `gpu_tests.rs` is not produced by any
GP10x binding (no SYSMEM_READ/WRITE source, PIPELINED_BL always set); the test now asserts the
REA values. If #177 was a real P40 recording, that conflict is open.

## 4. 0x20800170 GPU_GET_ENGINES_V2 (not changed)

[O] stock: 1, 9, a, b, c, 0x13, 0x1b, 0x22, 0x26; nvdriver adds 0x1c, 0x1d (NVENC1/2).
nvdriver's Pascal class database is the GV100 descriptor list (`class_db_gv100`, three
NVENC) minus the display/CE removals. In 580 the list comes from GPU HAL +0x2e0, called by
`_nv031028rm` (0x5da973, stored to GPU+0xd80/+0xd88) [D]; the GP106 binding and table were not
extracted (the GPU-object binder among `_nv0058xx..0060xx` was not identified). Open.

## 5. 0x2080012f / 0x2080014b (not changed)

`0x2080012f` stock 0x56: upstream PR #479 derives it from the VBIOS BIT 'i' ECC gate; not
reworked here. `0x2080014b` stock status 0x57: not investigated.

## Not verified

No hardware run; the kernel SM-id programming change is checked only by build/gate and by
the shared unit-tested table. GPU+420(0x1c) and GPU+420(0x14) for GP10x not executed. SKU
branding (GPU+541b etc.) for Quadro/Tesla Pascal boards is not derived; those boards get the
GeForce GR caps bytes.
