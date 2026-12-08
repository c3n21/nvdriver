# M9F: GP106 stock display bring-up, capture 2

**[T]** Stock 580.178.04, capture `20261206-010556-trace-stock-trace-2-modeset`, guest clock seconds. Window: `MARK modeset` at **11.572229** (line 35) through `MARK modeset_settled` at **35.920360** (line 2,510,143), 2,510,107 intervening lines. The captured trace reported no lost events. Captured guest sysfs shows **card0-DP-2 connected/enabled at 3440×1440**, with `nvidia-drmdrmfb`. **[I]** below denotes interpretation, not a decoded DMA write or verified hardware requirement.

## Ordered sequence

| Time (s) | Observed event [T] |
|---|---|
| 12.74–13.25 | Initial display reads include DPU status and the Core head register view. The first completed AUX request starts at **13.223277** (port 2, LTTPR capability probe). Stock writes display instance memory `0x610010 = 0x017ffe09` at **13.249932** (m9e identifies the backing VRAM as `0x1_7ffe_0000`). |
| 18.512272–18.517296 | DPU boot: `0x627100 ← 4` (reset), **2** writes to DMEM control `0x6271c0` and **29** to data `0x6271c4` before `0x627130 ← 2` (start). The full phase has 124 DPU reads and 93 writes, including later DMEM traffic unrelated to that boot burst. This establishes that stock boots the DPU, not that a basic scanout requires it. |
| 20.330523–20.380554 | Hardware setup of **9 DMA slots** (one Core, four Base, four Overlay) and **8 PIO slots** (four immediate Overlay, four Cursor). Core programs `0x611494/98/9c = 0x101/0x10000/2`, writes `0x610490 = 0x490500b9`, initializes USER PUT to 0, then writes `0x610490 = 0x01000013`. First nonzero Core PUT is `0x38` at **20.334724**; channel-event bit 0 is acknowledged at **20.334837**. Other DMA slots follow the same register stride, with a final control write `0x13`. PIO slots write `1` to their corresponding control registers. These are hardware setup writes, not the software `RmAlloc` calls. |
| 20.597508 | BAR1 map 55 for `+0x320000`, length `0x12fc000`, is the scanout-sized mapping. **[I]** Size corresponds to 1440 × 13,824-byte rows (3,456 pixels at four bytes/pixel), consistent with the final mode and pitch alignment; see the scanout evidence below. |
| 20.637326–20.654903 | Core PUT `0xd0`, Overlay h0 `0x68`, Base h0 `0x78`; then the **first** SUPERVISOR 1→2→3 sweep. No Head 3 VPLL coefficient trio in this sweep. Core channel event acknowledged at **20.654903**. |
| 20.665404–20.737545 | Head 3 VPLL control `0x615940` is written first (`0x02000010`, `0x02000012`); Head 3 RG/clock and SOR2 programming accompany the first two AUX training intervals. DP link trained at HBR3 ×4, then HBR2 ×4. Cursor h3 USER PIO writes `0` to `0x654084` and `0x654080` at **20.670763/20.670771**; their exact fields are not decoded. |
| 20.738984–20.745470 | Core PUT `0x28c`. By **20.740722–20.740851**, the pending Core Head 3 readback already shows the new clock, raster, and viewport (below); pending SOR2 control becomes `0x808` at **20.741308**, while the active copy is still zero at **20.741326**. Core PUT `0x2a4` then appears at **20.744243**, followed by Overlay h3 `0x88` and Base h3 `0x110`. |
| 20.745856–20.761148 | **Second** SUPERVISOR 1→2→3 sweep; this one programs the Head 3 VPLL/RG and SOR2 link state (table below). Active SOR2 control reads `0x808` at **20.758351**. **[I]** This readback and the subsequent active-head timing are evidence of the state transition, not of the unseen order of pushbuffer methods. |
| 20.774476–20.807438 | Core PUT `0x2b4`; the **active** Head 3 timing readback now matches pending (**20.776741–20.776924**). Base h3 PUT advances to `0x210` at **20.795440** and Base channel event bit 4 is acknowledged at **20.807438**. No actual surface address, format, or pitch method is visible. |
| 23.320518–23.461677 | A further pair of AUX training intervals, HBR3 ×4 then HBR2 ×4, with SOR2 lane/TPG traffic. Last completed AUX request is `SET_POWER` readback `01` (**23.461677**). No further Core/Base/Overlay PUT writes or `0x6100ac` SUPERVISOR status/ack events in the marked phase. These later trains are not the first scanout programming. |

### SUPERVISOR and VPLL/SOR handoff

The trace shows two sequences of `R,R,W` at `0x6100ac`, with each write echoing the observed bit (`1`, `2`, `4`): **12 reads and six ack writes**. Times below are ack times, and work is summarized in capture order after each ack. Multiple other registers are touched; the complete log retains them without guessing names.

| Stage | First ack | Second ack | Register work [T] |
|---|---:|---:|---|
| 1 (`0x1`) | 20.640121 | 20.745887 | Both clear `0x619494` and four head-channel registers (`0x610798 + head*0x800`) and finish with latch writes including `0x6101d0 ← 0x80000000`. Second sweep also writes `0x617e18 ← 0x80200009` at 20.749722, before the latch write at 20.749845. |
| 2 (`0x2`) | 20.646961 | 20.752675 | Both touch SF0–2 (e.g. `0x620018 + sor*0x800 ← 0x306`) and `0x62502c` (`0x80000000` then `0x8000f000`). The second writes **`0x615950 ← 0x1fa50000` (20.752971), `0x615944 ← 0x35e02`, `0x61594c ← 0x900`**, then SOR2 `0x617e00 ← 0xf4101`, `0x617ef0 ← 0x80000001`, and Head 3 `0x613300 ← 0x03d17080` (20.753317). The `0x1fa50000` coefficient write is to **0x615950**, not `0x615940` (which had earlier control writes). |
| 3 (`0x4`) | 20.651312 | 20.757638 | Both write the IMP/mempool range `0x619e04..0x619e3c` (**20** writes in each sweep). In the second, `0x617e18` steps `0x80200009 → 0x80200001` at 20.757753/20.757780 before IMP; Head 3 interrupt status/mask and head-channel clears follow. The final latch write is at 20.761148. `0x61008c` is the separate channel-event status/ack register, not a fourth supervisor stage. |

### DP training [T]

All **293** decoded transactions are ACK on AUX port 2 (10,103 raw port reads and 3,242 writes). Capabilities, EDID and the training state names are from [M9E §2](m9e-display-trace.md#2-trace-2-aux-traffic-decode-dp-2-port-2-t). The decoded EDID is 384 bytes, with a 3440×1440 ~60 Hz preferred mode at 429.700 MHz. Raw EDID payload is redacted in the event log. Four intervals below count transaction starts between the first `TRAINING_PATTERN_SET ← 0x20` and the final `← 0x00`, inclusive.

| Pattern boundaries (s) | AUX requests | `LINK_BW_SET` write | Rate / lanes |
|---|---:|---|---|
| 20.680451–20.705240 | 27 | 20.682641: `0x1e` | HBR3 ×4 |
| 20.715919–20.736220 | 27 | 20.718370: `0x14` | HBR2 ×4 |
| 23.320518–23.371381 | 31 | 23.324839: `0x1e` | HBR3 ×4 |
| 23.403605–23.450375 | 31 | 23.407929: `0x14` | HBR2 ×4 |

For the last interval, `LANE_COUNT_SET = 0x84` at 23.411300, then TPS1 plus four zero lane bytes at 23.413006. Two adjustments (`11 11`, `22 22`) drive lane writes `01 01 01 01`, then `02 02 02 02`; `11 11` lane status at 23.424617 confirms all four CR bits. TPS4 at 23.428840 yields `77 77` lane status and alignment `0x80 → 0x81` (23.434913 → 23.442366); pattern off at 23.450375. The source-side SOR2 lane and TPG traffic is interleaved with these AUX requests (e.g. `0x61d1e0 = 0x201` at 23.375364, and `0x200` at 23.458211).

### Head 3 timing and scanout [T]/[I]

These are **MMIO reads of the Core method shadow**, not reconstructed pushbuffer packets. The pending bank is `0x660000 + method`, the active bank `0x640000 + method`; Head 3 methods are `0x0400 + 3*0x300 + local`. Values below agree in the recorded pending and active snapshots:

| Head 3 method | Active BAR0 offset | Value | Decode |
|---|---|---|---|
| `RASTER_SIZE` | `0x640d14` | `0x05d412c0` | 4800×1492 totals |
| `RASTER_SYNC_END` | `0x640d18` | `0x0009031f` | H=799, V=9 |
| `RASTER_BLANK_END` | `0x640d1c` | `0x003004bf` | H=1215, V=48 |
| `RASTER_BLANK_START` | `0x640d20` | `0x05d0122f` | H=4655, V=1488 |
| `PIXEL_CLOCK_FREQUENCY` / `_MAX` | `0x640d50` / `0x640d58` | `0x199cb3a0` each | 429,700,000 Hz; ~60 Hz with the totals |
| `VIEWPORT_SIZE_IN` | `0x640db8` | `0x05a00d70` | 3440×1440 |

All **5,315** BAR1 writes are in maps 11 (3 writes, repeatedly polled; notifier-like), 49 (4,096), 51 (192), and 53 (1,024), at `+0x90000..+0x310ffc`. Map 55 is **not** among the write targets: it has **zero R/W records** despite fitting the final mode. [I] The mapping and observed fbcon plus Base h3 commit support a VRAM scanout interpretation; the aperture traffic does not establish which actual CtxDma, offset, pitch, or format the Base channel used. An aperture offset is not a GPU scanout address.

## EVO recovery limits

| DMA USER | PUSH_CFG | Nonzero PUT writes in order (time → value) |
|---|---|---|
| Core `0x640000` | `0x101` | 20.334724→`38`, 20.336231→`48`, 20.623511→`b8`, 20.637326→`d0`, 20.657295→`e0`, 20.738984→`28c`, 20.744243→`2a4`, 20.774476→`2b4` |
| Base h0 `0x641000` | `0x301` | 20.639779→`78` |
| Overlay h0 `0x645000` | `0xb01` | 20.638019→`68` |
| Overlay h3 `0x648000` | `0x1101` | 20.744700→`88` |
| Base h3 `0x644000` | `0x901` | 20.745470→`110`, 20.795440→`210` |

All nine DMA channels initialize PUT to zero, for **22 PUT writes** (9 initialization + 13 advances). Each initial zero PUT read precedes the zero write; **no reads or writes to DMA USER `+0x004` (GET)** occur. The `0x654084` cursor write is not GET. Event status and notifier-like reads cannot stand in for GET or prove which methods consumed each byte range.

**No pushbuffer methods recovered from capture 2.** `[I]` The Pascal Nouveau encoding would read the nine `PUSH_CFG` values as VRAM byte addresses `0x10000, 0x30000, …, 0x110000`. The adjacent 4 KiB BAR1 maps are candidates (e.g. map 12 `+0xa0000` immediately before Core init), not the GPU addresses in `PUSH_CFG`. Even the candidate maps 10–36 contain **no traced writes** other than map 11's three zero writes to the repeatedly read locations. BAR3 is a different aperture (837,314 writes **inside the marked phase**, not 839,224 for the full capture); its other traffic is not a channel-to-ring mapping and no BAR3 ring image is established here. MMIO records are CPU accesses to traced I/O regions, not GPU DMA fetches, aperture translations, or ordinary/cached CPU stores. A packet-shaped word elsewhere in a BAR, or the final values in a method shadow, does not prove a submitted stream. Resolving the streams would require both a verified channel/ring mapping and bytes at submission time.

## Reproduction and names

```sh
T=~/nvdriver-ref/lab-results/20261206-010556-trace-stock-trace-2-modeset/mmiotrace.txt
python3 tools/gp106/display_trace.py "$T" --phase modeset > /tmp/gp106-display-events.txt
python3 tools/gp106/dp_aux_decode.py "$T" --redact-edid
python3 -m unittest discover -s tests/gp106
```

The decoder emits file order (with original line numbers), coalesces identical consecutive **selected reads** with start/end times, and counts the underlying R/W accesses. AUX transactions are annotated at the request line using subsequent completion/reply records within the phase. BAR1/BAR3 MAPs and totals are logged, not unrelated data dumps. For a trace with independently verified ring mappings, `--push-map CHANNEL:MAP_ID` binds a DMA channel to the start of a recorded BAR1/3 map; the CLI does not infer a binding from locality. It requires a known prior PUT and fresh traced bytes for the entire forward byte interval before the next PUT, refuses missing bytes, lost/unmapped state, wrap/reset, and any packet layout other than documented incrementing and non-incrementing method packets. No methods are published from a partially decoded interval. The synthetic tests exercise successful decoding as well as refusal.

Labels cite [M9A](m9a-display-rea.md), [M9E](m9e-display-trace.md), or [`display_channels.rs`](../../src/nvidia/src/gpu/display_channels.rs). Where those do not name a block, public Nouveau Linux v6.12 supplies cross-references: [`gp102.c`](https://github.com/torvalds/linux/blob/v6.12/drivers/gpu/drm/nouveau/nvkm/engine/disp/gp102.c) (`gp102_disp_{core,dmac}_init`, channel IDs, and inherited method table), [`gf119.c`](https://github.com/torvalds/linux/blob/v6.12/drivers/gpu/drm/nouveau/nvkm/engine/disp/gf119.c) (interrupts, shadows, DAC/PIOR method groups and legacy DAC window), [`gk104.c`](https://github.com/torvalds/linux/blob/v6.12/drivers/gpu/drm/nouveau/nvkm/engine/disp/gk104.c) (Core method table), and [`nv50.c`](https://github.com/torvalds/linux/blob/v6.12/drivers/gpu/drm/nouveau/nvkm/engine/disp/nv50.c) (`nv50_disp_dmac_push`, VRAM/aperture encoding and minimum ring size). This does not imply a PIOR or DAC was enabled on GP106. Packet framing and timing field widths follow NVIDIA's public EVO class headers: [`cl987d.h`](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/580.126.09/src/common/sdk/nvidia/inc/class/cl987d.h), [`cl927c.h`](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/580.126.09/src/common/sdk/nvidia/inc/class/cl927c.h), and [`cl917e.h`](https://github.com/NVIDIA/open-gpu-kernel-modules/blob/580.126.09/src/common/sdk/nvidia/inc/class/cl917e.h); method labels use the M9A register subset. Other registers remain `unknown`. No stock binary analysis or new hardware execution was done.
