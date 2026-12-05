# GP106 M2j: Live Hardware / OS RM Controls (580.178.04 REA)

Board: GTX 1060 6GB (`10de:1c03`, subsystem `1458:3716`, chip HAL `0x20`, `boot0 = 0x1360_00a1`).
Binary: `/home/zhifan/nvdriver-ref/stock-580.178.04/nv-kernel.o_binary`; addresses are `.text` offsets from `nvk580.dis`.
Tags: `[O]` observed in `20261204-221741-stock-capture/` (`lspci.txt` / `cap-*.jsonl`) or `20261205-224743-rust-m2f-boost/`, `[D]` static disassembly of `nv-kernel.o_binary`, `[I]` inference.

## Summary Table

| Control | Size | 580 Source | Derivation | Evidence | Status |
|---|---|---|---|---|---|
| `0x20801823` (`BUS_GET_INFO_V2`) index `0x3` | 420 | `_nv057427rm` (`0x145290`) -> `_nv029319rm` (`0x144a50`) -> `_nv039105rm` (`0x123350`) -> `_nv039144rm` (`0x122ee0`) | Reads GPU's own `PCI_EXP_LNKCAP` (`pcie_cap + 0x0c`; `0x78 + 0x0c = 0x84` in `lspci.txt`) unmodified (`0x0045_4d03` on GP106); `bus_info_lookup` previously hardcoded GV100 `0x0445_4103` | `[D]`, `[O]` | **Implemented** |
| `0x20801823` (`BUS_GET_INFO_V2`) index `0x6` | 420 | `_nv039105rm` (`0x1235b4..0x123885`) -> `_nv019472rm` (`0x84ec0`) -> `_nv049768rm` (`0xd5f580`, `os_pci_read_dword`) | Reads upstream PCIe bridge `PCI_EXP_LNKCAP` (`pcie_cap + 0x0c`, `0x10c - 0x100 + [rbx+0x18]`) unmodified (`0x0030_0604` in VFIO guest); `bus_info_lookup` previously hardcoded GV100 `0x057a_3903` | `[D]`, `[O]` | **Implemented** |
| `0x20800406` (`TIMER_GET_GPU_CPU_TIME_CORRELATION_INFO`) | 264 | `_nv058659rm` (`0x5ebb90`) -> `_nv049684rm` (`0xd5f3a0`, `os_get_system_time`) + `_nv059579rm` (`0xa92b90`) -> `_nv059597rm` (`0xa94c10`) + `[objtmr+0x1d8]` (`0xca9e40`) | `source == 1` (`OSTIME`): loops `0..count` (`count <= 16`), computes `cpu_us = sec * 1_000_000 + usec` via `os_get_system_time`, reads PTIMER `0x9410` -> `0x9400` (retry while `lo & 0x1f != 0`) -> `0x9410` (retry on rollover), adds `[objtmr+0x1d8]` (`0`), writes `(cpu, gpu)` at `+0x08 + 16*i` / `+0x10 + 16*i`. Also supports `source == 2` (TSC) and `source == 3` (`PLATFORM_API` 4-sample shortest-gap midpoint) | `[D]`, `[O]` | **Implemented** |
| `0x00800289` (`GPU_GET_VIRTUALIZATION_MODE`) | 8 | `_nv022213rm` (`0x5d1380`); `GPU+0x4de6` set in `_nv031028rm` (`0x5da89e..0x5db3eb`) via `OBJHYPERVISOR` (`_nv036615rm` `0xc7300`) | `_nv036615rm` probes CPUID hypervisor leaves `0x40000000..0x40000f00` (`_nv049756rm` `0xd7ac30`) when `!os_is_vgx_hyper()`, setting `OBJHYPERVISOR+0x49/+0x4a`; `_nv031028rm` then reads GPU PCI config `0x14`/`0x18` and sets `GPU+0x4de6 = 1` (`PASSTHRU`). Wired via `boot_cpu_has(X86_FEATURE_HYPERVISOR)` in `nv_rs_rmapi_node_gpu_add` (`0` on bare metal, `1` in VFIO guest) | `[D]`, `[O]` | **Implemented** |

## Detailed Derivations & Code Mapping

### 1. `0x20801823` `BUS_GET_INFO_V2` (indices `0x3` and `0x6`)
- **580 REA `[D]`**:
  - `_nv029319rm` (`0x144a50`) dispatches `0x3` (`0x144af3` -> `0x144f10` -> `0x144c71`) and `0x6` (`0x144b48` -> `0x144c71`) to `_nv039105rm` (`0x123350`).
  - For index `0x3`, `_nv039105rm` (`0x123758..0x12376c`) calls `_nv039144rm` (`0x122ee0`), which resolves the GPU PCIe capability offset (`[objbif+0x230]` with `edx=2`) and reads the 32-bit `PCI_EXP_LNKCAP` register (`[gpu+0x210]`), returning it unmodified. In `20261204-221741-stock-capture/lspci.txt` `[O]`, Express cap `[78]` `LnkCap` decodes directly to `0x0045_4d03` (8 GT/s `0x3`, x16 `0x100`, ASPM L0s/L1 `0xc00`, L0s <512ns `0x4000`, L1 <4us `0x10000`, ClockPM+ `0x40000`, ASPMOptComp+ `0x400000`).
  - For index `0x6`, `_nv039105rm` (`0x1235b4..0x123885`) calls `_nv019472rm` (`0x84ec0`) with `ecx = 0x10c`. `_nv019472rm` (`0x84efb..0x84f1d`) reads `pcie_cap + 0x0c` (`PCI_EXP_LNKCAP`) from the upstream bridge's OS PCI handle via `_nv049768rm` (`os_pci_read_dword`) and returns it unmodified (`0x0030_0604` in the VFIO guest `[O]`).
- **Why ours differed**: `bus_info_lookup` in [gpu.rs](file:///home/zhifan/orca/workspaces/nvdriver/gp106-m2j-live-controls/src/nvidia/src/rmapi/gpu.rs) hardcoded GV100 values (`0x0445_4103` and `0x057a_3903`).
- **Implementation**:
  - [rmapi_node.c](file:///home/zhifan/orca/workspaces/nvdriver/gp106-m2j-live-controls/kernel-open/nvidia/rmapi_node.c): `nv_rs_rmapi_node_gpu_add` reads `pcie_capability_read_dword(pdev, PCI_EXP_LNKCAP, ...)` and `pcie_capability_read_dword(pci_upstream_bridge(pdev), PCI_EXP_LNKCAP, ...)` into `struct nv_rs_rmapi_gpu`.
  - [rmapi_node.rs](file:///home/zhifan/orca/workspaces/nvdriver/gp106-m2j-live-controls/src/nvidia/kernel/rmapi_node.rs): `RmapiGpu` forwards `pcie_lnkcap` and `upstream_pcie_lnkcap` into `GpuFacts`.
  - [gpu.rs](file:///home/zhifan/orca/workspaces/nvdriver/gp106-m2j-live-controls/src/nvidia/src/rmapi/gpu.rs): `bus_info_v1_with_caps` / `bus_info_v2_with_caps` return live values when present and retain GV100 defaults when `None`.

### 2. `0x20800406` `TIMER_GET_GPU_CPU_TIME_CORRELATION_INFO`
- **580 REA `[D]`**:
  - `_nv058659rm` (`0x5ebb90`) validates `sampleCount = *(u8*)(params+1) <= 16` (`0x5ebc05`) and `source = *(u8*)(params+0)` (`source >> 4 == 0`, else `0x56` for `1` or `0x1f`).
  - For `source == 1` (`OSTIME`, `0x5ebd90..0x5ebe19`), each iteration `i` calls `_nv049684rm` (`0xd5f3a0` -> `os_get_system_time`), computes `sec * 0xf4240 + usec` (`u64` microseconds), stores at `params + 0x08 + 16*i`, then calls `_nv059579rm` -> `_nv059578rm` -> `_nv059597rm` (`0xa94c10`).
  - `_nv059597rm` reads `hi1 = BAR0 0x9410` (`_nv059605rm`), polls `lo = BAR0 0x9400` (`_nv059608rm`) until `lo & 0x1f == 0` (bounded by `[objtmr+0x2510]`), re-reads `hi2 = BAR0 0x9410`, retries on `hi1 != hi2`, and forms `(hi1 << 32) | lo`. `_nv058659rm` adds `[objtmr+0x1d8]` (`0xca9e40`, which returns `0`) and stores at `params + 0x10 + 16*i`.
  - `source == 3` (`0x5ebe40..0x5ebd7f`) collects 4 CPU timestamps (`_nv049674rm`), picks the shortest-gap pair, averages `(c[k] + c[k+1]) >> 1`, and pairs with one PTIMER read at `+0x08`/`+0x10`.
- **Implementation**:
  - [channel.rs](file:///home/zhifan/orca/workspaces/nvdriver/gp106-m2j-live-controls/src/nvidia/src/rmapi/channel.rs): added `cpu_clock` and `ptimer_ns` default methods on `Engine`.
  - [rmapi_engine.rs](file:///home/zhifan/orca/workspaces/nvdriver/gp106-m2j-live-controls/src/nvidia/kernel/rmapi_engine.rs): `LiveEngine::ptimer_ns` implements the `0x9410`/`0x9400` (`lo & 0x1f == 0` retry)/`0x9410` sequence; `LiveEnginePool::cpu_clock` calls `LinuxClock::system_time()` (`nv_rs_clock_system_time` via `ktime_get_real_ts64`) for `source == 1` and `nv_rs_os_cpu_clock` for `source == 2 | 3`.
  - [gpu.rs](file:///home/zhifan/orca/workspaces/nvdriver/gp106-m2j-live-controls/src/nvidia/src/rmapi/gpu.rs): `#[inline(never)] pub fn timer_correlation` (integer-only, no floating point).

### 3. `0x00800289` `GPU_GET_VIRTUALIZATION_MODE`
- **580 REA `[D]`**:
  - `_nv022213rm` (`0x5d1380`) writes `os_is_grid_supported()` at `+0x4`, `2` if `GPU+0xe00 != 0` (vGPU), `1` (`PASSTHRU`) if `GPU+0x4de6 != 0`, else `0` (on non-vGPU host).
  - `_nv031028rm` (`0x5da89e..0x5db3eb`) sets `GPU+0x4de6 = 1` when `OBJHYPERVISOR+0x49 != 0 && OBJHYPERVISOR+0x4a != 0` (populated by `_nv036615rm` `0xc7300` via CPUID `_nv049756rm` `0xd7ac30` on `0x40000000..0x40000f00`) and GPU PCI BAR config checks pass.
- **Implementation**:
  - [rmapi_node.c](file:///home/zhifan/orca/workspaces/nvdriver/gp106-m2j-live-controls/kernel-open/nvidia/rmapi_node.c): `nv_rs_rmapi_node_gpu_add` sets `gpu.passthru = boot_cpu_has(X86_FEATURE_HYPERVISOR) ? 1u : 0u` under `CONFIG_X86` (`0` on bare metal, `1` in VFIO guest).
  - [rmapi_node.rs](file:///home/zhifan/orca/workspaces/nvdriver/gp106-m2j-live-controls/src/nvidia/kernel/rmapi_node.rs): wires `gpu.passthru != 0` into `facts.props.passthru`.

## Verification

- Unit tests added in [gpu_tests.rs](file:///home/zhifan/orca/workspaces/nvdriver/gp106-m2j-live-controls/src/nvidia/src/rmapi/gpu_tests.rs) (`gp106_m2j_live_controls`), covering `0x20801823` (420 B, stock `0x454d03` / `0x300604` and GV100 fallback), `0x20800406` (264 B, `source=1, count=5` and `source=3`), and `0x00800289` (8 B, `0` bare metal, `1` passthru, `2` vGPU).
- Per `NO-LONG-COMMANDS MODE`, `cargo`/`make`/validation gate builds were not run in this worker; the orchestrator runs every build and test.
