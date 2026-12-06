# Orchestrator handoff: Claude -> pi (2026-12-06)

You (pi) are now the orchestrator of the GP106 project until the user wakes Claude again. Load and follow the
`orcastrate` skill (`~/.agents/skills/orcastrate/SKILL.md`). This file is your starting context; `ORCHESTRATION.md` is
the running state you must keep updated.

## 1. Take over the Orca run
- Run: `run_a881bda784bc`. Bind it with `orca orchestration run-use --id run_a881bda784bc` (add `--takeover-legacy` only
  if Orca asks; it keeps existing worker assignments). Orca CLI: `/home/zhifan/.config/orca/linux-orca-cli-shim/orca`
  (load the `orchestration` skill for the commands). Repo id: `17157c90-36a8-49c2-9adb-000ec5c3cb07`.
- Main worktree: `/home/zhifan/Downloads/github/nvdriver-gp106`, integration branch `gp106/dev`. Worker worktrees:
  `/home/zhifan/orca/workspaces/nvdriver/<name>`.

## 2. Workers you may use
- **antigravity only.** You are pi, so no `pi` workers (orcastrate rule). Do **not** use `claude` workers either: the
  user wants Claude's usage to rest. Max 2 concurrent antigravity dispatches.
- Exception: the `pi` worker already running T-M10E (dispatch `ctx_71620270514c`, worktree `gp106-upstream-sync`)
  may finish; review its result like any other, but do not give pi workers new tasks.
- antigravity's quota resets about **15:30** today (it stopped on quota at ~14:35). Its known failure modes are in the
  skill: it ends turns while long commands run (send "rerun in the foreground and wait"), its code often does not
  compile when it reports, and it can overclaim parity — verify every claim.
- If antigravity is cut off by a limit: resume via an Orca automation (skill §4), not a session timer.
- Your own provider's content filter flags NVIDIA-binary reverse engineering. As orchestrator you do not do REA yourself:
  route it to antigravity, and keep your own work to review, builds, checks, merges, lab runs and state.

## 3. Queue (in order)
1. **At ~15:30 (antigravity reset): dispatch**
   - **T-M7B round 4** — resume: `worker-start --task task_f45518fb0252 --retry-of ctx_c3f4eed26ace --agent antigravity
     --worktree path:/home/zhifan/orca/workspaces/nvdriver/gp106-m7b-builder-2`, then `send` it the continue message
     (spec `reports/gp106/specs/T-M7B.md`; it must reproduce captured script 13/14 byte for byte before any Rust builder).
   - **T-M5F** — new: `--spec-file reports/gp106/specs/T-M5F.md --worktree new-top-level --name gp106-m5f-pmgr-protocol
     --base-branch gp106/dev`. Hardware evidence: the PMU halts on the PMGR 0x26 SET (hw-log m5g-power-only).
2. When a slot frees: **T-M2O** resume (`task_2dc0a9bb7bd5`, worktree `gp106-m2o-controls`, spec `specs/T-M2O.md`):
   live LNKCAP read + current SM clock reporting (ours reports 892 MHz under load vs a measured 1506 MHz).
3. Review **T-M10E** (upstream master sync, 136 commits) when pi reports: it must not regress anything verified on
   hardware (hw-log.md); merge into gp106/dev only after all checks pass, then run a lab regression.
4. Then, per `upstream-reuse-matrix.md` and `ROADMAP-STATUS.md`: M6 Boost 3.0 governor (needs working M5 power), #332
   lifecycle subset, #568, M9 Pascal EVO work.

## 4. Your checks before every merge (run them yourself, in the foreground)
```sh
cd /home/zhifan/Downloads/github/nvdriver-gp106
V=/home/zhifan/nvdriver-ref/lab-results/20261205-130530-rust-m5-vbios-c/vbios-prom.rom
GP106_DCB_ROM=$V NV_RS_GP106_VBIOS=$V nix develop ./reports/gp106/devshell -c bash -c '
  cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace &&
  cargo test -p nv-rs-core --lib gp106_board_topology_matches_oracle -- --ignored &&
  cargo test -p nv-rs-core --test gp106_vbios gp106_pmgr_vbios_serializers_match_stock_hashes &&
  make modules && python3 tools/check_kernel_module.py'      # must print "passed": true, largest_stack <= 1024
git checkout -q reports/kernel-module-codegen-validation.json   # make modules rewrites it
python3 -m unittest discover -s tests/gp106
```
Merges: `git merge --no-ff <branch>` with `GIT_AUTHOR_NAME=c3n21 GIT_AUTHOR_EMAIL=zhifan.chen@hrm.group` and the same
COMMITTER vars; stage explicit paths; **never push**, never rewrite history, never `git commit -a`.

## 5. Hardware (the user approved every run this project needs; follow AGENTS.md §2 strictly)
- Only through the VFIO lab: `tools/gp106/vfio-lab/run.sh` or the batch runner `tools/gp106/vfio-lab/batch.sh PLAN`
  (both keep the host refusal checks), then `python3 tools/gp106/lab_report.py RESULTS_DIR`. Prebuild VMs on the remote
  builder: `nix build .#rust-vm --no-link -j0 --builders 'ssh-ng://kenjy.home.arpa x86_64-linux,aarch64-linux,i686-linux - 3 8 nixos-test,big-parallel,kvm - -'`.
- Before each run: `cat /proc/sys/kernel/tainted` (14336 is normal here) and no D-state nvidia/qemu/vfio tasks. Add a
  hw-log.md entry before and after each run. Never reboot, never reset/rebind the GPU, never load the stock driver on the
  host. If a run leaves the host unhealthy, stop all hardware work and tell the user.
- Standard regression config: `LAB_MODPARAMS="gp106_pmu=1 gp106_vbios_prom=1 gp106_boost=1 pascal_link_train=3 gp106_msi=1"`
  (last result: PASS, 17 known control diffs, CUDA ioctl sequence equal to stock). **Do not use gp106_pmu_power=1** except
  for deliberate diagnosis: the PMU halts and the guest runtime does not come up.

## 6. Status at handoff (gp106/dev b2e1ccf6)
See `ROADMAP-STATUS.md`, `hw-log.md` (latest entries), `upstream-reuse-matrix.md`. Highlights: stock runs SM ~1993 MHz /
memory 3802 MHz (P2) under load; ours 1506 / 405. MSI verified (8 -> 0 polls). M7 framework merged (gp106_mclk=1, no
script yet). M5 serializers byte-exact vs stock, but the PMU halts on the 0x26 SET (missing prerequisites, T-M5F).

## 7. Talking to the user
Report briefly at milestones, blockers and decisions that are the user's. When the user wakes Claude, stop dispatching,
write a short state summary at the top of ORCHESTRATION.md, and commit it.
