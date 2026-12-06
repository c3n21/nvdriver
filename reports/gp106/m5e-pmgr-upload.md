# T-M5E: PMGR `0x26` transport failure and restart gate

## Replacement run [HW] and code attribution [A]

Source: `batch-20261206-143434-nn8dw454/run-0001/20261206-143443-rust-m5d-power-only/dmesg.txt`. Notes below omit prefix `4c47`. The first error and cleanup error are separate; both use status `0x40`.

| Note | Value | Producer / meaning |
|---|---:|---|
| `0268` | `1` | `adapter_start.rs` admitted GP106 power. |
| `0270` | `0` | `BoardGroups::upload_group` logged successful LPQ RPC return for class `0x2a`; host reply retirement completed. |
| `0278`, `0279`, `027a` | `0`, `610`, `4fdf6fb3` | `Session::stage_gp106_power`: equation serialization succeeded, length `0x610`, high word of FNV-1a-64 of the buffer. |
| `027d` | `0` | `BoardGroups::upload_group`: `PmuIo::surface_write` to surface `+0x1b0d0` succeeded (host write, not proof of firmware reading it). |
| `027b`, missing `0271` | `40` | `Session::stage_gp106_power` saw the outer `Err(NV_ERR_INVALID_STATE)` from `Transport::execute_with_scratch`. `0271` would be emitted for any inner RPC status, even nonzero. `gp107_pmu::errno` maps `0x40` to `-EIO`; this is not a raw `-5` from a PCI write or a class `0x26` firmware return code. |
| `027e`, `027f` | `1`, `fffffffb` | `Session::power_start_failed` observed `transport.has_failed()`, requested reset on stop and returned `StartError::Power(-5)`; `gp107_firmware.rs` logged the primary errno before rollback. |
| `00d4`, `00d5`, `00d3` | `3871`, `0`, `40` | `PmuIo::stop_partial_start` (not detach) completed the mask/reset/mask calls and sampled `IRQMASK` and `IDLESTATE`; `0x3871 & 0xffff != 0` is the exact failing branch, while idle passed. `Session::stop` logs `00d3`. |
| `0035` | `0` | `note_gp107_retirement`: ownership is quarantined. No `0269` fallback or `01d1` plain session. |

`Transport::execute_with_scratch` can return `0x40` before publishing (e.g. invalid head), but such an exit does not newly set `failed`; the preceding success rules out entering already failed. The only other poison-on-outer-error path is the head write, whose production provider maps provider errors to `0xffff`, not `0x40`. Thus the head write returned success and `wait_reply` returned `Err(0x40)` before the pending record became `done`. No successful retirement of `0x26` is established. This localizes to the interrupt/receive pass, not the pre-post check, stage/flush, or reply-status mapping. `PmuIo::halted` returns exactly this status if `IRQSTAT & IRQMASK & IRQDEST` includes `0x10`, an important candidate if firmware never generated a reply. `receive` can also return `0x40` for the drain bound, an out-of-range MSGQ tail or a reply retirement invariant (e.g. CommandMemory release). The short-buffer guard should be unreachable here (`Pending.bytes` is the same request's length), and the class IRQ gate is unchanged and ready. A wrong/duplicate reply sequence in `receive` returns `NOT_SUPPORTED`, not `0x40`; message number/checksum discrepancies only increment an irregularity count. The current hardware notes don't record IRQ cause, MSGQ progress or the actual error site, so they cannot prove halt vs. a receive refusal.

Reset cleanup is a hardware readback failure, not the poisoned FBQ refusing another RPC: it masks `IRQMCLR=0xffff`, pulses `ENGINE_RESET` via `reset_falcon`, waits for DMACTL, masks again, then needs both readbacks to pass before restoring gating or allowing retirement. `0x3871` is also the mask sampled during *normal active stock* RPC handling, and includes the message and halt bits; zero idle alone cannot prove DMA is safe or justify ignoring that mask. No evidence that clearing host bookkeeping, accepting `0x3871`, or retrying the command on this session makes cleanup safe.

## Stock trace 1 [T] vs. replacement implementation [A]

Decoded using `tools/gp106/fbq_decode.py TRACE 81000000 7010012200 701000a200`, phase `smi_q`, checked against raw BAR writes and reads. `0x2a` posted at 18.488345, LPQ element 4, seq 5, total `0x38`, new head 5. Its reply advanced MSGQ tail 5 → 6 at 18.488694, read the RPC reply and reread LPQ head 5, then cleared IRQ and observed empty MSGQ (`6/6`). For `0x26`, stock reads LPQ head 5 three times, stages element 5 at BAR3 `0x7010014a00`, and writes LPQ head 6 at 18.492385. A normal message IRQ (`0x40`, no halt) followed; stock retired MSGQ tail 6 → 7 at 18.492811, read the reply at element `+0x14` (status byte `+5` zero), and saw LPQ head 6 and empty MSGQ (`7/7`). Reply notification sequence byte is 6, flags byte 0.

| Field | Stock `0x26` | Our `0x26` |
|---|---|---|
| Queue/stride | `0x10a4a4`, surface `+0x8200`, stride `0x800` | Same (`Transport::for_gp107`, `Queue::Low`). |
| `+0x0` index and head | index 5, head 5 → 6 | live head `i` as index; publishes `(i+1)%16`. Uses next slot after `0x2a`, no immediate reuse. No replacement hardware index captured. |
| `+0x4` total / `+0x6` heap | `0x58` / `0` | `(0x14+0x30+0x17)&!3 = 0x58`; offset from INIT-backed `CommandMemory`, released on reply and available to reuse. Absolute offset is not logged. |
| `+0x8` command header | `18 0c 01 06 00 00 00 00 14 00 00 00` | unit `18`, size `0c`, ctrl `01`, next sequence, reserved/flags zero, little-endian DMEM address `heap_offset+0x14`. Inline request starts at `+0x14` for both. |
| sequence | `0x2a=5`, `0x26=6`; first four LPQ posts are unit `0x13`, classes `1c/1b/19/1a` | The power-only call path has WPR region registration and SEC2 bootstrap before these two posts; from `last_sequence=0` software predicts PMGR seq `3` then `4`. Combined boost stages VFE first; not the power-only run. Different prior command context is real; no evidence numbers must be forced to stock's absolute values. |
| inline RPC and scratch | `00 18 00 00 1b`, 11 zeros, `26 00 00 00`, then `0x30` zeros | same preset and class; `PmuIo::surface_write_command` zeros the remainder of the element. |
| group write | zero/populate surface `+0x1b0d0` before queue command (raw writes start 18.488806 at BAR3 `0x70100250d0`); trace region SHA-256 `eba430e30711…` | writes complete `0x610` bytes to `+0x1b0d0` before staging RPC and flush before head publish; serializer hash verified offline. Group ends just before `+0x1b6e0` (class `0x2a`). |

Our `0x2a` path advances MSGQ tail, reads copy-out in the pending command slot, reads command head, releases DMEM, marks pending done, clears IRQ, and `execute_with_scratch` takes/clears the pending record before returning success. The next upload samples command head anew; sequence advances once per post. There is no separate host-written LPQ tail in this implementation. Nothing above demonstrates stale pending state, wrong element reuse, or a size/offset bug to fix. Relative order of these two PMGR commands matches, but power-only does not reproduce the preceding stock VFE/PMGR firmware state.

## Handoff / follow-up

No driver or safety-gate change without more evidence. Exact REA questions:

1. In stock GP106 580, from `_nv017944rm`/`_nv053444rm` → `_nv012207rm` → `_nv052461rm`, which earlier VFE or other init RPCs/fields are required for `0x26` PWR_EQUATION (rather than merely ordered first), and does the caller or transport do anything additional between `0x2a` retirement and this post? Does the halt path `_nv052476rm` allow a framebuffer-backed post to be safely recovered without normal detach, and how is the PMU fault cause obtained?
2. In stock GP106 580 cleanup on failed transport/detach (`pmu_unload` failure/reset and Falcon reset dispatch), which reset/hold/unbind steps and readbacks establish that the PMU cannot DMA before discarding the instance/super-surface? In particular, what accounts for `IRQMCLR=0xffff` followed by `IRQMASK=0x3871` with `IDLESTATE=0` on the replacement's released-reset path, and must reset be held or the instance explicitly unbound first? A stock successful detach is not evidence that the same order works after a halt.

For orchestrator only, after the full validation gate and explicit safety approval: do not repeat the identical power-only probe just to collect the same notes. On an instrumented disposable VFIO power-only pass capture `0x2a` retirement and `0x26` post index/seq/DMEM offset, the failing wait substep and `IRQSTAT/IRQMASK/IRQDEST`, MSGQ head/tail and last notification sequence/flags if received; capture IRQ/reset/DMACTL/idle around cleanup without treating read failure as safe. Stop on `00d3`/`0035=0`; only after verified cleanup expect `0269`, `01d1=1`, `0035=1`, CUDA and rmmod. Defer power+boost until the power-only run has a safe fallback.

[H] In `reports/gp106/devshell`: clippy (`--workspace --all-targets -- -D warnings`), workspace tests, explicit VBIOS hash test with `20261205-130530-rust-m5-vbios-c/vbios-prom.rom`, `make modules`, and standalone module gate passed (IBT enforced, 1,016 B max stack). `cargo fmt --all -- --check` failed on pre-existing `gp106_mclk`/`gp106_pmgr` module ordering in `src/nvidia/src/gpu.rs`; not changed here. Full validation gate, hardware, and VMs were not run.
