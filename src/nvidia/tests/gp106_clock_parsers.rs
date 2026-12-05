//! GP106 clock/perf table parsers on the full PROM image (`NV_RS_GP106_VBIOS`):
//! clock domains (`C+0x08`), FLL (`C+0x10`), VFE (`P+0x20`), P-states/VPStates
//! (`P+0x00`/`P+0x38`), and frequency controllers (`C+0x18`). Skips when
//! `NV_RS_GP106_VBIOS` is unset.
use nv_rs_abi::NvStatus;
use nv_rs_core::gpu::gp106_vbios;
use nv_rs_core::gpu::gp107_clock_control::{self, ClockControllers, ControllerTableFormat};
use nv_rs_core::gpu::gp107_clock_domains::ClockDomains;
use nv_rs_core::gpu::gp107_clock_fll::{self, ClockFlls, FllTableFormat};
use nv_rs_core::gpu::gp107_clock_pstate::{BoostClock, ClockPstates, VpstateHeaderVersion};
use nv_rs_core::gpu::gp107_clock_vfe::{self, ClockVfe};
use nv_rs_core::gpu::registers::RegisterIo;
use nv_rs_core::gpu::rom::{PromSelection, PROM_BASE};
use nv_rs_core::gpu::RuntimeVariant;

struct Prom<'a>(&'a [u8]);
impl RegisterIo for Prom<'_> {
    fn read32(&mut self, offset: u32) -> Result<u32, NvStatus> {
        let at = (offset - PROM_BASE) as usize;
        Ok(self
            .0
            .get(at..at + 4)
            .map_or(0xffff_ffff, |b| u32::from_le_bytes(b.try_into().unwrap())))
    }
    fn write32(&mut self, _: u32, _: u32) -> Result<(), NvStatus> {
        panic!("no register writes")
    }
}

#[test]
fn gp106_clock_and_perf_tables() {
    let Some(path) = std::env::var_os("NV_RS_GP106_VBIOS") else {
        eprintln!("NV_RS_GP106_VBIOS not set; skipping");
        return;
    };
    let flash = std::fs::read(path).unwrap();
    let selection = PromSelection::select(0x13, 6, RuntimeVariant::PfMonolithic).unwrap();
    let mut buffer = vec![0u8; selection.max_bytes()];
    let got = gp106_vbios::acquire(selection, &mut Prom(&flash), &mut buffer, 0x1c03_10de)
        .expect("580 PROM sequence over the published image");
    let image = &buffer[..got.bytes];
    assert_eq!(
        gp106_vbios::validate(image, 0x1c03_10de).unwrap(),
        NvStatus::OK
    );

    // 1. Clock domains (C+0x08)
    let domains = ClockDomains::from_rom_translated(image, got.pointers)
        .expect("GP106 clock domains (C+0x08)");
    assert_eq!(domains.count(), 9);
    assert_eq!(domains.sampling_period_ms(), 1000);
    assert_eq!(domains.programmable_mask(), 0x19f);
    let mut domain_group = vec![0u8; nv_rs_core::gpu::gp107_clock_domains::GROUP_BYTES];
    domains.serialize_group(&mut domain_group).unwrap();

    // 2. FLLs (C+0x10): 4 active (SYS=0, XBAR=2, GPC0=3, GPC1=4), stride 15, 405 MHz ref
    let flls = ClockFlls::from_rom_translated(image, &domains, got.pointers, FllTableFormat::GP106)
        .expect("GP106 FLL table (C+0x10)");
    assert_eq!(flls.active_count(), 4);
    let mut fll_ids: Vec<u8> = flls.entries().map(|e| e.id).collect();
    fll_ids.sort_unstable();
    assert_eq!(fll_ids, vec![0, 2, 3, 4]);
    for entry in flls.entries() {
        assert_eq!(entry.reference_mhz, 405);
        assert_eq!(entry.input_divider, 16);
        assert!(entry.dvco_1x);
    }
    let mut fll_group = vec![0u8; gp107_clock_fll::GROUP_BYTES];
    flls.serialize_group_to(&mut fll_group).unwrap();
    assert!(gp107_clock_fll::frequency_scale(&fll_group, 0x1000, Some(3)).is_ok());
    assert!(gp107_clock_fll::frequency_scale(&fll_group, 0x1000, Some(4)).is_ok());
    assert!(gp107_clock_fll::frequency_scale(&fll_group, 0x4000, Some(2)).is_ok());
    assert!(gp107_clock_fll::frequency_scale(&fll_group, 0x8000, Some(0)).is_ok());

    // 3. VFE (P+0x20): 9 variables, 150 equations (75 active)
    assert!(ClockVfe::from_rom(image).is_err());
    let vfe = ClockVfe::from_rom_translated(image, got.pointers).expect("GP106 VFE table (P+0x20)");
    assert_eq!(vfe.variable_count(), 9);
    assert_eq!(vfe.equation_count(), 150);
    assert_eq!(vfe.active_equation_count(), 75);
    assert_eq!(vfe.polling_period_ms(), 200);
    let mut vfe_vars = vec![0u8; gp107_clock_vfe::VARIABLE_GROUP_BYTES];
    let mut vfe_eqs = vec![0u8; gp107_clock_vfe::EQUATION_GROUP_BYTES];
    vfe.serialize_variables(&mut vfe_vars).unwrap();
    vfe.serialize_equations(&mut vfe_eqs).unwrap();

    // 4. P-states (P+0x00) and VPStates (P+0x38, header_len=0x10)
    assert!(ClockPstates::from_rom(image).is_err());
    assert_eq!(
        ClockPstates::from_rom_translated(image, got.pointers, VpstateHeaderVersion::Len0x12).err(),
        Some(NvStatus::NOT_SUPPORTED)
    );
    let pstates =
        ClockPstates::from_rom_translated(image, got.pointers, VpstateHeaderVersion::Len0x10)
            .expect("GP106 P-state & VPState tables");
    assert_eq!(pstates.initial_id(), 8);
    assert_eq!(pstates.count(), 4);
    for (pstate_id, expected_mclk_mhz) in [(8, 405), (5, 810), (2, 3802), (0, 4004)] {
        let pstate = pstates.state_by_id(pstate_id).expect("P-state present");
        assert_eq!(
            pstate.clocks[2].nominal_mhz, expected_mclk_mhz,
            "P{pstate_id} MCLK"
        );
    }
    let p0 = pstates.state_by_id(0).unwrap();
    assert_eq!(p0.clocks[0].max_mhz, 3822);
    assert_eq!(
        pstates.boost_clock(0),
        Some(BoostClock {
            pstate_id: 0,
            frequency_mhz: 3012,
        })
    );
    assert_eq!(pstates.vpstate_domain_bounds(2, 0), Some((0, 3417, 3417)));

    // 5. Frequency controllers (C+0x18): stride 34 (0x22), 0 active entries
    assert_eq!(
        ClockControllers::from_rom_translated(
            image,
            &domains,
            got.pointers,
            ControllerTableFormat::GP107
        )
        .err(),
        Some(NvStatus::INVALID_ARGUMENT)
    );
    let ctrls = ClockControllers::from_rom_translated(
        image,
        &domains,
        got.pointers,
        ControllerTableFormat::GP106,
    )
    .expect("GP106 frequency controllers (C+0x18)");
    assert_eq!(ctrls.active_count(), 0);
    assert_eq!(ctrls.sampling_period_ms(), 100);
    let mut ctrl_group = vec![0u8; gp107_clock_control::GROUP_BYTES];
    ctrls.serialize_group_to(&mut ctrl_group).unwrap();
    assert_eq!(&ctrl_group[..8], &[1, 0xff, 6, 0, 0, 0, 0, 0]);
    assert_eq!(&ctrl_group[0xc..0xe], &[100, 0]);
}
