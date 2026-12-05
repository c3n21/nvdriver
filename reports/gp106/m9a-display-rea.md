# M9A: REA of NVIDIA 580.178.04 Display Path on GTX 1060 (GP106)

Snapshot: 2026-12-05. Worktree on `gp106/dev`. Analysis and plan only; no driver code, no hardware access, no module loads.

**Evidence tags:**
- **[D]** Disassembly of 580.178.04 `nv-kernel.o_binary` (`nvk580.dis`) and `nv-modeset-kernel.o_binary` (`/tmp/nvkms580.dis`)
- **[E]** Existing Unicorn execution of 580.178.04 instructions (e.g., `tools/gp106/pascal_class_tables.py` -> `class_db_pascal.rs`)
- **[A]** Static source/ABI analysis of `nvdriver`, 580.178.04 `kernel-open/nvidia-{modeset,drm}`, `open-gpu-doc` (`cl987d.h`, `cl927c.h`), and `open-gpu-kernel-modules` 620.70.06
- **[O]** Observed in prior `reports/gp106/` logs or 580 `.rodata` tables
- **[I]** Inference from the above

---

## 1. Display HAL, IP Index, and Classes for Chip `0x20` (GP106) vs. `nvdriver` Today

### 1.1 What 580.178.04 Binds for Chip `0x20` (GP106)

- **Display IP version & index:**
  - `gpuInitDispIpHal` (`_nv030825rm` at `0x5d8870`) maps the masked hardware display IP version (`ipver & 0xffff0000`) via `_nv006053rm` (`0xbf2680`) to a `DispIpHal` index stored at `hal_info + 0x12` (`[r12+0x12]`) **[D]**.
  - `_nv006053rm` maps: `0x02040000` (v02_04) -> `0x3`, `0x02050000` (v02_05) -> `0x4`, `0x02060000` -> `0x5`, `0x02070000` (v02_07, GP100) -> `0x6`, **`0x02080000` (v02_08, GP102/104/106/107/108) -> `0x7`**, `0x02090000` -> `0x8`, `0x03000000` (Volta) -> `0x9`, `0x04000000` (Turing) -> `0xa`, `0x0` (headless/disabled) -> `0x14` **[D]**.
  - `OBJDISP` reads `NV_PDISP_FE_IP_VER` (`0x0061_0018`, `_nv024198rm` / `_nv024200rm` / `_nv024202rm`) **[D]**, **[A]**. For GP106 (chip `0x20`), `ipver` is `0x02080000` (`DispIpHal` index `7`) **[I]**.
  - `DpuIpHal` (`_nv006054rm` at `0xbf2800`) maps `0x02070000` -> `3`, `0x02080000` -> `4`, `0` -> `5` **[D]**.
  - `_nv005910rm` (`0xb47b00`) binds the `OBJDISP` class allocator `_nv040153rm` for `DispIpHal` indices `3..8` (`0x1f8` bitmask = `v02_04..v02_09`) **[D]**.

- **RM Display Classes for Chip `0x20` (`GP106_GP107` table `_nv030505rm`):**
  Verified by Unicorn execution of `_nv005978rm` on chip `0x20` (`src/nvidia/src/rmapi/providers/class_db_pascal.rs:76-139`, engine descriptor `0x55952e00` = `ENGINE_DISPLAY`) **[E]**:
  - `0x0073` — `NV04_DISPLAY_COMMON` (`DispCommon`)
  - `0x9870` — `NV9870_DISPLAY` (`OBJDISP` root display object; `0x5070` is the G80 ancestor, `0x9470` GM10x, `0x9570` GM20x, `0x9770` GP100, `0x9870` GP102–GP108) **[D]**, **[E]**
  - `0x9571` — `NV9571_DISP_SF_USER` (BAR0 `0x640000`, size `0x40000` per `_nv023584rm` at `0x369080`) **[D]**, **[E]**
  - `0x987d` — `NV987D_CORE_CHANNEL_DMA` (Core EVO DMA channel, channel `0`, BAR0 `0x640000`, size `0x1000`) **[D]**, **[E]**
  - `0x927c` — `NV927C_BASE_CHANNEL_DMA` (Base EVO DMA channel, per head `0..3`, channel `head + 1`, BAR0 `0x641000 + head*0x1000`) **[D]**, **[E]**
  - `0x917e` — `NV917E_OVERLAY_CHANNEL_DMA` (Overlay EVO DMA channel, per head `0..3`, channel `head + 5`, BAR0 `0x645000 + head*0x1000`) **[D]**, **[E]**
  - `0x917b` — `NV917B_OVERLAY_IMM_CHANNEL_PIO` (Overlay immediate PIO channel, per head `0..3`, channel `head + 0x0d`, BAR0 `0x64d000 + head*0x1000`) **[D]**, **[E]**
  - `0x917a` — `NV917A_CURSOR_CHANNEL_PIO` (Cursor immediate PIO channel, per head `0..3`, channel `head + 0x11`, BAR0 `0x651000 + head*0x1000`) **[D]**, **[E]**
  - Note: 580 `nv-modeset-kernel.o_binary` `.rodata+0x125ec0` holds the `0x9870`/`0x987d` EVO HAL entry (`stride 0x350` vs `0x9770` at `0x126210`), and explicitly scans the RM class list (`[rdi+0x9d0]`) for `0x927c` (`_nv003145kms` at `0x622a0`), `0x917e` + `0x917b` (`_nv003146kms` at `0x62370`), and `0x0073` (`_nv003169kms` at `0x649fd`) **[D]**.

### 1.2 Inventory of `nvdriver`'s Display Code Today & Gaps vs. GP106 EVO

| File | Current Implementation | Gap / Difference for GP106 EVO |
|---|---|---|
| `src/nvidia/src/gpu/display.rs:52-98,196-230` | `DisplayProfile::for_family(Pascal)` has **exact** GP106 classes (`0x9870`, `0x9571`, `0x987d`, `0x927c`, `0x917b`, `0x917a`, `0x917e`, `is_nvdisplay: false`) and fuse helpers (`0x21c04`, `0x1373a0`) **[A]**. | Profile data is accurate, but nothing in the kernel runtime uses `is_nvdisplay == false` to drive EVO hardware. |
| `src/nvidia/src/gpu/display_channels.rs:133-240` | `evo_v0205_channel_num` (`_nv040093rm`), `evo_user_area` (`(ch+0x640)*0x1000`), and `disp_sf_user_area` (`0x640000`) match 580 EVO **[A]**. | — |
| `src/nvidia/src/gpu/display_channels.rs:348-375,1514-2100` | `DisplayEngineState` (`DISP_ENGINE`) is a **pure in-memory state machine** (`new_headless()` / `configure_display()`). Never reads/writes BAR0 EVO registers, DCB, I2C/AUX, or SORs **[A]**. Also note two `NV0073` ID mismatches vs 580 `nvkms580.dis`: `GET_CONNECT_STATE` is `0x00730109` (`:354`, 580 uses `0x00730108`), `GET_SUPPORTED` is `0x00730116` (`:355`, 580 uses `0x00730107`) **[D]**, **[A]**. | Cannot probe real GP106 connectors, EDID, or program heads/SORs. |
| `src/nvidia/src/gpu/display_kms.rs:15-26,100-145` | Hardcodes `NVDisplay` head timing IRQ regs (`0x611800`, `0x611a00`) and `NV_PDISP_CORE_PUT = 0x680000` (only defines `NV_PDISP_EVO_CORE_PUT = 0x640000` as an unused constant) **[A]**. | Wrong BAR0 offsets for EVO vblank IRQs and Core PUT. |
| `src/nvidia/src/gpu/nvdisp_pushbuf.rs:1-1578` | NvDisplay v3/v4/v5 (`0xc37d..0xcc7d`, `0xc37e..0xcc7e`) pushbuffer encoder only (`0x2000 + head*0x400/0x800`, Window channel `0xc37e+`) **[A]**. | EVO `0x987d` Core uses head base `0x0400 + head*0x300` and `0x927c` Base channel (`0x0400` surface methods, `FORMAT` in bits `15:8`, `MEMORY_LAYOUT` in bit `24`), not NvDisplay Windows **[A]**. |
| `src/nvidia/src/gpu/display_outputs.rs:1-376` | Full 580-parity VBIOS DCB 4.x device + connector table parser (`BoardOutputs::enumerate`) **[A]**. | Tested offline; not wired to GP106 PROM VBIOS or display init. |
| `src/nvidia/src/rmapi/providers/class_db_pascal.rs:76-139` | `GP106_GP107` table already exposes `0x0073`, `0x917a`, `0x917b`, `0x917e`, `0x927c`, `0x9571`, `0x9870`, `0x987d` **[E]**. | `modeset_ffi.rs` intercepts display allocs/controls before `rmapi_node` when `!has_live_gsp_display()` **[A]**. |
| `src/nvidia/kernel/modeset_ffi.rs:115-124,735-876` | `configure_live_display` calls `disp_mut().configure_display(family, 4, 0xff, 0x0f, &[])` (synthetic 4-head, empty EDID) **[A]**. `query_gpu_caps` (`:790-809`) returns `display_present` and `DisplayProfile` classes, `generic_page_kind = 0xfe`, `page_kind_generation = 0` for Pascal, `is_gsp_rm = 0` **[A]**. `handle_nvos61_vblank_cb` (`:260,281`) only arms hardware vblank IRQs on `ga10x` **[A]**. | No real Pascal display init, no DCB/EDID/SOR/DP/HDMI RM handlers, no Pascal vblank IRQ arming, and `nv_rs_modeset_gsp_*` (`:1001-1115`) is GSP-only (no non-GSP VRAM/CtxDma display path wired). |
| `kernel-open/modeset_bridge/modeset_bridge.c` & `nv_modeset_abi.h` | Exports `nvidia_get_rm_ops` with exact 580.178.04 `CONFIG_MODVERSIONS` CRC and `rm_kernel_rmapi_op` opcodes (`0x00..0x3e`) **[A]**. | **Reusable** for running stock `nvidia-modeset.ko` once `nvidia_rs.ko` implements the RM alloc/control/map/vblank ops for EVO! |
| `kernel-open/nvidia-modeset/nvidia_rs_modeset.c:730-899,1755-1960` | Clean-room NVKMS replacement: only supports NvDisplay (`0xc570+`), maps `0x680000..0x6e0000` (`:898`), allocates Window channels (`:812`), and emits NvDisplay pushbuffer methods (`:1755+`) **[A]**. | Does not support EVO (`0x9870`/`0x987d`/`0x927c`), `0x640000` mapping, or `0x5070` controls. |
| `kernel-open/nvidia-drm/nvidia_rs_drm.c` | Clean-room DRM driver talking to `nvidia_rs_modeset.ko` via `nv_rs_kms_kapi` (`nv_rs_drm_crtc`, `nv_rs_drm_connector`, atomic commit, `drm_gem`) **[A]**. | **Reusable** above NVKMS once NVKMS (stock or `nvidia_rs_modeset.c`) exposes Pascal connectors/heads/surfaces. |
| `src/nvidia/src/nvkms/mod.rs` & `src/nvidia/src/drm/mod.rs` | 580.178.04 `NVKMS` 66-entry ioctl size table + UAPI validators + ownership/surface tracking + `nvidia-drm` GEM/PRIME/semsurf validators **[A]**. | **Reusable** UAPI/validation layer. |

---

## 2. 580's Display Bring-up on GP106

### 2.1 Display Engine Init & Ownership (vs. VBIOS / EFI GOP Scanout)

1. **Fuse & IP detection (RM):** RM checks `NV_FUSE_STATUS_OPT_DISPLAY` (`0x21c04`, bit 0 == 0) and `0x1373a0`, reads `NV_PDISP_FE_IP_VER` (`0x610018`), and binds `DispIpHal` index `7` (`0x02080000`) via `_nv030825rm` + `_nv006053rm` **[D]**.
2. **Display instance memory & PB client (RM):** `_nv025114rm` (`0x3ae6f0`) / `_nv025112rm` (`0x34b8b0`) program `NV_PDISP_FE_INST_MEM0` (`0x610010`, aperture target) and `NV_PDISP_FE_INST_MEM1` (`0x610014`, `(addr >> 16) & 0x7fffffff`) with the display instance memory (`dispInstMem`) **[D]**. `_nv022758rm` (`0x3d7d30`) initializes EVO display state and channel control registers (`0x610700 + i*8`, `_nv023355rm`) **[D]**.
3. **VBIOS / EFI GOP handoff (DRM + NVKMS + RM):**
   - `nvidia-drm` (`nvidia-drm-drv.c:2032-2062`) calls `drm_aperture_remove_conflicting_pci_framebuffers` / `aperture_remove_conflicting_pci_devices` on probe when `fbdev=1` to evict `efifb`/`simpledrm` **[A]**.
   - `nvidia-modeset` allocates `NV01_MEMORY_FRAMEBUFFER_CONSOLE` (`0x0076`) and issues `NV0076_CTRL_CMD_NOTIFY_CONSOLE_DISABLED` (`0x760101`, seen at `0x63e28` in `/tmp/nvkms580.dis`) and `NV0080_CTRL_CMD_OS_UNIX_VT_SWITCH` (`0x801e01`, seen at `0x63c0b`) before taking over scanout from VGA/GOP **[D]**, **[A]**.

### 2.2 EVO Channel Setup (Pushbuffers, Notifiers, Error Handling)

Per 580 `nvkms580.dis` (`_nv003145kms` at `0x622a0`, `_nv003146kms` at `0x62370`, `_nv003169kms` at `0x649fd`) and `nvkms-rm.c:2933-3054` **[D]**, **[A]**:
1. **RM object hierarchy:** `nvidia-modeset` allocates `0x0080` (Device) -> `0x2080` (Subdevice) -> `0x0073` (`DispCommon`) -> `0x9870` (`NV9870_DISPLAY`, parent Device) -> `0x9571` (`DispSfUser`, parent Subdevice).
2. **DMA channels (`0x987d` Core, `0x927c` Base, `0x917e` Overlay):**
   - For each channel, `nvidia-modeset` allocates two DMA buffers (`NV01_MEMORY_SYSTEM` `0x003e` or vidmem + `NV01_CONTEXT_DMA` `0x0002`): a **pushbuffer** (4 KiB ring) and a **notifier** surface (`OS03_FLAGS_TYPE_NOTIFIER`).
   - Calls `RmAlloc` (`op = 0x15`) with parent `0x9870` and `NV50VAIO_CHANNELDMA_ALLOCATION_PARAMETERS` (40 bytes: `channelInstance` = `0` for Core or `head` for Base/Overlay, `hObjectBuffer` = PB CtxDma, `hObjectNotify` = Notifier CtxDma, `offset` = `0`).
   - Calls `RmMapMemory` (`op = 0x21`) on `(hSubdevice, hChannel)` for `0x1000` bytes to map the channel's BAR0 user area (`0x640000 + ch * 0x1000`, where `+0x00` = `PUT` and `+0x04` = `GET`).
   - **Pascal HW bug 235044 workaround:** The last 12 dwords of the Core pushbuffer cannot be used (`offset_max = PB_SIZE - 48`) **[A]**.
   - `InitChannel` programs `NV987D_SET_CONTEXT_DMA_NOTIFIER` (`0x0088`) / `NV927C_SET_CONTEXT_DMA_NOTIFIER` (`0x00a4`).
3. **PIO immediate channels (`0x917b` OverlayImm, `0x917a` CursorImm):**
   - Allocated with `NV50VAIO_CHANNELPIO_ALLOCATION_PARAMETERS` (16 bytes: `channelInstance = head`, `hObjectNotify`) and mapped (`0x1000` bytes) for direct PIO register writes (`0x64d000 + head*0x1000` and `0x651000 + head*0x1000`).
4. **Error handling & sync:**
   - `nvidia-modeset` polls `GET` vs `PUT` with timeout, checks channel status/errors via `NV5070_CTRL_CMD_GET_CHANNEL_INFO` (`0x5070010b`), uses `NV5070_CTRL_CMD_SET_ACCL` (`0x5070010c`) to accelerate/drain stuck channels during teardown, and sets `NV5070_CTRL_CMD_SET_RMFREE_FLAGS` (`0x50700117`, `PRESERVE_HW`) on clean handoff **[D]**, **[A]**.

### 2.3 Modeset of One Head with One SOR (DP / HDMI / DVI per DCB)

1. **Discovery & link setup (`NV0073` controls in `nvkms580.dis`):**
   - `0x00730101` (`GET_CAPS_V2`), `0x00730102` (`GET_NUM_HEADS`), `0x00730287` (`GET_ALL_HEAD_MASK`), `0x00730107` (`GET_SUPPORTED` — returns `displayId` bitmask from VBIOS DCB), `0x00730108` (`GET_CONNECT_STATE`), `0x00730240` (`SPECIFIC_GET_TYPE`), `0x00730250` (`SPECIFIC_GET_CONNECTOR_DATA`), `0x00730245` (`SPECIFIC_GET_EDID_V2` over DDC I2C / DP AUX) **[D]**.
   - **Pre-modeset SOR & link config:**
     - `0x00731140` (`DFP_GET_INFO`), `0x00731152` (`DFP_ASSIGN_SOR`) — RM assigns an available SOR to `displayId` and configures `NV_PDISP_FE_SOR_CLK_MUX` **[D]**, **[A]**.
     - **HDMI/DVI:** `0x00730273` (`SPECIFIC_SET_HDMI_ENABLE`), `0x00730288` (`SPECIFIC_SET_OD_PACKET` for AVI InfoFrames), `0x00730275` (`SET_HDMI_AUDIO_MUTESTREAM`) **[D]**.
     - **DP:** `0x00731343` (`DP_CTRL` — link training, lane count, link rate), `0x00731362` (`DP_SET_STREAM_CONFIG`), `0x50700457` (`SET_SOR_FLUSH_MODE`) **[D]**.
   - **IMP check:** `0x50700109` (`NV5070_CTRL_CMD_IS_MODE_POSSIBLE`) validates pclk/viewport/bandwidth against memory clocks **[D]**.
2. **Base channel (`0x927c`, instance = `head`) surface programming (`cl927c.h`):**
   - Bind scanout buffer `CtxDma` via `NV927C_SET_CONTEXT_DMAS_ISO(0)` (`0x00c0`).
   - `NV927C_SURFACE_SET_OFFSET(0, 0)` (`0x0400`), `NV927C_SURFACE_SET_SIZE(0)` (`0x0408`: `width | (height << 16)`), `NV927C_SURFACE_SET_STORAGE(0)` (`0x040c`: `block_height[3:0] | (pitch_units << 8) | (is_pitch << 24)`), `NV927C_SURFACE_SET_PARAMS(0)` (`0x0410`: `hw_format << 8`), `NV927C_SET_PRESENT_CONTROL` (`0x0084`), `NV927C_UPDATE` (`0x0080`, `INTERLOCK_WITH_CORE_ENABLE` = `1`) **[A]**.
3. **Core channel (`0x987d`) raster/SOR programming (`cl987d.h`, head base `0x0400 + head*0x300`):**
   - `NV987D_SOR_SET_CONTROL(sor)` (`0x0200 + sor*0x20`: protocol + `owner_mask = 1 << head`).
   - `NV987D_HEAD_SET_CONTROL` (`0x408`), `RASTER_SIZE` (`0x414`), `RASTER_SYNC_END` (`0x418`), `RASTER_BLANK_END` (`0x41c`), `RASTER_BLANK_START` (`0x420`), `PIXEL_CLOCK_FREQUENCY` (`0x450`), `PIXEL_CLOCK_CONFIGURATION` (`0x454`), `PIXEL_CLOCK_FREQUENCY_MAX` (`0x458`), `CONTROL_OUTPUT_SCALER` (`0x494`), `VIEWPORT_SIZE_IN` (`0x4b8`), `VIEWPORT_SIZE_OUT` (`0x4c0`), `BASE_CHANNEL_USAGE_BOUNDS` (`0x4d0`).
   - `NV987D_SET_NOTIFIER_CONTROL` (`0x0084`), `NV987D_UPDATE` (`0x0080`, `INTERLOCK_WITH_BASE(head)`) **[A]**.
   - Advance `PUT` in `0x640000` (Core) and `0x641000 + head*0x1000` (Base); RM services `SUPERVISOR_1/2/3` interrupts from PDISP during Core `UPDATE` to program PLLs (`VPLL`), SOR pads, and clock dividers **[I]**.

### 2.4 Responsibility Split: RM vs. `nvidia-modeset.ko` vs. Firmware

| Component | Runs in RM (`nvidia.ko` / `nvidia_rs.ko`) | Runs in `nvidia-modeset.ko` (NVKMS) | Runs in Firmware |
|---|---|---|---|
| **VBIOS DCB, I2C/DDC, DP AUX** | Parses DCB, owns I2C (`0x402c`) & DP AUX pads, serves `NV0073` EDID/connect/type | Queries `NV0073`, parses EDID modepool, runs DP library (`dp/`) over AUX | None (CPU in RM) |
| **PLL / Clocks / SOR Pads / IMP** | Programs `VPLL`, SOR macro/pad power, `NV5070_CTRL_CMD_IS_MODE_POSSIBLE`, `SUPERVISOR` IRQ handlers | Issues `NV0073_CTRL_CMD_DFP_ASSIGN_SOR`, `DP_CTRL`, `SET_HDMI_ENABLE`, `IS_MODE_POSSIBLE` | PMU/DPU optional for HDCP/PSR; **no GSP-RM** on Pascal |
| **EVO Channels & Pushbuffers** | Allocates channel HW slot (`0x610700`), binds PB/Notifier `CtxDma` in `dispInstMem`, maps `0x640000+` | Builds Core (`0x987d`) & Base (`0x927c`) pushbuffers, writes `PUT`, polls notifiers | Display FE DMA engine executes pushbuffers |
| **DRM / KMS / Scanout** | Vblank IRQ (`NVOS61`) & hotplug event dispatch | `nvkms-kapi` (`nvidia-drm` backend) + `/dev/nvidia-modeset` ioctls | — |

---

## 3. Minimal Vertical Slice Plan for `nvdriver` (First Visible Output on GP106)

**Strategy:** Use **`nvidia_rs.ko` + `nvidia_rs_modeset_bridge.ko` + stock `nvidia-modeset.ko` + stock `nvidia-drm.ko`** first (or `nvidia_rs_drm.ko` once KAPI is bridged), so we only implement the **RM side** of EVO display in `nvdriver` and let stock `nvidia-modeset.ko` handle modepool, DP/HDMI state machines, and EVO pushbuffer encoding!

Ordered implementation steps:
1. **Fix `NV0073` IDs & wire real GP106 VBIOS DCB (`nv_rs_core`):**
   - Fix `NV0073_CTRL_CMD_SYSTEM_GET_SUPPORTED` (`0x00730107`) and `GET_CONNECT_STATE` (`0x00730108`) in `display_channels.rs:354-355` **[A]**.
   - Feed GP106 PROM VBIOS (`gp106_vbios_prom=1` already exists) into `display_outputs::BoardOutputs::enumerate` to populate real `displayId`s, connector types (DP/HDMI/DVI), DDC I2C ports, and SOR masks **[A]**, **[I]**.
2. **Pascal Display Engine Init & `dispInstMem` (`src/nvidia/kernel/`):**
   - Allocate `dispInstMem` (VRAM/sysmem), program `NV_PDISP_FE_INST_MEM0/1` (`0x610010`/`0x610014`), and initialize PDISP FE/interrupts (including `SUPERVISOR_1/2/3` and head vblank `EVTs` — Pascal EVO vblank regs, not NvDisplay `0x611800`) **[D]**, **[I]**.
3. **I2C / DDC EDID Read & DP AUX (`src/nvidia/kernel/`):**
   - Implement `0x402c` I2C bit-banging / HW I2C for DDC `0x50` to serve `NV0073_CTRL_CMD_SPECIFIC_GET_EDID_V2` (`0x00730245`) and `GET_CONNECT_STATE` (`0x00730108`) **[A]**, **[I]**. (Start with HDMI/DVI single fixed mode if DP AUX link training is deferred, or add DP AUX for `0x00731343`.)
4. **EVO Channel Allocation & `CtxDma` Binding (`modeset_ffi.rs` + `rmapi_node.rs`):**
   - Implement `NV50VAIO_CHANNELDMA_ALLOCATION_PARAMETERS` for `0x987d` (Core) and `0x927c` (Base): bind PB & Notifier `CtxDma` into `dispInstMem` and map `0x640000 + ch*0x1000` on `RmMapMemory` (`op = 0x21`) **[D]**, **[A]**.
   - Route non-GSP `nv_rs_modeset_op` `ALLOC`/`CONTROL`/`MAP_MEMORY`/`FREE` to the real Pascal EVO RM handlers instead of the synthetic `DISP_ENGINE` stub **[A]**.
5. **SOR Assignment, VPLL, and `SUPERVISOR` Handling:**
   - Implement `0x00731152` (`DFP_ASSIGN_SOR`), `0x00730273` (`SET_HDMI_ENABLE`), `0x50700109` (`IS_MODE_POSSIBLE`), `0x5070010b` (`GET_CHANNEL_INFO`), and `SUPERVISOR_1/2/3` VPLL/SOR clock programming (derived via REA of `nv-kernel.o_binary`) **[D]**, **[I]**.
6. **Vblank (`NVOS61`) & Console Handoff:**
   - Extend `handle_nvos61_vblank_cb` (`modeset_ffi.rs:260`) to arm/disarm Pascal EVO vblank interrupts and dispatch callbacks; add `aperture_remove_conflicting_pci_devices` if needed **[A]**.

- **Reusable as-is:** `modeset_bridge.c` / `nv_modeset_abi.h`, `nvkms/mod.rs`, `drm/mod.rs`, `display.rs` (`DisplayProfile::for_family(Pascal)`), `display_outputs.rs` (`BoardOutputs`), `display_channels.rs` (`evo_v0205_channel_num`, `evo_user_area`).
- **Pascal-specific (new/replaced):** `dispInstMem` + `0x610010..0x610700` EVO FE init, `SUPERVISOR` VPLL/SOR handlers, `0x987d`/`0x927c` `CtxDma` binding, EVO vblank IRQ registers, and `0x402c` I2C/DP-AUX (unless shared with Volta).

---

## 4. Lab Plan (Disposable VFIO Guest) & Unknowns

### 4.1 VFIO Guest Display Testing (`tools/gp106/vfio-lab/`)

1. **Physical setup:** Connect a monitor (prefer HDMI/DVI first for simpler bring-up, or DP) directly to the GTX 1060 (`0000:01:00.0`). Keep `graphics = false` in `flake.nix:62` (QEMU has no virtual VGA, guest console stays on `console=ttyS0,115200`), so the GTX 1060 is the sole display device in the guest **[A]**.
2. **Guest userspace additions (`flake.nix`):** Add `pkgs.libdrm` (provides `modetest`) and `pkgs.kmscube` (or `kmscon`) to `environment.systemPackages` **[A]**.
3. **Stock transcripts to record first (`arm=stock`):**
   - Load `nvidia`, `nvidia-modeset`, and `nvidia-drm` (`modeset=1 fbdev=1`) in `guest-test.sh` under `LD_PRELOAD=$NV_CAPTURE_SO` (or kernel-side `modeset_bridge` `debug_trace=1` on the rust arm later) **[A]**.
   - Record:
     1. `modprobe nvidia-modeset && modprobe nvidia-drm modeset=1` (captures all RM/NVKMS init allocs & `NV0073`/`NV5070` controls).
     2. `modetest -M nvidia-drm -c` (connector/EDID/mode enumeration).
     3. One fixed-mode atomic modeset: `modetest -M nvidia-drm -s <conn_id>@<crtc_id>:1920x1080` (or `kmscube -D /dev/dri/card0`).
     4. Capture `/results/dmesg.txt`, `/sys/class/drm/card*/status`, and `fbcon` state.
4. **Rust verification (`arm=rust`):**
   - Load `nvidia_rs.ko` + `nvidia_rs_modeset_bridge.ko` (`debug_trace=1`) + stock `nvidia-modeset.ko` + stock `nvidia-drm.ko` (`modeset=1`), run the same `modetest -c` and `modetest -s` commands, and verify physical monitor output + vblank events.

### 4.2 Open Unknowns

1. **GP106 `NV_PDISP_FE_IP_VER` (`0x610018`) exact value:** Inferred `0x02080000` (`DispIpHal` index `7`) from `_nv006053rm` and `0x9870` binding; needs confirmation from a stock register read or further REA **[I]**.
2. **Exact `SUPERVISOR_1/2/3` & VPLL register sequence:** Which `NV_PDISP_SUPERVISOR_*` / `VPLL` / `SOR_CLK_MUX` registers 580 RM writes during a GP106 modeset (`nv-kernel.o_binary` REA pending) **[D]**.
3. **DPU (`0x627000`) necessity for basic scanout:** Whether 580 RM requires booting the DPU LS falcon (`gp10x_pmu_admission.rs:93-95`) for basic unencrypted HDMI/DP modeset, or only for HDCP/PSR **[I]**.
4. **GTX 1060 Gigabyte (`1458:3716`) DCB connector map:** Exact physical ports (DP/HDMI/DVI-D) and DDC/AUX indices in VBIOS `86.06.0E.00.6D` (requires running `BoardOutputs::enumerate` on the dumped `vbios.rom` in `/results`) **[O]**.
5. **BAR1 scanout vs. sysmem scanout in `nvidia-modeset`:** Whether stock `nvidia-modeset.ko` allocates the `modetest` dumb buffer in VRAM (requiring `nv_rs_modeset_vram_alloc` + `RmMapMemory` BAR1 for non-GSP Pascal) or coherent sysmem **[I]**.
