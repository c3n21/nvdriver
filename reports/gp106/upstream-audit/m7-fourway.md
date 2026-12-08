# M7 four-way comparison: GP106 (ours) vs GP104 #554 vs GP107 volh vs NVIDIA nvgpu

Scope: GTX 1060 6GB, `10de:1c03`, Gigabyte `1458:3716`, GDDR5, PROM `86.06.0E.00.6D`, branch `gp106/dev`
(`/home/zhifan/Downloads/github/nvdriver-gp106`, head `e3a19d30`). Analysis only: no repo file changed, no
hardware, no `/dev/nvidia*`, no module load. `~/gp106-private-fw` and `open-1060` were not read.

Tags: **[D]** code read (repo, nvgpu source, 580 disassembly as recorded in our reports), **[T]** stock trace
(`~/nvdriver-ref/lab-results/20261206-010146-trace-stock-trace-1/`, mmiotrace + `seq/*.bin`), **[E]** emulation
(our Unicorn oracles, as reported) or offline decode runs done here, **[I]** inference.

Working files (scratch, not in the repo): `…/scratchpad/m7four/bins/*.bin` (the 17 nvgpu arrays extracted
byte-for-byte), `dec_*.txt` / `cap_*.txt` (decodes with our `tools/gp106/seq_decode.py`),
`scripts/cmp.py` (normalised record diff), `train_cuda.txt` (pattern-RAM writes from the trace).
nvgpu sources: `…/scratchpad/nvgpu-ref/` (`mclk_gp106.c`, `gpmuifseq.h`, `gpmuif_cmn.h`, `hw_fb_gp106.h`,
`clk_mclk.h`, `pmu_ipc.c`, all OE4T/linux-tegra-4.9 @30a11c940a50, path `nvidia/nvgpu/drivers/gpu/nvgpu/`).

---

## Bottom line

1. **[E] The wire format is the same.** All 17 nvgpu arrays parse cleanly with our `(count<<16)|op` decoder.
   Each one ends in `16 n=2 0` and uses only opcodes `00 01 13 15 16 20 21 2e 34`. The `00/01/15` poll triple,
   `20(1,0)`/`20(0,0)` FB stop, `2e` delays, `13 0x12c` waits and the `0x7a120` / `0xfa00` timeouts are
   byte-identical to ours.
2. **[E] nvgpu's six transitions are the same 580-family builder output for other boards.** Capture 13 has the
   shape of `step28` (LOW→HIGH including the first-time training block). Capture 15 has the shape of
   `step32_ls` (HIGH→LOW) and both end on REFMPLL `0x00043b01`. Capture 14 has no nvgpu counterpart, because
   nvgpu has a single HIGH point.
3. **[T] nvgpu's host side matches 580's host side on our board.** 580 writes `0x137300=0x20000103` before every
   one of the 21 posts and clears `0x132000` bit 1 before the low→high post. It programs the pattern RAM
   `0x9a0918…0x9a096c/0x9a0904` once before the first CUDA post and runs per-row FBIO shadow scripts through
   `0x9a065c` PRIV/SRC. nvgpu does the same four things in `gp106_mclk_init` / `gp106_mclk_change`.
4. **[I] Verdict:** these sources do not replace the 580 builder REA, and none of their data may become ours.
   They cut the remaining builder research to a short list: a trace-backed completion boundary in the oracle
   for captures 14/15/16, the host envelope, and the init-time one-time steps. They also expose two framework
   deviations from stock (queue and flag byte; §B) that should be fixed before any live run.

---

## A. nvgpu scripts against our captures

### A.1 Framing check [E]

`seq_decode.py` decoded every nvgpu array with no `truncated` record, and each ends at its exact length.
Sizes: step28 `0x4e0` (pg418) / `0x4c8` (pg419), step29 `0x424`, step32 `0x414`/`0x444`, step32_ls
`0x3dc`/`0x40c`, step33 `0x380`/`0x328`, step33_ls `0x380`/`0x2f0`. All are below 580's `0x700` limit
(`_nv016035rm` `0xa45ec9`, m7c §1.1).

- `pg419` and `pg419_8606580012` differ only in `0x9a0694` (`0x060c060c` vs `0x06100610`) in step32/32_ls/33/33_ls.
  step28 and step29 are byte-identical between the two (`cmp`). Our captures 12/15/16 write `0x06100610`.
- `pg418 step28` has extra `34 <slot>` records around every phase (slots `0xa`…`0x13`). Compare the plain `34 0xa`
  … `34 0xb` bracket in the pg419 scripts and our `34 0xc` … `34 0xd`.

### A.2 Transition mapping [E]/[I]

Ratio = `difflib` similarity over normalised write/poll records (unicast `0x90{0,4,8}xxx` folded to broadcast
`0x9a0xxx`, display/slot records dropped). The comparison target is `pg419_8606580012`.

| cap | step28 L→H | step29 M→H | step32 H→M | step32_ls H→L | step33 L→M | step33_ls M→L | Reading |
|---|---|---|---|---|---|---|---|
| 01/11 (family 1) | .34/.28 | .33/.34 | .42/.46 | .50/.55 | .55/.69 | **.65/.78** | low-side retune, no PLL coefficient write |
| 02/12 (family 2) | .28 | .34 | .40/.45 | .48/.53 | .58/.66 | **.66/.74** | low-side retune (`0xd630` GPIO + `0x2e 0xfa00`) |
| 03/13 (family 3) | **.70** | **.69/.73** | .27 | .28 | .37/.40 | .36/.39 | low→high; has step28's first-time training block |
| 14 | .53 | **.58** | .41 | .42 | .43 | .45 | high→high retune, no nvgpu counterpart |
| 15 (family 4) | .26 | .31 | .72 | **.81** | .53 | .63 | high→low (REFMPLL `0x43b01`, DRAMPLL off) |
| 16 (family 5) | .27 | .33 | .49 | .57 | .66 | **.74** | low-side retune after 15, no PLL change |

Supporting details:

- **[E] Capture 13 = step28 shape.** Same phase order: `0x9a0330`/`0xd638`/`0xd604` + `2e 0x4e20`; refresh/MRS idle;
  mux `0x1373f4` 1111x→…; REFMPLL; poll `0x137390` `0x20000`; DRAMPLL `0x132000=0x98010000→…01`; poll `0x2`;
  mux/MRS; `13 0x12c` ×2 around `0x9a065c`; timing block; `0x9a0294=0x25…` + training poll + `0x9a0294=0x29…`;
  MRS; second poll; `20(0,0)`. step29 (MID→HIGH) lacks exactly that first `0x25…/poll/0x29…` block. This is the
  `0x70`-byte block our oracle emits when `MEMSYS+0x8aa8==2` (m7b-mclk-builder.md:271), so nvgpu independently
  confirms that **the initial-training block belongs to the first low→high switch only**. Capture 14 lacks it,
  consistent with `+0x8aa8==3` (m7b:283–286).
- **[E] Capture 14 identity.** Decoded with the #476 PLL formula (`gp10x_mclk_p0.rs:252–285` at `abae3075`,
  provenance [I]):
  - 13: REFMPLL `0x53401` + SDM `0x1000` ⇒ 286.2 MHz × DRAMPLL N=14 (`0x132004=0x10e01`, written by family-3
    capture 03) ≈ **4006.8 MHz**.
  - 14: REFMPLL `0x53501` + SDM `0x1555` ⇒ 293.4 MHz × N=13 (`0x10d01`) ≈ **3814 MHz**.

  14 writes no timing words at all. This agrees with M7B's lookup (both 3802000 and 4004000 kHz select timing
  row 5, m7b:58) and with the oracle's candidate request 3802000 kHz (m7b:91). It also matches stock CUDA
  running at 3802 MHz P2 (hw-log.md:234). Reading: **14 = P0→P2 under CUDA [I, strong]**. nvgpu cannot confirm
  this directly: it has no HIGH→HIGH entry (`mem_config[]`, `mclk_gp106.c:2949–2989`) and its step29 always
  rewrites timings.
- **[E] Capture 15 = step32_ls shape.** It disables the DRAMPLL (`0x132000=0x98030000→0x98030002`), relocks
  REFMPLL to `0x00043b01` / SDM `0x06671000`, sets mux `0x1373f0=1` and `0x1373f4` → `0x1111`, writes the
  low-row timing, lowers the voltage GPIO (`0xd638=0x3000` + `2e 0x4e20`) **after** the clock drop, and ends on
  one training poll. By the #476 formula, REFMPLL `0x43b01`+`0x1000` = 27 MHz × 60 / 4 = **405 MHz**, the same
  coefficient nvgpu uses for LOW (MID is `0x23b01` = 810 MHz). Reading: **15 = P0/P2 → 405 MHz [I]**.
- **[E] Capture 16 and families 1/2/5 change no PLL coefficient.** They only cycle the mux (`0x1373f4`, `0x1373ec`),
  the `0xd630` GPIO, the FBIO shadow selector `0x9a065c=0`, `0x9a0698/069c/0694`, and the timing words
  `0x9a0604/0614/0610/0x100778`, then retrain. The `step33_ls` tail has the same shape. Whether 16 is a
  P5→P8 row change at the same PLL or a same-state voltage/timing settle is still open (§D, U2).

### A.3 Board-specific vs common content [E]/[I]

From comparing the LOW→HIGH scripts: ours 13, nvgpu pg418/pg419 step28, and volh GP107 `SEQ_P8_TO_P0`
(`365376dd:src/nvidia/src/gpu/gp107_mclk.rs:150–185`).

- **Same value in all four (common GP10x/GDDR5 sequence constants or builder literals) [E]:**
  - MRS command triggers `0x9a0310/0314/0318=1` and `0x9a0210=0/0x80000000`.
  - `0x9a0090` `0x61 → 0xc000007f → 0x4000007e`.
  - REFMPLL control `0x132020=0x20030000/…01`, `0x13202c=0x100/0x300`, `0x132028=0x10080010/0x10040010`,
    `0x137320=0`.
  - Mux sequence `0x1373f4` (`…11→…10→…00`, `0x1100/0x1110/0x1112/0x12`), `0x1373ec=0x30000`,
    `0x1373f0=3→2`.
  - `0x9a1f34/38=0x10000`, `0x9a0d34=0`, `0x9a0808` `0x48080070/0x4aa80070`, `0x9a060c=0xfd0020d0`,
    `0x9a0614/0610=0x40044e77`, `0x100778=0x82000444`, `0x9a082c=0x50000`, `0x9a0830=0x67a090`,
    `0x9a0978=0x887e1e0f`.
  - Training-control words `0x9a0910/14`: `0xa4010000`, `0xa40e0000`, `0x250c0000`.
  - Voltage GPIO `0xd638=0x6000`, `0xd604=1`, delay `0x4e20`.
  - Lock poll `0x137390`, mask `0x20000` / `0x2`, timeout `0xfa00`; training poll `0x900974+0x4000·i`, mask `0xf`,
    timeout `0x7a120`.
- **Board-specific (ROM/strap/fuse/PLL dependent) [E]:**
  - REFMPLL N/SDM: `0x132024/30/34`. Ours `0x53401/0x10000004/0x09381000`, pg419 `0x53201/0x4/0xf98a0000`,
    GP107 `0x53601/0xf25f1009/0xeb74f25f`.
  - DRAMPLL N in `0x132004`: ours 14, pg419 11.
  - Timing block `0x9a0248/0290/0294/0298/029c/02a0/02a4/02a8/02cc/024c/0250`, all different.
  - MR words `0x9a0200`: ours/GP107 `0x028f9000`, pg419 `0x1a8f9000`, final `0x3a8f1000` vs `0x028f1000`.
  - MR values `0x9a0300`: ours `0x825`, pg419 `0x475`, pg418 `0x20d`, GP107 `0x875`. Also `0x9a0338/033c/0344/0348/0354`.
  - `0x9a1f30`, `0x9a0824` (pg418 `0xf7888fe7`), `0x9a0694`, `0x9a08e0` (nvgpu `0x11`, ours `0`), `0x13 0x12c`
    (GP107 `0x1f4`).
  - Per-FBP addressing: pg418/419 write `0x900910/0x904910` unicast and poll 2 FBPs; ours and GP107 write
    broadcast `0x9a0910` and poll every active FBP. [I] Unicast is probably chosen when the FBPA set is partial.
    Our oracle already produces the broadcast form from 580 (capture 13 bit-exact).
- **Present or absent depending on builder branches, not on board data [D]/[E]:**
  - `0x9a0ed4=0x40000000/0` (nvgpu, not ours): `_nv044710rm` runs only when `[rbp+0x58]==0`. Our board takes the
    OBJVOLT `0x19` path, which sets it to 1 (m7b:220, 239).
  - `0x100750` pair (ours and GP107, not nvgpu): `MEMSYS+0x8bf8` (m7b:235–238).
  - `0x9a0d40` (`row+0x60`, m7b:183).
  - `0x132004` absent from our 13 because the coefficient is already set: `_nv020830rm` compares old and new.
    nvgpu always writes it.
  - Display prologue/epilogue (`14`, `0b/22`, `62c040/616340`, `62c000`): absent in all nvgpu scripts.

### A.4 Open items A, one by one

| Open item | What nvgpu shows | Status |
|---|---|---|
| Capture 14 identity | No HIGH→HIGH script. The step28/29 split confirms that the training block is a first-time-only branch. | **[I] P0→P2 (3802 MHz request)**: PLL decode, shared timing row, stock CUDA P2. Byte proof still needs the oracle past the transport boundary (§D). |
| Reverse transitions | step32_ls/step32 give the down shape: DRAMPLL off → REFMPLL relock → mux 1 → low timings → MRS → voltage GPIO down after the clock → one training pass. | 15 matches step32_ls (.81). Down = **15, then 16** [I]. The bytes must come from 580 (`_nv020814rm` with the target request) and be checked against 15/16. |
| `0x900974` poll | `00 0` (expected), `01 0x9x0974` (register), `15 0xf 0x7a120` (mask, timeout). The 2nd and 3rd FBP polls omit `00` (cached), as in 580's `_nv056263rm` cache (m7b:13). [I] PMU waits until `(reg & 0xf) == 0`, timeout 500 µs. nvgpu has **no** host-side recheck. | [T] 580 host **does** read `0x900974/4974/8974` about 3 ms after each reply (e.g. 34.590366–34.590422), after `0x1373a0` and `0x21c00`. [I] This is `_nv020821rm` (m7b:40). Its exact mask/action is still unverified (§D U5). |
| Pattern upload | `memory_pattern_gp106[]` (`mclk_gp106.c:51–87`), 35 writes, host-side, **once at init**, before any switch (`:3264–3268`). | [T] 580 uses the same register protocol, but the table is longer. Rows `0x9a0968=0x000…0x1700` (24) each do `0x920/0x918` (+`0x100`), then `0x96c/0x924/0x91c`, then 256 `0x96c/0x904` entries (`0x00…0xff`). Writes run 34.380205–34.391981, before post 11 at 34.3957. nvgpu's 35 entries match the **first two rows** and the **last eight `0x904` entries** of ours. So nvgpu is an abridged table in the same format. [D] Producer: `_nv014107rm` (m7b:69). Our table must come from 580/VBIOS, not from nvgpu. |
| Op `0x14` word 2 | Not present: nvgpu scripts have no display prologue. | Not explained. [D] 580: `GPU+0x90e ? 0x1dcd6500 : 0x02b5f070` (500 000 000 / 45 500 000; m7b:365–368). Its absence on headless nvgpu fits our finding that `_nv056276rm` emits it only when active heads > 0. [I] It is a bound (ns?) on the display-interlock wait. Firmware meaning: unknown. |
| Op `0x00/0x01` | Identical byte pattern; always directly before `15`. | Confirms M7B [D]: `00`=cached expected value, `01`=cached poll register, `15`=(mask, timeout×1000). nvgpu adds no new semantics. |

Other semantics:

- **[I] `0x34` is a timestamp slot.** In nvgpu the only per-phase `34` records are in pg418 (debug) build. Our
  capture-13 slots read back `0xc=0x3dfa6800`, `0xd=0x3dfcf5e0` (m7b:307): increasing, Δ=167 392, i.e. about
  167 µs if ns. That is consistent with the summed delays (`0x4e20` + 8×`0x3e8` + `0x7d0` + polls) and with `2e`
  arguments in ns (host passes µs×1000). Slots `0xa`/`0xb` are the display saves (0 here).
- **[D] FBIO shadow selector naming.** `hw_fb_gp106.h:479–513`: `0x9a065c` = `FBPA_FBIO_DELAY`, with SRC in bits 3:0
  and PRIV in bits 7:4 (max 2). `0x9a08e0` = `FBIO_CMD_DELAY`, CMD_SRC 3:0 / CMD_PRIV 7:4 (max 1). So
  `0x9a065c=0x22` selects shadow bank 2 for the P0 row. nvgpu `mclk_get_memclk_table` (`:3023–3200`) runs the
  VBIOS script of each distinct memclk row into a PRIV slot. This independently explains m7b round 11
  (`_nv045445rm` slot 0/1/2 per distinct `row+0x54`, trace writes `0x9a065c=0x10,0x20,0x0` at
  31.392234–31.392749). [I] `_nv000303rm` is 580's devinit-script executor for those slots; this should be
  checked by REA.

---

## B. Protocol: nvgpu vs 580 vs our framework

| Aspect | nvgpu (`mclk_gp106.c:3307–3452`, `gpmuifseq.h`) [D] | 580.178.04 on our board [D]/[T] | `gp106_mclk.rs` (T-M7C) [D] |
|---|---|---|---|
| Command | `pmu_hdr{unit=0x02,size}` + `{cmd_type=0 RUN_SCRIPT, pad[3], script_alloc(v3), reg_alloc(v3)}` (`gpmuifseq.h:43–60`) | 0x20-B FBQ RPC: `+0` flags **`0x01`** (async-cb), `+1` unit 0x02, `+2` selector 0, `+4` preset `0x1b`, `+0x18` script bytes, `+0x1c` result bytes **`0x38`** (all 21 posts) | `+0 = 0x00` (sync), `+0x1c` = computed slots. `gp106_mclk.rs:180–205` |
| Script location | DMEM payload (`payload.in`, offset of `script_alloc`) | super-surface `0x206f60` ≤ `0x700`. Results `0x207660` ≤ `0x300` | same as 580 |
| Queue | **LPQ** (`:3400`; `gpmuif_cmn.h:30–32`) | [T] **HPQ head `0x10a4a0`** (m7b:298, "Q0") | **`transport.execute` = `Queue::Low`**, i.e. `0x10a4a4` on the GP10x layout (`gp106_mclk.rs:370`, `pmu_fbq.rs:62,682`) |
| Pre-writes | `0x132000=0x98010000` + 2 reads **if target HIGH** (`:3374–3379`); `0x137300=0x20000103` **always** (`:3381`) | [T] `0x137300=0x20000103` before **each** of the 21 posts. `0x132000`: **read-modify-write** clearing bit 1 (`0x98010002→0x98010000` at 34.535048/055; `0x18010002→0x18010000` at 19.45). Also `0x900050` RMW ×3, `0x9a04{68,20,00,10,40,44}` ×2, display `0x6252xx/0x625008` | must come from `MclkScriptBuilder` steps (`Write`/`Pairs`/`Fbpa050`). Not yet derived |
| Completion | callback: `status!=0` → fail. `msg_type!=0` → fail. `error_code!=0` → fail (`:2991–3021`). msg = `{msg_type, error_code, error_pc u16, timeout_stat u32}` (`gpmuifseq.h:67–72`) | `_nv052433rm` takes **`msg[5]`** → `_nv028473rm`. `0` = OK. Observed reply `msg[4]` `0x1b→0x06`, `msg+0x0c=0x02b8d4a0`, `msg+0x14=0x100`. Copies result slots, `seq+0x74=msg+0x14` (m7b:323–326) | `pmu_fbq` reads the firmware status byte. Results copied back from `0x207660` |
| Wait / timeout | caller blocks: `pmu_wait_message_cond(gr_idle_timeout)` (`:3405`). Sync semantics | async + polling `_nv056281rm`→`_nv056223rm`. On `0x65` timeout: PMU vtable `+0x508`, `_nv056251rm` cleanup (m7c:89) | sync FBQ wait |
| Size limits | cmd hdr ≤ queue/2 (`pmu_ipc.c:166`); script limited by DMEM alloc. Largest array `0x4e0` | `0x700` script, `0x300` result | enforced (`SEQ_MAX_BYTES`) |
| Training check | none on host | [T] host reads all three `0x900974` after each reply | `CheckTraining` + `training_status_ok` (PRI-error and all-ones rejection) |
| Recovery | none. Returns `-EBUSY`. `mclk->speed` unchanged even if hardware partially moved. No retry/latch | none in firmware path. Host cleanup only. Nothing proves physical rollback (m7a §3) | fail-closed latch, no replay from `Intermediate`/`LatchedFailure`, P8 restore only if training clean (m7c §2) |

Points that matter:

- **[I] Error fields.** nvgpu's message proves that this PMU SEQ app family reports `error_code` and a
  **script PC** (`error_pc`) plus a timeout status. The 580 reply words `msg+0x0c` and `msg+0x14` may be the
  FBQ-generation equivalents. This is only a hypothesis; it is useful for bring-up notes but must not be relied on
  without 580 host or PMU-ucode REA.
- **[D]/[T] Framework deviation 1: queue.** Stock posts SEQ on `0x10a4a0`, which `pmu_fbq.rs:62` names
  `GP107_HPQ_HEAD`. #554 (`gp107_pmu.rs:2978` at `abae3075`) and volh (`365376dd` `run_mclk_seq`) also use
  `Queue::High`. `submit_seq_via_fbq` uses the low queue. Derive the queue argument `_nv016035rm` passes to
  `_nv052461rm` by REA, then switch to `execute_on(Queue::High)`.
- **[D]/[T] Framework deviation 2: flag byte.** Stock sends `0x01`; we send `0x00`. Byte 0 is on the wire
  (trace payload `01 02 00 00 1b …`). GP104 (#554, `gp10x_mclk_p0::build_seq_rpc`) and GP107 (volh, `rpc[0]=0`,
  `+0x1c=0`) ran SEQ with `0x00` on 580.196.07 and every script returned OK on hardware. That is cross-board
  evidence [T, other board] that the GP10x PMU SEQ task ignores bit 0, not proof for the GP106 image. The cheapest
  fix is to keep the wire byte at stock `0x01` and add an async-with-callback path in `pmu_fbq` (it now returns
  `NO_CALLBACK` for `&3==1`, `pmu_fbq.rs:719–722`). Otherwise, REA the GP106 PMU ucode SEQ command decoder
  (shipped in the 580 package) to show that byte 0 is ignored.

---

## C. GP104 #554 and GP107 volh

### Provenance and inputs [D]

- **#554**: PR by Alistair Kirk (`pr-554.json`; head `gp104-1070ti-clocks`, `abae3075`, locally
  `refs/preserved/pr-554`). M7 commit `c6895dec` (`gp104_mclk.rs` 837 lines, `gp107_pmu.rs`, `gp10x_boost3.rs`, …),
  review fixes `d81f3cf9`, `ec074083`, `7f73543d`, `abae3075`. The commits are authored "Claude", on top of
  `f9591725` (Dino Vitale). Scripts come from **mmiotrace replay** of stock **580.196.07** on a GTX 1070 Ti
  (run31 warm, run42 cold), extracted by `gen_gp104_mclk.py`. The module doc says "No NVIDIA binary or firmware
  was disassembled" (`gp104_mclk.rs:1–15`).
- **volh `365376dd`**: Roman Sever `<volh@…>`, 2026-12-06, `gp107_mclk.rs` 311 lines plus `gp107_pmu.rs` +120 and
  `gpu_owner.c`. Scripts were **captured** from one owner-approved mmiotrace of 580.196.07 on a GTX 1050 Ti Max-Q
  (`10de:1c8c`), headless-filtered. "No NVIDIA binary was disassembled" (`gp107_mclk.rs:1–14`).

**Neither source used a builder.** Both are captured board data. That is why they are infrastructure and
semantic references only, under AGENTS.md §1 and our own rule.

### Execution model [D]

Common shape, the same in both:

1. `Fbpa050(false)` (RMW of `0x900050+0x4000·i` bits 15:8 → `0x04`)
2. `FBPA_04XX_SAFE` pairs
3. `W137300`
4. `Seq(P8 retrain)`, then `CheckTraining`
5. SAFE ×2
6. `Write(0x132000, 0x98010000)`
7. `W137300`
8. `Seq(up)`, then `CheckTraining`
9. `FBPA_04XX_P0`
10. `Fbpa050(true)`

Reference: `gp107_mclk.rs:75–89`, `gp104_mclk.rs:87–101`. The down path mirrors this (GP104 goes
P0→P2→P5(A,B)→P8, `gp104_mclk.rs:147–177`).

[T] On **our** trace the same host envelope is present around capture 13: `0x9a0468/0420/0400/0410/0440/0444`
twice (34.534414–34.534966), `0x132000` RMW, `0x137300`, the post. Afterwards: the 3×`0x900974` read, the P0
`0x9a04xx` set (34.591009–34.591345), then `0x900050/4050/8050=0xff0010e3/e7/f1` (34.604437–34.604513).
Families 1/2 before 13 match the "P8 retrain" scripts of #554 and volh.

Submission and recovery:

- **Submission:** script written word-by-word to `0x206f60`. RPC `rpc[0]=0, rpc[1]=2, +0x18=len`, `+0x1c=0` (no
  result slots: every `0x34` is stripped). `Queue::High`. Status OK required (`365376dd` `run_mclk_seq`;
  `gp107_pmu.rs:2959–2985` at `abae3075`).
- **Preconditions:**
  - #554: `gp104_gddr5_scope` (BOOT0 chip `0x134`, PCI id, strap 0, FBP count 4, no fused subp, PRI-error checks;
    `:180–203`). Exact P8 entry: `0x132000=0x98010002`, REFMPLL `0x43b01`, counter 395–415 MHz. Cold entry:
    `0x18010000` plus `cold_prewrite_state_ok`.
  - volh: PCI id `0x1c8c` plus exact `0x132000/0x132024/0x1373f0` for P8 and `0x132000/0x1373f0` for P0.
  - Neither checks the display. Both drop the interlock ("headless rule").
- **Validation:** `CheckTraining` reads `0x900974 & 0xf` on all FBPs after each script. #554 adds PRI-error and
  all-ones rejection (`abae3075`). volh notes before/after `0x132000` and source.
- **Recovery:**
  - #554: `mclk_restore_failed` latch. `teardown_last_resort` refuses replay unless training is clean
    (`ec074083`, `7f73543d`).
  - volh: no latch. `mclk_high` is set only on full success, so a mid-sequence failure leaves state unknown and
    skips the down switch. There is no retry and no rollback.
- **Warm/cold:**
  - volh is warm-only: stock had already programmed the pattern RAM and initial training (`gp107_mclk.rs:11–13`).
  - #554 found that cold boot **fails** (final training status `0x0a`) unless `COLD_FB_INIT`, four one-time clock/FB
    writes and the pattern RAM come first (`gp104_mclk.rs:103–113`).
  - Our nvidia_rs always starts cold: a VFIO guest after a slot reset (hw-log.md:10–12). The GP104 cold lesson
    therefore applies directly.

### Reusable for GP106 without importing board data [I]

- **Already ported in T-M7C:**
  - the step vocabulary (`Fbpa050`, `Pairs`, `Write`, `WriteIf`, `Seq`, `CheckTraining`)
  - the fail-closed latch, the no-replay teardown and the training-clean gate
  - PRI-error/all-ones rejection
  - pre-validation before the first write
  - notes per step
- **Worth adding:**
  - a `TrainingPatterns`-style step, with **values from 580 `_nv014107rm` + our ROM**, not `PATTERN_A/B`
  - entry-state checks built from 580's own reads (the `0x132000/0x132024/0x1373f0/0x1373f4` values in **our**
    trace), in the shape of `p8_entry_state_ok`
  - a scope probe (BOOT0, strap via `0x10ebb0&0x1f`, FBP fuse) like `gp104_gddr5_scope`
  - measured-frequency readback with the #476 `mclk_khz` decoder, after checking the formula against 580's
    `ClockManager+0x1f8` readback (`_nv020470rm`)
  - HPQ submission
- **Not reusable:**
  - any script word, `FBPA_04XX_*` value, `COLD_FB_INIT`, pattern table, entry constants or `0x13` argument from
    GP104/GP107
  - the "headless" stripping rule: on our board 580's own predicate decides whether the display records are
    emitted; stripping changes the bytes from what 580 would emit for that state

---

## D. Verdict and shortest REA-compliant path

**Can the references replace builder research? No. Can they shrink it? Yes, substantially.**

- **Already done:** capture 13 is reproduced bit-exact by the stock builder under Unicorn
  (m7b:363–371, `mclk_switch_oracle.py`).
- **Remaining:**
  1. run the same builder for the other posts
  2. derive the host envelope
  3. port the selected branch of the 580 builder to Rust with byte tests
- **What nvgpu/#554/volh remove from that list:**
  - opcode semantics, phase order and per-direction shape
  - which posts are up, down and retune
  - the need for host pre-writes (`0x137300`, `0x132000`, `0x900050`, `0x9a04xx`) and post-check (`0x900974`)
  - the init-time pattern RAM and FBIO shadow requirement (nvgpu init, #554 cold lesson)
- **What they cannot give:** our bytes.

### Path, in order

1. **Oracle: trace-backed completion boundary (cheap, offline) [E].**
   - Replace the stop at `_nv016035rm` with a transport stub that returns the trace-observed acceptance
     (`0x10005`).
   - Then call **stock** `_nv016027rm` with the captured 0x20-B reply (`ss+0x3214…`, `msg[5]=0`) and the
     captured slot words, after stubbing only the surface sync `_nv052565rm` to read them. This lets stock
     `_nv056248rm`→`_nv056251rm` release the script legitimately. It is an I/O boundary stub like the existing
     `_nv053912rm`, not a forced state.
   - Run 14 (`3802000`), then 15 and 16 (try `810000` and `405000`), with registers taken from the trace at each
     post time. Require `exact=True` for all of 13/14/15/16.
   - Families 1/2 (11/12): also run them, because the cold path needs them.
2. **Oracle: host envelope [E].** The `_nv053912rm` hook already records direct writes; also log reads.
   - Compare 580's host writes and reads between consecutive posts with the trace: `0x900050` RMW,
     `0x9a04xx` sets, the `0x132000` RMW, `0x137300`, the `0x900974` checks, and the display `0x6252xx/0x625008`.
   - Name the emitting functions: `_nv020821rm` for the training check (mask and failure action). The rest are
     still to be found (candidates: `_nv045732rm`, `_nv020830rm` direct path).
3. **Init-time one-time steps (cold boot) [D]→[E].** Extend the oracle through MemorySystem load:
   - `_nv045445rm` + `_nv000303rm`: FBIO shadow scripts per row, `0x9a065c` PRIV
   - `_nv014107rm`: pattern RAM (24 rows + 256 `0x904`) and initial training, `8aa8` 2→3
   - families 1/2

   Compare them with the trace (31.39 s shadow writes; 34.380–34.392 pattern writes). This is the GP104 cold
   lesson, but derived from 580.
4. **Rust builder (pure, `nv_rs_core`) [D].**
   - Port only the branch our board takes in `_nv020814rm` and the helpers it calls:
     - strap 0, topology 0, `+0x4384=8` → `+0x258`
     - OBJVOLT `0x19/0x3f`, `8bf8=1`, row `+0x50/+0x60`
     - broadcast FBPA
     - display predicate evaluated live
   - Fail closed on every other branch.
   - Inputs: parsed ROM rows, a typed register snapshot, software state (`8aa8`, slot allocator), active-head mask,
     FBP mask.
   - Byte tests:
     - ignored board test: local ROM + `seq-13/14/15/16.bin` + per-post register fixtures
     - synthetic tests: unchanged PLL (omitted `0x132004`), `8aa8=2` vs `3`, display on/off,
       insufficient buffer
   - Builder output goes into `MclkScriptBuilder::build_transition` (zero embedded bytes, as T-M7C requires).
5. **Framework alignment [D].**
   - HPQ submission.
   - Flag byte `0x01` with a callback path, or a documented REA proof that `0x00` is equivalent.
   - `+0x1c=0x38` as stock.
   - Host-envelope steps from step 2.
   - `CheckTraining` mask/action from `_nv020821rm`.
6. **Live (separate owner approval, VFIO guest, project gate first).**
   - Exactly one up (13-equivalent, plus the cold init from step 3 if needed), verify, then one down
     (15 and 16-equivalent) before teardown.
   - Measured MCLK via readback.
   - `kernel_copy` against stock (152.5 GB/s P0 / P2 3802 MHz baseline).
   - Stop at the first discrepancy.

### Remaining unknowns and cheapest way to settle each

| # | Unknown | Cheapest settle |
|---|---|---|
| U1 | Byte parity of 14 | Path step 1 (completion boundary). No hardware |
| U2 | Target and identity of 15 vs 16 (405 vs 810 request; is 16 a P5→P8 row change at the same PLL or a settle?) | Path step 1 with both requests. Also dump `MEMSYS+0x43a0` rows from `mclk_rom_oracle.py` and match the `0x9a0248…/0x9a0614/0x9a0604` words written by 15 and 16 |
| U3 | Host envelope emitters and values (`0x900050`, `0x9a04xx`, `0x132000` RMW, `0x137300`) | Path step 2 (oracle write hook vs trace) |
| U4 | Cold-boot prerequisites under nvidia_rs (shadow scripts, pattern RAM, initial training, families 1/2, any `COLD_FB_INIT`-like writes) | Path step 3; diff our boot-time register snapshot (golden notes) against stock's pre-11 state from the trace |
| U5 | `_nv020821rm` post-check: exact mask, which FBPs, what it does on failure | Static REA (one function) |
| U6 | Display interlock under nvidia_rs: does 580's predicate (`0x61000c`, head state) see active heads in our state, and what are the `0x6252xx/0x625008` host writes? | REA `_nv038799rm`/`_nv039047rm` + read the live `0x61000c/0x616308` in an existing golden-note run. If active, require blanking or a display-off precondition rather than stripping |
| U7 | Op `0x14` word 2 and PMU-side meaning; reply `msg[4]=0x06`, `+0x0c`, `+0x14` | Only needed for diagnostics: REA of the GP106 PMU ucode SEQ task. nvgpu's `{error_code,error_pc,timeout_stat}` is a hint for the field layout |
| U8 | Flag byte `0x00` vs `0x01`; HPQ vs LPQ | `_nv016035rm`/`_nv052461rm` queue-argument REA (minutes). Keep stock bytes |
| U9 | `0x13` vs `0x2e` timer units | Low priority. Both are emitted verbatim by the ported builder. The firmware semantics only matter for timeout budgeting |

---

## E. Licensing and provenance

| Source | License / author | May copy | Reference only |
|---|---|---|---|
| nvgpu (`mclk_gp106.c`, `gpmuifseq.h`, `gpmuif_cmn.h`, `hw_fb_gp106.h`, `clk_mclk.h`, `pmu_ipc.c`) | MIT text in each header, © NVIDIA 2016–2018 (`pmu_ipc.c` 2017–2022). The surrounding linux-tegra tree has GPL parts; these files carry MIT | Legally yes, with the notice: register names/field layouts (`FBIO_DELAY` SRC/PRIV), the SEQ message struct shape, algorithms | **Project policy:** pg418/pg419 scripts, the pattern table and coefficients are **other boards' data**. Never ours. Use them only as semantic oracle and test-shape reference. Every value we ship comes from the 580 builder + our ROM (AGENTS.md §1) |
| nvdriver fork (`gp106/dev`, upstream `nvdriver/nvdriver`) | MIT, © 2026 QuixiAI / Eric Hartford (`LICENSE`) | our own code | — |
| #554 (`refs/preserved/pr-554`, `abae3075`) | PR by Alistair Kirk (GitHub `alistairskirk`), commits authored "Claude"; base `f9591725` by Dino Vitale. Submitted to the MIT repo (GitHub ToS inbound=outbound). Unmerged; repo deleted, preserved locally | infrastructure code shape (step enum, latch, PRI checks) with attribution; already partly ported into `gp106_mclk.rs` with citations | GP104 scripts/tables: mmiotrace output of 580.196.07 on another board. Never import |
| volh `365376dd` (`refs/preserved/volh-365376dd`) | Roman Sever. Commit in the fork, MIT by the repo license (confirm with the author if it was never PR'd) | minor infrastructure (entry-state note packing, step runner) | GP107 scripts: trace-derived, other board. Do not import |
| NVIDIA 580.178.04 binaries | proprietary | nothing verbatim | REA for interoperability. Our scripts are produced by our Rust builder, not copied from oracle output |
| `~/gp106-private-fw`, `open-1060` | leaked-tree derived | **forbidden** | not read in this task |

Note on the stock captures `seq/*.bin`: they are 580 output on our board. They are test **oracles** (ignored board
tests, kept out of the repo as now), not shipped data.
