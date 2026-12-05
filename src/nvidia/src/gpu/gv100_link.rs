//! Original GV100 _nv017755 -> _nv017105 link-control operation. The body is
//! the chip-neutral [`crate::gpu::xp_link`] core (same binding on GP106); this
//! module supplies the GV100 StateLoad owner: the _nv031156 access validator,
//! the configured BIF timer and the policy-aware +0x4a0/+0x4a8 callbacks.
use super::{set_4a0, set_4a8, LoadInputs, LoadIo, LoadState};
use crate::gpu::registers::RegisterIo;
use crate::gpu::xp_link::{self, LinkIo, LinkState};
use core::num::NonZeroU32;
use nv_rs_abi::NvStatus;

struct Owner<'a, B> {
    io: &'a mut B,
    p: &'a LoadInputs,
    // The +0x4a0/+0x4a8 predicates read StateLoad fields this path never
    // changes; the link fields it does change live in LinkState meanwhile.
    s: &'a LoadState,
}
impl<B: LoadIo> RegisterIo for Owner<'_, B> {
    fn read32(&mut self, offset: u32) -> Result<u32, NvStatus> {
        self.io.read32(offset)
    }
    fn write32(&mut self, offset: u32, value: u32) -> Result<(), NvStatus> {
        self.io.write32(offset, value)
    }
}
impl<B: LoadIo> LinkIo for Owner<'_, B> {
    fn begin_link_timeout(&mut self) -> Result<NonZeroU32, NvStatus> {
        self.io.begin_bif_timeout()
    }
    fn check_link_timeout(&mut self, source_line: u32) -> Result<NvStatus, NvStatus> {
        self.io.check_bif_timeout(source_line)
    }
    fn control_80(&mut self, enabled: bool) -> Result<(), NvStatus> {
        set_4a0(self.io, self.p, self.s, enabled)
    }
    fn control_100(&mut self, enabled: bool) -> Result<(), NvStatus> {
        set_4a8(self.io, self.p, self.s, enabled)
    }
}
fn run<B: LoadIo, R>(
    io: &mut B,
    p: &LoadInputs,
    s: &mut LoadState,
    body: impl FnOnce(&mut Owner<'_, B>, &mut LinkState) -> R,
) -> R {
    let mut link = LinkState {
        gen2_allowed: s.power.bif_954,
        gen3_allowed: s.power.bif_955,
        gpu_4de5: p.gpu_4de5,
        stored_speed: s.bif_9a8,
        failures: s.bif_9ac,
        saved_80: s.bif_12c8,
        saved_100: s.bif_12c9,
    };
    let result = body(&mut Owner { io, p, s: &*s }, &mut link);
    // Published on every exit, including checked faults (partial state kept).
    s.bif_9a8 = link.stored_speed;
    s.bif_9ac = link.failures;
    s.bif_12c8 = link.saved_80;
    s.bif_12c9 = link.saved_100;
    result
}
/// Execute original +0x468 wrapper, including prerequisite validation and speed
/// publication. Original _nv031156 software validation is implemented directly;
/// its conditional OS PCI lookup must be actually implemented by the backend.
pub fn select_link_mode<B: LoadIo>(
    io: &mut B,
    p: &LoadInputs,
    s: &mut LoadState,
    requested: u32,
) -> Result<NvStatus, NvStatus> {
    let status = super::access::validate(io, &p.access)?;
    if status != NvStatus::OK {
        return Ok(status);
    }
    run(io, p, s, |owner, link| {
        xp_link::select_link_mode(owner, link, requested)
    })
}
/// Exact selected _nv017105 physical operation. Executed status failures restore
/// saved controls; checked backend faults stop with partial state retained.
pub fn train_link<B: LoadIo>(
    io: &mut B,
    p: &LoadInputs,
    s: &mut LoadState,
    mode: u32,
) -> Result<NvStatus, NvStatus> {
    run(io, p, s, |owner, link| {
        xp_link::train_link(owner, link, mode)
    })
}
