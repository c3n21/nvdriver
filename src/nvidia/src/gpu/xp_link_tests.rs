extern crate std;
use super::*;
use std::{collections::BTreeMap, vec::Vec};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ev {
    Read(u32),
    Write(u32, u32),
    TimerBegin,
    TimerCheck(u32),
    Control80(bool),
    Control100(bool),
}

struct Scenario {
    name: &'static str,
    mode: u32,
    r9a8: u32,
    cfg88: u32,
    xv0: u32,
    cya: u32,
    link: u32,
    idle_busy: u32,
    busy: u32,
    lag: u32,
    succeed: u32,
    expire: u32,
    b954: bool,
    b955: bool,
    g4de5: bool,
    status: u32,
    out_9a8: u32,
    out_9ac: u32,
    /// 0xaa: the original left the field untouched.
    out_12c8: u8,
    out_12c9: u8,
    events: &'static [Ev],
}

include!("xp_link_vectors.rs");

/// Same scripted device as tools/gp106/xp_link_oracle.py `Model`.
struct Model {
    regs: BTreeMap<u32, u32>,
    idle_busy: u32,
    busy: u32,
    lag: u32,
    succeed: u32,
    expire: u32,
    pending: u32,
    triggers: u32,
    checks: u32,
    budget: u32,
    events: Vec<Ev>,
}

impl Model {
    fn new(s: &Scenario) -> Self {
        Self {
            regs: BTreeMap::from([
                (XVE_LINK_STATUS, s.cfg88),
                (XVE_PRIV_XV_0, s.xv0),
                (XP_DL_CYA, s.cya),
                (XP_PL_LINK_CONFIG_0, s.link),
            ]),
            idle_busy: s.idle_busy,
            busy: s.busy,
            lag: s.lag,
            succeed: s.succeed,
            expire: s.expire,
            pending: 0,
            triggers: 0,
            checks: 0,
            budget: 1000,
            events: Vec::new(),
        }
    }
}

impl RegisterIo for Model {
    fn read32(&mut self, off: u32) -> Result<u32, NvStatus> {
        self.events.push(Ev::Read(off));
        let value = self.regs.get(&off).copied().unwrap_or(0);
        if off == XP_PL_LINK_CONFIG_0 {
            if self.idle_busy > 0 {
                self.idle_busy -= 1;
                return Ok(value | 0x10);
            }
            if self.pending > 0 {
                self.pending -= 1;
                return Ok(value | 1);
            }
        }
        Ok(value)
    }
    fn write32(&mut self, off: u32, value: u32) -> Result<(), NvStatus> {
        self.events.push(Ev::Write(off, value));
        if off == XP_PL_LINK_CONFIG_0 && value & 15 == 1 {
            self.triggers += 1;
            self.pending = self.busy;
            self.regs.insert(off, value & !31);
            if self.succeed != 0 && self.triggers >= self.succeed {
                let speed = match (value >> 18) & 3 {
                    0 => 3,
                    1 => 2,
                    _ => 1,
                };
                let old = self.regs[&XVE_LINK_STATUS];
                self.regs
                    .insert(XVE_LINK_STATUS, (old & !0xf_0000) | (speed << 16));
            }
            return Ok(());
        }
        if off == XP_PL_LINK_CONFIG_0 && self.lag > 0 {
            self.lag -= 1;
            return Ok(());
        }
        self.regs.insert(off, value);
        Ok(())
    }
}

impl LinkIo for Model {
    fn begin_link_timeout(&mut self) -> Result<NonZeroU32, NvStatus> {
        self.events.push(Ev::TimerBegin);
        self.checks = 0;
        NonZeroU32::new(self.budget).ok_or(NvStatus(0x40))
    }
    fn check_link_timeout(&mut self, line: u32) -> Result<NvStatus, NvStatus> {
        self.events.push(Ev::TimerCheck(line));
        self.checks += 1;
        Ok(if self.expire != 0 && self.checks > self.expire {
            EXPIRED
        } else {
            NvStatus::OK
        })
    }
    fn control_80(&mut self, enabled: bool) -> Result<(), NvStatus> {
        self.events.push(Ev::Control80(enabled));
        Ok(())
    }
    fn control_100(&mut self, enabled: bool) -> Result<(), NvStatus> {
        self.events.push(Ev::Control100(enabled));
        Ok(())
    }
}

fn state(s: &Scenario) -> LinkState {
    LinkState {
        gen2_allowed: s.b954,
        gen3_allowed: s.b955,
        gpu_4de5: s.g4de5,
        stored_speed: s.r9a8,
        failures: 0,
        saved_80: false,
        saved_100: false,
    }
}

#[test]
fn every_original_580_scenario_is_reproduced() {
    assert_eq!(SCENARIOS.len(), 10);
    for s in SCENARIOS {
        let mut io = Model::new(s);
        let mut st = state(s);
        let status = select_link_mode(&mut io, &mut st, s.mode).unwrap();
        assert_eq!(io.events.as_slice(), s.events, "{}", s.name);
        assert_eq!(status, NvStatus(s.status), "{}", s.name);
        assert_eq!(st.stored_speed, s.out_9a8, "{}", s.name);
        assert_eq!(st.failures, s.out_9ac, "{}", s.name);
        for (got, want) in [(st.saved_80, s.out_12c8), (st.saved_100, s.out_12c9)] {
            assert_eq!(got, want != 0 && want != 0xaa, "{}", s.name);
        }
    }
}

#[test]
fn backend_fault_and_exhausted_budget_stop_without_cleanup() {
    let s = &SCENARIOS[0];
    let mut io = Model::new(s);
    io.budget = 1;
    io.idle_busy = 5;
    let mut st = state(s);
    assert_eq!(train_link(&mut io, &mut st, 3), Err(POLL_BUDGET_EXHAUSTED));
    // Forced controls and the 0x8b8c0 change stay as they were at the fault.
    assert_eq!(io.regs[&XP_DL_CYA], 4);
    assert!(!io.events.contains(&Ev::Control80(false)));
}

struct Regs(BTreeMap<u32, u32>, Vec<Ev>);
impl RegisterIo for Regs {
    fn read32(&mut self, off: u32) -> Result<u32, NvStatus> {
        self.1.push(Ev::Read(off));
        Ok(self.0.get(&off).copied().unwrap_or(0))
    }
    fn write32(&mut self, off: u32, value: u32) -> Result<(), NvStatus> {
        self.1.push(Ev::Write(off, value));
        self.0.insert(off, value);
        Ok(())
    }
}

#[test]
fn speed_allowance_reads_straps_fuse_and_xp_capability_only() {
    let cases = [
        // straps, fuse, 0x8c1c0, suppressed, expected
        (0x1001, 0, 0, false, (true, true)),
        (0x1001, 1, 0, false, (true, false)),
        (0x1001, 1, 0, true, (true, true)),
        (0x1001, 0, 0x10_0000, false, (true, false)),
        (0x1001, 0, 0x20_0000, false, (false, false)),
        (0x0001, 0, 0, false, (true, false)),
        (0x1000, 0, 0, false, (false, true)),
    ];
    for (straps, fuse, cap, suppressed, want) in cases {
        let mut io = Regs(
            BTreeMap::from([(0x88610, straps), (0x21250, fuse), (0x8c1c0, cap)]),
            Vec::new(),
        );
        assert_eq!(read_speed_allowance(&mut io, suppressed).unwrap(), want);
        assert!(io.1.iter().all(|e| matches!(e, Ev::Read(_))));
        assert_eq!(io.1.contains(&Ev::Read(0x21250)), !suppressed);
    }
    assert_eq!(state_load_mode(false, true, true), 3);
    assert_eq!(state_load_mode(false, true, false), 2);
    assert_eq!(state_load_mode(false, false, false), 1);
    assert_eq!(state_load_mode(true, false, false), 4);
}

#[test]
fn control_callbacks_write_the_original_registers_in_order() {
    let mut io = Regs(
        BTreeMap::from([(0x88150, 0x180), (0x8b980, 0x12_3456)]),
        Vec::new(),
    );
    apply_control_80(&mut io, false).unwrap();
    apply_control_100(&mut io, false).unwrap();
    assert_eq!(
        io.1,
        [
            Ev::Read(0x88150),
            Ev::Write(0x88150, 0x100),
            Ev::Read(0x8b980),
            Ev::Write(0x8b980, 0x2_3456),
            Ev::Read(0x88150),
            Ev::Write(0x88150, 0),
        ]
    );
}

#[test]
fn pascal_owner_inputs_follow_the_construct_and_timeout_policy() {
    // GP106 PMC_BOOT_0 with PMC_BOOT_1 of a physical function.
    assert_eq!(
        pascal_owner_inputs(0x1360_00a1, 0),
        Ok(PascalOwnerInputs {
            default_timeout_us: 4_000_000,
            gpu_4de4: false,
            gpu_4de5: false,
        })
    );
    assert_eq!(
        pascal_owner_inputs(0x1360_00a1, 2 << 16),
        Ok(PascalOwnerInputs {
            default_timeout_us: 4_000_000,
            gpu_4de4: false,
            gpu_4de5: false,
        })
    );
    assert_eq!(
        pascal_owner_inputs(0x1360_00a1, 1 << 16),
        Err(PascalInputRefusal::VirtualFunction)
    );
    assert_eq!(
        pascal_owner_inputs(u32::MAX, 0),
        Err(PascalInputRefusal::NotAttached)
    );
}

#[test]
fn pascal_access_inputs_pass_the_validator_without_a_pci_lookup() {
    use crate::gpu::gv100::load::access::{validate_with, PciAddress};
    let pci = PciAddress {
        domain: 0,
        bus: 1,
        slot: 0,
        function: 0,
    };
    let inputs = pascal_access_inputs(pci);
    assert_eq!(
        validate_with(&inputs, |_| panic!("lookup must not run")),
        Ok(NvStatus::OK)
    );
    // Standby/hibernate (+0x909/+0x90a) would be NOT_FULL_POWER (0x11).
    let mut standby = inputs;
    standby.gpu_908 = 0x100;
    assert_eq!(validate_with(&standby, |_| Ok(false)), Ok(NvStatus(0x11)));
}
