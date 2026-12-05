//! Original 580.178.04 OBJBIF PCIe link-speed change, chip-neutral core.
//!
//! Wrapper `_nv017755rm` (OBJBIF +0x468) and HAL body `_nv017105rm` (+0x470)
//! with its children +0x528=`_nv017318rm` and +0x530=`_nv017323rm`. The 580
//! OBJBIF binders `_nv005948rm`/`_nv005949rm` select these same four bodies
//! for chip HAL index 0x20 (GP106) and 0x23 (GV100); of 251 bound OBJBIF slots
//! the two chips differ in 7, none of them on this path ([E] binder emulation,
//! reports/gp106/m3-pcie-rea.md). The register sequence is checked against the
//! original instructions executed in Unicorn (`xp_link_vectors.rs`, generated
//! by tools/gp106/xp_link_oracle.py).
//!
//! The speed is changed by the GPU's own XP block: `NV_XP_PL_LINK_CONFIG_0`
//! (0x8c040) bits 19:18 select the maximum rate, bits 22:20 the width and the
//! low directive field 1 requests the change. Nothing here touches the
//! upstream bridge. The two OBJBIF policy callbacks +0x4a0/+0x4a8 and the
//! configured GPU timer are owner services ([`LinkIo`]); the access validator
//! `_nv031156rm` that precedes the wrapper's first register read belongs to the
//! caller.
use super::registers::RegisterIo;
use core::num::NonZeroU32;
use nv_rs_abi::NvStatus;

/// `NV_XP_PL_LINK_CONFIG_0`.
pub const XP_PL_LINK_CONFIG_0: u32 = 0x0008_c040;
/// BAR0 mirror of PCI configuration offset 0x88 (Link Control/Status),
/// read by the original through GPU+0x210 configuration access.
pub const XVE_LINK_STATUS: u32 = 0x0008_8088;
/// Configuration offset 0x150 mirror; bits 7/8 are the controls saved by
/// +0x528 and restored through the +0x4a0/+0x4a8 policy callbacks.
pub const XVE_PRIV_XV_0: u32 = 0x0008_8150;
/// Saved and ORed with 4 for the duration of the change.
pub const XP_DL_CYA: u32 = 0x0008_b8c0;
/// Written with 3 before training when GPU+0x4de5 is set.
pub const GPU_4DE5_REGISTER: u32 = 0x0013_7450;
/// Executed original timer expiry.
pub const EXPIRED: NvStatus = NvStatus(0x65);
/// A finite safety budget ran out before the owner's clock reported expiry.
/// Deliberately distinct from [`EXPIRED`].
pub const POLL_BUDGET_EXHAUSTED: NvStatus = NvStatus(0x40);
/// Status of an executed change that did not reach the requested speed.
pub const NOT_REACHED: NvStatus = NvStatus(0xffff);

/// Owner services of the original link-speed path.
pub trait LinkIo: RegisterIo {
    /// Start the configured GPU timer (`_nv059509rm(GPU+0x1e08, t, 0, 0)`)
    /// and return a finite safety cap on the polls it may cover.
    fn begin_link_timeout(&mut self) -> Result<NonZeroU32, NvStatus>;
    /// `_nv059505rm`; `Ok(EXPIRED)` is executed expiry, `Err` a backend fault.
    fn check_link_timeout(&mut self, source_line: u32) -> Result<NvStatus, NvStatus>;
    /// OBJBIF +0x4a0 (`_nv017290rm`) with the requested enable.
    fn control_80(&mut self, enabled: bool) -> Result<(), NvStatus>;
    /// OBJBIF +0x4a8 (`_nv017297rm`) with the requested enable.
    fn control_100(&mut self, enabled: bool) -> Result<(), NvStatus>;
}

/// OBJBIF/GPU fields read or published by this path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkState {
    /// OBJBIF+0x954: 5 GT/s allowed (published by the +0x2b8 power policy).
    pub gen2_allowed: bool,
    /// OBJBIF+0x955: 8 GT/s allowed.
    pub gen3_allowed: bool,
    /// GPU+0x4de5.
    pub gpu_4de5: bool,
    /// OBJBIF+0x9a8: last published speed.
    pub stored_speed: u32,
    /// OBJBIF+0x9ac: failed-change counter (wrapping).
    pub failures: u32,
    /// OBJBIF+0x12c8: configuration 0x150 bit 7 saved by +0x528.
    pub saved_80: bool,
    /// OBJBIF+0x12c9: configuration 0x150 bit 8 saved by +0x528.
    pub saved_100: bool,
}

fn spend(left: &mut u32) -> Result<(), NvStatus> {
    if *left == 0 {
        return Err(POLL_BUDGET_EXHAUSTED);
    }
    *left -= 1;
    Ok(())
}

const fn rate_bits(speed: u32) -> u32 {
    match speed {
        2 => 0x40000,
        3 => 0,
        _ => 0x80000,
    }
}

/// `_nv017755rm` after its access validator returned 0. Requests outside
/// 1..=3 are normalized to 0 (the original logs and continues). Returns 0 iff
/// the speed read back afterwards equals the normalized request, else 0xffff;
/// the status of the +0x470 body itself is ignored, as in the original.
pub fn select_link_mode<L: LinkIo>(
    io: &mut L,
    s: &mut LinkState,
    requested: u32,
) -> Result<NvStatus, NvStatus> {
    let current = (io.read32(XVE_LINK_STATUS)? >> 16) & 15;
    let requested = if (1..=3).contains(&requested) {
        requested
    } else {
        0
    };
    if !(s.stored_speed < current && s.stored_speed != 0) && requested == current {
        s.stored_speed = requested;
        return Ok(NvStatus::OK);
    }
    let _ = train_link(io, s, requested)?;
    let current = (io.read32(XVE_LINK_STATUS)? >> 16) & 15;
    s.stored_speed = current;
    Ok(if current == requested {
        NvStatus::OK
    } else {
        NOT_REACHED
    })
}

/// `_nv017105rm`. Mode 0/out of range, mode 2 without OBJBIF+0x954 and mode 3
/// without +0x955 return 0 without any access. An executed failure restores
/// the speed bits from the observed speed, counts it and returns 0xffff; both
/// outcomes restore 0x8b8c0 and call +0x530. Backend faults (`Err`) stop with
/// the partial state retained; no cleanup is invented after lost access.
pub fn train_link<L: LinkIo>(
    io: &mut L,
    s: &mut LinkState,
    mode: u32,
) -> Result<NvStatus, NvStatus> {
    if !(1..=3).contains(&mode) || (mode == 2 && !s.gen2_allowed) || (mode == 3 && !s.gen3_allowed)
    {
        return Ok(NvStatus::OK);
    }
    // +0x528=_nv017318rm: save configuration 0x150 bits 7/8, force both.
    let controls = io.read32(XVE_PRIV_XV_0)?;
    s.saved_80 = controls & 0x80 != 0;
    s.saved_100 = controls & 0x100 != 0;
    io.control_80(true)?;
    io.control_100(true)?;
    let saved = io.read32(XP_DL_CYA)?;
    io.write32(XP_DL_CYA, saved | 4)?;
    if s.gpu_4de5 {
        io.write32(GPU_4DE5_REGISTER, 3)?;
    }
    let mut budget = io.begin_link_timeout()?.get();
    // Phase 1: timer check precedes each read; expiry still proceeds.
    let initial = loop {
        spend(&mut budget)?;
        let timer = io.check_link_timeout(0x4fc)?;
        let value = io.read32(XP_PL_LINK_CONFIG_0)?;
        if value & 31 == 0 || timer == EXPIRED {
            break value;
        }
    };
    let target = (initial & 0xfff3_ffff) | rate_bits(mode);
    let lanes = (io.read32(XVE_LINK_STATUS)? >> 20) & 0x3f;
    let target = (target & 0xff8f_ffff)
        | match lanes {
            1 => 0x70_0000,
            2 => 0x60_0000,
            4 => 0x50_0000,
            8 => 0x40_0000,
            _ => 0,
        };
    // Phase 2: same timer; write/read until the value sticks or expiry.
    loop {
        spend(&mut budget)?;
        io.write32(XP_PL_LINK_CONFIG_0, target)?;
        let actual = io.read32(XP_PL_LINK_CONFIG_0)?;
        let timer = io.check_link_timeout(0x549)?;
        if actual == target || timer == EXPIRED {
            break;
        }
    }
    // Phase 3: one new timer for up to eleven attempts with a fixed command.
    let mut budget = io.begin_link_timeout()?.get();
    let mut observed = target;
    let mut success = false;
    let trigger = (target & !15) | 1;
    for _ in 0..11 {
        io.write32(XP_PL_LINK_CONFIG_0, trigger)?;
        loop {
            spend(&mut budget)?;
            let timer = io.check_link_timeout(0x55b)?;
            let actual = io.read32(XP_PL_LINK_CONFIG_0)?;
            if (actual != u32::MAX && actual & 31 == 0) || timer == EXPIRED {
                break;
            }
        }
        let config = io.read32(XVE_LINK_STATUS)?;
        observed = if config == u32::MAX {
            config
        } else {
            (config >> 16) & 15
        };
        let timer = io.check_link_timeout(0x57f)?;
        if observed == mode {
            success = true;
            break;
        }
        if timer == EXPIRED {
            break;
        }
    }
    let status = if success {
        NvStatus::OK
    } else {
        let value = io.read32(XP_PL_LINK_CONFIG_0)?;
        io.write32(
            XP_PL_LINK_CONFIG_0,
            (value & 0xfff3_ffff) | rate_bits(observed),
        )?;
        s.failures = s.failures.wrapping_add(1);
        NOT_REACHED
    };
    io.write32(XP_DL_CYA, saved)?;
    // +0x530=_nv017323rm: restore through the policy callbacks.
    io.control_80(s.saved_80)?;
    io.control_100(s.saved_100)?;
    Ok(status)
}

/// Register effect of +0x4a0 (`_nv017290rm`) once its policy has decided
/// `selected` (= enable || policy predicate, skipped entirely by GPU+0x5420).
pub fn apply_control_80<R: RegisterIo>(io: &mut R, selected: bool) -> Result<(), NvStatus> {
    let old = io.read32(XVE_PRIV_XV_0)?;
    io.write32(
        XVE_PRIV_XV_0,
        (old & !0x80) | if selected { 0x80 } else { 0 },
    )
}

/// Register effect of +0x4a8 (`_nv017297rm`): +0x728=`_nv017074rm` updates
/// 0x8b980 bits 23:16 first, then configuration 0x150 bit 8.
pub fn apply_control_100<R: RegisterIo>(io: &mut R, selected: bool) -> Result<(), NvStatus> {
    let old = io.read32(0x8b980)?;
    io.write32(
        0x8b980,
        (old & !0xff_0000) | if selected { 0 } else { 0x2_0000 },
    )?;
    let old = io.read32(XVE_PRIV_XV_0)?;
    io.write32(
        XVE_PRIV_XV_0,
        (old & !0x100) | if selected { 0x100 } else { 0 },
    )
}

/// Read-only part of the OBJBIF +0x2b8 power policy (`_nv017282rm` ->
/// `_nv017281rm`, bound for GP106 and GV100 alike) that decides OBJBIF
/// +0x954/+0x955: straps 0x88610 bits 0/12, FUSE 0x21250 bit 0 (direct
/// provider route) and the XP capability 0x8c1c0 bits 23:20.
///
/// The registry (`RMPcieLinkSpeed`, OBJBIF+0xa34/+0xa38) and the platform,
/// chipset and device-ID vetoes of the original are inputs this helper does
/// not have; they can only clear a mode. The caller must state which of them
/// it assumes absent. Unlike the original, nothing is written.
pub fn read_speed_allowance<R: RegisterIo>(
    io: &mut R,
    fuse_suppressed: bool,
) -> Result<(bool, bool), NvStatus> {
    let straps = io.read32(0x88610)?;
    let mut gen2 = straps & 1 != 0;
    let mut gen3 = straps & (1 << 12) != 0;
    let fuse = if fuse_suppressed {
        0
    } else {
        io.read32(0x21250)? & 1
    };
    if fuse != 0 {
        gen3 = false;
    }
    match (io.read32(0x8c1c0)? >> 20) & 15 {
        0 => {}
        1 => gen3 = false,
        _ => {
            gen2 = false;
            gen3 = false;
        }
    }
    Ok((gen2, gen3))
}

/// 580's configured default GPU timeout on Linux without NVIDIA vGPU and with
/// no compute references (true at StateLoad): `_nv049687rm` stores 0x3d0900
/// with OS_TIMER flags and scale 1 (scale 60 only for GPU+0x90e emulation or
/// GPU+0x4de2 virtual), after `_nv036619rm` -> `os_is_vgx_hyper()` == false.
pub const LINUX_DEFAULT_TIMEOUT_US: u32 = 4_000_000;

/// GPU-object inputs of this path for a GP10x when the PF GPU object is not
/// constructed (the Pascal runtime path). Derivation in
/// reports/gp106/m3-pcie-rea.md §7.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PascalOwnerInputs {
    pub default_timeout_us: u32,
    /// GPU+0x4de4 (suppresses the FUSE 0x21250 read).
    pub gpu_4de4: bool,
    /// GPU+0x4de5 (0x137450 = 3 before training).
    pub gpu_4de5: bool,
}

/// Why [`pascal_owner_inputs`] cannot state 580's values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PascalInputRefusal {
    /// PMC_BOOT_0 read back all ones: the GPU is not reachable.
    NotAttached,
    /// PMC_BOOT_1[17:16] == 1: `_nv031028rm` takes its virtual-function
    /// branch, where GPU+0x4de4/+0x4de5 come from hypervisor data.
    VirtualFunction,
}

/// `_nv031028rm` (GPU construct) sets GPU+0x4de4/+0x4de5 only for
/// virtualization mode 1 (+0x4de5) or 2 (+0x4de4), or on the PMC_BOOT_1
/// [17:16] == 1 branch. The mode is GPU+0x478 = `_nv030703rm` (returns
/// 0xffffffff on every Pascal chip and GV100) then the OS query
/// `_nv049679rm`, which returns 0 on Linux: mode 0, both flags clear.
pub const fn pascal_owner_inputs(
    pmc_boot_0: u32,
    pmc_boot_1: u32,
) -> Result<PascalOwnerInputs, PascalInputRefusal> {
    if pmc_boot_0 == u32::MAX {
        return Err(PascalInputRefusal::NotAttached);
    }
    if (pmc_boot_1 >> 16) & 3 == 1 {
        return Err(PascalInputRefusal::VirtualFunction);
    }
    Ok(PascalOwnerInputs {
        default_timeout_us: LINUX_DEFAULT_TIMEOUT_US,
        gpu_4de4: false,
        gpu_4de5: false,
    })
}

/// `_nv031156rm` (= gpuSanityCheckRegisterAccess) inputs of a GPU that is
/// attached (+0x915), not in full-chip reset (+0x917/+0x918/+0x926), at full
/// power (+0x908 bits 23:8 = standby/hibernate clear), not in GC6 (+0x69e4 0,
/// +0x963 clear) and not resuming (+0x90c). Those are the conditions under
/// which the owner calls this path at load; GPU+0x2c8 is `_nv031157rm`
/// (return 0) for every Pascal chip. With these inputs the validator returns
/// 0 without its OS PCI lookup. The caller must hold the GPU and have
/// observed it reachable ([`pascal_owner_inputs`]).
pub const fn pascal_access_inputs(
    pci: crate::gpu::gv100::load::access::PciAddress,
) -> crate::gpu::gv100::load::access::AccessInputs {
    crate::gpu::gv100::load::access::AccessInputs {
        gpu_908: 0,
        gpu_90c: false,
        gpu_915: true,
        gpu_917: false,
        gpu_918: 0,
        gpu_926: false,
        gpu_949: false,
        gpu_963: false,
        gpu_69e4: 0,
        peer_2430_100: false,
        pci,
    }
}

/// The mode OBJBIF StateLoad (`_nv017632rm`) requests when Perf PCIe gen
/// switching does not own the link: 4 if OBJBIF+0x956, else 3/2/1 from
/// +0x955/+0x954.
pub const fn state_load_mode(bif_956: bool, gen2_allowed: bool, gen3_allowed: bool) -> u32 {
    if bif_956 {
        4
    } else if gen3_allowed {
        3
    } else if gen2_allowed {
        2
    } else {
        1
    }
}

#[cfg(test)]
#[path = "xp_link_tests.rs"]
mod tests;
