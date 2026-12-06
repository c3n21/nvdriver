# M5D: GP106 PMGR startup fallback and boost integration

## Failure localization

[HW] In `20261206-140428-rust-power-only`, `4c470270=0` is the LPQ class `0x2a` success. It is followed by `4c47027f=-EIO` without `4c470271` and by `4c4700d3=0x40`; no FECS/GPCCS startup or CUDA runtime followed.

[A] After `0x270` the only steps before `0x271` are building the `0x26` payload, writing its super-surface region, and executing the FBQ RPC. The slice conversion can only yield `-EINVAL`, and the equation serializer only maps to `-EINVAL` or `-EOPNOTSUPP`. Thus the recorded `-EIO` is from the `0x26` upload, specifically `PmuIo::surface_write` or an outer `Err` from `Transport::execute_with_scratch`; a completed call's status is logged at `0x271` before conversion to errno. `0x272` is `0x27`, `0x273` is `0x28`, `0x274` is GPIO init, `0x275` is LOAD, `0x276` is first power in mW, and `0x277` is UNLOAD. GPIO/LOAD were never reached in this run.

[A] `0x00d3` is emitted by `Session::stop` for failed PMU cleanup, not by a PMGR reply. `0x40` is `NV_ERR_INVALID_STATE`; candidate sources include an unsuccessful graceful detach or failed reset IRQ/idle verification. The existing note does not distinguish them. The 580 unload analysis (`pmu_unload.rs`) likewise describes resetting after a detach failure before unmapping its surfaces. The startup fallback now uses the existing verified partial-start reset while backing is still reserved; any failed verification or restore still quarantines the cycle and prohibits retry.

## Trace 1 comparison

[T] `tools/gp106/fbq_decode.py <trace>/mmiotrace.txt 81000000 7010012200 701000a200` gives LPQ (`Q4`) for all PMGR posts. The trace's `total` includes the 0x14-byte FBQ prefix plus RPC bytes and scratch. Our class requests use the same common RPC body and sizes:

| Item | RPC + scratch bytes | FBQ total | Note |
|---|---:|---:|---|
| `0x2a` | `0x14 + 0x10` | `0x38` | Super-surface `+0x1b6e0`, `0x210` bytes |
| `0x26` | `0x14 + 0x30` | `0x58` | `+0x1b0d0`, `0x610` bytes |
| `0x27` | `0x14 + 0x3f0` | `0x418` | `+0x132b0`, `0x7e20` bytes |
| `0x28` | `0x14 + 0x150` | `0x178` | `+0x203b0`, `0x3240` bytes |
| `0x29` | Stock only | `0x208` | Deliberately withheld, monitor-only |
| GPIO op 4 | `0xd4 + 0` | `0xe8` | Six flag-byte differences below |
| LOAD op 2 | `0x14 + 0` | `0x28` | Zero patch mask, identical after transport preset |
| Status `0x128` | `0x14 + 0x60` | `0x88` | Post-LOAD copy-out |
| UNLOAD op 3 | `0x10 + 0` | `0x24` | Identical after transport preset |

[T]/[A] The GPIO count/data bytes agree on this ROM, but flags at RPC offsets `0x11/0x23/0x29/0x2f/0x32/0x38` are stock `04/01/04/01/04/0e` versus ours `00/04/00/04/00/0b`. This cannot explain the earlier `0x26` failure. The trace proves a board-specific mismatch, not the general flag algorithm: the open REA question is which decoded GPIO fields and `_nv030069rm`/`_nv030065rm` branches produce those six flag bytes. No protocol bytes were changed.

[T]/[A] In the combined path the initial VFE groups precede PMGR class/GPIO staging, the VOLT/THERM/CLK groups follow it, and LOAD is after clock tables but before the runtime boost transition. This matches the relative order of those groups and LOAD in trace 1; it is not replay of the full stock sequence. In particular we LOAD before enabling runtime VFE so a failed power RPC does not leave clocks requiring working FBQ to restore. Both runtime controls borrow the same PMU session and share aperture-loss state. After a *startup* power error with verified restore, the adapter retries plain PMU (not another optional power attempt); a separate boost-only failure can still try admitted power. There is no live session restart after users have acquired the GPU.

## Next hardware run (orchestrator only)

Run power-only first with `gp106_pmu=1 gp106_vbios_prom=1 pascal_link_train=3 gp106_pmu_power=1`; check CUDA, nvidia-smi and rmmod even if power is unavailable. On a recovered failure look for `027f` (primary errno), `0269` (plain-PMU fallback), `01d1=1` (plain session) and no quarantined owner (`0035=1`). If recovery instead returns `00d3=0x40`, collect `00d4`/`00d5` (reset IRQ mask/idle readback) and stop.

For `0x26`, expect `0278=0` (serialization status), `0279=0x610` and `027a=0x4fdf6fb3` (high 32 bits of FNV-1a-64 of the stock trace's super-surface bytes; same bytes have SHA-256 prefix `eba430e30711`). `027d` is the surface write status, `027b` is the raw failing upload status, and `027e` says whether the transport was poisoned. If `027d=0` and no `0271`, capture the exact FBQ substep (queue-head read/post, surface write/bus flush, or receive/reply retirement) behind `027b`; if it points to reply retirement, the precise 580 question is what post/notification/reply sequence `_nv012207rm` → `_nv052461rm` expects at the `0x26` LPQ call and whether host handling differs for an intervening notification. A successful LOAD followed by failed first poll is `027c`.

If power-only is safe, repeat with `gp106_boost=1` added. Confirm a single optional PMU session, the stock-relative order, CUDA and expected boost, and telemetry under idle/load if LOAD succeeds; verify rmmod. If `0x26` still fails, the combined run should also reach the plain-PMU runtime only after verified restore.

[H] Workspace fmt/clippy/tests, the explicit real-VBIOS serializer hash test, `make modules`, and the standalone module gate passed (IBT enforced, maximum stack 1,016 B). No VM, hardware, or live validation was run here.
