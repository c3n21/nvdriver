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
