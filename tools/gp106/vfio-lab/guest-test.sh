# Runs inside the disposable guest as root (systemd oneshot). Every step has its own timeout and
# writes to /results as it goes, so a hang or panic still leaves the earlier evidence on the host.
set -u
R=/results
log() { echo "LAB $*" | tee -a "$R/lab.log"; }
run() { # run <name> <timeout_s> <cmd...>
    local name=$1 t=$2; shift 2
    timeout "$t" "$@" >"$R/$name.txt" 2>&1
    local rc=$?
    log "step $name rc=$rc"
    return $rc
}

capture() { # ioctl transcripts for tools/ioctl_capture/replay_diff.py
    for w in smi_L smi cuda_basic; do
        case $w in
        smi_L) set -- nvidia-smi -L ;;
        smi) set -- nvidia-smi ;;
        cuda_basic) set -- python3 "$NV_CAPTURE_CUDA" ;;
        esac
        rm -f "$R/cap-$w.jsonl"
        NV_CAPTURE_OUT="$R/cap-$w.jsonl" LD_PRELOAD="$NV_CAPTURE_SO" timeout 120 "$@" >"$R/cap-$w.out" 2>&1
        log "capture $w rc=$? lines=$(wc -l <"$R/cap-$w.jsonl" 2>/dev/null)"
    done
}

log "start arm=$LAB_ARM kernel=$(uname -r)"
BDF=$(lspci -D -d 10de:1c03 | cut -d' ' -f1 | head -n1)
[ -n "$BDF" ] || { log "no GP106 visible in guest"; exit 1; }
log "gpu $BDF"
run lspci 20 lspci -nnvvv -s "$BDF"

# VBIOS image as the option ROM BAR presents it, before any driver touches the GPU.
S=/sys/bus/pci/devices/$BDF
if echo 1 >"$S/rom" 2>/dev/null; then
    timeout 20 cat "$S/rom" >"$R/vbios.rom" 2>"$R/vbios.err"; log "step vbios rc=$? bytes=$(stat -c %s "$R/vbios.rom" 2>/dev/null)"
    echo 0 >"$S/rom"
else
    log "step vbios rc=rom-enable-failed"
fi

case "$LAB_ARM" in
stock)
    export LD_LIBRARY_PATH="$NV_LIB"
    run modprobe 60 modprobe nvidia NVreg_EnableGpuFirmware=0 || { dmesg >"$R/dmesg.txt"; exit 1; }
    run modprobe_uvm 60 modprobe nvidia-uvm
    nvidia-modprobe -c 0 -u >/dev/null 2>&1
    run smi_q 60 nvidia-smi -q
    capture
    run smi_clocks 60 nvidia-smi -q -d CLOCK,PERFORMANCE,POWER,TEMPERATURE,SUPPORTED_CLOCKS
    run baseline 300 gp106_baseline 20
    run lspci_after 20 lspci -nnvvv -s "$BDF"
    run smi_after 60 nvidia-smi -q -d CLOCK,PERFORMANCE,POWER,TEMPERATURE
    ;;
trace)
    # Stock 580.178.04 under mmiotrace (approved 2026-12-05). Covers: module load + PMU boot,
    # nvidia-smi (PMGR power-monitor start + 0x2080a613), and a short CUDA load that makes stock
    # switch memory P8 -> P0 (SEQ scripts). Guest-only; mmiotrace takes the other CPUs offline.
    export LD_LIBRARY_PATH="$NV_LIB"
    T=/sys/kernel/tracing
    [ -d "$T" ] || mount -t tracefs nodev "$T"
    echo 131072 >"$T/buffer_size_kb"
    echo mmiotrace >"$T/current_tracer"
    cat "$T/trace_pipe" >"$R/mmiotrace.txt" &
    TP=$!
    log "mmiotrace on (tracer=$(cat $T/current_tracer))"
    # LAB_MODPARAMS="phases=modeset" traces only module load and the display bring-up.
    PHASES=all
    case " $(cat "$R/modparams" 2>/dev/null) " in *" phases=modeset "*) PHASES=modeset ;; esac
    log "trace phases=$PHASES"
    echo "MARK modprobe" >"$T/trace_marker"
    run modprobe 120 modprobe nvidia NVreg_EnableGpuFirmware=0 || { dmesg >"$R/dmesg.txt"; }
    run modprobe_uvm 60 modprobe nvidia-uvm
    nvidia-modprobe -c 0 -u >/dev/null 2>&1
    if [ "$PHASES" = all ]; then
    echo "MARK smi_q" >"$T/trace_marker"
    run smi_q 180 nvidia-smi -q
    echo "MARK smi_power" >"$T/trace_marker"
    run smi_power 120 nvidia-smi -q -d POWER,CLOCK,PERFORMANCE
    echo "MARK cuda" >"$T/trace_marker"
    run baseline 600 gp106_baseline 2
    echo "MARK smi_after" >"$T/trace_marker"
    run smi_after 120 nvidia-smi -q -d POWER,CLOCK,PERFORMANCE
    fi
    lsmod | grep -E '^nvidia' >"$R/lsmod-before-modeset.txt"
    # Display (M9): a DP monitor is attached (2026-12-05). nvidia-drm with fbdev makes stock run
    # the EVO core/head/SOR bring-up, DP AUX (DPCD/EDID) and link training on this board.
    echo "MARK modeset" >"$T/trace_marker"
    run modprobe_modeset 120 modprobe nvidia-modeset
    run modprobe_drm 120 modprobe nvidia-drm modeset=1 fbdev=1
    sleep 15
    echo "MARK modeset_settled" >"$T/trace_marker"
    for c in /sys/class/drm/card*-*; do
        [ -e "$c/status" ] || continue
        echo "$(basename "$c") status=$(cat "$c/status") enabled=$(cat "$c/enabled" 2>/dev/null) modes=$(head -n3 "$c/modes" 2>/dev/null | tr '\n' ' ')"
        # sysfs reports edid as size 0; copy and keep only non-empty results.
        cat "$c/edid" >"$R/edid-$(basename "$c").bin" 2>/dev/null
        [ -s "$R/edid-$(basename "$c").bin" ] || rm -f "$R/edid-$(basename "$c").bin"
    done >"$R/drm-connectors.txt" 2>&1
    log "drm connectors: $(grep -c 'status=connected' "$R/drm-connectors.txt") connected"
    run fbset 10 cat /sys/class/graphics/fb0/virtual_size /sys/class/graphics/fb0/name
    echo "MARK end" >"$T/trace_marker"
    echo nop >"$T/current_tracer"
    sleep 2
    kill "$TP" 2>/dev/null
    cat "$T/per_cpu"/cpu*/stats >"$R/trace-stats.txt" 2>/dev/null
    log "mmiotrace off: $(wc -l <"$R/mmiotrace.txt") lines"
    ;;
rust)
    # Same load and node layout as tools/vm/run_vfio_guest.py --driver rust.
    export LD_LIBRARY_PATH="$NV_LIB"
    sha256sum /nvdriver/nvidia_rs.ko >"$R/module.sha256"
    # NixOS owns firmware_class.path; give the loader one directory with linux-firmware's nvidia/
    # tree and the extracted nvidia-rs/ packs side by side.
    sysfw=$(cat /sys/module/firmware_class/parameters/path)
    mkdir -p /run/labfw && ln -sfn "$sysfw/nvidia" /run/labfw/nvidia
    [ -d /labfw/nvidia-rs ] && ln -sfn /labfw/nvidia-rs /run/labfw/nvidia-rs
    printf '%s' /run/labfw >/sys/module/firmware_class/parameters/path
    { findmnt -t virtiofs; cat /sys/module/firmware_class/parameters/path; ls -lL /run/labfw /run/labfw/nvidia-rs/*; } >"$R/firmware-view.txt" 2>&1
    LAB_MODPARAMS=$(cat "$R/modparams" 2>/dev/null)
    log "modparams: $LAB_MODPARAMS"
    run insmod 180 insmod /nvdriver/nvidia_rs.ko pci_target="$BDF" runtime_engines=1 driver_version=580.178.04 $LAB_MODPARAMS
    rc=$?
    dmesg >"$R/dmesg-after-insmod.txt"
    [ $rc -eq 0 ] || { log "insmod failed"; exit 1; }
    touch /dev/nvidiactl /dev/nvidia-uvm /dev/nvidia0
    mount --bind /dev/nvidia-rs-rmapi-ctl /dev/nvidiactl
    mount --bind /dev/nvidia-rs-uvm /dev/nvidia-uvm
    mount --bind /dev/nvidia-rs-rmapi-gpu0 /dev/nvidia0
    mkdir -p /dev/char && ln -sf ../nvidiactl /dev/char/195:255 && ln -sf ../nvidia0 /dev/char/195:0
    if [ -e /dev/nvidia-rs-modeset ]; then
        touch /dev/nvidia-modeset && mount --bind /dev/nvidia-rs-modeset /dev/nvidia-modeset
    fi
    mkdir -p /tmp/proc_driver/nvidia/gpus/"$BDF"
    printf 'ModifyDeviceFiles: 0\nDeviceFileUID: 0\nDeviceFileGID: 0\nDeviceFileMode: 438\n' >/tmp/proc_driver/nvidia/params
    mount --bind /tmp/proc_driver /proc/driver
    mkdir -p /tmp/sys_module/nvidia /tmp/sys_module/nvidia_uvm
    echo live >/tmp/sys_module/nvidia/initstate
    echo live >/tmp/sys_module/nvidia_uvm/initstate
    mount --bind /tmp/sys_module /sys/module
    run smi_q 90 nvidia-smi -q
    capture
    run baseline 300 gp106_baseline 20
    run lspci_after 20 lspci -nnvvv -s "$BDF"
    dmesg >"$R/dmesg-after-baseline.txt"
    umount /sys/module /proc/driver 2>/dev/null
    # gp106_vbios_prom=1: the read-only PROM image (taken at first open) and the
    # bring-up notes 0x4c4701e0..0x4c4701eb that describe it and the TSENSE words.
    case " $LAB_MODPARAMS " in *" gp106_vbios_prom=1 "*)
        timeout 20 cat /proc/driver/nvidia/gpus/"$BDF"/vbios >"$R/vbios-prom.rom" 2>"$R/vbios-prom.err"
        log "step vbios-prom rc=$? bytes=$(stat -c %s "$R/vbios-prom.rom" 2>/dev/null) sha256=$(sha256sum "$R/vbios-prom.rom" | cut -c1-16)"
        grep -E 'bringup note 4c4701e[0-9a-b]' "$R/dmesg-after-baseline.txt" >"$R/vbios-prom-notes.txt"
        ;;
    esac
    umount /dev/nvidia0 /dev/nvidia-uvm /dev/nvidiactl /dev/nvidia-modeset 2>/dev/null
    echo "$BDF" >/sys/bus/pci/drivers/nvidia_rs/unbind 2>/dev/null
    run rmmod 60 rmmod nvidia_rs
    ;;
*)
    log "unknown arm $LAB_ARM"
    ;;
esac
dmesg >"$R/dmesg.txt"
log "done"
