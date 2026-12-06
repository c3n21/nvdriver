//! GP106 PMGR (`RM_PMU_UNIT_PMGR = 0x18`) monitor-only board-power telemetry.
//!
//! All class layouts, super-surface offsets, VBIOS table offsets, and RPC formats are
//! REA-derived from proprietary 580.178.04 `nv-kernel.o_binary`:
//! - `0x2a` (`I2C_DEVICE`, `0x1b6e0`, `0x210` B): `_nv060134rm` / `_nv017934rm` (`0x941620`),
//!   with VBIOS DCB 4.1 I2C/EXTDEV + `BIT P+0x28` ICCSENSE discovery (adapted from #530).
//! - `0x26` (`PWR_EQUATION`, `0x1b0d0`, `0x610` B): `_nv053444rm` / `_nv053445rm` (`0x9549c0`),
//!   `_nv000253rm`, `_nv053458rm` (`0x97cd90`), `_nv015562rm` (`0x97c2a0`).
//! - `0x27` (`PWR_DEVICE`, `0x132b0`, `0x7e20` B): `_nv053398rm` / `_nv053399rm` (`0x953e90`),
//!   `_nv051501rm` (`0x960940`, `Pmgr+0x21c0=1`, `Pmgr+0x21d4=0x1a5e0`),
//!   `_nv015503rm` (`0x97bb80` -> `_nv059375rm` `0xa6b370` -> `_nv059995rm` `0x2b6940`),
//!   `_nv053405rm` (`0x973530` -> `_nv059273rm` `0xa8a430`) -> `_nv053422rm` (`0x9732e0`).
//! - `0x28` (`PWR_CHANNEL` + `PWR_CHRELATIONSHIP`, `0x203b0`, `0x3240` B):
//!   `_nv053368rm` (`0x9506c0`) from `BIT P+0x3c` v2.0 (`_nv013045rm` `0x28e160`).
//! - `op = 4` (`GPIO_INIT_CFG`, `0xd4` B): `_nv030065rm` (`0x9e60b0`) / `_nv030069rm` (`0x9e5f50`).
//! - `op = 2` (`PMGR_LOAD`, `0x14` B, `patch_mask = 0`): `_nv051627rm` (`0x94ea90`).
//! - `op = 3` (`PMGR_UNLOAD`, `0x10` B): `_nv051631rm` (`0x94f370`).
//! - `op = 0` (`class = 0x28, bCopyOut = 1`, `0x38690`, `0xe20` B):
//!   `_nv053371rm` (`0x950a80`) -> `_nv012207rm` (`0x941c80`) -> `_nv053367rm` (`0x950e60`) -> `_nv051683rm` (`0x955d50`).
//!
//! Class `0x29` (`PWR_POLICY`) is withheld by design: monitor-only telemetry only.

use super::{gp106_vbios::perf_table, pmgr_i2c::PMGR_I2C_MAX_PORTS, pmu_pmgr::UNIT_PMGR};
use nv_rs_abi::NvStatus;

pub const CLASS_PWR_EQUATION: u8 = 0x26;
pub const CLASS_PWR_DEVICE: u8 = 0x27;
pub const CLASS_PWR_CHANNEL: u8 = 0x28;
pub const CLASS_I2C_DEVICE: u8 = 0x2a;

pub const FUNC_BOARDOBJ_GRP_CMD: u8 = 0x00;
pub const FUNC_PMGR_LOAD: u8 = 0x02;
pub const FUNC_PMGR_UNLOAD: u8 = 0x03;
pub const FUNC_GPIO_INIT_CFG: u8 = 0x04;

pub const SS_OFF_I2C_DEVICE_SET: u32 = 0x0001_b6e0;
pub const SS_SIZE_I2C_DEVICE_SET: usize = 0x210;
pub const SCRATCH_I2C_DEVICE_SET: usize = 0x10;

pub const SS_OFF_PWR_EQUATION_SET: u32 = 0x0001_b0d0;
pub const SS_SIZE_PWR_EQUATION_SET: usize = 0x610;
pub const SCRATCH_PWR_EQUATION_SET: usize = 0x30;

pub const SS_OFF_PWR_DEVICE_SET: u32 = 0x0001_32b0;
pub const SS_SIZE_PWR_DEVICE_SET: usize = 0x7e20;
pub const SCRATCH_PWR_DEVICE_SET: usize = 0x3f0;

pub const SS_OFF_PWR_CHANNEL_SET: u32 = 0x0002_03b0;
pub const SS_SIZE_PWR_CHANNEL_SET: usize = 0x3240;
pub const SCRATCH_PWR_CHANNEL_SET: usize = 0x150;

pub const SS_OFF_PWR_MONITOR_STATUS: u32 = 0x0003_8690;
pub const SS_SIZE_PWR_MONITOR_STATUS: usize = 0xe20;
pub const SCRATCH_PWR_MONITOR_STATUS: usize = 0x60;

pub const RPC_SIZE_BOARDOBJGRP_CMD: usize = 0x14;
pub const RPC_SIZE_PMGR_LOAD: usize = 0x14;
pub const RPC_SIZE_PMGR_UNLOAD: usize = 0x10;
pub const RPC_SIZE_GPIO_INIT_CFG: usize = 0xd4;

const BIT_P_PWR_DEVICE_PTR: usize = 0x28;
const BIT_P_PWR_MONITOR_PTR: usize = 0x3c;
const BIT_P_PWR_EQUATION_PTR: usize = 0x40;

const EXTDEV_TYPE_INA3221: u8 = 0x4e;
const PWR_DEVICE_TYPE_INA3221: u8 = 0x4e;
const PWR_DEVICE_TYPE_BA13HW: u8 = 0x07;

/// `_nv020520rm` (`0x244360`): `OBJPERF+0x198(0x12)` returns `0x1a5e0` (`108_000`)
/// stored in `Pmgr+0x21d4` by `_nv051501rm` (`0x960a15`).
const PMGR_BA_PERF_SAMPLE_RATE_KHZ: u32 = 0x0001_a5e0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidDcb,
    MissingBitTable,
    InvalidBitTable,
    MissingIna3221,
    InvalidIna3221,
    InvalidGpioTable,
}

impl Error {
    pub const fn status(self) -> NvStatus {
        match self {
            Self::MissingBitTable | Self::MissingIna3221 => NvStatus::NOT_SUPPORTED,
            _ => NvStatus::INVALID_ARGUMENT,
        }
    }
}

/// INA3221 sensor configuration discovered from DCB 4.1 + `BIT 'P'+0x28` (`#530` adapted).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ina3221Config {
    pub port: u32,
    pub addr_7bit: u8,
    pub gpio_func: u8,
    pub shunt_mohm: [u32; 3],
}

#[inline]
fn zero_bytes(buf: &mut [u8]) {
    let zero = core::hint::black_box(0u8);
    for b in buf.iter_mut() {
        *b = core::hint::black_box(zero);
    }
}

#[inline]
fn write_u16(buf: &mut [u8], off: usize, val: u16) {
    let b = val.to_le_bytes();
    buf[off] = b[0];
    buf[off + 1] = b[1];
}

#[inline]
fn write_u32(buf: &mut [u8], off: usize, val: u32) {
    let b = val.to_le_bytes();
    buf[off] = b[0];
    buf[off + 1] = b[1];
    buf[off + 2] = b[2];
    buf[off + 3] = b[3];
}

#[inline]
fn read_u16(buf: &[u8], off: usize) -> Option<u16> {
    let s = buf.get(off..off + 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

#[inline]
fn read_u32(buf: &[u8], off: usize) -> Option<u32> {
    let s = buf.get(off..off + 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn dcb_header(rom: &[u8]) -> Result<&[u8], Error> {
    let dcb_ptr = usize::from(read_u16(rom, 0x36).ok_or(Error::InvalidDcb)?);
    let dcb = rom.get(dcb_ptr..).ok_or(Error::InvalidDcb)?;
    if dcb.len() < 0x16 || dcb[0] != 0x41 || dcb[1] < 0x16 {
        return Err(Error::InvalidDcb);
    }
    Ok(dcb)
}

/// Discovers the INA3221 configuration from DCB 4.1 (`I2C`, `EXTDEV`) and `BIT 'P'+0x28`.
pub fn parse_ina3221_vbios(rom: &[u8], pointers: (u32, u32)) -> Result<Ina3221Config, Error> {
    let dcb = dcb_header(rom)?;
    let i2c_ptr = usize::from(read_u16(dcb, 4).ok_or(Error::InvalidDcb)?);
    let ext_ptr = usize::from(read_u16(dcb, 0x12).ok_or(Error::InvalidDcb)?);
    let i2c = rom.get(i2c_ptr..).ok_or(Error::InvalidDcb)?;
    let ext = rom.get(ext_ptr..).ok_or(Error::InvalidDcb)?;
    if i2c.len() < 6 || i2c[0] != 0x41 || i2c[1] < 6 || i2c[3] < 4 {
        return Err(Error::InvalidDcb);
    }
    if ext.len() < 5 || ext[0] != 0x40 || ext[1] < 5 || ext[3] < 4 {
        return Err(Error::InvalidDcb);
    }

    let ps_ptr = perf_table(rom, pointers, BIT_P_PWR_DEVICE_PTR).ok_or(Error::MissingBitTable)?;
    let ps = rom.get(ps_ptr as usize..).ok_or(Error::InvalidBitTable)?;
    if ps.len() < 8 || ps[0] != 0x20 || ps[1] < 8 || ps[2] < 16 || ps[3] == 0 {
        return Err(Error::InvalidBitTable);
    }
    let ps_hsz = usize::from(ps[1]);
    let ps_esz = usize::from(ps[2]);
    let ps_cnt = usize::from(ps[3]);
    let ps_entries = ps
        .get(ps_hsz..ps_hsz.saturating_add(ps_cnt.saturating_mul(ps_esz)))
        .ok_or(Error::InvalidBitTable)?;

    for entry in ps_entries.chunks_exact(ps_esz) {
        if entry[0] != 1 {
            continue;
        }
        let ext_id = usize::from(entry[1]);
        if ext_id >= usize::from(ext[2]) {
            continue;
        }
        let ext_off = usize::from(ext[1]) + ext_id * usize::from(ext[3]);
        let Some(ext_row) = ext.get(ext_off..ext_off + usize::from(ext[3])) else {
            continue;
        };
        if ext_row[0] != EXTDEV_TYPE_INA3221 {
            continue;
        }
        let addr_7bit = ext_row[1] >> 1;
        if !(0x40..=0x43).contains(&addr_7bit) {
            return Err(Error::InvalidIna3221);
        }
        let bus_sel = usize::from((ext_row[2] >> 4) & 1);
        let ccb_idx = usize::from(i2c[4 + bus_sel]);
        if ccb_idx >= usize::from(i2c[2]) {
            return Err(Error::InvalidIna3221);
        }
        let ccb_off = usize::from(i2c[1]) + ccb_idx * usize::from(i2c[3]);
        let ccb_row = i2c
            .get(ccb_off..ccb_off + usize::from(i2c[3]))
            .ok_or(Error::InvalidIna3221)?;
        let drive_port = u32::from(read_u16(ccb_row, 0).ok_or(Error::InvalidIna3221)? & 0x1f);
        if drive_port >= PMGR_I2C_MAX_PORTS {
            return Err(Error::InvalidIna3221);
        }
        let mut shunt_mohm = [0u32; 3];
        let mut any_nonzero = false;
        for (ch, dst) in shunt_mohm.iter_mut().enumerate() {
            let frac = entry[5 + ch * 2];
            let whole = entry[6 + ch * 2];
            if frac != 0 || whole > 20 {
                return Err(Error::InvalidIna3221);
            }
            *dst = u32::from(whole);
            if whole != 0 {
                any_nonzero = true;
            }
        }
        if !any_nonzero {
            return Err(Error::InvalidIna3221);
        }
        return Ok(Ina3221Config {
            port: drive_port,
            addr_7bit,
            gpio_func: entry[15],
            shunt_mohm,
        });
    }
    Err(Error::MissingIna3221)
}

/// Serializes `PMGR` class `0x2a` (`I2C_DEVICE`, `0x210` B) with a single INA3221 at slot 0.
///
/// Matches `_nv017934rm` (`0x941620`, `0x210`-byte GP106 region) and `#530` (`serialize_pmgr_i2c_device_group`).
pub fn serialize_pmgr_i2c_device_group(cfg: Ina3221Config, out: &mut [u8; SS_SIZE_I2C_DEVICE_SET]) {
    zero_bytes(out);
    out[0] = 0x01;
    out[1] = 0xff;
    out[2] = CLASS_I2C_DEVICE;
    out[3] = 0x00;
    write_u32(out, 0x04, 1);
    write_u32(out, 0x08, 1);
    out[0x10] = EXTDEV_TYPE_INA3221;
    write_u16(out, 0x16, u16::from(cfg.addr_7bit) << 1);
    write_u32(out, 0x18, 0x0000_0c28);
    write_u32(out, 0x1c, cfg.port);
}

/// Serializes `PMGR` class `0x26` (`PWR_EQUATION`, `0x610` B) from `BIT 'P'+0x40` v1.0.
///
/// Matches `_nv053445rm` (`0x9549c0`), `_nv053458rm` (`0x97cd90`), and `_nv015562rm` (`0x97c2a0`).
pub fn serialize_pmgr_pwr_equation_group_from_rom(
    rom: &[u8],
    pointers: (u32, u32),
    out: &mut [u8; SS_SIZE_PWR_EQUATION_SET],
) -> Result<(), Error> {
    zero_bytes(out);
    let ptr = perf_table(rom, pointers, BIT_P_PWR_EQUATION_PTR).ok_or(Error::MissingBitTable)?;
    let tbl = rom.get(ptr as usize..).ok_or(Error::InvalidBitTable)?;
    if tbl.len() < 5 || tbl[0] != 0x10 || tbl[1] < 5 || tbl[2] < 21 || tbl[3] == 0 {
        return Err(Error::InvalidBitTable);
    }
    let hsz = usize::from(tbl[1]);
    let esz = usize::from(tbl[2]);
    let cnt = usize::from(tbl[3]).min(32);
    let entries = tbl
        .get(hsz..hsz.saturating_add(cnt.saturating_mul(esz)))
        .ok_or(Error::InvalidBitTable)?;

    let mut mask = 0u32;
    let mut slots = 0u16;
    for (idx, e) in entries.chunks_exact(esz).enumerate() {
        let base = 0x10 + idx * 0x30;
        match e[0] {
            0x00 | 0xff => continue,
            // VBIOS type 5 -> RM/PMU type 4 (`_nv053458rm` `0x97cd90`).
            0x05 => {
                out[base] = 0x04;
                // `e[1..5]` holds two UFXP4.12 fsEff words copied to `base+0x06..+0x0a`?
                // Per `vbios-prom.rom` + `_nv053458rm`, `e[1..3]` -> `+0x06`, `e[3..5]` -> `+0x08`,
                // and `e[5..25]` -> `+0x0c..+0x20`.
                write_u16(out, base + 0x06, read_u16(e, 1).unwrap_or(0));
                write_u16(out, base + 0x08, read_u16(e, 3).unwrap_or(0));
                let copy_len = esz.saturating_sub(5).min(20);
                for i in 0..copy_len {
                    out[base + 0x0c + i] = e[5 + i];
                }
            }
            // VBIOS type 3 -> RM/PMU type 2 (`_nv015562rm` `0x97c2a0`).
            0x03 => {
                out[base] = 0x02;
                let c = u64::from(read_u32(e, 5).ok_or(Error::InvalidBitTable)?);
                let a = u64::from(read_u32(e, 9).ok_or(Error::InvalidBitTable)?);
                let d = u64::from(read_u16(e, 13).ok_or(Error::InvalidBitTable)?);
                let f = u64::from(read_u16(e, 15).ok_or(Error::InvalidBitTable)?);
                if c == 0 || d == 0 {
                    return Err(Error::InvalidBitTable);
                }
                let t0 = (a * f * 1_000_000 + d / 2) / d;
                let t1 = (t0 + c / 2) / c;
                let t2 = (t1 * 1_000_000 + c / 2) / c;
                write_u32(out, base + 0x04, t2 as u32);
                write_u32(out, base + 0x08, 0x0013_d620);
            }
            _ => continue,
        }
        mask |= 1u32 << idx;
        slots = (idx + 1) as u16;
    }
    out[0] = 0x01;
    out[1] = 0xff;
    out[2] = CLASS_PWR_EQUATION;
    out[3] = 0x00;
    write_u16(out, 0x04, slots);
    write_u32(out, 0x08, mask);
    Ok(())
}

/// Checks whether DCB 4.1 GPIO table contains an entry for `mapped_gpio_fn` (e.g. `0x200` / `POWER_ALERT`).
///
/// Matches `_nv059375rm` (`0xa6b370`) -> `_nv059995rm` (`0x2b6940`, `0xcb -> 0xdb`) -> `_nv030019rm` (`0x9e2bd0`):
/// when the INA3221 GPIO function byte is `0xcb`, `NV_PMGR_GPIO_POWER_ALERT` (`0x200`) maps to `maskEnable = 2`.
fn ina3221_mask_enable(rom: &[u8], gpio_func: u8) -> u32 {
    if gpio_func == 0xcb {
        let Ok(dcb) = dcb_header(rom) else {
            return 0;
        };
        let Some(gpio_ptr) = read_u16(dcb, 0x0a) else {
            return 0;
        };
        let Some(gpio) = rom.get(usize::from(gpio_ptr)..) else {
            return 0;
        };
        if gpio.len() >= 6 && gpio[0] == 0x41 && gpio[1] >= 6 && gpio[3] >= 5 {
            let hsz = usize::from(gpio[1]);
            let cnt = usize::from(gpio[2]);
            let esz = usize::from(gpio[3]);
            if let Some(entries) = gpio.get(hsz..hsz.saturating_add(cnt.saturating_mul(esz))) {
                for row in entries.chunks_exact(esz) {
                    // DCB GPIO func 0x16 / 0xcb corresponds to `POWER_ALERT` (`0x200` -> maskEnable=2).
                    if row[1] == 0xcb || row[1] == 0x16 {
                        return 2;
                    }
                }
            }
        }
    }
    0
}

/// Serializes `PMGR` class `0x27` (`PWR_DEVICE`, `0x7e20` B) from `BIT 'P'+0x28` v2.0.
///
/// Matches `_nv053399rm` (`0x953e90`), `_nv051501rm` (`0x960940`), `_nv015503rm` (`0x97bb80`),
/// `_nv059273rm` (`0xa8a430`), and `_nv053422rm` (`0x9732e0`).
pub fn serialize_pmgr_pwr_device_group_from_rom(
    rom: &[u8],
    pointers: (u32, u32),
    ina: Ina3221Config,
    out: &mut [u8; SS_SIZE_PWR_DEVICE_SET],
) -> Result<(), Error> {
    zero_bytes(out);
    let ptr = perf_table(rom, pointers, BIT_P_PWR_DEVICE_PTR).ok_or(Error::MissingBitTable)?;
    let tbl = rom.get(ptr as usize..).ok_or(Error::InvalidBitTable)?;
    if tbl.len() < 8 || tbl[0] != 0x20 || tbl[1] < 8 || tbl[2] < 21 || tbl[3] == 0 {
        return Err(Error::InvalidBitTable);
    }
    let hsz = usize::from(tbl[1]);
    let esz = usize::from(tbl[2]);
    let cnt = usize::from(tbl[3]).min(32);
    let entries = tbl
        .get(hsz..hsz.saturating_add(cnt.saturating_mul(esz)))
        .ok_or(Error::InvalidBitTable)?;

    let mut mask = 0u32;
    let mut slots = 0u16;
    let mut has_ba = false;
    let mask_enable = ina3221_mask_enable(rom, ina.gpio_func);

    for (idx, e) in entries.chunks_exact(esz).enumerate() {
        let base = 0x20 + idx * 0x3f0;
        match e[0] {
            0x00 | 0xff => continue,
            // INA3221 (`0x4e`): `_nv015503rm` (`0x97bb80`).
            0x01 => {
                out[base] = PWR_DEVICE_TYPE_INA3221;
                write_u32(out, base + 0x04, 0x0000_1000);
                out[base + 0x0c] = 0;
                for (ch, &mohm) in ina.shunt_mohm.iter().enumerate() {
                    if mohm > 0 && mohm <= 255 {
                        let off = base + 0x0e + ch * 4;
                        out[off] = 1;
                        write_u16(out, off + 2, (mohm as u16) << 8);
                    }
                }
                write_u16(out, base + 0x1a, read_u16(e, 11).unwrap_or(0x7407));
                write_u16(out, base + 0x1c, read_u16(e, 13).unwrap_or(0));
                write_u32(out, base + 0x20, mask_enable);
                write_u32(out, base + 0x24, 0x0000_1000);
            }
            // BA13HW (`0x07`): `_nv013043rm` (`0x299ce1`) + `_nv059273rm` (`0xa8a430`) + `_nv053422rm` (`0x9732e0`).
            0x02 => {
                has_ba = true;
                out[base] = PWR_DEVICE_TYPE_BA13HW;
                write_u32(out, base + 0x04, 0x0000_1000);
                let flags = e[1];
                let c9 = (flags >> 1) & 1; // bMonitorPower / edp
                let ca = (flags >> 2) & 1; // bMonitorCurrent
                let ce = (flags >> 4) & 1; // bIsEdp
                let d0 = e[5]; // winIdx
                out[base + 0x0c] = 1;
                out[base + 0x0d] = ce;
                out[base + 0x0e] = e[12]; // constW / edp
                out[base + 0x0f] = 0;
                out[base + 0x10] = 0;
                out[base + 0x11] = 0;
                let mut reg_d4 = 0x8000_0000u32 | u32::from(d0);
                if ca != 0 {
                    reg_d4 |= 1 << 28;
                }
                if c9 != 0 {
                    reg_d4 |= 1 << 29;
                }
                write_u32(out, base + 0x14, reg_d4);
                write_u32(out, base + 0x20, 0x0000_1000);
            }
            _ => continue,
        }
        mask |= 1u32 << idx;
        slots = (idx + 1) as u16;
    }

    out[0] = 0x01;
    out[1] = 0xff;
    out[2] = CLASS_PWR_DEVICE;
    out[3] = 0x00;
    write_u16(out, 0x04, slots);
    write_u32(out, 0x08, mask);
    if has_ba {
        // `_nv051501rm` (`0x9609d5`..`0x960a15`) + `_nv053399rm` (`0x953fbf`..`0x953fd0`).
        out[0x0c] = 1;
        write_u32(out, 0x10, PMGR_BA_PERF_SAMPLE_RATE_KHZ);
    }
    Ok(())
}

/// Serializes `PMGR` class `0x28` (`PWR_CHANNEL` + `PWR_CHRELATIONSHIP`, `0x3240` B) from `BIT 'P'+0x3c` v2.0.
///
/// Matches `_nv053368rm` (`0x9506c0`) and `_nv013045rm` (`0x28e160`).
/// Returns `(channel_mask, total_gpu_mask)`.
pub fn serialize_pmgr_pwr_channel_group_from_rom(
    rom: &[u8],
    pointers: (u32, u32),
    out: &mut [u8; SS_SIZE_PWR_CHANNEL_SET],
) -> Result<(u32, u32), Error> {
    zero_bytes(out);
    let ptr = perf_table(rom, pointers, BIT_P_PWR_MONITOR_PTR).ok_or(Error::MissingBitTable)?;
    let tbl = rom.get(ptr as usize..).ok_or(Error::InvalidBitTable)?;
    if tbl.len() < 6 || tbl[0] != 0x20 || tbl[1] < 6 || tbl[2] < 16 || tbl[3] == 0 {
        return Err(Error::InvalidBitTable);
    }
    let hsz = usize::from(tbl[1]);
    let esz = usize::from(tbl[2]);
    let cnt = usize::from(tbl[3]).min(32);
    let rel_esz = usize::from(tbl[4]);
    let rel_cnt = usize::from(tbl[5]).min(32);

    let ch_end = hsz.saturating_add(cnt.saturating_mul(esz));
    let ch_entries = tbl.get(hsz..ch_end).ok_or(Error::InvalidBitTable)?;

    let mut ch_mask = 0u32;
    let mut phys_mask = 0u32;
    let mut total_mask = 0u32;
    let mut ch_slots = 0u16;

    for (idx, e) in ch_entries.chunks_exact(esz).enumerate() {
        let base = 0x30 + idx * 0x150;
        let ch_type = match e[0] {
            0x00 | 0xff => continue,
            0x01 => 0x03, // sensor channel
            0x02 => 0x01, // summation channel
            _ => continue,
        };
        let pwr_rail = e[1];
        if pwr_rail == 0xf5 && total_mask == 0 {
            total_mask = 1u32 << idx;
        }
        out[base] = ch_type;
        write_u32(out, base + 0x04, u32::from(pwr_rail));
        write_u32(out, base + 0x0c, 0x0000_1000); // pwrCorrFactor = 1.0
                                                  // `e[6..10]` = voltFixed (0x1000 / 0x1800), `e[10..14]` = curr/pwr param (`0x34`).
        write_u32(out, base + 0x18, read_u32(e, 6).unwrap_or(0x0000_1000));
        write_u32(out, base + 0x1c, read_u32(e, 10).unwrap_or(0));
        // `0x20` = dependant/hw param (`0x18`, `0x50`, `0x5b` for summation channels).
        // `e[14]`, `e[15]` -> `base+0x30`, `base+0x31` (relIdxFirst/Last or pwrDevIdx/ProvIdx).
        out[base + 0x30] = e[14];
        out[base + 0x31] = e[15];

        ch_mask |= 1u32 << idx;
        if ch_type == 0x03 {
            phys_mask |= 1u32 << idx;
        }
        ch_slots = (idx + 1) as u16;
    }

    // Parse relationship entries immediately following the channel table.
    let rel_base = 0x2a30;
    let mut rel_mask = 0u32;
    let mut rel_slots = 0u16;
    if rel_esz >= 6 && rel_cnt > 0 {
        let rel_end = ch_end.saturating_add(rel_cnt.saturating_mul(rel_esz));
        let rel_entries = tbl.get(ch_end..rel_end).ok_or(Error::InvalidBitTable)?;
        for (idx, r) in rel_entries.chunks_exact(rel_esz).enumerate() {
            if r[0] == 0x00 || r[0] == 0xff {
                continue;
            }
            let base = rel_base + 0x10 + idx * 0x40;
            // VBIOS type 1 -> RM/PMU type 0 (`PWR_CHRELATIONSHIP_WEIGHT`).
            out[base] = 0x00;
            out[base + 0x04] = r[1]; // chIdx
            write_u32(out, base + 0x08, read_u32(r, 2).unwrap_or(0)); // weight (FXP20.12)
            rel_mask |= 1u32 << idx;
            rel_slots = (idx + 1) as u16;
        }
    }

    out[0] = 0x01;
    out[1] = 0xff;
    out[2] = CLASS_PWR_CHANNEL;
    out[3] = 0x00;
    write_u16(out, 0x04, ch_slots);
    write_u32(out, 0x08, ch_mask);
    out[0x0c] = 0x02; // sampleCount (stock `_nv053368rm` +0xdd9)
    write_u16(out, 0x12, 100); // samplingPeriodms = 100
    write_u32(out, 0x14, if total_mask != 0 { total_mask } else { 1 });
    write_u32(out, 0x18, phys_mask);
    write_u32(out, 0x1c, ch_mask);
    for b in &mut out[0x20..0x25] {
        *b = 0xff;
    }

    out[rel_base] = 0x01;
    out[rel_base + 1] = 0xff;
    out[rel_base + 2] = 0xff;
    out[rel_base + 3] = 0x00;
    write_u16(out, rel_base + 0x04, rel_slots);
    write_u32(out, rel_base + 0x08, rel_mask);

    // Compute transitive `dependentChMask` (`+0x20`) for summation channels (`type == 1`).
    for _pass in 0..4 {
        for idx in 0..32 {
            if (ch_mask & (1u32 << idx)) == 0 {
                continue;
            }
            let base = 0x30 + idx * 0x150;
            if out[base] != 0x01 {
                continue;
            }
            let first = usize::from(out[base + 0x30]);
            let last = usize::from(out[base + 0x31]);
            let mut dep = 0u32;
            for r_idx in first..=last.min(31) {
                if (rel_mask & (1u32 << r_idx)) == 0 {
                    continue;
                }
                let ch = usize::from(out[rel_base + 0x10 + r_idx * 0x40 + 0x04]);
                if ch < 32 {
                    dep |= 1u32 << ch;
                    let ch_base = 0x30 + ch * 0x150;
                    if out[ch_base] == 0x01 {
                        dep |= read_u32(out, ch_base + 0x20).unwrap_or(0);
                    }
                }
            }
            write_u32(out, base + 0x20, dep);
        }
    }

    Ok((ch_mask, if total_mask != 0 { total_mask } else { 1 }))
}

/// Builds `RM_PMU_UNIT_PMGR` `GPIO_INIT_CFG` (`op = 4`, `0xd4` B) from DCB 4.1 GPIO table.
///
/// Matches `_nv030065rm` (`0x9e60b0`) and `_nv030069rm` (`0x9e5f50`).
pub fn build_gpio_init_cfg_rpc_from_rom(
    rom: &[u8],
    rpc: &mut [u8; RPC_SIZE_GPIO_INIT_CFG],
) -> Result<(), Error> {
    zero_bytes(rpc);
    let dcb = dcb_header(rom)?;
    let gpio_ptr = usize::from(read_u16(dcb, 0x0a).ok_or(Error::InvalidGpioTable)?);
    let gpio = rom.get(gpio_ptr..).ok_or(Error::InvalidGpioTable)?;
    if gpio.len() < 6 || gpio[0] != 0x41 || gpio[1] < 6 || gpio[3] < 5 {
        return Err(Error::InvalidGpioTable);
    }
    let hsz = usize::from(gpio[1]);
    let cnt = usize::from(gpio[2]).min(64);
    let esz = usize::from(gpio[3]);
    let entries = gpio
        .get(hsz..hsz.saturating_add(cnt.saturating_mul(esz)))
        .ok_or(Error::InvalidGpioTable)?;

    rpc[0] = 0x00;
    rpc[1] = UNIT_PMGR;
    rpc[2] = FUNC_GPIO_INIT_CFG;
    rpc[0x10] = cnt as u8;

    for (idx, row) in entries.chunks_exact(esz).enumerate() {
        let func = row[1];
        if func == 0xff {
            continue;
        }
        let off_data = row[2];
        let on_data = row[3] & 0x7f;
        let b4 = row[4];
        // DCB 4.1 GPIO byte 4: active-low / output-enable / init-state flags.
        let mut flags = 0u8;
        if (b4 & 0x10) != 0 && (b4 & 0x80) == 0 {
            flags |= 0x04;
        }
        if (b4 & 0x80) != 0 && (b4 & 0x20) != 0 {
            flags |= 0x0b;
        }
        let dst = 0x11 + idx * 3;
        rpc[dst] = flags;
        rpc[dst + 1] = on_data;
        rpc[dst + 2] = off_data;
    }
    Ok(())
}

/// Builds `RM_PMU_UNIT_PMGR` `PMGR_LOAD` (`op = 2`, `0x14` B) with `patch_mask = 0` (`_nv051627rm`).
pub fn build_pmgr_load_rpc() -> [u8; RPC_SIZE_PMGR_LOAD] {
    let mut rpc = [0u8; RPC_SIZE_PMGR_LOAD];
    rpc[0] = 0x00;
    rpc[1] = UNIT_PMGR;
    rpc[2] = FUNC_PMGR_LOAD;
    rpc
}

/// Builds `RM_PMU_UNIT_PMGR` `PMGR_UNLOAD` (`op = 3`, `0x10` B) (`_nv051631rm`).
pub fn build_pmgr_unload_rpc() -> [u8; RPC_SIZE_PMGR_UNLOAD] {
    let mut rpc = [0u8; RPC_SIZE_PMGR_UNLOAD];
    rpc[0] = 0x00;
    rpc[1] = UNIT_PMGR;
    rpc[2] = FUNC_PMGR_UNLOAD;
    rpc
}

/// Initializes the `0xe20`-byte `0x28` status surface buffer at `0x38690` (`_nv053371rm` `0x950a80`).
pub fn init_pwr_monitor_get_status_buf(chan_mask: u32, buf: &mut [u8; SS_SIZE_PWR_MONITOR_STATUS]) {
    zero_bytes(buf);
    buf[0] = 0x01;
    buf[1] = 0xff;
    buf[2] = CLASS_PWR_CHANNEL;
    buf[3] = 0x00;
    write_u16(buf, 0x04, 12);
    write_u32(buf, 0x08, chan_mask);
}

/// Builds the `0x14`-byte `BOARDOBJ_GRP_CMD` copy-out RPC (`op = 0, class = 0x28, bCopyOut = 1`).
pub fn build_pwr_monitor_get_status_rpc() -> [u8; RPC_SIZE_BOARDOBJGRP_CMD] {
    let mut rpc = [0u8; RPC_SIZE_BOARDOBJGRP_CMD];
    rpc[0] = 0x00;
    rpc[1] = UNIT_PMGR;
    rpc[2] = FUNC_BOARDOBJ_GRP_CMD;
    rpc[0x10] = CLASS_PWR_CHANNEL;
    rpc[0x11] = 0x01; // bCopyOut = true
    rpc
}

/// Decodes total GPU board power (mW) from the `0xe20`-byte `0x28` copy-out reply (`_nv053367rm` + `_nv051683rm`).
///
/// Sums the first dword of sample 2 (`entry + 0x20`, where `entry = 0x10 + 0x60 * ch`) for
/// each channel bit set in `total_mask`.
pub fn parse_pwr_monitor_get_status_mw(
    buf: &[u8; SS_SIZE_PWR_MONITOR_STATUS],
    total_mask: u32,
) -> Option<u32> {
    let mut total_mw = 0u32;
    let mut any = false;
    for ch in 0..32 {
        if (total_mask & (1u32 << ch)) == 0 {
            continue;
        }
        let off = 0x10 + ch * 0x60 + 0x20;
        let mw = read_u32(buf, off)?;
        total_mw = total_mw.saturating_add(mw);
        any = true;
    }
    if any && total_mw > 0 {
        Some(total_mw)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serialize_0x2a_matches_gp106_layout() {
        let cfg = Ina3221Config {
            port: 2,
            addr_7bit: 0x40,
            gpio_func: 0xcb,
            shunt_mohm: [5, 5, 2],
        };
        let mut buf = [0u8; SS_SIZE_I2C_DEVICE_SET];
        serialize_pmgr_i2c_device_group(cfg, &mut buf);
        assert_eq!(&buf[0..4], &[0x01, 0xff, 0x2a, 0x00]);
        assert_eq!(u32::from_le_bytes(buf[4..8].try_into().unwrap()), 1);
        assert_eq!(u32::from_le_bytes(buf[8..12].try_into().unwrap()), 1);
        assert_eq!(buf[0x10], 0x4e);
        assert_eq!(
            u16::from_le_bytes(buf[0x16..0x18].try_into().unwrap()),
            0x80
        );
        assert_eq!(
            u32::from_le_bytes(buf[0x18..0x1c].try_into().unwrap()),
            0x0c28
        );
        assert_eq!(u32::from_le_bytes(buf[0x1c..0x20].try_into().unwrap()), 2);
    }

    #[test]
    fn status_copyout_roundtrip() {
        let mut buf = [0u8; SS_SIZE_PWR_MONITOR_STATUS];
        init_pwr_monitor_get_status_buf(0xcdb, &mut buf);
        assert_eq!(&buf[0..4], &[0x01, 0xff, 0x28, 0x00]);
        assert_eq!(u32::from_le_bytes(buf[8..12].try_into().unwrap()), 0xcdb);
        assert_eq!(parse_pwr_monitor_get_status_mw(&buf, 1), None);

        // Write 11,810 mW into channel 0 sample 2 (`0x10 + 0x20 = 0x30`).
        buf[0x30..0x34].copy_from_slice(&11_810u32.to_le_bytes());
        assert_eq!(parse_pwr_monitor_get_status_mw(&buf, 1), Some(11_810));
    }

    #[test]
    fn rpc_builders_match_unit_0x18_layout() {
        let load = build_pmgr_load_rpc();
        assert_eq!(load[0..4], [0x00, 0x18, 0x02, 0x00]);
        assert_eq!(load[0x10..0x14], [0, 0, 0, 0]);

        let unload = build_pmgr_unload_rpc();
        assert_eq!(unload[0..4], [0x00, 0x18, 0x03, 0x00]);

        let status = build_pwr_monitor_get_status_rpc();
        assert_eq!(status[0..4], [0x00, 0x18, 0x00, 0x00]);
        assert_eq!(status[0x10], 0x28);
        assert_eq!(status[0x11], 0x01);
    }
}
