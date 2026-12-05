//! GP107 performance bounds and power base-clock requests from BIT P v2.

use super::{gp107_voltage, rom_bit};
use nv_rs_abi::NvStatus;

const CLOCK_DOMAINS: usize = 8;
const DOMAIN_SLOTS: usize = CLOCK_DOMAINS + 1;
const PSTATE_HEADER_BYTES: usize = 10;
const PSTATE_BASE_BYTES: usize = 3;
const CLOCK_BYTES: usize = 6;
const PSTATE_BYTES: usize = PSTATE_BASE_BYTES + DOMAIN_SLOTS * CLOCK_BYTES;
const BASE_CLOCK_POINTER: usize = 0x38;
const BASE_CLOCK_SLOTS: usize = 4;
const BASE_CLOCK_SLOT_BYTES: usize = 10;
const BASE_CLOCK_RECORD_BYTES: usize = 1 + BASE_CLOCK_SLOTS * BASE_CLOCK_SLOT_BYTES;
const VPSTATE_DOMAINS: usize = 10;
const VPSTATE_DOMAIN_BYTES: usize = 4;
const FREQUENCY_MASK: u32 = 0x3fff;

/// VPState v2.0 header size (`P+0x38` byte 1), as checked by `_nv013055rm`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VpstateHeaderVersion {
    /// 16-byte header (GP106).
    Len0x10,
    /// 18-byte header (GP107).
    Len0x12,
}

impl VpstateHeaderVersion {
    const fn bytes(self) -> usize {
        match self {
            Self::Len0x10 => 0x10,
            Self::Len0x12 => 0x12,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClockBounds {
    pub nominal_mhz: u16,
    pub min_mhz: u16,
    pub max_mhz: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PcieBounds {
    pub nominal: u16,
    pub min: u16,
    pub max: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Pstate {
    pub id: u8,
    pub clocks: [ClockBounds; CLOCK_DOMAINS],
    /// The last GP107 domain stores a PCIe rate code instead of MHz.
    pub pcie: PcieBounds,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BoostClock {
    pub pstate_id: u8,
    pub frequency_mhz: u32,
}

pub struct ClockPstates<'a> {
    records: &'a [[u8; PSTATE_BYTES]],
    vpstate_records: &'a [[u8; BASE_CLOCK_RECORD_BYTES]],
    boost_record: &'a [u8; BASE_CLOCK_RECORD_BYTES],
    initial_id: u8,
}

fn invalid() -> NvStatus {
    NvStatus::INVALID_ARGUMENT
}

fn table<'a>(
    rom: &'a [u8],
    power: &[u8],
    pointer: usize,
    (expansion_124c, base_1250): (u32, u32),
) -> Result<&'a [u8], NvStatus> {
    let address = power.get(pointer..pointer + 4).ok_or_else(invalid)?;
    let mut raw_address = u32::from_le_bytes(address.try_into().map_err(|_| invalid())?);
    if raw_address > base_1250 {
        raw_address = raw_address.wrapping_add(expansion_124c);
    }
    let address = raw_address as usize;
    rom.get(address..)
        .filter(|_| address != 0)
        .ok_or_else(invalid)
}

fn decode_bounds(record: &[u8; PSTATE_BYTES], domain: usize) -> (u16, u16, u16) {
    let offset = PSTATE_BASE_BYTES + domain * CLOCK_BYTES;
    let nominal = u16::from_le_bytes([record[offset], record[offset + 1]]);
    let limits = u32::from_le_bytes([
        record[offset + 2],
        record[offset + 3],
        record[offset + 4],
        record[offset + 5],
    ]);
    (
        nominal & FREQUENCY_MASK as u16,
        (limits & FREQUENCY_MASK) as u16,
        ((limits >> 14) & FREQUENCY_MASK) as u16,
    )
}

impl<'a> ClockPstates<'a> {
    pub fn from_rom(rom: &'a [u8]) -> Result<Self, NvStatus> {
        Self::from_rom_translated(rom, (0, 0), VpstateHeaderVersion::Len0x12)
    }

    /// [`Self::from_rom`] with 580's OBJVBIOS expansion-image pointer
    /// translation (`(OBJVBIOS+124c, OBJVBIOS+1250)`) and explicit VPState
    /// v2.0 header size (`0x10` on GP106, `0x12` on GP107).
    pub fn from_rom_translated(
        rom: &'a [u8],
        pointers: (u32, u32),
        vpstate_header: VpstateHeaderVersion,
    ) -> Result<Self, NvStatus> {
        let bit = rom_bit::locate(rom, 0).map_err(|_| invalid())?;
        if bit.status != NvStatus::OK {
            return Err(bit.status);
        }
        let power = gp107_voltage::token_v2(rom, bit.offset, rom_bit::BitTokenId::Perf)?;
        let pstates = table(rom, power, 0, pointers)?;
        let &[0x50, 10, 3, count, 6, 9, _, initial_level, ..] = pstates else {
            return Err(NvStatus::NOT_SUPPORTED);
        };
        let last = PSTATE_HEADER_BYTES + usize::from(count) * PSTATE_BYTES;
        let records = pstates
            .get(PSTATE_HEADER_BYTES..last)
            .ok_or_else(invalid)?
            .as_chunks::<PSTATE_BYTES>()
            .0;
        let mut levels = 0u16;
        for record in records.iter().filter(|record| record[0] != u8::MAX) {
            let bit = 1u16
                .checked_shl(u32::from(record[0]))
                .filter(|bit| levels & bit == 0)
                .ok_or_else(invalid)?;
            levels |= bit;
            for domain in 0..DOMAIN_SLOTS {
                let (nominal, min, max) = decode_bounds(record, domain);
                if min > nominal || nominal > max {
                    return Err(invalid());
                }
            }
        }
        if levels & 1u16.checked_shl(u32::from(initial_level)).unwrap_or(0) == 0 {
            return Err(invalid());
        }

        let base = table(rom, power, BASE_CLOCK_POINTER, pointers)?;
        let &[0x20, header_len, 1, count, 4, 10, boost_index, ..] = base else {
            return Err(NvStatus::NOT_SUPPORTED);
        };
        if usize::from(header_len) != vpstate_header.bytes() {
            return Err(NvStatus::NOT_SUPPORTED);
        }
        let header_bytes = usize::from(header_len);
        let last = header_bytes + usize::from(count) * BASE_CLOCK_RECORD_BYTES;
        let vpstate_records = base
            .get(header_bytes..last)
            .ok_or_else(invalid)?
            .as_chunks::<BASE_CLOCK_RECORD_BYTES>()
            .0;
        let boost_record = vpstate_records
            .get(usize::from(boost_index))
            .ok_or_else(invalid)?;
        if levels & 1u16.checked_shl(u32::from(boost_record[0])).unwrap_or(0) == 0 {
            return Err(invalid());
        }

        Ok(Self {
            records,
            vpstate_records,
            boost_record,
            initial_id: 0xf - initial_level,
        })
    }

    pub fn initial_id(&self) -> u8 {
        self.initial_id
    }

    /// The performance engine indexes the enabled states in ROM order.
    pub fn highest_target(&self) -> u32 {
        self.records
            .iter()
            .filter(|record| record[0] != u8::MAX)
            .count() as u32
            - 1
    }

    pub fn state_by_id(&self, id: u8) -> Option<Pstate> {
        let level = 0xfu8.checked_sub(id)?;
        let index = self.records.iter().position(|record| record[0] == level)?;
        self.state(index as u8)
    }

    /// Index the original table, whose reserved rows still occupy a slot.
    pub fn state(&self, rom_index: u8) -> Option<Pstate> {
        let record = self.records.get(usize::from(rom_index))?;
        if record[0] == u8::MAX {
            return None;
        }
        let (nominal, min, max) = decode_bounds(record, CLOCK_DOMAINS);
        Some(Pstate {
            id: 0xf - record[0],
            clocks: core::array::from_fn(|domain| {
                let (nominal_mhz, min_mhz, max_mhz) = decode_bounds(record, domain);
                ClockBounds {
                    nominal_mhz,
                    min_mhz,
                    max_mhz,
                }
            }),
            pcie: PcieBounds { nominal, min, max },
        })
    }

    pub fn pstates(&self) -> impl Iterator<Item = Pstate> + '_ {
        (0..self.records.len()).filter_map(|i| self.state(i as u8))
    }

    pub fn count(&self) -> usize {
        self.records
            .iter()
            .filter(|record| record[0] != u8::MAX)
            .count()
    }

    /// Decode a 4-byte packed `(nominal_mhz, min_mhz)` domain entry from
    /// VPState `P+0x38` (`_nv013055rm`). Returns `None` for disabled rows or
    /// zero entries.
    pub fn vpstate_domain_bounds(
        &self,
        vpstate_index: u8,
        domain_slot: usize,
    ) -> Option<(u8, u16, u16)> {
        if domain_slot >= VPSTATE_DOMAINS {
            return None;
        }
        let record = self.vpstate_records.get(usize::from(vpstate_index))?;
        if record[0] == u8::MAX {
            return None;
        }
        let pstate_id = 0xfu8.checked_sub(record[0])?;
        let offset = 1 + domain_slot * VPSTATE_DOMAIN_BYTES;
        let packed = u32::from_le_bytes([
            record[offset],
            record[offset + 1],
            record[offset + 2],
            record[offset + 3],
        ]);
        let nominal = (packed & FREQUENCY_MASK) as u16;
        let min = ((packed >> 14) & FREQUENCY_MASK) as u16;
        (nominal != 0 || min != 0).then_some((pstate_id, nominal, min))
    }

    /// Return the requested base clock in a slot of the selected boost row.
    pub fn boost_clock(&self, clock_slot: usize) -> Option<BoostClock> {
        if clock_slot >= BASE_CLOCK_SLOTS {
            return None;
        }
        let offset = 1 + clock_slot * BASE_CLOCK_SLOT_BYTES + 2;
        let value = u16::from_le_bytes([self.boost_record[offset], self.boost_record[offset + 1]]);
        (value != 0).then_some(BoostClock {
            pstate_id: 0xf - self.boost_record[0],
            frequency_mhz: u32::from(value) * 4,
        })
    }

    /// Return the nominal clock in a 4-byte VPState domain slot of the selected
    /// boost row using `_nv013055rm`'s 14-bit encoding (`packed & 0x3fff`).
    pub fn boost_vpstate_clock(&self, domain_slot: usize) -> Option<BoostClock> {
        if domain_slot >= VPSTATE_DOMAINS {
            return None;
        }
        let pstate_id = 0xfu8.checked_sub(self.boost_record[0])?;
        let offset = 1 + domain_slot * VPSTATE_DOMAIN_BYTES;
        let packed = u32::from_le_bytes([
            self.boost_record[offset],
            self.boost_record[offset + 1],
            self.boost_record[offset + 2],
            self.boost_record[offset + 3],
        ]);
        let nominal = (packed & FREQUENCY_MASK) as u16;
        (nominal != 0).then_some(BoostClock {
            pstate_id,
            frequency_mhz: u32::from(nominal),
        })
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;

    #[test]
    #[ignore = "requires the board ROM and a transition descriptor log from NVIDIA's driver"]
    fn stock_board_pstate_clock_bounds() {
        let rom = std::fs::read(std::env::var_os("GP107_BOARD_ROM").unwrap()).unwrap();
        let capture =
            std::fs::read_to_string(std::env::var_os("GP107_STOCK_CLOCK_DESCRIPTORS").unwrap())
                .unwrap();
        let pstates = ClockPstates::from_rom(&rom).unwrap();
        assert_eq!(pstates.highest_target(), 3);
        let mut phases = capture.split("clock apply target=").skip(1);
        let mut next_phase = || {
            let phase = phases.next().unwrap();
            let mut words = phase
                .lines()
                .skip(1)
                .filter_map(|line| line.split_once(':'))
                .flat_map(|(_, data)| data.split_whitespace())
                .map(|word| u32::from_str_radix(word.trim_start_matches("0x"), 16).unwrap());
            let index = u8::try_from(words.next().unwrap()).unwrap();
            let _ = words.next().unwrap();
            let _ = words.next().unwrap();
            assert_eq!(words.next(), Some(0x1ff));
            let frequencies: [u32; CLOCK_DOMAINS] = core::array::from_fn(|_| words.next().unwrap());
            (index, frequencies, words.next().unwrap())
        };

        let (boot_index, boot_khz, boot_pcie) = next_phase();
        let boot = pstates.state(boot_index).unwrap();
        assert_eq!(boot.id, 8);
        assert_eq!(boot.id, pstates.initial_id());
        assert_eq!(
            boot.clocks.map(|clock| u32::from(clock.min_mhz) * 1000),
            boot_khz
        );
        assert_eq!(u32::from(boot.pcie.min), boot_pcie);

        let (active_index, active_khz, active_pcie) = next_phase();
        let active = pstates.state(active_index).unwrap();
        assert_eq!(active.id, 0);
        assert_eq!(active.clocks[0].max_mhz, 3088);
        assert_eq!(
            u32::from(active.clocks[2].nominal_mhz) * 1000,
            active_khz[2]
        );
        assert_eq!(u32::from(active.clocks[7].max_mhz) * 1000, active_khz[7]);
        assert_eq!(u32::from(active.pcie.nominal), active_pcie);

        let (reset_index, reset_khz, reset_pcie) = next_phase();
        assert_eq!(reset_index, boot_index);
        assert_eq!(
            boot.clocks.map(|clock| u32::from(clock.nominal_mhz) * 1000),
            reset_khz,
        );
        assert_eq!(u32::from(boot.pcie.nominal), reset_pcie);
        assert!(pstates.state(3).is_none());
        assert!(pstates.state(6).is_none());
        assert_eq!(
            pstates.boost_clock(0),
            Some(BoostClock {
                pstate_id: active.id,
                frequency_mhz: 2428,
            }),
        );
        assert_eq!(pstates.boost_clock(1), None);
    }

    #[test]
    fn gp106_translated_pstates_and_0x10_vpstate_header() {
        let mut rom = std::vec![0u8; 0x500];
        rom[0..6].copy_from_slice(&[0xff, 0xb8, b'B', b'I', b'T', 0x00]);
        rom[8] = 12;
        rom[9] = 6;
        rom[10] = 1;
        let sum = rom[0..12].iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
        rom[11] = sum.wrapping_neg();
        rom[12..18].copy_from_slice(&[b'P', 2, 0x40, 0, 0x20, 0]);
        // P+0x00 -> raw 0x104 (+0x100 -> 0x204), P+0x38 -> raw 0x200 (+0x100 -> 0x300)
        rom[0x20..0x24].copy_from_slice(&0x104u32.to_le_bytes());
        rom[0x58..0x5c].copy_from_slice(&0x200u32.to_le_bytes());

        // P-state table: 2 entries (P8 level=7, P0 level=15), initial_level=7 (P8)
        let ps = 0x204;
        rom[ps..ps + 10].copy_from_slice(&[0x50, 10, 3, 2, 6, 9, 0, 7, 0, 0]);
        let encode_domain = |dst: &mut [u8], nom: u16, min: u16, max: u16| {
            dst[0..2].copy_from_slice(&nom.to_le_bytes());
            let lim = u32::from(min) | (u32::from(max) << 14);
            dst[2..6].copy_from_slice(&lim.to_le_bytes());
        };
        // Row 0: P8, MCLK (domain 2) = 405 MHz
        rom[ps + 10] = 7;
        encode_domain(
            &mut rom[ps + 10 + 3 + 2 * 6..ps + 10 + 3 + 3 * 6],
            405,
            405,
            405,
        );
        // Row 1: P0, MCLK (domain 2) = 4004 MHz
        rom[ps + 10 + PSTATE_BYTES] = 15;
        encode_domain(
            &mut rom[ps + 10 + PSTATE_BYTES + 3 + 2 * 6..ps + 10 + PSTATE_BYTES + 3 + 3 * 6],
            4004,
            4004,
            4004,
        );

        // VPState table with 0x10-byte header
        let vp = 0x300;
        rom[vp..vp + 0x10].copy_from_slice(&[
            0x20, 0x10, 1, 2, 4, 10, 0, 1, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0xff,
        ]);
        // Entry 0: P0, slot 0 = 3012 MHz (min 753*4)
        rom[vp + 0x10] = 15;
        rom[vp + 0x10 + 1..vp + 0x10 + 5].copy_from_slice(&[0xc4, 0x0b, 0xf1, 0x02]);
        // Entry 1: P0, slot 0 = 3417 MHz (packed 14-bit)
        rom[vp + 0x10 + BASE_CLOCK_RECORD_BYTES] = 15;
        let packed = 3417u32 | (3417u32 << 14);
        rom[vp + 0x10 + BASE_CLOCK_RECORD_BYTES + 1..vp + 0x10 + BASE_CLOCK_RECORD_BYTES + 5]
            .copy_from_slice(&packed.to_le_bytes());
        crate::gpu::rom_bit::relocate_test_bit_header(&mut rom);

        // The GP107 entry point (no translation, 0x12 header) rejects this GP106-shaped
        // table; on this layout the header-size check is what trips.
        assert_eq!(
            ClockPstates::from_rom(&rom).err(),
            Some(NvStatus::NOT_SUPPORTED)
        );
        assert_eq!(
            ClockPstates::from_rom_translated(&rom, (0x100, 0x100), VpstateHeaderVersion::Len0x12)
                .err(),
            Some(NvStatus::NOT_SUPPORTED)
        );
        let pstates =
            ClockPstates::from_rom_translated(&rom, (0x100, 0x100), VpstateHeaderVersion::Len0x10)
                .unwrap();
        assert_eq!(pstates.initial_id(), 8);
        assert_eq!(pstates.count(), 2);
        assert_eq!(pstates.state_by_id(8).unwrap().clocks[2].nominal_mhz, 405);
        assert_eq!(pstates.state_by_id(0).unwrap().clocks[2].nominal_mhz, 4004);
        assert_eq!(
            pstates.boost_clock(0),
            Some(BoostClock {
                pstate_id: 0,
                frequency_mhz: 3012,
            })
        );
        assert_eq!(pstates.vpstate_domain_bounds(1, 0), Some((0, 3417, 3417)));
    }
}
