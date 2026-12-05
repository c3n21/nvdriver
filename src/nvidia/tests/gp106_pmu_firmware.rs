use nv_rs_core::gpu::firmware_pack::{Pack, Record};
use nv_rs_core::gpu::firmware_unpack::{unpack, Limits, Workspace};
use nv_rs_core::gpu::gp107_wpr::{
    compose_pmu_clients, AuxiliaryWprClients, GraphicsFirmware, PmuFirmware, PmuWprClients,
    Sec2Firmware,
};
use nv_rs_core::gpu::gp10x_pmu_admission::{
    firmware, DPU_IMAGE, DPU_LAYOUT, DPU_SIGNATURE, PMU_IMAGE, PMU_LAYOUT, PMU_PACK_RECORDS,
    PMU_SIGNATURE, SEC2_IMAGE, SEC2_LAYOUT, SEC2_SIGNATURE,
};
use nv_rs_core::gpu::legacy_hal::chip::ChipId;
use nv_rs_core::gpu::lsf_image::Signature;
use std::env;
use std::fs;
use std::path::Path;

#[path = "support/gp107_firmware_file.rs"]
mod firmware_file;

const WPR_BASE: u64 = 0x1_2000_0000;

fn decode(record: Record<'_>, workspace: &mut Workspace) -> Vec<u8> {
    let mut result = vec![0; record.header.decoded_size as usize];
    let limits = Limits {
        max_output: 0x49500,
        max_blocks: 2048,
        max_symbols: 1_000_000,
    };
    let decoded = unpack(record.header, record.stored, &mut result, workspace, limits)
        .expect("unpack signed firmware");
    assert_eq!(decoded.bytes(), result.len());
    result
}

fn word(slice: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(slice[offset..offset + 4].try_into().unwrap())
}

fn graphics_assets(falcon: &str) -> [Vec<u8>; 4] {
    ["bl", "inst", "data", "sig"].map(|part| {
        let firmware = Path::new("nvidia/gp106/gr").join(format!("{falcon}_{part}.bin"));
        firmware_file::read(&firmware)
    })
}

fn graphics(assets: &[Vec<u8>; 4]) -> GraphicsFirmware<'_> {
    GraphicsFirmware {
        bootloader: &assets[0],
        instructions: &assets[1],
        data: &assets[2],
        signature: &assets[3],
    }
}

/// The GP106 LS pack, extracted by `tools/extract_gv100_firmware.py --gp106-pmu`,
/// holds every record the kernel reads, with each signature naming its Falcon,
/// and composes NVIDIA's six-client WPR in the 0x100000 region the PMU
/// session reserves (`PMU_REGION_BYTES`), as the GP107 pack does.
#[test]
#[ignore = "requires GP106_PMU_FIRMWARE_PACK and the installed GP106 GR firmware"]
fn gp106_pmu_pack_composes_the_pmu_region() {
    let path = env::var_os("GP106_PMU_FIRMWARE_PACK").expect("set GP106_PMU_FIRMWARE_PACK");
    let bytes = fs::read(path).expect("read the GP106 PMU pack");
    let pack = Pack::parse(&bytes).expect("parse the GP106 PMU pack");
    assert_eq!(pack.len() as usize, PMU_PACK_RECORDS);
    let set = firmware(ChipId::Gp106).unwrap();
    let mut workspace = Workspace::new();
    let mut decode = |id| decode(pack.descriptor(id).expect("record present"), &mut workspace);
    let pmu = [PMU_LAYOUT, PMU_IMAGE, PMU_SIGNATURE].map(&mut decode);
    let sec2 = [SEC2_LAYOUT, SEC2_IMAGE, SEC2_SIGNATURE].map(&mut decode);
    let dpu = [DPU_LAYOUT, DPU_IMAGE, DPU_SIGNATURE].map(&mut decode);
    let nvdec = [set.nvdec_segments, set.nvdec_image, set.nvdec_signature].map(&mut decode);
    for (signature, falcon) in [(&pmu[2], 0), (&sec2[2], 7), (&dpu[2], 1), (&nvdec[2], 4)] {
        assert_eq!(Signature::parse(signature).unwrap().falcon_id(), falcon);
    }
    // The GP107 pack's NVDEC records are not in the GP106 pack.
    let gp107 = firmware(ChipId::Gp107).unwrap();
    assert!(pack.descriptor(gp107.nvdec_image).is_none());

    let fecs = graphics_assets("fecs");
    let gpccs = graphics_assets("gpccs");
    // Configuration words are read from the GPU at run time; these are the
    // GP107 values of the GP107 tests. The region size does not depend on them.
    let controllers = PmuWprClients {
        pmu: PmuFirmware {
            layout: &pmu[0],
            image: &pmu[1],
            signature: &pmu[2],
        },
        sec2: Sec2Firmware {
            descriptor: &sec2[0],
            image: &sec2[1],
            signature: &sec2[2],
        },
        pmu_hwcfg: 0x400e_0100,
        sec2_hwcfg: 0x2042_0100,
    };
    let auxiliary = AuxiliaryWprClients {
        dpu: PmuFirmware {
            layout: &dpu[0],
            image: &dpu[1],
            signature: &dpu[2],
        },
        nvdec_segments: &nvdec[0],
        nvdec_image: &nvdec[1],
        nvdec_signature: &nvdec[2],
        dpu_hwcfg: 0xc000,
    };
    let mut shadow = vec![0xcc; 0x10_0000];
    assert_eq!(
        compose_pmu_clients(
            graphics(&fecs),
            graphics(&gpccs),
            controllers,
            Some(&auxiliary),
            WPR_BASE,
            &mut shadow,
        ),
        Ok(0x10_0000)
    );
    // NVDEC, GPCCS, FECS, DPU, PMU, SEC2, terminator.
    assert_eq!(
        [0, 24, 48, 72, 96, 120, 144].map(|offset| word(&shadow, offset)),
        [4, 3, 2, 1, 0, 7, u32::MAX]
    );
    let lsb = word(&shadow, 4) as usize;
    let image = word(&shadow, lsb + 0xc0) as usize;
    assert_eq!(&shadow[image..image + nvdec[1].len()], &nvdec[1][..]);
}
