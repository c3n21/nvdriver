//! GP106 full PROM image (as `/proc/driver/nvidia/gpus/<bdf>/vbios` exposes it
//! with `gp106_vbios_prom=1`): image chain, BIT/Perf table directory with
//! 580's pointer translation, and the thermal channel 580 reads the GPU
//! temperature from. Runs only when `NV_RS_GP106_VBIOS` names the image file;
//! board firmware is never part of the repository.
use nv_rs_abi::NvStatus;
use nv_rs_core::gpu::gp106_therm;
use nv_rs_core::gpu::gp106_vbios::{self, perf_table, token_table};
use nv_rs_core::gpu::gp107_clock_thermal::ClockThermal;
use nv_rs_core::gpu::registers::RegisterIo;
use nv_rs_core::gpu::rom::{PromSelection, PROM_BASE};
use nv_rs_core::gpu::rom_bit::BitTokenId;
use nv_rs_core::gpu::RuntimeVariant;

/// The published image replayed as the BAR0 PROM window (read-only).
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

fn header(image: &[u8], at: u32) -> String {
    let at = at as usize;
    image
        .get(at..at + 8)
        .map_or_else(|| "outside image".into(), |b| format!("{b:02x?}"))
}

#[test]
fn gp106_prom_image_tables() {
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
    let validation = gp106_vbios::validate(image, 0x1c03_10de).unwrap();
    eprintln!(
        "bytes {:#x} base {:#x} images {} code types {:02x?} pci match {} validation {:#x} 124c {:#x} 1250 {:#x}",
        got.bytes,
        got.base,
        got.images,
        got.code_types,
        got.pci_match,
        validation.0,
        got.pointers.0,
        got.pointers.1
    );
    assert_eq!(validation, NvStatus::OK, "580 PROM validator");
    assert!(got.pci_match);
    assert_eq!(
        image,
        &flash[..got.bytes],
        "published image is the copy itself"
    );
    assert!(
        got.code_types.contains(&0xe0),
        "expansion image (code type 0xe0) holds the Perf tables"
    );
    assert_ne!(got.pointers, (0, 0));

    let tables = [
        ("perf/P-state (P+0x00)", 0x00),
        ("thermal device (P+0x14)", 0x14),
        ("VFE/CVB (P+0x20)", 0x20),
        ("base clock (P+0x38)", 0x38),
        ("thermal channel (P+0x48)", 0x48),
        ("voltage rail (P+0x68)", 0x68),
        ("voltage device (P+0x6c)", 0x6c),
        ("voltage policy (P+0x70)", 0x70),
    ];
    for (name, field) in tables {
        let at = perf_table(image, got.pointers, field);
        eprintln!(
            "{name:28} {:>10} {}",
            at.map_or("-".into(), |a| format!("{a:#x}")),
            at.map_or(String::new(), |a| header(image, a))
        );
        if let Some(at) = at {
            assert!((at as usize) < image.len(), "{name} inside the image");
        }
    }
    for field in (0..0x40).step_by(4) {
        if let Some(at) = token_table(image, got.pointers, BitTokenId::Clock, field) {
            eprintln!(
                "clock C+{field:#04x}               {at:>#10x} {}",
                header(image, at)
            );
        }
    }

    let thermal = ClockThermal::from_rom_translated(image, got.pointers)
        .expect("thermal device/channel tables in the 580 v0x10 format");
    let provider = thermal
        .priority_provider(gp106_therm::GPU_CHANNEL_TYPE)
        .expect("GPU channel");
    eprintln!(
        "GPU temperature: channel type 0 -> provider {provider} -> register {:#x}",
        gp106_therm::sensor_register(provider).unwrap()
    );
    assert!(provider < gp106_therm::PROVIDERS);
}

#[test]
fn gp106_prom_boost_payloads_and_operating_point() {
    use nv_rs_core::gpu::{
        gp107_clock_control::{self, ControllerTableFormat},
        gp107_clock_domains::ClockDomains,
        gp107_clock_fll::{self, FllTableFormat, LUT_POINTS},
        gp107_clock_points,
        gp107_clock_programs::ClockPrograms,
        gp107_clock_pstate::{ClockPstates, VpstateHeaderVersion},
        gp107_clock_transition,
        gp107_clock_vfe::ClockVfe,
        gp107_voltage,
    };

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

    // 1. VOLT groups (0x13, 0x12, 0x14).
    let mut volt = vec![0u8; gp107_voltage::GROUP_BYTES];
    gp107_voltage::serialize_groups(image, &mut volt).expect("GP106 VOLT groups");

    // 2. CLK groups (domains, programs, FLL, VF points, empty controllers).
    let domains = ClockDomains::from_rom_translated(image, got.pointers).unwrap();
    let mut dom_buf = vec![0u8; nv_rs_core::gpu::gp107_clock_domains::GROUP_BYTES];
    domains.serialize_group(&mut dom_buf).unwrap();

    let programs = ClockPrograms::from_rom_translated(image, got.pointers).unwrap();
    let mut prog_buf = vec![0u8; nv_rs_core::gpu::gp107_clock_programs::GROUP_BYTES];
    programs
        .serialize_group(&domains, LUT_POINTS, &mut prog_buf)
        .unwrap();

    let vfe = ClockVfe::from_rom_translated(image, got.pointers).unwrap();
    programs.validate_vfe(&vfe).unwrap();
    let mut vfe_vars = vec![0u8; nv_rs_core::gpu::gp107_clock_vfe::VARIABLE_GROUP_BYTES];
    let mut vfe_eqs = vec![0u8; nv_rs_core::gpu::gp107_clock_vfe::EQUATION_GROUP_BYTES];
    vfe.serialize_variables(&mut vfe_vars).unwrap();
    vfe.serialize_equations(&mut vfe_eqs).unwrap();

    let mut fll_buf = vec![0u8; gp107_clock_fll::GROUP_BYTES];
    gp107_clock_fll::serialize_group_translated(
        image,
        &domains,
        got.pointers,
        FllTableFormat::GP106,
        &mut fll_buf,
    )
    .unwrap();

    let mut pts_buf = vec![0u8; gp107_clock_points::GROUP_BYTES];
    gp107_clock_points::serialize_group(&programs, &domains, &mut pts_buf).unwrap();

    let mut ctrl_buf = vec![0u8; gp107_clock_control::GROUP_BYTES];
    gp107_clock_control::serialize_group_translated(
        image,
        &domains,
        got.pointers,
        ControllerTableFormat::GP106,
        &mut ctrl_buf,
    )
    .unwrap();
    // GP106 C+0x18 has 0 active controllers -> empty BOARDOBJGRP_E32 (class 6, slots 0, mask 0).
    assert_eq!(ctrl_buf[2], 6);
    assert_eq!(ctrl_buf[4], 0);
    assert_eq!(&ctrl_buf[8..12], &[0, 0, 0, 0]);

    // 3. Thermal guard from VBIOS provider + policy identity/thresholds (83/92 C).
    gp106_therm::verify_policy_identity(image, gp106_therm::POLICY_PCI_SUBSYSTEM)
        .expect("board VBIOS matches 86.06.0E.00.6D + 1458:3716");
    let thermal = ClockThermal::from_rom_translated(image, got.pointers).unwrap();
    let provider = thermal
        .priority_provider(gp106_therm::GPU_CHANNEL_TYPE)
        .unwrap();
    let guard = gp106_therm::ThermalGuard::arm(provider).unwrap();
    assert_eq!(guard.target_c(), 83);
    assert_eq!(guard.max_c(), 92);

    // 4. P0/boost bounds check with synthetic evaluated VF status.
    let pstates =
        ClockPstates::from_rom_translated(image, got.pointers, VpstateHeaderVersion::Len0x10)
            .unwrap();
    let boost = pstates.boost_vpstate_clock(0).unwrap();
    let p0 = pstates.state_by_id(boost.pstate_id).unwrap();
    let mut status = vec![0u8; gp107_clock_points::STATUS_BYTES];
    gp107_clock_points::serialize_status(&pts_buf, &mut status).unwrap();
    // Populate enabled VF-point status slots using the exact layout read by
    // `gp107_clock_points::evaluated_point` (`HEADER_BYTES = 0x110`,
    // `STATUS_RECORD_BYTES = 0xa0`, `row[0] = 3`, `row[12..14] = frequency_mhz`,
    // `row[16..20] = voltage_uv`).
    for idx in 0..2048usize {
        if status[8 + idx / 8] & (1 << (idx % 8)) != 0 {
            let off = 0x110 + idx * 0xa0;
            status[off] = 3;
            status[off + 12..off + 14].copy_from_slice(&(boost.frequency_mhz as u16).to_le_bytes());
            status[off + 16..off + 20].copy_from_slice(&900_000u32.to_le_bytes());
        }
    }
    let point =
        gp107_clock_transition::gp106_boost_operating_point(image, got.pointers, &fll_buf, &status)
            .unwrap();
    assert!(point.clocks.gpc_khz <= u32::from(p0.clocks[0].max_mhz) * 1000);
    assert!((300_000..=1_300_000).contains(&point.rail.target_uv));
}
