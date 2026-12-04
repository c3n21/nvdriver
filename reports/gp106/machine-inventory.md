# Target machine inventory (verified 2026-12-04, read-only sysfs/procfs; no device was opened)

| Item | Value | How verified |
|---|---|---|
| GPU | GP106 GeForce GTX 1060 6GB, 10de:1c03 rev a1, subsystem 1458:3716 (Gigabyte) | `lspci -nnk`, sysfs |
| Audio function | 10de:10f1, 01:00.1 | `lspci` |
| Driver binding | both functions on `vfio-pci` (kernel cmdline `vfio-pci.ids=10de:1c03,10de:10f1`) | `lspci -k`, `/proc/cmdline` |
| IOMMU | `intel_iommu=on iommu=pt`; group 2 = {00:01.0 root port, 01:00.0, 01:00.1} | sysfs |
| PCIe link | current 8.0 GT/s x16, max 8.0 GT/s x16 | sysfs (state while in vfio-pci/D3hot) |
| boot_vga | 0 (desktop on Intel HD 530 / i915) | sysfs |
| CPU / board | i7-6700; ASRock H170 Performance, BIOS P7.10 | `/proc/cpuinfo`, DMI |
| RAM | 15 GiB | `free` |
| OS | NixOS 26.11.20261121.2786a2a, nixpkgs rev 2786a2a72088ecf32aea5b3ec52099e6a7cff78f | `nixos-version --json` |
| Kernel | 7.3.5-zen1 (not 7.3.4-zen2 as previously reported), GCC 16.2.0, `CONFIG_RUST=y`, `CONFIG_X86_KERNEL_IBT=y`, `CONFIG_MODULE_SIG=y` (not FORCE), no MODVERSIONS | `uname`, `/proc/config.gz` |
| Secure Boot | enabled (efivar = 1); lockdown `none` | efivars, securityfs |
| Desktop | niri, Wayland | session env |
| panic_on_oops | 0 | procfs |
| Firmware | linux-firmware `nvidia/gp106/{acr,gr,nvdec,sec2}` present (`.zst`); **no `pmu/`** | `/run/current-system/firmware` |
| NVIDIA userspace in store | 580.196.07 (not 580.178.04) | `/nix/store` |
| VBIOS version | **not re-verified** (the reported 86.06.0e.00.6d still needs confirming; reading the ROM touches the device) | — |

Module signing: with `MODULE_SIG` not enforced and lockdown `none`, an unsigned `nvidia_rs.ko` would load and taint the kernel (`E`). Secure Boot itself is not weakened by that. If enforcement is turned on later, the module has to be signed with an enrolled MOK.

## Build recipe (NixOS)

There is no rustup and no `/lib/modules/$(uname -r)/build`. A flake devshell pinned to the host nixpkgs revision provides these, based on PR #113's flake:

- `linuxPackages_zen.kernel.dev`: evaluates to exactly the booted kernel's `-dev` output, `/nix/store/2gc5rgjis8dnld1nj6s6mvnnvb0fjgf5-linux-zen-7.3.5-dev`. Verified with `nix build`.
- `rust-overlay` `stable."1.100.0".minimal` with rustfmt and clippy, target `x86_64-unknown-none`.
- python3, kmod, elfutils, pahole, gnumake, binutils, and the kernel's own `stdenv.cc` (GCC 16.2.0, same as the kernel).
- `SYSSRC=<dev>/lib/modules/7.3.5-zen1/source`, `SYSOUT=<dev>/lib/modules/7.3.5-zen1/build`, `CARGO=cargo`.

Gate: `nix develop <devshell> -c sh tools/validate_all.sh --offline`. `--offline` skips the `live` step, which would `sudo insmod`.

Open item: put this into the repo as `flake.nix`. PR #113 already proposes a flake with a devShell and a NixOS module. Reuse it, don't fork it.

## Prior lab state on this host (not nvdriver evidence)

- 2026-11-27: stock 580.196.07 loaded and opened the GPU inside a VFIO guest (`insmod_rc=0`, `open_rc=0`). The launcher verdict was "ambiguous", because the VM stop wasn't confirmed, and the mmiotrace check rated the capture "insufficient". There have been several clean boots since.
- Private GP10x firmware or source of non-public origin elsewhere on this host is **excluded** from this project (clean-room rule).
