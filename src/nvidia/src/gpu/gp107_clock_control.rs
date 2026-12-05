//! GP107 CLK frequency-controller descriptors from the VBIOS.

use super::{
    gp107_clock_domains::ClockDomains, gp107_voltage, pmu_pmgr::write_boardobjgrp_e32_header,
    rom_bit,
};
use nv_rs_abi::NvStatus;

const HEADER_BYTES: usize = 0x20;
const RECORD_BYTES: usize = 0xe0;
pub const GROUP_BYTES: usize = HEADER_BYTES + 32 * RECORD_BYTES;

/// Table format parameters for BIT `C+0x18` frequency-controller table
/// (`_nv000184rm`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ControllerTableFormat {
    pub stride: usize,
    pub allow_empty: bool,
}

impl ControllerTableFormat {
    pub const GP107: Self = Self {
        stride: 42,
        allow_empty: false,
    };
    pub const GP106: Self = Self {
        stride: 34,
        allow_empty: true,
    };
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClockController {
    pub index: u8,
    pub id: u8,
    pub domain_index: u8,
    pub domain_api_mask: u32,
}

pub struct ClockControllers<'a> {
    header: &'a [u8],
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

impl<'a> ClockControllers<'a> {
    pub fn from_rom(rom: &'a [u8], domains: &ClockDomains<'_>) -> Result<Self, NvStatus> {
        Self::from_rom_translated(rom, domains, (0, 0), ControllerTableFormat::GP107)
    }

    /// Parse BIT `C+0x18` (`_nv000184rm`) with 580's OBJVBIOS expansion-image
    /// pointer translation and explicit table format.
    pub fn from_rom_translated(
        rom: &'a [u8],
        domains: &ClockDomains<'_>,
        pointers: (u32, u32),
        format: ControllerTableFormat,
    ) -> Result<Self, NvStatus> {
        let bit = rom_bit::locate(rom, 0).map_err(|_| NvStatus::INVALID_ARGUMENT)?;
        if bit.status != NvStatus::OK {
            return Err(bit.status);
        }
        let clock = gp107_voltage::token_v2(rom, bit.offset, rom_bit::BitTokenId::Clock)?;
        let (header, records, stride) =
            table_v10_translated(rom, clock, 0x18, 6, format.stride, pointers)?;
        if header.len() != 6 || stride != format.stride {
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
            if record[0] != 1
                || record[3] != 1
                || record[5] != 1
                || record.iter().enumerate().any(|(offset, value)| {
                    *value != 0 && !matches!(offset, 0 | 1 | 2 | 3 | 5 | 0x1a | 0x1b | 0x22 | 0x26)
                })
            {
                return Err(NvStatus::NOT_SUPPORTED);
            }
            let id = 1u32
                .checked_shl(u32::from(record[2]))
                .filter(|id| controller_ids & id == 0)
                .ok_or(NvStatus::INVALID_ARGUMENT)?;
            controller_ids |= id;
            let domain = domains
                .domains()
                .find(|domain| domain.index == record[1])
                .ok_or(NvStatus::INVALID_ARGUMENT)?;
            if domain.program_range.is_none() {
                return Err(NvStatus::NOT_SUPPORTED);
            }
            mask |= 1 << index;
        }
        if mask == 0 && !format.allow_empty {
            return Err(NvStatus::NOT_SUPPORTED);
        }
        Ok(Self {
            header,
            records,
            stride,
            domain_api_masks,
        })
    }

    pub fn sampling_period_ms(&self) -> u16 {
        u16::from_le_bytes([self.header[4], self.header[5]])
    }

    pub fn controllers(&self) -> impl Iterator<Item = ClockController> + '_ {
        self.records
            .chunks_exact(self.stride)
            .enumerate()
            .filter(|(_, record)| record[0] != 0)
            .map(|(index, record)| ClockController {
                index: index as u8,
                id: record[2],
                domain_index: record[1],
                domain_api_mask: self
                    .domain_api_masks
                    .get(usize::from(record[1]))
                    .copied()
                    .unwrap_or(0),
            })
    }

    pub fn active_count(&self) -> usize {
        self.controllers().count()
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
        for (index, record) in self.records.chunks_exact(self.stride).enumerate() {
            if record[0] == 0 {
                continue;
            }
            let domain_api_mask = self
                .domain_api_masks
                .get(usize::from(record[1]))
                .copied()
                .unwrap_or(0);
            let base = HEADER_BYTES + index * RECORD_BYTES;
            let row = &mut out[base..base + RECORD_BYTES];
            row[0] = 1;
            row[5] = record[2];
            row[6] = record[3];
            for (byte, value) in row[8..12].iter_mut().zip(domain_api_mask.to_le_bytes()) {
                *byte = core::hint::black_box(value);
            }
            row[0xc] = record[0x1a];
            row[0xd] = record[0x1b];
            row[0x39] = record[5];
            row[0x3a] = record.get(0x22).copied().unwrap_or(0);
            row[0x3e] = record.get(0x26).copied().unwrap_or(0);
            mask |= 1 << index;
        }
        write_boardobjgrp_e32_header(out, 6, (32 - mask.leading_zeros()) as u8, mask);
        out[1] = u8::MAX;
        out[0xc] = self.header[4];
        out[0xd] = self.header[5];
        Ok(())
    }
}

/// Serialize the legacy one-rail frequency-controller table parsed by
/// _nv000184rm and uploaded by _nv019994rm. Additional controller modes
/// and nonzero optional gains are outside this table format.
pub fn serialize_group(
    rom: &[u8],
    domains: &ClockDomains<'_>,
    out: &mut [u8],
) -> Result<(), NvStatus> {
    serialize_group_translated(rom, domains, (0, 0), ControllerTableFormat::GP107, out)
}

/// [`serialize_group`] with 580's OBJVBIOS expansion-image pointer
/// translation and explicit table format.
pub fn serialize_group_translated(
    rom: &[u8],
    domains: &ClockDomains<'_>,
    pointers: (u32, u32),
    format: ControllerTableFormat,
    out: &mut [u8],
) -> Result<(), NvStatus> {
    if out.len() != GROUP_BYTES {
        return Err(NvStatus::INVALID_ARGUMENT);
    }
    ClockControllers::from_rom_translated(rom, domains, pointers, format)?.serialize_group_to(out)
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;

    #[test]
    #[ignore = "requires the board ROM and the NVIDIA PMU controller group"]
    fn gp107_frequency_controllers_match_stock() {
        let rom = std::fs::read(std::env::var("GP107_BOARD_ROM").unwrap()).unwrap();
        let captures =
            std::path::PathBuf::from(std::env::var_os("GP107_STOCK_BOARD_GROUPS").unwrap());
        let stock = std::fs::read(captures.join("group_0d_06_07cfa0.bin")).unwrap();
        let domains = ClockDomains::from_rom(&rom).unwrap();
        let mut actual = [0u8; GROUP_BYTES];
        assert_eq!(serialize_group(&rom, &domains, &mut actual), Ok(()));
        assert_eq!(actual.len(), stock.len());
        for (offset, (actual, stock)) in actual.into_iter().zip(stock).enumerate() {
            assert_eq!(actual, stock, "Controller at {offset:#x}");
        }
    }

    #[test]
    fn gp106_empty_stride34_frequency_controllers() {
        let mut rom = std::vec![0u8; 0x380];
        rom[0..6].copy_from_slice(&[0xff, 0xb8, b'B', b'I', b'T', 0x00]);
        rom[8] = 12;
        rom[9] = 6;
        rom[10] = 1;
        let sum = rom[0..12].iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
        rom[11] = sum.wrapping_neg();
        rom[12..18].copy_from_slice(&[b'C', 2, 0x1c, 0, 0x20, 0]);
        // C+0x08 domains at 0x50, C+0x18 controllers at raw 0x110 (+0x100 -> 0x210)
        rom[0x28..0x2c].copy_from_slice(&0x50u32.to_le_bytes());
        rom[0x38..0x3c].copy_from_slice(&0x110u32.to_le_bytes());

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

        // C+0x18: stride 34 (0x22), 2 disabled entries, sampling 100 ms
        let ctrl = 0x210;
        rom[ctrl..ctrl + 6].copy_from_slice(&[0x10, 6, 34, 2, 100, 0]);
        rom[ctrl + 6 + 1] = 0xff;
        rom[ctrl + 6 + 34 + 1] = 0xff;
        crate::gpu::rom_bit::relocate_test_bit_header(&mut rom);

        let domains = ClockDomains::from_rom_translated(&rom, (0x100, 0x100)).unwrap();
        let mut group = std::vec![0u8; GROUP_BYTES];
        assert!(serialize_group(&rom, &domains, &mut group).is_err());
        assert_eq!(
            serialize_group_translated(
                &rom,
                &domains,
                (0x100, 0x100),
                ControllerTableFormat::GP107,
                &mut group
            ),
            Err(NvStatus::INVALID_ARGUMENT)
        );
        let ctrls = ClockControllers::from_rom_translated(
            &rom,
            &domains,
            (0x100, 0x100),
            ControllerTableFormat::GP106,
        )
        .unwrap();
        assert_eq!(ctrls.active_count(), 0);
        assert_eq!(ctrls.sampling_period_ms(), 100);
        ctrls.serialize_group_to(&mut group).unwrap();
        assert_eq!(&group[..8], &[1, 0xff, 6, 0, 0, 0, 0, 0]);
        assert_eq!(&group[0xc..0xe], &[100, 0]);
    }
}
