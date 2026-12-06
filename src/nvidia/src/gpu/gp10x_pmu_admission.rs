//! Which Pascal chips run NVIDIA's signed PMU, and with which firmware.
//!
//! NVIDIA 580.178.04 binds the same PMU, SEC2, ACR, LSFM, Falcon, Therm,
//! OBJVOLT, Fan and Lpwr HAL bodies and properties for chip HAL 0x20 (GP106)
//! and 0x21 (GP107), the same PMU LS getter `_nv052098rm` (bundle 0x1143768),
//! PMU signature getter `_nv052124rm` (0x114b120), SEC2 LS getter
//! `_nv055720rm` (0x11404c8), HS ACR getter `_nv016888rm` (0x1143150) and DPU
//! LS getter `_nv023245rm` (0x1146300, at each chip's Pascal display IP). Only
//! the NVDEC LS getters differ: OBJBSP +0x288/+0x2c8/+0x2e8 are `_nv018327rm`,
//! `_nv018301rm`, `_nv018350rm` on GP106 and `_nv018328rm`, `_nv018302rm`,
//! `_nv018351rm` on GP107 (`tools/gp106/pmu_hal_diff.py`,
//! `reports/gp106/m4-pmu-rea.md`).
//!
//! GP106 is admitted to the PMU session only: boot, command queue, ACR
//! bootstrap of SEC2/FECS/GPCCS through the PMU. Its clock, voltage and VBIOS
//! inputs are not derived, so no mode for GP106 reaches the clock path.
use super::legacy_hal::chip::ChipId;

/// What the signed-PMU bring-up may do on a chip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PmuMode {
    /// No NVIDIA PMU; the Linux SEC2 WPR path is used.
    Disabled,
    /// Boot the PMU, register the WPR, bootstrap SEC2/FECS/GPCCS through it,
    /// detach on teardown. No clock, voltage, VFE or thermal table is sent.
    SessionOnly,
    /// `SessionOnly` plus the GP107 VBIOS clock policy and CUDA boost.
    RuntimeClock,
}

impl PmuMode {
    pub const fn starts_pmu(self) -> bool {
        !matches!(self, Self::Disabled)
    }

    pub const fn controls_clocks(self) -> bool {
        matches!(self, Self::RuntimeClock)
    }
}

/// `gp107_clock`: module parameter `gp107_pmu_runtime_clock_control`.
/// `gp106_pmu`: module parameter `gp106_pmu` (default off).
pub const fn pmu_mode(chip: ChipId, gp107_clock: bool, gp106_pmu: bool) -> PmuMode {
    match chip {
        ChipId::Gp107 if gp107_clock => PmuMode::RuntimeClock,
        ChipId::Gp106 if gp106_pmu => PmuMode::SessionOnly,
        _ => PmuMode::Disabled,
    }
}

/// Refusal reasons emitted when `gp106_boost=1` without its prerequisites.
pub const GP106_BOOST_ERR_NO_PMU: u32 = 1;
pub const GP106_BOOST_ERR_NO_PROM: u32 = 2;
pub const GP106_BOOST_ERR_NO_PMU_OR_PROM: u32 = 3;

/// Whether the M6-core GP106 boost slice is admitted. Requires `gp106_boost=1`,
/// `gp106_pmu=1`, and `gp106_vbios_prom=1` on `ChipId::Gp106`.
pub const fn gp106_boost_admitted(
    chip: ChipId,
    gp106_pmu: bool,
    gp106_vbios_prom: bool,
    gp106_boost: bool,
) -> Result<bool, u32> {
    if !matches!(chip, ChipId::Gp106) || !gp106_boost {
        return Ok(false);
    }
    match (gp106_pmu, gp106_vbios_prom) {
        (true, true) => Ok(true),
        (false, true) => Err(GP106_BOOST_ERR_NO_PMU),
        (true, false) => Err(GP106_BOOST_ERR_NO_PROM),
        (false, false) => Err(GP106_BOOST_ERR_NO_PMU_OR_PROM),
    }
}

/// Whether M5C monitor-only GP106 board-power telemetry is admitted. Requires
/// `gp106_pmu_power=1`, `gp106_pmu=1`, and `gp106_vbios_prom=1` on `ChipId::Gp106`.
pub const fn gp106_power_admitted(
    chip: ChipId,
    gp106_pmu: bool,
    gp106_vbios_prom: bool,
    gp106_pmu_power: bool,
) -> Result<bool, u32> {
    gp106_boost_admitted(chip, gp106_pmu, gp106_vbios_prom, gp106_pmu_power)
}

/// Whether the M7C GP106 MCLK execution framework is admitted. Requires
/// `gp106_mclk=1`, `gp106_pmu=1`, and `gp106_vbios_prom=1` on `ChipId::Gp106`.
pub const fn gp106_mclk_admitted(
    chip: ChipId,
    gp106_pmu: bool,
    gp106_vbios_prom: bool,
    gp106_mclk: bool,
) -> Result<bool, u32> {
    gp106_boost_admitted(chip, gp106_pmu, gp106_vbios_prom, gp106_mclk)
}

/// Runtime start may be retried only after the previous cycle was restored.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PmuRunError {
    Fallback(i32),
    /// A failed power stage must not be retried in another optional session.
    PowerFallback(i32),
    Fatal(i32),
}

impl PmuRunError {
    pub const fn after_start_failure(error: i32, power: bool, restored: Result<(), i32>) -> Self {
        match restored {
            Err(cleanup) => Self::Fatal(cleanup),
            Ok(()) if power => Self::PowerFallback(error),
            Ok(()) => Self::Fallback(error),
        }
    }
}

impl From<i32> for PmuRunError {
    fn from(error: i32) -> Self {
        Self::Fatal(error)
    }
}

#[cfg(test)]
#[test]
fn gp106_power_retry_requires_verified_restore() {
    assert_eq!(
        PmuRunError::after_start_failure(-5, true, Ok(())),
        PmuRunError::PowerFallback(-5)
    );
    assert_eq!(
        PmuRunError::after_start_failure(-5, true, Err(-110)),
        PmuRunError::Fatal(-110)
    );
    assert_eq!(
        PmuRunError::after_start_failure(-5, false, Ok(())),
        PmuRunError::Fallback(-5)
    );
}

/// NVIDIA firmware packs and the chip-specific NVDEC LS records in them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PmuFirmwareSet {
    /// NUL-terminated `request_firmware` name of the LS pack (12 records).
    pub pmu_pack: &'static [u8],
    /// NUL-terminated name of the pack holding the six HS ACR load records.
    pub acr_pack: &'static [u8],
    pub nvdec_image: u32,
    pub nvdec_segments: u32,
    pub nvdec_signature: u32,
}

pub const PMU_LAYOUT: u32 = 0x114f680;
pub const PMU_IMAGE: u32 = 0x114f698;
pub const PMU_SIGNATURE: u32 = 0x114b120;
pub const SEC2_LAYOUT: u32 = 0x1153b08;
pub const SEC2_IMAGE: u32 = 0x1153af0;
pub const SEC2_SIGNATURE: u32 = 0x1153b20;
pub const DPU_LAYOUT: u32 = 0x114c290;
pub const DPU_IMAGE: u32 = 0x114c278;
pub const DPU_SIGNATURE: u32 = 0x1147a60;
/// Records in either LS pack: PMU, SEC2, DPU and NVDEC, three each.
pub const PMU_PACK_RECORDS: usize = 12;

const GP107: PmuFirmwareSet = PmuFirmwareSet {
    pmu_pack: b"nvidia-rs/580.178.04/gp107-pmu.fw\0",
    acr_pack: b"nvidia-rs/580.178.04/gp107-acr.fw\0",
    nvdec_image: 0x11471c0,
    nvdec_segments: 0x1147190,
    nvdec_signature: 0x11475f8,
};

const GP106: PmuFirmwareSet = PmuFirmwareSet {
    pmu_pack: b"nvidia-rs/580.178.04/gp106-pmu.fw\0",
    // The 14-record GP106 ACR pack contains the same six HS ACR load records.
    acr_pack: b"nvidia-rs/580.178.04/gp106-acr.fw\0",
    nvdec_image: 0x1147160,
    nvdec_segments: 0x1147130,
    nvdec_signature: 0x11475e0,
};

pub const fn firmware(chip: ChipId) -> Option<PmuFirmwareSet> {
    match chip {
        ChipId::Gp107 => Some(GP107),
        ChipId::Gp106 => Some(GP106),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [ChipId; 11] = [
        ChipId::Gm107,
        ChipId::Gm108,
        ChipId::Gm200,
        ChipId::Gm204,
        ChipId::Gm206,
        ChipId::Gp100,
        ChipId::Gp102,
        ChipId::Gp104,
        ChipId::Gp106,
        ChipId::Gp107,
        ChipId::Gp108,
    ];

    #[test]
    fn gp106_never_reaches_clock_control() {
        for gp107_clock in [false, true] {
            for gp106_pmu in [false, true] {
                let mode = pmu_mode(ChipId::Gp106, gp107_clock, gp106_pmu);
                assert!(!mode.controls_clocks());
                assert_eq!(mode.starts_pmu(), gp106_pmu);
            }
        }
    }

    #[test]
    fn gp106_pmu_defaults_off() {
        // gp107_pmu_runtime_clock_control defaults on, gp106_pmu off.
        assert_eq!(pmu_mode(ChipId::Gp106, true, false), PmuMode::Disabled);
        assert_eq!(pmu_mode(ChipId::Gp106, true, true), PmuMode::SessionOnly);
    }

    #[test]
    fn gp107_mode_is_unchanged() {
        for gp106_pmu in [false, true] {
            assert_eq!(
                pmu_mode(ChipId::Gp107, true, gp106_pmu),
                PmuMode::RuntimeClock
            );
            assert_eq!(pmu_mode(ChipId::Gp107, false, gp106_pmu), PmuMode::Disabled);
        }
    }

    #[test]
    fn other_chips_stay_off() {
        for chip in ALL {
            if matches!(chip, ChipId::Gp106 | ChipId::Gp107) {
                continue;
            }
            assert_eq!(pmu_mode(chip, true, true), PmuMode::Disabled);
            assert_eq!(firmware(chip), None);
        }
    }

    #[test]
    fn firmware_names_are_nul_terminated_and_chip_specific() {
        let gp106 = firmware(ChipId::Gp106).unwrap();
        let gp107 = firmware(ChipId::Gp107).unwrap();
        for set in [gp106, gp107] {
            for name in [set.pmu_pack, set.acr_pack] {
                assert_eq!(name.last(), Some(&0));
                assert_eq!(name.iter().filter(|byte| **byte == 0).count(), 1);
            }
        }
        assert_eq!(gp106.pmu_pack, b"nvidia-rs/580.178.04/gp106-pmu.fw\0");
        assert_eq!(gp106.acr_pack, b"nvidia-rs/580.178.04/gp106-acr.fw\0");
        assert_eq!(gp107.pmu_pack, b"nvidia-rs/580.178.04/gp107-pmu.fw\0");
        // The original's OBJBSP getters select different NVDEC LS records.
        assert_eq!(
            (
                gp106.nvdec_image,
                gp106.nvdec_segments,
                gp106.nvdec_signature
            ),
            (0x1147160, 0x1147130, 0x11475e0)
        );
        assert_eq!(
            (
                gp107.nvdec_image,
                gp107.nvdec_segments,
                gp107.nvdec_signature
            ),
            (0x11471c0, 0x1147190, 0x11475f8)
        );
    }

    #[test]
    fn gp106_boost_requires_pmu_and_prom() {
        assert_eq!(
            gp106_boost_admitted(ChipId::Gp106, true, true, false),
            Ok(false)
        );
        assert_eq!(
            gp106_boost_admitted(ChipId::Gp106, true, true, true),
            Ok(true)
        );
        assert_eq!(
            gp106_boost_admitted(ChipId::Gp106, false, true, true),
            Err(GP106_BOOST_ERR_NO_PMU)
        );
        assert_eq!(
            gp106_boost_admitted(ChipId::Gp106, true, false, true),
            Err(GP106_BOOST_ERR_NO_PROM)
        );
        assert_eq!(
            gp106_power_admitted(ChipId::Gp106, true, true, false),
            Ok(false)
        );
        assert_eq!(
            gp106_power_admitted(ChipId::Gp106, true, true, true),
            Ok(true)
        );
        assert_eq!(
            gp106_power_admitted(ChipId::Gp106, false, true, true),
            Err(GP106_BOOST_ERR_NO_PMU)
        );
        assert_eq!(
            gp106_boost_admitted(ChipId::Gp106, false, false, true),
            Err(GP106_BOOST_ERR_NO_PMU_OR_PROM)
        );
        for chip in ALL {
            if !matches!(chip, ChipId::Gp106) {
                assert_eq!(gp106_boost_admitted(chip, true, true, true), Ok(false));
            }
        }
    }

    #[test]
    fn gp106_mclk_requires_pmu_and_prom() {
        assert_eq!(
            gp106_mclk_admitted(ChipId::Gp106, true, true, false),
            Ok(false)
        );
        assert_eq!(
            gp106_mclk_admitted(ChipId::Gp106, true, true, true),
            Ok(true)
        );
        assert_eq!(
            gp106_mclk_admitted(ChipId::Gp106, false, true, true),
            Err(GP106_BOOST_ERR_NO_PMU)
        );
        assert_eq!(
            gp106_mclk_admitted(ChipId::Gp106, true, false, true),
            Err(GP106_BOOST_ERR_NO_PROM)
        );
        assert_eq!(
            gp106_mclk_admitted(ChipId::Gp106, false, false, true),
            Err(GP106_BOOST_ERR_NO_PMU_OR_PROM)
        );
        for chip in ALL {
            if !matches!(chip, ChipId::Gp106) {
                assert_eq!(gp106_mclk_admitted(chip, true, true, true), Ok(false));
            }
        }
    }
}
