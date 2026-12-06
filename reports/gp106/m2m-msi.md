# T-M2M: GP106 MSI event service (`gp102_events` port)

[D] Stock addresses below are `.text` offsets in `nv-kernel.o_binary` 580.178.04 (SHA-256 `5269a23ffba19a17fe16f076463e7ad4151254659441d1711bee6c6221ff6f4b`).
Tags: `[D]` disassembly/code, `[T]` stock mmiotrace capture 1 (`~/nvdriver-ref/lab-results/20261206-010146-trace-stock-trace-1/mmiotrace.txt`, `smi_q`/`cuda` phases), `[A]` replacement source analysis, `[I]` inference/proposed A/B.

## 1. Purpose

Without an armed PCI interrupt vector on GP106, `libcuda` falls back to 8 × 1 s `NV2080_CTRL_CMD_MC_SERVICE_INTERRUPTS` (`0x20801702`) polls during CUDA context initialization (`reports/gp106/m2h-interrupt-latency.md`, `reports/gp106/upstream-audit/audit-power.md` §5). Upstream commits `f166cc5c` (PR #554 base `gp102-1080ti`) and `1b970cf6` (PR #545) are identical and add `gp102_events` on a single MSI vector:

- Top half clears GR/CE non-stall leaves, masks GR stall (for the IRQ thread) and foreign enabled stall bits, and re-arms MSI (`0x88704 = 0`).
- Thread services GR stall (`rmapi_node::service_gpu_interrupts`) under `nv_rs_rmapi_node_trylock` (with bounded retry and `nv_rs_rmapi_engine_events_later` fallback), re-enables GR stall once `0x100` clears, and posts non-stall RM events via `nv_rs_rmapi_engine_events`.

## 2. 580.178.04 HAL `0x20` REA & Stock Trace Verification

| Component | 580.178.04 HAL `0x20` REA `[D]` | Stock Trace (`smi_q` / `cuda`) `[T]` | Port Status |
|---|---|---|---|
| **PTOP engine table** | `0x22700 + 4*i` (`i < 64`), `_nv047218rm` (`0x7ddb75`), `_nv027760rm` (`0x5454f0`), `_nv018843rm` (`0x169650`): `d & 3 == 3` -> `kind = (d >> 2) & 0x1fffffff` (`0` = GR, `0x13` = LCE); `d & 3 == 2` -> if `d & 8 != 0`, `intr = (d >> 15) & 0x1f`; `d & 3 == 1` -> `inst = (d >> 26) & 0xf`. | `smi_q` `0x22700..0x22774`: GR0 -> bit 12 (`0x1000`); LCE0 -> bit 5 (`0x20`), LCE1 -> bit 6 (`0x40`), LCE2 -> bit 7 (`0x80`), LCE3 -> bit 10 (`0x400`). `nonstall_mask = 0x14e0`, `gr_stall_mask = 0x1000`. | Confirmed (`Routing::from_ptop`) |
| **CE present mask** | `kernel_ce::default_for_arch([0x130, 6, ...])` (`0x0f`, 2 GRCEs + 2 async CEs). | PTOP lists LCE0..LCE3; `smi_q`/`cuda` access `0x104414`, `0x104494`, `0x104514`, `0x104594` (stride `0x80`, CE0..CE3). | Confirmed (`GP106_CE_PRESENT = 0x0f`) |
| **PMC stall / non-stall** | `_nv005896rm` HAL `0x20` binds `_nv037625rm` (`0x7a0e90`), `_nv037734rm` (`0x7a1050`), `_nv037713rm` (`0x7a12b0`), `_nv037779rm` (`0x7a0e20`), `_nv037574rm` (`0x7a0a00`): pending `0x100`/`0x104`, enable `0x140`/`0x144`, set `0x160`/`0x164`, clear `0x180`/`0x184`. | `cuda` `36.198033..36.198131`: reads `0x104`, reads `0x100 = 0x1000`, writes `0x180`, `0x160`, `0x164`, reads `0x140`. | Confirmed |
| **GR non-stall leaf** | `_nv005919rm` -> `_nv041045rm` (`0x616440`) -> `_nv033323rm` (`0x6305b0`): reads `0x400120`; if bit 1 (`2`) set, W1C `2` to `0x400120`. Enable `0x400124 = 2` (`_nv033298rm` `0x640dd9`). | `cuda` `34.278445`: `W4 0x400124=0x00000002` (already set in `gp107_gr.rs`). | Confirmed |
| **GR stall leaf** | `_nv033485rm` -> `_nv032696rm` (`0x65c280`): `0x400100`/`0x40013c`. | `cuda` `36.198216..36.199902`: `R4 0x400100=0x00000010` -> `W4 0x400100=0x00000010` (8 SW-method traps). | Confirmed (`service_gpu_interrupts`) |
| **CE non-stall leaf** | `_nv005904rm` -> `_nv039831rm` (`0x178a40`) -> `_nv039825rm` (`0x179fe0`): reads BOTH `0x104410 + 0x80*i` (status) AND `0x10440c + 0x80*i` (enable); W1C `2` to `0x104410 + 0x80*i` **only** when `(status & enable) & 2 != 0`. | No CE non-stall interrupts fired in the short `cuda` phase (`0x104 = 0`). | **Fixed vs upstream**: upstream `f166cc5c` omitted `0x10440c`; `top()` now intersects `CE_INTR_STATUS` with `CE_INTR_ENABLE`. |
| **MSI re-arm** | `_nv039231rm` (`0x124510`): writes `0x88704 = 0` when `_nv031156rm` returns 0. | `cuda` `36.198150`: `W4 0x088704=0x00000000` after top-half PMC read/mask and before `0x400100` BH service. | Confirmed |
| **Ack order** | `_nv049718rm` (`0xd8d820`) + `rm_isr_bh` (`0xd8e9b0`): (1) sample `0x104`/`0x100`; (2) mask stall (`0x180`), clear non-stall leaves (`0x400120`, `0x104410+0x80*i`), mask stuck non-stall (`0x184`); (3) `0x88704 = 0`; (4) thread/BH services GR stall, re-enables `0x160` when `0x100` clear, posts RM events. | Matches `36.198033..36.199957` sequence. | Confirmed |

## 3. Port Decisions

- **Files ported**:
  - `src/nvidia/src/gpu/gp102_nonstall.rs` + `gp102_nonstall_tests.rs` (wired in `src/nvidia/src/gpu.rs`).
  - `src/nvidia/kernel/gp102_events.rs` (wired in `src/nvidia/kernel/lib.rs`, `ga10x_events.rs::retry`, `rmapi_node.rs::service_gpu_interrupts`, `adapter_start.rs::serve_gp107_runtime`).
- **Opt-in gating**:
  - `gp106_msi` (bool module parameter in `kernel-open/nvidia/gpu_owner.c`, default `0`/`false`, `0400`). `serve_gp107_runtime` only calls `gp102_events::start(pci)` / `stop(pci)` when `profile.id == ChipId::Gp106 && nv_rs_gp106_msi()`.
  - `gp102_events` (uint module parameter, default `3`: bit 0 = non-stall, bit 1 = GR stall) retained for diagnostic isolation.
- **IRQ plumbing & teardown**:
  - Reuses `kernel-open/nvidia/irq_adapter.c` (`nv_rs_irq_prepare(pci, MSI, 1, ...)`, `nv_rs_irq_arm`, `nv_rs_irq_close`).
  - `nv_rs_irq_prepare` takes `try_module_get(THIS_MODULE)` and `nv_rs_irq_close` releases it after `nv_rs_irq_quiesce`, `synchronize_irq`, `free_irq`, and `pci_free_irq_vectors`.
  - `stop(pci)` runs unconditionally after `park_legacy_runtime(pci, clock)` before `deactivate_runtime_checked`, clearing owned PMC enable bits and releasing the table slot when `nv_rs_irq_close` returns 0. Failure in `nv_rs_irq_arm` closes the IRQ handle, clears owned bits, and releases the slot.

## 4. Verification & Hardware A/B Plan

- **Host tests (`gp102_nonstall_tests.rs`)**:
  - Covers GP106 board PTOP decoding (`0x14e0` / `0x1000`), CE `status & enable & 2` intersection (including refusal when `CE_INTR_ENABLE` bit 1 is 0), stuck non-stall bit masking, stall/foreign stall masking, lost-GPU (`0xffff_ffff`) handling, and storm/stall rate guards.
- **Hardware A/B to run on GP106 (`0000:b3:00.0` / VFIO guest)** `[I]`:
  - Arm `nvidia_rs.ko` with `gp106_msi=0` vs `gp106_msi=1` (same clocks/workload).
  - Run `cuda_basic` and capture ioctl transcript: check `0x20801702` count (expect `8 -> 0`) and CUDA init/context start latency.
  - Verify clean `rmmod nvidia_rs` with `gp106_msi=1` after CUDA workload.
