//! Pascal answers of `NV2080_CTRL_CMD_FB_GET_INFO_V2` (0x20801303) that 580.178.04 derives
//! from registers and fuses, and the Pascal marketing name of
//! `NV2080_CTRL_CMD_GPU_GET_NAME_STRING` (0x20800110).
//!
//! FB info: `_nv057667rm` first hands the request to KernelMemorySystem+0x260, which is
//! `_nv041602rm` for GP106 (chip HAL 0x20) and GV100 (0x23) alike. Without MIG that
//! function answers the indexes below through the MemorySystem (GPU+0x1ec0) HAL; every
//! producer was executed with the GP106 bindings under Unicorn
//! (reports/gp106/m2-identity-rea.md):
//!
//! | index | name        | 580 producer | source |
//! |-------|-------------|--------------|--------|
//! | 0x0b  | BUS_WIDTH   | `_nv044800rm` -> `_nv045340rm`/`_nv045124rm` or `_nv044799rm` | FBPA mask (`_nv030402rm`: PTOP 0x2243c, fuse 0x21c14) and half-FBPA fuse 0x21c00 |
//! | 0x0d  | RAM_TYPE    | MemorySystem+0x4384 (`_nv045288rm` table on 0x9a0590[3:0]); 0xa/0xb answer 5 | FBIO broadcast |
//! | 0x19  | FBP_COUNT   | `_nv044885rm` -> `_nv045245rm` | 0x120074[4:0] |
//! | 0x1a  | FBP_MASK    | `_nv044886rm` (fuse id 0x35 = 0x21d38, OBJBUS+0x664 = 0x22438[4:0]) | fuse, PTOP |
//! | 0x1b  | L2CACHE_SIZE| KernelMemorySystem config +8 = `_nv044942rm` | LTC0 0x14058c, LTC count |
//! | 0x22  | LTC_COUNT   | MemorySystem+0xb10 `_nv044754rm` | 0x12006c[4:0] |
//! | 0x23  | LTS_COUNT   | `_nv044759rm`: LTC count * +0xb28 `_nv044978rm` (LTC0 0x140480[31:28]) | LTC0 |

/// Register and fuse words the producers above read, as read by the driver from BAR0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PascalFbRegisters {
    /// 0x2243c: PTOP FBPA count (`_nv030402rm`, used whole).
    pub ptop_fbpa: u32,
    /// 0x21c14: fuse id 0x33, FBPA disable mask (bits 15:0).
    pub fuse_fbpa_disable: u32,
    /// 0x21c00: fuse offset 0xc00, one bit per half-width FBPA (`_nv045344rm`).
    pub fuse_fbpa_half: u32,
    /// 0x22438: PTOP FBP count (OBJBUS+0x664, bits 4:0).
    pub ptop_fbp: u32,
    /// 0x21d38: fuse id 0x35, FBP disable mask (bits 15:0).
    pub fuse_fbp_disable: u32,
    /// 0x120074: FBPs enumerated on the priv ring (bits 4:0).
    pub ring_fbp: u32,
    /// 0x12006c: LTCs enumerated on the priv ring (bits 4:0).
    pub ring_ltc: u32,
    /// 0x140480: LTC0 word whose bits 31:28 are the slices per LTC.
    pub ltc0_slices: u32,
    /// 0x14058c: LTC0 word: bits 15:0 KiB per slice, bits 20:16 slices.
    pub ltc0_cache: u32,
    /// 0x9a0590: FBPA FBIO broadcast, DDR mode in bits 3:0.
    pub fbio_broadcast: u32,
}

/// BAR0 offsets of the fields of [`PascalFbRegisters`], in field order.
pub const REGISTERS: [u32; 10] = [
    0x2_243c, 0x2_1c14, 0x2_1c00, 0x2_2438, 0x2_1d38, 0x12_0074, 0x12_006c, 0x14_0480, 0x14_058c,
    0x9a_0590,
];

/// `_nv045288rm` (MemorySystem+0x888 for GP106): RAM type by FBIO DDR mode; executed for
/// all 16 modes ([E]).
const RAM_TYPE_BY_DDR_MODE: [u32; 16] = [0, 7, 0, 6, 8, 0, 12, 15, 16, 0, 13, 14, 0, 0, 0, 0];

impl PascalFbRegisters {
    /// Builds the record from a BAR0 reader, in [`REGISTERS`] order.
    pub fn read(mut read: impl FnMut(u32) -> u32) -> Self {
        let [a, b, c, d, e, f, g, h, i, j] = REGISTERS.map(&mut read);
        Self {
            ptop_fbpa: a,
            fuse_fbpa_disable: b,
            fuse_fbpa_half: c,
            ptop_fbp: d,
            fuse_fbp_disable: e,
            ring_fbp: f,
            ring_ltc: g,
            ltc0_slices: h,
            ltc0_cache: i,
            fbio_broadcast: j,
        }
    }

    /// GPU+0x3a0 `_nv030402rm`: active FBPA mask.
    pub fn fbpa_mask(&self) -> u64 {
        let count = self.ptop_fbpa;
        let enabled = u64::from(!(self.fuse_fbpa_disable & 0xffff));
        match count {
            0 => 0,
            1..=0x40 => enabled & (u64::MAX >> (0x40 - count)),
            _ => enabled,
        }
    }

    /// MemorySystem+0x4384 (`_nv045097rm` after `_nv045288rm`).
    pub fn memory_ram_type(&self) -> u32 {
        RAM_TYPE_BY_DDR_MODE[(self.fbio_broadcast & 0xf) as usize]
    }

    fn half(&self, fbpa: u32) -> bool {
        (self.fuse_fbpa_half >> (fbpa & 0x1f)) & 1 == 1
    }

    /// `_nv044800rm`.
    pub fn bus_width(&self) -> u32 {
        let mask = self.fbpa_mask();
        let active = (0..64u32).filter(|bit| mask >> bit & 1 == 1);
        if active.clone().any(|fbpa| self.half(fbpa)) {
            // MemorySystem+0x134c `_nv045280rm`: two channels per FBPA, one when half.
            let channels: u32 = active.map(|fbpa| if self.half(fbpa) { 1 } else { 2 }).sum();
            channels << 5
        } else {
            // `_nv044799rm`: MemorySystem+0x1348 (popcount of the low word) times
            // +0x748 `_nv045047rm` (2), shifted by 7 for RAM types 0xe/0xf, else by 5.
            let channels = (mask as u32).count_ones().wrapping_mul(2);
            if matches!(self.memory_ram_type(), 0xe | 0xf) {
                channels << 7
            } else {
                channels << 5
            }
        }
    }

    pub fn ltc_count(&self) -> u32 {
        self.ring_ltc & 0x1f
    }

    /// Value of one FB info index, or `None` for an index these registers do not answer.
    pub fn info(&self, index: u32) -> Option<u32> {
        Some(match index {
            0x0b => self.bus_width(),
            0x0d => match self.memory_ram_type() {
                0xa | 0xb => 5,
                other => other,
            },
            0x19 => self.ring_fbp & 0x1f,
            0x1a => {
                let count = self.ptop_fbp & 0x1f;
                !(self.fuse_fbp_disable & 0xffff) & (1u32 << count).wrapping_sub(1)
            }
            // `_nv044942rm`; halved only when the registry key RML2MaxWaysSysmem is 7,
            // which this driver does not provide.
            0x1b => (self.ltc0_cache & 0xffff)
                .wrapping_mul(self.ltc_count())
                .wrapping_mul(self.ltc0_cache >> 16 & 0x1f)
                .wrapping_shl(10),
            0x22 => self.ltc_count(),
            0x23 => self.ltc_count().wrapping_mul(self.ltc0_slices >> 28),
            _ => return None,
        })
    }
}

/// `rm_get_device_name` (0xd66b20): the last generic row of the device, unless a row with
/// both subsystem ids equal comes first; "Unknown" when nothing matches.
pub fn device_name(device: u16, subsystem_vendor: u16, subsystem_device: u16) -> &'static [u8] {
    let mut name = None;
    for &(id, row_device, row_vendor, row_name) in super::device_names::ROWS {
        if id != device {
            continue;
        }
        if row_vendor == 0 && row_device == 0 {
            name = Some(row_name);
            continue;
        }
        if row_vendor == subsystem_vendor && row_device == subsystem_device {
            return row_name;
        }
    }
    name.unwrap_or(super::device_names::UNKNOWN)
}
