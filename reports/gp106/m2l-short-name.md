# GP106 M2L: `NV2080_CTRL_CMD_GPU_GET_SHORT_NAME_STRING` (`0x20800111`) REA

Board: GTX 1060 6GB (`10de:1c03`, subsystem `1458:3716`, chip HAL `0x20`).
Binary: `/home/zhifan/nvdriver-ref/stock-580.178.04/nv-kernel.o_binary` (addresses are `.text`/`.rodata` offsets from `nvk580.dis`).
Tags: `[O]` observed in `cap-cuda_basic.jsonl` / `cap-smi.jsonl`, `[D]` static disassembly / ELF relocation inspection, `[I]` inference.

## Summary

- **Stock output `[O]`:** `cap-cuda_basic.jsonl` seq 68 (`0x20800111`, 64 bytes) returns `"GP106-A\0..."` (`47503130362d4100...`).
- **Offline derivability:** **No.** The 16-byte lookup tag (`GPU+0x6e18`) and 16-byte AES-128 / HMAC-SHA256 key (`GPU+0x6e28`) are **not** in `nv-kernel.o_binary` and are not derived by host RM from `chip_id` or PCI IDs; they are written at runtime by the signed PMU firmware into the PMU super-surface (`+0x10610..+0x10644`) during PMU `UNIT_INIT`. Per task rules, we stop at the analysis and implementation plan.

---

## 1. Exact Path at `0x603a1c`, Encrypted Database, Algorithm, and Key Origin `[D]`

### Call chain
`_nv057842rm` (`0x5cdcc0`) -> `GPU+0x110` `_nv030699rm` (`0x603e20`, passes `pci_dev_id = *(u16*)(GPU+0xcee)`) -> `_nv000078rm` (`0x603d00`, `.text+0x603cfc`).

Because `GPU+0x6d38 == 0` (and `0x1c03` is absent from the 86-entry plaintext table at `.rodata+0x4cdfbc2`), `_nv000078rm` branches at `0x603d23` to `0x603da0` and calls `_nv019378rm` (`0x603a20`, relocation `.text+0x603a1c`).

### Where the key and tag come from
The host driver does **not** read a fuse register or issue a separate post-init RPC for the name key:
1. During PMU `UNIT_INIT` (`0x0f`), `_nv051847rm` (`0x9f6f40`, and also `_nv051869rm` at `0x9fc7b0`) calls `_nv052268rm` (`0xa031d0`).
2. `_nv052268rm` calls `_nv052565rm` (`0xa097c0`) -> `_nv052579rm` (`0xa09f30`) on the PMU super-surface (`edx=0x10610, ecx=0x34, r8d=1`), then reads `0x34` bytes at `super_surface + 0x10610`:
   - `+0x10610` (4 B): magic `0xa7c66ad2`
   - `+0x10614` (16 B): copied to `OBJPMU+0xd65`
   - `+0x10624` (16 B): passed to `_nv000079rm` (`0x603900`) -> `GPU+0x6e18` (**16-byte lookup tag**)
   - `+0x10634` (16 B): passed to `_nv000079rm` (`0x603900`) -> `GPU+0x6e28` (**16-byte cryptographic key**)
3. `_nv000079rm` sets `GPU+0x6df0 = 1` (keys loaded, not yet decrypted).

### Where the ciphertext lives (`.rodata`)
`_nv019378rm` (`0x603a20`) scans two tables in `.rodata` (each entry is `0x18` bytes = 3 pointers: `(tag_16B_ptr, ct_ptr, hmac_ptr)`):
- **Table 1** (`.rodata+0x4cd8140`, `0x4de` = 1,246 entries, 3,738 relocations in `.rela.rodata`; entry 0 tag at `.rodata+0x4c70afb`):
  `0x603b05..0x603b85` compares `GPU+0x6e18` against `tag_16B_ptr` (`_nv052694rm` `memcmp`, 16 bytes). On match, calls `_nv019379rm(pGpu, 0, ct_ptr, hmac_ptr, is_sub=0)` (`0x603500`).
- **Table 2** (`.rodata+0x4cc8fe8..0x4cd8130`, 2,573 entries; entry 0 tag at `.rodata+0x4c70b0c`):
  `0x603b8d..0x603cd6` counts all entries matching `GPU+0x6e18`, allocates `GPU+0x6e10`, and calls `_nv019379rm(pGpu, idx, ct_ptr, hmac_ptr, is_sub=1)` for each match (used by `_nv000171rm` at `0x603eb0` for `0x20800110` subsystem-qualified full names).

### Algorithm and mode (`_nv019379rm` at `0x603500`)
- Blob format at `ct_ptr`: byte `0` is `n_blocks` (`u8`), followed by `16 * n_blocks` bytes of ciphertext.
- **Authentication:** Calls `_nv035583rm` (`0x0c12a0`, **HMAC-SHA256** using `0x36`/`0x5c` pads and `_nv046890rm` SHA-256) over `ct_ptr[0 .. 1 + 16*n_blocks]` with 16-byte key `GPU+0x6e28`. Compares the 32-byte digest against `hmac_ptr`; mismatch returns `0x1f`.
- **Decryption:** Calls `_nv017008rm` (`0x0c13f0`, **AES-128** key schedule, 10 rounds `0xa` at `ctx+0x200`) with 16-byte key `GPU+0x6e28`, then loops `n_blocks` times calling `_nv017006rm` (`0x0c2440`, **AES-128-ECB** single-block decrypt) on `ct_ptr + 1 + 16*i`.
- **Plaintext record (`is_sub == 0`):**
  - `pt[0]`: `short_len`, `pt[1]`: `second_len`
  - `pt[2..4]`: `u16` -> `GPU+0x6df8` (`pci_device_id`), `pt[4..6]`: `u16` -> `GPU+0x6dfa`
  - `pt[6 .. 6+short_len]` -> `GPU+0x6e00` (NUL-terminated short name returned by `_nv000078rm` at `0x603de5`)
  - `GPU+0x6e08 = short_len + 1`, `pt[6+short_len ..]` -> `GPU+0x6e00 + GPU+0x6e08`
- Sets `GPU+0x6df0 = 2` (`0x603bf7`). (If `GPU+0x6df0 == 0` and neither `GPU+0x90e` nor `GPU+0x4de2` is set, returns `0x56` `NV_ERR_NOT_SUPPORTED`; if simulated/virtual, `_nv019380rm` at `0x603400` sets `"Simulated GPU"` / `"Graphics Device"`.)

---

## 2. Timing and PMU/SEC2 Mechanism `[D]`

- **Key capture (once at RM/PMU init):** PMU firmware writes the `0x34`-byte block at `super_surface + 0x10610..0x10644` before posting `UNIT_INIT` (`0x0f`) on `MSGQ`. `_nv051847rm` -> `_nv052268rm` -> `_nv000079rm` copies `+0x10624` and `+0x10634` into `GPU+0x6e18` / `GPU+0x6e28` and sets `GPU+0x6df0 = 1`.
- **Decryption (lazy, at first query):** The first call to `_nv000078rm` (`0x20800111`), `_nv000077rm` (`0x604020`), or `_nv000171rm` (`0x20800110`) runs `_nv019378rm` (`GPU+0x6df0 == 1 -> 2`), decrypting and caching `GPU+0x6e00` and `GPU+0x6e10`. Subsequent queries hit `GPU+0x6df0 == 2` at `0x603af0..0x603af3 -> 0x603c08` and return the cached string.
- **Relation to `nvdriver`:** `src/nvidia/src/gpu/pmu_fbq.rs` (`BUILD_FIELDS: [0x1_0624, 0x1_0634]`) and `src/nvidia/src/gpu/gp107_pmu_init.rs` (`Receipt::build`) **already read** both 16-byte fields during `gp107_pmu_init::start`, and `src/nvidia/kernel/gp107_pmu.rs` (`init_done`) already reads the magic at `BUILD_MAGIC_OFFSET = 0x1_0610` (`0x4c47_00db`). `gp107_pmu.rs::start` currently only logs `receipt.falcon_value` and discards `receipt.build`.

---

## 3. Offline Derivability & Live Inputs in In-Guest `mmiotrace` `[D]`

- **Not derivable offline:** Both `tag` (`0x10624`) and `key` (`0x10634`) are generated at runtime by the signed PMU firmware and do not exist in `nv-kernel.o_binary`.
- **Live inputs required:** The `0x34`-byte PMU super-surface block at `+0x10610..+0x10644` (specifically `magic == 0xa7c66ad2`, `tag` at `+0x10624`, `key` at `+0x10634`).
- **What an in-guest `mmiotrace` will show:**
  1. **PMU `UNIT_INIT` handshake on BAR0:** `NV_PPWR_FALCON_IRQSTAT` (`0x10a008`), `NV_PPWR_PMU_MSGQ_HEAD` (`0x10a4c8`), `NV_PPWR_PMU_MSGQ_TAIL` (`0x10a4cc`).
  2. **Super-surface read (aperture-dependent):**
     - If the PMU super-surface is in **VIDMEM** mapped over **BAR2** (or accessed via `NV_PRAMIN` `0x700000..0x7fffff`), host RM's read of `+0x10610..+0x10644` appears as `0x34` bytes of BAR2 (or `NV_PRAMIN`) reads at `super_surface_bar2_base + 0x10610..0x10644`.
     - If the PMU super-surface is in **sysmem** (host RAM), the read is a CPU RAM load and will **not** appear in `mmiotrace`. Likewise, the PMU Falcon's internal CSB/fuse reads that derive `+0x10624`/`+0x10634` occur inside the Falcon and are invisible to host `mmiotrace` `[I]`.

---

## 4. Smallest Implementation Plan (Opt-In, Gated to GP106/Pascal + `gp106_pmu=1`)

1. **Retain `Receipt.build` in `gp107_pmu.rs`:**
   In `src/nvidia/kernel/gp107_pmu.rs::start`, keep `receipt.build: [[u8; 16]; 2]` from `gp107_pmu_init::start` (gated to `gp106_pmu=1` / Pascal) and store `(tag: [u8; 16], key: [u8; 16])` on the GPU state (e.g. `GpuProps` / `GpuTable`).
2. **Table 1 database in `nv_rs_core`:**
   Extract the Table 1 `(tag_16B, ct_blob, hmac_32B)` entries from `.rodata+0x4cd8140` (1,246 entries) into a compact `no_std` table in `nv_rs_core`.
3. **Pure `#![no_std]` non-SIMD HMAC-SHA256 + AES-128-ECB decrypt:**
   Reuse the `Sha256State` / AES S-box pattern from `src/nvidia/kernel/uvm_interface_ffi.rs` (extended with AES-128 10-round decryption key schedule + inverse S-box/MixColumns) to implement `_nv019378rm` / `_nv019379rm` lazily on the first `0x20800111` (`gpu_short_name_string`) query when `pmu_build` is present, caching the decrypted short name (`GPU+0x6e00` equivalent) and falling back to the existing `gpu_short_name_string` when `gp106_pmu=0`.
4. **Verification:**
   Once a live `gp106_pmu=1` run records `Receipt.build` (`0x10624`, `0x10634`), add a unit test in `src/nvidia/src/rmapi/gpu_tests.rs` passing that recorded fixture and asserting `0x20800111` returns `"GP106-A\0..."`.

---

## 5. Implementation & Oracle Verification (`T-M2L2`)

- **Table 1 generator (`tools/generate_short_name_table.py` -> `src/nvidia/src/gpu/short_name_table.rs`):** Extracts all `1,246` (`0x4de`) Table 1 `(tag[16], hmac[32], ct)` entries from `.rodata+0x4cd8140` of the SHA-256-verified 580.178.04 `nv-kernel.o_binary`, verifying `_nv019379rm`'s `1 + 16 * ct[0]` length calculation (`n_blocks` in `2..=5`, `59,646` ciphertext bytes total). Wired into `Makefile` `check-maintainer` (`--check`).
- **`nv_rs_core` implementation (`src/nvidia/src/gpu/short_name.rs`):** Pure `#![no_std]`, `#![forbid(unsafe_code)]`, integer-only SHA-256, HMAC-SHA256 (`_nv035583rm`), AES-128-ECB decryption (`_nv017008rm` / `_nv017006rm`), and `_nv030699rm` -> `_nv000078rm` -> `_nv019378rm` / `_nv019379rm` state machine (`Unloaded` -> `KeyLoaded` -> `Decrypted`, matching status codes `0x40`, `0x1f`, `0x57`, `0x56`, `0x0`).
- **Unicorn oracle (`tools/gp106/short_name_oracle.py` -> `src/nvidia/src/gpu/short_name_vectors.rs`) `[E]`:** Executes the original 580.178.04 `_nv030699rm` -> `_nv000078rm` -> `_nv019378rm` -> `_nv019379rm` code in Unicorn on three synthetic scenarios: (1) Table 1 entry 0 tag with wrong synthetic key (`0x1f` HMAC failure, state reset to `0`), (2) injected synthetic Table 1 entry with known key/HMAC/AES-128-ECB ciphertext (`0x0` success, `"GP106-SYNTH\0"` reply, state `2`), and (3) unmatched synthetic tag (`0x57`, state reset to `0`). Rust unit tests verify FIPS 180-4 SHA-256, FIPS-197 AES-128 decrypt, and bit-for-bit parity with all three Unicorn vectors.
- **Gated wiring:** `gp107_pmu.rs::Session::start` retains `Receipt.build` (`[tag, key]`), forwards it through `Gp107RuntimeResources::pmu_build` into `GpuFacts.short_name` in `rmapi_node::activate_legacy_runtime` only on Pascal non-GP100 with `gp106_pmu=1`, and `gpu_short_name_string_for_gpu` answers `0x20800111` from the lookup when loaded (falling back to `gpu_short_name_string` otherwise). Neither tag nor key is ever logged or printed.
