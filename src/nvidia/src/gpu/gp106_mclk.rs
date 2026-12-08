//! GP106 GDDR5 memory-clock SEQ execution framework (T-M7C).
//!
//! Ported execution model and fail-closed review rules from upstream #554
//! (`abae3075`), adapted to GP106's REA-derived SEQ submission path (`[D]`)
//! without any trace-derived script bytes or GP104/GP102 tables.
//!
//! Evidence tags:
//! - `[D]` 580.178.04 `.text` offsets in `nv-kernel.o_binary`
//! - `[T]` stock GP106 mmiotrace observation (`reports/gp106/trace1-stock.md`)
//! - `[I]` framework design / inference

use super::gp106_therm;
use super::legacy_hal::chip::ChipId;
use super::pmu_fbq;
use nv_rs_abi::NvStatus;

/// `[D]` `_nv016035rm` (`0xa45f44`): super-surface staging offset for SEQ scripts.
pub const SEQ_SURFACE_OFFSET: u32 = 0x0020_6f60;
/// `[D]` `_nv016035rm` (`0xa45ec9`): maximum SEQ script size in bytes (`<= 0x700`).
pub const SEQ_MAX_BYTES: usize = 0x700;
pub const SEQ_MAX_WORDS: usize = SEQ_MAX_BYTES / 4;

/// `[D]` `_nv016027rm` (`0xa46e9d`): super-surface offset where PMU writes SEQ results.
pub const SEQ_RESULT_OFFSET: u32 = 0x0020_7660;
/// `[D]` `_nv016035rm` (`0xa45ed6`): maximum SEQ result buffer size in bytes (`<= 0x300`).
pub const SEQ_MAX_RESULT_BYTES: usize = 0x300;
pub const SEQ_MAX_RESULT_SLOTS: usize = SEQ_MAX_RESULT_BYTES / 4;

/// `[D]` `_nv016035rm` (`0xa45fa9`): SEQ RPC payload length in bytes.
pub const SEQ_RPC_BYTES: usize = 0x20;
/// `[D]` `_nv016035rm` (`0xa45f96`): `RM_PMU_UNIT_SEQ`.
pub const PMU_UNIT_SEQ: u8 = 0x02;
/// `[D]` `_nv052461rm` (`0xa06522..0xa0655c`): synchronous RPC flags (`flags & 3 == 0`,
/// `callback == NULL`). `pmu_fbq::execute_with_scratch` only implements this path and
/// returns `NO_CALLBACK` (`0x3d`) when `flags & 3 == 1` (`0x01` async with callback).
pub const SEQ_RPC_FLAGS_SYNC: u8 = 0x00;
/// `[D]` `_nv016035rm` (`0xa45f96`): async-with-callback RPC flags (`0x01`).
pub const SEQ_RPC_FLAGS_ASYNC_CB: u8 = 0x01;
/// `[D]` `_nv016035rm` (`0xa45fb1`): selector 0 (run SEQ script from super-surface).
pub const SEQ_SELECTOR_RUN: u8 = 0x00;

/// `[D]` SEQ opcodes from `_nv056244rm` (`0xa47820`), `_nv056245rm` (`0xa47920`),
/// and emitters (`0xa49350..0xa49aa0`).
pub const SEQ_OP_SET_VALUE: u16 = 0x00;
pub const SEQ_OP_SET_REG: u16 = 0x01;
pub const SEQ_OP_SAVE_REG: u16 = 0x0b;
pub const SEQ_OP_WAIT: u16 = 0x13;
pub const SEQ_OP_GUARD: u16 = 0x14;
pub const SEQ_OP_POLL: u16 = 0x15;
pub const SEQ_OP_EXIT: u16 = 0x16;
pub const SEQ_OP_FB_STOP: u16 = 0x20;
pub const SEQ_OP_WRITE_REG: u16 = 0x21;
pub const SEQ_OP_LOAD_RESULT: u16 = 0x22;
pub const SEQ_OP_LOAD_RESULT_ALT: u16 = 0x23;
pub const SEQ_OP_DELAY_US: u16 = 0x2e;
pub const SEQ_OP_INTERLOCK_SLOT: u16 = 0x34;
pub const SEQ_OP_INTERLOCK_SLOT_ALT: u16 = 0x35;

/// GP106 has up to 3 active FBPs (`0x7` mask from fuses).
pub const GP106_MAX_FBPS: usize = 3;
/// `[D]` `_nv040627rm` (`0x725dcc`): per-FBP register stride.
pub const FBP_STRIDE: u32 = 0x4000;
/// `[D]` `_nv040627rm` (`0x725dcc`), `_nv020821rm` (`0x223d93`): per-FBP training status.
pub const FBPA_TRAINING_STATUS_BASE: u32 = 0x0090_0974;
pub const TRAINING_STATUS_MASK: u32 = 0x0f;
pub const FBPA_050_BASE: u32 = 0x0090_0050;

pub const MAX_STEPS: usize = 16;

const INVALID_ARGUMENT: NvStatus = NvStatus::INVALID_ARGUMENT;
const INVALID_STATE: NvStatus = NvStatus(0x40);
const NOT_READY: NvStatus = NvStatus(0x3a);
const NOT_SUPPORTED: NvStatus = NvStatus(0x56);

/// `0x900050 + fbp * 0x4000` bits 15:8: `0x04` at P8/safe, `0x10` at high speed.
pub const fn fbpa_050_rmw(current: u32, high_speed: bool) -> u32 {
    (current & 0xffff_00ff) | if high_speed { 0x0000_1000 } else { 0x0000_0400 }
}

/// Summary of a validated SEQ script.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeqScriptInfo {
    pub word_count: usize,
    pub result_slots: u16,
    pub has_display_interlock: bool,
}

impl SeqScriptInfo {
    pub const fn script_bytes(self) -> u32 {
        (self.word_count * 4) as u32
    }

    pub const fn result_bytes(self) -> u32 {
        (self.result_slots as u32) * 4
    }
}

const fn is_display_interlock_opcode(opcode: u16) -> bool {
    matches!(
        opcode,
        SEQ_OP_SAVE_REG
            | SEQ_OP_GUARD
            | SEQ_OP_FB_STOP
            | SEQ_OP_LOAD_RESULT
            | SEQ_OP_LOAD_RESULT_ALT
            | SEQ_OP_INTERLOCK_SLOT
            | SEQ_OP_INTERLOCK_SLOT_ALT
    )
}

const fn is_result_slot_opcode(opcode: u16) -> bool {
    matches!(
        opcode,
        SEQ_OP_LOAD_RESULT
            | SEQ_OP_LOAD_RESULT_ALT
            | SEQ_OP_INTERLOCK_SLOT
            | SEQ_OP_INTERLOCK_SLOT_ALT
    )
}

/// Validate a `(word_count << 16) | opcode` SEQ script stream without stripping
/// display interlock records (`0x14`, `0x0b`, `0x22`, `0x34`, `0x20`).
pub fn validate_seq_script(words: &[u32]) -> Result<SeqScriptInfo, NvStatus> {
    if words.is_empty() || words.len() > SEQ_MAX_WORDS {
        return Err(INVALID_ARGUMENT);
    }
    let mut idx = 0usize;
    let mut last_opcode = 0u16;
    let mut last_count = 0usize;
    let mut max_slot: Option<usize> = None;
    let mut has_display_interlock = false;

    while idx < words.len() {
        let hdr = words[idx];
        let opcode = (hdr & 0xffff) as u16;
        let count = (hdr >> 16) as usize;
        if count == 0 || idx.checked_add(count).is_none_or(|end| end > words.len()) {
            return Err(INVALID_ARGUMENT);
        }
        if is_display_interlock_opcode(opcode) {
            has_display_interlock = true;
        }
        if is_result_slot_opcode(opcode) {
            if count < 2 {
                return Err(INVALID_ARGUMENT);
            }
            let slot = (words[idx + 1] & 0xff) as usize;
            if (slot + 1) * 4 > SEQ_MAX_RESULT_BYTES {
                return Err(INVALID_ARGUMENT);
            }
            max_slot = Some(match max_slot {
                Some(prev) if prev > slot => prev,
                _ => slot,
            });
        }
        last_opcode = opcode;
        last_count = count;
        idx += count;
    }

    // `[D]` `_nv056265rm` (`0xa494f0`): scripts end with 2-word EXIT (`0x16`).
    if last_opcode != SEQ_OP_EXIT || last_count != 2 {
        return Err(INVALID_ARGUMENT);
    }

    let result_slots = match max_slot {
        Some(slot) => (slot + 1) as u16,
        None => 0,
    };

    Ok(SeqScriptInfo {
        word_count: words.len(),
        result_slots,
        has_display_interlock,
    })
}

/// Build the `0x20`-byte synchronous SEQ RPC payload (`_nv016035rm` `0xa45f75..0xa45fc5`
/// with `_nv052461rm` `0xa06522` synchronous flags `0x00`).
pub fn build_seq_rpc(
    script_bytes: u32,
    result_bytes: u32,
) -> Result<[u8; SEQ_RPC_BYTES], NvStatus> {
    if script_bytes == 0
        || (script_bytes as usize) > SEQ_MAX_BYTES
        || !script_bytes.is_multiple_of(4)
        || (result_bytes as usize) > SEQ_MAX_RESULT_BYTES
        || !result_bytes.is_multiple_of(4)
    {
        return Err(INVALID_ARGUMENT);
    }
    let mut rpc = [core::hint::black_box(0u8); SEQ_RPC_BYTES];
    rpc[0] = SEQ_RPC_FLAGS_SYNC;
    rpc[1] = PMU_UNIT_SEQ;
    rpc[2] = SEQ_SELECTOR_RUN;
    let sb = script_bytes.to_le_bytes();
    let rb = result_bytes.to_le_bytes();
    let mut i = 0;
    while i < 4 {
        rpc[0x18 + i] = sb[i];
        rpc[0x1c + i] = rb[i];
        i += 1;
    }
    Ok(rpc)
}

/// Reject PRI-error words (`0xbad.....`) and all-ones (`0xffffffff`) before
/// checking `TRAINING_STATUS_MASK` (imported fail-closed rule from #554 `abae3075`).
pub const fn training_status_ok(status: u32) -> bool {
    status != u32::MAX && (status >> 20) != 0xbad && (status & TRAINING_STATUS_MASK) == 0
}

/// Verify DRAM training is clean on every active FBP in `fbp_mask`.
/// Rejects an empty or out-of-range `fbp_mask` and any failed register read.
pub fn training_clean(fbp_mask: u8, mut read: impl FnMut(u32) -> Option<u32>) -> bool {
    if fbp_mask == 0 || (fbp_mask >> GP106_MAX_FBPS) != 0 {
        return false;
    }
    let mut fbp = 0usize;
    while fbp < GP106_MAX_FBPS {
        if (fbp_mask & (1 << fbp)) != 0 {
            let reg = FBPA_TRAINING_STATUS_BASE + (fbp as u32) * FBP_STRIDE;
            if !read(reg).is_some_and(training_status_ok) {
                return false;
            }
        }
        fbp += 1;
    }
    true
}

/// Board and session preconditions required before any GP106 MCLK transition.
pub struct BoardPreconditions<'a> {
    pub chip: ChipId,
    pub rom: &'a [u8],
    pub pci_subsystem: u32,
    pub fbp_mask: u8,
    pub pmu_session_up: bool,
}

impl BoardPreconditions<'_> {
    pub fn verify(&self) -> Result<(), NvStatus> {
        if !matches!(self.chip, ChipId::Gp106) {
            return Err(NOT_SUPPORTED);
        }
        if !self.pmu_session_up {
            return Err(NOT_READY);
        }
        if self.fbp_mask == 0 || (self.fbp_mask >> GP106_MAX_FBPS) != 0 {
            return Err(INVALID_STATE);
        }
        gp106_therm::verify_policy_identity(self.rom, self.pci_subsystem)
            .map_err(|_| NOT_SUPPORTED)?;
        Ok(())
    }
}

/// Known MCLK operating points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MclkTarget {
    P8,
    P2,
    P0,
}

/// Current MCLK state tracked by [`MclkController`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MclkState {
    Known(MclkTarget),
    Intermediate,
    LatchedFailure,
}

/// One host-side step in a transition built by [`MclkScriptBuilder`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MclkStep<'a> {
    Fbpa050 {
        high_speed: bool,
    },
    Pairs(&'a [(u32, u32)]),
    Write(u32, u32),
    WriteIf {
        reg: u32,
        expected: u32,
        value: u32,
    },
    /// Slice `[start .. start + len]` inside the caller's `script_buf`.
    Seq {
        start: u16,
        len: u16,
    },
    CheckTraining,
}

/// Builder interface for GP106 MCLK transitions (T-M7B).
///
/// The execution framework accepts scripts only through this trait and embeds
/// zero script bytes. Returns the number of steps populated in `steps_buf`.
pub trait MclkScriptBuilder {
    fn build_transition<'a>(
        &self,
        from: MclkTarget,
        to: MclkTarget,
        script_buf: &mut [u32; SEQ_MAX_WORDS],
        steps_buf: &mut [MclkStep<'a>; MAX_STEPS],
    ) -> Result<usize, NvStatus>;
}

/// Hardware + PMU transport interface used by [`MclkController`].
pub trait MclkIo {
    fn pmu_session_up(&self) -> bool;
    fn read32(&mut self, reg: u32) -> Result<u32, NvStatus>;
    fn write32(&mut self, reg: u32, value: u32) -> Result<(), NvStatus>;
    fn submit_seq(
        &mut self,
        script_words: &[u32],
        rpc: &mut [u8; SEQ_RPC_BYTES],
        results_out: &mut [u32],
    ) -> Result<(), NvStatus>;
    fn mclk_reads_p8(&mut self) -> Result<bool, NvStatus>;
}

/// Submit a validated SEQ script through `pmu_fbq::Transport` and `pmu_fbq::Io`.
///
/// Stages the script at `SEQ_SURFACE_OFFSET` (`0x206f60`) in 64-byte chunks to
/// keep kernel stack frames small, flushes the bus, posts the synchronous `0x20`-byte
/// SEQ RPC (`00 02 00 ...`, `+0x18 = script_bytes`, `+0x1c = result_bytes`), and
/// reads back any `result_bytes` from `SEQ_RESULT_OFFSET` (`0x207660`).
pub fn submit_seq_via_fbq<S: pmu_fbq::Io>(
    io: &mut S,
    transport: &mut pmu_fbq::Transport,
    script_words: &[u32],
    rpc: &mut [u8; SEQ_RPC_BYTES],
    results_out: &mut [u32],
) -> Result<SeqScriptInfo, NvStatus> {
    if !transport.is_ready() || transport.has_failed() {
        return Err(NOT_READY);
    }
    let info = validate_seq_script(script_words)?;
    let expected_rpc = build_seq_rpc(info.script_bytes(), info.result_bytes())?;
    let mut idx = 0;
    while idx < SEQ_RPC_BYTES {
        rpc[idx] = expected_rpc[idx];
        idx += 1;
    }

    // Stage script in 64-byte (16-dword) chunks to keep stack <= 1024 B.
    let mut chunk = [core::hint::black_box(0u8); 64];
    let mut word_off = 0usize;
    while word_off < script_words.len() {
        let count = (script_words.len() - word_off).min(16);
        let mut i = 0;
        while i < count {
            let le = script_words[word_off + i].to_le_bytes();
            let base = i * 4;
            chunk[base] = le[0];
            chunk[base + 1] = le[1];
            chunk[base + 2] = le[2];
            chunk[base + 3] = le[3];
            i += 1;
        }
        io.surface_write(
            SEQ_SURFACE_OFFSET + (word_off * 4) as u32,
            &chunk[..count * 4],
        )?;
        word_off += count;
    }
    io.bus_flush()?;

    // Stock 580 posts unit-0x02 SEQ commands on the high-priority command queue: on this board every SEQ
    // post in stock trace 1 advances head 0x10a4a0 (trace1-stock.md, fbq_decode), while PMGR uses 0x10a4a4.
    let status = transport.execute_on(io, pmu_fbq::Queue::High, rpc)?;
    if status != NvStatus::OK {
        return Err(status);
    }

    let result_slots = usize::from(info.result_slots);
    if result_slots > 0 && !results_out.is_empty() {
        let read_slots = result_slots.min(results_out.len());
        let mut slot_off = 0usize;
        while slot_off < read_slots {
            let count = (read_slots - slot_off).min(16);
            io.surface_read(
                SEQ_RESULT_OFFSET + (slot_off * 4) as u32,
                &mut chunk[..count * 4],
            )?;
            let mut i = 0;
            while i < count {
                let base = i * 4;
                results_out[slot_off + i] = u32::from_le_bytes([
                    chunk[base],
                    chunk[base + 1],
                    chunk[base + 2],
                    chunk[base + 3],
                ]);
                i += 1;
            }
            slot_off += count;
        }
    }

    Ok(info)
}

/// Fail-closed GP106 MCLK execution state machine.
pub struct MclkController {
    state: MclkState,
    fbp_mask: u8,
    require_display_interlock: bool,
    voltage_raised: bool,
    core_raised: bool,
}

impl MclkController {
    pub fn new(
        preconditions: &BoardPreconditions<'_>,
        initial_state: MclkState,
        require_display_interlock: bool,
    ) -> Result<Self, NvStatus> {
        preconditions.verify()?;
        if !matches!(initial_state, MclkState::Known(_)) {
            return Err(INVALID_STATE);
        }
        Ok(Self {
            state: initial_state,
            fbp_mask: preconditions.fbp_mask,
            require_display_interlock,
            voltage_raised: false,
            core_raised: false,
        })
    }

    pub const fn state(&self) -> MclkState {
        self.state
    }

    pub fn set_rail_and_core_raised(&mut self, voltage_raised: bool, core_raised: bool) {
        self.voltage_raised = voltage_raised;
        self.core_raised = core_raised;
    }

    pub const fn can_restore_core_and_voltage(&self) -> bool {
        matches!(self.state, MclkState::Known(MclkTarget::P8))
    }

    /// Execute a transition from the current known state to `target`.
    ///
    /// Refuses from [`MclkState::Intermediate`] or [`MclkState::LatchedFailure`],
    /// validates every `SEQ` script (and display interlock if required) before
    /// mutating hardware, and latches failure on any post-mutation error.
    pub fn transition(
        &mut self,
        io: &mut impl MclkIo,
        builder: &impl MclkScriptBuilder,
        target: MclkTarget,
        script_buf: &mut [u32; SEQ_MAX_WORDS],
        steps_buf: &mut [MclkStep<'_>; MAX_STEPS],
        results_buf: &mut [u32; SEQ_MAX_RESULT_SLOTS],
    ) -> Result<(), NvStatus> {
        if !io.pmu_session_up() {
            return Err(NOT_READY);
        }
        let from = match self.state {
            MclkState::Known(cur) if cur == target => return Ok(()),
            MclkState::Known(cur) => cur,
            MclkState::Intermediate | MclkState::LatchedFailure => return Err(INVALID_STATE),
        };

        let step_count = builder.build_transition(from, target, script_buf, steps_buf)?;
        if step_count == 0 || step_count > MAX_STEPS {
            return Err(INVALID_ARGUMENT);
        }
        let steps = &steps_buf[..step_count];

        // Pre-validate all SEQ scripts and WriteIf guards before any hardware write.
        let mut seen_seq = false;
        let mut saw_non_write_if = false;
        for step in steps {
            match *step {
                MclkStep::WriteIf {
                    reg,
                    expected,
                    value,
                } => {
                    if saw_non_write_if {
                        return Err(INVALID_ARGUMENT);
                    }
                    let cur = io.read32(reg)?;
                    if cur != expected && cur != value {
                        return Err(INVALID_STATE);
                    }
                }
                MclkStep::Seq { start, len } => {
                    saw_non_write_if = true;
                    seen_seq = true;
                    let end = usize::from(start).checked_add(usize::from(len));
                    let words = end
                        .and_then(|e| script_buf.get(usize::from(start)..e))
                        .ok_or(INVALID_ARGUMENT)?;
                    let info = validate_seq_script(words)?;
                    if self.require_display_interlock && !info.has_display_interlock {
                        return Err(INVALID_ARGUMENT);
                    }
                }
                _ => {
                    saw_non_write_if = true;
                }
            }
        }
        if !seen_seq {
            return Err(INVALID_ARGUMENT);
        }

        let mut rpc = [core::hint::black_box(0u8); SEQ_RPC_BYTES];
        let mut mutated = false;

        let exec_res: Result<(), NvStatus> = (|| {
            for step in steps {
                match *step {
                    MclkStep::WriteIf {
                        reg,
                        expected,
                        value,
                    } => {
                        let cur = io.read32(reg)?;
                        if cur == expected {
                            mutated = true;
                            self.state = MclkState::Intermediate;
                            io.write32(reg, value)?;
                        }
                    }
                    MclkStep::Fbpa050 { high_speed } => {
                        mutated = true;
                        self.state = MclkState::Intermediate;
                        let mut fbp = 0usize;
                        while fbp < GP106_MAX_FBPS {
                            if (self.fbp_mask & (1 << fbp)) != 0 {
                                let reg = FBPA_050_BASE + (fbp as u32) * FBP_STRIDE;
                                let cur = io.read32(reg)?;
                                io.write32(reg, fbpa_050_rmw(cur, high_speed))?;
                            }
                            fbp += 1;
                        }
                    }
                    MclkStep::Pairs(pairs) => {
                        mutated = true;
                        self.state = MclkState::Intermediate;
                        for &(reg, val) in pairs {
                            io.write32(reg, val)?;
                        }
                    }
                    MclkStep::Write(reg, val) => {
                        mutated = true;
                        self.state = MclkState::Intermediate;
                        io.write32(reg, val)?;
                    }
                    MclkStep::Seq { start, len } => {
                        mutated = true;
                        self.state = MclkState::Intermediate;
                        let end = usize::from(start) + usize::from(len);
                        let words = &script_buf[usize::from(start)..end];
                        let info = validate_seq_script(words)?;
                        let expected_rpc = build_seq_rpc(info.script_bytes(), info.result_bytes())?;
                        let mut i = 0;
                        while i < SEQ_RPC_BYTES {
                            rpc[i] = expected_rpc[i];
                            i += 1;
                        }
                        let slot_count = usize::from(info.result_slots);
                        io.submit_seq(words, &mut rpc, &mut results_buf[..slot_count])?;
                    }
                    MclkStep::CheckTraining => {
                        if !training_clean(self.fbp_mask, |reg| io.read32(reg).ok()) {
                            return Err(INVALID_STATE);
                        }
                    }
                }
            }
            if !training_clean(self.fbp_mask, |reg| io.read32(reg).ok()) {
                return Err(INVALID_STATE);
            }
            Ok(())
        })();

        match exec_res {
            Ok(()) => {
                self.state = MclkState::Known(target);
                Ok(())
            }
            Err(err) => {
                if mutated {
                    self.state = MclkState::LatchedFailure;
                }
                Err(err)
            }
        }
    }

    /// Fail-closed teardown / rollback (imports #554 review rules `ec074083`, `7f73543d`, `abae3075`):
    /// - Never replays a down script from `Intermediate` or `LatchedFailure`.
    /// - If cleanly in `P0` or `P2`, transitions back to `P8` via `builder`.
    /// - Requires `mclk_reads_p8()` AND `training_clean(fbp_mask)` before clearing
    ///   `core_raised`/`voltage_raised` permission.
    pub fn teardown_and_restore(
        &mut self,
        io: &mut impl MclkIo,
        builder: &impl MclkScriptBuilder,
        script_buf: &mut [u32; SEQ_MAX_WORDS],
        steps_buf: &mut [MclkStep<'_>; MAX_STEPS],
        results_buf: &mut [u32; SEQ_MAX_RESULT_SLOTS],
    ) -> Result<(), NvStatus> {
        match self.state {
            MclkState::Known(MclkTarget::P8) => {}
            MclkState::Known(MclkTarget::P0 | MclkTarget::P2) => {
                self.transition(
                    io,
                    builder,
                    MclkTarget::P8,
                    script_buf,
                    steps_buf,
                    results_buf,
                )?;
            }
            MclkState::Intermediate | MclkState::LatchedFailure => {
                // Fail-closed: never replay down script from an indeterminate state.
                // Only clear quarantine if hardware already reads P8 AND training is clean.
                if !io.mclk_reads_p8()? || !training_clean(self.fbp_mask, |reg| io.read32(reg).ok())
                {
                    self.state = MclkState::LatchedFailure;
                    return Err(INVALID_STATE);
                }
                self.state = MclkState::Known(MclkTarget::P8);
                return Ok(());
            }
        }

        if !io.mclk_reads_p8()? || !training_clean(self.fbp_mask, |reg| io.read32(reg).ok()) {
            self.state = MclkState::LatchedFailure;
            return Err(INVALID_STATE);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "gp106_mclk_tests.rs"]
mod tests;
