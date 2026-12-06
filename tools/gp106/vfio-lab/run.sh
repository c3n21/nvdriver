#!/usr/bin/env bash
# One disposable GP106 VFIO guest run with host safety checks before and after.
#   [LAB_MODPARAMS="a=1 b=2"] tools/gp106/vfio-lab/run.sh stock|rust|trace|stress LABEL [KERNEL_OPEN_DIR]
# Stress settings (optional): LAB_STRESS="cycles=3 minutes=5 processes=2"
# Results: $LAB_ROOT/<timestamp>-<arm>-<label>/ (default LAB_ROOT=~/nvdriver-ref/lab-results).
# Refuses to start unless both GPU functions are on vfio-pci, no QEMU is running and no NVIDIA task
# is in D state. Never rebinds, resets or touches the GPU from the host side.
set -euo pipefail
arm=${1:?arm stock|rust|trace|stress}; label=${2:?label}
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../../.." && pwd)
kernel_open=${3:-$repo/kernel-open}
gpu=0000:01:00.0; audio=0000:01:00.1
root=${LAB_ROOT:-$HOME/nvdriver-ref/lab-results}

health() {
    local d drv
    for d in $gpu $audio; do
        drv=$(basename "$(readlink /sys/bus/pci/devices/$d/driver 2>/dev/null)" 2>/dev/null || true)
        [ "$drv" = vfio-pci ] || { echo "refuse: $d driver=$drv (want vfio-pci)"; return 1; }
    done
    if pgrep -f '^[^ ]*qemu-system-x86_64( |$)' >/dev/null; then
        echo "refuse: a QEMU process is running"; return 1
    fi
    if ps -eo stat,comm | grep -E '^D.*(nv_open_q|nvidia|qemu|vfio)'; then
        echo "refuse: NVIDIA/QEMU/VFIO task in D state"; return 1
    fi
}

health
vm=$(nix build "$here#$arm-vm" --no-link --print-out-paths)
res=$root/$(date +%Y%m%d-%H%M%S)-$arm-$label
mkdir -p "$res"
printf '%s\n' "${LAB_MODPARAMS:-}" >"$res/modparams"   # read by the rust and stress guests
if [ "$arm" = stress ]; then
    printf '%s\n' "${LAB_STRESS-cycles=3 minutes=5 processes=2}" >"$res/LAB_STRESS"
fi
{
    echo "arm=$arm label=$label vm=$vm"
    echo "taint_before=$(cat /proc/sys/kernel/tainted)"
    if [[ $arm = rust || $arm = stress ]]; then
        echo "module_sha256=$(sha256sum "$kernel_open/nvidia_rs.ko" | cut -d' ' -f1)"
    fi
    echo "git=$(git -C "$repo" rev-parse --short HEAD)$(git -C "$repo" diff --quiet || echo -dirty)"
} >"$res/host.txt"

rt=${XDG_RUNTIME_DIR:-/run/user/$(id -u)}/g106lab   # virtiofsd socket paths must stay short
rm -rf "$rt"; mkdir -p "$rt"
set +e
( cd "$res" && LAB_RESULTS=$res LAB_NVDRIVER=$kernel_open LAB_FIRMWARE=${LAB_FIRMWARE:-$HOME/nvdriver-ref/firmware} TMPDIR=$rt \
    timeout -k 30 "${LAB_TIMEOUT:-900}" "$vm/bin/run-gp106-lab-vm" >"$res/serial.log" 2>&1 )
rc=$?
set -e
{
    echo "vm_exit=$rc"
    echo "taint_after=$(cat /proc/sys/kernel/tainted)"
    for d in $gpu $audio; do echo "$d driver=$(basename "$(readlink /sys/bus/pci/devices/$d/driver)")"; done
} >>"$res/host.txt"
health >>"$res/host.txt" 2>&1 && echo "host_after=ok" >>"$res/host.txt" || echo "host_after=CHECK" >>"$res/host.txt"
cat "$res/host.txt"; echo "---"; cat "$res/lab.log" 2>/dev/null || true
echo "results: $res"
