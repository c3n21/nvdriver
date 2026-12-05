# GP106 M2b: FB heap size and GPU_GET_ENGINES_V2 (580.178.04 REA)

Board: GTX 1060 6GB, 10de:1c03, subsystem 1458:3716, chip HAL 0x20. Binary
`nv-kernel.o_binary` sha256 5269a23f…6f4b; addresses are `.text`/`.rodata` section offsets.
Tags: [O] stock behaviour observed on this card
(`lab-results/20261204-221741-stock-capture/cap-cuda_basic.jsonl`), [D] static disassembly,
[E] original instructions executed under Unicorn, [A] assumption, [I] inference.

REA evidence (mcp `inspect_with_objdump`, disassembly of the named symbol; parent IDs):
`_nv030505rm` ev_a4b8be68…d845, `_nv035548rm` ev_22cc040c…0da5, `_nv051455rm`
ev_d0837720…7838, `_nv044063rm` ev_840ab6e8…222d74d, `_nv035550rm` ev_29b14db8…2aad. The
bodies were read from the full objdump listing of the same object.

## 1. HEAP_SIZE (FB_GET_INFO_V2 index 0x9): not changed

[O] stock 0x5ec740 KiB (6 GiB − 0x138c0 KiB = 78.19 MiB; `nvidia-smi -q` "Reserved: 79 MiB"),
nvdriver 0x580000 KiB. Both 0x20801303 rows (indexes 0x9 and 0x16 HEAP_FREE) differ only by
this value.

How 580 computes it:

- [D] `_nv057667rm` index 0x9 (0x4bf640): when MemoryManager+0x41c (PMA-managed heap) is set it
  answers `_nv051455rm(heap+0x128) >> 10`; otherwise (and GPU+0x92b clear) `_nv035548rm`
  (`heap+0x70 − heap+0x80`).
- [D] `_nv051455rm` (0x7b7600): sum of the sizes of the PMA regions (`[pma+0x20]` regions,
  each through vtable +0x48).
- [D] `_nv044063rm` (0x4cf250) registers with PMA every MemoryManager region (+0x858, 0x28
  bytes, count +0x850) that overlaps the heap and has region+0x23 (internal heap) == 0 and
  region+0x18 (reserved) == 0, clipped to the heap.
- [D] `_nv035550rm` (heap init, 0x72b600): heap+0x68 base, +0x70/+0x78 size, +0x80 = 0; sets
  MemoryManager+0x41c when +0x41b and +0x41a are set; then reserves (`_nv035555rm`) every
  reserved region (tracked: `heap+0x80 += size`, owner 0xdeaf0002) and, under PMA, every
  non-internal region (untracked, 0xdeaf0005).
- So in both paths HEAP_SIZE = framebuffer − (internal-heap regions + reserved regions). For
  GP106 this is the user region `[0, internal_base)` of the #183 layout
  (`mmu::gp106::prepare`; `six_gib_layout_separates_user_internal_and_reserved_allocations`).
  The internal heap is `_nv043815rm`'s `internal_heap_bytes` (comptag store, attribute buffer,
  page-table estimate, runlists 0x70000, USERD 0x200000, context 0x2700000 with PMA regions,
  fault buffer) plus display ISO; the reserved top region is the BAR1/BAR2 instance and page
  tables.
- [I] The stock 0x4e30000 bytes are consistent with that sum (≈55 MiB fixed terms + ISO +
  comptag/attribute/fault), but the register inputs (LTC/comptag geometry, 0x2a78 fault
  entries, display heads/instance, GR attribute descriptor) were never read on this card, so
  `internal_base` cannot be reproduced exactly offline.

What nvdriver places in VRAM above 6 GiB − 512 MiB (`mmu::vram::legacy_vram_window`,
`rmapi_node.rs::activate_legacy_runtime`, `rmapi_engine.rs::activate_legacy`,
`adapter_start.rs::try_gp107_signed_runtime`):

- GP10x signed runtime: the ACR/PMU WPR shadow at `fb − 0x0800_0000` (fb − 128 MiB) up to
  `fb`; the internal allocator cursor becomes `min(fb − 48 MiB, shadow)`.
- The internal downward allocator `[fb − 512 MiB, cursor)`: dummy page, runlist buffers,
  instance blocks, GR context buffers (main context 0x180000 per channel), page tables, Pascal
  USERD in BAR1.
- The user video heap (`GpuFacts::video`) is `[0, fb − 512 MiB)`; HEAP_SIZE is answered from it.

Decision: 580's heap ends at fb − 78.19 MiB, i.e. above nvdriver's WPR shadow (fb − 128 MiB)
and across its whole internal window. Raising the allocator range would hand out memory that
holds WPR/ACR firmware and live runtime structures; raising only the reported size would
report more than the allocator can hand out. Neither is allowed, so the layout and the
control are unchanged. Parity needs nvdriver's runtime placement to follow 580's (WPR and
engine structures inside a 580-sized internal heap at the top, per `mmu::gp106::prepare`),
with the inputs above read from the card first.

## 2. 0x20800170 GPU_GET_ENGINES_V2: changed

[O] stock reply on the GTX 1060 (pout): count 9, `1, 9, 0xa, 0xb, 0xc, 0x13, 0x1b, 0x22,
0x26`. nvdriver before: 11 (extra 0x1c, 0x1d NVENC1/NVENC2), because every non-GV100 GPU used
the GV100 class descriptor list.

- [D] `_nv031028rm` (0x5da6e0) builds the class descriptor list (GPU+0xd90) from the generic
  list `_nv030557rm`, the chip's engine-less list (GPU+0x2f0) and the chip's class-to-engine
  list (GPU+0x2e8). The engine list handler keeps a valid `_nv031235rm` table entry when its
  descriptor still owns a class record (`providers::kernel_ce::ENGINE_TABLE`).
- [E] OBJGPU binder `_nv005978rm` on the chip HAL template
  (`tools/gp106/pascal_class_tables.py`): GPU+0x2e8 = `_nv030504rm` for GP102/GP104
  (0x1e/0x1f, 64 rows, .rodata+0x21360), `_nv030505rm` for GP106/GP107 (0x20/0x21, 62 rows,
  .rodata+0x21160), `_nv030506rm` for GP108 (0x22, 61 rows, .rodata+0x20f60); GV100 0x23 =
  `_nv030507rm`. The getters were executed and the rows read from emulator memory.
- [E/D] Cross-check: the 66 rows of `_nv030507rm` equal the last 66 records of the
  oracle-recorded GV100 list `class_db_gv100::DESCRIPTORS`, confirming GPU+0x2e8 is the
  chip part of the database.
- [D] The generic and engine-less lists contain only GPU-engine (0x7ef3cb00) records, none in
  ENGINE_TABLE; the chip list alone decides the engine list.
- NVENC descriptors: GP102/GP104 0xe97b6c00, 0xe97b6c01; GP106/GP107 0xe97b6c00 only; GP108
  none. Copy engines 0x793ceb00..05 are listed; the KernelCE stub mask removes LCE 4..8 on
  GP102..GP106 (4 PCEs), giving CE 0x9..0xc.

Implementation: `class_db_pascal.rs` (generated, `--check` mode), `kernel_ce::
pascal_chip_descriptors`/`engines_of`, used by the 0x20800170 handler for Pascal GP102..GP108;
GV100 and all other GPUs keep `kernel_ce::engines` (GV100 list). The recorded board special
cases (GTX 1080 Ti 1b06, Quadro P2000 Mobile 1cba) are kept. [E] the GP102 table gives the
recorded GTX 1080 Ti list (`gp102_engine_list_matches_the_recorded_gtx_1080_ti_reply`), so
580 and that recording agree. For GP107 the table gives 3 copy engines with the default
topology while the recorded P2000 Mobile reply has 4; the recording is kept, not overwritten.

## Open items

- HEAP_SIZE parity needs GP106 runtime placement parity (WPR/ACR and engine structures inside
  580's internal heap) and the card's register inputs to `_nv043815rm`.
- [O] 0x00800292 (class list) still differs (stock 0x69 classes, beginning with the GP106 chip
  rows 0x9067, 0x902d, 0x90f1 …; nvdriver 0x6c from the mapped GV100 list). The same per-chip
  table is the source; not changed here.
