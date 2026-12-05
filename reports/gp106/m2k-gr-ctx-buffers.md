# T-M2K: GP106 GR context-buffer size (580.178.04)

**Result:** [O] Stock returns `0x98d000`; nvdriver returns `0x31f000`.
[D/E] The handler sums a sorted list of memory descriptors, including shared
buffers; this is a **VA span estimate**, not a measurement of per-channel VRAM.
[E] The original summation instructions reproduce `0x31f000` with the nvdriver
inputs. The exact stock GP106 descriptor sizes and presence bits are unresolved;
no driver change is justified by the observed aggregate alone.

## 1. Stock query path and buffer eligibility

Addresses below are `.text` offsets in the supplied 580.178.04 `nv-kernel.o_binary`.
[D] On the native path through `_nv058163rm` (`0x6b7a80`), after channel and GR
context lookup, `_nv041111rm` (`0x6ba4b0`) counts ten non-null pointers and adds
three as an upper bound. `_nv041022rm` (`0x6b2810`) returns the global pointer
array at `KernelGraphics+0x1e0` plus `0x60 * GFID`. `_nv041112rm` (`0x6ba5b0`)
calls `_nv041114rm` (`0x6ba270`) to enumerate the actual memdescs and stable-sorts
the filled `0x50`-byte records by descending alignment (`0x6ba680..0x6ba717`).
The native path is distinct from the forwarding branch at `0x6b7cae`.

| Record or possible records | Eligibility and source in native handler [D] |
|---|---|
| MAIN, ID 0 | Mandatory; `_nv041121rm` (`0x6ba1d0`) follows the channel/engine context reference through `+0x138`, `+0x188` and an engine-indexed pointer; a null main memdesc fails at `0x6ba470`. |
| PATCH, ID 2 | Mandatory; unicast `+0x18`, selected at `0x6ba2f4..0x6ba318`; null fails at `0x6ba4a0`. The GP106-selected `_nv040999rm` allocates this descriptor using the `+0xa0/+0xa4` size/alignment pair off the `+0x1298` data pointer (`0x6c3ad7..0x6c3b0d`). |
| PM, ID 1 | Optional; unicast `+0xa8`, tested at `0x6ba31c`. A PM image size from firmware does not by itself make this descriptor present. |
| IDs 3–12 | One per populated global slot, not one allocation per channel. `_nv041117rm` (`0x6b9400`) maps slot 0–9 to IDs 3–12. In ID order the names in the 620 reference headers are BUNDLE_CB, PAGEPOOL, ATTRIBUTE_CB, RTV_CB_GLOBAL, GFXP_POOL, GFXP_CTRL_BLK, FECS_EVENT, PRIV_ACCESS_MAP, UNRESTRICTED_PRIV_ACCESS_MAP, GLOBAL_PRIV_ACCESS_MAP. Those names corroborate the ID mapping, not GP106 presence. |
| ZCULL and private GFXP/CILP buffers | Not enumerated as extra local records: the only local sources above are MAIN, PATCH and optional PM. This does not exclude backing allocations outside the query, or a size contribution embedded in a listed descriptor. Do not equate GFXP_POOL/GFXP_CTRL_BLK with the per-context spill or CILP save area. |

[D] `_nv041099rm` (`0x6b9920`) fills `record+0` with alignment and `record+8`
with size. At `0x6b9a45..0x6b9a7c` it uses `_nv043720rm(desc, 1)` rounded
up to the nonzero `memdesc+0x28` value (otherwise unchanged), and reads size
at `memdesc+0x38`. Thus the reported alignment need not be identical to the
alignment argument at the allocation call. At `0x6b7c33..0x6b7c84`, for each
record stock adds `round_up(size, alignment)` (raw size when alignment is zero)
and also adds `alignment` when the alignment changes from the previous record,
starting from zero. It writes the resulting `u64` at request `+8`.

[E] Unicorn executed `_nv005919rm` for chip HAL `0x20`, runtime indices 2 and
3: `KernelGraphics+0x120 -> _nv040999rm (0x6c39d0)`, `+0x148 -> _nv040996rm
(0x6c3550)`, `+0x168 -> _nv041049rm (0x6c3830)` in both. [D] The `+0x148`
body can allocate global slot 6 (FECS_EVENT), using `+0xb8/+0xbc` of the data
pointed to by `+0x1298`; it does not allocate unconditionally (GFID zero,
nonzero size and `KernelGraphics+0x1a8`, among earlier guards). [D] The
`+0x120` path continues via `_nv040998rm` into `_nv040997rm` (`0x6c2780`),
whose slot 0–2 allocations take their size/alignment inputs from the `+0x1298`
data (`+0x88/+0x8c`, `+0x90/+0x94`, `+0x98/+0x9c`). This traces consumers,
not the GP106 producers of these pairs. The `+0x1298` pointer has data imported
by `_nv041042rm` / `_nv041043rm` in other paths (`0x6b24ea` / `0x6b18b8`);
those copies do not explain native GP106 values by themselves.

[E] In a synthetic Unicorn fixture, `_nv041114rm` ran with all ten slots
populated and non-null MAIN/PATCH/PM, hooking only the `_nv041124rm` unicast
and `_nv041121rm` MAIN lookups to supply fixture pointers. The original code
returned IDs `[0, 2, 1, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]` and first-global
index 3. This verifies enumeration, **not** which entries the board populated.
The executable digest was validated by `tools/_gr_rm_oracle_elf.py`; `.text`
was loaded at `0x1000000`, relocating the selector and enumeration routines'
text references. The sum test started at `0x6b7c33` with `r13` = the table,
`[rbp+4]` = its count, and stopped at `0x6b7c88` to read `[rbx+8]`.

## 2. Captures and arithmetic

[O] Decoding ioctl `0x2a` requests with command bytes `18 12 80 20` from
`20261204-221741-stock-capture/cap-cuda_basic.jsonl` and respectively
`20261205-224743-rust-m2f-boost/cap-cuda_basic.jsonl` gives eight successful
identical totals per driver, at seq 122, 140, 153, 166, 179, 192, 205, 218.
The reply delta is `0x66e000`. Stock has 2 GPCs / 10 TPCs in the SM-order
capture (see `m2-gr-rea.md`); that constrains topology, not buffer sizes.

[O] nvdriver `dmesg-after-baseline.txt`, lines 902–905: `4c47004a=00087500`,
`4c47004b=00050400`, `4c47004c=00002300`, and `4c470051=00087500`.
[D] `gp107_firmware.rs::verify_context_sizes` tags FECS methods `0x10`,
`0x16`, `0x25` (MAIN, ZCULL, PM) in that order. The existing stock REA in
`golden-context-rea.md` describes size queries, but does not record their
mailbox return values on stock GP106. I did not verify a stock GP106 `0x30`
return or trace one into an enumerated descriptor. Do not use the Rust log
as stock evidence, or assume successful discovery implies allocation.

[D] `rmapi_engine.rs::gr_context_buffers` selects
`channel_image.rs::gp107_context_buffers` for the GP106 runtime. The latter
uses a fixed GP107 table except for MAIN. It does not carry buffer IDs; the
non-MAIN rows below are numbered by table index and are not matched to stock
IDs by size.

| Rust table index | Size fed to the sum | Alignment | Rounded term |
|---|---:|---:|---:|
| 0 | `0x20000` | `0x10000` | `0x20000` |
| 1 | `0x150000` | `0x10000` | `0x150000` |
| 2 | `0x10000` | `0x10000` | `0x10000` |
| 3 | `0x80000` | `0x10000` | `0x80000` |
| 4 | `0x80000` | `0x10000` | `0x80000` |
| 5 (MAIN) | `0x87500` | `0x1000` | `0x88000` |
| 6 | `0x1000` | `0x1000` | `0x1000` |
| 7 | `0x2000` | `0x1000` | `0x2000` |
| 8 | `0x3000` | `0x1000` | `0x3000` |

[D/E] `0x280000 + 0x8e000 + 0x10000 + 0x1000 = 0x31f000`; the last two
terms are alignment-transition allowances, not backing allocations. Unicorn
ran the stock sum loop on these records and returned `0x31f000` as well. This
isolates the mismatch from the summation when given those inputs; it does not
determine which stock terms differ. Neither an exact decomposition of
`0x98d000` nor a stock-vs-Rust per-ID diff is established.

## 3. Allocation and preemption implications

[D] nvdriver `rmapi_engine.rs::gr_context_buffer_for_group` allocates MAIN
once per TSG with 4 KiB alignment and a page-rounded `0x88000` mapping for
this image; it copies `0x87500` bytes from the immutable golden image.
`global_ctx_buffers_phys` exposes three shared mappings, not three allocations
for each new channel. `gp10x_gr_buffers.rs` derives a `0x22ac00` aggregate
for this topology: BUNDLE `0x3000`, PAGEPOOL `0x20000`, ATTRIBUTE `0x207c00`
before rounding the combined span to `0x22b000`. These mappings and MAIN
are independent of the GP107 query table. Consequently the table mismatch
cannot prove that nvdriver's stock-equivalent MAIN is smaller, and the query
delta cannot be charged per channel as VRAM. See `m2g-heap-layout.md` for
capacity reservation versus current mapping sizes.

[O] The CUDA capture requests `0x20801210` once per driver, stock seq 411 and
Rust seq 419: flags `1`, compute mode `2` (CILP request), RM status zero. Both
requests occur **after** the eight size queries. [D] The nvdriver Pascal path
intentionally runs CTA instead of CILP (`channel.rs::set_gp107_compute_preemption`,
`rmapi_engine.rs::gp107_program_main_compute_preemption`); it lacks the bound
per-context save area that would let it run CILP. [I] The stock control success
is evidence of a request being accepted, not proof that the workload exercised
instruction-level save/restore or what buffer was bound. The cost of stock
CILP/GFXP backing is unknown until sizes, allocation conditions and sharing
are traced; neither `0x66e000` nor the FECS ZCULL/PM sizes are that cost.

## 4. Smallest defensible follow-up and tests

1. Resolve the stock GP106 descriptor list before changing Rust. The shortest
   direct discriminator is an existing `0x20801219` descriptor reply on the
   same CUDA channel at the same lifecycle point, if available: `_nv058161rm`
   (`0x6b7e60`) calls the same `_nv041112rm` at `0x6b7fc1` with capacity `0x40`.
   Neither supplied CUDA capture contains that command. Within the offline
   constraint, follow the native HAL producers of the size/alignment pairs
   and the construction of MAIN and each non-null global memdesc. Emulate
   their arithmetic with traced FECS/topology inputs and feed the resulting
   descriptors back through `_nv041112rm` and the stock sum. Do not fit one
   or more descriptors to the residual.
2. If the stock descriptors describe resources already backed by nvdriver,
   fix only the GP106 descriptor provider; leave the shared summation and
   GP107/GV100 providers unchanged. If a descriptor's backing really differs,
   resolve its ownership, allocation and binding first and treat it as a
   separate runtime change. Do not report backing that is absent as a way to
   make the transcript match. Risks include allocating shared globals once
   per channel, changing checkpoint VA reservations, and enabling CILP before
   a save buffer is correctly bound.
3. For a verified fix, assert individual GP106 fields and the `0x98d000`
   total in a GP106 fixture through the real provider (red before the fix),
   including optional descriptor presence and the two alignment cases. Keep
   existing GV100 channel oracle vectors unchanged and run their host tests.
   If backing changes, also test the per-TSG lifetime/VRAM cost and rollback
   without conflating them with query padding.

No Rust changed. No Cargo/kernel builds, hardware work, or full validation
were run. The offline checks here were the capture decode and Unicorn selector,
synthetic descriptor enumeration, and stock arithmetic with Rust inputs.
