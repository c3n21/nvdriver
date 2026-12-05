//! VBIOS DCB 4.x board display-output and connector enumeration (Issue #189).
//!
//! Walks the VBIOS DCB header and 8-byte device entry table using the 580-parity
//! decoders in [`super::rom_dcb`] (`_nv000066rm`, `_nv021849rm`, `_nv060138rm`),
//! optionally pairing each display output with its physical connector entry from
//! the DCB connector table.

use super::chip_arch::ArchFamily;
use super::display::{display_channels::ctrl, DisplayProfile};
use super::rom_dcb::{self, Dcb4xDeviceEntry, DcbConnectorEntry, DcbDeviceType};
use nv_rs_abi::NvStatus;

/// Maximum outputs tracked per display head group (matches `NVKMS_MAX_CONNECTORS_PER_DISP`).
pub const MAX_BOARD_OUTPUTS: usize = 16;

/// `NV_ERR_BUFFER_TOO_SMALL` (0x03) — DCB contains more outputs than `MAX_BOARD_OUTPUTS`.
pub const NV_ERR_BUFFER_TOO_SMALL: NvStatus = NvStatus(0x03);
/// `NV_ERR_INVALID_DATA` (0x25) — malformed DCB header, signature, or entry size.
pub const NV_ERR_INVALID_DATA: NvStatus = NvStatus(0x25);
/// `NV_ERR_INVALID_OFFSET` (0x37) — DCB offset or table extends past the VBIOS image.
pub const NV_ERR_INVALID_OFFSET: NvStatus = NvStatus(0x37);
/// `NV_ERR_INVALID_STATE` (0x40) — DCB claims a display head beyond the silicon profile.
pub const NV_ERR_INVALID_STATE: NvStatus = NvStatus(0x40);

/// DCB 4.x signature (`"DCBN"` / `0x4edcbdcb`).
const DCB_SIGNATURE: u32 = 0x4edc_bdcb;

/// One enumerated physical display output on a board.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayOutput {
    pub entry: Dcb4xDeviceEntry,
    pub connector: Option<DcbConnectorEntry>,
}

impl DisplayOutput {
    pub const fn device_type(&self) -> Option<DcbDeviceType> {
        self.entry.device_type()
    }

    pub const fn is_dp(&self) -> bool {
        matches!(self.entry.device_type(), Some(DcbDeviceType::Dp))
    }

    pub const fn is_tmds(&self) -> bool {
        matches!(self.entry.device_type(), Some(DcbDeviceType::Tmds))
    }

    pub const fn is_lvds(&self) -> bool {
        matches!(self.entry.device_type(), Some(DcbDeviceType::Lvds))
    }
}

/// Complete set of physical display outputs enumerated from a board's VBIOS DCB table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoardOutputs {
    outputs: [Option<DisplayOutput>; MAX_BOARD_OUTPUTS],
    count: usize,
    distinct_connectors: usize,
}

impl BoardOutputs {
    /// Empty (headless) board output set.
    pub const fn headless() -> Self {
        Self {
            outputs: [None; MAX_BOARD_OUTPUTS],
            count: 0,
            distinct_connectors: 0,
        }
    }

    /// Returns `true` when the board has zero physical display outputs (e.g. datacenter SKU).
    pub const fn is_headless(&self) -> bool {
        self.count == 0
    }

    /// Number of enumerated DCB display device entries.
    pub const fn output_count(&self) -> usize {
        self.count
    }

    /// Number of distinct physical connector indices referenced by the board's outputs.
    pub const fn connector_count(&self) -> usize {
        self.distinct_connectors
    }

    /// Returns the `index`-th enumerated output, if present.
    pub const fn get(&self, index: usize) -> Option<DisplayOutput> {
        if index < self.count {
            self.outputs[index]
        } else {
            None
        }
    }

    /// Enumerates all display outputs from `image` starting at `dcb_offset`.
    ///
    /// Matches stock 580.178.04 DCB 4.x parsing (`_nv000066rm` + `_nv021849rm`):
    /// - Rejects out-of-bounds offsets with [`NV_ERR_INVALID_OFFSET`].
    /// - Rejects invalid DCB versions, signatures (`!= 0x4edcbdcb`), or non-8-byte
    ///   device entries with [`NV_ERR_INVALID_DATA`].
    /// - Skips `Dcb4xDeviceEntry::is_skip()` (`dev_type == 0xf`) entries and
    ///   terminates cleanly on `Dcb4xDeviceEntry::is_eol()` (`dev_type == 0xe`) or
    ///   an all-zero path word (`raw_path == 0`).
    /// - Optionally decodes the DCB connector table when present and pairs each
    ///   output's `connector_index` with its [`DcbConnectorEntry`].
    pub fn enumerate(image: &[u8], dcb_offset: u32) -> Result<Self, NvStatus> {
        if (dcb_offset as usize) >= image.len() {
            return Err(NV_ERR_INVALID_OFFSET);
        }
        let mut hdr = [0u8; 60];
        let st = rom_dcb::parse_header(image, dcb_offset, &mut hdr)
            .map_err(|_| NV_ERR_INVALID_OFFSET)?;
        if st == NV_ERR_INVALID_OFFSET {
            return Err(NV_ERR_INVALID_OFFSET);
        }
        if st != NvStatus::OK {
            return Err(NV_ERR_INVALID_DATA);
        }
        let sig = u32::from_le_bytes([hdr[12], hdr[13], hdr[14], hdr[15]]);
        if sig != DCB_SIGNATURE {
            return Err(NV_ERR_INVALID_DATA);
        }
        let hdr_len = u32::from_le_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]) as usize;
        let entry_count = usize::from(hdr[4]);
        let entry_size = usize::from(hdr[5]);
        if entry_count > 0 && entry_size != 8 {
            return Err(NV_ERR_INVALID_DATA);
        }

        // Optional DCB 4.x connector table pointer (DCB header bytes 20..22 -> values[11] -> hdr[36..40]).
        let conn_ptr = u32::from_le_bytes([hdr[36], hdr[37], hdr[38], hdr[39]]) as usize;
        let connectors = parse_connector_table(image, conn_ptr);

        let entries_start = (dcb_offset as usize)
            .checked_add(hdr_len)
            .ok_or(NV_ERR_INVALID_OFFSET)?;

        let mut out = Self::headless();
        let mut seen_conn_mask: u16 = 0;

        for i in 0..entry_count {
            let off = entries_start
                .checked_add(i.saturating_mul(8))
                .ok_or(NV_ERR_INVALID_OFFSET)?;
            let end = off.checked_add(8).ok_or(NV_ERR_INVALID_OFFSET)?;
            let slice = image.get(off..end).ok_or(NV_ERR_INVALID_OFFSET)?;
            let raw_path = u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]);
            let raw_caps = u32::from_le_bytes([slice[4], slice[5], slice[6], slice[7]]);
            if raw_path == 0 {
                break;
            }
            let entry = Dcb4xDeviceEntry::decode(raw_path, raw_caps);
            if entry.is_eol() {
                break;
            }
            if entry.is_skip() {
                continue;
            }
            if out.count >= MAX_BOARD_OUTPUTS {
                return Err(NV_ERR_BUFFER_TOO_SMALL);
            }
            let conn = connectors
                .get(usize::from(entry.connector_index))
                .copied()
                .flatten();
            out.outputs[out.count] = Some(DisplayOutput {
                entry,
                connector: conn,
            });
            out.count += 1;
            if entry.connector_index < 16 {
                seen_conn_mask |= 1u16 << entry.connector_index;
            }
        }
        out.distinct_connectors = seen_conn_mask.count_ones() as usize;
        Ok(out)
    }

    /// Verifies that no enumerated output claims a head index `>= profile.max_heads`.
    pub fn validate_heads(&self, profile: &DisplayProfile) -> Result<(), NvStatus> {
        let allowed_mask: u8 = if profile.max_heads >= 8 {
            0xff
        } else {
            (1u8 << profile.max_heads).wrapping_sub(1)
        };
        for output in self.outputs.iter().take(self.count).flatten() {
            if (output.entry.head_mask & !allowed_mask) != 0 {
                return Err(NV_ERR_INVALID_STATE);
            }
        }
        Ok(())
    }
}

/// One connector record after stock-style DCB connector classification and association.
/// `location` is the normalized connector location, not the device path location.
#[derive(Clone, Copy, Debug)]
pub struct EvoConnector {
    pub index: u32,
    pub kind: u32,
    pub location: u32,
}

/// One initialized physical display object backed by a DCB path. The path's
/// ordinal and connector index are **not** RM display IDs.
#[derive(Clone, Copy, Debug)]
pub struct EvoOutput<'a> {
    pub dcb_index: usize,
    pub display_id: u32,
    /// Value of the initialized DFP/CRT object field at +0xc0 in `_nv025654rm`.
    pub rm_type: u32,
    /// Object head compatibility intersected with the GPU routing mask.
    pub head_mask: u32,
    /// Consecutive connector records in the order stored on this object.
    pub connectors: &'a [EvoConnector],
}

/// Borrowed, offline view of the initialized Pascal EVO NV0073 query inputs.
/// The provider resolves `subDeviceInstance` and projects DCB paths into RM
/// objects before calling this code. In particular, a raw `BoardOutputs` does
/// not provide the HAL visibility mask, connector associations or head state.
pub struct PascalEvoDcb<'a> {
    pub board: &'a BoardOutputs,
    pub outputs: &'a [EvoOutput<'a>],
    pub supported_mask: u32,
    pub connector_table_version: Option<u32>,
    /// The ROM property queried by the connector handler is 0xc (internal eDP).
    pub internal_edp: bool,
    pub num_heads: u32,
    pub available_head_mask: u32,
    pub active_head_mask: u32,
}

impl PascalEvoDcb<'_> {
    /// Returns `None` for unrelated controls or another display HAL. Does not
    /// read hardware, probe HPD, or modify the display engine state.
    #[inline(never)]
    pub fn control(
        &self,
        family: ArchFamily,
        display_ip: u32,
        cmd: u32,
        params: &mut [u8],
    ) -> Option<NvStatus> {
        use ctrl::*;

        if family != ArchFamily::Pascal || display_ip & 0xffff_0000 != 0x0208_0000 {
            return None;
        }
        let size = match cmd {
            NV0073_CTRL_CMD_SYSTEM_GET_SUPPORTED
            | NV0073_CTRL_CMD_SYSTEM_GET_NUM_HEADS
            | NV0073_CTRL_CMD_SPECIFIC_GET_TYPE => 12,
            NV0073_CTRL_CMD_SPECIFIC_GET_ALL_HEAD_MASK => 8,
            NV0073_CTRL_CMD_SPECIFIC_GET_CONNECTOR_DATA => 72,
            _ => return None,
        };
        const INVALID_ARGUMENT: NvStatus = NvStatus(0x1f);
        if params.len() != size {
            return Some(INVALID_ARGUMENT);
        }
        let arg = u32::from_le_bytes([params[4], params[5], params[6], params[7]]);
        let head_range = 1u32
            .checked_shl(self.num_heads)
            .unwrap_or(0)
            .wrapping_sub(1);
        match cmd {
            NV0073_CTRL_CMD_SYSTEM_GET_SUPPORTED => {
                // _nv025654rm: HAL visibility mask, then mask of low-type objects.
                let mut low_type = 0;
                for output in self.outputs {
                    if output.rm_type <= 0xe {
                        low_type |= output.display_id;
                    }
                }
                write_evo_word(params, 4, self.supported_mask);
                write_evo_word(params, 8, self.supported_mask & low_type);
            }
            NV0073_CTRL_CMD_SYSTEM_GET_NUM_HEADS => {
                let count = if arg & 1 == 0 {
                    self.num_heads
                } else {
                    DisplayProfile::count_heads(self.num_heads, self.active_head_mask, true)
                };
                write_evo_word(params, 8, count);
            }
            NV0073_CTRL_CMD_SPECIFIC_GET_ALL_HEAD_MASK => {
                write_evo_word(params, 4, self.available_head_mask & head_range);
            }
            NV0073_CTRL_CMD_SPECIFIC_GET_TYPE => {
                let Some(output) = self.lookup(arg).and_then(|o| self.board.get(o.dcb_index))
                else {
                    return Some(INVALID_ARGUMENT);
                };
                let kind = match output.device_type() {
                    Some(DcbDeviceType::Crt) => 1,
                    Some(DcbDeviceType::Tmds | DcbDeviceType::Dp) => 2,
                    _ => 0,
                };
                write_evo_word(params, 8, kind);
                if kind == 0 {
                    return Some(INVALID_ARGUMENT);
                }
            }
            NV0073_CTRL_CMD_SPECIFIC_GET_CONNECTOR_DATA => {
                return Some(self.connector_data(arg, params));
            }
            _ => return None,
        }
        Some(NvStatus::OK)
    }

    fn lookup(&self, id: u32) -> Option<&EvoOutput<'_>> {
        if !id.is_power_of_two() {
            return None;
        }
        self.outputs.iter().find(|output| output.display_id == id)
    }

    #[inline(never)]
    fn connector_data(&self, id: u32, params: &mut [u8]) -> NvStatus {
        const INVALID_ARGUMENT: NvStatus = NvStatus(0x1f);
        if id & self.supported_mask == 0 {
            return INVALID_ARGUMENT;
        }
        let Some(output) = self.lookup(id) else {
            return INVALID_ARGUMENT;
        };
        if output.connectors.len() > 4 {
            return INVALID_ARGUMENT;
        }
        write_evo_word(params, 8, 0);
        write_evo_word(params, 12, output.head_mask);
        if let Some(version) = self.connector_table_version {
            write_evo_word(params, 8, 1);
            write_evo_word(params, 68, version);
            write_evo_word(params, 16, output.connectors.len() as u32);
            for (i, connector) in output.connectors.iter().enumerate() {
                let kind = if self.internal_edp && connector.kind == 0x71 {
                    u32::MAX
                } else {
                    connector.kind
                };
                write_evo_word(params, 20 + i * 12, connector.index);
                write_evo_word(params, 24 + i * 12, kind);
                write_evo_word(params, 28 + i * 12, connector.location);
            }
        }
        NvStatus::OK
    }
}

#[inline(always)]
fn write_evo_word(params: &mut [u8], offset: usize, word: u32) {
    let [a, b, c, d] = word.to_le_bytes();
    params[offset] = a;
    params[offset + 1] = b;
    params[offset + 2] = c;
    params[offset + 3] = d;
}

/// Decodes the optional DCB 4.x connector table (`version`, `hdr_size`, `entry_count`, `entry_size`).
fn parse_connector_table(
    image: &[u8],
    conn_ptr: usize,
) -> [Option<DcbConnectorEntry>; MAX_BOARD_OUTPUTS] {
    let mut table = [None; MAX_BOARD_OUTPUTS];
    if conn_ptr == 0 || conn_ptr.saturating_add(4) > image.len() {
        return table;
    }
    if image[conn_ptr] == 0 {
        return table;
    }
    let hdr_size = usize::from(image[conn_ptr + 1]);
    let count = usize::from(image[conn_ptr + 2]);
    let entry_size = usize::from(image[conn_ptr + 3]);
    if hdr_size < 4 || entry_size != 4 {
        return table;
    }
    let start = match conn_ptr.checked_add(hdr_size) {
        Some(v) => v,
        None => return table,
    };
    for (i, slot) in table.iter_mut().enumerate().take(count) {
        let off = start.saturating_add(i * 4);
        if let Some(b) = image.get(off..off + 4) {
            let entry = DcbConnectorEntry::decode(u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
            if !entry.is_skip() {
                *slot = Some(entry);
            }
        }
    }
    table
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gp106_evo_controls_use_initialized_dcb_and_head_state() {
        let rom = make_dcb41_image(
            &[(dcb_path(6, 9, 15, 0, 4), 0), (dcb_path(2, 9, 15, 0, 4), 0)],
            &[0x46],
        );
        let board = BoardOutputs::enumerate(&rom, 0x40).unwrap();
        let connectors = [EvoConnector {
            index: 0,
            kind: 0x46,
            location: 0,
        }];
        let output = EvoOutput {
            dcb_index: 0,
            display_id: 0x400,
            rm_type: 6,
            head_mask: 0x5,
            connectors: &connectors,
        };
        let evo = PascalEvoDcb {
            board: &board,
            outputs: &[
                output,
                EvoOutput {
                    dcb_index: 1,
                    display_id: 0x800,
                    rm_type: 0xf,
                    ..output
                },
            ],
            supported_mask: 0xc10,
            connector_table_version: Some(0x20),
            internal_edp: false,
            num_heads: 4,
            available_head_mask: 0xd,
            active_head_mask: 0x9,
        };
        let run = |cmd, buf: &mut [u8]| evo.control(ArchFamily::Pascal, 0x0208_0000, cmd, buf);
        let word = |p: &[u8], off| u32::from_le_bytes(p[off..off + 4].try_into().unwrap());
        let mut p = [0xa5; 12];
        assert_eq!(run(0x730107, &mut p), Some(NvStatus::OK));
        assert_eq!((word(&p, 4), word(&p, 8)), (0xc10, 0x400));
        assert_eq!(run(0x730102, &mut p), Some(NvStatus::OK));
        assert_eq!(word(&p, 8), 4);
        p[4] = 1;
        assert_eq!(run(0x730102, &mut p), Some(NvStatus::OK));
        assert_eq!(word(&p, 8), 2);
        assert_eq!(run(0x730287, &mut p[..8]), Some(NvStatus::OK));
        assert_eq!(word(&p, 4), 0xd);
        p[4..8].copy_from_slice(&0x400u32.to_le_bytes());
        assert_eq!(run(0x730240, &mut p), Some(NvStatus::OK));
        assert_eq!(word(&p, 8), 2);
        let mut c = [0xa5; 72];
        c[4..8].copy_from_slice(&0x400u32.to_le_bytes());
        assert_eq!(run(0x730250, &mut c), Some(NvStatus::OK));
        let words = [8, 12, 16, 20, 24, 28, 68].map(|off| word(&c, off));
        assert_eq!(words, [1, 5, 1, 0, 0x46, 0, 0x20]);
        assert_eq!(word(&c, 32), 0xa5a5a5a5);
        c[4..8].copy_from_slice(&0x410u32.to_le_bytes());
        let before = c;
        assert_eq!(run(0x730250, &mut c), Some(NvStatus(0x1f)));
        assert_eq!(c, before);
        p[4..8].copy_from_slice(&0x10u32.to_le_bytes());
        p[8..12].copy_from_slice(&0xa5a5a5a5u32.to_le_bytes());
        assert_eq!(run(0x730240, &mut p), Some(NvStatus(0x1f)));
        assert_eq!(word(&p, 8), 0xa5a5a5a5);
        assert_eq!(run(0x730240, &mut p[..11]), Some(NvStatus(0x1f)));
        assert_eq!(run(0x730108, &mut c), None);
        assert_eq!(run(0x730245, &mut c), None);
        assert_eq!(
            evo.control(ArchFamily::Volta, 0x0208_0000, 0x730250, &mut c),
            None
        );
        assert_eq!(
            evo.control(ArchFamily::Pascal, 0x0207_0000, 0x730250, &mut c),
            None
        );
    }

    #[test]
    #[ignore = "host-only; set GP106_DCB_ROM to a local VBIOS image"]
    fn gp106_dcb_dump() {
        extern crate std;
        use crate::gpu::rom_dcb_factory::{legacy_offset, ImageView};

        let path = std::env::var_os("GP106_DCB_ROM").expect("set GP106_DCB_ROM");
        let rom = std::fs::read(path).expect("read VBIOS image");
        let offset =
            legacy_offset(ImageView::Bytes(&rom), ImageView::MissingObject).expect("locate DCB");
        let board = BoardOutputs::enumerate(&rom, offset).expect("enumerate DCB 4.x");
        std::println!(
            "{} outputs, {} connectors",
            board.output_count(),
            board.connector_count()
        );
        for i in 0..board.output_count() {
            let output = board.get(i).unwrap();
            let path = output.entry;
            std::println!(
                "{i}: {:?} ({:#x}), location {}, I2C/AUX {}, heads {:#x}, OR {:#x}, connector {} type {:02x?}",
                output.device_type(), path.dev_type, path.location, path.i2c_port,
                path.head_mask, path.or_mask, path.connector_index,
                output.connector.map(|c| c.connector_type),
            );
        }
    }

    fn make_dcb41_image(entries: &[(u32, u32)], conn_entries: &[u32]) -> [u8; 512] {
        let mut img = [0u8; 512];
        let dcb_off = 64usize;
        let hdr_len = 25u8;
        let conn_off = 320usize;
        // DCB 4.1 header
        img[dcb_off] = 0x41; // version
        img[dcb_off + 1] = hdr_len; // header size
        img[dcb_off + 2] = entries.len() as u8; // entry count
        img[dcb_off + 3] = 8; // entry size
                              // offset 4..6: I2C table ptr (0)
                              // offset 6..10: signature 0x4edcbdcb
        img[dcb_off + 6..dcb_off + 10].copy_from_slice(&DCB_SIGNATURE.to_le_bytes());
        // offset 20..22: connector table ptr (values[9] in parse_header)
        if !conn_entries.is_empty() {
            img[dcb_off + 20..dcb_off + 22].copy_from_slice(&(conn_off as u16).to_le_bytes());
            img[conn_off] = 0x40;
            img[conn_off + 1] = 4;
            img[conn_off + 2] = conn_entries.len() as u8;
            img[conn_off + 3] = 4;
            for (i, &w) in conn_entries.iter().enumerate() {
                let p = conn_off + 4 + i * 4;
                img[p..p + 4].copy_from_slice(&w.to_le_bytes());
            }
        }
        let start = dcb_off + usize::from(hdr_len);
        for (i, &(path, caps)) in entries.iter().enumerate() {
            let p = start + i * 8;
            img[p..p + 4].copy_from_slice(&path.to_le_bytes());
            img[p + 4..p + 8].copy_from_slice(&caps.to_le_bytes());
        }
        img
    }

    fn dcb_path(dev_type: u32, i2c: u32, head_mask: u32, conn_idx: u32, or_mask: u32) -> u32 {
        (dev_type & 0xf)
            | ((i2c & 0xf) << 4)
            | ((head_mask & 0xf) << 8)
            | ((conn_idx & 0xf) << 12)
            | ((or_mask & 0xf) << 24)
    }

    #[test]
    fn enumerates_four_connector_consumer_card() {
        let entries = [
            (dcb_path(6, 0, 0xf, 0, 0x1), 0x10), // DP on conn 0
            (dcb_path(6, 1, 0xf, 1, 0x2), 0x10), // DP on conn 1
            (dcb_path(6, 2, 0xf, 2, 0x4), 0x10), // DP on conn 2
            (dcb_path(2, 3, 0xf, 3, 0x8), 0x10), // HDMI/TMDS on conn 3
            (0x0000_000e, 0),                    // EOL
        ];
        // Connector types: 0x46 = DP (loc 3, Hotplug C = bit 16), 0x61 = HDMI-A (loc 0, Hotplug A = bit 12)
        let conns = [0x0001_0346, 0x0000_1146, 0x0000_2246, 0x0000_1061];
        let img = make_dcb41_image(&entries, &conns);
        let board = BoardOutputs::enumerate(&img, 64).expect("valid consumer DCB");
        assert!(!board.is_headless());
        assert_eq!(board.output_count(), 4);
        assert_eq!(board.connector_count(), 4);
        let conn0 = board.get(0).unwrap().connector.unwrap();
        assert!(board.get(0).unwrap().is_dp());
        assert_eq!(conn0.connector_type, 0x46);
        assert_eq!(conn0.location, 3);
        assert_eq!(conn0.hotplug_mask, 0x04);
        let conn3 = board.get(3).unwrap().connector.unwrap();
        assert!(board.get(3).unwrap().is_tmds());
        assert_eq!(conn3.connector_type, 0x61);
        assert_eq!(conn3.location, 0);
        assert_eq!(conn3.hotplug_mask, 0x01);
        assert_eq!(
            board.validate_heads(&DisplayProfile::for_family(ArchFamily::Ampere)),
            Ok(())
        );
    }

    #[test]
    fn skips_type_f_and_stops_on_type_e() {
        let entries = [
            (dcb_path(6, 0, 0x1, 0, 0x1), 0x10), // DP
            (0x0000_000f, 0),                    // Skip (0xf)
            (dcb_path(2, 1, 0x2, 1, 0x2), 0x10), // TMDS
            (0x0000_000e, 0),                    // EOL (0xe)
            (dcb_path(6, 2, 0x4, 2, 0x4), 0x10), // After EOL — must not be read
        ];
        let img = make_dcb41_image(&entries, &[]);
        let board = BoardOutputs::enumerate(&img, 64).expect("valid DCB");
        assert_eq!(board.output_count(), 2);
        assert!(board.get(0).unwrap().is_dp());
        assert!(board.get(1).unwrap().is_tmds());
    }

    #[test]
    fn enumerates_headless_datacenter_sku() {
        let entries = [(0x0000_000e, 0)];
        let img = make_dcb41_image(&entries, &[]);
        let board = BoardOutputs::enumerate(&img, 64).expect("valid headless DCB");
        assert!(board.is_headless());
        assert_eq!(board.output_count(), 0);
        assert_eq!(board.connector_count(), 0);
    }

    #[test]
    fn rejects_invalid_offsets_signatures_and_excess_heads() {
        let img = [0u8; 64];
        assert_eq!(
            BoardOutputs::enumerate(&img, 64),
            Err(NV_ERR_INVALID_OFFSET)
        );
        assert_eq!(BoardOutputs::enumerate(&img, 0), Err(NV_ERR_INVALID_DATA));

        // Claim head 3 (bit 3 = 0x8) on a 2-head profile
        let entries = [(dcb_path(6, 0, 0x8, 0, 0x1), 0x10)];
        let img2 = make_dcb41_image(&entries, &[]);
        let board = BoardOutputs::enumerate(&img2, 64).expect("valid DCB");
        let mut two_head = DisplayProfile::for_family(ArchFamily::Volta);
        two_head.max_heads = 2;
        assert_eq!(board.validate_heads(&two_head), Err(NV_ERR_INVALID_STATE));
    }

    #[test]
    fn rejects_output_table_overflow() {
        let mut entries = [(0u32, 0u32); MAX_BOARD_OUTPUTS + 1];
        for (i, slot) in entries.iter_mut().enumerate() {
            *slot = (dcb_path(6, (i & 0xf) as u32, 0x1, 0, 0x1), 0x10);
        }
        let img = make_dcb41_image(&entries, &[]);
        assert_eq!(
            BoardOutputs::enumerate(&img, 64),
            Err(NV_ERR_BUFFER_TOO_SMALL)
        );
    }

    #[test]
    fn ignores_disabled_connector_table_version_zero() {
        let entries = [(dcb_path(6, 0, 0x1, 0, 0x1), 0x10), (0x0000_000e, 0)];
        let conns = [0x0010_0046];
        let mut img = make_dcb41_image(&entries, &conns);
        // DCB 4.x spec: connector table version 0 disables the table.
        img[320] = 0;
        let board = BoardOutputs::enumerate(&img, 64).expect("valid DCB");
        assert_eq!(board.output_count(), 1);
        assert_eq!(board.get(0).unwrap().connector, None);
    }
}
