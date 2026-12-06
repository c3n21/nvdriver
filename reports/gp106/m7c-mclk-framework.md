# M7C: GP106 GDDR5 MCLK SEQ Execution Framework

Task T-M7C ports the fail-closed MCLK execution model from upstream #554 (`refs/upstream-pr/554`, head `abae3075`) to GP106 (`src/nvidia/src/gpu/gp106_mclk.rs`) behind `gp106_mclk=1` (default off), with zero embedded script bytes or trace-derived tables.

Evidence tags: `[D]` 580.178.04 `.text` disassembly (`nv-kernel.o_binary`), `[T]` stock GP106 mmiotrace (`reports/gp106/trace1-stock.md`), `[I]` design/inference.

## 1. REA of the 580.178.04 SEQ Submission, Completion, and Interlock Path `[D]`

### 1.1 Command Header & Envelope (`_nv016035rm`, `_nv052461rm`)
- **`_nv016035rm` (`0xa45a70`)** stages the SEQ script to super-surface offset `0x206f60` (`0xa45f44`) via `_nv052695rm`, checks `script_bytes <= 0x700` (`0xa45ec9`) and `result_bytes <= 0x300` (`0xa45ed6`), and flushes via `_nv052565rm` (`0xa45f68`).
- It builds a `0x20`-byte RPC (`0xa45f75..0xa45fc5`):
  - `+0x00..+0x02`: `0x0201` (`request[0] = 0x01`, `request[1] = 0x02` = `RM_PMU_UNIT_SEQ`)
  - `+0x02`: `0x00` (selector 0)
  - `+0x18..+0x1c`: `script_bytes` (`u32` LE = `[rbx+0x40] - [rbx+0x10]`)
  - `+0x1c..+0x20`: `result_bytes` (`u32` LE = `[rbx+0x28] << 2`, e.g. `0x38` on GP106 capture 1 for 14 result slots `[T]`)
- **`_nv052461rm` (`0xa06450`)** switches on `request[0] & 3` (`0xa06522..0xa0652a`):
  - `0` (`SEQ_RPC_FLAGS_SYNC`): **synchronous** (`callback == NULL` required at `0xa06530`, else `0x3d` `NO_CALLBACK`); posts to FBQ with `wait = 1` (`0xa0655c`), waits for reply, and reads `request[5]` (`firmware_status` at `0xa065ab`).
  - `1` (`SEQ_RPC_FLAGS_ASYNC_CB`): **asynchronous with callback** (`callback != NULL` required at `0xa066f0`, else `0x3d` `NO_CALLBACK`); posts with `wait = 0` and callback `_nv016027rm` (`0xa46dc0`), returning `NV_OK` immediately.
- **Why `pmu_fbq::execute_with_scratch` rejected `01 02`:** `src/nvidia/src/gpu/pmu_fbq.rs:669-673` implements only the synchronous path (`callback == None`), so `request[0] & 3 == 1` returns `Ok(NO_CALLBACK)` (`0x3d`).
- **Resolution:** `gp106_mclk::build_seq_rpc` sets `request[0] = 0x00` (`SEQ_RPC_FLAGS_SYNC`), `request[1] = 0x02` (`PMU_UNIT_SEQ`), `request[2] = 0x00`, `+0x18 = script_bytes`, `+0x1c = result_bytes` (computed from the script's result-slot opcodes), and `submit_seq_via_fbq` reads back `result_bytes` from `0x207660`.

### 1.2 Completion & Error Handling (`_nv016031rm`, `_nv056281rm`, `_nv056223rm`, `_nv016027rm`, `_nv056248rm`, `_nv056251rm`)
- `_nv016031rm` (`0xa469f0`) verifies `script+0x6c == 0`, `script+0x3c == 2`, `OBJSEQ+0x260 == 2`, sets `script+0x3c = 4`, `OBJSEQ+0x340 = script`, and calls `_nv016035rm` (`0xa46a4c`). On `0` or `0x10005`, sets `script+0x3c = 5`, `OBJSEQ+0x260 = 1`, and if synchronous (`script+0x38 & 1 == 0`) polls `_nv056281rm` (`0xa46900`) -> `_nv056223rm` (`0xa46800`).
- On timeout (`0x65`), `_nv056223rm` calls PMU vtable `+0x508` and `_nv056251rm` (`0xa46610`) to reset script state and clear `OBJSEQ+0x340`.
- On completion, `_nv016027rm` (`0xa46dc0`) syncs `0x207660` (`0xa46e9d`) when `[msg+0x1c] != 0` and status != `0x40`, copies `script+0x28` result dwords to registered destinations, records `[msg+0x14]` at `script+0x74`, sets `script+0x78 = 1`, and calls `_nv056248rm` (`0xa46d00`, `script+0x3c = 6`, optional `_nv016030rm` cleanup, `OBJSEQ+0x260 = 2`).

### 1.3 Display Interlock (`_nv056276rm`, `_nv056274rm`)
- `_nv056276rm` (`0xa487a0`, prepare) emits `0x14` (`_nv056268rm` `0xa49350`), `0x0b`/`0x22` saving display registers (`0x62c040`, `0x616340` `[T]`) into result slots (`_nv056234rm`/`_nv056239rm`), `0x34(slot)`, and `0x20(1, 0)` (`FB_STOP(1)`).
- `_nv056274rm` (`0xa48de0`, release) emits `0x20(0, 0)` (`FB_STOP(0)`), `0x34(slot)`, and optional display restore writes.
- Unlike #554's `is_headless` rule which strips these records, `gp106_mclk::validate_seq_script` **preserves** display interlock records verbatim and enforces `has_display_interlock` when `require_display_interlock` is set.

## 2. Implemented Framework & Fail-Closed Guards `[I]`

- **Module & Builder Interface (`src/nvidia/src/gpu/gp106_mclk.rs`):**
  - `MclkScriptBuilder` trait accepts scripts only from a builder (T-M7B); zero embedded script bytes.
  - `validate_seq_script` verifies `(word_count << 16) | opcode` framing, `<= 0x700` bytes, `0x16` (`EXIT`, count 2) termination, `<= 0x300` result bytes, and display interlock presence.
  - `submit_seq_via_fbq` stages scripts to `0x206f60` in 64-byte chunks (keeping kernel stack frames `<= 1024 B`), flushes, executes synchronous RPC `00 02 00` via `pmu_fbq::Transport`, and reads result dwords from `0x207660`.
- **Preconditions & Fail-Closed Rules (from #554 `ec074083`, `7f73543d`, `abae3075`):**
  - `BoardPreconditions::verify` requires `ChipId::Gp106`, `pmu_session_up`, valid `fbp_mask` (`0x7`), and `gp106_therm::verify_policy_identity` (`86.06.0E.00.6D`, subsystem `1458:3716`).
  - `MclkController` refuses transitions from `MclkState::Intermediate` or `MclkState::LatchedFailure`, pre-validates `WriteIf` and `Seq` before any hardware write, and latches `LatchedFailure` on any post-mutation error.
  - `training_status_ok` rejects `u32::MAX` and PRI-error words (`0xbad.....`) before checking `TRAINING_STATUS_MASK` (`0x0f`).
  - `teardown_and_restore` never replays a down script from `Intermediate`/`LatchedFailure` and requires both `mclk_reads_p8()` and `training_clean()` before allowing core/voltage restore.
- **Module Gate:** `gp106_mclk` in `kernel-open/nvidia/gpu_owner.c` (default `0`), `gp106_mclk_admitted` in `src/nvidia/src/gpu/gp10x_pmu_admission.rs`, wired in `src/nvidia/kernel/adapter_start.rs` (notes `0x4c47_0240`/`0x4c47_0245`; does not submit any script until T-M7B builder is integrated).

## 3. Verification & Open Items

- **Offline unit tests (`src/nvidia/src/gpu/gp106_mclk_tests.rs`):** synthetic scripts, mock `pmu_fbq::Io` + `channel::NoEngine`, `01 02` vs `00 02` RPC test, display interlock preservation, PRI-error training rejection, VBIOS identity checks, and fail-closed rollback/latch tests.
- **Kernel build & gate:** `make modules` + `python3 tools/check_kernel_module.py`.
- **Open:** T-M7B script builder integration (`MclkScriptBuilder` implementation) and live VFIO guest qualification (not run here).
