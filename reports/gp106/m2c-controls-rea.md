# GP106 M2c: RM Controls `0x00800292`, `0x2080012f`, `0x2080014b` (580.178.04 REA)

Board: GTX 1060 6GB, `10de:1c03`, subsystem `1458:3716`, chip HAL `0x20` (`boot0 = 0x1360_00a1`).
Binary: `/home/zhifan/nvdriver-ref/stock-580.178.04/nv-kernel.o_binary`; addresses are `.text`/`.rodata` section offsets from `nvk580.dis`.
Tags: `[O]` stock behaviour observed on this card (`cap-{cuda_basic,smi}.jsonl`), `[D]` static disassembly, `[E]` original instructions executed under Unicorn, `[I]` inference.

## 1. `0x00800292` (`NV0080_CTRL_CMD_GPU_GET_CLASSLIST_V2`)

- `[O]` Stock reply (`cap-cuda_basic.jsonl` seq 29, `cap-smi.jsonl` seq 77/78): status `0`, `numClasses = 0x69` (105), 804-byte params. nvdriver previously returned `0x6c` (108) from the mapped GV100 descriptor list.
- `[D]` `_nv031028rm` (`0x5da6e0`, at `0x5daaa0..0x5dab9b`) builds `GPU+0xd90` (count `GPU+0xd98`) by concatenating three lists in order:
  1. `_nv030557rm` (`0xe6e0`): 54 generic engine-less classes (`0xf .. 0xc574`), each tagged `0x7ef3cb00` (`ENG_GPU`).
  2. `GPU+0x2f0`: 1 chip engine-less class (`0x90e0`), tagged `0x7ef3cb00`.
  3. `GPU+0x2e8`: chip class-to-engine `(class, engine)` rows (`_nv030504rm` for GP102/GP104, `_nv030505rm` for GP106/GP107, `_nv030506rm` for GP108, `_nv030507rm` for GV100).
- `[E]` Executing `_nv005978rm` + `GPU+0x2f0` + `_nv030557rm` under Unicorn for chip HAL `0x1e..0x23` confirms `_nv030557rm` + `GPU+0x2f0` equals the first 55 entries of `class_db_gv100::DESCRIPTORS` (`0xf .. 0x90e0`), and `GPU+0x2e8` equals `class_db_pascal::{GP102_GP104, GP106_GP107, GP108}`.
- `[D]` `_nv030181rm` (`0x5e1c60`, `gpuBuildClassDB`) copies `GPU+0xd90` to `GPU+0xdc8` (count `GPU+0xdd8`), skipping `class == 0xffffffff` and `engine == 0xb33b1500` (`ENGINE_INVALID`).
- `[D]` `_nv031220rm` (`gpuStatePreInit`) deletes `ENGINE_KERNEL_DISPLAY` (`0x55952e00`) when display is absent, and at `0x5d8120` calls `_nv030928rm` (`0x5d61d0`); when `_nv030928rm` returns `0`, it calls `_nv030258rm` at `0x5d83b8` to delete `0xa083` (`NVA083_GRID_DISPLAYLESS`). `_nv030928rm` returns `1` only when vGPU (`GPU+0xe00`/`0x1f70`/`0x1f58`), `GPU+0x90e` (`_nv030279rm` at `0x601e24`), a GRID/Quadro PCI ID table (`.rodata+0x4c6ecb0..0x4c70a90`), or registry key `RmForceGridDisplayless` (`.rodata+0x4c5e680`) is set. On GeForce GTX 1060 (`0x1c03`), `0xa083` is deleted.
- `[D]` `_nv030463rm` (`0x5e1ed0`, `gpuGetClassList`) iterates `GPU+0xdc8` in order and skips adjacent duplicate class IDs (`previous` initialized to `0`).
- Implementation: `src/nvidia/src/rmapi/providers/class_db.rs` (`records_for_arch` uses `DESCRIPTORS[..55]` + `pascal_chip_descriptors(arch)` and filters `0xa083` after `Stage::Constructed`). Verified in Python against `cap-cuda_basic.jsonl`: exact 105/105 match.
- Open uncertainty: on a Pascal Tesla/Quadro/vGPU board in the `.rodata+0x4c6ecb0` table, `0xa083` would be kept; `records_for_arch` does not take `device_id`, so all Pascal GP102..GP108 drop `0xa083` in `Swept`/`Loaded`.

## 2. `0x2080012f` (`NV2080_CTRL_CMD_GPU_QUERY_ECC_STATUS`)

- `[O]` Stock reply (`cap-cuda_basic.jsonl` seq 50): status `86` (`0x56 = NV_ERR_NOT_SUPPORTED`), 1464-byte params all zero. nvdriver previously returned `OK` with `0x0001_0101` in 6 unit records because `ecc_enabled` was true from `0x9a_050c`.
- `[D]` `_nv031075rm` (`0x5fbf70`, installed at `Subdevice+0x2a8` -> `_nv057872rm` `0x5fca60` on monolithic pre-GSP RM; VF installs `_nv057873rm` via `_nv006046rm` which does not check the VBIOS gate):
  - At `0x5fc6db..0x5fc700`: if no unit record was enabled, checks `GPU+0x22e0` (`OBJINFOROM`) and InfoROM object `0xf` (`EEN`) via `_nv037256rm` (`0x7822a0`), returning `0x56` (`0x5fc826`) if absent.
  - At `0x5fc706..0x5fc716`: checks `OBJVBIOS+0x2c2 != 0` and `(OBJVBIOS+0x53c & 1) == 0`; if so, at `0x5fc80a..0x5fc82c` checks `GPU+0x90e` (`simulation[3]`) and `GPU+0x4de2` (`simulation[4]`), and if both are clear returns `0x56` (`NV_ERR_NOT_SUPPORTED`).
- `[D]` `_nv037435rm` (`0x2610e0`, at `0x26321f..0x263238`): walks every BIT token; for `'i'` (`0x69`) version `<= 2`, version `2` with `size > 0x43` sets `OBJVBIOS+0x2c2 = 1` and `OBJVBIOS+0x53c = *(u32*)(data + 0x43)` (`[r11+0xac]`), while other `'i'` tokens (`size <= 0x43` or version `< 2`) zero `OBJVBIOS+0x53c` (`0x262e94`) and leave `+0x2c2` untouched.
- Implementation (matching PR #479's verified logic without touching `src/nvidia/kernel/`):
  - `nvml_ctrl::read_prom_vbios_ecc_capable` scans BIT `'i'` tokens from PROM `0x30_0000`.
  - `GpuProps::vbios_ecc_capable` is populated inside `GpuProps::populate_inforom_from_prom` (already called from `kernel/rmapi_node.rs` during both `activate_runtime` and `activate_legacy_runtime`).
  - `CMD_GPU_ECC_STATUS` in `gpu.rs` returns `status::NOT_SUPPORTED` when `!is_virtual && vbios_ecc_capable == Some(false) && !simulation[3] && !simulation[4]`.
- Open uncertainty: the earlier no-unit-enabled `0x56` path (`_nv031075rm+0x767`, checking InfoROM `EEN` when all units are disabled) is not modelled because per-unit ECC state is not modelled; also `vbios_ecc_capable` is only populated when `populate_inforom_from_prom` runs on real PROM.

## 3. `0x2080014b` (`NV2080_CTRL_CMD_GPU_GET_INFOROM_OBJECT_VERSION`)

- `[O]` Stock replies (`cap-smi.jsonl`, 5-byte params):
  - seq 49: `pin = b"OBD\x00\x00"` -> status `0`, `pout = b"OBD\x01\x01"` (`1.1`)
  - seq 51: `pin = b"PWR\x00\x00"` -> status `87` (`0x57 = NV_ERR_OBJECT_NOT_FOUND`)
  - seq 52: `pin = b"CFG\x00\x00"` -> status `87` (`0x57`)
  - seq 53: `pin = b"EEN\x00\x00"` -> status `87` (`0x57`)
  - seq 54: `pin = b"PBL\x00\x00"` -> status `87` (`0x57`)
  nvdriver previously hardcoded `OBD`, `ECC`, `EEN`, `PBL` as always present in `nvml_ctrl::gpu_inforom_object_version`.
- `[D]` `_nv057819rm` (`0x5fbe20`): reads `GPU+0x22e0` (`OBJINFOROM`), returns `0x56` (`NV_ERR_NOT_SUPPORTED`) if null, otherwise tail-calls `_nv037095rm` (`0x773c40`) with `tag`, `&params[3]`, `&params[4]`.
- `[D]` `_nv037095rm` (`0x773c40`):
  - Checks 10-entry missing-object cache at `inforom+0x1f83..0x1fa1`; returns `0x57` if matched.
  - Walks loaded objects list at `inforom+0x1f78` (`node+0x20` next); if `tag` matches, writes `node+0xc` (`version`) and `node+0x10` (`subversion`) and returns `0`.
  - Otherwise reads InfoROM via `inforom+0x660` vtable `+0x30`; if `0x57`, caches `tag` in `inforom+0x1f83` ring buffer and returns `0x57`.
- Implementation:
  - `GpuProps::apply_inforom` records `(tag, version, subversion)` of all present objects from `LiveInfoRom` (`IMG`, `OBD`, `OEM`, `ECC`, `PBL`, `RRL`, `PWR`, `BBX`) into `GpuProps::inforom_objects`.
  - `CMD_GPU_GET_INFOROM_OBJECT_VERSION` in `gpu.rs` calls `nvml_ctrl::gpu_inforom_object_version_from_list` when `gpu.props.inforom_valid` is true (returning `status::OBJECT_NOT_FOUND` `0x57` for absent objects such as `PWR`, `CFG`, `EEN`, `PBL` on GTX 1060), and keeps `nvml_ctrl::gpu_inforom_object_version` as fallback when `inforom_valid` is false.
- Open uncertainty: `LiveInfoRom` (`src/nvidia/src/gpu/inforom_spi.rs`, outside allowed edit scope) does not parse `EEN` or `CFG`, so if a card with a live InfoROM actually contains `EEN` or `CFG` they would not appear in `inforom_objects`.
