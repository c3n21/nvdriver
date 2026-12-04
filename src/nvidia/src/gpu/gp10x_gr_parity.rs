//! Pascal (GP102/GP104/GP106/GP107) graphics-engine steps taken from the 580.178.04 binary,
//! for the Nouveau-derived Pascal GR path in `kernel/gp107_gr.rs` and `kernel/gp107_firmware.rs`.
//!
//! Evidence: `reports/gp106/golden-context-rea.md` ([D] disassembly of `nv-kernel.o_binary`,
//! sha256 5269a23f…6f4b; [E] the original GR HAL setters run under Unicorn by
//! `tools/gp106/gr_hal.py`). Chip HAL indexes 0x1e/0x1f/0x20/0x21 (GP102/GP104/GP106/GP107) bind
//! the same bodies for every slot used here; GV100 (0x23) differs and is not served by this module.
use super::registers::RegisterIo;
use nv_rs_abi::NvStatus;

/// PGRAPH FIFO access control.
pub const FIFO_ACCESS: u32 = 0x40_0500;
/// The two enable bits `_nv033529rm` sets and clears together.
pub const FIFO_ACCESS_ENABLE: u32 = 0x0001_0001;
/// PGRAPH interrupt status.
pub const GR_INTR: u32 = 0x40_0100;
/// First zcull map register (GPC broadcast region 0x418000 + 0x980).
pub const ZCULL_MAP: u32 = 0x41_8980;
/// `_nv033418rm` (GR HAL slot +0xea8 on every Pascal chip) writes exactly four zcull map
/// registers, 0x418980..0x41898c, whatever the TPC count; GV100's `_nv033420rm` sizes it from
/// the topology instead.
pub const ZCULL_MAP_REGISTERS: usize = 4;
/// Entries per zcull map register: eight 3-bit values in 4-bit lanes.
pub const ZCULL_MAP_ENTRIES: usize = 8;

/// `_nv033529rm(gpu, gr, enable)`: read `0x400500`, then write it back with bits 16 and 0 set
/// (`enable`) or cleared (`& 0xfffe_fffe`). The original only logs when Graphics+0x50 is set,
/// which changes no register.
pub fn set_fifo_access<R: RegisterIo + ?Sized>(io: &mut R, enable: bool) -> Result<(), NvStatus> {
    let value = io.read32(FIFO_ACCESS)?;
    let value = if enable {
        value | FIFO_ACCESS_ENABLE
    } else {
        value & !FIFO_ACCESS_ENABLE
    };
    io.write32(FIFO_ACCESS, value)
}

/// Acknowledges a FECS host interrupt the way 580's GR stall service brackets every GR
/// interrupt: `_nv033485rm` -> `_nv032696rm` calls `_nv033529rm(…, 0)` on entry and
/// `_nv033529rm(…, 1)` on each of its exits, so PGRAPH FIFO access is enabled again when the
/// service returns.
///
/// `acknowledge` performs the source-specific clear between the two (the FECS host interrupt
/// clear the caller already issues); it runs only when `pending` is non-zero, and so does the
/// bracket, so a chip whose FECS raises nothing at boot sees no extra access.
pub fn service_gr_interrupt<R, F>(
    io: &mut R,
    pending: u32,
    acknowledge: F,
) -> Result<bool, NvStatus>
where
    R: RegisterIo + ?Sized,
    F: FnOnce(&mut R) -> Result<(), NvStatus>,
{
    if pending == 0 {
        return Ok(false);
    }
    set_fifo_access(io, false)?;
    let acknowledged = acknowledge(io);
    // Every exit of the original re-enables access, including the failure ones.
    let restored = set_fifo_access(io, true);
    acknowledged?;
    restored?;
    Ok(true)
}

/// Packs the zcull map for the Pascal topology: `tile[i]` is the GPC of screen tile `i` for
/// `i < tpc_total`, each GPC's TPCs are numbered in tile order, and eight entries go into each
/// register in 4-bit lanes, low lane first. Returns exactly the four words `_nv033418rm` writes.
///
/// The entry values are those the existing Pascal path computes (Nouveau gf100_gr_init_zcull);
/// what 580 changes is the register count, which is fixed at four.
pub fn zcull_map(tile: &[u8], tpc_total: usize, gpcs: usize) -> Option<[u32; ZCULL_MAP_REGISTERS]> {
    const MAX_GPCS: usize = 8;
    if tpc_total > ZCULL_MAP_REGISTERS * ZCULL_MAP_ENTRIES
        || tpc_total > tile.len()
        || gpcs > MAX_GPCS
    {
        return None;
    }
    let mut bank = [0u32; MAX_GPCS];
    let mut words = [0u32; ZCULL_MAP_REGISTERS];
    for (index, &gpc) in tile.iter().take(tpc_total).enumerate() {
        let gpc = usize::from(gpc);
        if gpc >= gpcs {
            return None;
        }
        let slot = bank.get_mut(gpc)?;
        if *slot > 7 {
            return None;
        }
        let lane = (index % ZCULL_MAP_ENTRIES) as u32 * 4;
        *words.get_mut(index / ZCULL_MAP_ENTRIES)? |= *slot << lane;
        *slot += 1;
    }
    Some(words)
}

#[cfg(test)]
#[path = "gp10x_gr_parity_tests.rs"]
mod tests;
