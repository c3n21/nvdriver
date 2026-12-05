# GP106 M2e: `rmmod: Module nvidia_rs is in use` After CUDA & PR #513 Review

Tags: `[O]` observed in VFIO guest logs (`dmesg.txt`, `rmmod.txt`), `[A]` static code/audit analysis.

(Item 1, `0x20801702`, is closed separately in [m2e-0x20801702.md](m2e-0x20801702.md).)

## 1. PR #513 Review & Rejection

- `[A]` PR #513 (`3c7bcf88b85a`, `fix(gpu_owner): balance get_task_struct with put_task_struct after kthread_stop`) in `/home/zhifan/Downloads/github/nvdriver` adds `put_task_struct(task)` after `kthread_stop(task)` in `nv_rs_gpu_owner_runtime_start` and `nv_rs_gpu_owner_runtime_stop` in `kernel-open/nvidia/gpu_owner.c`.
- **Rejected (0 lines ported):**
  1. `kernel-open/nvidia/gpu_owner.c` in the current `gp106/dev` tree has been refactored and no longer calls `kthread_stop(task)` anywhere (`nv_rs_gpu_owner_runtime_start` uses `kthread_create` + `wake_up_process` + `wait_for_completion`, and `stop_runtime_locked` uses `request_runtime_stop` + `wait_for_completion_timeout`).
  2. The only `get_task_struct(task)` in `gpu_owner.c` is in `report_runtime_stop_timeout` (line 952), which is already balanced by `put_task_struct(task)` (line 956).
  3. `put_task_struct` balances `task_struct` reference counts, not `THIS_MODULE` reference counts (`module_refcount(THIS_MODULE)`), so it cannot resolve `rmmod: ERROR: Module nvidia_rs is in use`.

## 2. Observed Cause of `rmmod: Module nvidia_rs is in use` on GP106

- `[O]` Across all GP106 VFIO runs (`20261204-220917-rust-m1t1`, `20261204-221234-rust-base545`, `20261205-173847-rust-m2d`), `dmesg.txt` during `echo 0000:01:00.0 >/sys/bus/pci/drivers/nvidia_rs/unbind` ends with:
  ```text
  bringup note 4c47003f 00000001
  bringup note 4c4701bf fffffffb
  bringup note 4c470035 00000000
  nvidia_rs: GP107 retirement failed, reboot required before reuse or unload
  ```
  followed by `rmmod.txt`: `rmmod: ERROR: Module nvidia_rs is in use`.
- `[A]` Trace from `unbind` (`kernel-open/nvidia/pci_driver.c` `nv_rs_remove`):
  1. `nv_rs_rmapi_node_gpu_remove` -> `nv_rs_gpu_owner_runtime_stop_for_remove` wakes `runtime_kthread_fn` (`gpu_owner.c`), which exits `park_legacy_runtime` and runs `ActiveAcrCycle::stop` (`src/nvidia/kernel/gp107_firmware.rs:2815-2818`).
  2. `wpr_bounds(aperture.guard)? != before` after `unload_protection` logs `0x4c47_003f = 1` and returns `Err(-5)` (`-EIO`).
  3. `gp107_firmware.rs:2350-2353` logs `0x4c47_01bf = -5` (`0xfffffffb`) and calls `reservation.retain(allocation)`, intentionally retaining a permanent `GpuLease` (`src/nvidia/kernel/gpu.rs:502`, which holds `nv_rs_gpu_module_get()` -> `try_module_get(THIS_MODULE)`).
  4. `adapter_start.rs:2561` logs `0x4c47_0035 = 0` (`!retained`), and `gpu_owner.c:1409,1434-1442` sets `quarantined = true` and logs `"GP107 retirement failed, reboot required before reuse or unload"`.
- Because `reservation.retain(allocation)` keeps `THIS_MODULE` pinned (`module_refcount >= 1`), `rmmod nvidia_rs` refuses to unload with `Module nvidia_rs is in use`.
- `src/nvidia/kernel/gp107_firmware.rs` is owned by another worker and is excluded from edits in this task, so the WPR-bounds mismatch on ACR unload is left for that owner.

## 3. Audit of Other `THIS_MODULE` Refcount Paths

- `[A]` Audited all remaining `try_module_get` / `__module_get` / `nv_rs_gpu_module_get` / `get_file` / `fops->owner` paths in `kernel-open/nvidia/` and `src/nvidia/kernel/`:
  - `rmapi_node.c`: `context->control` (`fget` in `nv_rs_rmapi_register`) and `context->userd_control` (`get_file` in `nv_rs_rmapi_os_map_pascal_userd`, where `source->gpu == -1` and `target->f_op == &nv_rs_rmapi_gpu_operations` prevents self-cycles) are both released via `fput` in `nv_rs_rmapi_release`.
  - `uvm_node.c`: `nv_rs_uvm_fops.owner = THIS_MODULE`; `nv_rs_uvm_release` frees `handle->state` with no retained `struct file *`.
  - `irq_adapter.c` and `src/nvidia/kernel/thread_state.rs`: balanced `try_module_get`/`module_put` and `nv_rs_gpu_module_get`/`put`; neither is used on the GP106 path.
  - `file_cleanup.h`: used only by `diagnostic.c`; `__module_get` is balanced by `module_put` on worker completion.
