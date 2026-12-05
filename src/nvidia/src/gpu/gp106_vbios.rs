//! GP106 full VBIOS image through the BAR0 PROM window (read-only).
//!
//! The source-3 (PROM) branch of 580's `_nv059933rm` as GP106 binds it
//! (chip HAL 0x20, RM HAL 2): capacity `_nv059974rm` = 0x40000, PROM
//! eligibility `_nv057325rm` = true, GPU+2120 +300 prehook `_nv052404rm` = 0.
//! The read path `_nv054392rm` (source 3) is BAR0 `0x300000 + offset` reads
//! only; 580 neither toggles a ROM shadow nor writes any register for it.
//!
//! Order, as [`super::rom_acquire`]'s `prom_stage` reproduces it for GV100:
//! fresh image list `_nv060125rm` (NPDE-aware, so the walk continues past an
//! EFI image whose PCIR says "last" into the code-type-0xe0 expansion image);
//! byte count = last image offset + length, or the whole capacity when the
//! list is invalid (0x25); copy base `_nv059939rm` (NVGI/IFR aware); aligned
//! copy; `rom_validate::validate` with source flags 0x21.
//!
//! Table pointers in the copied image are then read as 580's OBJVBIOS
//! getters do (`_nv059988rm`, `_nv060093rm`, ...): a pointer above
//! OBJVBIOS+1250 moves by OBJVBIOS+124c ([`super::gr_level::vbios_expansion`]).
use super::{
    gr_level::VbiosExpansion,
    registers::RegisterIo,
    rom::PromSelection,
    rom_bit,
    rom_prom::{self, Reader},
    rom_validate,
};
use nv_rs_abi::NvStatus;

/// Source flags `_nv059933rm` passes for PROM (PCI id match | checksum).
pub const PROM_SOURCE_FLAGS: u32 = 0x21;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Prom(rom_prom::Error),
    /// Byte count outside the selected capacity or alignment.
    Length(NvStatus),
    /// No PCI expansion ROM signature at the copy base (580: status 0xffff).
    NoImage,
    /// The caller's buffer is smaller than the byte count.
    Buffer,
    Validation(rom_validate::SafetyError),
}

/// Summary of a copy. Kept small and by-value-cheap: the kernel object may
/// not call `memcpy`, so the image list itself never leaves [`acquire`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Acquired {
    /// Bytes copied into the buffer, from the copy base.
    pub bytes: usize,
    /// PROM offset of the first PCI image (non-zero behind an NVGI/IFR header).
    pub base: u32,
    /// Images in the PROM walk; 0 when 580 would record 0x25 for the list.
    pub images: u8,
    /// Code types of the first four images.
    pub code_types: [u8; 4],
    /// PCIR vendor/device dword of the first image equals `packed_pci`
    /// (the 0x20 source-flag check of `rom_validate::validate`).
    pub pci_match: bool,
    /// (OBJVBIOS+124c, OBJVBIOS+1250) for table pointer translation.
    pub pointers: (u32, u32),
}

/// Copy the full image. Reads only; `buffer` should hold
/// `selection.max_bytes()`. `packed_pci` is `device << 16 | vendor`. The
/// full PROM validator ([`validate`]) is a separate, CPU-only step.
pub fn acquire<I: RegisterIo>(
    selection: PromSelection,
    io: &mut I,
    buffer: &mut [u8],
    packed_pci: u32,
) -> Result<Acquired, Error> {
    // Streamed: 580 keeps an allocated node per image (`_nv060125rm`), so no image count
    // limit applies here; the walk stays bounded by offset progress and the PROM window.
    let mut images = 0usize;
    let mut code_types = [0u8; 4];
    let mut end = None;
    let mut expansion = VbiosExpansion::default();
    let walk = Reader::new(selection, io).descriptors_with(None, |d| {
        if let Some(slot) = code_types.get_mut(images) {
            *slot = d.code_type;
        }
        images += 1;
        end = Some(
            d.relative_offset
                .checked_add(d.bytes)
                .ok_or(rom_prom::Error::Bounds)?,
        );
        expansion.push(d.relative_offset, d.bytes, d.code_type);
        Ok(())
    });
    match walk {
        Ok(_) => {}
        // No valid image chain: copy the whole selected capacity, as before.
        Err(rom_prom::Error::InvalidData(_)) => {
            images = 0;
            code_types = [0; 4];
            end = None;
            expansion = VbiosExpansion::default();
        }
        Err(error) => return Err(Error::Prom(error)),
    }
    let bytes = match end {
        Some(end) => end as usize,
        None => selection.max_bytes(),
    };
    selection.validate_length(bytes).map_err(Error::Length)?;
    let target = buffer.get_mut(..bytes).ok_or(Error::Buffer)?;
    let base = Reader::new(selection, io)
        .copy_base()
        .map_err(Error::Prom)?
        .ok_or(Error::NoImage)?;
    selection
        .capture_range(io, base, target)
        .map_err(Error::Length)?;
    let pcir = target.get(0x18..0x1a).map_or(usize::MAX, |w| {
        usize::from(u16::from_le_bytes([w[0], w[1]]))
    });
    let pci_match = pcir
        .checked_add(4)
        .and_then(|at| target.get(at..at.checked_add(4)?))
        .is_some_and(|d| u32::from_le_bytes([d[0], d[1], d[2], d[3]]) == packed_pci);
    let pointers = expansion.finish();
    Ok(Acquired {
        bytes,
        base,
        images: images.min(usize::from(u8::MAX)) as u8,
        code_types,
        pci_match,
        pointers,
    })
}

/// `rom_validate::validate` with the PROM source flags (0x21, platform byte
/// 0x92b false on this desktop board): OK, or the status 580 rejects the
/// PROM candidate with.
pub fn validate(image: &[u8], packed_pci: u32) -> Result<NvStatus, Error> {
    rom_validate::validate(image, packed_pci, PROM_SOURCE_FLAGS, false, [0; 0x58])
        .map(|v| v.status)
        .map_err(Error::Validation)
}

/// A Perf ('P', version 2) token table pointer at token byte `field`,
/// translated as 580's getters do. `None` without such a token or pointer.
pub fn perf_table(image: &[u8], pointers: (u32, u32), field: usize) -> Option<u32> {
    token_table(image, pointers, rom_bit::BitTokenId::Perf, field)
}

/// A table pointer from any BIT token's data, translated as 580's getters do.
pub fn token_table(
    image: &[u8],
    (expansion_124c, base_1250): (u32, u32),
    token: rom_bit::BitTokenId,
    field: usize,
) -> Option<u32> {
    let bit = rom_bit::locate(image, 0).ok()?;
    if bit.status != NvStatus::OK {
        return None;
    }
    let token = rom_bit::find_bit_token(image, bit.offset, token).ok()??;
    if field + 4 > usize::from(token.data_size) {
        return None;
    }
    let at = (token.data_ptr as usize).checked_add(field)?;
    let pointer = u32::from_le_bytes(image.get(at..at + 4)?.try_into().ok()?);
    if pointer == 0 {
        return None;
    }
    Some(if pointer > base_1250 {
        pointer.wrapping_add(expansion_124c)
    } else {
        pointer
    })
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::gpu::RuntimeVariant;
    use std::vec::Vec;

    /// A PROM holding `flash` at offset 0; reads past it return the BAR0
    /// pattern of an absent register, writes are a test failure.
    struct Prom<'a> {
        flash: &'a [u8],
        reads: usize,
    }
    impl RegisterIo for Prom<'_> {
        fn read32(&mut self, offset: u32) -> Result<u32, NvStatus> {
            self.reads += 1;
            let at = (offset - crate::gpu::rom::PROM_BASE) as usize;
            Ok(self
                .flash
                .get(at..at + 4)
                .map_or(0xbad0_ac00, |b| u32::from_le_bytes(b.try_into().unwrap())))
        }
        fn write32(&mut self, _: u32, _: u32) -> Result<(), NvStatus> {
            panic!("PROM acquisition must not write registers")
        }
    }

    fn image(code_type: u8, blocks: u16, pcir_last: bool, npde_last: bool) -> Vec<u8> {
        let mut data = std::vec![0u8; usize::from(blocks) * 512];
        data[0] = 0x55;
        data[1] = 0xaa;
        data[0x18..0x1a].copy_from_slice(&0x40u16.to_le_bytes());
        data[0x40..0x44].copy_from_slice(b"PCIR");
        data[0x44..0x48].copy_from_slice(&0x1c03_10deu32.to_le_bytes());
        data[0x4a..0x4c].copy_from_slice(&0x18u16.to_le_bytes());
        data[0x50..0x52].copy_from_slice(&blocks.to_le_bytes());
        data[0x54] = code_type;
        data[0x55] = if pcir_last { 0x80 } else { 0 };
        // NPDE at (0x40 + 0x18 + 0xf) & !0xf = 0x60, length 0xc.
        data[0x60..0x64].copy_from_slice(b"NPDE");
        data[0x64..0x66].copy_from_slice(&0x101u16.to_le_bytes());
        data[0x66..0x68].copy_from_slice(&0xcu16.to_le_bytes());
        data[0x68..0x6a].copy_from_slice(&blocks.to_le_bytes());
        data[0x6a] = if npde_last { 0x80 } else { 0 };
        let sum = data.iter().fold(0u8, |s, b| s.wrapping_add(*b));
        let last = data.len() - 1;
        data[last] = 0u8.wrapping_sub(sum);
        data
    }

    #[test]
    fn walks_past_the_efi_image_and_translates_pointers() {
        // Legacy (8 blocks), EFI (PCIR last, NPDE not last), expansion 0xe0.
        let mut flash = image(0, 8, false, false);
        flash.extend(image(3, 4, true, false));
        flash.extend(image(0xe0, 4, true, true));
        flash.resize(0x8000, 0xff);
        let selection = PromSelection::select(0x13, 6, RuntimeVariant::PfMonolithic).unwrap();
        let mut io = Prom {
            flash: &flash,
            reads: 0,
        };
        let mut buffer = std::vec![0u8; selection.max_bytes()];
        let got = acquire(selection, &mut io, &mut buffer, 0x1c03_10de).unwrap();
        assert_eq!(got.bytes, 16 * 512);
        assert_eq!(got.base, 0);
        assert_eq!(got.images, 3);
        assert_eq!(got.code_types, [0, 3, 0xe0, 0]);
        assert!(got.pci_match);
        assert_eq!(
            validate(&buffer[..got.bytes], 0x1c03_10de),
            Ok(NvStatus::OK)
        );
        assert_eq!(&buffer[..got.bytes], &flash[..got.bytes]);
        // 124c = 0xe0 image offset (12 blocks) - legacy length (8 blocks).
        assert_eq!(got.pointers, (4 * 512, 8 * 512));
        assert!(io.reads > 0);
    }

    // [HW-own] The GTX 1060 board ROM has more than four images; a fixed four-entry list
    // failed with Capacity (note 4c4701ec = 0x05000000). 580's list has no fixed bound.
    #[test]
    fn walks_more_than_four_images() {
        let mut flash = image(0, 8, false, false);
        flash.extend(image(3, 4, true, false));
        flash.extend(image(0xe0, 4, false, false));
        flash.extend(image(0xe0, 2, false, false));
        flash.extend(image(3, 2, false, false));
        flash.extend(image(0xe0, 2, true, true));
        flash.resize(0x8000, 0xff);
        let selection = PromSelection::select(0x13, 6, RuntimeVariant::PfMonolithic).unwrap();
        let mut io = Prom {
            flash: &flash,
            reads: 0,
        };
        let mut buffer = std::vec![0u8; selection.max_bytes()];
        let got = acquire(selection, &mut io, &mut buffer, 0x1c03_10de).unwrap();
        assert_eq!(got.images, 6);
        assert_eq!(got.bytes, 22 * 512);
        assert_eq!(got.code_types, [0, 3, 0xe0, 0xe0]);
        assert_eq!(&buffer[..got.bytes], &flash[..got.bytes]);
        // First 0xe0 image at 12 blocks, legacy image 8 blocks.
        assert_eq!(got.pointers, (4 * 512, 8 * 512));
    }

    #[test]
    fn missing_signature_publishes_nothing() {
        let flash = std::vec![0xffu8; 0x1000];
        let selection = PromSelection::select(0x13, 6, RuntimeVariant::PfMonolithic).unwrap();
        let mut io = Prom {
            flash: &flash,
            reads: 0,
        };
        let mut buffer = std::vec![0u8; selection.max_bytes()];
        assert!(acquire(selection, &mut io, &mut buffer, 0x1c03_10de).is_err());
    }
}
