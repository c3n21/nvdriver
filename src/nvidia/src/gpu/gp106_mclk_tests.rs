extern crate std;

use super::*;
use crate::gpu::pmu_fbq::{
    self, Io as _, COMMAND_ELEMENT, ELEMENTS, HPQ_OFFSET, LPQ_HEAD, LPQ_OFFSET, MESSAGE_ELEMENT,
    MSGQ_HEAD, MSGQ_TAIL,
};
use crate::rmapi::channel::{Engine, NoEngine};
use std::collections::BTreeMap;
use std::vec;
use std::vec::Vec;

const TEST_ROM_LEN: usize = 0x200;

fn synthetic_gp106_rom(bios_version: u32, oem_version: u8) -> [u8; TEST_ROM_LEN] {
    let mut rom = [0u8; TEST_ROM_LEN];
    // BIT header at 0x20: signature "\xff\xb8BIT\0", version 0x0100, header_size 12,
    // token_size 6, token_count 1.
    let bit_off = 0x20usize;
    rom[bit_off..bit_off + 6].copy_from_slice(b"\xff\xb8BIT\0");
    rom[bit_off + 6..bit_off + 8].copy_from_slice(&0x0100u16.to_le_bytes());
    rom[bit_off + 8] = 12;
    rom[bit_off + 9] = 6;
    rom[bit_off + 10] = 1;
    rom[bit_off + 11] = 0u8.wrapping_sub(
        rom[bit_off..bit_off + 11]
            .iter()
            .copied()
            .fold(0u8, u8::wrapping_add),
    );
    // Token 0 at bit_off + 12: id = 'B' (0x42), data_version = 1, data_size = 22, data_offset = 0x60.
    let tok_off = bit_off + 12;
    rom[tok_off] = b'B';
    rom[tok_off + 1] = 1;
    rom[tok_off + 2..tok_off + 4].copy_from_slice(&22u16.to_le_bytes());
    rom[tok_off + 4..tok_off + 6].copy_from_slice(&0x0060u16.to_le_bytes());
    // BIT_BIOS_DATA at 0x60: +0x00 bios_version (u32), +0x04 oem_version (u8).
    rom[0x60..0x64].copy_from_slice(&bios_version.to_le_bytes());
    rom[0x64] = oem_version;
    rom
}

fn valid_preconditions(rom: &[u8]) -> BoardPreconditions<'_> {
    BoardPreconditions {
        chip: ChipId::Gp106,
        rom,
        pci_subsystem: gp106_therm::POLICY_PCI_SUBSYSTEM,
        fbp_mask: 0x7,
        pmu_session_up: true,
    }
}

/// Build a synthetic SEQ script with display interlock records (`0x14`, `0x0b`, `0x22`, `0x34`, `0x20`)
/// and a `0x21` write + `0x15` poll + `0x16` exit. Zero trace bytes.
fn synthetic_interlocked_script(slot_a: u32, slot_b: u32) -> Vec<u32> {
    vec![
        (3 << 16) | u32::from(SEQ_OP_GUARD),
        0x0001_0200,
        0x02b5_f070,
        (2 << 16) | u32::from(SEQ_OP_SAVE_REG),
        0x0062_c040,
        (2 << 16) | u32::from(SEQ_OP_LOAD_RESULT),
        slot_a,
        (2 << 16) | u32::from(SEQ_OP_SAVE_REG),
        0x0061_6340,
        (2 << 16) | u32::from(SEQ_OP_LOAD_RESULT),
        slot_b,
        (2 << 16) | u32::from(SEQ_OP_INTERLOCK_SLOT),
        0x0000_000c,
        (3 << 16) | u32::from(SEQ_OP_FB_STOP),
        1,
        0,
        (3 << 16) | u32::from(SEQ_OP_WRITE_REG),
        0x009a_0200,
        0x028f_1000,
        (2 << 16) | u32::from(SEQ_OP_SET_VALUE),
        0,
        (2 << 16) | u32::from(SEQ_OP_SET_REG),
        0x0090_0974,
        (3 << 16) | u32::from(SEQ_OP_POLL),
        0x0000_000f,
        0x0007_a120,
        (3 << 16) | u32::from(SEQ_OP_FB_STOP),
        0,
        0,
        (2 << 16) | u32::from(SEQ_OP_INTERLOCK_SLOT),
        0x0000_000d,
        (2 << 16) | u32::from(SEQ_OP_EXIT),
        0,
    ]
}

fn synthetic_headless_script() -> Vec<u32> {
    vec![
        (3 << 16) | u32::from(SEQ_OP_WRITE_REG),
        0x009a_0200,
        0x028f_1000,
        (2 << 16) | u32::from(SEQ_OP_EXIT),
        0,
    ]
}

struct MockFbqIo {
    registers: BTreeMap<u32, u32>,
    surface: Vec<u8>,
    reply_status: u8,
    reply_results: Vec<u32>,
    last_rpc: Vec<u8>,
    /// Command-queue head register the last command was posted through.
    last_head: u32,
    flushes: u32,
    poll_count: u32,
}

impl MockFbqIo {
    fn new(reply_status: u8, reply_results: Vec<u32>) -> Self {
        let mut registers = BTreeMap::new();
        registers.insert(LPQ_HEAD, 0);
        registers.insert(0x0010_a4a4, 0);
        registers.insert(0x0010_a4a0, 0);
        registers.insert(MSGQ_HEAD, 0);
        registers.insert(MSGQ_TAIL, 0);
        Self {
            registers,
            surface: vec![0u8; (SEQ_RESULT_OFFSET as usize) + SEQ_MAX_RESULT_BYTES],
            reply_status,
            reply_results,
            last_rpc: Vec::new(),
            last_head: 0,
            flushes: 0,
            poll_count: 0,
        }
    }

    fn staged_script_words(&self, word_count: usize) -> Vec<u32> {
        let base = SEQ_SURFACE_OFFSET as usize;
        (0..word_count)
            .map(|i| {
                let off = base + i * 4;
                u32::from_le_bytes([
                    self.surface[off],
                    self.surface[off + 1],
                    self.surface[off + 2],
                    self.surface[off + 3],
                ])
            })
            .collect()
    }
}

impl pmu_fbq::Io for MockFbqIo {
    type Timeout = ();

    fn read32(&mut self, offset: u32) -> Result<u32, NvStatus> {
        Ok(*self.registers.get(&offset).unwrap_or(&0))
    }

    fn write32(&mut self, offset: u32, value: u32) -> Result<(), NvStatus> {
        self.registers.insert(offset, value);
        let queue_base = match offset {
            LPQ_HEAD | 0x0010_a4a4 => Some(LPQ_OFFSET),
            0x0010_a4a0 => Some(HPQ_OFFSET),
            _ => None,
        };
        if let Some(queue_base) = queue_base {
            self.last_head = offset;
            let elem_idx = (value + ELEMENTS - 1) % ELEMENTS;
            let elem_off = (queue_base + elem_idx * COMMAND_ELEMENT) as usize;
            let seq = self.surface[elem_off + 0xb];
            let rpc_len = 0x20usize;
            self.last_rpc = self.surface[elem_off + 0x14..elem_off + 0x14 + rpc_len].to_vec();
            // Firmware writes status into request[5] in the staged command element.
            self.surface[elem_off + 0x14 + 5] = self.reply_status;

            // Write result words to SEQ_RESULT_OFFSET (`0x207660`).
            for (i, &w) in self.reply_results.iter().enumerate() {
                let off = (SEQ_RESULT_OFFSET as usize) + i * 4;
                self.surface[off..off + 4].copy_from_slice(&w.to_le_bytes());
            }

            // Post reply message into MSGQ slot at MSGQ_HEAD and advance MSGQ_HEAD.
            let msg_head = *self.registers.get(&MSGQ_HEAD).unwrap_or(&0);
            let msg_off = (pmu_fbq::MSGQ_OFFSET + msg_head * MESSAGE_ELEMENT) as usize;
            let mut msg = [0u8; MESSAGE_ELEMENT as usize];
            msg[0] = 0x0f;
            msg[1] = 0x18;
            msg[3] = seq;
            msg[5] = 0x0f;
            msg[6] = 4;
            msg[0x14] = seq;
            msg[0x15] = 0;
            msg[0xa..0xc].copy_from_slice(&0x14u16.to_le_bytes());
            let total = msg[..0x18]
                .as_chunks::<2>()
                .0
                .iter()
                .fold(0u16, |acc, w| acc.wrapping_add(u16::from_le_bytes(*w)));
            msg[0xe..0x10].copy_from_slice(&0u16.wrapping_sub(total).to_le_bytes());
            self.surface[msg_off..msg_off + MESSAGE_ELEMENT as usize].copy_from_slice(&msg);
            self.registers.insert(MSGQ_HEAD, (msg_head + 1) % ELEMENTS);
        }
        Ok(())
    }

    fn surface_read(&mut self, offset: u32, out: &mut [u8]) -> Result<(), NvStatus> {
        let start = offset as usize;
        out.copy_from_slice(&self.surface[start..start + out.len()]);
        Ok(())
    }

    fn surface_write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), NvStatus> {
        let start = offset as usize;
        self.surface[start..start + bytes.len()].copy_from_slice(bytes);
        Ok(())
    }

    fn bus_flush(&mut self) -> Result<(), NvStatus> {
        self.flushes += 1;
        Ok(())
    }

    fn timeout_start(&mut self) -> Result<Self::Timeout, NvStatus> {
        Ok(())
    }

    fn timeout_check(&mut self, _: &mut Self::Timeout, _: u32) -> Result<NvStatus, NvStatus> {
        self.poll_count += 1;
        if self.poll_count > 16 {
            return Ok(NvStatus(0x65));
        }
        Ok(NvStatus::OK)
    }

    fn interrupt_pass(&mut self) -> Result<bool, NvStatus> {
        Ok(self.registers.get(&MSGQ_HEAD) != self.registers.get(&MSGQ_TAIL))
    }

    fn init_done(&mut self) -> Result<(), NvStatus> {
        Ok(())
    }

    fn gpu_section(&mut self, _: bool) -> Result<(), NvStatus> {
        Ok(())
    }

    fn falcon_lookup(&mut self, _: u32) -> Result<Option<bool>, NvStatus> {
        Ok(Some(true))
    }
}

fn ready_fbq_transport() -> pmu_fbq::Transport {
    let mut t = pmu_fbq::Transport::for_gp107();
    let mut io = MockFbqIo::new(0, vec![]);
    io.registers.insert(MSGQ_HEAD, 1);
    let mut init = [0u8; MESSAGE_ELEMENT as usize];
    init[0] = 0x0f;
    init[1] = 0x3c;
    init[0x20..0x22].copy_from_slice(&0x100u16.to_le_bytes());
    init[0x22..0x24].copy_from_slice(&0x200u16.to_le_bytes());
    io.surface_write(pmu_fbq::MSGQ_OFFSET, &init).unwrap();
    t.receive_init(&mut io).unwrap();
    assert!(t.is_ready());
    t
}

struct SyntheticBuilder {
    with_interlock: bool,
    with_write_if: bool,
}

impl MclkScriptBuilder for SyntheticBuilder {
    fn build_transition<'a>(
        &self,
        _from: MclkTarget,
        to: MclkTarget,
        script_buf: &mut [u32; SEQ_MAX_WORDS],
        steps_buf: &mut [MclkStep<'a>; MAX_STEPS],
    ) -> Result<usize, NvStatus> {
        let script = if self.with_interlock {
            synthetic_interlocked_script(0xa, 0xb)
        } else {
            synthetic_headless_script()
        };
        if script.len() > script_buf.len() {
            return Err(INVALID_ARGUMENT);
        }
        for (dst, src) in script_buf.iter_mut().zip(script.iter()) {
            *dst = *src;
        }
        let high_speed = matches!(to, MclkTarget::P0 | MclkTarget::P2);
        let mut n = 0usize;
        if self.with_write_if {
            steps_buf[n] = MclkStep::WriteIf {
                reg: 0x0013_71c8,
                expected: 0x0000_0002,
                value: 0x0000_0000,
            };
            n += 1;
        }
        steps_buf[n] = MclkStep::Fbpa050 { high_speed };
        n += 1;
        steps_buf[n] = MclkStep::Write(0x0013_7300, 0x2000_0103);
        n += 1;
        steps_buf[n] = MclkStep::Seq {
            start: 0,
            len: script.len() as u16,
        };
        n += 1;
        steps_buf[n] = MclkStep::CheckTraining;
        n += 1;
        steps_buf[n] = MclkStep::Fbpa050 { high_speed };
        n += 1;
        Ok(n)
    }
}

struct MockMclkIo {
    fbq: MockFbqIo,
    transport: pmu_fbq::Transport,
    regs: BTreeMap<u32, u32>,
    p8_readback: bool,
    seq_calls: u32,
    engine: NoEngine,
}

impl MockMclkIo {
    fn new(reply_status: u8, reply_results: Vec<u32>) -> Self {
        let mut regs = BTreeMap::new();
        for fbp in 0..GP106_MAX_FBPS {
            regs.insert(FBPA_050_BASE + (fbp as u32) * FBP_STRIDE, 0xff10_04fd);
            regs.insert(
                FBPA_TRAINING_STATUS_BASE + (fbp as u32) * FBP_STRIDE,
                0x0000_0010,
            );
        }
        regs.insert(0x0013_71c8, 0x0000_0002);
        Self {
            fbq: MockFbqIo::new(reply_status, reply_results),
            transport: ready_fbq_transport(),
            regs,
            p8_readback: true,
            seq_calls: 0,
            engine: NoEngine,
        }
    }
}

impl MclkIo for MockMclkIo {
    fn pmu_session_up(&self) -> bool {
        // Channel engine mock is NoEngine (no GR/CE channel needed for PMU MCLK).
        let _ = &self.engine as &dyn Engine;
        self.transport.is_ready() && !self.transport.has_failed()
    }

    fn read32(&mut self, reg: u32) -> Result<u32, NvStatus> {
        Ok(*self.regs.get(&reg).unwrap_or(&0))
    }

    fn write32(&mut self, reg: u32, value: u32) -> Result<(), NvStatus> {
        self.regs.insert(reg, value);
        Ok(())
    }

    fn submit_seq(
        &mut self,
        script_words: &[u32],
        rpc: &mut [u8; SEQ_RPC_BYTES],
        results_out: &mut [u32],
    ) -> Result<(), NvStatus> {
        self.seq_calls += 1;
        submit_seq_via_fbq(
            &mut self.fbq,
            &mut self.transport,
            script_words,
            rpc,
            results_out,
        )?;
        Ok(())
    }

    fn mclk_reads_p8(&mut self) -> Result<bool, NvStatus> {
        Ok(self.p8_readback)
    }
}

#[test]
fn seq_rpc_rejects_async_01_in_fbq_and_accepts_sync_00() {
    let mut transport = ready_fbq_transport();
    let mut io = MockFbqIo::new(0, vec![]);
    let mut async_rpc = [0u8; SEQ_RPC_BYTES];
    async_rpc[0] = SEQ_RPC_FLAGS_ASYNC_CB;
    async_rpc[1] = PMU_UNIT_SEQ;
    // `_nv052461rm` async flag 0x01 without a callback returns NO_CALLBACK (0x3d).
    assert_eq!(
        transport.execute(&mut io, &mut async_rpc),
        Ok(pmu_fbq::NO_CALLBACK)
    );

    let script = synthetic_interlocked_script(0xa, 0xd);
    let mut sync_rpc = [0u8; SEQ_RPC_BYTES];
    let mut results = [0u32; 14];
    io.reply_results = (0..14).map(|i| 0x100 + i).collect();
    let info = submit_seq_via_fbq(
        &mut io,
        &mut transport,
        &script,
        &mut sync_rpc,
        &mut results,
    )
    .unwrap();
    assert!(info.has_display_interlock);
    assert_eq!(info.result_slots, 14);
    assert_eq!(info.result_bytes(), 0x38);
    assert_eq!(sync_rpc[0], SEQ_RPC_FLAGS_SYNC);
    assert_eq!(sync_rpc[1], PMU_UNIT_SEQ);
    // Stock posts SEQ on the high-priority queue (head 0x10a4a0), not the PMGR/low queue.
    assert_eq!(io.last_head, 0x0010_a4a0);
    assert_eq!(
        u32::from_le_bytes(io.last_rpc[0x18..0x1c].try_into().unwrap()),
        info.script_bytes()
    );
    assert_eq!(
        u32::from_le_bytes(io.last_rpc[0x1c..0x20].try_into().unwrap()),
        0x38
    );
    // Display interlock records were preserved verbatim, not stripped.
    assert_eq!(io.staged_script_words(script.len()), script);
    assert_eq!(results[0xa], 0x10a);
    assert_eq!(results[0xd], 0x10d);
}

#[test]
fn validate_seq_script_rejects_malformed_and_oversized() {
    assert_eq!(validate_seq_script(&[]), Err(INVALID_ARGUMENT));
    assert_eq!(
        validate_seq_script(&[(3 << 16) | u32::from(SEQ_OP_WRITE_REG), 1, 2]),
        Err(INVALID_ARGUMENT)
    );
    // Oversized > 0x700 bytes.
    let mut too_big = vec![(1 << 16) | u32::from(SEQ_OP_SET_VALUE); SEQ_MAX_WORDS + 1];
    too_big[SEQ_MAX_WORDS - 1] = (2 << 16) | u32::from(SEQ_OP_EXIT);
    too_big[SEQ_MAX_WORDS] = 0;
    assert_eq!(validate_seq_script(&too_big), Err(INVALID_ARGUMENT));
}

#[test]
fn training_status_rejects_pri_errors_and_all_ones() {
    assert!(training_status_ok(0));
    assert!(training_status_ok(0x10));
    assert!(!training_status_ok(u32::MAX));
    assert!(!training_status_ok(0xbadf_1100));
    assert!(!training_status_ok(0xbad0_0000));
    assert!(!training_status_ok(0x01));

    let clean = |_reg| Some(0x10);
    assert!(training_clean(0x7, clean));
    assert!(!training_clean(0x0, clean));
    assert!(!training_clean(0x8, clean));
    assert!(!training_clean(0x7, |reg| {
        Some(if reg == FBPA_TRAINING_STATUS_BASE + FBP_STRIDE {
            0xbadf_1100
        } else {
            0
        })
    }));
    assert!(!training_clean(0x7, |reg| {
        if reg == FBPA_TRAINING_STATUS_BASE {
            None
        } else {
            Some(0)
        }
    }));
}

#[test]
fn preconditions_enforce_gp106_vbios_identity_and_pmu() {
    let good_rom = synthetic_gp106_rom(
        gp106_therm::POLICY_VBIOS_VERSION,
        gp106_therm::POLICY_VBIOS_OEM_VERSION,
    );
    assert!(valid_preconditions(&good_rom).verify().is_ok());

    let mut wrong_chip = valid_preconditions(&good_rom);
    wrong_chip.chip = ChipId::Gp104;
    assert_eq!(wrong_chip.verify(), Err(NOT_SUPPORTED));

    let mut pmu_down = valid_preconditions(&good_rom);
    pmu_down.pmu_session_up = false;
    assert_eq!(pmu_down.verify(), Err(NOT_READY));

    let mut wrong_subsys = valid_preconditions(&good_rom);
    wrong_subsys.pci_subsystem = 0x1b82_10de;
    assert_eq!(wrong_subsys.verify(), Err(NOT_SUPPORTED));

    let bad_rom = synthetic_gp106_rom(0x8606_0e01, gp106_therm::POLICY_VBIOS_OEM_VERSION);
    assert_eq!(valid_preconditions(&bad_rom).verify(), Err(NOT_SUPPORTED));
}

#[test]
fn controller_executes_p8_p0_p8_with_display_interlock() {
    let rom = synthetic_gp106_rom(
        gp106_therm::POLICY_VBIOS_VERSION,
        gp106_therm::POLICY_VBIOS_OEM_VERSION,
    );
    let pre = valid_preconditions(&rom);
    let mut ctrl = MclkController::new(&pre, MclkState::Known(MclkTarget::P8), true).unwrap();
    let builder = SyntheticBuilder {
        with_interlock: true,
        with_write_if: true,
    };
    let mut io = MockMclkIo::new(0, (0..12).collect());
    let mut script_buf = [0u32; SEQ_MAX_WORDS];
    let mut steps_buf = [MclkStep::CheckTraining; MAX_STEPS];
    let mut results_buf = [0u32; SEQ_MAX_RESULT_SLOTS];

    ctrl.transition(
        &mut io,
        &builder,
        MclkTarget::P0,
        &mut script_buf,
        &mut steps_buf,
        &mut results_buf,
    )
    .unwrap();
    assert_eq!(ctrl.state(), MclkState::Known(MclkTarget::P0));
    assert_eq!(io.seq_calls, 1);
    assert_eq!(results_buf[0xa], 0xa);
    assert_eq!(results_buf[0xb], 0xb);
    assert!(!ctrl.can_restore_core_and_voltage());

    ctrl.teardown_and_restore(
        &mut io,
        &builder,
        &mut script_buf,
        &mut steps_buf,
        &mut results_buf,
    )
    .unwrap();
    assert_eq!(ctrl.state(), MclkState::Known(MclkTarget::P8));
    assert_eq!(io.seq_calls, 2);
    assert!(ctrl.can_restore_core_and_voltage());
}

#[test]
fn controller_refuses_headless_script_and_intermediate_state() {
    let rom = synthetic_gp106_rom(
        gp106_therm::POLICY_VBIOS_VERSION,
        gp106_therm::POLICY_VBIOS_OEM_VERSION,
    );
    let pre = valid_preconditions(&rom);
    assert!(MclkController::new(&pre, MclkState::Intermediate, true).is_err());

    let mut ctrl = MclkController::new(&pre, MclkState::Known(MclkTarget::P8), true).unwrap();
    let headless_builder = SyntheticBuilder {
        with_interlock: false,
        with_write_if: false,
    };
    let mut io = MockMclkIo::new(0, vec![]);
    let mut script_buf = [0u32; SEQ_MAX_WORDS];
    let mut steps_buf = [MclkStep::CheckTraining; MAX_STEPS];
    let mut results_buf = [0u32; SEQ_MAX_RESULT_SLOTS];

    assert_eq!(
        ctrl.transition(
            &mut io,
            &headless_builder,
            MclkTarget::P0,
            &mut script_buf,
            &mut steps_buf,
            &mut results_buf,
        ),
        Err(INVALID_ARGUMENT)
    );
    // Refused before any mutation: state remains Known(P8).
    assert_eq!(ctrl.state(), MclkState::Known(MclkTarget::P8));
    assert_eq!(io.seq_calls, 0);
}

#[test]
fn controller_latches_failure_and_keeps_teardown_fail_closed() {
    let rom = synthetic_gp106_rom(
        gp106_therm::POLICY_VBIOS_VERSION,
        gp106_therm::POLICY_VBIOS_OEM_VERSION,
    );
    let pre = valid_preconditions(&rom);
    let mut ctrl = MclkController::new(&pre, MclkState::Known(MclkTarget::P8), true).unwrap();
    let builder = SyntheticBuilder {
        with_interlock: true,
        with_write_if: false,
    };
    let mut io = MockMclkIo::new(0, vec![]);
    // Inject PRI-error training status on FBP 1.
    io.regs
        .insert(FBPA_TRAINING_STATUS_BASE + FBP_STRIDE, 0xbadf_1100);
    let mut script_buf = [0u32; SEQ_MAX_WORDS];
    let mut steps_buf = [MclkStep::CheckTraining; MAX_STEPS];
    let mut results_buf = [0u32; SEQ_MAX_RESULT_SLOTS];

    assert_eq!(
        ctrl.transition(
            &mut io,
            &builder,
            MclkTarget::P0,
            &mut script_buf,
            &mut steps_buf,
            &mut results_buf,
        ),
        Err(INVALID_STATE)
    );
    assert_eq!(ctrl.state(), MclkState::LatchedFailure);
    assert!(!ctrl.can_restore_core_and_voltage());

    // Subsequent transition from LatchedFailure is refused.
    assert_eq!(
        ctrl.transition(
            &mut io,
            &builder,
            MclkTarget::P0,
            &mut script_buf,
            &mut steps_buf,
            &mut results_buf,
        ),
        Err(INVALID_STATE)
    );

    // Fail-closed teardown: does NOT replay SEQ (seq_calls stays 1), and refuses
    // core/voltage restore while training has a PRI error.
    assert_eq!(
        ctrl.teardown_and_restore(
            &mut io,
            &builder,
            &mut script_buf,
            &mut steps_buf,
            &mut results_buf,
        ),
        Err(INVALID_STATE)
    );
    assert_eq!(io.seq_calls, 1);
    assert!(!ctrl.can_restore_core_and_voltage());

    // Only if hardware reads P8 AND all FBPs report clean training can restore proceed.
    io.regs.insert(FBPA_TRAINING_STATUS_BASE + FBP_STRIDE, 0x10);
    ctrl.teardown_and_restore(
        &mut io,
        &builder,
        &mut script_buf,
        &mut steps_buf,
        &mut results_buf,
    )
    .unwrap();
    assert_eq!(io.seq_calls, 1);
    assert!(ctrl.can_restore_core_and_voltage());
}
