# Stock 580.178.04 under in-guest mmiotrace — capture 1 (2026-12-06)

Evidence category: **[T] observed original behaviour** (stock driver on this board, disposable VFIO guest, tracing
approved by the user on 2026-12-05). The trace itself stays outside the repo:
`~/nvdriver-ref/lab-results/20261206-010146-trace-stock-trace-1/mmiotrace.txt` (3,919,421 lines, 152 MB; ring
buffer reported no lost events; host taint unchanged at 14336, both functions back on vfio-pci).

## Capture

| Phase (MARK) | Lines | Content |
|---|---:|---|
| modprobe | 0 | module load only: 580 initialises the GPU at first open, not at load |
| smi_q | ~1.05 M | first open: full RM init (PMU/SEC2/ACR, PMU table uploads, PMGR load) + `nvidia-smi -q` |
| smi_power | ~0.94 M | a second full init (nothing holds the GPU open between nvidia-smi runs) + power/clock query |
| cuda | ~0.99 M | init + `gp106_baseline 2` (P8 -> P0 memory switch) |
| smi_after | ~0.94 M | init + power/clock query after load |
| modeset | 0 | **not captured**: nvidia-modeset/nvidia-drm were auto-loaded at 12.2 s with nvidia, without modeset=1, so the later `modprobe nvidia-drm modeset=1` was a no-op. Fixed in the trace arm (blacklisted auto-load, `-vga none`, `LAB_MODPARAMS="phases=modeset"`); see capture 2. |

Guest PCI view: GPU BAR0 at 0x81000000; the BAR2 window used for instance memory and the PMU super-surface is PCI
BAR3 at 0x7010000000 (most of RM's writes, ~830 k per init).

## PMU command transport [T]

- Two FBQ command queues in the super-surface, both 16 x 0x800-byte elements: one posted through `0x10a4a0`
  (element 0 at BAR3 0x701000a200), one through `0x10a4a4` (element 0 at BAR3 0x7010012200). With
  `pmu_fbq.rs`'s layout (HPQ +0x200, LPQ +0x8200) both give a super-surface base of BAR3 0x701000a000.
- Element layout as written by stock: `+0x0` element index (u32), `+0x4` total bytes (u16); `+0x8` the 0xc-byte
  command header `unit, size=0xc, ctrl=1, seq, …, request offset 0x14`; payload from `+0x14`.
- Message queue head/tail `0x10a4c8/0x10a4cc` as in nvdriver.
- Per init, stock posts about 136 commands. Units seen (per init): 0x02, 0x03, 0x06, 0x0f on the 0x10a4a0 queue;
  0x04, 0x08, 0x0a, 0x0c, 0x0d, 0x0e, 0x11, 0x12, 0x13, 0x14, 0x18 on the 0x10a4a4 queue.

## PMGR (unit 0x18) wire order, first init [T]

| Time | seq | Payload head (`00 18 op 00 1b …`) | Body |
|---|---:|---|---|
| 18.488 | 5 | op 0 | group word 0x2a, total 0x38 |
| 18.492 | 6 | op 0 | 0x26, total 0x58 |
| 18.523 | 7 | op 0 | 0x27, total 0x418 |
| 18.538 | 8 | op 0 | 0x28, total 0x178 |
| 18.563 | 9 | op 0 | 0x29, total 0x208 |
| 18.604 | 27 | op 4 | populated (0x2004005d, …), total 0xe8 |
| 19.381 | 19 | op 2 | total 0x28 |
| 20.858 | 43 | op 0 | 0x128, total 0x88 |
| 21.071 | 62 | op 3 | total 0x24 |

Super-surface ranges written before each PMGR post (first init; `tools/gp106/pmgr_regions.py`; offsets from the
super-surface base):

| PMGR command | Data written since the previous post |
|---|---|
| op 0, 0x2a | +0x1b6e0..+0x1b704 |
| op 0, 0x26 | +0x1b0d0..+0x1b104, +0x1b140..+0x1b150 |
| op 0, 0x27 | +0x132b0..+0x132fc, +0x14680..+0x146a8, +0x14a70..+0x14a8c, 1 more |
| op 0, 0x28 | +0x203b0..+0x20419, +0x20530..+0x20558, 24 more ranges |
| op 0, 0x29 | +0x1bcf0..+0x1be10, 46 more ranges |
| op 4 | none (payload carries the data) |
| op 2 | none |
| op 0, 0x128 | +0x38690..+0x386a0, +0x392a0..+0x392ac |
| op 3 | none |

**Stock's PMGR group data vs the m5b3 oracle [T]/[E].** The super-surface offsets m5b/m5b3 derived match the trace
exactly (0x2a @0x1b6e0, 0x26 @0x1b0d0, 0x27 @0x132b0, 0x28 @0x203b0, 0x29 @0x1bcf0). Hashing what stock wrote into
each region at post time:

| Class | Stock SHA-256 prefix | m5b3 oracle (Unicorn, board VBIOS) | Differing bytes |
|---|---|---|---:|
| 0x26 equations | `eba430e30711` | `eba430e30711` | 0 (bit-exact) |
| 0x28 topology | `c6034bb0db97` | `c6034bb0db97` | 0 (bit-exact; sent twice, the second time with word 0x128) |
| 0x2a I2C devices | `1b9b32fb5eab` | `94ee4a713c5d` | 7: +0x06..+0x08, +0x10 (stock 0x4e), +0x16..+0x1c (stock `80 00 28 0c 00 00 02`) |
| 0x27 sensors | `034018d269b4` | `2f5a01fc8e98` | 13: +0x0c..+0x12, +0x40, +0x13e4..+0x13e7 (`08 00 00 b0` vs `07 74 00 00`), +0x13f1, +0x17d4..+0x17d7, +0x17e1 |
| 0x29 policy | `ddfbc41203ed` | `0ec65f0607a0` (policy fixture) | 10: `0x0194` at +0x184/+0x19e4/+0x1bc4/+0x1da4, byte 2 vs 1 at +0x1ae5/+0x1cc5 |

[E]/[T] So the serializers reproduce stock exactly where the oracle's inputs are real (0x26, 0x28). The remaining
differences sit in fields the oracle fed from dry fixtures (no GPIO pins/routes installed, synthetic primary/secondary
routes, policy fixture). [I] 0x2a's stock record looks like a populated I2C power-sensor device (type 0x4e, address
byte 0x80). These 30 bytes are the exact target for T-M5B4: derive the real GPIO/I2C/route inputs from 580 + VBIOS
until the oracle reproduces stock's bytes.

[I] The op-0 commands carry little inline data; the group contents are presumably in super-surface regions written
just before each post (to be attributed). This is the post-boot PMGR order that T-M5B3 could not establish
offline; it still has to be matched against the m5b/m5b2/m5b3 REA (BOARDOBJ_GRP_CMD layout, PMGR_LOAD) before any
implementation.

## PMU SEQ scripts (unit 0x02) and the memory-clock switch [T]

Each init posts five unit-0x02 commands on the 0x10a4a0 queue (payload `01 02 00 00 1b …`, the dword at payload
+0x18 is the script length, +0x1c = 0x38). The script itself is in the super-surface at +0x206f60 (as in #476),
read here from the BAR3 image at post time (`tools/gp106/seq_dump.py`; scripts saved next to the trace in `seq/`,
not in the repo). Lengths per init: 0x2d8/0x288, 0x2c4, 0x498/0x488/0x490, 0x404, 0x2c4.

The `cuda` phase has one extra script (36.27 s, seq 40, 0x31c bytes): [I] the P8 -> P0 memory-clock switch. It is a
stream of `(size << 16) | opcode` records. Observed opcodes, semantics [I] from the arguments:

| Opcode | Arguments seen | Reading |
|---|---|---|
| 0x21 | (reg, value) pairs | register write list: FBPA `0x9a0xxx` (refresh/timing `0x9a0910/0x9a0914`, GDDR5 MRS through `0x9a0200 = 0x828f1000 / 0x028f1000`, `0x9a0090`, `0x9a0824`), PLL `0x1320xx` (REFMPLL/DRAMPLL coefficients) and `0x1373xx` |
| 0x2e | 0x3e8, 0x7d0 | delay (µs?) |
| 0x15 | reg, mask 0xf, value, timeout 0x7a120 | poll, e.g. `0x900974 + 0x4000*i` for 3 FBPs |
| 0x13 | 0x12c | wait |
| 0x0b, 0x20, 0x22, 0x34, 0x14, 0x16 | small immediates | control / end (0x16 last) |

Emitters [D] (callers of the shared append helpers `_nv056244rm`/`_nv056245rm` with the opcode in ecx/r8d):
0x0b `_nv056264rm`; 0x13 `_nv056267rm`/`_nv056270rm`; 0x14 `_nv056268rm`; 0x15 (preceded by 0x01/0x02)
`_nv056263rm`; 0x16 `_nv056265rm`; 0x20 `_nv056266rm`; 0x21 `_nv056272rm` (WRITE_REG); 0x22/0x23 `_nv056260rm`;
0x2e `_nv056269rm`; 0x34/0x35 `_nv056261rm`; 0x41/0x42 `_nv056236rm`/`_nv056237rm`; 0x43 `_nv056259rm`. Record
format: `(word_count << 16) | opcode`, word_count including the header. Op 0x00 (2 words, args 0x20000/0x2/0x0,
just before each poll) has no emitter identified yet. The clock builders calling them: `_nv020814rm` (0x22d770: 79
WRITE_REG, 10 delays, 0x16, 0x13) and `_nv020817rm` (0x231bd0: 56 WRITE_REG, 8 delays), with the PLL helpers
`_nv012780rm`/`_nv012781rm` (REFMPLL source mux 0x1373f4), `_nv020830rm` (DRAMPLL 0x132000/04) and `_nv020853rm`.

Structure of the P8 -> P0 script (`tools/gp106/seq_decode.py`), [T] content, [I] reading:
1. 0x14 (0x10200, 0x2b5f070); 0x0b/0x22 save `0x62c040`, `0x616340` (display) into slots 0xa/0xb; 0x34 0xc; 0x20 (1, 0).
2. DRAM to idle: `0x9a0910/14` (refresh), `0x9a0210`, `0x9a0310`, GDDR5 MRS via `0x9a0200 = 0x828f1000 / 0x028f1000`,
   `0x9a0090`, 1 ms delays (0x2e 0x3e8).
3. Clock switch: `0x9a0698/069c/0824`, `0x100750`, REFMPLL source mux `0x1373f4` and coefficients `0x13202x/0x13203x`,
   lock poll `0x137390`; DRAMPLL `0x132000/04` and its poll.
4. Bring-up: `0x1373f4/0x1373ec`, `0x9a0824`, `0x9a1f34/38`, `0x9a0d34`, waits (0x13 0x12c), `0x9a065c`, `0x9a08e0`,
   `0x9a0090`, MRS again, new refresh `0x9a0978`, `0x9a0910/14 = 0xa40e0000`.
5. Training/settle: poll `0x900974 + 0x4000*i` (3 FBPs; mask 0xf, timeout 0x7a120); final `0x9a0800`, `0x9a0910/14`.
6. Restore: 0x20 (0, 0), 0x34 0xd, `0x62c000 = 0x0f0f0f00`, end 0x16.

This script is an output of RM's script builder for this board (VBIOS memory clock/timing tables, M token; see
m7a-mclk-rea.md). It is **not** to be replayed as captured bytes: it is the bit-exact oracle for implementing the
builder from the REA (T-M7B), and each opcode's meaning must still be confirmed against the 580 builder functions.

## Checklist values for other reports [T]

Register reads by stock (capture 1 unless noted). Stable across all four inits unless noted.

| Register | Value(s) | For |
|---|---|---|
| `0x100ce0` (FB size/config) | `0x307` (decodes to 0x30 << 27 = 6 GiB) | m2g heap placement (the oracle used synthetic `0x6a`) |
| `0x12006c` (LTC count word) | `0x6` | m2g (as fixtured) |
| `0x17e3f4` (comptag geometry) | `0x221b000c` | m2g (synthetic was `0x401c0002`) |
| `0x2a78` (fault buffer entries) | `0x1200` | m2g (synthetic was `0x1000`) |
| `0x2008` | `0x1000` | m2g placement chain |
| `0x104028` | `0x7` | m2g placement chain |
| `0x100a0c`, `0x100e34`, `0x100e48` | not read by stock on GP106 | the oracle's chain keys come from the V100 fixture |
| `0x9a0590` (RAM type producer) | `0x3000204` | m2g DRAM-extra branch, m7a |
| `0x9a0200` | `0x28f9800` (24 reads), `0x28f1000` (5) | m7a (MRS-related; values before/after the switch) |
| `0x9a0204` | `0x266a000` | m2g/m7a |
| `0x100cd0` (VPR, indexed) | `0x2a`, `0x1ffff000`, `0x1` | m2g protected ranges |
| `0x100cd4` (WPR, indexed) | `0x80000c1`, `0x80000c0`, `0x17f2003` | m2g protected ranges (selector sequence to be decoded) |
| `0x610018` (NV_PDISP_FE_IP_VER, capture 2) | `0x02080000` | m9a: confirms DispIpHal index 7 (was [I]) |
| `0x21c04` (display fuse, capture 2) | `0x0` | m9a: display present |

Capture 2's guest has BAR0 at 0x80000000 (no emulated VGA), capture 1's at 0x81000000.

## Reproduce

```sh
T=~/nvdriver-ref/lab-results/20261206-010146-trace-stock-trace-1/mmiotrace.txt
python3 tools/gp106/mmiotrace_analyze.py phases $T
python3 tools/gp106/fbq_decode.py $T 0x81000000 0x7010012200 0x701000a200 > fbq.txt
mkdir -p seq && python3 tools/gp106/seq_dump.py $T seq
python3 tools/gp106/seq_decode.py seq/seq-14-cuda-*.bin
```

## Next

1. Attribute the super-surface regions each op-0 PMGR command refers to, and decode them against m5b3's group
   layouts (80/180/200 W limits etc.); match op 4/2/3 to PMGR_LOAD / the power-monitor start (T-M5B3).
2. The memory clock switch in the `cuda` phase: SEQ unit commands and the FBPA/PLL register writes (T-M7A).
3. Display: decode capture 2 (below): EVO core/head/SOR programming, DP AUX (DPCD, EDID) and link training.
4. The m2g/m2h checklists: `mmiotrace_analyze.py checklist` output (33 k lines) to be read against each report.

## Capture 2 — display bring-up only (2026-12-06)

`~/nvdriver-ref/lab-results/20261206-010556-trace-stock-trace-2-modeset/mmiotrace.txt` (2,561,361 lines; no overrun,
no dropped events). `LAB_MODPARAMS="phases=modeset"`: nvidia + nvidia-uvm loaded, then `modprobe nvidia-modeset` and
`modprobe nvidia-drm modeset=1 fbdev=1` inside MARK modeset .. modeset_settled (2.51 M lines). [T] Result: stock
lights the DisplayPort monitor on **card0-DP-2 at 3440x1440**; DP-1, DP-3, DVI-D-1 and HDMI-A-1 report disconnected;
fbcon moves to nvidia-drmdrmfb (fb0). The EDID was not saved (sysfs reports size 0, so the `-s` test skipped it;
fixed in guest-test.sh), but the EDID read crosses DP AUX inside the trace.

### Display: DP AUX register block [T]

During the capture-2 bring-up stock drives DP-2 through **AUX port 2**, consistent with the board data: DP-2 is DCB
paths 3/4 with I2C index 8, and CCB entry 8 = `0x10000048` is I2C port 8 (bits 4:0) and AUX port 2 (bits 9:5), the
CCB 4.1 rule of T-M9C. The AUX block observed is **base `0xd940 + port*0x50`** (port 0 at 0xd940, port 2 at 0xd9e0):

| Offset | Observed use |
|---|---|
| +0x00..+0x0f | data (four dwords read after a read completes) |
| +0x10 | transaction address (e.g. DPCD 0xf0000, then 0xe000d) |
| +0x14 | control: bit 16 set to start and polled until clear; bit 31 set and cleared around transactions; low nibble = length - 1 (9 for a 10-byte read) |
| +0x18 | status/reply (0x1000000a after the 10-byte read; 0x10000000 idle) |
| +0x24 | 0x7d000fa (written to 0 then back on every port at start) |
| +0x28 | 0xfa / 0x100fa toggled around transactions |
| +0x2c | 0xc80 |
| +0x30 | pad/enable control 0x23a2 / 0x23a3 / 0xe3a1 / 0xe3a0 |
| +0x3c | 0/1 handshake |

[A] nvdriver's `gpu/dp_aux.rs` uses `NV_PMGR_DP_AUX_BASE = 0xe400`, stride 0x80, ADDR +0x20 / CTRL +0x24 /
STAT +0x28: that does not match what stock does on GP106 (stock touches 0xe600-0xe61c only 15 times). [D] The block
is 580's: `_nv026138rm` (AUX transaction; reads the four data dwords at `port_off + 0xd940/0xd944/0xd948/0xd94c`
through `_nv053907rm` after capping the length at 0x10, 0x9bf1dc..0x9bf248), and `_nv026154rm`, `_nv026160rm`,
`_nv026402rm`, `_nv013216rm` use `port_off + 0xd950` (address), `+0xd954` (control), `+0xd958` (status). The control
bit meanings above are still [I] from the access pattern; derive them from these functions before M9 uses them
(T-M9E), and find the HAL split that selects this block on GP10x versus the 0xe400 block.

