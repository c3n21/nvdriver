# T-M2N — GP106 BUS_GET_INFO_V2 index 3

**Conclusion:** The evidence points to a link-state difference at the time each arm samples LnkCap. Rust caches a probe-time value consistent with Gen1, while the stock ioctl returns the value seen at Gen3 in other runs on the same board. Both guests start at Gen1 with the same advertised L0s latency, so a different boot capability does not explain the mismatch. There is no stock config snapshot at the ioctl, so the stock link state at that instant, the exact transition, and the stock config access route remain unverified.

## Decode [O]

The GP106 at guest `01:00.0` has its Express capability at `0x78`; LnkCap is at config offset `0x84`. In both `cap-cuda_basic.jsonl` captures, sequence 47 has command `0x20801823`, ioctl return and RM status zero, index 3 at reply offset `0x24`, and its dword at `0x28`. The XOR of those dwords is `0x00007000`.

| LnkCap field | Bits | Rust `0x00453d03` | Stock `0x00454d03` |
|---|---:|---|---|
| Max link speed | 3:0 | 3 (8 GT/s) | same |
| Max link width | 9:4 | 16 (x16) | same |
| ASPM support | 11:10 | 3 (L0s and L1) | same |
| L0s exit latency | 14:12 | **3 (256–512 ns bucket; `lspci` `<512ns`)** | **4 (512 ns–1 µs bucket; `<1us`)** |
| L1 exit latency | 17:15 | 2 (`<4us`) | same |
| Clock power management | 18 | 1 | same |
| Surprise Down error reporting | 19 | 0 | same |
| Data Link Layer Active reporting | 20 | 0 | same |
| Link bandwidth notification | 21 | 0 | same |
| ASPM optionality compliance | 22 | 1 | same |
| Reserved | 23 | 0 | same |
| Port number | 31:24 | 0 | same |

Decoded the two words independently with pciutils 3.15.0 `lspci -F` on synthetic config dumps. This corrects [M2J §1](m2j-live-controls.md)'s interpretation of stock `lspci.txt`: `<512ns` is code **3**, not 4. The actual *pre-load* stock `lspci.txt` therefore matches the printed fields of `0x00453d03`, not the later stock reply.

## Capture timeline [O]

Sources under `~/nvdriver-ref/lab-results/`. LnkCap values for `lspci` rows are reconstructed from the printed fields, not raw dumps. LnkSta is the **negotiated** speed, not LnkCap's maximum speed.

| Run / sample | L0s field | LnkSta |
|---|---|---|
| `20261204-221741-stock-capture/lspci.txt`, before `modprobe` | 3 (`<512ns`) | 2.5 GT/s x16 |
| Stock `cap-cuda_basic.jsonl`, after `modprobe nvidia`, `modprobe nvidia-uvm`, `smi_q`, and the two SMI captures | 4 (reply `0x00454d03`) | Not sampled by `lspci` at the ioctl |
| Stock `lspci_after.txt` | **Not captured** | — |
| `20261206-091445-rust-tlb611/lspci.txt`, before `insmod` | 3 (`<512ns`) | 2.5 GT/s x16 |
| Rust `cap-cuda_basic.jsonl`, after `insmod`, `smi_q`, and the two SMI captures | 3 (reply `0x00453d03`, cached at probe) | Not sampled by `lspci` at the ioctl |
| Rust `lspci_after.txt`, after captures and baseline, before `rmmod` | 3 (`<512ns`) | 2.5 GT/s x16 |

The `lab.log` files establish the ordering; stock has no `lspci_after` step in this capture, even though today's harness has one. Both pre-load snapshots show ASPM disabled (`LnkCtl`) and no bound guest driver. Rust's after snapshot still shows ASPM disabled. Both runs report guest kernel `7.3.5-zen1` and their captured `vbios.rom` files have identical SHA-256, although the VM derivations differ. Both `smi_q.txt` files print `Current: 3`; since Rust's actual saved `LnkSta` snapshots are Gen1, NVML output is not independent config-space evidence of the speed at the ioctl.

**Link-state cross-check:** Among the saved GP106 `lspci*.txt` snapshots in `lab-results/2026120*/` with both fields, all 45 Gen1 snapshots have L0s code 3 and all 8 Gen3 snapshots have code 4. `20261205-081756-rust-linktrain3b` demonstrates 3 → 4 alongside Gen1 → Gen3 in one guest: `pascal_link_train=3`, and dmesg link notes `584c0001=11010040` (before, speed nibble 1) and `584c0003=03000000` (request 3, success). `20261205-224743-rust-m2f-boost` has the same Gen1/code-3 to Gen3/code-4 progression from pre- to post-load. The data establish that the advertised latency can change and correlates with negotiated generation in these snapshots, not which individual XP register or hardware event causes it. `20261206-082847-rust-regress-0806` independently repeats the untrained Rust run's Gen1/code-3 snapshots and code-3 reply.

## Rust sampling and XP programming [A]

- [`nv_rs_probe`](../../kernel-open/nvidia/pci_driver.c#L71) opens the PCI lease and sets up the owner, then calls [`nv_rs_rmapi_node_gpu_add`](../../kernel-open/nvidia/rmapi_node.c#L4395) at probe during module insertion. That function does a real guest PCI config read with `pcie_capability_read_dword(pdev, PCI_EXP_LNKCAP, ...)`. It publishes the result via `RmapiGpu` to [`GpuFacts`](../../src/nvidia/kernel/rmapi_node.rs#L2978). The [`BUS_GET_INFO_V2` lookup](../../src/nvidia/src/rmapi/gpu.rs#L3551) returns that nonzero dword unchanged. The read is live **at probe**, not at ioctl dispatch; `0x00453d03` is not the fallback constant.
- Pascal runtime/first-open goes through [`boot_maxwell_pascal_pre_gsp_inner`](../../src/nvidia/kernel/adapter_start.rs#L2824) and only then calls [`pascal_xp_link_at_load`](../../src/nvidia/kernel/adapter_start.rs#L1705), after the probe snapshot in the lab order. `pascal_link_train` defaults to 0 and is absent from both Rust runs' recorded modparams (`gp106_pmu=1 gp106_vbios_prom=1 gp106_boost=1`). At 0, the function returns before doing any XP I/O.
- If enabled, [`xp_link.rs`](../../src/nvidia/src/gpu/xp_link.rs) reads the speed from the BAR0 Link Control/Status mirror `0x88088` and programs the XP rate/width and retrain directive via `0x8c040`. It temporarily programs `0x8b8c0`, the `0x88150` controls and the `0x8b980` policy field, with a conditional `0x137450` write. It never writes LnkCap (`0x84`) or its L0s field directly. The historical trained capture establishes that the field can nonetheless change across link training. The separate stock StateLoad XP setup summarized in [M3 §2.1](m3-pcie-rea.md) is not evidence that any particular XP write sets LnkCap[14:12].

## Disposition [I]

No latency-bit fix is supported for `rust-tlb611`: its probe reply matches both of its PCI snapshots. Do not mask the difference, substitute `0x00454d03`, or enable training just to match the transcript. The stock capture goes from code 3 in the pre-driver guest snapshot to code 4 in the post-init RM reply. The likely immediate explanation is that stock samples after reaching a different link state (consistent with Gen3), while Rust returns the earlier sample and did not opt into training. A different static VFIO boot view is not supported by these captures; an accessor/view difference at stock ioctl time cannot be excluded. There is no measurement that pins the stock change to module load, first open, or later workload/P-state activity, and the judged Rust run does not show that caching alone costs it this parity point.

**Question for REA:** In 580.178.04 on GP106, what concrete config accessor does `_nv039144rm` use for cap+`0x0c` (OS PCI read, BAR0 XVE mirror, or saved config), and at what point is that value sampled relative to OBJBIF StateLoad and Perf-driven speed changes? Is the code-4 advertisement a consequence of the negotiated rate, or does a separate XP/XVE initialization write change LnkCap[14:12] at fixed rate? The missing runtime discriminator is a paired raw `0x84`/`0x88` sample at the stock control and the same samples before/after Rust training with the probe value retained for comparison. If REA confirms a control-time read and a trained Rust reply is shown stale, the smallest parity fix is to obtain index 3 from the same config accessor at control time, unchanged; a one-off post-train refresh would still be stale across later generation changes. The stock link-policy gap, if confirmed separately, is not a BUS_GET_INFO_V2 fix.

**Prediction to test:** Unlike `rust-tlb611` (training unset, Gen1 in both snapshots), a run with `pascal_link_train=3` that reaches Gen3 should expose `0x00454d03` in live endpoint LnkCap. Check whether index 3 then returns `0x00454d03` like stock. If probe still sampled Gen1, the current cache predicts that the reply will instead stay at `0x00453d03` despite the live match; that is the stale-reply case the control-time fix would address.

Analysis only: no VM or hardware activity, no driver/binary REA, and no driver code change.
