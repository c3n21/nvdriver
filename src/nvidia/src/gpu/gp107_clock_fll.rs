//! GP107 PMU frequency-locked loop descriptors from BIT C v2.

use super::{
    gp107_clock_domains::ClockDomains, gp107_voltage, pmu_pmgr::write_boardobjgrp_e32_header,
    rom_bit,
};
use nv_rs_abi::NvStatus;

const HEADER_BYTES: usize = 0x30;
const RECORD_BYTES: usize = 0x40;
pub const GROUP_BYTES: usize = HEADER_BYTES + 32 * RECORD_BYTES;
// GP107 _nv020616rm initializes a 450 mV LUT and uses the chip's 10 mV step.
pub const LUT_MIN_UV: u32 = 450_000;
pub const LUT_STEP_UV: u32 = 10_000;
pub const LUT_POINTS: u8 = (800_000 / LUT_STEP_UV) as u8;
const MAX_COEFFICIENT: u16 = 0x1ff;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct FllScale {
    reference_mhz: u32,
    divisor: u32,
}

impl FllScale {
    pub fn coefficient_mhz(self, coefficient: u16) -> u32 {
        (u64::from(coefficient) * u64::from(self.reference_mhz) / u64::from(self.divisor)) as u32
    }

    /// Largest FLL output that does not exceed the requested whole MHz.
    pub fn round_down(self, target_mhz: u16) -> u32 {
        let divisor = u64::from(self.divisor);
        let reference = u64::from(self.reference_mhz);
        let limit = (u64::from(target_mhz) + 1) * divisor;
        // Truncating the quotient permits any numerator strictly below limit.
        let coefficient = ((limit - 1) / reference).min(u64::from(MAX_COEFFICIENT));
        self.coefficient_mhz(coefficient as u16)
    }
}

/// Decodes a NAFLL `COEFF` register into the 1x domain frequency in kHz.
/// Only GP106 uses the board scale from VBIOS `C+0x10` [O] and `_nv020636rm`
/// (`0x240280`) [D]; other chips retain the previous `ndiv * 7_500` conversion.
pub const fn nafll_coeff_to_1x_khz(
    raw: u32,
    chip: Option<super::legacy_hal::chip::ChipId>,
) -> Option<u32> {
    use super::legacy_hal::chip::ChipId;

    if (raw >> 20) == 0xbad || raw == u32::MAX {
        return None;
    }
    let ndiv = (raw >> 4) & 0x1ff;
    if ndiv < 40 || ndiv > 300 {
        return None;
    }
    if matches!(chip, Some(ChipId::Gp106)) {
        if ((raw >> 2) & 0x3) != 0 {
            // PMU Falcon 0x23811's nonzero post-divider encoding is not derived.
            return None;
        }
        // 405 MHz divided by the input divider (16) and by two for the 1x domain.
        Some(ndiv * 405_000 / 32)
    } else {
        Some(ndiv * 7_500)
    }
}

pub fn frequency_scale(
    group: &[u8],
    domain: u32,
    controller: Option<u8>,
) -> Result<FllScale, NvStatus> {
    if group.len() != GROUP_BYTES || group[..3] != [1, 1, 4] {
        return Err(NvStatus::INVALID_ARGUMENT);
    }
    let mut scale = None;
    for row in group[HEADER_BYTES..].as_chunks::<RECORD_BYTES>().0 {
        let mask = u32::from_le_bytes([row[0x10], row[0x11], row[0x12], row[0x13]]);
        if row[0] != 1 || mask != domain || controller.is_some_and(|id| row[4] != id) {
            continue;
        }
        // Falcon 0x216d7 populates the operands read by the FLL frequency
        // converters at 0x23811 and 0x238bb.
        let reference_mhz = u32::from(u16::from_le_bytes([row[0xa], row[0xb]]));
        let divisor = u32::from(row[5]) * u32::from(u16::from_le_bytes([row[0xc], row[0xd]]));
        if reference_mhz == 0 || divisor == 0 || row[0x25] != 0 {
            return Err(NvStatus::NOT_SUPPORTED);
        }
        let value = FllScale {
            reference_mhz,
            divisor,
        };
        if scale.is_some_and(|other| other != value) {
            return Err(NvStatus::NOT_SUPPORTED);
        }
        scale = Some(value);
    }
    scale.ok_or(NvStatus::NOT_SUPPORTED)
}

fn write(out: &mut [u8], offset: usize, bytes: &[u8]) {
    for (target, source) in out[offset..offset + bytes.len()].iter_mut().zip(bytes) {
        *target = core::hint::black_box(*source);
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FllEntry {
    pub index: u8,
    pub id: u8,
    pub domain_index: u8,
    pub domain_api_mask: u32,
    pub fll_type: u8,
    pub vin_idx_logic: u8,
    pub vin_idx_sram: u8,
    pub input_divider: u8,
    pub dvco_1x: bool,
    pub reference_mhz: u16,
    pub min_freq_vfe_idx: u8,
    pub freq_ctrl_idx: u8,
    pub lut_step_mhz: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FllTableFormat {
    /// GP107 `C+0x10` v1.0 (requires `record[8] == 0`).
    GP107,
    /// GP106 `C+0x10` v1.0 (permits `record[8] == 0xff` unused byte).
    GP106,
}

pub struct ClockFlls<'a> {
    records: &'a [u8],
    stride: usize,
    domain_api_masks: [u32; 9],
}

fn table_v10_translated<'a>(
    rom: &'a [u8],
    clock: &[u8],
    pointer: usize,
    min_header: usize,
    min_record: usize,
    (expansion_124c, base_1250): (u32, u32),
) -> Result<(&'a [u8], &'a [u8], usize), NvStatus> {
    let mut raw_address = u32::from_le_bytes(
        clock
            .get(pointer..pointer + 4)
            .ok_or(NvStatus::INVALID_ARGUMENT)?
            .try_into()
            .map_err(|_| NvStatus::INVALID_ARGUMENT)?,
    );
    if raw_address > base_1250 {
        raw_address = raw_address.wrapping_add(expansion_124c);
    }
    let address = raw_address as usize;
    let data = rom
        .get(address..)
        .filter(|_| address != 0)
        .ok_or(NvStatus::INVALID_ARGUMENT)?;
    let &[0x10, header, stride, count, ..] = data else {
        return Err(NvStatus::NOT_SUPPORTED);
    };
    let (header, stride, count) = (usize::from(header), usize::from(stride), usize::from(count));
    if header < min_header || stride < min_record || count == 0 || count > 32 {
        return Err(NvStatus::INVALID_ARGUMENT);
    }
    let end = header + stride * count;
    Ok((
        data.get(..header).ok_or(NvStatus::INVALID_ARGUMENT)?,
        data.get(header..end).ok_or(NvStatus::INVALID_ARGUMENT)?,
        stride,
    ))
}

impl<'a> ClockFlls<'a> {
    pub fn from_rom(rom: &'a [u8], domains: &ClockDomains<'_>) -> Result<Self, NvStatus> {
        Self::from_rom_translated(rom, domains, (0, 0), FllTableFormat::GP107)
    }

    /// [`Self::from_rom`] with 580's OBJVBIOS expansion-image pointer
    /// translation (`(OBJVBIOS+124c, OBJVBIOS+1250)`) and explicit format.
    pub fn from_rom_translated(
        rom: &'a [u8],
        domains: &ClockDomains<'_>,
        pointers: (u32, u32),
        format: FllTableFormat,
    ) -> Result<Self, NvStatus> {
        let bit = rom_bit::locate(rom, 0).map_err(|_| NvStatus::INVALID_ARGUMENT)?;
        if bit.status != NvStatus::OK {
            return Err(bit.status);
        }
        let clock = gp107_voltage::token_v2(rom, bit.offset, rom_bit::BitTokenId::Clock)?;
        let (header, records, stride) = table_v10_translated(rom, clock, 0x10, 6, 15, pointers)?;
        if header.len() != 6 || stride != 15 || header[4..6] != [0, 0] {
            return Err(NvStatus::NOT_SUPPORTED);
        }
        let mut domain_api_masks = [0u32; 9];
        for d in domains.domains() {
            if let Some(slot) = domain_api_masks.get_mut(usize::from(d.index)) {
                *slot = d.api_mask;
            }
        }
        let mut mask = 0u32;
        let mut controller_ids = 0u32;
        for (index, record) in records.chunks_exact(stride).enumerate() {
            if record[0] == 0 {
                continue;
            }
            let valid_byte8 = match format {
                FllTableFormat::GP107 => record[8] == 0,
                FllTableFormat::GP106 => record[8] == 0 || record[8] == u8::MAX,
            };
            if record[0] != 1
                || record[5] == u8::MAX
                || record[6] == u8::MAX
                || record[7] & 0x1f == 0
                || !valid_byte8
                || record[11..13] == [0, 0]
            {
                return Err(NvStatus::NOT_SUPPORTED);
            }
            let domain_index = record[1] & 0x1f;
            // These are the GP106/GP107 GPC2CLK, XBAR2CLK and SYS2CLK FLLs.
            if !matches!(domain_index, 0 | 1 | 3) {
                return Err(NvStatus::NOT_SUPPORTED);
            }
            if domain_api_masks
                .get(usize::from(domain_index))
                .copied()
                .unwrap_or(0)
                == 0
            {
                return Err(NvStatus::INVALID_ARGUMENT);
            }
            let id_bit = 1u32
                .checked_shl(u32::from(record[2]))
                .filter(|id| controller_ids & id == 0)
                .ok_or(NvStatus::INVALID_ARGUMENT)?;
            controller_ids |= id_bit;
            mask |= 1 << index;
        }
        if mask == 0 {
            return Err(NvStatus::NOT_SUPPORTED);
        }
        Ok(Self {
            records,
            stride,
            domain_api_masks,
        })
    }

    pub fn entries(&self) -> impl Iterator<Item = FllEntry> + '_ {
        self.records
            .chunks_exact(self.stride)
            .enumerate()
            .filter(|(_, record)| record[0] != 0)
            .map(|(index, record)| {
                let domain_index = record[1] & 0x1f;
                FllEntry {
                    index: index as u8,
                    id: record[2],
                    domain_index,
                    domain_api_mask: self.domain_api_masks[usize::from(domain_index)],
                    fll_type: record[3] & 3,
                    vin_idx_logic: record[5],
                    vin_idx_sram: record[6],
                    input_divider: record[7] & 0x1f,
                    dvco_1x: ((record[7] >> 5) & 1) != 0,
                    reference_mhz: u16::from_le_bytes([record[11], record[12]]),
                    min_freq_vfe_idx: record[9],
                    freq_ctrl_idx: record[10],
                    lut_step_mhz: u16::from_le_bytes([record[13], record[14]]),
                }
            })
    }

    pub fn active_count(&self) -> usize {
        self.entries().count()
    }

    pub fn entry_by_id(&self, id: u8) -> Option<FllEntry> {
        self.entries().find(|entry| entry.id == id)
    }

    pub fn serialize_group_to(&self, out: &mut [u8]) -> Result<(), NvStatus> {
        if out.len() != GROUP_BYTES {
            return Err(NvStatus::INVALID_ARGUMENT);
        }
        let zero = core::hint::black_box(0);
        for byte in out.iter_mut() {
            *byte = core::hint::black_box(zero);
        }
        let mut mask = 0u32;
        let mut masters = 0u32;
        let mut dvco_1x = 0u32;
        let mut domain_master = [u8::MAX; 32];
        let mut broadcast = [0u32; 32];
        for (index, record) in self.records.chunks_exact(self.stride).enumerate() {
            if record[0] == 0 {
                continue;
            }
            let domain_index = record[1] & 0x1f;
            let domain_api_mask = self.domain_api_masks[usize::from(domain_index)];
            let bit = 1 << index;
            mask |= bit;
            let master = &mut domain_master[usize::from(domain_index)];
            if *master == u8::MAX {
                *master = index as u8;
                masters |= bit;
            }
            broadcast[usize::from(*master)] |= bit;

            let base = HEADER_BYTES + index * RECORD_BYTES;
            let row = &mut out[base..base + RECORD_BYTES];
            row[0] = 1;
            row[4] = record[2];
            row[5] = record[7] & 0x1f;
            row[6] = record[5];
            row[7] = record[6];
            write(row, 0xa, &record[11..13]);
            row[0xc] = 1;
            write(row, 0x10, &domain_api_mask.to_le_bytes());
            row[0x14] = record[3] & 3;
            row[0x16] = (record[3] >> 2) & 0xf;
            row[0x1c] = 1; // Fixed-frequency regime until firmware activation.
            write(row, 0x1e, &record[13..15]);
            row[0x20] = record[9];
            row[0x22] = record[10];
            row[0x23] = (record[7] >> 5) & 1;
            row[0x24] = 1;
            dvco_1x |= u32::from(row[0x23]) << index;
        }
        for (index, attached) in broadcast.into_iter().enumerate() {
            if attached != 0 {
                write(
                    out,
                    HEADER_BYTES + index * RECORD_BYTES + 0x28,
                    &attached.to_le_bytes(),
                );
            }
        }
        write_boardobjgrp_e32_header(out, 4, (32 - mask.leading_zeros()) as u8, mask);
        out[1] = 1;
        write(out, 0xc, &masters.to_le_bytes());
        write(out, 0x10, &LUT_STEP_UV.to_le_bytes());
        write(out, 0x14, &LUT_MIN_UV.to_le_bytes());
        out[0x18] = LUT_POINTS;
        write(out, 0x1c, &mask.to_le_bytes());
        write(out, 0x20, &dvco_1x.to_le_bytes());
        Ok(())
    }
}

/// Serialize the Pascal FLL controller table. Two GPCs share their
/// LUT through the first matching controller in the domain.
pub fn serialize_group(
    rom: &[u8],
    domains: &ClockDomains<'_>,
    out: &mut [u8],
) -> Result<(), NvStatus> {
    serialize_group_translated(rom, domains, (0, 0), FllTableFormat::GP107, out)
}

/// [`serialize_group`] with 580's OBJVBIOS expansion-image pointer
/// translation (`(OBJVBIOS+124c, OBJVBIOS+1250)`).
pub fn serialize_group_translated(
    rom: &[u8],
    domains: &ClockDomains<'_>,
    pointers: (u32, u32),
    format: FllTableFormat,
    out: &mut [u8],
) -> Result<(), NvStatus> {
    if out.len() != GROUP_BYTES {
        return Err(NvStatus::INVALID_ARGUMENT);
    }
    ClockFlls::from_rom_translated(rom, domains, pointers, format)?.serialize_group_to(out)
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;

    #[test]
    fn fll_round_down_respects_the_frequency_grid() {
        let scale = FllScale {
            reference_mhz: 405,
            divisor: 16,
        };
        assert_eq!(scale.round_down(6), 0);
        assert_eq!(scale.round_down(25), 25);
        assert_eq!(scale.round_down(50), 50);

        let scale = FllScale {
            reference_mhz: 20,
            divisor: 30,
        };
        // The first excluded coefficient (9) gives 6 MHz.
        assert_eq!(scale.round_down(5), 5);
    }

    #[test]
    fn fll_round_down_stays_within_the_readback_field() {
        let scale = FllScale {
            reference_mhz: 20,
            divisor: 10,
        };
        assert_eq!(scale.round_down(1020), 1020);
        assert_eq!(scale.round_down(1022), 1022);
        assert_eq!(scale.round_down(1024), 1022);
        assert_eq!(scale.round_down(u16::MAX), 1022);
    }

    #[test]
    #[ignore = "requires the board ROM and the NVIDIA FLL group"]
    fn gp107_fll_group_matches_stock() {
        let rom = std::fs::read(std::env::var("GP107_BOARD_ROM").unwrap()).unwrap();
        let captures =
            std::path::PathBuf::from(std::env::var_os("GP107_STOCK_BOARD_GROUPS").unwrap());
        let stock = std::fs::read(captures.join("group_0d_04_07ebc0.bin")).unwrap();
        let domains = ClockDomains::from_rom(&rom).unwrap();
        let mut actual = [0u8; GROUP_BYTES];
        assert_eq!(serialize_group(&rom, &domains, &mut actual), Ok(()));
        assert_eq!(actual.len(), stock.len());
        for (offset, (actual, stock)) in actual.into_iter().zip(stock).enumerate() {
            assert_eq!(actual, stock, "FLL at {offset:#x}");
        }
        for (mask, id, coefficient, mhz) in [
            (0x1000, 3, 96, 2430),
            (0x1000, 4, 96, 2430),
            (0x4000, 2, 94, 2379),
            (0x8000, 0, 86, 2176),
        ] {
            let scale = frequency_scale(&actual, mask, Some(id)).unwrap();
            assert_eq!(scale.coefficient_mhz(coefficient), mhz);
        }
    }

    #[test]
    fn gp106_translated_fll_entries_and_405mhz_ref() {
        let mut rom = std::vec![0u8; 0x380];
        rom[0..6].copy_from_slice(&[0xff, 0xb8, b'B', b'I', b'T', 0x00]);
        rom[8] = 12;
        rom[9] = 6;
        rom[10] = 1;
        let sum = rom[0..12].iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
        rom[11] = sum.wrapping_neg();
        rom[12..18].copy_from_slice(&[b'C', 2, 0x18, 0, 0x20, 0]);
        // C+0x08 domains at 0x50 (below base_1250=0x100)
        rom[0x28..0x2c].copy_from_slice(&0x50u32.to_le_bytes());
        // C+0x10 FLL at raw 0x110 (> 0x100), translated +0x100 -> 0x210
        rom[0x30..0x34].copy_from_slice(&0x110u32.to_le_bytes());

        rom[0x50..0x57].copy_from_slice(&[0x10, 7, 9, 9, 2, 0xe8, 0x03]);
        let domain_records: [[u8; 9]; 9] = [
            [1, 0x0c, 0x0c, 0, 0, 0, 0, 0x11, 0],
            [2, 0x19, 0x19, 0, 0, 0, 0, 0x22, 0],
            [1, 0x07, 0x0b, 0, 0, 0, 0, 0x33, 0],
            [2, 0x1a, 0x1a, 0, 0, 0, 0, 0x44, 0],
            [2, 0x0d, 0x13, 0x07, 0, 0, 0, 0x55, 0],
            [0, 0xff, 0xff, 0, 0, 0, 0, 0xff, 0],
            [0, 0xff, 0xff, 0, 0, 0, 0, 0xff, 0],
            [1, 0x00, 0x06, 0, 0, 0, 0, 0x66, 0],
            [2, 0x14, 0x18, 0x02, 0, 0, 0, 0, 0],
        ];
        for (i, rec) in domain_records.iter().enumerate() {
            rom[0x57 + i * 9..0x57 + (i + 1) * 9].copy_from_slice(rec);
        }

        let fll_tbl = 0x210;
        rom[fll_tbl..fll_tbl + 6].copy_from_slice(&[0x10, 6, 15, 5, 0, 0]);
        let fll_records: [[u8; 15]; 5] = [
            [
                1, 0, 3, 0x29, 0, 0, 2, 0xf0, 0, 5, 0xff, 0x95, 0x01, 0x2a, 0x03,
            ],
            [
                1, 0, 4, 0x29, 0, 1, 2, 0xf0, 0, 5, 0xff, 0x95, 0x01, 0x2a, 0x03,
            ],
            [
                1, 3, 0, 0x29, 0, 3, 2, 0xf0, 0, 5, 0xff, 0x95, 0x01, 0x2a, 0x03,
            ],
            [
                1, 1, 2, 0x29, 0, 3, 2, 0xf0, 0, 5, 0xff, 0x95, 0x01, 0x2a, 0x03,
            ],
            [
                0, 0, 0xff, 0, 0, 0xff, 0xff, 0xe0, 0, 0xff, 0xff, 0, 0, 0, 0,
            ],
        ];
        for (i, rec) in fll_records.iter().enumerate() {
            rom[fll_tbl + 6 + i * 15..fll_tbl + 6 + (i + 1) * 15].copy_from_slice(rec);
        }
        crate::gpu::rom_bit::relocate_test_bit_header(&mut rom);

        let domains = ClockDomains::from_rom_translated(&rom, (0x100, 0x100)).unwrap();
        assert!(ClockFlls::from_rom(&rom, &domains).is_err());
        let flls =
            ClockFlls::from_rom_translated(&rom, &domains, (0x100, 0x100), FllTableFormat::GP106)
                .unwrap();
        assert_eq!(flls.active_count(), 4);
        let ids: std::vec::Vec<u8> = flls.entries().map(|e| e.id).collect();
        assert_eq!(ids, std::vec![3, 4, 0, 2]);
        for entry in flls.entries() {
            assert_eq!(entry.reference_mhz, 405);
            assert_eq!(entry.input_divider, 16);
            assert!(entry.dvco_1x);
        }
        let mut group = std::vec![0u8; GROUP_BYTES];
        flls.serialize_group_to(&mut group).unwrap();
        let scale = frequency_scale(&group, 0x1000, Some(3)).unwrap();
        assert_eq!(scale.coefficient_mhz(96), 2430);
    }

    #[test]
    fn nafll_coeff_uses_board_scale_only_on_gp106() {
        use crate::gpu::legacy_hal::chip::ChipId;

        let raw = 119u32 << 4;
        let gp106 = Some(ChipId::Gp106);
        assert_eq!(nafll_coeff_to_1x_khz(raw, gp106), Some(1_506_093));
        assert_eq!(nafll_coeff_to_1x_khz(raw | (1 << 2), gp106), None);
        for chip in [
            None, // Includes GV100, outside the Maxwell/Pascal profile table.
            Some(ChipId::Gp100),
            Some(ChipId::Gp102),
            Some(ChipId::Gp104),
            Some(ChipId::Gp107),
            Some(ChipId::Gp108),
        ] {
            assert_eq!(nafll_coeff_to_1x_khz(raw, chip), Some(892_500), "{chip:?}");
            assert_eq!(
                nafll_coeff_to_1x_khz(raw | (1 << 2), chip),
                Some(892_500),
                "{chip:?}"
            );
        }
        for invalid in [39 << 4, 301 << 4, 0xbad0_0770, u32::MAX] {
            assert_eq!(nafll_coeff_to_1x_khz(invalid, gp106), None);
            assert_eq!(nafll_coeff_to_1x_khz(invalid, None), None);
        }
    }
}
