# M9E: GP106 Stock Display Bring-up Decode (Trace 2) & `dp_aux.rs` Fix

Evidence tags:
- **[D]** Disassembly of 580.178.04 `nv-kernel.o_binary` (`nvk580.dis`)
- **[T]** Observed in stock 580.178.04 mmiotrace capture 2 (`~/nvdriver-ref/lab-results/20261206-010556-trace-stock-trace-2-modeset/mmiotrace.txt`, BAR0 `0x80000000`, BAR1 `0x7000000000`, BAR3 `0x7010000000`)
- **[A]** Static analysis of `nvdriver` (`src/nvidia/src/gpu/dp_aux.rs`, `display.rs`, `modeset_ffi.rs`)
- **[I]** Inference from the above

---

## 1. GP10x DP AUX Hardware Block & 580.178.04 REA

### 1.1 HAL Split (`_nv005967rm` at `0xc805f0`) [D]
- 580.178.04 selects the `OBJDPAUX` HAL in `_nv005967rm` (`0xc805f0` [D]) using `[rdx+0x10]` (architecture/HAL index):
  - Index `0x18` (GP100): binds `_nv026137rm` (`0x9bdce0`), `_nv026153rm` (`0x9bd5e0`), `_nv026143rm`, `_nv026401rm` (`max_ports = 4`, `0..=3`).
  - Indices `0x1a..0x1f` (GP102/104/106/107/108) and `0x20..0x3f` bitmask `0x9f8fbef`: binds **`_nv026138rm`** (`0x9bef90`, read), **`_nv026154rm`** (`0x9be780`, write), **`_nv026160rm`** (`0x9bf980`, idle check), **`_nv026402rm`** (`0x9c0120`, IRQ handler), **`_nv026144rm`** (`0x9bfd30`, mode select), **`_nv026272rm`** (`0x9bf9c0`, pad power), **`_nv026351rm`** (`0x9bfe20`, HPD check) (`max_ports = 7`, `0..=6`).
  - Indices `0x40..` (`0x3e0` bitmask): binds `_nv026141rm` (`0x4154c0`), `_nv026147rm` (`0x416450`) — still using `0xd940 + port * 0x50`.
- `nvdriver`'s legacy `0xe400` / stride `0x80` (`NV_PMGR_DP_AUX_BASE`) does not exist in 580.178.04 for GP106 [D]/[A]. `src/nvidia/src/gpu/dp_aux.rs` now gates the `0xd940` / stride `0x50` block on `ArchFamily::Pascal` via `DpAuxLayout::for_family(family)` while preserving the legacy `0xe400` functions for existing non-Pascal callers/tests [A].

### 1.2 Register Map (`base = 0xd940 + port * 0x50`, `port < 7`) [D]/[T]
| Offset from `0xd940 + port*0x50` | Port 0 / Port 2 | Name & Semantics |
|---|---|---|
| `-0x10..-0x04` | `0xd930..0xd93c` / `0xd9d0..0xd9dc` | `DATA_OUT[0..3]` (`_nv026154rm` at `0x9be954..0x9be9bd` [D]) |
| `+0x00..+0x0c` | `0xd940..0xd94c` / `0xd9e0..0xd9ec` | `DATA_IN[0..3]` (`_nv026138rm` at `0x9bf1f6..0x9bf248` [D]) |
| `+0x10` | `0xd950` / `0xd9f0` | `ADDR` (20-bit DPCD or 7-bit I2C address) [D] |
| `+0x14` | `0xd954` / `0xd9f4` | `CTRL` [D] |
| `+0x18` | `0xd958` / `0xd9f8` | `STAT` [D] |
| `+0x30` | `0xd970` / `0xda10` | `HYBRID_PADCTL` (`_nv026272rm` at `0x9bf9c0`, `_nv026266rm` at `0x9bfba0`) [D] |
| Global `0xdc60` / `0xdc68` | — | `INTR_EN_AUX` / `INTR_AUX` (`_nv026402rm` at `0x9c0120`) [D] |

### 1.3 Control, Status, Retries, and Pad Power-Up [D]
- **`AUX_CTRL` (`+0x14`)**:
  - `bits 3:0` (`0x0000_000f`): `TRANSACTLEN` = `len - 1` (`0..=15` for `1..=16` bytes; checked `<= 0x10` at `0x9be816` / `0x9bf013` [D]).
  - `bit 8` (`0x0000_0100`): `ADDRESS_ONLY` (`0x9be9e0` [D]).
  - `bits 15:12` (`0x0000_f000`): `CMD` — `0`=`I2CWR`, `1`=`I2CRD`, `4`=`I2C_MOT_WR`, `5`=`I2C_MOT_RD`, `8`=`AUXWR`, `9`=`AUXRD` (`0x9be945` / `0x9bf114` [D]).
  - `bit 16` (`0x0001_0000`): `TRANSACTREQ` — set to `1` to start (`0x9beaa4`), polled in `_nv013216rm` (`0x9be5c7`) until `0` (`_nv059509rm`/`_nv059505rm` timeout `0x65`) [D].
  - `bits 22:20` (`0x0070_0000`): `MODE` — `0`=`I2C`, `1`=`DP AUX` (`_nv026144rm` at `0x9bfd30`, reflected in `bits 26:24`) [D].
  - `bit 31` (`0x8000_0000`): `RESET` — pulsed `1` then `0` before starting a transaction (`_nv013218rm` at `0x9be6b9..0x9be6e5`, `_nv026154rm` at `0x9bea0d..0x9bea39`) [D].
- **`AUX_STAT` (`+0x18`)**:
  - `bits 7:0`: `REPLY_M` — 1-based byte count returned on `AUXRD`/`I2CRD` (`0` on `AUXWR` ACK) (`0x9bf1cd`, `0x9beb0b` [D]).
  - `bits 11:8` (`0x0f00`): error/timeout flags (W1C); `AUXRD` retries up to `2` times (`[rbp+0x20] = 2` at `0x9bf122`, `0x9bf419..0x9bf459`) [D].
  - `bits 19:16` (`0x000f_0000`): `REPLYTYPE` — `0`=`ACK`, `1`=`NACK`, `2`=`AUX_DEFER`, `8`=`I2C_DEFER`. On `2` or `8`, delays `400 µs` (`_nv049598rm(0x190)` at `0x9be770` / `0x9bee3e`) and retries up to port max defer count (`[r12+port*0x24+0x3b8]`, returning `0x65` when exhausted) [D].
  - `bits 23:20` (`0x00f0_0000`): `AUX_STATE` (`0` = idle, `_nv026160rm` at `0x9bf9a7` [D]).
  - `bit 28` (`0x1000_0000`): `HPD_STATUS` (`1` = plugged; `_nv026351rm` at `0x9bfe60`, checked before every transaction at `0x9beca5` / `0x9bf3f6`) [D].
- **`HYBRID_PADCTL` (`+0x30`)** (`_nv026272rm` at `0x9bf9c0` [D]):
  - Power-up (`r13b == 0`): set `bit 0` (`| 0x1`), then clear `bit 1` and set `bits 15:14` (`(& !0x2) | 0xc000`). Observed on port 0: `0x23a2 -> 0xe3a1` [T].
  - Power-down (`r13b != 0`): clear `bit 0`, then clear `bits 15:14` and set `bit 1`.

---

## 2. Trace 2 AUX Traffic Decode (DP-2, Port 2) [T]

Decoded with `tools/gp106/dp_aux_decode.py` (`293` total AUX transactions, all `ACK` on Port 2):
1. **LTTPR Probe (`0xf0000`, 10 bytes):** All `0x00` -> no LTTPR present.
2. **DPCD Receiver Capabilities (`0x00000..0x0000f` & Extended `0x02200..0x02211`):**
   - Base (`0x00000..0x0000f`): `12 14 c4 81 01 00 01 c0 02 02 06 00 00 00 80 00` -> DPCD `1.2`, `MAX_LINK_RATE = 0x14` (5.4 Gbps HBR2), `MAX_LANE_COUNT = 0xc4` (4 lanes, TPS3 + enhanced framing), `MAX_DOWNSPREAD = 0x81` (SSC + TPS4), `TRAINING_AUX_RD_INTERVAL = 0x80` (extended receiver caps present).
   - Extended (`0x02200`, `0x02201`, `0x02206`): `DPCD_REV_EXT = 0x14` (DP 1.4), `MAX_LINK_RATE = 0x1e` (8.1 Gbps HBR3), `0x02206 = 0x01`.
3. **EDID (`I2C 0x50` + E-DDC segment `0x30`, no raw bytes stored):**
   - Read in 16-byte chunks via `I2C_MOT_WR` (offset) + `I2C_MOT_RD`/`I2CRD` (`0x50`), plus segment `0x01` on `0x30`.
   - Total `384` bytes (`EDID 1.4`, `ext_blocks = 2`, base checksum valid), manufacturer `GSM`, size `80x33 cm`, preferred mode **`3440x1440@60.00Hz` (`pclk = 429,700 kHz`)**.
4. **Link Training Sequence (`20.68 s`, `23.32 s`, and final `23.40 s`):**
   - `20.68 s` & `23.32 s`: initial link trains at `0x1e` (HBR3 8.1 Gbps) x4 (`0x84`).
   - Final modeset (`23.40 s`):
     1. `LINK_BW_SET (0x00100) = 0x14` (5.4 Gbps HBR2), `LANE_COUNT_SET (0x00101) = 0x84` (4 lanes + enhanced framing).
     2. **Clock Recovery (CR):** `TRAINING_PATTERN_SET (0x00102) = 0x21` (TPS1, scrambling disabled), lanes `00 00 00 00` -> `ADJUST_REQUEST = 11 11` -> `TRAINING_LANE0..3_SET = 01 01 01 01` (swing 1, pre-emph 0) -> `ADJUST_REQUEST = 22 22` -> `02 02 02 02` (swing 2, pre-emph 0) -> `LANE0_1_STATUS = 11 11` (`CR_DONE` on all 4 lanes).
     3. **Channel Equalization (EQ):** `TRAINING_PATTERN_SET = 0x07` (TPS4), `TRAINING_LANE0..3_SET = 02 02 02 02` -> `LANE0_1_STATUS = 77 77`, `LANE_ALIGN_STATUS_UPDATED = 0x80`, then `0x81` (`INTERLANE_ALIGN_DONE`).
     4. **Complete:** `TRAINING_PATTERN_SET = 0x00`.

---

## 3. EVO Side & Answers to M9A Unknowns [T]/[D]

1. **Display Instance Memory & DPU (`m9a` #3):**
   - `NV_PDISP_FE_INST_MEM0` (`0x610010`) = `0x17ffe09` (top of 6 GiB VRAM, `0x1_7ffe_0000`, 128 KiB).
   - **DPU (`0x627000`) IS booted** during init (`18.51 s`): `0x627100 = 0x4` (reset), `0x6271c0/c4` (DMEM bootstrap), `0x627130 = 0x2` (`CPUCTL_ALIAS` start).
2. **VRAM vs. Sysmem Scanout (`m9a` #5):**
   - **Scanout & display surfaces are in VRAM** (mapped via **BAR1** `0x7000000000`, `5,315` writes observed at `20.334..20.744 s` in offsets `0x90000..0x310ffc`, alongside `839,224` BAR3 writes).
3. **EVO Channel Setup (`0x64xxxx`) & `SUPERVISOR_1/2/3` VPLL/SOR Order (`m9a` #2):**
   - Core (`0x640000`), Base (`0x644000`, Head 3), Overlay (`0x648000`, Head 3), and Cursor (`0x654080/84`, Head 3) are active for DP-2.
   - During Core `UPDATE` (`0x640000 = 0x2a4`, `20.744 s`), RM services **`0x6100ac`** (`SUPERVISOR_1 -> 2 -> 3`) in strict order:
     1. **`SUPERVISOR_1` (`0x6100ac = 0x1`):** Clears `0x619494 = 0x0`, channel ctl `0x610798/f98/1798/1f98 = 0x0`, `0x617e18 = 0x80200009`, supervisor latch `0x6101d4.. = 0x0` and `0x6101d0 = 0x80000000`.
     2. **`SUPERVISOR_2` (`0x6100ac = 0x2`):** Programs **Head 3 VPLL** (`0x615940/44/4c/50 = 0x1fa50000 / 0x35e02 / 0x900`), **Head 3 RG/clk** (`0x613300 = 0x03d17080`), **SOR2 / DP link** (`0x617e00 = 0xf4101`, `0x617ef0 = 0x80000001`), **SF0..2** (`0x620018/28/34..`), and `0x62502c = 0x8000f000`.
     3. **`SUPERVISOR_3` (`0x6100ac = 0x4`):** Updates `0x617e18 = 0x80200001`, IMP/mempool (`0x619e04..0x619e3c`), and `0x61008c = 0x1`.
   - SOR2 DP lane drive/padctl (`0x61d110/18/20/2c/30`) and TPG (`0x61d1e0`) are driven around DP AUX link training (`20.730..20.737 s`, `23.31..23.45 s`).

---

## 4. First Live GP106 Modeset Slice Plan (Opt-In)

Building on `m9a-display-rea.md` §3 and the decoded trace-2 sequences:
1. **Wire Pascal `dp_aux.rs` (`0xd940` + `port * 0x50`)** into `NV0073` (`GET_CONNECT_STATE` `0x00730108`, `SPECIFIC_GET_EDID_V2` `0x00730245`, `DP_CTRL` `0x00731343`) using `dp_aux_pad_power`, `dp_aux_set_mode`, `dp_aux_is_hpd`, and `dp_aux_read_for_family` / `dp_aux_write_for_family`.
2. **Display Init & `dispInstMem`:** Allocate 128 KiB `dispInstMem` in VRAM (`0x610010 = (addr >> 12) << 8 | 0x9` or `0x610014`), boot DPU (`0x627000`) if required by RM/HDCP, and wire `SUPERVISOR_1/2/3` (`0x6100ac`) IRQ handlers.
3. **VRAM Scanout (`BAR1`) + EVO Channels:** Support `RmAlloc` (`0x9870`, `0x9571`, `0x987d`, `0x927c`, `0x917a`) and `RmMapMemory` (`0x640000 + ch*0x1000` + `BAR1` VRAM scanout buffer).
4. **SOR2 + VPLL3 + Link Training:** Implement `DFP_ASSIGN_SOR` (`0x00731152`), `SUPERVISOR_2` VPLL (`0x614140 + head*0x800`) + RG (`0x613300`) + SOR2 (`0x61d000..`) programming, and `DP_CTRL` CR/EQ link training.
5. **Gate behind opt-in module param** (e.g. `gp106_display=1`) and verify offline with `tools/gp106/dp_aux_decode.py` before any VFIO guest run.
