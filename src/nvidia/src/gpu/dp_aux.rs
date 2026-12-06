//! DisplayPort AUX Channel & DPCD Link Training (`OBJDPAUX`).
//!
//! Implements hardware 16-byte AUX / I2C-over-AUX transactions, pad power-up,
//! DPCD capability parsing, and DisplayPort CR + EQ link training.
//!
//! Family split (580.178.04 `_nv005967rm` at `0xc805f0` [D]):
//! - `ArchFamily::Pascal` (`_nv026138rm`, `_nv026154rm`, `_nv013216rm`, `_nv013218rm`,
//!   `_nv026144rm`, `_nv026272rm`): base `0x0000_d940`, stride `0x50`, `port < 7`,
//!   `DATA_OUT` at `-0x10` (`0xd930`), `DATA_IN` at `+0x00` (`0xd940`),
//!   `ADDR` at `+0x10` (`0xd950`), `CTRL` at `+0x14` (`0xd954`), `STAT` at `+0x18` (`0xd958`),
//!   `HYBRID_PADCTL` at `+0x30` (`0xd970`), `TRANSACTREQ = 1 << 16`, `RESET = 1 << 31`.
//! - Legacy/other families: `0x0000_e400` / stride `0x80` (`dp_aux_read` / `dp_aux_write`).

use crate::gpu::chip_arch::ArchFamily;
use crate::gpu::registers::RegisterIo;
use nv_rs_abi::NvStatus;

/// Legacy/non-Pascal `NV_PMGR_DP_AUX_BASE` for AUX port `port` (`0..4`, stride `0x80`).
pub const NV_PMGR_DP_AUX_BASE: u32 = 0x0000_e400;
pub const NV_PMGR_DP_AUX_STRIDE: u32 = 0x80;
pub const DP_AUX_DATA_OUT_0: u32 = 0x00;
pub const DP_AUX_DATA_IN_0: u32 = 0x10;
pub const DP_AUX_ADDR: u32 = 0x20;
pub const DP_AUX_CTRL: u32 = 0x24;
pub const DP_AUX_STAT: u32 = 0x28;

pub const DP_AUX_CTRL_CMD_AUXRD: u32 = 9 << 12;
pub const DP_AUX_CTRL_CMD_AUXWR: u32 = 8 << 12;
pub const DP_AUX_CTRL_TRANSACTREQ: u32 = 1 << 31;
pub const DP_AUX_STAT_REPLY_ACK: u32 = 0x0;
pub const DP_AUX_STAT_REPLY_MASK: u32 = 0xf;
pub const DP_AUX_STAT_TIMEOUT: u32 = 1 << 24;

/// Pascal (`0xd940` + `port * 0x50`) `NV_PMGR_DP_AUX` constants [D].
pub const PASCAL_DP_AUX_BASE: u32 = 0x0000_d940;
pub const PASCAL_DP_AUX_STRIDE: u32 = 0x50;
pub const PASCAL_DP_AUX_MAX_PORTS: u8 = 7;

/// Relative to `PASCAL_DP_AUX_BASE + port * 0x50`: `DATA_OUT` sits at `0xd930` (`-0x10`).
pub const PASCAL_DP_AUX_DATA_OUT_0: i32 = -0x10;
pub const PASCAL_DP_AUX_DATA_IN_0: u32 = 0x00;
pub const PASCAL_DP_AUX_ADDR: u32 = 0x10;
pub const PASCAL_DP_AUX_CTRL: u32 = 0x14;
pub const PASCAL_DP_AUX_STAT: u32 = 0x18;
pub const PASCAL_DP_AUX_HYBRID_PADCTL: u32 = 0x30;

/// Pascal `AUX_CTRL` (`0xd954`) bitfields [D].
pub const PASCAL_AUX_CTRL_LEN_MASK: u32 = 0x0000_000f;
pub const PASCAL_AUX_CTRL_ADDRESS_ONLY: u32 = 1 << 8;
pub const PASCAL_AUX_CTRL_CMD_SHIFT: u32 = 12;
pub const PASCAL_AUX_CTRL_CMD_MASK: u32 = 0xf << 12;
pub const PASCAL_AUX_CTRL_TRANSACTREQ: u32 = 1 << 16;
pub const PASCAL_AUX_CTRL_MODE_SHIFT: u32 = 20;
pub const PASCAL_AUX_CTRL_MODE_MASK: u32 = 0x7 << 20;
pub const PASCAL_AUX_CTRL_MODE_I2C: u32 = 0;
pub const PASCAL_AUX_CTRL_MODE_AUX: u32 = 1;
pub const PASCAL_AUX_CTRL_RESET: u32 = 1 << 31;

/// Pascal `AUX_STAT` (`0xd958`) bitfields [D].
pub const PASCAL_AUX_STAT_REPLY_M_MASK: u32 = 0x0000_00ff;
pub const PASCAL_AUX_STAT_ERR_MASK: u32 = 0x0000_0f00;
pub const PASCAL_AUX_STAT_REPLY_SHIFT: u32 = 16;
pub const PASCAL_AUX_STAT_REPLY_MASK: u32 = 0xf << 16;
pub const PASCAL_AUX_STAT_STATE_MASK: u32 = 0xf << 20;
pub const PASCAL_AUX_STAT_HPD_STATUS: u32 = 1 << 28;

pub const PASCAL_AUX_REPLY_ACK: u32 = 0;
pub const PASCAL_AUX_REPLY_NACK: u32 = 1;
pub const PASCAL_AUX_REPLY_AUX_DEFER: u32 = 2;
pub const PASCAL_AUX_REPLY_I2C_DEFER: u32 = 8;

/// AUX / I2C-over-AUX command codes in `AUX_CTRL[15:12]` [D].
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DpAuxCmd {
    I2cWrite = 0,
    I2cRead = 1,
    I2cMotWrite = 4,
    I2cMotRead = 5,
    AuxWrite = 8,
    AuxRead = 9,
}

impl DpAuxCmd {
    const fn is_read(self) -> bool {
        matches!(self, Self::I2cRead | Self::I2cMotRead | Self::AuxRead)
    }
}

/// Hardware register layout selected by [`ArchFamily`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DpAuxLayout {
    pub is_pascal_block: bool,
    pub base: u32,
    pub stride: u32,
    pub max_ports: u8,
}

impl DpAuxLayout {
    /// Returns the `OBJDPAUX` register layout for `family` [D].
    pub const fn for_family(family: ArchFamily) -> Self {
        match family {
            ArchFamily::Pascal => Self {
                is_pascal_block: true,
                base: PASCAL_DP_AUX_BASE,
                stride: PASCAL_DP_AUX_STRIDE,
                max_ports: PASCAL_DP_AUX_MAX_PORTS,
            },
            _ => Self {
                is_pascal_block: false,
                base: NV_PMGR_DP_AUX_BASE,
                stride: NV_PMGR_DP_AUX_STRIDE,
                max_ports: 4,
            },
        }
    }

    pub const fn port_base(self, port: u8) -> u32 {
        self.base + (port as u32) * self.stride
    }
}

/// Decoded DisplayPort DPCD capability block (`0x00000..0x00003`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DpcdCaps {
    pub dpcd_rev: u8,
    pub max_link_rate_270mhz: u8, // 0x06=1.62G, 0x0a=2.7G, 0x14=5.4G, 0x1e=8.1G
    pub max_lane_count: u8,
    pub enhanced_framing: bool,
}

impl DpcdCaps {
    pub const fn parse(raw: &[u8; 4]) -> Self {
        Self {
            dpcd_rev: raw[0],
            max_link_rate_270mhz: raw[1],
            max_lane_count: raw[2] & 0x1f,
            enhanced_framing: (raw[2] & 0x80) != 0,
        }
    }
}

fn dp_aux_wait_complete(io: &mut impl RegisterIo, base: u32) -> Result<(), NvStatus> {
    for _ in 0..256 {
        if (io.read32(base + DP_AUX_CTRL)? & DP_AUX_CTRL_TRANSACTREQ) == 0 {
            let stat = io.read32(base + DP_AUX_STAT)?;
            if (stat & DP_AUX_STAT_TIMEOUT) != 0 {
                return Err(NvStatus(0x65)); // NV_ERR_TIMEOUT
            }
            if (stat & DP_AUX_STAT_REPLY_MASK) != DP_AUX_STAT_REPLY_ACK {
                return Err(NvStatus(0x25)); // NV_ERR_INVALID_DATA
            }
            return Ok(());
        }
    }
    Err(NvStatus(0x65))
}

/// Pascal `_nv013216rm` (`0x9be570`) wait loop: polls `AUX_CTRL[16]` (`TRANSACTREQ`) until 0 [D].
fn pascal_wait_transactreq(io: &mut impl RegisterIo, ctrl_reg: u32) -> Result<(), NvStatus> {
    for _ in 0..4096 {
        if (io.read32(ctrl_reg)? & PASCAL_AUX_CTRL_TRANSACTREQ) == 0 {
            return Ok(());
        }
    }
    Err(NvStatus(0x65)) // NV_ERR_TIMEOUT
}

/// Pascal `_nv013218rm` (`0x9be610`) reset pulse: `RESET` (`1 << 31`) 1 -> 0 [D].
fn pascal_pulse_reset(io: &mut impl RegisterIo, ctrl_reg: u32, ctrl: u32) -> Result<(), NvStatus> {
    io.write32(ctrl_reg, ctrl | PASCAL_AUX_CTRL_RESET)?;
    io.write32(ctrl_reg, ctrl & !PASCAL_AUX_CTRL_RESET)
}

/// Sets Pascal `AUX_CTRL[22:20]` mode (`true` = DP AUX, `false` = I2C) (`_nv026144rm` at `0x9bfd30`) [D].
pub fn dp_aux_set_mode(
    io: &mut impl RegisterIo,
    family: ArchFamily,
    port: u8,
    dp_mode: bool,
) -> Result<(), NvStatus> {
    let layout = DpAuxLayout::for_family(family);
    if port >= layout.max_ports {
        return Err(NvStatus(0x1f));
    }
    if !layout.is_pascal_block {
        return Ok(());
    }
    let ctrl_reg = layout.port_base(port) + PASCAL_DP_AUX_CTRL;
    let cur = io.read32(ctrl_reg)?;
    let mode_val = if dp_mode {
        PASCAL_AUX_CTRL_MODE_AUX
    } else {
        PASCAL_AUX_CTRL_MODE_I2C
    };
    let next = (cur & !PASCAL_AUX_CTRL_MODE_MASK) | (mode_val << PASCAL_AUX_CTRL_MODE_SHIFT);
    io.write32(ctrl_reg, next)
}

/// Powers up or down the Pascal hybrid AUX/I2C pad (`0xd970 + port * 0x50`, `_nv026272rm` at `0x9bf9c0`) [D].
pub fn dp_aux_pad_power(
    io: &mut impl RegisterIo,
    family: ArchFamily,
    port: u8,
    power_up: bool,
) -> Result<(), NvStatus> {
    let layout = DpAuxLayout::for_family(family);
    if port >= layout.max_ports {
        return Err(NvStatus(0x1f));
    }
    if !layout.is_pascal_block {
        return Ok(());
    }
    let padctl_reg = layout.port_base(port) + PASCAL_DP_AUX_HYBRID_PADCTL;
    let v0 = io.read32(padctl_reg)?;
    if power_up {
        io.write32(padctl_reg, v0 | 0x1)?;
        let v1 = io.read32(padctl_reg)?;
        io.write32(padctl_reg, (v1 & !0x2) | 0xc000)
    } else {
        io.write32(padctl_reg, v0 & !0x1)?;
        let v1 = io.read32(padctl_reg)?;
        io.write32(padctl_reg, (v1 & !0xc000) | 0x2)
    }
}

/// Checks Pascal `AUX_STAT[28]` (`HPD_STATUS`) (`_nv026351rm` at `0x9bfe20`) [D].
pub fn dp_aux_is_hpd(
    io: &mut impl RegisterIo,
    family: ArchFamily,
    port: u8,
) -> Result<bool, NvStatus> {
    let layout = DpAuxLayout::for_family(family);
    if port >= layout.max_ports {
        return Err(NvStatus(0x1f));
    }
    if !layout.is_pascal_block {
        return Ok(true);
    }
    let stat = io.read32(layout.port_base(port) + PASCAL_DP_AUX_STAT)?;
    Ok((stat & PASCAL_AUX_STAT_HPD_STATUS) != 0)
}

/// Checks Pascal `AUX_STAT[23:20]` (`AUX_STATE == 0` idle) (`_nv026160rm` at `0x9bf980`) [D].
pub fn dp_aux_is_idle(
    io: &mut impl RegisterIo,
    family: ArchFamily,
    port: u8,
) -> Result<bool, NvStatus> {
    let layout = DpAuxLayout::for_family(family);
    if port >= layout.max_ports {
        return Err(NvStatus(0x1f));
    }
    if !layout.is_pascal_block {
        return Ok(true);
    }
    let stat = io.read32(layout.port_base(port) + PASCAL_DP_AUX_STAT)?;
    Ok((stat & PASCAL_AUX_STAT_STATE_MASK) == 0)
}

fn pascal_aux_transact(
    io: &mut impl RegisterIo,
    port: u8,
    cmd: DpAuxCmd,
    addr: u32,
    write_data: &[u8],
    read_out: &mut [u8],
    address_only: bool,
) -> Result<usize, NvStatus> {
    if port >= PASCAL_DP_AUX_MAX_PORTS || addr >= (1 << 20) {
        return Err(NvStatus(0x1f)); // NV_ERR_INVALID_ARGUMENT
    }
    let req_len = if cmd.is_read() {
        read_out.len()
    } else {
        write_data.len()
    };
    if !address_only && (req_len == 0 || req_len > 16) {
        return Err(NvStatus(0x25)); // NV_ERR_INVALID_DATA (matches _nv026138rm/_nv026154rm)
    }

    let port_off = (port as u32) * PASCAL_DP_AUX_STRIDE;
    let base = PASCAL_DP_AUX_BASE + port_off;
    let stat_reg = base + PASCAL_DP_AUX_STAT;
    let ctrl_reg = base + PASCAL_DP_AUX_CTRL;
    let addr_reg = base + PASCAL_DP_AUX_ADDR;

    if (io.read32(stat_reg)? & PASCAL_AUX_STAT_HPD_STATUS) == 0 {
        return Err(NvStatus(0xffff)); // unplugged (matches _nv026138rm/_nv026154rm)
    }

    io.write32(addr_reg, addr)?;

    if !cmd.is_read() && !address_only {
        let data_out_base = (base as i32 + PASCAL_DP_AUX_DATA_OUT_0) as u32;
        for idx in 0..4usize {
            let start = idx * 4;
            let mut word = [core::hint::black_box(0u8); 4];
            if start < write_data.len() {
                let end = write_data.len().min(start + 4);
                for (j, src) in write_data[start..end].iter().enumerate() {
                    word[j] = *src;
                }
            }
            io.write32(data_out_base + (idx as u32) * 4, u32::from_le_bytes(word))?;
        }
    }

    let len_field = if address_only {
        0
    } else {
        (req_len as u32) - 1
    };
    let cur_ctrl = io.read32(ctrl_reg)?;
    let mut ctrl = cur_ctrl
        & !(PASCAL_AUX_CTRL_CMD_MASK
            | PASCAL_AUX_CTRL_LEN_MASK
            | PASCAL_AUX_CTRL_ADDRESS_ONLY
            | 0x0f00);
    if address_only {
        ctrl |= PASCAL_AUX_CTRL_ADDRESS_ONLY;
    }
    ctrl |= ((cmd as u32) << PASCAL_AUX_CTRL_CMD_SHIFT) | len_field;

    pascal_pulse_reset(io, ctrl_reg, ctrl)?;

    let mut timeout_retries: u32 = 2;
    let mut defer_retries: u32 = 7;

    loop {
        io.write32(ctrl_reg, ctrl | PASCAL_AUX_CTRL_TRANSACTREQ)?;
        pascal_wait_transactreq(io, ctrl_reg)?;

        let stat = io.read32(stat_reg)?;
        if (stat & PASCAL_AUX_STAT_ERR_MASK) != 0 {
            if matches!(cmd, DpAuxCmd::AuxRead) {
                if timeout_retries == 0 {
                    return Err(NvStatus(0x65)); // NV_ERR_TIMEOUT
                }
                io.write32(stat_reg, stat)?; // W1C
                timeout_retries -= 1;
                continue;
            }
            io.write32(stat_reg, stat)?;
            if timeout_retries == 0 {
                return Err(NvStatus(0x65));
            }
            timeout_retries -= 1;
            pascal_pulse_reset(io, ctrl_reg, ctrl)?;
            continue;
        }

        let reply = (stat & PASCAL_AUX_STAT_REPLY_MASK) >> PASCAL_AUX_STAT_REPLY_SHIFT;
        if reply == PASCAL_AUX_REPLY_AUX_DEFER || reply == PASCAL_AUX_REPLY_I2C_DEFER {
            if defer_retries == 0 {
                return Err(NvStatus(0x65)); // NV_ERR_TIMEOUT
            }
            defer_retries -= 1;
            if !matches!(cmd, DpAuxCmd::AuxRead) {
                pascal_pulse_reset(io, ctrl_reg, ctrl)?;
            }
            continue;
        }

        if reply != PASCAL_AUX_REPLY_ACK {
            return Err(NvStatus(0x40)); // NACK / error
        }

        let reply_m = (stat & PASCAL_AUX_STAT_REPLY_M_MASK) as usize;
        if cmd.is_read() {
            let actual = req_len.min(reply_m).min(16);
            for idx in 0..4usize {
                let w = io.read32(base + PASCAL_DP_AUX_DATA_IN_0 + (idx as u32) * 4)?;
                let b = w.to_le_bytes();
                let start = idx * 4;
                if start < actual {
                    let end = actual.min(start + 4);
                    for (j, dst) in read_out[start..end].iter_mut().enumerate() {
                        *dst = b[j];
                    }
                }
            }
            return Ok(actual);
        } else {
            return Ok(reply_m);
        }
    }
}

/// Family-gated DP AUX / I2C-over-AUX read (`1..=16` bytes) [D].
pub fn dp_aux_read_for_family(
    io: &mut impl RegisterIo,
    family: ArchFamily,
    port: u8,
    cmd: DpAuxCmd,
    addr: u32,
    out: &mut [u8],
) -> Result<usize, NvStatus> {
    if !cmd.is_read() {
        return Err(NvStatus(0x1f));
    }
    if DpAuxLayout::for_family(family).is_pascal_block {
        pascal_aux_transact(io, port, cmd, addr, &[], out, false)
    } else {
        dp_aux_read(io, port, addr, out)
    }
}

/// Family-gated DP AUX / I2C-over-AUX write (`1..=16` bytes) [D].
pub fn dp_aux_write_for_family(
    io: &mut impl RegisterIo,
    family: ArchFamily,
    port: u8,
    cmd: DpAuxCmd,
    addr: u32,
    data: &[u8],
) -> Result<usize, NvStatus> {
    if cmd.is_read() {
        return Err(NvStatus(0x1f));
    }
    if DpAuxLayout::for_family(family).is_pascal_block {
        pascal_aux_transact(io, port, cmd, addr, data, &mut [], false)
    } else {
        dp_aux_write(io, port, addr, data)
    }
}

/// Executes a bounded 1..=16 byte DisplayPort AUX native read on `port` (`0..4`) using legacy `0xe400` layout.
pub fn dp_aux_read(
    io: &mut impl RegisterIo,
    port: u8,
    dpcd_addr: u32,
    out: &mut [u8],
) -> Result<usize, NvStatus> {
    if port >= 4 || out.is_empty() || out.len() > 16 || dpcd_addr >= (1 << 20) {
        return Err(NvStatus(0x1f)); // NV_ERR_INVALID_ARGUMENT
    }
    let base = NV_PMGR_DP_AUX_BASE + (port as u32) * NV_PMGR_DP_AUX_STRIDE;
    io.write32(base + DP_AUX_ADDR, dpcd_addr)?;
    let ctrl = DP_AUX_CTRL_TRANSACTREQ | DP_AUX_CTRL_CMD_AUXRD | ((out.len() as u32 - 1) << 16);
    io.write32(base + DP_AUX_CTRL, ctrl)?;
    dp_aux_wait_complete(io, base)?;

    for (idx, chunk) in out.chunks_mut(4).enumerate() {
        let w = io.read32(base + DP_AUX_DATA_IN_0 + (idx as u32) * 4)?;
        let b = w.to_le_bytes();
        for (j, dst) in chunk.iter_mut().enumerate() {
            *dst = b[j];
        }
    }
    Ok(out.len())
}

/// Executes a bounded 1..=16 byte DisplayPort AUX native write on `port` (`0..4`) using legacy `0xe400` layout.
pub fn dp_aux_write(
    io: &mut impl RegisterIo,
    port: u8,
    dpcd_addr: u32,
    data: &[u8],
) -> Result<usize, NvStatus> {
    if port >= 4 || data.is_empty() || data.len() > 16 || dpcd_addr >= (1 << 20) {
        return Err(NvStatus(0x1f)); // NV_ERR_INVALID_ARGUMENT
    }
    let base = NV_PMGR_DP_AUX_BASE + (port as u32) * NV_PMGR_DP_AUX_STRIDE;
    for (idx, chunk) in data.chunks(4).enumerate() {
        let mut word = [core::hint::black_box(0u8); 4];
        for (j, src) in chunk.iter().enumerate() {
            word[j] = *src;
        }
        io.write32(
            base + DP_AUX_DATA_OUT_0 + (idx as u32) * 4,
            u32::from_le_bytes(word),
        )?;
    }
    io.write32(base + DP_AUX_ADDR, dpcd_addr)?;
    let ctrl = DP_AUX_CTRL_TRANSACTREQ | DP_AUX_CTRL_CMD_AUXWR | ((data.len() as u32 - 1) << 16);
    io.write32(base + DP_AUX_CTRL, ctrl)?;
    dp_aux_wait_complete(io, base)?;
    Ok(data.len())
}

/// Evaluates DPCD lane status bytes (`0x00202..0x00204`) for CR + EQ link training completion.
pub fn is_link_trained(lane_count: u8, lane0_1: u8, lane2_3: u8, align_status: u8) -> bool {
    if (align_status & 0x01) == 0 {
        return false; // INTERLANE_ALIGN_DONE not set
    }
    let mask = 0x07u8; // CR_DONE | CHANNEL_EQ_DONE | SYMBOL_LOCKED
    match lane_count {
        1 => (lane0_1 & mask) == mask,
        2 => (lane0_1 & mask) == mask && ((lane0_1 >> 4) & mask) == mask,
        4 => {
            (lane0_1 & mask) == mask
                && ((lane0_1 >> 4) & mask) == mask
                && (lane2_3 & mask) == mask
                && ((lane2_3 >> 4) & mask) == mask
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockDpAuxRegs {
        data_in0: u32,
    }

    impl RegisterIo for MockDpAuxRegs {
        fn read32(&mut self, offset: u32) -> Result<u32, NvStatus> {
            match offset {
                x if x == NV_PMGR_DP_AUX_BASE + DP_AUX_CTRL => Ok(0), // completed
                x if x == NV_PMGR_DP_AUX_BASE + DP_AUX_STAT => Ok(DP_AUX_STAT_REPLY_ACK),
                x if x == NV_PMGR_DP_AUX_BASE + DP_AUX_DATA_IN_0 => Ok(self.data_in0),
                _ => Ok(0),
            }
        }
        fn write32(&mut self, _offset: u32, _value: u32) -> Result<(), NvStatus> {
            Ok(())
        }
    }

    #[test]
    fn dp_aux_reads_dpcd_14_hbr3_x4_and_verifies_link_training() {
        // DPCD 1.4, HBR3 (0x1e = 8.1 Gbps), 4 lanes + enhanced framing (0x84)
        let mut regs = MockDpAuxRegs {
            data_in0: u32::from_le_bytes([0x14, 0x1e, 0x84, 0x01]),
        };
        let mut raw = [0u8; 4];
        assert_eq!(dp_aux_read(&mut regs, 0, 0x00000, &mut raw).unwrap(), 4);
        let caps = DpcdCaps::parse(&raw);
        assert_eq!(caps.dpcd_rev, 0x14);
        assert_eq!(caps.max_link_rate_270mhz, 0x1e);
        assert_eq!(caps.max_lane_count, 4);
        assert!(caps.enhanced_framing);
        assert!(is_link_trained(4, 0x77, 0x77, 0x01));
        assert!(!is_link_trained(4, 0x77, 0x71, 0x01));
    }

    #[test]
    fn dp_aux_ignores_stale_stat_until_transactreq_clears_and_supports_write() {
        struct SequencedDpAuxRegs {
            busy_polls_left: u32,
            stale_stat: u32,
            final_stat: u32,
            data_out: [u32; 4],
            data_in0: u32,
            last_addr: u32,
            last_ctrl: u32,
        }

        impl RegisterIo for SequencedDpAuxRegs {
            fn read32(&mut self, offset: u32) -> Result<u32, NvStatus> {
                let base = NV_PMGR_DP_AUX_BASE + NV_PMGR_DP_AUX_STRIDE; // port 1
                match offset {
                    x if x == base + DP_AUX_CTRL => {
                        if self.busy_polls_left > 0 {
                            self.busy_polls_left -= 1;
                            Ok(DP_AUX_CTRL_TRANSACTREQ)
                        } else {
                            Ok(0)
                        }
                    }
                    x if x == base + DP_AUX_STAT => {
                        if self.busy_polls_left > 0 {
                            Ok(self.stale_stat)
                        } else {
                            Ok(self.final_stat)
                        }
                    }
                    x if x == base + DP_AUX_DATA_IN_0 => Ok(self.data_in0),
                    _ => Ok(0),
                }
            }

            fn write32(&mut self, offset: u32, value: u32) -> Result<(), NvStatus> {
                let base = NV_PMGR_DP_AUX_BASE + NV_PMGR_DP_AUX_STRIDE; // port 1
                if offset == base + DP_AUX_ADDR {
                    self.last_addr = value;
                } else if offset == base + DP_AUX_CTRL {
                    self.last_ctrl = value;
                } else if offset >= base + DP_AUX_DATA_OUT_0
                    && offset < base + DP_AUX_DATA_OUT_0 + 16
                {
                    let idx = ((offset - (base + DP_AUX_DATA_OUT_0)) / 4) as usize;
                    self.data_out[idx] = value;
                }
                Ok(())
            }
        }

        // Stale TIMEOUT from a prior transaction while TRANSACTREQ=1 must not abort a clean read.
        let mut regs = SequencedDpAuxRegs {
            busy_polls_left: 2,
            stale_stat: DP_AUX_STAT_TIMEOUT,
            final_stat: DP_AUX_STAT_REPLY_ACK,
            data_out: [0; 4],
            data_in0: u32::from_le_bytes([0x12, 0x0a, 0x04, 0x00]),
            last_addr: 0,
            last_ctrl: 0,
        };
        let mut raw = [0u8; 4];
        assert_eq!(dp_aux_read(&mut regs, 1, 0x00000, &mut raw).unwrap(), 4);
        assert_eq!(raw, [0x12, 0x0a, 0x04, 0x00]);

        // Native 5-byte AUX write packs DATA_OUT_0/1 little-endian and issues AUXWR.
        regs.busy_polls_left = 1;
        let payload = [0x01, 0x02, 0x03, 0x04, 0x05];
        assert_eq!(dp_aux_write(&mut regs, 1, 0x00100, &payload).unwrap(), 5);
        assert_eq!(regs.last_addr, 0x00100);
        assert_eq!(
            regs.last_ctrl,
            DP_AUX_CTRL_TRANSACTREQ | DP_AUX_CTRL_CMD_AUXWR | (4 << 16)
        );
        assert_eq!(
            regs.data_out[0],
            u32::from_le_bytes([0x01, 0x02, 0x03, 0x04])
        );
        assert_eq!(
            regs.data_out[1],
            u32::from_le_bytes([0x05, 0x00, 0x00, 0x00])
        );

        // NACK reply returns NV_ERR_INVALID_DATA (0x25); invalid args return 0x1f.
        regs.final_stat = 0x1;
        assert_eq!(
            dp_aux_write(&mut regs, 1, 0x00100, &payload),
            Err(NvStatus(0x25))
        );
        assert_eq!(
            dp_aux_write(&mut regs, 4, 0x00100, &payload),
            Err(NvStatus(0x1f))
        );
        assert_eq!(
            dp_aux_write(&mut regs, 0, 0x00100, &[]),
            Err(NvStatus(0x1f))
        );
    }

    #[test]
    fn pascal_dp_aux_port2_offsets_read_write_defer_and_padctl() {
        struct PascalMockRegs {
            // Port 2 base = 0xd940 + 2 * 0x50 = 0xd9e0; data_out = 0xd9d0
            ctrl: u32,
            stat: u32,
            addr: u32,
            padctl: u32,
            data_out: [u32; 4],
            data_in: [u32; 4],
            defer_left: u32,
            ctrl_writes: [u32; 16],
            ctrl_write_len: usize,
        }

        impl RegisterIo for PascalMockRegs {
            fn read32(&mut self, offset: u32) -> Result<u32, NvStatus> {
                match offset {
                    0x0000_d9f4 => Ok(self.ctrl & !PASCAL_AUX_CTRL_TRANSACTREQ),
                    0x0000_d9f8 => {
                        if self.ctrl_write_len >= 4 && self.defer_left > 0 {
                            self.defer_left -= 1;
                            Ok(PASCAL_AUX_STAT_HPD_STATUS
                                | (PASCAL_AUX_REPLY_AUX_DEFER << PASCAL_AUX_STAT_REPLY_SHIFT))
                        } else {
                            Ok(self.stat)
                        }
                    }
                    0x0000_da10 => Ok(self.padctl),
                    0x0000_d9e0..=0x0000_d9ec => Ok(self.data_in[((offset - 0xd9e0) / 4) as usize]),
                    _ => Ok(0),
                }
            }

            fn write32(&mut self, offset: u32, value: u32) -> Result<(), NvStatus> {
                match offset {
                    0x0000_d9f0 => self.addr = value,
                    0x0000_d9f4 => {
                        self.ctrl = value;
                        if self.ctrl_write_len < self.ctrl_writes.len() {
                            self.ctrl_writes[self.ctrl_write_len] = value;
                            self.ctrl_write_len += 1;
                        }
                    }
                    0x0000_d9f8 => self.stat &= !value,
                    0x0000_da10 => self.padctl = value,
                    0x0000_d9d0..=0x0000_d9dc => {
                        self.data_out[((offset - 0xd9d0) / 4) as usize] = value;
                    }
                    _ => {}
                }
                Ok(())
            }
        }

        let mut regs = PascalMockRegs {
            ctrl: 0x0110_9000,
            stat: PASCAL_AUX_STAT_HPD_STATUS | 10,
            addr: 0,
            padctl: 0x23a2,
            data_out: [0; 4],
            data_in: [0x1122_3344, 0x5566_7788, 0x0000_99aa, 0],
            defer_left: 1,
            ctrl_writes: [0; 16],
            ctrl_write_len: 0,
        };

        assert!(dp_aux_is_hpd(&mut regs, ArchFamily::Pascal, 2).unwrap());
        assert!(dp_aux_is_idle(&mut regs, ArchFamily::Pascal, 2).unwrap());

        dp_aux_pad_power(&mut regs, ArchFamily::Pascal, 2, true).unwrap();
        assert_eq!(regs.padctl, 0xe3a1);

        dp_aux_set_mode(&mut regs, ArchFamily::Pascal, 2, true).unwrap();
        assert_eq!(regs.ctrl & PASCAL_AUX_CTRL_MODE_MASK, 1 << 20);

        let mut buf = [0u8; 10];
        regs.defer_left = 1;
        let n = dp_aux_read_for_family(
            &mut regs,
            ArchFamily::Pascal,
            2,
            DpAuxCmd::AuxRead,
            0xf0000,
            &mut buf,
        )
        .unwrap();
        assert_eq!(n, 10);
        assert_eq!(regs.addr, 0xf0000);
        assert_eq!(
            buf,
            [0x44, 0x33, 0x22, 0x11, 0x88, 0x77, 0x66, 0x55, 0xaa, 0x99]
        );
        // Reset pulse (bit 31=1, bit 31=0), then start (bit 16=1), then retry after DEFER.
        assert_eq!(regs.ctrl_writes[1], 0x8110_9009);
        assert_eq!(regs.ctrl_writes[2], 0x0110_9009);
        assert_eq!(regs.ctrl_writes[3], 0x0111_9009);
        assert_eq!(regs.ctrl_writes[4], 0x0111_9009);

        // Write 5 bytes to TRAINING_PATTERN_SET (0x00102) -> DATA_OUT at 0xd9d0..0xd9dc.
        regs.stat = PASCAL_AUX_STAT_HPD_STATUS;
        let wr = [0x21, 0x01, 0x01, 0x01, 0x01];
        let ack = dp_aux_write_for_family(
            &mut regs,
            ArchFamily::Pascal,
            2,
            DpAuxCmd::AuxWrite,
            0x00102,
            &wr,
        )
        .unwrap();
        assert_eq!(ack, 0);
        assert_eq!(regs.addr, 0x00102);
        assert_eq!(
            regs.data_out[0],
            u32::from_le_bytes([0x21, 0x01, 0x01, 0x01])
        );
        assert_eq!(
            regs.data_out[1],
            u32::from_le_bytes([0x01, 0x00, 0x00, 0x00])
        );
    }
}
