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
    ccb_entries: [u32; MAX_BOARD_OUTPUTS],
    ccb_count: usize,
    ccb_version: u8,
    dcb_flags_word: u16,
    connector_platform: Option<u32>,
}

impl BoardOutputs {
    /// Empty (headless) board output set.
    pub const fn headless() -> Self {
        Self {
            outputs: [None; MAX_BOARD_OUTPUTS],
            count: 0,
            distinct_connectors: 0,
            ccb_entries: [0; MAX_BOARD_OUTPUTS],
            ccb_count: 0,
            ccb_version: 0,
            dcb_flags_word: 0,
            connector_platform: None,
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
        let mut out = Self::headless();
        out.enumerate_into(image, dcb_offset)?;
        Ok(out)
    }

    /// Enumerates all display outputs in place from `image` starting at `dcb_offset`
    /// without returning a large [`BoardOutputs`] by value on the stack.
    #[inline(never)]
    pub fn enumerate_into(&mut self, image: &[u8], dcb_offset: u32) -> Result<(), NvStatus> {
        if (dcb_offset as usize) >= image.len() {
            return Err(NV_ERR_INVALID_OFFSET);
        }
        let mut hdr = [core::hint::black_box(0u8); 60];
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
        let mut connectors = [core::hint::black_box(None); MAX_BOARD_OUTPUTS];
        let connector_platform = parse_connector_table(image, conn_ptr, &mut connectors);
        let comm_ptr = u32::from_le_bytes([hdr[8], hdr[9], hdr[10], hdr[11]]) as usize;

        let entries_start = (dcb_offset as usize)
            .checked_add(hdr_len)
            .ok_or(NV_ERR_INVALID_OFFSET)?;

        for slot in self.outputs.iter_mut() {
            *slot = core::hint::black_box(None);
        }
        self.count = 0;
        self.distinct_connectors = 0;
        for slot in self.ccb_entries.iter_mut() {
            *slot = core::hint::black_box(0);
        }
        self.dcb_flags_word = u16::from_le_bytes([hdr[40], hdr[41]]);
        self.connector_platform = connector_platform;
        let (ccb_version, ccb_count) = parse_ccb_table(image, comm_ptr, &mut self.ccb_entries);
        self.ccb_version = ccb_version;
        self.ccb_count = ccb_count;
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
            if self.count >= MAX_BOARD_OUTPUTS {
                return Err(NV_ERR_BUFFER_TOO_SMALL);
            }
            let conn = connectors
                .get(usize::from(entry.connector_index))
                .copied()
                .flatten();
            self.outputs[self.count] = Some(DisplayOutput {
                entry,
                connector: conn,
            });
            self.count += 1;
            if entry.connector_index < 16 {
                seen_conn_mask |= 1u16 << entry.connector_index;
            }
        }
        self.distinct_connectors = seen_conn_mask.count_ones() as usize;
        Ok(())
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

trait EvoOutputSource {
    fn low_type_mask(&self) -> u32;
    fn lookup_output(&self, id: u32) -> Option<(usize, u32, &[EvoConnector])>;
}

impl EvoOutputSource for &[EvoOutput<'_>] {
    fn low_type_mask(&self) -> u32 {
        let mut low_type = 0;
        for output in *self {
            if output.rm_type <= 0xe {
                low_type |= output.display_id;
            }
        }
        low_type
    }

    fn lookup_output(&self, id: u32) -> Option<(usize, u32, &[EvoConnector])> {
        if !id.is_power_of_two() {
            return None;
        }
        self.iter()
            .find(|output| output.display_id == id)
            .map(|o| (o.dcb_index, o.head_mask, o.connectors))
    }
}

impl EvoOutputSource for PascalEvoTopology {
    fn low_type_mask(&self) -> u32 {
        let mut low_type = 0;
        for output in self.outputs() {
            if output.rm_type <= 0xe {
                low_type |= output.display_id;
            }
        }
        low_type
    }

    fn lookup_output(&self, id: u32) -> Option<(usize, u32, &[EvoConnector])> {
        if !id.is_power_of_two() {
            return None;
        }
        self.outputs()
            .iter()
            .find(|output| output.display_id == id)
            .map(|o| (o.dcb_index, o.head_mask, self.connectors_for(o)))
    }
}

#[allow(clippy::too_many_arguments)]
fn evo_control_core<S: EvoOutputSource + ?Sized>(
    board: &BoardOutputs,
    source: &S,
    supported_mask: u32,
    connector_table_version: Option<u32>,
    internal_edp: bool,
    num_heads: u32,
    available_head_mask: u32,
    active_head_mask: u32,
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
    let head_range = 1u32.checked_shl(num_heads).unwrap_or(0).wrapping_sub(1);
    match cmd {
        NV0073_CTRL_CMD_SYSTEM_GET_SUPPORTED => {
            // _nv025654rm: HAL visibility mask, then mask of low-type objects.
            let low_type = source.low_type_mask();
            write_evo_word(params, 4, supported_mask);
            write_evo_word(params, 8, supported_mask & low_type);
        }
        NV0073_CTRL_CMD_SYSTEM_GET_NUM_HEADS => {
            let count = if arg & 1 == 0 {
                num_heads
            } else {
                DisplayProfile::count_heads(num_heads, active_head_mask, true)
            };
            write_evo_word(params, 8, count);
        }
        NV0073_CTRL_CMD_SPECIFIC_GET_ALL_HEAD_MASK => {
            write_evo_word(params, 4, available_head_mask & head_range);
        }
        NV0073_CTRL_CMD_SPECIFIC_GET_TYPE => {
            let Some((dcb_index, _, _)) = source.lookup_output(arg) else {
                return Some(INVALID_ARGUMENT);
            };
            let Some(output) = board.get(dcb_index) else {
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
            return Some(evo_connector_data(
                source,
                supported_mask,
                connector_table_version,
                internal_edp,
                arg,
                params,
            ));
        }
        _ => return None,
    }
    Some(NvStatus::OK)
}

#[inline(never)]
fn evo_connector_data<S: EvoOutputSource + ?Sized>(
    source: &S,
    supported_mask: u32,
    connector_table_version: Option<u32>,
    internal_edp: bool,
    id: u32,
    params: &mut [u8],
) -> NvStatus {
    const INVALID_ARGUMENT: NvStatus = NvStatus(0x1f);
    if id & supported_mask == 0 {
        return INVALID_ARGUMENT;
    }
    let Some((_, head_mask, connectors)) = source.lookup_output(id) else {
        return INVALID_ARGUMENT;
    };
    if connectors.len() > 4 {
        return INVALID_ARGUMENT;
    }
    write_evo_word(params, 8, 0);
    write_evo_word(params, 12, head_mask);
    if let Some(version) = connector_table_version {
        write_evo_word(params, 8, 1);
        write_evo_word(params, 68, version);
        write_evo_word(params, 16, connectors.len() as u32);
        for (i, connector) in connectors.iter().enumerate() {
            let kind = if internal_edp && connector.kind == 0x71 {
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
        evo_control_core(
            self.board,
            &self.outputs,
            self.supported_mask,
            self.connector_table_version,
            self.internal_edp,
            self.num_heads,
            self.available_head_mask,
            self.active_head_mask,
            family,
            display_ip,
            cmd,
            params,
        )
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

/// Decodes the optional DCB 4.x connector table (`version`, `hdr_size`, `entry_count`, `entry_size`, `platform`).
fn parse_connector_table(
    image: &[u8],
    conn_ptr: usize,
    table: &mut [Option<DcbConnectorEntry>; MAX_BOARD_OUTPUTS],
) -> Option<u32> {
    if conn_ptr == 0 || conn_ptr.saturating_add(4) > image.len() {
        return None;
    }
    if image[conn_ptr] == 0 {
        return None;
    }
    let hdr_size = usize::from(image[conn_ptr + 1]);
    let count = usize::from(image[conn_ptr + 2]);
    let entry_size = usize::from(image[conn_ptr + 3]);
    if hdr_size < 4 || entry_size != 4 || count == 0 {
        return None;
    }
    let platform = if hdr_size >= 5 && conn_ptr.saturating_add(5) <= image.len() {
        Some(u32::from(image[conn_ptr + 4]))
    } else {
        Some(0)
    };
    let start = conn_ptr.checked_add(hdr_size)?;
    for (i, slot) in table.iter_mut().enumerate().take(count) {
        let off = start.saturating_add(i * 4);
        if let Some(b) = image.get(off..off + 4) {
            let entry = DcbConnectorEntry::decode(u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
            if !entry.is_skip() {
                *slot = Some(entry);
            }
        }
    }
    platform
}

/// Decodes the DCB 4.x Communication Control Block (CCB) I2C/AUX table (`_nv021802rm`).
/// Returns `(ccb_version, entry_count)`.
fn parse_ccb_table(
    image: &[u8],
    comm_ptr: usize,
    out: &mut [u32; MAX_BOARD_OUTPUTS],
) -> (u8, usize) {
    if comm_ptr == 0 || comm_ptr.saturating_add(4) > image.len() {
        return (0, 0);
    }
    let version = image[comm_ptr];
    if !(0x40..=0x42).contains(&version) {
        return (0, 0);
    }
    let hdr_size = usize::from(image[comm_ptr + 1]);
    let count = usize::from(image[comm_ptr + 2]).min(MAX_BOARD_OUTPUTS);
    let entry_size = usize::from(image[comm_ptr + 3]);
    if hdr_size < 4 || entry_size != 4 {
        return (0, 0);
    }
    let Some(start) = comm_ptr.checked_add(hdr_size) else {
        return (0, 0);
    };
    let mut parsed = 0usize;
    for (i, slot) in out.iter_mut().enumerate().take(count) {
        let off = start.saturating_add(i * 4);
        let Some(b) = image.get(off..off + 4) else {
            break;
        };
        *slot = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        parsed += 1;
    }
    (version, parsed)
}

/// Owned per-output record produced by [`PascalEvoTopology::init_from_board`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EvoOutputStorage {
    pub dcb_index: usize,
    pub display_id: u32,
    pub rm_type: u32,
    pub head_mask: u32,
    pub conn_start: u8,
    pub conn_len: u8,
}

impl EvoOutputStorage {
    const fn empty() -> Self {
        Self {
            dcb_index: 0,
            display_id: 0,
            rm_type: 0,
            head_mask: 0,
            conn_start: 0,
            conn_len: 0,
        }
    }
}

/// Owned, offline Pascal EVO display topology produced from [`BoardOutputs`]
/// matching NVIDIA 580.178.04 (`_nv000057rm` + `_nv023731rm` + `_nv023211rm`).
pub struct PascalEvoTopology {
    outputs: [EvoOutputStorage; MAX_BOARD_OUTPUTS],
    output_count: usize,
    connectors: [EvoConnector; MAX_BOARD_OUTPUTS],
    connector_count: usize,
    pub supported_mask: u32,
    pub connector_table_version: Option<u32>,
}

impl PascalEvoTopology {
    pub const fn empty() -> Self {
        Self {
            outputs: [EvoOutputStorage::empty(); MAX_BOARD_OUTPUTS],
            output_count: 0,
            connectors: [EvoConnector {
                index: 0,
                kind: 0,
                location: 0,
            }; MAX_BOARD_OUTPUTS],
            connector_count: 0,
            supported_mask: 0,
            connector_table_version: None,
        }
    }

    pub fn outputs(&self) -> &[EvoOutputStorage] {
        &self.outputs[..self.output_count]
    }

    pub fn connectors_for(&self, out: &EvoOutputStorage) -> &[EvoConnector] {
        let start = usize::from(out.conn_start);
        let end = start.saturating_add(usize::from(out.conn_len));
        if end <= self.connector_count {
            &self.connectors[start..end]
        } else {
            &[]
        }
    }

    /// Initializes the Pascal EVO topology in place from a parsed [`BoardOutputs`].
    ///
    /// Gated to `ArchFamily::Pascal` and EVO display IP `0x0208xxxx`.
    #[inline(never)]
    pub fn init_from_board(
        &mut self,
        family: ArchFamily,
        display_ip: u32,
        board: &BoardOutputs,
    ) -> Result<(), NvStatus> {
        if family != ArchFamily::Pascal || (display_ip & 0xffff_0000) != 0x0208_0000 {
            return Err(NV_ERR_INVALID_STATE);
        }

        self.output_count = 0;
        self.connector_count = 0;
        self.supported_mask = 0;
        self.connector_table_version = None;

        // Step 1: `_nv021849rm` (0x24f350) + `_nv023469rm` (0x2e2e30) ID assignment.
        let mut allocated_mask: u32 = 0;
        let mut ids = [core::hint::black_box(0u32); MAX_BOARD_OUTPUTS];

        // Pre-pass when `dcb_flags_word == 0`: entries with `i2c_port == 0xf` and connector != 0x70.
        if board.dcb_flags_word == 0 {
            let mut any_dfp = false;
            for (i, slot) in ids.iter_mut().enumerate().take(board.count) {
                let Some(out) = board.outputs[i] else {
                    continue;
                };
                if out.entry.i2c_port != 0xf {
                    continue;
                }
                if out.connector.map(|c| c.connector_type) == Some(0x70) {
                    continue;
                }
                let dt = out.entry.dev_type;
                if dt == 0 {
                    *slot = reserve_display_id(&mut allocated_mask, true);
                } else if dt == 2 || dt == 6 || dt == 7 || dt == 8 {
                    *slot = reserve_display_id(&mut allocated_mask, false);
                    any_dfp = true;
                }
            }
            if !any_dfp {
                for (i, slot) in ids.iter_mut().enumerate().take(board.count) {
                    if let Some(out) = board.outputs[i] {
                        if (out.entry.raw_path & 0xb) == 3 {
                            *slot = reserve_display_id(&mut allocated_mask, false);
                        }
                    }
                }
            }
        }

        // Pass 1: `_nv021849rm` (0x24f440): for CCB version <= 0x40, match `comm_type` 5 or 6
        // (`0x24f46f`); for CCB version > 0x40 (`0x24f451 -> 0x24fa20`), inspect bits 4:0 (I2C)
        // and bits 9:5 (DP AUX) and iterate all CCB entries.
        for ccb_idx in 0..board.ccb_count {
            if board.ccb_version <= 0x40 {
                let comm_type = (board.ccb_entries[ccb_idx] >> 24) & 0xff;
                if comm_type != 5 && comm_type != 6 {
                    continue;
                }
            }
            for (i, slot) in ids.iter_mut().enumerate().take(board.count) {
                let Some(out) = board.outputs[i] else {
                    continue;
                };
                if usize::from(out.entry.i2c_port) != ccb_idx {
                    continue;
                }
                let dt = out.entry.dev_type;
                if dt == 0 {
                    *slot = reserve_display_id(&mut allocated_mask, true);
                } else if dt == 2 || dt == 8 || (dt == 6 && (out.entry.raw_path & 0x30_0000) == 0) {
                    *slot = reserve_display_id(&mut allocated_mask, false);
                }
            }
        }

        // Pass 2: `_nv021849rm` (0x24f580): iterate CCB entries again for unassigned entries (`id == 0`).
        for ccb_idx in 0..board.ccb_count {
            if board.ccb_version <= 0x40 {
                let comm_type = (board.ccb_entries[ccb_idx] >> 24) & 0xff;
                if comm_type != 5 && comm_type != 6 {
                    continue;
                }
            }
            for (i, slot) in ids.iter_mut().enumerate().take(board.count) {
                if *slot != 0 {
                    continue;
                }
                let Some(out) = board.outputs[i] else {
                    continue;
                };
                if usize::from(out.entry.i2c_port) != ccb_idx {
                    continue;
                }
                let dt = out.entry.dev_type;
                if dt == 6 || dt == 8 || (dt <= 6 && (out.entry.raw_path & 0xc) == 0) {
                    *slot = reserve_display_id(&mut allocated_mask, false);
                }
            }
        }

        // Pass 3: remaining `dev_type == 8` entries with `id == 0`.
        for (i, slot) in ids.iter_mut().enumerate().take(board.count) {
            if *slot != 0 {
                continue;
            }
            if let Some(out) = board.outputs[i] {
                if out.entry.dev_type == 8 {
                    *slot = reserve_display_id(&mut allocated_mask, false);
                }
            }
        }

        // Step 2 & 3: `_nv021797rm` (0x24fc60) object creation + `_nv021848rm` (0x251340) connector association.
        if let Some(platform) = board.connector_platform {
            if matches!(platform, 0 | 1 | 2 | 7 | 8 | 9 | 0x10 | 0x11 | 0x18 | 0x20) {
                self.connector_table_version = Some(platform);
            }
        }

        for (i, &display_id) in ids.iter().enumerate().take(board.count) {
            let Some(out) = board.outputs[i] else {
                continue;
            };
            // `_nv021797rm` (24fd62): skip `(raw_path >> 20) & 3 == 1` and unsupported device types.
            if ((out.entry.raw_path >> 20) & 3) == 1 {
                continue;
            }
            if !matches!(out.entry.dev_type, 0 | 2 | 6 | 7) {
                continue;
            }
            if self.output_count >= MAX_BOARD_OUTPUTS {
                break;
            }
            let rm_type = if out.entry.i2c_port == 0xf {
                0xff
            } else {
                u32::from(out.entry.i2c_port)
            };
            let conn_start = self.connector_count as u8;
            let mut conn_len = 0u8;
            if let Some(conn) = out.connector {
                if self.connector_table_version.is_some()
                    && self.connector_count < MAX_BOARD_OUTPUTS
                {
                    let kind = normalize_connector_kind(u32::from(conn.connector_type));
                    self.connectors[self.connector_count] = EvoConnector {
                        index: u32::from(out.entry.connector_index),
                        kind,
                        location: u32::from(conn.location),
                    };
                    self.connector_count += 1;
                    conn_len = 1;
                }
            }
            self.outputs[self.output_count] = EvoOutputStorage {
                dcb_index: i,
                display_id,
                rm_type,
                head_mask: 0,
                conn_start,
                conn_len,
            };
            self.output_count += 1;
        }

        // Step 4: `_nv023731rm` (0x2e2140) + `_nv049250rm` (0x2f74a0) + `_nv049121rm` (0x2f74f0)
        // Compute per-I2C-port conflicting/partner displayId mask (`od+0x1a8`).
        let mut all_on_i2c = [core::hint::black_box(0u32); MAX_BOARD_OUTPUTS];
        for out in &self.outputs[..self.output_count] {
            if out.rm_type <= 0xe {
                all_on_i2c[out.rm_type as usize] |= out.display_id;
            }
        }
        for i in 0..self.output_count {
            let out = &mut self.outputs[i];
            if out.rm_type <= 0xe {
                out.head_mask = all_on_i2c[out.rm_type as usize] & !out.display_id;
            }
        }

        // Step 5: `_nv023211rm` (0x359c50) supported mask.
        self.supported_mask = allocated_mask;
        Ok(())
    }

    /// Borrows this initialized topology as a [`PascalEvoDcb`] query view.
    pub fn build_view<'a>(
        &'a self,
        board: &'a BoardOutputs,
        out_buf: &'a mut [EvoOutput<'a>; MAX_BOARD_OUTPUTS],
        num_heads: u32,
        available_head_mask: u32,
        active_head_mask: u32,
    ) -> PascalEvoDcb<'a> {
        for (dst, src) in out_buf
            .iter_mut()
            .zip(self.outputs[..self.output_count].iter())
        {
            *dst = EvoOutput {
                dcb_index: src.dcb_index,
                display_id: src.display_id,
                rm_type: src.rm_type,
                head_mask: src.head_mask,
                connectors: self.connectors_for(src),
            };
        }
        PascalEvoDcb {
            board,
            outputs: &out_buf[..self.output_count],
            supported_mask: self.supported_mask,
            connector_table_version: self.connector_table_version,
            internal_edp: false,
            num_heads,
            available_head_mask,
            active_head_mask,
        }
    }
}

/// Per-GPU published Pascal EVO topology slot (`NV_MAX_GPUS = 8`).
pub struct PascalEvoGpuSlot {
    pub occupied: bool,
    pub published: bool,
    pub gpu_id: u32,
    pub display_ip: u32,
    pub board: BoardOutputs,
    pub topology: PascalEvoTopology,
}

impl PascalEvoGpuSlot {
    pub const fn empty() -> Self {
        Self {
            occupied: false,
            published: false,
            gpu_id: 0,
            display_ip: 0,
            board: BoardOutputs::headless(),
            topology: PascalEvoTopology::empty(),
        }
    }
}

/// Kernel-owned per-GPU store of validated Pascal EVO display topologies.
///
/// Topologies are initialized in place, published once upon completion, and
/// cleared on rollback, detach, or replacement.
pub struct PascalEvoTopologyStore {
    slots: [PascalEvoGpuSlot; crate::gpu::display::NV_MAX_GPUS],
}

impl Default for PascalEvoTopologyStore {
    fn default() -> Self {
        Self::new()
    }
}

impl PascalEvoTopologyStore {
    pub const fn new() -> Self {
        Self {
            slots: [const { PascalEvoGpuSlot::empty() }; crate::gpu::display::NV_MAX_GPUS],
        }
    }

    /// Initializes and publishes a topology in place for `gpu_id`.
    ///
    /// If an entry for `gpu_id` already exists (replacement), it is unpublished
    /// before re-initializing. If `init` returns an error, the slot is cleared
    /// (rollback) so no partial or stale topology remains published.
    #[inline(never)]
    pub fn publish_in_place<F>(
        &mut self,
        gpu_id: u32,
        display_ip: u32,
        init: F,
    ) -> Result<(), NvStatus>
    where
        F: FnOnce(&mut BoardOutputs, &mut PascalEvoTopology) -> Result<(), NvStatus>,
    {
        let idx = if let Some(existing) = self
            .slots
            .iter()
            .position(|s| s.occupied && s.gpu_id == gpu_id)
        {
            existing
        } else if let Some(free) = self.slots.iter().position(|s| !s.occupied) {
            free
        } else {
            return Err(NV_ERR_INVALID_STATE);
        };

        let slot = &mut self.slots[idx];
        slot.occupied = true;
        slot.published = false;
        slot.gpu_id = gpu_id;
        slot.display_ip = 0;

        if let Err(err) = init(&mut slot.board, &mut slot.topology) {
            slot.occupied = false;
            slot.published = false;
            slot.gpu_id = 0;
            slot.display_ip = 0;
            return Err(err);
        }

        slot.display_ip = display_ip;
        slot.published = true;
        Ok(())
    }

    /// Clears any published or pending topology for `gpu_id` (detach / rollback).
    pub fn clear(&mut self, gpu_id: u32) -> bool {
        for slot in self.slots.iter_mut() {
            if slot.occupied && slot.gpu_id == gpu_id {
                slot.occupied = false;
                slot.published = false;
                slot.gpu_id = 0;
                slot.display_ip = 0;
                return true;
            }
        }
        false
    }

    /// Returns the published `(board, topology, display_ip)` for `gpu_id`, if any.
    pub fn get(&self, gpu_id: u32) -> Option<(&BoardOutputs, &PascalEvoTopology, u32)> {
        self.slots.iter().find_map(|slot| {
            (slot.occupied && slot.published && slot.gpu_id == gpu_id).then_some((
                &slot.board,
                &slot.topology,
                slot.display_ip,
            ))
        })
    }

    /// Routes `NV0073` `0x0102/0x0107/0x0240/0x0250/0x0287` through [`PascalEvoDcb::control`]
    /// when `gpu_id` has a published topology, `family == ArchFamily::Pascal`, and the EVO IP
    /// selector (`0x0208xxxx`) matches. Returns `None` to fall through to the default path.
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    pub fn dispatch_evo_control(
        &self,
        gpu_id: u32,
        family: ArchFamily,
        num_heads: u32,
        available_head_mask: u32,
        active_head_mask: u32,
        cmd: u32,
        params: &mut [u8],
    ) -> Option<NvStatus> {
        if family != ArchFamily::Pascal {
            return None;
        }
        if !matches!(
            cmd,
            ctrl::NV0073_CTRL_CMD_SYSTEM_GET_NUM_HEADS
                | ctrl::NV0073_CTRL_CMD_SYSTEM_GET_SUPPORTED
                | ctrl::NV0073_CTRL_CMD_SPECIFIC_GET_TYPE
                | ctrl::NV0073_CTRL_CMD_SPECIFIC_GET_CONNECTOR_DATA
                | ctrl::NV0073_CTRL_CMD_SPECIFIC_GET_ALL_HEAD_MASK
        ) {
            return None;
        }
        let (board, topo, display_ip) = self.get(gpu_id)?;
        if (display_ip & 0xffff_0000) != 0x0208_0000 {
            return None;
        }
        if params.len() >= 4
            && u32::from_le_bytes([params[0], params[1], params[2], params[3]]) != 0
        {
            return Some(NvStatus(0x1f)); // NV_ERR_INVALID_ARGUMENT
        }
        evo_control_core(
            board,
            topo,
            topo.supported_mask,
            topo.connector_table_version,
            false,
            num_heads,
            available_head_mask,
            active_head_mask,
            family,
            display_ip,
            cmd,
            params,
        )
    }
}

/// `_nv023469rm` (`0x2e2e30`): reserves the first free bit in `allocated` starting at
/// bit 0 (CRT) or bit 8 (DFP), wrapping modulo 32.
fn reserve_display_id(allocated: &mut u32, is_crt: bool) -> u32 {
    let start = if is_crt { 0u32 } else { 8u32 };
    for offset in 0..32u32 {
        let bit = (start + offset) & 31;
        let mask = 1u32 << bit;
        if (*allocated & mask) == 0 {
            *allocated |= mask;
            return mask;
        }
    }
    0
}

/// `_nv021848rm` (`0x251340`) + `_nv049095rm` (`0x2f5ef0`, `0x73 -> 0x74 -> 0x46`):
/// normalizes raw DCB 4.x connector type into the stored connector record kind.
fn normalize_connector_kind(raw: u32) -> u32 {
    match raw {
        0x00 | 0x20 | 0x21 | 0x30 | 0x31 | 0x32 | 0x38 | 0x39 | 0x40 | 0x41 | 0x46 | 0x47
        | 0x48 | 0x61 | 0x63 | 0x64 | 0x65 | 0x70 | 0x71 | 0x72 => raw,
        0x42 => 0x40,
        0x43 | 0x45 => 0x41,
        0x50..=0x53 => 0x30,
        0x54 | 0x55 => 0x31,
        0x56 | 0x57 => 0x46,
        0x58 | 0x59 => 0x48,
        0x60 | 0x73 => 0x46,
        0x74.. => 0,
        _ => u32::MAX,
    }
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

    #[test]
    fn gp106_evo_topology_matches_oracle_vectors() {
        use super::super::display_topology_vectors::TOPOLOGY_VECTORS;
        for case in TOPOLOGY_VECTORS {
            let board = BoardOutputs::enumerate(case.rom, case.dcb_offset).expect(case.name);
            let mut topo = PascalEvoTopology::empty();
            topo.init_from_board(ArchFamily::Pascal, 0x0208_0000, &board)
                .expect(case.name);
            assert_eq!(topo.supported_mask, case.supported_mask, "{}", case.name);
            assert_eq!(
                topo.connector_table_version, case.connector_table_version,
                "{}",
                case.name
            );
            assert_eq!(topo.outputs().len(), case.outputs.len(), "{}", case.name);
            for (actual, expected) in topo.outputs().iter().zip(case.outputs.iter()) {
                assert_eq!(actual.dcb_index, expected.dcb_index, "{}", case.name);
                assert_eq!(actual.display_id, expected.display_id, "{}", case.name);
                assert_eq!(actual.rm_type, expected.rm_type, "{}", case.name);
                assert_eq!(actual.head_mask, expected.head_mask, "{}", case.name);
                let conns = topo.connectors_for(actual);
                assert_eq!(conns.len(), expected.connectors.len(), "{}", case.name);
                for (c, ec) in conns.iter().zip(expected.connectors.iter()) {
                    assert_eq!(c.index, ec.index, "{}", case.name);
                    assert_eq!(c.kind, ec.kind, "{}", case.name);
                    assert_eq!(c.location, ec.location, "{}", case.name);
                }
            }

            let empty_out = EvoOutput {
                dcb_index: 0,
                display_id: 0,
                rm_type: 0,
                head_mask: 0,
                connectors: &[],
            };
            let mut out_buf = [empty_out; MAX_BOARD_OUTPUTS];
            let view = topo.build_view(&board, &mut out_buf, 4, 0xf, 0x1);
            let mut p = [0u8; 12];
            assert_eq!(
                view.control(ArchFamily::Pascal, 0x0208_0000, 0x730107, &mut p),
                Some(NvStatus::OK),
                "{}",
                case.name
            );
            assert_eq!(
                u32::from_le_bytes(p[4..8].try_into().unwrap()),
                case.supported_mask,
                "{}",
                case.name
            );
        }
    }

    #[test]
    fn gp106_evo_topology_gating() {
        let board = BoardOutputs::headless();
        let mut topo = PascalEvoTopology::empty();
        assert_eq!(
            topo.init_from_board(ArchFamily::Volta, 0x0208_0000, &board),
            Err(NV_ERR_INVALID_STATE)
        );
        assert_eq!(
            topo.init_from_board(ArchFamily::Pascal, 0x0300_0000, &board),
            Err(NV_ERR_INVALID_STATE)
        );
        assert_eq!(
            topo.init_from_board(ArchFamily::Pascal, 0x0208_0000, &board),
            Ok(())
        );
    }

    #[test]
    fn gp106_evo_topology_store_lifecycle() {
        use super::super::display_topology_vectors::TOPOLOGY_VECTORS;

        let paired = TOPOLOGY_VECTORS
            .iter()
            .find(|v| v.name == "paired_dp_tmds")
            .expect("paired_dp_tmds vector");
        let single_crt = TOPOLOGY_VECTORS
            .iter()
            .find(|v| v.name == "single_crt")
            .expect("single_crt vector");

        let mut store = PascalEvoTopologyStore::new();
        assert!(store.get(0x100).is_none());

        // Publish once from synthetic vector.
        store
            .publish_in_place(0x100, 0x0208_0000, |board, topo| {
                board.enumerate_into(paired.rom, paired.dcb_offset)?;
                topo.init_from_board(ArchFamily::Pascal, 0x0208_0000, board)
            })
            .expect("publish paired");
        let (_, topo1, ip1) = store.get(0x100).expect("published");
        assert_eq!(ip1, 0x0208_0000);
        assert_eq!(topo1.supported_mask, paired.supported_mask);

        // Replacement overwrites the existing GPU slot.
        store
            .publish_in_place(0x100, 0x0208_0000, |board, topo| {
                board.enumerate_into(single_crt.rom, single_crt.dcb_offset)?;
                topo.init_from_board(ArchFamily::Pascal, 0x0208_0000, board)
            })
            .expect("replace with single_crt");
        let (_, topo2, _) = store.get(0x100).expect("replaced");
        assert_eq!(topo2.supported_mask, single_crt.supported_mask);

        // Rollback on failure clears the slot instead of leaving stale state.
        let err = store.publish_in_place(0x100, 0x0208_0000, |board, topo| {
            board.enumerate_into(paired.rom, paired.dcb_offset)?;
            topo.init_from_board(ArchFamily::Volta, 0x0208_0000, board)
        });
        assert_eq!(err, Err(NV_ERR_INVALID_STATE));
        assert!(store.get(0x100).is_none());

        // Per-GPU isolation + clear on detach.
        store
            .publish_in_place(0x100, 0x0208_0000, |board, topo| {
                board.enumerate_into(paired.rom, paired.dcb_offset)?;
                topo.init_from_board(ArchFamily::Pascal, 0x0208_0000, board)
            })
            .expect("republish 0x100");
        store
            .publish_in_place(0x200, 0x0208_0000, |board, topo| {
                board.enumerate_into(single_crt.rom, single_crt.dcb_offset)?;
                topo.init_from_board(ArchFamily::Pascal, 0x0208_0000, board)
            })
            .expect("publish 0x200");
        assert!(store.clear(0x100));
        assert!(!store.clear(0x100));
        assert!(store.get(0x100).is_none());
        assert_eq!(
            store.get(0x200).unwrap().1.supported_mask,
            single_crt.supported_mask
        );
    }

    #[test]
    fn gp106_evo_control_routing_and_fallthrough() {
        use super::super::display::display_channels::{
            DispIrqRegistry, DisplayEngineState, NV04_DISPLAY_COMMON, NV_ERR_INVALID_ARGUMENT,
            NV_OK,
        };
        use super::super::display_topology_vectors::TOPOLOGY_VECTORS;

        let paired = TOPOLOGY_VECTORS
            .iter()
            .find(|v| v.name == "paired_dp_tmds")
            .expect("paired_dp_tmds vector");

        let mut store = PascalEvoTopologyStore::new();
        let gpu_id = 0xb300;
        store
            .publish_in_place(gpu_id, 0x0208_0000, |board, topo| {
                board.enumerate_into(paired.rom, paired.dcb_offset)?;
                topo.init_from_board(ArchFamily::Pascal, 0x0208_0000, board)
            })
            .expect("publish paired");

        let mut disp = DisplayEngineState::new_headless();
        let mut irqs = DispIrqRegistry::new();
        let mut fake_edid = [0u8; 128];
        fake_edid[0..8].copy_from_slice(&[0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00]);
        disp.configure_display_for_gpu(gpu_id, ArchFamily::Pascal, 4, 0xff, 0x0f, &fake_edid);
        let common = disp
            .alloc_object(0x1001, NV04_DISPLAY_COMMON, 0, 0)
            .expect("alloc DispCommon");
        assert_eq!(disp.object_gpu_id(common.h_object), gpu_id);

        // 0107 GET_SUPPORTED -> routed to PascalEvoDcb::control.
        let mut p107 = [0u8; 12];
        assert_eq!(
            disp.handle_nv0073_ctrl_with_evo(
                gpu_id,
                ctrl::NV0073_CTRL_CMD_SYSTEM_GET_SUPPORTED,
                &mut p107,
                &mut irqs,
                Some(&store),
            ),
            Some(NV_OK)
        );
        assert_eq!(
            u32::from_le_bytes(p107[4..8].try_into().unwrap()),
            paired.supported_mask
        );

        // 0102 GET_NUM_HEADS -> 4.
        let mut p102 = [0u8; 12];
        assert_eq!(
            disp.handle_nv0073_ctrl_with_evo(
                gpu_id,
                ctrl::NV0073_CTRL_CMD_SYSTEM_GET_NUM_HEADS,
                &mut p102,
                &mut irqs,
                Some(&store),
            ),
            Some(NV_OK)
        );
        assert_eq!(u32::from_le_bytes(p102[8..12].try_into().unwrap()), 4);

        // 0287 GET_ALL_HEAD_MASK -> 0x0f.
        let mut p287 = [0u8; 8];
        assert_eq!(
            disp.handle_nv0073_ctrl_with_evo(
                gpu_id,
                ctrl::NV0073_CTRL_CMD_SPECIFIC_GET_ALL_HEAD_MASK,
                &mut p287,
                &mut irqs,
                Some(&store),
            ),
            Some(NV_OK)
        );
        assert_eq!(u32::from_le_bytes(p287[4..8].try_into().unwrap()), 0x0f);

        // 0240 SPECIFIC_GET_TYPE -> DFP (2) for first output ID.
        let first_id = paired.outputs[0].display_id;
        let mut p240 = [0u8; 12];
        p240[4..8].copy_from_slice(&first_id.to_le_bytes());
        assert_eq!(
            disp.handle_nv0073_ctrl_with_evo(
                gpu_id,
                ctrl::NV0073_CTRL_CMD_SPECIFIC_GET_TYPE,
                &mut p240,
                &mut irqs,
                Some(&store),
            ),
            Some(NV_OK)
        );
        assert_eq!(u32::from_le_bytes(p240[8..12].try_into().unwrap()), 2);

        // 0250 SPECIFIC_GET_CONNECTOR_DATA -> routing mask + connector.
        let mut p250 = [0u8; 72];
        p250[4..8].copy_from_slice(&first_id.to_le_bytes());
        assert_eq!(
            disp.handle_nv0073_ctrl_with_evo(
                gpu_id,
                ctrl::NV0073_CTRL_CMD_SPECIFIC_GET_CONNECTOR_DATA,
                &mut p250,
                &mut irqs,
                Some(&store),
            ),
            Some(NV_OK)
        );
        assert_eq!(
            u32::from_le_bytes(p250[12..16].try_into().unwrap()),
            paired.outputs[0].head_mask
        );

        // Non-zero subDeviceInstance is rejected.
        let mut bad_subdev = [0u8; 12];
        bad_subdev[0..4].copy_from_slice(&1u32.to_le_bytes());
        assert_eq!(
            disp.handle_nv0073_ctrl_with_evo(
                gpu_id,
                ctrl::NV0073_CTRL_CMD_SYSTEM_GET_SUPPORTED,
                &mut bad_subdev,
                &mut irqs,
                Some(&store),
            ),
            Some(NV_ERR_INVALID_ARGUMENT)
        );

        // 0108 (connect state) and 0245 (EDID) are left on today's path.
        let mut p108 = [0u8; 16];
        assert_eq!(
            disp.handle_nv0073_ctrl_with_evo(
                gpu_id,
                ctrl::NV0073_CTRL_CMD_SYSTEM_GET_CONNECT_STATE,
                &mut p108,
                &mut irqs,
                Some(&store),
            ),
            None
        );
        let mut p245 = [0u8; 16 + 128];
        p245[4..8].copy_from_slice(&1u32.to_le_bytes());
        p245[8..12].copy_from_slice(&128u32.to_le_bytes());
        assert_eq!(
            disp.handle_nv0073_ctrl_with_evo(
                gpu_id,
                ctrl::NV0073_CTRL_CMD_SPECIFIC_GET_EDID_V2,
                &mut p245,
                &mut irqs,
                Some(&store),
            ),
            Some(NV_OK)
        );
        assert_eq!(p245[16..24], fake_edid[0..8]);

        // Gated off (evo_store = None) or non-Pascal family falls through (0107 unhandled -> None).
        let mut p107_fallthrough = [0u8; 12];
        assert_eq!(
            disp.handle_nv0073_ctrl_with_evo(
                gpu_id,
                ctrl::NV0073_CTRL_CMD_SYSTEM_GET_SUPPORTED,
                &mut p107_fallthrough,
                &mut irqs,
                None,
            ),
            None
        );
        disp.family = ArchFamily::Volta;
        assert_eq!(
            disp.handle_nv0073_ctrl_with_evo(
                gpu_id,
                ctrl::NV0073_CTRL_CMD_SYSTEM_GET_SUPPORTED,
                &mut p107_fallthrough,
                &mut irqs,
                Some(&store),
            ),
            None
        );
    }

    #[test]
    #[ignore]
    fn gp106_board_topology_matches_oracle() {
        extern crate std;
        let Ok(path) = std::env::var("GP106_DCB_ROM") else {
            return;
        };
        use crate::gpu::rom_dcb_factory::{legacy_offset, ImageView};
        let rom = std::fs::read(&path).expect("read GP106_DCB_ROM");
        // Same DCB selection as gp106_dcb_dump.
        let offset =
            legacy_offset(ImageView::Bytes(&rom), ImageView::MissingObject).expect("locate DCB");
        let board = BoardOutputs::enumerate(&rom, offset).expect("enumerate board DCB");
        let mut topo = PascalEvoTopology::empty();
        topo.init_from_board(ArchFamily::Pascal, 0x0208_0000, &board)
            .expect("init board topology");
        assert_eq!(topo.supported_mask, 0xff00);
        assert_eq!(topo.connector_table_version, Some(0));
        let expected: &[(u32, u32, u32, u32, u32, u32)] = &[
            (0x0100, 4, 0x0000, 0, 0x31, 0),
            (0x4000, 9, 0x8000, 1, 0x46, 1),
            (0x8000, 9, 0x4000, 1, 0x46, 1),
            (0x1000, 8, 0x2000, 2, 0x46, 2),
            (0x2000, 8, 0x1000, 2, 0x46, 2),
            (0x0200, 6, 0x0000, 3, 0x61, 3),
            (0x0400, 7, 0x0800, 4, 0x46, 4),
            (0x0800, 7, 0x0400, 4, 0x46, 4),
        ];
        assert_eq!(topo.outputs().len(), expected.len());
        for (i, (out, &(id, rm_t, hmask, cidx, ckind, cloc))) in
            topo.outputs().iter().zip(expected.iter()).enumerate()
        {
            assert_eq!(out.dcb_index, i);
            assert_eq!(out.display_id, id);
            assert_eq!(out.rm_type, rm_t);
            assert_eq!(out.head_mask, hmask);
            let conns = topo.connectors_for(out);
            assert_eq!(conns.len(), 1);
            assert_eq!(
                (conns[0].index, conns[0].kind, conns[0].location),
                (cidx, ckind, cloc)
            );
        }
    }
}
