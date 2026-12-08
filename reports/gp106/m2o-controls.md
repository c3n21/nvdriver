# GP106 M2o: Live LNKCAP & Current SM Clock Reporting (580.178.04 REA)

Board: GTX 1060 6GB (`10de:1c03`, subsystem `1458:3716`, chip HAL `0x20`, `boot0 = 0x1360_00a1`).
Binary: `/home/zhifan/nvdriver-ref/stock-580.178.04/nv-kernel.o_binary` (`.text` offsets from `nvk580.dis`).
Tags: `[D]` static disassembly of `nv-kernel.o_binary`, `[T]` observed in stock `trace-1/mmiotrace.txt`, `[O]` observed in board VBIOS (`vbios-prom.rom`) or lab captures (`batch-20261206-135713-pg38padt`), `[A]` static analysis of Rust/C driver code, `[I]` inference.

---

## 1. Live `PCI_EXP_LNKCAP` (`0x20801823` / `0x20801802` indices `0x3` and `0x6`)

### Problem `[O]`/`[A]`
- In `batch-20261206-135713-pg38padt/run-0002` (`pascal_link_train=3`, Gen3 link active), `0x20801823` (`BUS_GET_INFO_V2`) index `0x3` still returned `0x0045_3d03` (L0s exit latency code `3`, `<512ns`) while stock returned `0x0045_4d03` (code `4`, `<1us`).
- `nv_rs_rmapi_node_gpu_add` ([rmapi_node.c](../../kernel-open/nvidia/rmapi_node.c)) sampled `pcie_capability_read_dword(pdev, PCI_EXP_LNKCAP, ...)` once at module probe (when the link was still Gen1) and cached it in `GpuFacts`, so later link training to Gen3 never updated the control reply.

### 580 REA `[D]`/`[T]`
- `_nv039105rm` (`0x123350`, `BUS_GET_INFO` / `BUS_GET_INFO_V2` dispatcher) handles index `0x3` (`0x123758..0x12376c`) by calling `_nv039144rm` (`0x122ee0`) at control time:
  1. Calls `[objbif+0x230]` with `edx = 2` (`0x122ef8..0x122f11`) to obtain the GPU PCIe capability register offset (`pcie_cap + 0x0c`, `0x78 + 0x0c = 0x84` on GP106).
  2. Calls `[gpu+0x210]` (`_nv031094rm` `0x5f15e0` -> `[gpu+0x218]` `_nv031102rm` `0x5f1670`) with `esi = offset`. When `GPU+0x4de4 == 0` (bar0 mirror path at `0x5f16c0..0x5f16d9`), `_nv031102rm` reads BAR0 `0x88000 + offset` via `_nv053907rm` (`REG_RD32`), caches it at `objbif+0x23e4` (`0x122f3b`), and returns it unmodified.
  3. `[T]` In `20261206-010146-trace-stock-trace-1/mmiotrace.txt` (BAR0 `0x81000000`), stock reads `0x81088084` live: `0x453d03` during early init (`12.643s`, `16.203s`) and `0x454d03` at `nvidia-smi -q` (`20.779s`) and `cuda` (`35.820s`, `35.829s`) after link training to Gen3.
- Index `0x6` (`0x1235b4..0x123885`) calls `_nv019472rm` (`0x84ec0`) with `ecx = 0x10c`, which reads the upstream bridge's OS PCI config space at `pcie_cap + 0x0c` (`0x84f08..0x84f1a`, `_nv049768rm` `os_pci_read_dword`) at control time.

### Implementation `[A]`
- [pci_adapter.h](../../kernel-open/nvidia/pci_adapter.h) / [pci_adapter.c](../../kernel-open/nvidia/pci_adapter.c): added `nv_rs_pci_read_gpu_lnkcap` (reads BAR0 `0x88000 + pci_pcie_cap(p->pdev) + 0x0c` under `p->access`) and `nv_rs_pci_read_upstream_lnkcap` (reads `pcie_capability_read_dword(pci_upstream_bridge(p->pdev), PCI_EXP_LNKCAP, ...)` under `p->access`).
- [channel.rs](../../src/nvidia/src/rmapi/channel.rs) / [rmapi_engine.rs](../../src/nvidia/kernel/rmapi_engine.rs): added `Engine::pcie_lnkcap` and `Engine::upstream_pcie_lnkcap` (implemented on `LiveEngine` and `LiveEnginePool`).
- [gpu.rs](../../src/nvidia/src/rmapi/gpu.rs): `CMD_BUS_INFO` (`0x20801802`) and `CMD_BUS_INFO_V2` (`0x20801823`) validate parameters first (`bus_info_v1_live` / `bus_info_v2_live`) and query `self.engine.pcie_lnkcap` / `self.engine.upstream_pcie_lnkcap` lazily inside the index loop only for `ChipId::Gp106` and only when index `0x3` or `0x6` is reached. If the callback has no live sample, the reply falls back to probe-cached `GpuFacts` and then the existing default. These derivations are GP106-scoped; there is no all-Pascal proof to justify changing the cached path on other chips. Unrelated indices, malformed/truncated requests, and earlier failing indices also issue zero live reads.
- Host C fixture [pci-fixtures.c](../../src/nvidia/kernel/pci-fixtures.c) + [pci_mock.h](../../src/nvidia/kernel/pci_mock.h) tests `nv_rs_pci_read_gpu_lnkcap` (including Gen1 `0x00453d03` -> Gen3 `0x00454d03` transition and error paths) and `nv_rs_pci_read_upstream_lnkcap` (`0x00300604`, disconnected/error paths).

---

## 2. Current SM Clock Reporting (`clocks.sm` under load)

### Root Cause `[O]`/`[A]`
- `nvidia-smi` queries `0x20809009` (`CMD_CLK_GET_PUBLIC_DOMAINS`), `0x20809064` (`CMD_CLK_GET_PUBLIC_DOMAIN_INFO`, which on Pascal non-GP100 maps public `GRAPHICS` `0x1` -> `GPC2CLK` `0x1000` at `freqPct = 50`), and `0x20809004` (`NV2080_CTRL_CMD_CLK_GET_INFO_V2` `_nv057542rm` `0x188da0`, returning `GPC2CLK = 2 * live_gpc_khz` in [gpu.rs](../../src/nvidia/src/rmapi/gpu.rs)).
- In `update_live_telemetry` ([rmapi_node.rs](../../src/nvidia/kernel/rmapi_node.rs)), `read_nafll_khz` read the GPC NAFLL `COEFF` register `0x132a58` and converted `ndiv = (raw >> 4) & 0x1ff` using GV100's scale `ndiv * 7_500` kHz (`ref = 405 MHz / input_divider = 54`).
- Under `gp106_boost=1` (`VP[0]`, `GPC2CLK = 3012 MHz`, `ndiv = 119`), `119 * 7_500 = 892_500` kHz (`892 MHz`), explaining the exact `892 MHz` reported in `smi-under-load.csv` while the in-kernel probe measured `1505.866 MHz` median (`1505.699..1506.030 MHz`).

### 580 & VBIOS REA `[D]`/`[O]`/`[T]`
- On HAL `0x20` (`GP106`), `_nv020636rm` (`0x240280`) reads the NAFLL `COEFF` registers `0x132a58` (GPC, cases `3..=9`), `0x136458` (XBAR, case `2`), `0x136e58` (SYS, case `0`), and `0x136258` (case `1`), extracting `pldiv = (val >> 2) & 0x3`.
- In the board's VBIOS (`vbios-prom.rom`) BIT `C+0x10` FLL table (`0x743c`, 4 active entries: IDs `3`/`4` GPC2CLK, `2` XBAR2CLK, `0` SYS2CLK; no NVD entry): `reference_mhz = 405` (`0x0195`), `input_divider = 16` (`record[7] & 0x1f = 0x10`), `dvco_1x = true` (`(record[7] >> 5) & 1 = 1`).
- Thus on the tested GP106 board, `2x` domain frequency is `ndiv * 405_000 / 16` kHz and `1x` domain frequency (with `pldiv == 0`) is `ndiv * 405_000 / 32` kHz. For `ndiv = 119`:
  - `GPC2CLK = 119 * 405_000 / 16 = 3_012_187` kHz (`3012 MHz`).
  - `GPCCLK` (1x / `clocks.sm` at `50%`) = `119 * 405_000 / 32 = 1_506_093` kHz (`1506 MHz`), matching the in-kernel probe (`1505.866 MHz` median).
- Note `[T]`: `0x132a58` is not read by host MMIO in `trace-1/mmiotrace.txt` because stock RM delegates clock state/VF evaluation to the PMU `CLK` unit (`0x0d`) and queries it via `_nv057542rm` (`0x188da0` -> `[objclk_domain+0x548]`).
- **Gap (nonzero `pldiv`)**: When `(raw >> 2) & 0x3 != 0` on GP106, `nafll_coeff_to_1x_khz` returns `None` rather than guessing because PMU Falcon `0x23811`'s nonzero `pldiv` divider encoding has not been derived.

### Implementation `[A]`
- [gp107_clock_fll.rs](../../src/nvidia/src/gpu/gp107_clock_fll.rs): `nafll_coeff_to_1x_khz` uses the `405/16/2x` scale only for `ChipId::Gp106` and retains `ndiv * 7_500` on every other chip.
- [rmapi_node.rs](../../src/nvidia/kernel/rmapi_node.rs): `update_live_telemetry` passes the chip ID from the legacy PMC_BOOT_0 profile and skips `0x13_6658` (NVD) only for `ChipId::Gp106`; all other chips keep their previous NVD reads.

---

## 3. Verification

- Unit tests: `nafll_coeff_uses_board_scale_only_on_gp106` (`gp107_clock_fll.rs`), `gp106_m2o_live_controls` (`gpu_tests.rs`), including cached LNKCAP replies on GP100/GP102/GP104/GP107/GP108/GV100.
- Offline integration on `gp106/dev` at `efe0d260`: fmt, strict workspace Clippy, and workspace tests passed (core: 1,546 passed, 167 ignored). `sh tools/test_pci_bridge.sh` passed (123 PCI checks, 51/48 ReBAR checks, one Rust/C test).
- `make modules` and standalone `tools/check_kernel_module.py` passed with `NV_RS_KERNEL_IBT=1` (1,016 B maximum frame, 353 data-to-code relocations, none unresolved). The gate and symbol-conformance fixtures passed, with the standard-administration-path `modinfo` case skipped on NixOS.
- Hardware observables for orchestrator (not run here; offline only):
  - `0x20801823` index `3` == `0x454d03` after the link reaches Gen3 with `pascal_link_train=3`.
  - `nvidia-smi` `clocks.sm` under load == `1506 MHz` (within 1 MHz of the `1505.8 MHz` probe).
