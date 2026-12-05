# GP106 M2i: Offline-Derivable RM Controls (580.178.04 REA)

Board: GTX 1060 6GB, `10de:1c03`, subsystem `1458:3716`, chip HAL `0x20` (`boot0 = 0x1360_00a1`).
Binary: `/home/zhifan/nvdriver-ref/stock-580.178.04/nv-kernel.o_binary`; addresses are `.text`/`.rodata` offsets from `nvk580.dis`.
Tags: `[O]` stock behaviour observed in `20261204-221741-stock-capture/cap-{smi_L,smi,cuda_basic}.jsonl` or `vbios-prom.rom`, `[D]` static disassembly, `[I]` inference.

## Summary Table

| Control | Size | 580 Handler | Derivation | Evidence | Status |
|---|---|---|---|---|---|
| `0x000001f0` (`SYSTEM_GET_FEATURES`) | 4 | `_nv019699rm` (`0x91800`) | Base bit `0x1`; sets bit 3 (`0x8`) when `os_imex_channel_is_supported()` (`_nv049709rm`) && `os_imex_channel_count() != 0` (`_nv049707rm`); stock Linux `NVreg_ImexChannelCount` defaults to `2048` -> `0x9` | `[D]`, `[O]` | **Implemented** (`GpuTable::new` sets `imex_channels: 2048`) |
| `0x00000202` (`GPU_GET_ID_INFO`) | 40 | `_nv019626rm` (`0x92740`) -> `_nv031409rm` (`0x39ee0`) -> `_nv031410rm` (`0x39bc0`) | `+0x18` (`sliStatus`) reads `GPU+0x1e50`; `_nv000797rm` (`0x8a905..0x8ac59`) sets `GPU+0x1e50 = [rbp+0x8] \| 0x1 = 0x1` when `gpuCount <= 1` | `[D]`, `[O]` | **Implemented** (`GpuTable::open` sets `sli_status: 1`) |
| `0x00000205` (`GPU_GET_ID_INFO_V2`) | 32 | `_nv019625rm` (`0x92790`) -> `_nv031410rm` (`0x39bc0`) | `+0x10` (`sliStatus`) reads `GPU+0x1e50 = 0x1` for single GPU (same `_nv000797rm` path) | `[D]`, `[O]` | **Implemented** (`GpuTable::open` sets `sli_status: 1`) |
| `0x00800289` (`GPU_GET_VIRTUALIZATION_MODE`) | 8 | `_nv022213rm` (`0x5d1380`) | Returns `2` if `GPU+0xe00 != 0` (vGPU), `1` (`PASSTHRU`) if `GPU+0x4de6 != 0` (set in `_nv031028rm` `0x5db357..0x5db3eb` under hypervisor/VFIO), else `0` | `[D]`, `[O]` | **Blocked** (depends on runtime hypervisor/VFIO detection; pre-GSP `GpuProps::passthru` is not wired from `kernel/` host CPUID) |
| `0x20800111` (`GPU_GET_SHORT_NAME_STRING`) | 64 | `_nv057842rm` (`0x5cdcc0`) -> `GPU+0x110` `_nv030699rm` (`0x603e20`) -> `_nv000078rm` (`0x603d00`) | `.rodata+0x4cdfbc2` (86 entries) has no `0x1c03` entry, so `_nv000078rm` takes `GPU+0x6d38 == 0` path (`.text+0x603a1c`), which requires PMU-keyed AES decryption; no plaintext `"GP106-A"` in binary | `[D]`, `[O]` | **Blocked** (requires runtime PMU keys + encrypted name DB decryption) |
| `0x20800406` (`TIMER_GET_GPU_CPU_TIME_CORRELATION_INFO`) | 264 | `_nv058659rm` (`0x5ebb90`) | Returns live `(cpu_ns, gpu_timer_ns)` correlation timestamp pairs at `+0x08 + 16*i` / `+0x10 + 16*i` (`source=1, count=5` in `cap-smi_L.jsonl`) | `[D]`, `[O]` | **Blocked** (live runtime CPU/GPU clock timestamps) |
| `0x20801218` (`GR_GET_CTX_BUFFER_SIZE`) | 16 | `_nv058163rm` (`0x6b7a80`) | Calls `_nv041111rm` / `_nv041112rm` and sums GR context buffers rounded up to alignment (`0x98d000` in stock vs `0x31f000` in ours) | `[D]`, `[O]` | **Blocked / Out of scope** (reflects `gp10x_gr` context-buffer layout; changing it requires changing `gp10x_gr` buffer sizes) |
| `0x20801823` (`BUS_GET_INFO_V2`) | 420 | `_nv057427rm` (`0x145290`) -> `_nv029319rm` (`0x144a50`) | Index `0x3` (`+0x28`) calls `_nv039144rm` (`0x122ee0`, reads GPU PCIe `0x88` / BAR0 `0x88088`); index `0x6` (`+0x30`) calls `_nv019472rm` (`0x84ec0`, reads upstream PCIe bridge `PCI_EXP_LNKCAP` at `pcie_cap + 0x0c`) | `[D]`, `[O]` | **Blocked** (depends on live GPU `0x88088` and upstream root port `PCI_EXP_LNKCAP` hardware/QEMU topology; `bus_info_lookup` hardcodes GV100 values) |
| `0x2080852e` (`FAN_COOLER_GET_INFO`) | 528 | `_nv057638rm` (`0x463730`) -> `_nv017920rm` (`0x93fb30`) -> `_nv027027rm` (`0x465560`) / `_nv027026rm` (`0x464c60`) | Reads `OBJTHERM` (`GPU+0x2060`) fan cooler group from VBIOS `P+0x58` (`0x2db10`: `type=2`, `0x1000`, `0x6978`, `0x1388`) + DCB GPIO tag `0x3d` (pin `0x0d`), plus `_nv059384rm` (`0xa6b340`, `OBJPMGR+0x384 & 0x398` -> `0x60`) and `r12+0x80` (`0x47`), `r12+0xa4` (`0xa`) | `[D]`, `[O]` | **Blocked** (`+0x14` `0x47`, `+0x20` `0xa`, and `+0x28` `0x60` via `OBJPMGR+0x384/0x398` require full `FAN_COOLER` constructor + `OBJPMGR` init REA) |
| `0x2080a097` (`PERF_GET_UTILIZATION_V2`) | 1168 | `_nv058409rm` (`0x85b9c0`) -> `_nv050961rm` (`0x866560`) | `+0x488` (`samplingPeriodUs`) = `*(u32*)(OBJPMU+0xe70) * 1000 = 167 * 1000 = 167_000` (`0x28c58`); `+0xc`/`+0x10` & `+0x1c`/`+0x20` come from `OBJPERF+0x8e120` ring buffer + `_nv053303rm` (live PMU perfmon samples) | `[D]`, `[O]` | **Partial: `+0x488` Implemented** (`167_000` for Pascal); **`+0xc/+0x10/+0x1c/+0x20` Blocked** (live PMU perfmon samples) |
| `0x208f1105` (`DIAG_INFOROM_...`) | 8 | `_nv022589rm` (`0x601440`) -> `_nv037399rm` (`0x773880`) | Checks `GPU+0x22e0` (`OBJINFOROM`), returns `0x56` if null; else sets `+0x0 = 2`, `+0x4 = 0`, calls `inforom+0x660 -> vtable+0x28` (returns `0` on GTX 1060) | `[D]`, `[O]` | **Implemented** (`diag_1105_pascal` gated on `gpu.is_pascal_non_gp100()`) |

## Verification Notes

- Implemented controls and unit tests in:
  - [system.rs](file:///home/zhifan/orca/workspaces/nvdriver/gp106-m2i-controls/src/nvidia/src/rmapi/system.rs)
  - [gpu.rs](file:///home/zhifan/orca/workspaces/nvdriver/gp106-m2i-controls/src/nvidia/src/rmapi/gpu.rs)
  - [gpu_tests.rs](file:///home/zhifan/orca/workspaces/nvdriver/gp106-m2i-controls/src/nvidia/src/rmapi/gpu_tests.rs)
- Per `NO-LONG-COMMANDS MODE`, `cargo`/`make`/validation gate builds were not run in this worker; the orchestrator runs the build and test suite.
