Task T-M5D: make GP106 power telemetry (gp106_pmu_power=1) fail-safe, diagnose its hardware failure, and combine it with boost.

> Read reports/gp106/ROADMAP-STATUS.md, reports/gp106/m5c-power-telemetry.md and the two latest entries in hw-log.md first.

## Facts [HW]
- power-only run (~/nvdriver-ref/lab-results/*-rust-power-only; modparams gp106_pmu=1 gp106_vbios_prom=1 pascal_link_train=3
  gp106_pmu_power=1): notes 4c470268=1, 4c470270=0, then 4c47027f=0xfffffffb (-5); PMU-side note 4c4700d3=0x40. The runtime
  never came up: nvidia-smi rc=6, CUDA failed, rmmod rc=1. Host stayed clean.
- With gp106_boost=1 the power path is never reached: in src/nvidia/kernel/adapter_start.rs the boost branch returns Ok(true)
  before gp106_power_admitted (~line 2740), and the boost runtime passes None for the power context.

## Work
1. Diagnose -5: trace which call after the first upload returns -5 (map notes 0x270..0x27f to code in your T-M5C change),
   and what 4c4700d3=0x40 means in our PMU transport code (src/nvidia/kernel/gp107_pmu.rs, src/nvidia/src/gpu/pmu_fbq.rs).
   Compare our upload sequence (queue, order, sizes, the op-4 GPIO_INIT_CFG and op-2/op-3 payloads) with stock's trace 1
   (tools/gp106/fbq_decode.py output; reports/gp106/trace1-stock.md). Fix it if the cause is in our code and the evidence
   is in our code or the trace. If it needs new knowledge from the NVIDIA binary, stop and state the exact question.
2. Fail-safe: any power-path failure must restore and fall back to the plain gp106_pmu session (as the boost path does on
   Gp107ClockRunError::Fallback), leaving CUDA working, with a bring-up note giving the reason. Add a host test for the
   fallback decision.
3. Boost + power: when both gp106_boost=1 and gp106_pmu_power=1, run the power uploads inside the boost PMU session (one
   session, stock order: power classes and LOAD as stock sends them relative to the clock tables; check the order in trace 1),
   passing the power context instead of None. Keep both opt-in and independent.
4. Checks in the foreground: fmt, clippy -D warnings, cargo test --workspace, the VBIOS hash test
   (NV_RS_GP106_VBIOS=/home/zhifan/nvdriver-ref/lab-results/20261205-130530-rust-m5-vbios-c/vbios-prom.rom cargo test -p
   nv-rs-core --test gp106_vbios gp106_pmgr_vbios_serializers_match_stock_hashes), make modules +
   python3 tools/check_kernel_module.py (passed, largest_stack <= 1024).

## Rules
- Worktree branched from gp106/dev; explicit-path commits on your branch are approved; never push. No hardware, VM runs,
  /dev/nvidia* or sudo: the orchestrator runs the hardware test. Do not end a turn while a command is running.
- Do not read ~/gp106-private-fw or ~/Downloads/github/open-1060. Finish with worker_done: commit id, the cause found
  (or the exact open question), and what to run on hardware.
