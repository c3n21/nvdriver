//! GP106 (chip HAL 0x20) GPU temperature as 580.178.04 computes it. Read-only.
//!
//! The `NV2080_CTRL_CMD_THERMAL_SYSTEM_EXECUTE_V2` sensor reading (opcode
//! 0x1500, `_nv059402rm`) goes through `_nv059407rm` to the THERM channel that
//! the VBIOS thermal channel table names for the channel type
//! (`_nv059422rm`), then through the channel's device object:
//!
//! - `_nv016168rm` (device channel, vtable +0x50): device reading, then scale,
//!   offset and clamp from the channel object;
//! - `_nv016221rm`/`_nv016222rm` (GPU device, vtable +0x50) ->
//!   `_nv059099rm` -> Therm+0x1b0 = `_nv059302rm` on chip HAL 0x20: one read of
//!   `0x20460 + 4 * provider`, retried while the sensor is not ready.
//!
//! No register is written anywhere in this path.
use super::thermal_power::NvTemp;
use nv_rs_abi::NvStatus;

/// `NV_THERM` TSENSE provider register base read by `_nv059302rm`.
pub const TSENSE_BASE: u32 = 0x0002_0460;
/// Therm+0x260 on chip HAL 0x20 is `_nv058971rm`: four GPU providers.
pub const PROVIDERS: u8 = 4;
/// 580's `NV2080_CTRL_THERMAL` channel type 0, the one the first GPU provider
/// of opcode 0x1500 maps to (`_nv059402rm` -> `_nv059407rm` edx 1 ->
/// `_nv059422rm(.., 0)`).
pub const GPU_CHANNEL_TYPE: usize = 0;

const INVALID_ARGUMENT: NvStatus = NvStatus(0x1f);
const INVALID_STATE: NvStatus = NvStatus(0x40);

/// `_nv059302rm` bound check and register: `provider < _nv058971rm()`, else
/// NV_ERR_INVALID_ARGUMENT before any read.
pub const fn sensor_register(provider: u8) -> Result<u32, NvStatus> {
    if provider >= PROVIDERS {
        return Err(INVALID_ARGUMENT);
    }
    Ok(TSENSE_BASE + 4 * provider as u32)
}

/// `_nv059302rm` decode: bits 30:29 zero is NV_ERR_INVALID_STATE (sensor not
/// ready; `_nv059099rm` retries it against its timeout); value 2 only logs.
/// Bits 16:3 are a signed 9.5 temperature, returned as 24.8 (`NvTemp`).
pub const fn decode_sensor(raw: u32) -> Result<NvTemp, NvStatus> {
    if (raw >> 29) & 3 == 0 {
        return Err(INVALID_STATE);
    }
    Ok(NvTemp::from_tsense_raw(raw))
}

/// Therm+0x1b8 `_nv059294rm`: physical range of a GPU provider, 24.8.
pub const fn provider_range(provider: u8) -> Result<(NvTemp, NvTemp), NvStatus> {
    match provider {
        0 => Ok((NvTemp(-0x2800), NvTemp(0x8700))),
        1..=3 => Ok((NvTemp(-0x1_0000), NvTemp(0xfff8))),
        _ => Err(INVALID_ARGUMENT),
    }
}

/// Channel parameters of `_nv016168rm`: object +0x26 (signed 8.8 scale),
/// +0x28 (signed offset, 24.8 units), +0x34/+0x38 (clamp, 24.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Channel {
    pub scale: i16,
    pub offset: i16,
    pub min: NvTemp,
    pub max: NvTemp,
}

impl Channel {
    /// A device channel of the version 0x10, five-byte VBIOS channel table:
    /// scale 1.0 and offset 0, clamped to the provider's range (the same
    /// values the GP107 PMU group serializer writes and stock 580 matched).
    pub const fn device_default(provider: u8) -> Result<Self, NvStatus> {
        match provider_range(provider) {
            Ok((min, max)) => Ok(Self {
                scale: 0x100,
                offset: 0,
                min,
                max,
            }),
            Err(status) => Err(status),
        }
    }

    /// `_nv016168rm` after a successful device read: `t = scale * reading`,
    /// `t >> 8` rounded away from zero when bit 7 of `t` is set, plus the
    /// offset, then `max(min)` and `min(max)` in that order.
    pub const fn apply(self, reading: NvTemp) -> NvTemp {
        let t = (self.scale as i32).wrapping_mul(reading.0);
        let mut value = t >> 8;
        if t & 0x80 != 0 {
            value = if t < 0 { value - 1 } else { value + 1 };
        }
        let mut value = value.wrapping_add(self.offset as i32);
        if self.min.0 >= value {
            value = self.min.0;
        }
        if self.max.0 <= value {
            value = self.max.0;
        }
        NvTemp(value)
    }
}

/// `_nv059407rm` result for opcode 0x1500: the 24.8 channel value shifted
/// right by 8 with its sign kept (whole degrees Celsius).
pub const fn system_reading_celsius(value: NvTemp) -> i32 {
    value.0 >> 8
}

/// One sample of a version-0x10 GPU device channel on GP106: register word of
/// [`sensor_register`] in, whole degrees out. `Err(0x40)` is "not ready yet";
/// 580 polls again until its timeout, a periodic caller samples again later.
pub const fn gpu_channel_celsius(provider: u8, raw: u32) -> Result<i32, NvStatus> {
    let channel = match Channel::device_default(provider) {
        Ok(channel) => channel,
        Err(status) => return Err(status),
    };
    match decode_sensor(raw) {
        Ok(reading) => Ok(system_reading_celsius(channel.apply(reading))),
        Err(status) => Err(status),
    }
}

/// GP106 VBIOS `P+0x50` thermal policy `[2]` thresholds (`m6a-clock-rea.md` §5):
/// target/rated 83 °C (`0x0a60 / 32`), min 60 °C (`0x0780 / 32`), max 92 °C (`0x0b80 / 32`).
pub const VBIOS_TARGET_C: i32 = 83;
pub const VBIOS_MIN_C: i32 = 60;
pub const VBIOS_MAX_C: i32 = 92;

/// Expected board identity for the hardcoded `P+0x50` thermal policy `[2]`
/// constants above: Gigabyte GTX 1060 6GB (`1458:3716`, VBIOS `86.06.0E.00.6D`).
/// Until a `P+0x50` binary parser is REA'd, `gp106_boost` refuses to arm on any
/// other VBIOS version or PCI subsystem so foreign boards cannot run with
/// wrong thermal limits.
pub const POLICY_VBIOS_VERSION: u32 = 0x8606_0e00;
pub const POLICY_VBIOS_OEM_VERSION: u8 = 0x6d;
pub const POLICY_PCI_SUBSYSTEM: u32 = 0x3716_1458;

/// Distinct `0x4c47_01f5` refusal codes when the VBIOS/board identity does
/// not match the hardcoded `P+0x50` thermal policy constants.
pub const REFUSE_BAD_VBIOS_BIT: u32 = 0x5642_0001;
pub const REFUSE_VBIOS_VERSION_MISMATCH: u32 = 0x5642_0002;
pub const REFUSE_SUBSYSTEM_MISMATCH: u32 = 0x5642_0003;

/// Verify that `rom` (BIT `'B'` `bios_version` + `oem_version`) and
/// `pci_subsystem` (`0x8_802c` = `(subdevice << 16) | subvendor`) match the
/// exact board those hardcoded thermal limits came from.
pub fn verify_policy_identity(rom: &[u8], pci_subsystem: u32) -> Result<(), u32> {
    let bit = super::rom_bit::locate(rom, 0).map_err(|_| REFUSE_BAD_VBIOS_BIT)?;
    if bit.status != NvStatus::OK {
        return Err(REFUSE_BAD_VBIOS_BIT);
    }
    let tok =
        super::rom_bit::find_bit_token(rom, bit.offset, super::rom_bit::BitTokenId::BiosData)
            .map_err(|_| REFUSE_BAD_VBIOS_BIT)?
            .ok_or(REFUSE_BAD_VBIOS_BIT)?;
    let bios =
        super::rom_bit::parse_bit_bios_data(rom, &tok).map_err(|_| REFUSE_BAD_VBIOS_BIT)?;
    if bios.bios_version != POLICY_VBIOS_VERSION || bios.oem_version != POLICY_VBIOS_OEM_VERSION {
        return Err(REFUSE_VBIOS_VERSION_MISMATCH);
    }
    if pci_subsystem != POLICY_PCI_SUBSYSTEM {
        return Err(REFUSE_SUBSYSTEM_MISMATCH);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThermalSample {
    Ok(i32),
    NotReady,
    Trip(i32),
    Fault(NvStatus),
}

/// Fail-closed thermal guard for the GP106 M6-core boost slice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThermalGuard {
    provider: u8,
    register: u32,
    target_c: i32,
    max_c: i32,
    tripped: bool,
}

impl ThermalGuard {
    pub const fn arm(provider: u8) -> Result<Self, NvStatus> {
        let register = match sensor_register(provider) {
            Ok(reg) => reg,
            Err(status) => return Err(status),
        };
        Ok(Self {
            provider,
            register,
            target_c: VBIOS_TARGET_C,
            max_c: VBIOS_MAX_C,
            tripped: false,
        })
    }

    pub const fn register(&self) -> u32 {
        self.register
    }

    pub const fn target_c(&self) -> i32 {
        self.target_c
    }

    pub const fn max_c(&self) -> i32 {
        self.max_c
    }

    pub const fn is_tripped(&self) -> bool {
        self.tripped
    }

    pub fn trip(&mut self) {
        self.tripped = true;
    }

    pub fn sample(&mut self, raw: u32) -> ThermalSample {
        match gpu_channel_celsius(self.provider, raw) {
            Ok(temp_c) if temp_c > self.max_c => {
                self.tripped = true;
                ThermalSample::Trip(temp_c)
            }
            Ok(temp_c) => ThermalSample::Ok(temp_c),
            Err(INVALID_STATE) => ThermalSample::NotReady,
            Err(status) => {
                self.tripped = true;
                ThermalSample::Fault(status)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(status: u32, celsius_9_5: i32) -> u32 {
        (status << 29) | (((celsius_9_5 as u32) & 0x3fff) << 3)
    }

    #[test]
    fn sensor_registers_and_bounds() {
        assert_eq!(sensor_register(0), Ok(0x20460));
        assert_eq!(sensor_register(3), Ok(0x2046c));
        assert_eq!(sensor_register(4), Err(NvStatus(0x1f)));
    }

    #[test]
    fn decode_matches_059302() {
        // 43.0 C, status 1.
        assert_eq!(decode_sensor(raw(1, 43 << 5)), Ok(NvTemp(43 << 8)));
        // Status 2 still decodes (580 only logs it); status 0 is not ready.
        assert_eq!(decode_sensor(raw(2, 43 << 5)), Ok(NvTemp(43 << 8)));
        assert_eq!(decode_sensor(raw(0, 43 << 5)), Err(NvStatus(0x40)));
        // -10.25 C sign-extends from bit 16.
        assert_eq!(decode_sensor(raw(3, -328)), Ok(NvTemp(-328 << 3)));
    }

    #[test]
    fn channel_math_matches_016168() {
        let ch = Channel::device_default(0).unwrap();
        assert_eq!(ch.apply(NvTemp(43 << 8)), NvTemp(43 << 8));
        assert_eq!(ch.apply(NvTemp(200 << 8)), NvTemp(0x8700));
        assert_eq!(ch.apply(NvTemp(-50 << 8)), NvTemp(-0x2800));
        // Scale 1.5 with the bit-7 rounding: 0x100 * 1.5 = 0x180 exactly.
        let half = Channel {
            scale: 0x180,
            offset: 0x10,
            min: NvTemp(i32::MIN),
            max: NvTemp(i32::MAX),
        };
        assert_eq!(half.apply(NvTemp(0x100)), NvTemp(0x190));
        // t = 0x180 * 0x101 = 0x18180: bit 7 set -> 0x181 + 1, then + 0x10.
        assert_eq!(half.apply(NvTemp(0x101)), NvTemp(0x192));
        // Negative t rounds down: t = -0x18180 -> (-0x182) - 1 + 0x10.
        assert_eq!(half.apply(NvTemp(-0x101)), NvTemp(-0x182 - 1 + 0x10));
    }

    #[test]
    fn system_reading_and_end_to_end() {
        assert_eq!(system_reading_celsius(NvTemp(43 << 8 | 0x80)), 43);
        assert_eq!(system_reading_celsius(NvTemp(-0x180)), -2);
        assert_eq!(gpu_channel_celsius(0, raw(1, (43 << 5) | 7)), Ok(43));
        assert_eq!(gpu_channel_celsius(0, raw(0, 43 << 5)), Err(NvStatus(0x40)));
        assert_eq!(gpu_channel_celsius(4, raw(1, 43 << 5)), Err(NvStatus(0x1f)));
        // Provider 0 clamps at 135 C, the others at 255.97 C.
        assert_eq!(gpu_channel_celsius(0, raw(1, 0x1fff)), Ok(135));
        assert_eq!(gpu_channel_celsius(1, raw(1, 0x1fff)), Ok(255));
    }

    #[test]
    fn thermal_guard_trips_above_vbios_max() {
        assert_eq!(ThermalGuard::arm(4), Err(NvStatus(0x1f)));
        let mut guard = ThermalGuard::arm(0).unwrap();
        assert_eq!(guard.register(), 0x20460);
        assert_eq!(guard.target_c(), 83);
        assert_eq!(guard.max_c(), 92);
        assert!(!guard.is_tripped());

        // Not-ready does not trip.
        assert_eq!(guard.sample(raw(0, 43 << 5)), ThermalSample::NotReady);
        assert!(!guard.is_tripped());

        // At VBIOS max (92 C) is still Ok; above (93 C) trips.
        assert_eq!(guard.sample(raw(1, 92 << 5)), ThermalSample::Ok(92));
        assert!(!guard.is_tripped());
        assert_eq!(guard.sample(raw(1, 93 << 5)), ThermalSample::Trip(93));
        assert!(guard.is_tripped());
    }

    fn test_rom_with_bit_b(bios_version: u32, oem_version: u8) -> [u8; 0x100] {
        let mut rom = [0u8; 0x100];
        // BIT header at 0x20: 0xff 0xb8 "BIT\0", version 0x0100, header_size=12, token_size=6, token_count=1.
        rom[0x20..0x26].copy_from_slice(&[0xff, 0xb8, 0x42, 0x49, 0x54, 0]);
        rom[0x26..0x28].copy_from_slice(&0x0100u16.to_le_bytes());
        rom[0x28] = 12;
        rom[0x29] = 6;
        rom[0x2a] = 1;
        rom[0x2b] = 0u8.wrapping_sub(rom[0x20..0x2b].iter().copied().fold(0u8, u8::wrapping_add));
        // Token 'B' (0x42), version 1, data_size 22, data_ptr 0x80.
        rom[0x2c] = 0x42;
        rom[0x2d] = 1;
        rom[0x2e..0x30].copy_from_slice(&22u16.to_le_bytes());
        rom[0x30..0x32].copy_from_slice(&0x0080u16.to_le_bytes());
        rom[0x80..0x84].copy_from_slice(&bios_version.to_le_bytes());
        rom[0x84] = oem_version;
        rom
    }

    #[test]
    fn policy_identity_accepts_exact_board_and_refuses_others() {
        let rom = test_rom_with_bit_b(POLICY_VBIOS_VERSION, POLICY_VBIOS_OEM_VERSION);
        assert_eq!(verify_policy_identity(&rom, POLICY_PCI_SUBSYSTEM), Ok(()));

        let wrong_ver = test_rom_with_bit_b(0x8606_0e01, POLICY_VBIOS_OEM_VERSION);
        assert_eq!(
            verify_policy_identity(&wrong_ver, POLICY_PCI_SUBSYSTEM),
            Err(REFUSE_VBIOS_VERSION_MISMATCH)
        );

        let wrong_oem = test_rom_with_bit_b(POLICY_VBIOS_VERSION, 0x6e);
        assert_eq!(
            verify_policy_identity(&wrong_oem, POLICY_PCI_SUBSYSTEM),
            Err(REFUSE_VBIOS_VERSION_MISMATCH)
        );

        assert_eq!(
            verify_policy_identity(&rom, 0x1234_1458),
            Err(REFUSE_SUBSYSTEM_MISMATCH)
        );

        let no_bit = [0u8; 0x100];
        assert_eq!(
            verify_policy_identity(&no_bit, POLICY_PCI_SUBSYSTEM),
            Err(REFUSE_BAD_VBIOS_BIT)
        );
    }
}
