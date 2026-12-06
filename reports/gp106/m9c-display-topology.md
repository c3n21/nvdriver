# M9C — GP106 EVO display topology producer

This slice derives NVIDIA 580.178.04's GP106 EVO (`chip HAL 0x20` / `display IP index 7`) display topology producer from `nv-kernel.o_binary`, verifies it under Unicorn against the original 580 instructions (`tools/gp106/display_topology_oracle.py`), and implements it as a pure, in-place producer in `nv_rs_core` (`src/nvidia/src/gpu/display_outputs.rs`) feeding `PascalEvoDcb`.

## 1. Derived producer path (`580.178.04`, HAL `0x20` / IP `7`)

- **[D] Top-level entry (`_nv000059rm` `0x24e6a0` -> `_nv000057rm` `0x24db20`)**:
  - `_nv000059rm` checks DCB version `> 0x3f` (`OBJVBIOS+0x510` or `OBJDCB+0x17c`), runs `_nv000071rm`, calls `_nv000057rm(gpu, dcb_offset)`, then tail-calls `_nv000282rm(gpu, disp)`.
  - `_nv000057rm` reads `OBJDISP` (`[gpu+0x1f70]`), `OBJVBIOS` (`[gpu+0x20c8]`), `OBJDCB` (`[gpu+0x20d0]`), `OBJI2C` (`[gpu+0x20d8]`), and `OBJPMGR` (`[gpu+0x20e8]`).
- **[D] DCB / CCB / connector normalization (`_nv000066rm` `0x24d740`, `_nv021802rm` `0x252880`, `_nv060138rm` `0x25f480`, `_nv060136rm` `0x25f870`)**:
  - `_nv000066rm` unpacks the 60-byte DCB 4.x header (`hdr_len`, `entry_count`, `entry_size`, `comm_block_ptr` at `+0x8`, signature `0x4edcbdcb` at `+0xc`, `conn_ptr` at `+0x24`, `dcb_flags_word` at `+0x28..+0x2a`).
  - `_nv021802rm` reads up to 16 DCB 8-byte device entries into 12-byte records `(raw_path, raw_caps, display_id=0)` (with `OBJDCB+0x180` as `dcb_offset`), reads the CCB header at `comm_block_ptr` (`OBJDCB+0x208` = CCB version) and `ccb_count` 4-byte CCB entries, and reads the connector table header at `conn_ptr` (`version`, `hdr_size`, `entry_count`, `entry_size`, `platform` at `+0x10`) and `conn_count` 4-byte entries.
  - `_nv060138rm` / `_nv060136rm` reconcile virtualized/compute/GPIO exclusions.
- **[D] Display ID reservation & pass order (`_nv021849rm` `0x24f350`, `_nv023469rm` `0x2e2e30`)**:
  - `_nv023469rm(disp, class_id)` scans `OBJDISP+0x2b0c` starting at bit `0` (`0x5a03d8` CRT) or bit `8` (`0xdf38e6` DFP), wrapping modulo 32, sets the first free bit in `OBJDISP+0x2b0c`, and returns `1 << bit`.
  - `_nv021849rm` branches on `OBJDCB+0x208` (`ccb_version`, written by `_nv021802rm` at `0x252a26`) in Pass 1 (`0x24f451`) and Pass 2 (`0x24f5ae`):
    - When `ccb_version <= 0x40` (CCB 4.0): checks `comm_type = (ccb_entry >> 24) & 0xff` (`0x24f46f`, `0x24f5b9`), skipping entries unless `comm_type in {5, 6}`.
    - When `ccb_version > 0x40` (CCB 4.1/4.2, e.g. GP106 board `0x41`): branches to `0x24fa20` (Pass 1) and `0x24f9c8` (Pass 2), reading `bits 4:0` (I2C physical port, `0x1f` = none) and `bits 9:5` (DP AUX physical port, `0x1f` = none), and runs the DCB-entry matching loop for all `0..ccb_count-1` entries regardless of `bits 31:24` (`0x10`/`0x30`).
  - `_nv021849rm` assigns `entry.display_id` (`+0x8`) in four passes:
    1. *Pre-pass* (only when `dcb_hdr+0x28` u16 is `0`, `24f3ea` -> `24f73d`): entries with `i2c_port == 0xf` and connector `!= 0x70` (`dev_type == 0` -> bit 0; `dev_type in {2, 6, 7, 8}` -> bit 8; fallback `(raw_path & 0xb) == 3`).
    2. *Pass 1* (`24f420`): iterates CCB index `0..ccb_count-1`; for `ccb_version > 0x40` or `comm_type in {5, 6}`, iterates DCB entries matching `i2c_port == ccb_idx`: `dev_type == 0` (CRT), `dev_type in {2, 8}`, and `dev_type == 6` when `(raw_path & 0x300000) == 0`.
    3. *Pass 2* (`24f580`): iterates CCB index `0..ccb_count-1` for remaining `display_id == 0` entries matching `i2c_port == ccb_idx` (`dev_type in {6, 8}` or `dev_type <= 6 && (raw_path & 0xc) == 0`).
    4. *Pass 3* (`24f6c0`): remaining `display_id == 0` entries with `dev_type == 8`.
- **[D] Object allocation order (`_nv021797rm` `0x24fc60`, `_nv022967rm` `0x2e0c20`, `_nv022970rm` `0x2deb00`, `_nv049182rm` `0x2f5330`)**:
  - `_nv021797rm` iterates DCB entries in **DCB path order** (skipping `dev_type == 0xf` and `(raw_path >> 20) & 3 == 1`).
  - Maps `dev_type`: `0` -> CRT (`0x5a03d8`, `_nv006629rm`), `2` -> TMDS (`0xea8b34`, `_nv006695rm`), `6` -> DP (`0x272cdd`, `_nv006477rm`), `7` -> eDP (`0xdf38e6`).
  - `_nv022970rm` appends `OBJOD` to `OBJDISP+0x1b08[idx]` and `display_id` to `OBJDISP+0x1d0c[idx]`, increments `OBJDISP+0x1d88`, and records `OBJCRT` (`OBJDISP+0x1d90`, `+0x1da8`) / `OBJDFP` (`OBJDISP+0x1db0`, `+0x1ea8`) and `OBJDISP+0x2cc0` / `+0x2cc4`.
  - `_nv049182rm` sets `od+0xc0` = `i2c_port` (`0xf -> 0xff`), `od+0xc4` = `head_mask` (`(raw_path >> 8) & 0xf`), `od+0x98` = `OBJOR*` (from `OBJDISP+0x1a78` DACs / `+0x1a98` SORs), `od+0x108` = `location`, and `_nv049245rm` sets `od+0x110 = connector_index`, `od+0x114 = 1`.
  - `_nv021797rm` writes `display_id` into `OBJDCB+0x188[dcb_idx]`.
- **[D] Connector normalization & association (`_nv021848rm` `0x251340`, `_nv024771rm` `0x2e0d30`, `_nv049095rm` `0x2f5ef0`)**:
  - `_nv021848rm` validates `conn_hdr.platform` (`{0,1,2,7,8,9,0x10,0x11,0x18,0x20}`) and writes it to `OBJDISP+0x2bdc`, then normalizes each connector type (e.g. `0x42->0x40`, `0x43/0x45->0x41`, `0x50..0x53->0x30`, `0x54/0x55->0x31`, `0x56/0x57->0x46`, `0x58/0x59->0x48`, `0x60->0x73`, `0x73->0x74`).
  - `_nv024771rm` matches `od+0x110 <= conn_idx < od+0x110 + od+0x114` and calls `_nv049095rm`, which stores `(present=1, hpd, location, type)` at `od+0x120 + slot*0x10` (`+0x124=hpd`, `+0x128=location`, `+0x12c=type`; `0x74` sets `od+0x11e=1` and stores `0x46`).
- **[D] Routing-conflict mask & supported mask (`_nv023731rm` `0x2e2140`, `_nv049250rm` `0x2f74a0`, `_nv049121rm` `0x2f74f0`, `_nv023303rm` `0x2e4730`, `_nv023211rm` `0x359c50`)**:
  - `_nv023731rm` groups outputs by `od+0xc0` (`i2c_port <= 0xe`) and calls `_nv049250rm` to write `od+0x1a8` with the mask of partner `display_id`s sharing the same I2C/AUX port (`all_on_i2c[i2c] & !display_id`).
  - `_nv049121rm` intersects `od+0x1a8` with `_nv023303rm(disp, 0)` (`OBJDISP+0x2b28`, initialized to `0xffffffff`).
  - `_nv023211rm` returns `OBJDISP+0x2b0c` filtered by `OBJDCB+0xa9c` (`supported_mask`).
- **[D] Head count and head flags (not DCB-derived)**:
  - `_nv035255rm` (`0x375a60`) initializes `head+0x3c0` (available head flag) from silicon head capability HALs; `_nv025031rm` (`0x2e5d30`) / `_nv023742rm` (`0x2e43b0`) initialize `head+0x3c1` (active scanout flag).

## 2. Unicorn oracle and GP106 board result

- **[E] Synthetic oracle vectors**: `tools/gp106/display_topology_oracle.py` runs `_nv000057rm` + `_nv023731rm` + `_nv023211rm` + `_nv023303rm` on 7 synthetic DCB 4.1 images (`headless`, `single_crt`, `single_tmds`, `paired_dp_tmds`, `multi_port_out_of_order_i2c`, `connector_normalization`, `no_i2c_prepass`) and emits/checks `src/nvidia/src/gpu/display_topology_vectors.rs` (`--check` passed).
- **[O] Board ROM topology** (read-only `GP106_DCB_ROM`, decoded values only, no VBIOS bytes):
  - `supported_mask = 0xff00` (`allocated_mask = 0xff00`), `connector_table_version = 0` (`platform = 0`):

| Path | Display ID | `rm_type` (I2C/AUX) | `head_compat` | `routing_mask` (`od+0x1a8`) | Connector `(idx, kind, loc)` |
|--:|--:|--:|--:|--:|---|
| 0 | `0x0100` | 4 | `0xf` | `0x0000` | `(0, 0x31, 0)` DVI-D |
| 1 | `0x4000` | 9 | `0xf` | `0x8000` | `(1, 0x46, 1)` external DP |
| 2 | `0x8000` | 9 | `0xf` | `0x4000` | `(1, 0x46, 1)` external DP |
| 3 | `0x1000` | 8 | `0xf` | `0x2000` | `(2, 0x46, 2)` external DP |
| 4 | `0x2000` | 8 | `0xf` | `0x1000` | `(2, 0x46, 2)` external DP |
| 5 | `0x0200` | 6 | `0xf` | `0x0000` | `(3, 0x61, 3)` HDMI-A |
| 6 | `0x0400` | 7 | `0xf` | `0x0800` | `(4, 0x46, 4)` external DP |
| 7 | `0x0800` | 7 | `0xf` | `0x0400` | `(4, 0x46, 4)` external DP |

## 3. Rust implementation and remaining wiring steps

- **[A]** `src/nvidia/src/gpu/display_outputs.rs` extends `BoardOutputs` with CCB entries, `dcb_flags_word`, and `connector_platform`, and adds `PascalEvoTopology::init_from_board` (gated to `ArchFamily::Pascal` and `display_ip & 0xffff_0000 == 0x0208_0000`, built in-place) plus `build_view` returning `PascalEvoDcb<'_>`.
- **[A]** Tests added in `display_outputs.rs`: `gp106_evo_topology_matches_oracle_vectors`, `gp106_evo_topology_gating`, and `#[ignore] gp106_board_topology_matches_oracle`. Rust compilation/tests were not run locally (NO-LONG-COMMANDS MODE for `cargo`/`make`).
- **[I] Remaining wiring steps (from M9B plan items 1 and 3)**:
  1. In `gp106_vbios.rs::capture_inner`, parse the validated PROM image with `BoardOutputs::enumerate` and initialize `PascalEvoTopology::init_from_board` into per-GPU kernel-owned state (clearing on rollback/detach/replacement).
  2. At first-open control registration (`rmapi_node.rs` / `modeset_ffi::configure_live_display` under the RM API lock), gate on GP106 + display presence + EVO IP `0x0208xxxx`, resolve `subDeviceInstance` under RM object/lock discipline, and route `0x730102/0107/0240/0250/0287` through `PascalEvoDcb::control`.

## 4. Wiring

- **[D]/[A] Capture-time parse and per-GPU store (`src/nvidia/kernel/gp106_vbios.rs`, `src/nvidia/src/gpu/display_outputs.rs`)**:
  - Inside `gp106_vbios::capture_inner` (gated on `gp106_vbios_prom=1`), under `lease.lock_register_io()`, reads `NV_FUSE_STATUS_OPT_DISPLAY` (`0x21c04`, `_nv030372rm`) and, when display is present (`bit 0 == 0`), `NV_PDISP_FE_IP_VER` (`0x610018`), masked `ip & 0xffff_0000` per `_nv030825rm` (`0x5d88be..0x5d88c0`).
  - Only when `acquired.images != 0 && acquired.pci_match`, display is unfused, and `display_ip & 0xffff_0000 == 0x0208_0000`, runs `rom_dcb_factory::legacy_offset` + `BoardOutputs::enumerate_into` + `PascalEvoTopology::init_from_board` in place into `PascalEvoTopologyStore` (`EVO_TOPOLOGIES`, keyed by `gpu_id` under `EVO_LOCK`). No PROM bytes are retained after `capture_inner` returns.
  - Cleared on rollback (failed capture/init), replacement, and GPU detach/removal (`rmapi_node.rs::nv_rs_rmapi_gpu_release` and `nv_rs_rmapi_gpu_remove`).
- **[A] First-open registration and NV0073 routing (`src/nvidia/kernel/rmapi_node.rs`, `src/nvidia/kernel/modeset_ffi.rs`, `src/nvidia/src/gpu/display_channels.rs`)**:
  - `rmapi_node.rs::nv_rs_rmapi_gpu_attach_registers` passes `(gpu_id, boot0_arch, words[1])` to `modeset_ffi::configure_live_display`, which configures `DisplayEngineState` for that `gpu_id` and `ArchFamily`. `try_handle_disp_alloc` records `gpu_id` on allocated display objects via `query_object_gpu_id`.
  - Under `nv_rs_rm_api_lock` and `gp106_vbios_prom=1`, `modeset_ffi::try_handle_disp_ctrl` calls `DisplayEngineState::handle_nv0073_ctrl_with_evo`, routing `NV0073` `0x0102/0107/0240/0250/0287` (with `subDeviceInstance == 0` validation) through `PascalEvoDcb::control` when GP106 has a published `0x0208xxxx` topology. `0x0108`, `0x0245`, non-GP106 GPUs, GP106 without a published topology, and `gp106_vbios_prom=0` remain on the existing path.
- **[A] Host verification**: `gp106_evo_topology_store_lifecycle` and `gp106_evo_control_routing_and_fallthrough` in `display_outputs.rs` verify publish/replace/rollback/clear and NV0073 routing/fallthrough using synthetic vectors.
