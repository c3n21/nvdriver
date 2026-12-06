//! GP107 PMU startup and shutdown on the authenticated firmware image.
//!
//! The caller owns the saved framebuffer range, the exclusive register lease,
//! and the ACR rollback. The transport lives until the caller closes it.

use crate::kernel_vec::KernelVec;
use core::{
    ffi::c_void,
    sync::atomic::{fence, Ordering},
};
use nv_rs_abi::NvStatus;
use nv_rs_core::gpu::gp107_boost;
use nv_rs_core::gpu::gp107_clock_transition::{
    FllClocks, LogicRail, OperatingPoint, VoltageAction, GPC2CLK, SYS2CLK, XBAR2CLK,
};
use nv_rs_core::gpu::gp107_pmu_init::Framebuffer;
use nv_rs_core::gpu::{
    gp106_pmgr, gp106_therm, gp107_clock_control, gp107_clock_domains, gp107_clock_fll,
    gp107_clock_points, gp107_clock_programs, gp107_clock_pstate, gp107_clock_thermal,
    gp107_clock_transition, gp107_clock_vfe, gp107_clock_vin, gp107_pmu_init, gp107_voltage,
    gr_level, pmu_bar2, pmu_events, pmu_fbq, pmu_irq_service, pmu_level, pmu_ls_start, pmu_unload,
    pmu_volt,
};

use super::{
    instance_image, nv_rs_bringup_note, nv_rs_os_schedule_tick, pmgr_diag_read,
    reset_falcon_traced, write_image, Aperture, ImageBuffer, PAGE, PMU, SEC2,
};
use crate::{clock::LinuxClock, gpu::LockedGpuRegisters};

const DEADLINE_NS: u64 = 2_000_000_000;
const INVALID_STATE: NvStatus = NvStatus(0x40);
const IO_ERROR: NvStatus = NvStatus(0xffff);
const BOOT_VECTOR: u32 = 0x5e00;
const OS_WORD: u32 = 0x0249_8436;
const BUILD_MAGIC_OFFSET: u64 = 0x1_0610;
const BUS_FLUSH: u32 = 0x7_0000;
const LTC_FLUSH: u32 = 0x7_0010;
// Controller IDs 3 and 4 (GPC), 2 (XBAR), and 0 (SYS).
const FLL_BASES: [u32; 4] = [0x1e0200, 0x1e0600, 0x136400, 0x136e00];
const FLL_LOCK_ENABLED: u32 = 0x0001_0001;
const LIVE_ROLLBACK_RETRIES: u8 = 2;

/// Snapshot the voltage command and the clock controllers before loading the
/// optional firmware policy. Keep the raw requests for comparison even when a
/// controller has not been initialized by the PMU yet.
#[inline(never)]
pub(super) fn read_clock_state(guard: &mut LockedGpuRegisters) -> Result<[u32; 10], NvStatus> {
    let read = |guard: &mut LockedGpuRegisters, register| {
        let value = guard.read(register).map_err(|_| IO_ERROR)?;
        if value == u32::MAX || value & 0xfff0_0000 == 0xbad0_0000 {
            return Err(IO_ERROR);
        }
        Ok(value)
    };
    let mut state = [0; 10];
    state[0] = read(guard, gp107_voltage::VID_PERIOD_REGISTER)?;
    state[1] = read(guard, gp107_voltage::VID_DUTY_REGISTER)?;
    for (pair, base) in state[2..].chunks_exact_mut(2).zip(FLL_BASES) {
        pair[0] = read(guard, base)? & FLL_LOCK_ENABLED;
        pair[1] = read(guard, base + 0x58)?;
    }
    Ok(state)
}

#[inline(never)]
pub(super) fn verify_clock_state(
    guard: &mut LockedGpuRegisters,
    state: &[u32; 10],
) -> Result<(), NvStatus> {
    let observed = read_clock_state(guard)?;
    for (actual, expected) in observed.iter().zip(state) {
        // Compare individual words so LLVM does not emit a kernel GOT memcmp.
        if unsafe { core::ptr::read_volatile(actual) } != *expected {
            return Err(INVALID_STATE);
        }
    }
    Ok(())
}

/// GP106 baseline verification: `VOLT_LOAD`/`CLK_LOAD`/`VFE_LOAD` can
/// legitimately initialize NAFLL control/mode bits from their pre-PMU boot
/// state, so compare PWM_VID (`0x20340`/`0x20344`) and the 9-bit NAFLL request
/// frequency coefficients (`(reg >> 4) & 0x1ff`) against `state`, logging any
/// mismatching word (`0x4c47_01b7` actual, `0x4c47_01b4` expected).
#[inline(never)]
pub(super) fn verify_clock_state_gp106(
    guard: &mut LockedGpuRegisters,
    state: &[u32; 10],
) -> Result<(), NvStatus> {
    let observed = read_clock_state(guard)?;
    let pci = guard.pci_token();
    for (index, (&actual, &expected)) in observed.iter().zip(state).enumerate() {
        let mismatch = match index {
            0 | 1 => actual != expected,
            3 | 5 | 7 | 9 => ((actual >> 4) & 0x1ff) != ((expected >> 4) & 0x1ff),
            _ => false,
        };
        if mismatch {
            unsafe {
                nv_rs_bringup_note(pci, 0x4c47_01b7, ((index as u32) << 24) | (actual & 0xff_ffff));
                nv_rs_bringup_note(
                    pci,
                    0x4c47_01b4,
                    ((index as u32) << 24) | (expected & 0xff_ffff),
                );
            }
            return Err(INVALID_STATE);
        }
    }
    Ok(())
}

const GATING_REGISTERS: [u32; 4] = [
    pmu_ls_start::GATING_FIRST[0].0,
    pmu_ls_start::GATING_FIRST[1].0,
    pmu_ls_start::GATING_FIRST[2].0,
    pmu_ls_start::GATING_SECOND.0,
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum StartError {
    Init(i32),
    Power(i32),
    Stop(i32),
}

pub(super) fn errno(status: NvStatus) -> i32 {
    match status {
        pmu_ls_start::TIMEOUT => -110,
        NvStatus::NOT_SUPPORTED => -95,
        NvStatus::INVALID_ARGUMENT => -22,
        NvStatus::INSUFFICIENT_RESOURCES => -12,
        _ => -5,
    }
}

fn clock_init_error(status: NvStatus) -> StartError {
    StartError::Init(errno(status))
}

fn prepare(
    aperture: &mut Aperture<'_>,
    framebuffer: Framebuffer,
    saved_gating: &mut [u32; GATING_REGISTERS.len()],
) -> Result<ImageBuffer, StartError> {
    if Framebuffer::place(framebuffer.instance, framebuffer.end) != Ok(framebuffer) {
        return Err(StartError::Init(-22));
    }

    let mut tables =
        ImageBuffer::allocate(gp107_pmu_init::INSTANCE_BYTES as usize).map_err(StartError::Init)?;
    instance_image(
        framebuffer.instance,
        framebuffer.surface,
        gp107_pmu_init::SURFACE_VA,
        gp107_pmu_init::SURFACE_BYTES as usize,
        0,
        tables.bytes_mut(),
    )
    .map_err(StartError::Init)?;
    // NVIDIA's _nv052304rm programs an inclusive 0x23ff_ffff limit on GP107
    // for the PMU instance. The shared image builder uses the GR VA limit.
    tables.bytes_mut()[0x208..0x210].copy_from_slice(&pmu_bar2::VA_LIMIT.to_le_bytes());

    // Remove any previous framebuffer contents, including the INIT slot, before
    // a Falcon can use this instance. The caller already saved these pages.
    for address in (framebuffer.instance..framebuffer.end).step_by(4) {
        aperture.write(address, 0).map_err(StartError::Init)?;
    }
    for (register, value) in GATING_REGISTERS.into_iter().zip(saved_gating) {
        *value = aperture.guard.read(register).map_err(StartError::Init)?;
    }
    Ok(tables)
}

fn inputs(framebuffer: Framebuffer) -> pmu_ls_start::Inputs {
    pmu_ls_start::Inputs {
        instance_address: framebuffer.instance,
        surface_address: framebuffer.surface,
        surface_bytes: gp107_pmu_init::SURFACE_BYTES,
        buffer: false,
        boot_vector: BOOT_VECTOR,
        os_version: OS_WORD,
        gpu_90c: false,
        gpu_916: false,
        gpu_6d59: false,
        argument_cb0: 0,
        // GP107's PMU+2f8 returns immediately and the GCX child with
        // GPU+998 clear has no access. The GV100 prefix reads scratch here.
        gcx: false,
        // NVIDIA's GP107 driver reapplies both PMU gating tables after the CPU start.
        lpwr_gating: true,
        second_surface: false,
    }
}

pub(super) fn read_vin_fuses(
    guard: &mut LockedGpuRegisters,
) -> Result<gp107_clock_vin::Fuses, i32> {
    Ok(gp107_clock_vin::Fuses {
        revision: guard.read(0x2164c)?,
        gpc0: guard.read(0x21650)?,
        gpc1: guard.read(0x21654)?,
        shared: guard.read(0x21668)?,
        sram: guard.read(0x2166c)?,
    })
}

pub(super) struct BoardGroups {
    voltage: ImageBuffer,
    clock: ClockBoard,
}

struct ClockBoard {
    groups: ImageBuffer,
    rom: ImageBuffer,
    rom_len: usize,
    pointers: (u32, u32),
    is_gp106: bool,
    therm_provider: Option<u8>,
}

struct ClockTables<'a> {
    fll: &'a [u8],
    points: &'a [u8],
    rom: &'a [u8],
    pointers: (u32, u32),
    is_gp106: bool,
    therm_provider: Option<u8>,
}

pub(super) struct RuntimeClock {
    storage: ImageBuffer,
}

pub(super) struct PowerMonitor {
    pub(super) status_buf: ImageBuffer,
    pub(super) chan_mask: u32,
    pub(super) total_mask: u32,
    loaded: bool,
}

struct RuntimeClockData {
    hardware: ClockHardware,
    boost: gp107_boost::State,
    owners: KernelVec<Option<BoostOwner>>,
    thermal_guard: Option<gp106_therm::ThermalGuard>,
}

struct BoostOwner {
    client: u32,
    handle: u32,
    state: gp107_boost::Owner,
}

struct ClockHardware {
    fll: ImageBuffer,
    vid: gp107_voltage::ThermalVid,
    baseline: OperatingPoint,
    peak: OperatingPoint,
    highest_target: u32,
    is_gp106: bool,
    voltage_changed: bool,
    clock_changed: bool,
    raised: bool,
    fll_restore_accepted: bool,
    voltage_restore_accepted: bool,
    rollback_retries: u8,
    packet: ImageBuffer,
}

struct ClockGroup {
    class: u8,
    offset: u32,
    bytes: usize,
    scratch: usize,
}

const CLOCK_GROUPS: [ClockGroup; 6] = [
    ClockGroup {
        class: 1,
        offset: 0x079d30,
        bytes: gp107_clock_domains::GROUP_BYTES,
        scratch: 0x190,
    },
    ClockGroup {
        class: 2,
        offset: 0x07f3f0,
        bytes: gp107_clock_programs::GROUP_BYTES,
        scratch: 0xb0,
    },
    ClockGroup {
        class: 3,
        offset: 0x079500,
        bytes: gp107_clock_vin::GROUP_BYTES,
        scratch: 0x40,
    },
    ClockGroup {
        class: 4,
        offset: 0x07ebc0,
        bytes: gp107_clock_fll::GROUP_BYTES,
        scratch: 0x40,
    },
    ClockGroup {
        class: 5,
        offset: 0x08a370,
        bytes: gp107_clock_points::GROUP_BYTES,
        scratch: 0x110,
    },
    ClockGroup {
        class: 6,
        offset: 0x07cfa0,
        bytes: gp107_clock_control::GROUP_BYTES,
        scratch: 0xe0,
    },
];

const VFE_GROUPS: [ClockGroup; 2] = [
    ClockGroup {
        class: 0x19,
        offset: 0x1a23b0,
        bytes: gp107_clock_vfe::VARIABLE_GROUP_BYTES,
        scratch: 0x1e0,
    },
    ClockGroup {
        class: 0x1a,
        offset: 0x15a2a0,
        bytes: gp107_clock_vfe::EQUATION_GROUP_BYTES,
        scratch: 0x110,
    },
];

const THERMAL_GROUPS: [ClockGroup; 2] = [
    ClockGroup {
        class: 0x22,
        offset: 0x03c4b0,
        bytes: gp107_clock_thermal::DEVICE_GROUP_BYTES,
        scratch: 0x20,
    },
    ClockGroup {
        class: 0x23,
        offset: 0x0394b0,
        bytes: gp107_clock_thermal::CHANNEL_GROUP_BYTES,
        scratch: 0x30,
    },
];

impl BoardGroups {
    /// Read the board's own legacy image from ACPI before locking its BAR.
    #[inline(never)]
    pub(super) unsafe fn from_acpi(
        pci: *mut c_void,
        fuses: &gp107_clock_vin::Fuses,
    ) -> Result<Self, i32> {
        unsafe {
            let mut header = ImageBuffer::allocate(PAGE as usize)?;
            Self::read_rom(pci, 0, header.bytes_mut())?;
            let header = header.bytes();
            if header[..2] != [0x55, 0xaa] {
                return Err(-22);
            }
            let offset = usize::from(u16::from_le_bytes([header[0x18], header[0x19]]));
            let pcir = header.get(offset..offset + 0x18).ok_or(-22)?;
            // The board data and measured clock path are for Quadro P2000 Mobile.
            if pcir[..8] != *b"PCIR\xde\x10\xba\x1c" || pcir[0x14] != 0 {
                return Err(-95);
            }
            let size = usize::from(u16::from_le_bytes([pcir[0x10], pcir[0x11]])) * 512;
            if !(PAGE as usize..=nv_rs_core::gpu::rom_acpi::CAPACITY).contains(&size) {
                return Err(-22);
            }
            let mut image = ImageBuffer::allocate(size)?;
            for (index, page) in image.bytes_mut().chunks_mut(PAGE as usize).enumerate() {
                Self::read_rom(pci, index as u32 * PAGE as u32, page)?;
            }
            let mut voltage = ImageBuffer::allocate(gp107_voltage::GROUP_BYTES)?;
            gp107_voltage::serialize_groups(image.bytes(), voltage.bytes_mut()).map_err(errno)?;
            let rom_len = image.bytes().len();
            let clock = ClockBoard {
                groups: Self::make_clock_groups(image.bytes(), (0, 0), fuses, false)?,
                rom: image,
                rom_len,
                pointers: (0, 0),
                is_gp106: false,
                therm_provider: None,
            };
            Ok(Self { voltage, clock })
        }
    }

    /// Build GP106 board groups from the validated PROM image captured by
    /// `gp106_vbios_prom=1` (no ACPI `_ROM` on desktop GP106).
    #[inline(never)]
    pub(super) fn from_gp106_prom(
        gpu_id: u32,
        pci_subsystem: u32,
        fuses: &gp107_clock_vin::Fuses,
    ) -> Result<Self, Result<u32, i32>> {
        let capacity = crate::gp106_vbios::prom_copy_capacity().map_err(Err)?;
        let mut image = ImageBuffer::allocate(capacity).map_err(Err)?;
        let (rom_len, pointers) =
            crate::gp106_vbios::copy_prom_into(gpu_id, image.bytes_mut()).map_err(Err)?;
        let rom = &image.bytes()[..rom_len];
        if let Err(reason) = gp106_therm::verify_policy_identity(rom, pci_subsystem) {
            return Err(Ok(reason));
        }
        let mut voltage = ImageBuffer::allocate(gp107_voltage::GROUP_BYTES).map_err(Err)?;
        gp107_voltage::serialize_groups(rom, voltage.bytes_mut())
            .map_err(errno)
            .map_err(Err)?;
        let groups = Self::make_clock_groups(rom, pointers, fuses, true).map_err(Err)?;
        let therm_provider = crate::gp106_vbios::therm_provider(gpu_id);
        Ok(Self {
            voltage,
            clock: ClockBoard {
                groups,
                rom: image,
                rom_len,
                pointers,
                is_gp106: true,
                therm_provider,
            },
        })
    }

    #[inline(never)]
    fn make_clock_groups(
        rom: &[u8],
        pointers: (u32, u32),
        fuses: &gp107_clock_vin::Fuses,
        is_gp106: bool,
    ) -> Result<ImageBuffer, i32> {
        let domains = if is_gp106 {
            gp107_clock_domains::ClockDomains::from_rom_translated(rom, pointers)
        } else {
            gp107_clock_domains::ClockDomains::from_rom(rom)
        }
        .map_err(errno)?;
        let programs = if is_gp106 {
            gp107_clock_programs::ClockPrograms::from_rom_translated(rom, pointers)
        } else {
            gp107_clock_programs::ClockPrograms::from_rom(rom)
        }
        .map_err(errno)?;
        let vfe_bytes = VFE_GROUPS.iter().map(|group| group.bytes).sum();
        let thermal_bytes = THERMAL_GROUPS.iter().map(|group| group.bytes).sum();
        let clock_bytes: usize = CLOCK_GROUPS.iter().map(|group| group.bytes).sum();
        let mut groups = ImageBuffer::allocate(vfe_bytes + thermal_bytes + clock_bytes)?;
        let (vfe, rest) = groups.bytes_mut().split_at_mut(vfe_bytes);
        let (thermal, mut rest) = rest.split_at_mut(thermal_bytes);
        Self::make_vfe_groups(rom, pointers, is_gp106, &programs, vfe)?;
        Self::make_thermal_groups(rom, pointers, is_gp106, thermal)?;
        for group in &CLOCK_GROUPS {
            let (payload, tail) = rest.split_at_mut(group.bytes);
            rest = tail;
            match group.class {
                1 => domains.serialize_group(payload),
                2 => programs.serialize_group(&domains, gp107_clock_fll::LUT_POINTS, payload),
                3 => gp107_clock_vin::serialize_group(rom, fuses, payload),
                4 if is_gp106 => gp107_clock_fll::serialize_group_translated(
                    rom,
                    &domains,
                    pointers,
                    gp107_clock_fll::FllTableFormat::GP106,
                    payload,
                ),
                4 => gp107_clock_fll::serialize_group(rom, &domains, payload),
                5 => gp107_clock_points::serialize_group(&programs, &domains, payload),
                6 if is_gp106 => gp107_clock_control::serialize_group_translated(
                    rom,
                    &domains,
                    pointers,
                    gp107_clock_control::ControllerTableFormat::GP106,
                    payload,
                ),
                6 => gp107_clock_control::serialize_group(rom, &domains, payload),
                _ => Err(INVALID_STATE),
            }
            .map_err(errno)?;
        }
        Ok(groups)
    }

    #[inline(never)]
    fn make_vfe_groups(
        rom: &[u8],
        pointers: (u32, u32),
        is_gp106: bool,
        programs: &gp107_clock_programs::ClockPrograms<'_>,
        groups: &mut [u8],
    ) -> Result<(), i32> {
        let vfe = if is_gp106 {
            gp107_clock_vfe::ClockVfe::from_rom_translated(rom, pointers)
        } else {
            gp107_clock_vfe::ClockVfe::from_rom(rom)
        }
        .map_err(errno)?;
        programs.validate_vfe(&vfe).map_err(errno)?;
        let (variables, equations) = groups.split_at_mut(gp107_clock_vfe::VARIABLE_GROUP_BYTES);
        vfe.serialize_variables(variables).map_err(errno)?;
        vfe.serialize_equations(equations).map_err(errno)
    }

    #[inline(never)]
    fn make_thermal_groups(
        rom: &[u8],
        pointers: (u32, u32),
        is_gp106: bool,
        groups: &mut [u8],
    ) -> Result<(), i32> {
        let thermal = if is_gp106 {
            gp107_clock_thermal::ClockThermal::from_rom_translated(rom, pointers)
        } else {
            gp107_clock_thermal::ClockThermal::from_rom(rom)
        }
        .map_err(errno)?;
        let (devices, channels) = groups.split_at_mut(gp107_clock_thermal::DEVICE_GROUP_BYTES);
        thermal.serialize_devices(devices).map_err(errno)?;
        thermal.serialize_channels(channels).map_err(errno)
    }

    unsafe fn read_rom(pci: *mut c_void, offset: u32, bytes: &mut [u8]) -> Result<(), i32> {
        unsafe {
            unsafe extern "C" {
                fn nv_rs_rom_acpi_read(
                    pci: *mut c_void,
                    offset: u32,
                    bytes: u32,
                    destination: *mut c_void,
                    status: *mut u32,
                ) -> i32;
            }
            let mut result = IO_ERROR.0;
            let error = nv_rs_rom_acpi_read(
                pci,
                offset,
                bytes.len() as u32,
                bytes.as_mut_ptr().cast(),
                &mut result,
            );
            if error != 0 {
                return Err(error);
            }
            if result == NvStatus::OK.0 {
                Ok(())
            } else {
                Err(errno(NvStatus(result)))
            }
        }
    }

    #[inline(never)]
    fn load_tables(
        &self,
        io: &mut PmuIo<'_, '_>,
        transport: &mut pmu_fbq::Transport,
        stage_power: impl FnOnce(&mut PmuIo<'_, '_>, &mut pmu_fbq::Transport) -> Result<(), StartError>,
    ) -> Result<ClockTables<'_>, StartError> {
        let clock = &self.clock;
        let mut rest = clock.groups.bytes();
        for (index, group) in VFE_GROUPS.iter().enumerate() {
            let (payload, tail) = rest.split_at(group.bytes);
            rest = tail;
            Self::upload_group(
                io,
                transport,
                0x13,
                group.class,
                group.offset,
                group.scratch,
                payload,
                0x4c47_0197 + index as u32,
            )
            .map_err(clock_init_error)?;
        }
        // Trace 1: initial VFE groups, PMGR classes/GPIO, then VOLT/THERM/CLK.
        stage_power(io, transport)?;
        self.load_voltage(io, transport).map_err(clock_init_error)?;
        for (index, group) in THERMAL_GROUPS.iter().enumerate() {
            let (payload, tail) = rest.split_at(group.bytes);
            rest = tail;
            Self::upload_group(
                io,
                transport,
                0x14,
                group.class,
                group.offset,
                group.scratch,
                payload,
                0x4c47_019f + index as u32,
            )
            .map_err(clock_init_error)?;
        }
        let mut fll = None;
        let mut vf_points = None;
        for group in &CLOCK_GROUPS {
            let (payload, tail) = rest.split_at(group.bytes);
            rest = tail;
            Self::upload_group(
                io,
                transport,
                0x0d,
                group.class,
                group.offset,
                group.scratch,
                payload,
                0x4c47_0190 + u32::from(group.class),
            )
            .map_err(clock_init_error)?;
            if group.class == 5 {
                Self::load_vin(io, transport).map_err(clock_init_error)?;
            }
            match group.class {
                4 => fll = Some(payload),
                5 => vf_points = Some(payload),
                _ => {}
            }
        }
        Ok(ClockTables {
            fll: fll.ok_or(clock_init_error(INVALID_STATE))?,
            points: vf_points.ok_or(clock_init_error(INVALID_STATE))?,
            rom: &clock.rom.bytes()[..clock.rom_len],
            pointers: clock.pointers,
            is_gp106: clock.is_gp106,
            therm_provider: clock.therm_provider,
        })
    }

    #[inline(never)]
    fn note_operating_point(
        io: &PmuIo<'_, '_>,
        tables: &ClockTables<'_>,
        fll: &[u8],
        status: &[u8],
    ) -> Result<OperatingPoint, NvStatus> {
        let point = if tables.is_gp106 {
            gp107_clock_transition::gp106_boost_operating_point(
                tables.rom,
                tables.pointers,
                fll,
                status,
            )?
        } else {
            gp107_clock_transition::boost_operating_point(tables.rom, fll, status)?
        };
        io.note(0x4c47_01a1, point.clocks.gpc_khz);
        io.note(0x4c47_01a2, point.clocks.xbar_khz);
        io.note(0x4c47_01a3, point.clocks.sys_khz);
        io.note(0x4c47_01a4, point.rail.target_uv);
        io.note(0x4c47_01a5, point.rail.minimum_uv);
        if tables.is_gp106 {
            io.note(0x4c47_01f1, point.clocks.gpc_khz);
            io.note(0x4c47_01f2, point.rail.target_uv / 1000);
        }
        Ok(point)
    }

    fn load_vin(
        io: &mut PmuIo<'_, '_>,
        transport: &mut pmu_fbq::Transport,
    ) -> Result<(), NvStatus> {
        // GP107's observed CLK_LOAD subtype 2 turns on its VIN devices
        // before PERF starts evaluating the voltage-frequency curve.
        let mut request = [0u8; 0x20];
        request[1] = 0x0d;
        request[2] = 0x0a;
        request[0x10] = 2;
        request[0x14] = 0x18;
        let status = transport.execute(io, &mut request)?;
        io.note(0x4c47_01a9, status.0);
        if status == NvStatus::OK {
            Ok(())
        } else {
            Err(status)
        }
    }

    #[inline(never)]
    fn request_fll(
        io: &mut PmuIo<'_, '_>,
        transport: &mut pmu_fbq::Transport,
        point: OperatingPoint,
        ascending: bool,
        packet: &mut [u8; gp107_clock_transition::REQUEST_BYTES],
    ) -> Result<(), NvStatus> {
        point
            .clocks
            .clock_request(point.rail, ascending, packet)
            .inspect_err(|status| io.note(0x4c47_01c6, status.0))?;
        let status = transport
            .execute(io, packet)
            .inspect_err(|status| io.note(0x4c47_01b8, status.0))?;
        if !ascending && status != NvStatus::OK {
            io.note(0x4c47_01c7, status.0);
        }
        if status == NvStatus::OK {
            Ok(())
        } else {
            Err(status)
        }
    }

    #[inline(never)]
    fn verify_fll(
        io: &mut PmuIo<'_, '_>,
        fll: &[u8],
        expected: FllClocks,
        is_gp106: bool,
    ) -> Result<(), NvStatus> {
        let start = io.clock.monotonic_ns();
        loop {
            let observed = Self::read_fll_requests_checked(io, fll, is_gp106);
            if observed == Ok(expected) {
                return Ok(());
            }
            if io.clock.monotonic_ns().wrapping_sub(start) >= DEADLINE_NS {
                return match observed {
                    Ok(clocks) => {
                        io.note(0x4c47_01c0, expected.gpc_khz);
                        io.note(0x4c47_01c1, clocks.gpc_khz);
                        io.note(0x4c47_01c2, expected.xbar_khz);
                        io.note(0x4c47_01c3, clocks.xbar_khz);
                        io.note(0x4c47_01c4, expected.sys_khz);
                        io.note(0x4c47_01c5, clocks.sys_khz);
                        Err(pmu_ls_start::TIMEOUT)
                    }
                    Err(status) => Err(status),
                };
            }
            unsafe { nv_rs_os_schedule_tick() };
        }
    }

    #[inline(never)]
    fn read_fll_requests_checked(
        io: &mut PmuIo<'_, '_>,
        fll: &[u8],
        is_gp106: bool,
    ) -> Result<FllClocks, NvStatus> {
        // Controller IDs 3, 4, 2 and 0 in the signed GP107/GP106 firmware's
        // register table. Match the class-04 descriptors before sampling.
        // On GP106 (0x20), ClockManager+0x668 is stubbed (_nv019804rm) and
        // NAFLL control bit 16 stays clear, so only bit 0 (ENABLE) is required.
        let required_control = if is_gp106 { 1 } else { FLL_LOCK_ENABLED };
        let read = |io: &mut PmuIo<'_, '_>, domain, id: u8, base| {
            let scale = gp107_clock_fll::frequency_scale(fll, domain, Some(id)).inspect_err(|s| {
                if is_gp106 {
                    io.note(
                        0x4c47_01f8,
                        0x0100_0000 | (u32::from(id) << 20) | (s.0 & 0xf_ffff),
                    );
                }
            })?;
            let control = super::read_pri_status(io.aperture.guard, base)
                .map_err(|_| IO_ERROR)
                .inspect_err(|s| {
                    if is_gp106 {
                        io.note(
                            0x4c47_01f8,
                            0x0600_0000 | (u32::from(id) << 20) | (s.0 & 0xf_ffff),
                        );
                    }
                })?;
            let request = super::read_pri_status(io.aperture.guard, base + 0x58)
                .map_err(|_| IO_ERROR)
                .inspect_err(|s| {
                    if is_gp106 {
                        io.note(
                            0x4c47_01f8,
                            0x0700_0000 | (u32::from(id) << 20) | (s.0 & 0xf_ffff),
                        );
                    }
                })?;
            let coefficient = ((request >> 4) & 0x1ff) as u16;
            if control & required_control != required_control {
                if is_gp106 {
                    io.note(
                        0x4c47_01f8,
                        0x0200_0000 | (u32::from(id) << 20) | (control & 0xf_ffff),
                    );
                }
                return Err(INVALID_STATE);
            }
            if coefficient == 0 {
                if is_gp106 {
                    io.note(
                        0x4c47_01f8,
                        0x0300_0000 | (u32::from(id) << 20) | (request & 0xf_ffff),
                    );
                }
                return Err(INVALID_STATE);
            }
            if !matches!((request >> 2) & 3, 1 | 3) {
                if is_gp106 {
                    io.note(
                        0x4c47_01f8,
                        0x0400_0000 | (u32::from(id) << 20) | (request & 0xf_ffff),
                    );
                }
                return Err(INVALID_STATE);
            }
            scale
                .coefficient_mhz(coefficient)
                .checked_mul(1000)
                .ok_or(INVALID_STATE)
        };
        let gpc_khz = read(io, GPC2CLK, 3, FLL_BASES[0])?;
        let gpc1_khz = read(io, GPC2CLK, 4, FLL_BASES[1])?;
        if gpc_khz != gpc1_khz {
            if is_gp106 {
                io.note(0x4c47_01f8, 0x0500_0000 | (gpc1_khz & 0xff_ffff));
            }
            return Err(INVALID_STATE);
        }
        Ok(FllClocks {
            gpc_khz,
            xbar_khz: read(io, XBAR2CLK, 2, FLL_BASES[2])?,
            sys_khz: read(io, SYS2CLK, 0, FLL_BASES[3])?,
        })
    }

    #[inline(never)]
    fn set_verified_voltage(
        io: &mut PmuIo<'_, '_>,
        transport: &mut pmu_fbq::Transport,
        vid: &gp107_voltage::ThermalVid,
        rail: LogicRail,
        packet: &mut [u8; gp107_clock_transition::REQUEST_BYTES],
    ) -> Result<u32, NvStatus> {
        let duty = vid.expected_duty(rail.target_uv)?;
        Self::set_logic_voltage(io, transport, rail, packet)?;
        Self::verify_voltage(io, transport, vid, duty, rail.target_uv)?;
        Ok(duty)
    }

    #[inline(never)]
    fn verify_voltage(
        io: &mut PmuIo<'_, '_>,
        transport: &mut pmu_fbq::Transport,
        vid: &gp107_voltage::ThermalVid,
        duty: u32,
        target_uv: u32,
    ) -> Result<(), NvStatus> {
        Self::wait_for_vid(io, vid, duty, target_uv)?;
        if Self::read_logic_voltage(io, transport)? != target_uv {
            return Err(INVALID_STATE);
        }
        Ok(())
    }

    #[inline(never)]
    fn set_logic_voltage(
        io: &mut PmuIo<'_, '_>,
        transport: &mut pmu_fbq::Transport,
        rail: LogicRail,
        packet: &mut [u8; gp107_clock_transition::REQUEST_BYTES],
    ) -> Result<(), NvStatus> {
        for action in [VoltageAction::Validate, VoltageAction::Set] {
            rail.voltage_request(action, packet)?;
            let status = transport
                .execute(io, packet)
                .inspect_err(|status| io.note(0x4c47_01ca, status.0))?;
            if status != NvStatus::OK {
                return Err(status);
            }
        }
        Ok(())
    }

    fn read_logic_voltage(
        io: &mut PmuIo<'_, '_>,
        transport: &mut pmu_fbq::Transport,
    ) -> Result<u32, NvStatus> {
        let mut request = pmu_volt::build_volt_rail_get_voltage_rpc(0);
        let status = transport
            .execute(io, &mut request)
            .inspect_err(|status| io.note(0x4c47_01cb, status.0))?;
        if status != NvStatus::OK {
            return Err(status);
        }
        Ok(pmu_volt::parse_volt_rail_get_voltage_reply(&request))
    }

    fn read_vid(
        io: &mut PmuIo<'_, '_>,
        vid: &gp107_voltage::ThermalVid,
    ) -> Result<(u32, u32), NvStatus> {
        let period = io.register(gp107_voltage::VID_PERIOD_REGISTER)?;
        let duty = io.register(gp107_voltage::VID_DUTY_REGISTER)?;
        vid.readback(period, duty)
    }

    fn wait_for_vid(
        io: &mut PmuIo<'_, '_>,
        vid: &gp107_voltage::ThermalVid,
        duty: u32,
        uv: u32,
    ) -> Result<(), NvStatus> {
        let start = io.clock.monotonic_ns();
        loop {
            if Self::read_vid(io, vid) == Ok((duty, uv)) {
                return Ok(());
            }
            if io.clock.monotonic_ns().wrapping_sub(start) >= DEADLINE_NS {
                return Err(pmu_ls_start::TIMEOUT);
            }
            unsafe { nv_rs_os_schedule_tick() };
        }
    }

    fn set_vfe_active(
        io: &mut PmuIo<'_, '_>,
        transport: &mut pmu_fbq::Transport,
        enabled: bool,
    ) -> Result<(), NvStatus> {
        // _nv050799rm uses the legacy PERF VFE load RPC. The Falcon runs
        // 0x26e39 synchronously on enable to refresh the initial VF curve.
        let mut request = [0u8; 0x14];
        request[1] = 0x13;
        request[2] = 2;
        request[0x10] = u8::from(enabled);
        let result = transport.execute(io, &mut request);
        let observed = match result {
            Ok(status) | Err(status) => status,
        };
        io.note(if enabled { 0x4c47_0199 } else { 0x4c47_019c }, observed.0);
        let status = result?;
        if status == NvStatus::OK {
            Ok(())
        } else {
            Err(status)
        }
    }

    #[inline(never)]
    fn read_clock_curve(
        io: &mut PmuIo<'_, '_>,
        transport: &mut pmu_fbq::Transport,
        surface: &mut [u8],
    ) -> Result<(), NvStatus> {
        use pmu_fbq::{Io, Queue};
        const OFFSET: u32 = 0x0b8c50;
        let count = u16::from_le_bytes([surface[4], surface[5]]);
        if count == 0 {
            return Err(INVALID_STATE);
        }
        io.surface_write(OFFSET, surface)?;
        // _nv012207rm selects copy-out for the separate class 05 status
        // surface. The request header carries the SET group's object mask.
        let mut request = pmu_volt::build_volt_boardobjgrp_set_rpc(5);
        request[1] = 0x0d;
        request[0x11] = 1;
        let status = transport.execute_with_scratch(io, Queue::Low, &mut request, 0x110)?;
        io.note(0x4c47_019a, status.0);
        if status != NvStatus::OK {
            return Err(status);
        }
        io.surface_read(OFFSET, surface)?;
        for index in 0..usize::from(count) {
            gp107_clock_points::evaluated_point(surface, index)?;
        }
        io.note(0x4c47_019b, u32::from(count));
        let first = gp107_clock_points::evaluated_point(surface, 0)?;
        io.note(0x4c47_019d, u32::from(first.frequency_mhz));
        io.note(0x4c47_019e, first.voltage_uv);
        Ok(())
    }

    #[inline(never)]
    fn upload_group(
        io: &mut PmuIo<'_, '_>,
        transport: &mut pmu_fbq::Transport,
        unit: u8,
        class: u8,
        offset: u32,
        scratch: usize,
        group: &[u8],
        note: u32,
    ) -> Result<(), NvStatus> {
        use pmu_fbq::{Io, Queue};
        let written = io.surface_write(offset, group);
        if note == 0x4c47_0271 {
            io.note(
                0x4c47_027d,
                written.as_ref().err().map_or(0, |status| status.0),
            );
        }
        written?;
        // All Pascal board-object units use the _nv012207rm envelope.
        let mut request = pmu_volt::build_volt_boardobjgrp_set_rpc(class);
        request[1] = unit;
        let trace = matches!(note, 0x4c47_0270..=0x4c47_0273);
        if trace {
            io.note(0x4c47_0287, u32::from(class));
            io.pmgr_trace = Some(PmgrTrace::default());
        }
        let result = transport.execute_with_scratch(io, Queue::Low, &mut request, scratch);
        if let Some(trace) = io.pmgr_trace.take() {
            if let Some((header, notification)) = trace.reply {
                io.pmgr_step(0x03, header);
                io.pmgr_step(0x04, notification);
            }
            match result {
                Ok(status) => io.pmgr_step(0x07, status.0),
                Err(status) => io.pmgr_step(0x06, status.0),
            }
        }
        let status = result?;
        io.note(note, status.0);
        if status == NvStatus::OK {
            Ok(())
        } else {
            Err(status)
        }
    }

    #[inline(never)]
    fn load_voltage(
        &self,
        io: &mut PmuIo<'_, '_>,
        transport: &mut pmu_fbq::Transport,
    ) -> Result<(), NvStatus> {
        let mut bytes = self.voltage.bytes();
        // GP107's _nv060941rm, _nv060968rm and _nv060945rm submit these
        // three group commands and their scratch sizes before VOLT_LOAD.
        for (index, (class, offset, size, scratch)) in [
            (0x13, 0x1e4b50, gp107_voltage::DEVICE_GROUP_BYTES, 0x40),
            (0x12, 0x1e5770, gp107_voltage::RAIL_GROUP_BYTES, 0x50),
            (0x14, 0x1e5360, gp107_voltage::POLICY_GROUP_BYTES, 0x20),
        ]
        .into_iter()
        .enumerate()
        {
            let (group, rest) = bytes.split_at(size);
            bytes = rest;
            Self::upload_group(
                io,
                transport,
                0x0e,
                class,
                offset,
                scratch,
                group,
                0x4c47_018b + index as u32,
            )?;
        }
        let mut load = pmu_volt::build_volt_load_rpc();
        let result = transport.execute(io, &mut load);
        let observed = match result {
            Ok(status) | Err(status) => status,
        };
        io.note(0x4c47_018e, observed.0);
        let status = result?;
        if status != NvStatus::OK {
            return Err(status);
        }
        let read = Self::read_logic_voltage(io, transport);
        io.note(
            0x4c47_018f,
            read.as_ref().err().map_or(0, |status| status.0),
        );
        let uv = read?;
        io.note(0x4c47_0190, uv);
        if uv == 0 {
            Err(INVALID_STATE)
        } else {
            Ok(())
        }
    }
}

pub(super) struct Session {
    framebuffer: Framebuffer,
    transport: pmu_fbq::Transport,
    gating: [u32; GATING_REGISTERS.len()],
    reset_on_stop: bool,
    trace_power_rollback: bool,
    build_keys: Option<[[u8; pmu_fbq::BUILD_FIELD_BYTES]; 2]>,
}

pub(super) struct SessionStorage(ImageBuffer);

impl SessionStorage {
    #[inline(never)]
    pub(super) fn allocate(framebuffer: Framebuffer) -> Result<Self, i32> {
        let storage = ImageBuffer::allocate(core::mem::size_of::<Session>())?;
        let session = core::mem::ManuallyDrop::new(Session::new(framebuffer));
        unsafe {
            unsafe extern "C" {
                fn nv_rs_copy_owned(destination: *mut c_void, source: *const c_void, bytes: usize);
            }
            nv_rs_copy_owned(
                storage.ptr.as_ptr().cast(),
                (&*session as *const Session).cast(),
                core::mem::size_of::<Session>(),
            );
        }
        Ok(Self(storage))
    }

    pub(super) fn get(&mut self) -> &mut Session {
        unsafe { &mut *self.0.ptr.cast::<Session>().as_ptr() }
    }

    pub(super) fn get_ref(&self) -> &Session {
        unsafe { &*self.0.ptr.cast::<Session>().as_ptr() }
    }
}

impl Drop for SessionStorage {
    fn drop(&mut self) {
        unsafe { core::ptr::drop_in_place(self.get()) };
    }
}

impl Session {
    pub(super) fn new(framebuffer: Framebuffer) -> Self {
        Self {
            framebuffer,
            transport: pmu_fbq::Transport::for_gp107(),
            gating: [0; GATING_REGISTERS.len()],
            reset_on_stop: false,
            trace_power_rollback: false,
            build_keys: None,
        }
    }

    pub(super) fn build_keys(&self) -> Option<[[u8; pmu_fbq::BUILD_FIELD_BYTES]; 2]> {
        self.build_keys
    }

    #[inline(never)]
    pub(super) fn start(&mut self, aperture: &mut Aperture<'_>) -> Result<(), StartError> {
        let tables = prepare(aperture, self.framebuffer, &mut self.gating)?;
        let mut io = PmuIo {
            aperture,
            framebuffer: self.framebuffer,
            tables: tables.bytes(),
            saved_gating: self.gating,
            clock: LinuxClock,
            pmgr_trace: None,
            trace_power_rollback: false,
        };
        let result = gp107_pmu_init::start(
            &mut io,
            &inputs(self.framebuffer),
            &mut self.transport,
            || unsafe { nv_rs_os_schedule_tick() },
        );
        let result = match &result {
            Ok(receipt) => {
                self.build_keys = Some(receipt.build);
                io.note(0x4c47_00d1, u32::from(receipt.falcon_value));
                io.register_acr_region(&mut self.transport)
                    .and_then(|()| io.bootstrap_sec2(&mut self.transport))
            }
            Err(error) => Err(*error),
        };
        match result {
            Ok(()) => Ok(()),
            Err(error) => {
                io.note(0x4c47_00d2, error.0);
                io.stop(&mut self.transport, false).map_err(|status| {
                    io.note(0x4c47_00d3, status.0);
                    StartError::Stop(errno(status))
                })?;
                self.transport.shut_down();
                Err(StartError::Init(errno(error)))
            }
        }
    }

    #[inline(never)]
    pub(super) fn start_runtime_clock(
        &mut self,
        aperture: &mut Aperture<'_>,
        board: &BoardGroups,
        power_gpu_id: Option<u32>,
        power: &mut Option<PowerMonitor>,
    ) -> Result<RuntimeClock, StartError> {
        let mut io = PmuIo {
            aperture,
            framebuffer: self.framebuffer,
            tables: &[],
            saved_gating: self.gating,
            clock: LinuxClock,
            pmgr_trace: None,
            trace_power_rollback: false,
        };
        let baseline = read_clock_state(io.aperture.guard)
            .map_err(|status| StartError::Init(errno(status)))?;
        let mut vfe_touched = false;
        let mut hardware_touched = false;
        let is_gp106 = board.clock.is_gp106;
        let result = Self::configure_runtime_clock(
            &mut io,
            &mut self.transport,
            board,
            &mut vfe_touched,
            &mut hardware_touched,
            (power_gpu_id, power),
        );
        match result {
            Ok(clock) => Ok(clock),
            Err(StartError::Power(error)) => Err(self.power_start_failed(aperture, error)),
            Err(StartError::Stop(error)) => Err(StartError::Stop(error)),
            Err(StartError::Init(error)) => {
                // Always log the original error before cleanup so a cleanup
                // failure (0x4c47_01b6) cannot hide it.
                io.note(0x4c47_01b5, error as u32);
                if is_gp106 && hardware_touched {
                    Self::restore_gp106_baseline(&mut io, &mut self.transport, &baseline);
                }
                let cleanup = if vfe_touched {
                    BoardGroups::set_vfe_active(&mut io, &mut self.transport, false)
                } else {
                    Ok(())
                };
                let cleanup = cleanup.and_then(|()| {
                    if is_gp106 {
                        verify_clock_state_gp106(io.aperture.guard, &baseline)
                    } else {
                        verify_clock_state(io.aperture.guard, &baseline)
                    }
                });
                if let Err(status) = cleanup {
                    io.note(0x4c47_01b6, status.0);
                    return Err(StartError::Stop(errno(status)));
                }
                // Before enabling VFE, a lost reply can only affect table
                // upload. Reset and verify the Falcon with its backing still
                // reserved if the queue can no longer acknowledge detach.
                self.reset_on_stop = !vfe_touched && self.transport.has_failed();
                Err(StartError::Init(error))
            }
        }
    }

    /// Uploads GP106 monitor-only PMGR classes (`0x2a`, `0x26`, `0x27`, `0x28`) in stock's
    /// order, then `GPIO_INIT_CFG` (`op = 4`) and `PMGR_LOAD` (`op = 2`). Class `0x29`
    /// (`PWR_POLICY`) is withheld by design.
    #[inline(never)]
    pub(super) fn start_gp106_power(
        &mut self,
        aperture: &mut Aperture<'_>,
        gpu_id: u32,
    ) -> Result<PowerMonitor, StartError> {
        let mut io = PmuIo {
            aperture,
            framebuffer: self.framebuffer,
            tables: &[],
            saved_gating: self.gating,
            clock: LinuxClock,
            pmgr_trace: None,
            trace_power_rollback: false,
        };
        let result =
            Self::stage_gp106_power(&mut io, &mut self.transport, gpu_id).and_then(|mut power| {
                Self::load_gp106_power(&mut io, &mut self.transport, &mut power)?;
                Ok(power)
            });
        result.map_err(|error| self.power_start_failed(aperture, error))
    }

    fn power_start_failed(&mut self, aperture: &mut Aperture<'_>, error: i32) -> StartError {
        unsafe {
            super::nv_rs_bringup_note(
                aperture.guard.pci_token(),
                0x4c47_027e,
                u32::from(self.transport.has_failed()),
            );
        }
        // An incomplete PMGR configuration can also prevent graceful PMU detach
        // without poisoning the FBQ. Use the existing verified partial-start reset
        // with ACR and framebuffer backing still owned. No runtime is published yet.
        self.reset_on_stop = true;
        self.trace_power_rollback = true;
        StartError::Power(error)
    }

    #[inline(never)]
    fn stage_gp106_power(
        io: &mut PmuIo<'_, '_>,
        transport: &mut pmu_fbq::Transport,
        gpu_id: u32,
    ) -> Result<PowerMonitor, i32> {
        use pmu_fbq::Queue;

        let capacity = crate::gp106_vbios::prom_copy_capacity()?;
        let mut image = ImageBuffer::allocate(capacity)?;
        let (len, pointers) = crate::gp106_vbios::copy_prom_into(gpu_id, image.bytes_mut())?;
        let rom = &image.bytes()[..len];

        let ina = gp106_pmgr::parse_ina3221_vbios(rom, pointers).map_err(|e| errno(e.status()))?;

        let mut scratch = ImageBuffer::allocate(gp106_pmgr::SS_SIZE_PWR_DEVICE_SET)?;
        let buf = scratch.bytes_mut();

        // 1. Class 0x2a (I2C_DEVICE).
        {
            let arr: &mut [u8; gp106_pmgr::SS_SIZE_I2C_DEVICE_SET] = (&mut buf
                [..gp106_pmgr::SS_SIZE_I2C_DEVICE_SET])
                .try_into()
                .map_err(|_| -22)?;
            gp106_pmgr::serialize_pmgr_i2c_device_group(ina, arr);
        }
        BoardGroups::upload_group(
            io,
            transport,
            nv_rs_core::gpu::pmu_pmgr::UNIT_PMGR,
            gp106_pmgr::CLASS_I2C_DEVICE,
            gp106_pmgr::SS_OFF_I2C_DEVICE_SET,
            gp106_pmgr::SCRATCH_I2C_DEVICE_SET,
            &buf[..gp106_pmgr::SS_SIZE_I2C_DEVICE_SET],
            0x4c47_0270,
        )
        .map_err(errno)?;

        // 2. Class 0x26 (PWR_EQUATION).
        {
            let arr: &mut [u8; gp106_pmgr::SS_SIZE_PWR_EQUATION_SET] = (&mut buf
                [..gp106_pmgr::SS_SIZE_PWR_EQUATION_SET])
                .try_into()
                .map_err(|_| -22)?;
            gp106_pmgr::serialize_pmgr_pwr_equation_group_from_rom(rom, pointers, arr).map_err(
                |e| {
                    io.note(0x4c47_0278, e.status().0);
                    errno(e.status())
                },
            )?;
            io.note(0x4c47_0278, 0);
            io.note(0x4c47_0279, arr.len() as u32);
            // High 32 bits of FNV-1a-64, a lightweight diagnostic for this upload.
            let hash = arr.iter().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| {
                (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
            });
            io.note(0x4c47_027a, (hash >> 32) as u32);
        }
        BoardGroups::upload_group(
            io,
            transport,
            nv_rs_core::gpu::pmu_pmgr::UNIT_PMGR,
            gp106_pmgr::CLASS_PWR_EQUATION,
            gp106_pmgr::SS_OFF_PWR_EQUATION_SET,
            gp106_pmgr::SCRATCH_PWR_EQUATION_SET,
            &buf[..gp106_pmgr::SS_SIZE_PWR_EQUATION_SET],
            0x4c47_0271,
        )
        .map_err(|status| {
            io.note(0x4c47_027b, status.0);
            errno(status)
        })?;

        // 3. Class 0x27 (PWR_DEVICE).
        {
            let arr: &mut [u8; gp106_pmgr::SS_SIZE_PWR_DEVICE_SET] = (&mut buf
                [..gp106_pmgr::SS_SIZE_PWR_DEVICE_SET])
                .try_into()
                .map_err(|_| -22)?;
            gp106_pmgr::serialize_pmgr_pwr_device_group_from_rom(rom, pointers, ina, arr)
                .map_err(|e| errno(e.status()))?;
        }
        BoardGroups::upload_group(
            io,
            transport,
            nv_rs_core::gpu::pmu_pmgr::UNIT_PMGR,
            gp106_pmgr::CLASS_PWR_DEVICE,
            gp106_pmgr::SS_OFF_PWR_DEVICE_SET,
            gp106_pmgr::SCRATCH_PWR_DEVICE_SET,
            &buf[..gp106_pmgr::SS_SIZE_PWR_DEVICE_SET],
            0x4c47_0272,
        )
        .map_err(errno)?;

        // 4. Class 0x28 (PWR_CHANNEL + PWR_CHRELATIONSHIP).
        let (chan_mask, total_mask) = {
            let arr: &mut [u8; gp106_pmgr::SS_SIZE_PWR_CHANNEL_SET] = (&mut buf
                [..gp106_pmgr::SS_SIZE_PWR_CHANNEL_SET])
                .try_into()
                .map_err(|_| -22)?;
            gp106_pmgr::serialize_pmgr_pwr_channel_group_from_rom(rom, pointers, arr)
                .map_err(|e| errno(e.status()))?
        };
        BoardGroups::upload_group(
            io,
            transport,
            nv_rs_core::gpu::pmu_pmgr::UNIT_PMGR,
            gp106_pmgr::CLASS_PWR_CHANNEL,
            gp106_pmgr::SS_OFF_PWR_CHANNEL_SET,
            gp106_pmgr::SCRATCH_PWR_CHANNEL_SET,
            &buf[..gp106_pmgr::SS_SIZE_PWR_CHANNEL_SET],
            0x4c47_0273,
        )
        .map_err(errno)?;

        // 5. op = 4 (GPIO_INIT_CFG).
        {
            let rpc: &mut [u8; gp106_pmgr::RPC_SIZE_GPIO_INIT_CFG] = (&mut buf
                [..gp106_pmgr::RPC_SIZE_GPIO_INIT_CFG])
                .try_into()
                .map_err(|_| -22)?;
            gp106_pmgr::build_gpio_init_cfg_rpc_from_rom(rom, rpc)
                .map_err(|e| errno(e.status()))?;
            let status = transport
                .execute_with_scratch(io, Queue::Low, rpc, 0)
                .map_err(errno)?;
            io.note(0x4c47_0274, status.0);
            if status != NvStatus::OK {
                return Err(errno(status));
            }
        }

        Ok(PowerMonitor {
            status_buf: ImageBuffer::allocate(gp106_pmgr::SS_SIZE_PWR_MONITOR_STATUS)?,
            chan_mask,
            total_mask,
            loaded: false,
        })
    }

    #[inline(never)]
    fn load_gp106_power(
        io: &mut PmuIo<'_, '_>,
        transport: &mut pmu_fbq::Transport,
        power: &mut PowerMonitor,
    ) -> Result<(), i32> {
        use pmu_fbq::Queue;
        // 6. op = 2 (PMGR_LOAD, patch_mask = 0).
        {
            let mut load = gp106_pmgr::build_pmgr_load_rpc();
            let status = transport
                .execute_with_scratch(io, Queue::Low, &mut load, 0)
                .map_err(errno)?;
            io.note(0x4c47_0275, status.0);
            if status != NvStatus::OK {
                return Err(errno(status));
            }
        }

        power.loaded = true;
        if let Some(mw) = Self::poll_gp106_power_inner(io, transport, power).map_err(|status| {
            io.note(0x4c47_027c, status.0);
            errno(status)
        })? {
            io.note(0x4c47_0276, mw);
        }
        Ok(())
    }

    #[inline(never)]
    fn poll_gp106_power_inner(
        io: &mut PmuIo<'_, '_>,
        transport: &mut pmu_fbq::Transport,
        power: &mut PowerMonitor,
    ) -> Result<Option<u32>, NvStatus> {
        use pmu_fbq::{Io, Queue};
        let buf: &mut [u8; gp106_pmgr::SS_SIZE_PWR_MONITOR_STATUS] = power
            .status_buf
            .bytes_mut()
            .try_into()
            .map_err(|_| NvStatus::INVALID_ARGUMENT)?;
        gp106_pmgr::init_pwr_monitor_get_status_buf(power.chan_mask, buf);
        io.surface_write(gp106_pmgr::SS_OFF_PWR_MONITOR_STATUS, buf)?;
        let mut rpc = gp106_pmgr::build_pwr_monitor_get_status_rpc();
        let status = transport.execute_with_scratch(
            io,
            Queue::Low,
            &mut rpc,
            gp106_pmgr::SCRATCH_PWR_MONITOR_STATUS,
        )?;
        if status != NvStatus::OK {
            return Err(status);
        }
        io.surface_read(gp106_pmgr::SS_OFF_PWR_MONITOR_STATUS, buf)?;
        Ok(gp106_pmgr::parse_pwr_monitor_get_status_mw(
            buf,
            power.total_mask,
        ))
    }

    #[inline(never)]
    pub(super) fn poll_gp106_power(
        &mut self,
        aperture: &mut Aperture<'_>,
        power: &mut PowerMonitor,
    ) -> Option<u32> {
        let mut io = PmuIo {
            aperture,
            framebuffer: self.framebuffer,
            tables: &[],
            saved_gating: self.gating,
            clock: LinuxClock,
            pmgr_trace: None,
            trace_power_rollback: false,
        };
        Self::poll_gp106_power_inner(&mut io, &mut self.transport, power)
            .ok()
            .flatten()
    }

    #[inline(never)]
    pub(super) fn stop_gp106_power(&mut self, aperture: &mut Aperture<'_>, power: PowerMonitor) {
        if !power.loaded || self.reset_on_stop {
            return;
        }
        use pmu_fbq::Queue;
        let mut io = PmuIo {
            aperture,
            framebuffer: self.framebuffer,
            tables: &[],
            saved_gating: self.gating,
            clock: LinuxClock,
            pmgr_trace: None,
            trace_power_rollback: false,
        };
        let mut unload = gp106_pmgr::build_pmgr_unload_rpc();
        if let Ok(status) = self
            .transport
            .execute_with_scratch(&mut io, Queue::Low, &mut unload, 0)
        {
            io.note(0x4c47_0277, status.0);
        }
    }

    /// Best-effort reverse-order restore of GP106 FLL clocks then logic-rail
    /// voltage to the pre-boost `baseline` snapshot on `configure_runtime_clock`
    /// failure (580's reverse order: clocks first, then voltage).
    #[inline(never)]
    fn restore_gp106_baseline(
        io: &mut PmuIo<'_, '_>,
        transport: &mut pmu_fbq::Transport,
        baseline: &[u32; 10],
    ) {
        if transport.has_failed() {
            io.note(0x4c47_01ff, INVALID_STATE.0);
            return;
        }
        let Ok(mut packet_buf) = ImageBuffer::allocate(gp107_clock_transition::REQUEST_BYTES)
        else {
            io.note(0x4c47_01ff, NvStatus::INSUFFICIENT_RESOURCES.0);
            return;
        };
        let Ok(packet): Result<&mut [u8; gp107_clock_transition::REQUEST_BYTES], _> =
            packet_buf.bytes_mut().try_into()
        else {
            return;
        };
        let vid_period = baseline[0] & 0x0fff;
        let vid_duty = baseline[1] & 0x0fff;
        let baseline_uv = if vid_period != 0 && vid_duty <= vid_period {
            300_000 + (vid_duty as u64 * 1_000_000 / vid_period as u64) as u32
        } else {
            io.note(0x4c47_01ff, 2);
            return;
        };
        let rail = LogicRail {
            target_uv: baseline_uv,
            minimum_uv: baseline_uv,
        };
        let fll_khz = |word: u32| -> u32 {
            let coeff = (word >> 4) & 0x1ff;
            if coeff == 0 {
                0
            } else {
                (u64::from(coeff) * 405 / 16) as u32 * 1000
            }
        };
        let clocks = FllClocks {
            gpc_khz: fll_khz(baseline[3]),
            xbar_khz: fll_khz(baseline[7]),
            sys_khz: fll_khz(baseline[9]),
        };
        if clocks.gpc_khz != 0 && clocks.xbar_khz != 0 && clocks.sys_khz != 0 {
            let point = OperatingPoint { clocks, rail };
            if let Err(status) = BoardGroups::request_fll(io, transport, point, false, packet) {
                io.note(0x4c47_01ff, 0x0100_0000 | (status.0 & 0xff_ffff));
                return;
            }
        }
        if let Err(status) = BoardGroups::set_logic_voltage(io, transport, rail, packet) {
            io.note(0x4c47_01ff, 0x0200_0000 | (status.0 & 0xff_ffff));
            return;
        }
        io.note(0x4c47_01ff, 0);
    }

    #[inline(never)]
    fn configure_runtime_clock(
        io: &mut PmuIo<'_, '_>,
        transport: &mut pmu_fbq::Transport,
        board: &BoardGroups,
        vfe_touched: &mut bool,
        _hardware_touched: &mut bool,
        (power_gpu_id, power): (Option<u32>, &mut Option<PowerMonitor>),
    ) -> Result<RuntimeClock, StartError> {
        let tables = board.load_tables(io, transport, |io, transport| {
            if let Some(gpu_id) = power_gpu_id {
                *power = Some(
                    Self::stage_gp106_power(io, transport, gpu_id).map_err(StartError::Power)?,
                );
            }
            Ok(())
        })?;
        // LOAD follows the clock tables, before enabling our runtime clock
        // control. A power failure must not require clock RPCs to roll back.
        if let Some(power) = power.as_mut() {
            Self::load_gp106_power(io, transport, power).map_err(StartError::Power)?;
        }
        let mut status =
            ImageBuffer::allocate(gp107_clock_points::STATUS_BYTES).map_err(StartError::Init)?;
        gp107_clock_points::serialize_status(tables.points, status.bytes_mut())
            .map_err(clock_init_error)?;
        *vfe_touched = true;
        BoardGroups::set_vfe_active(io, transport, true).map_err(clock_init_error)?;
        Self::apply_runtime_clock(io, transport, board, &tables, status.bytes_mut())
            .map_err(clock_init_error)
    }

    #[inline(never)]
    fn apply_runtime_clock(
        io: &mut PmuIo<'_, '_>,
        transport: &mut pmu_fbq::Transport,
        board: &BoardGroups,
        tables: &ClockTables<'_>,
        status: &mut [u8],
    ) -> Result<RuntimeClock, NvStatus> {
        BoardGroups::read_clock_curve(io, transport, status)?;
        let point = BoardGroups::note_operating_point(io, tables, tables.fll, status)?;
        let vid = gp107_voltage::ThermalVid::from_groups(board.voltage.bytes()).inspect_err(|s| {
            if tables.is_gp106 {
                io.note(0x4c47_01f6, s.0);
            }
        })?;
        vid.expected_duty(point.rail.target_uv).inspect_err(|s| {
            if tables.is_gp106 {
                io.note(0x4c47_01f6, 0x0100_0000 | (s.0 & 0xff_ffff));
            }
        })?;
        let (duty, initial_uv) = BoardGroups::read_vid(io, &vid).inspect_err(|s| {
            if tables.is_gp106 {
                io.note(0x4c47_01f7, s.0);
            }
        })?;
        let initial =
            BoardGroups::read_fll_requests_checked(io, tables.fll, tables.is_gp106)?;
        let logic_uv = BoardGroups::read_logic_voltage(io, transport).inspect_err(|s| {
            if tables.is_gp106 {
                io.note(0x4c47_01f9, s.0);
            }
        })?;
        if initial_uv != logic_uv
            || initial_uv < point.rail.minimum_uv
            || initial_uv >= point.rail.target_uv
            || initial.gpc_khz >= point.clocks.gpc_khz
            || initial.xbar_khz > point.clocks.xbar_khz
            || initial.sys_khz > point.clocks.sys_khz
        {
            if tables.is_gp106 {
                io.note(0x4c47_01fa, initial_uv);
                io.note(0x4c47_01fb, initial.gpc_khz);
            }
            return Err(INVALID_STATE);
        }
        let baseline = OperatingPoint {
            clocks: initial,
            rail: LogicRail {
                target_uv: initial_uv,
                minimum_uv: initial_uv,
            },
        };
        if vid.expected_duty(initial_uv)? != duty {
            if tables.is_gp106 {
                io.note(0x4c47_01f7, duty);
            }
            return Err(INVALID_STATE);
        }
        let levels = if tables.is_gp106 {
            gp107_clock_pstate::ClockPstates::from_rom_translated(
                tables.rom,
                tables.pointers,
                gp107_clock_pstate::VpstateHeaderVersion::Len0x10,
            )
            .inspect_err(|s| io.note(0x4c47_01fc, s.0))?
        } else {
            gp107_clock_pstate::ClockPstates::from_rom(tables.rom)?
        };
        let thermal_guard = if tables.is_gp106 {
            let provider = tables.therm_provider.ok_or_else(|| {
                io.note(0x4c47_01fd, INVALID_STATE.0);
                INVALID_STATE
            })?;
            let guard = gp106_therm::ThermalGuard::arm(provider)
                .inspect_err(|s| io.note(0x4c47_01fd, s.0))?;
            io.note(0x4c47_01f3, 1);
            Some(guard)
        } else {
            None
        };
        RuntimeClock::allocate(
            tables.fll,
            vid,
            baseline,
            point,
            levels.highest_target(),
            thermal_guard,
        )
        .inspect_err(|s| {
            if tables.is_gp106 {
                io.note(0x4c47_01fe, s.0);
            }
        })
    }

    #[inline(never)]
    pub(super) fn stop_runtime_clock(
        &mut self,
        aperture: &mut Aperture<'_>,
        clock: &mut RuntimeClock,
    ) -> Result<(), i32> {
        let mut io = PmuIo {
            aperture,
            framebuffer: self.framebuffer,
            tables: &[],
            saved_gating: self.gating,
            clock: LinuxClock,
            pmgr_trace: None,
            trace_power_rollback: false,
        };
        let is_gp106 = clock.data().thermal_guard.is_some();
        clock
            .data()
            .hardware
            .restore(&mut io, &mut self.transport)
            .map_err(errno)?;
        if is_gp106 {
            io.note(0x4c47_01f3, 0);
        }
        BoardGroups::set_vfe_active(&mut io, &mut self.transport, false).map_err(errno)
    }

    #[inline(never)]
    pub(super) fn service_runtime_clock(
        &mut self,
        aperture: &mut Aperture<'_>,
        clock: &mut RuntimeClock,
        request: Option<[u32; 5]>,
    ) -> Result<(), NvStatus> {
        let clock = clock.data();
        let mut io = PmuIo {
            aperture,
            framebuffer: self.framebuffer,
            tables: &[],
            saved_gating: self.gating,
            clock: LinuxClock,
            pmgr_trace: None,
            trace_power_rollback: false,
        };
        if let Some(guard) = clock.thermal_guard.as_mut() {
            if guard.is_tripped() {
                let _ = clock.hardware.restore(&mut io, &mut self.transport);
                return Err(INVALID_STATE);
            }
            match io.register(guard.register()) {
                Ok(raw) => match guard.sample(raw) {
                    gp106_therm::ThermalSample::Ok(_) | gp106_therm::ThermalSample::NotReady => {}
                    gp106_therm::ThermalSample::Trip(temp_c) => {
                        io.note(0x4c47_01f3, 2);
                        io.note(0x4c47_01f4, temp_c as u32);
                        let _ = clock.hardware.restore(&mut io, &mut self.transport);
                        return Err(INVALID_STATE);
                    }
                    gp106_therm::ThermalSample::Fault(status) => {
                        io.note(0x4c47_01f3, 3);
                        io.note(0x4c47_01f4, status.0);
                        let _ = clock.hardware.restore(&mut io, &mut self.transport);
                        return Err(status);
                    }
                },
                Err(status) => {
                    guard.trip();
                    io.note(0x4c47_01f3, 3);
                    io.note(0x4c47_01f4, status.0);
                    let _ = clock.hardware.restore(&mut io, &mut self.transport);
                    return Err(status);
                }
            }
        }
        if request.is_none() && clock.hardware.has_pending_rollback() {
            return clock.hardware.retry_rollback(&mut io, &mut self.transport);
        }
        let result = {
            let mut policy = RuntimeClockPolicy {
                io: &mut io,
                transport: &mut self.transport,
                hardware: &mut clock.hardware,
            };
            if let Some([client, handle, flags, duration, _]) = request {
                let existing = clock.owners.iter().position(|slot| {
                    slot.as_ref()
                        .is_some_and(|owner| owner.client == client && owner.handle == handle)
                });
                let index = match existing {
                    Some(index) => index,
                    None if (flags, duration)
                        == (gp107_boost::ACQUIRE_CUDA, gp107_boost::PERMANENT) =>
                    {
                        let owner = Some(BoostOwner {
                            client,
                            handle,
                            state: gp107_boost::Owner::default(),
                        });
                        if let Some(index) = clock.owners.iter().position(Option::is_none) {
                            clock.owners.as_mut_slice()[index] = owner;
                            index
                        } else {
                            clock
                                .owners
                                .push(owner)
                                .ok_or(NvStatus::INSUFFICIENT_RESOURCES)?
                        }
                    }
                    None => {
                        return clock.boost.control(
                            &mut gp107_boost::Owner::default(),
                            &mut policy,
                            flags,
                            duration,
                        );
                    }
                };
                let slot = &mut clock.owners.as_mut_slice()[index];
                let owner = &mut slot.as_mut().ok_or(INVALID_STATE)?.state;
                let res = clock.boost.control(owner, &mut policy, flags, duration);
                if owner.is_empty() {
                    *slot = None;
                }
                res
            } else {
                clock.boost.tick(&mut policy).map(|_| ())
            }
        };
        if let Err(err) = result {
            if let Some(guard) = clock.thermal_guard.as_mut() {
                guard.trip();
                io.note(0x4c47_01f3, 3);
                io.note(0x4c47_01f5, err.0);
                let _ = clock.hardware.restore(&mut io, &mut self.transport);
            }
        }
        result
    }

    #[inline(never)]
    pub(super) fn start_graphics(&mut self, aperture: &mut Aperture<'_>) -> Result<(), i32> {
        if !self.transport.region_sent() {
            return Err(-5);
        }
        let mut io = PmuIo {
            aperture,
            framebuffer: self.framebuffer,
            tables: &[],
            saved_gating: self.gating,
            clock: LinuxClock,
            pmgr_trace: None,
            trace_power_rollback: false,
        };
        for (index, falcon) in [pmu_fbq::FALCON_FECS, pmu_fbq::FALCON_GPCCS]
            .into_iter()
            .enumerate()
        {
            let mut request = pmu_fbq::bootstrap_request(falcon, true);
            let status = self
                .transport
                .execute(&mut io, &mut request)
                .map_err(errno)?;
            io.note(0x4c47_0189 + index as u32, status.0);
            if status != NvStatus::OK {
                return Err(errno(status));
            }
        }
        Ok(())
    }

    #[inline(never)]
    pub(super) fn stop(&mut self, aperture: &mut Aperture<'_>) -> Result<(), i32> {
        let mut io = PmuIo {
            aperture,
            framebuffer: self.framebuffer,
            tables: &[],
            saved_gating: self.gating,
            clock: LinuxClock,
            pmgr_trace: None,
            trace_power_rollback: self.trace_power_rollback,
        };
        io.stop(&mut self.transport, self.reset_on_stop)
            .map_err(|status| {
                io.note(0x4c47_00d3, status.0);
                errno(status)
            })?;
        self.transport.shut_down();
        Ok(())
    }
}

impl RuntimeClock {
    pub(super) fn destroy(&mut self, client: u32, handle: u32) -> Result<(), NvStatus> {
        let clock = self.data();
        let existing = clock.owners.iter().position(|slot| {
            slot.as_ref()
                .is_some_and(|owner| owner.client == client && owner.handle == handle)
        });
        if let Some(index) = existing {
            let slot = &mut clock.owners.as_mut_slice()[index];
            clock
                .boost
                .destroy(&mut slot.as_mut().ok_or(INVALID_STATE)?.state)?;
            *slot = None;
        }
        Ok(())
    }

    pub(super) fn has_pending_rollback(&mut self) -> bool {
        self.data().hardware.has_pending_rollback()
    }

    #[inline(never)]
    fn allocate(
        fll: &[u8],
        vid: gp107_voltage::ThermalVid,
        baseline: OperatingPoint,
        peak: OperatingPoint,
        highest_target: u32,
        thermal_guard: Option<gp106_therm::ThermalGuard>,
    ) -> Result<Self, NvStatus> {
        let allocation =
            |bytes| ImageBuffer::allocate(bytes).map_err(|_| NvStatus::INSUFFICIENT_RESOURCES);
        let packet = allocation(gp107_clock_transition::REQUEST_BYTES)?;
        let mut fll_group = allocation(fll.len())?;
        for (byte, source) in fll_group.bytes_mut().iter_mut().zip(fll) {
            *byte = core::hint::black_box(*source);
        }
        let storage = allocation(core::mem::size_of::<RuntimeClockData>())?;
        let data = storage.ptr.as_ptr().cast::<RuntimeClockData>();
        // The zeroed kernel allocation provides the alignment of all fields.
        // Initialize in place to avoid copying the aggregate in kernel code.
        unsafe {
            let hardware = core::ptr::addr_of_mut!((*data).hardware);
            core::ptr::addr_of_mut!((*hardware).fll).write(fll_group);
            core::ptr::addr_of_mut!((*hardware).vid).write(vid);
            core::ptr::addr_of_mut!((*hardware).baseline).write(baseline);
            core::ptr::addr_of_mut!((*hardware).peak).write(peak);
            core::ptr::addr_of_mut!((*hardware).highest_target).write(highest_target);
            core::ptr::addr_of_mut!((*hardware).is_gp106).write(thermal_guard.is_some());
            core::ptr::addr_of_mut!((*hardware).voltage_changed).write(false);
            core::ptr::addr_of_mut!((*hardware).clock_changed).write(false);
            core::ptr::addr_of_mut!((*hardware).raised).write(false);
            core::ptr::addr_of_mut!((*hardware).fll_restore_accepted).write(false);
            core::ptr::addr_of_mut!((*hardware).voltage_restore_accepted).write(false);
            core::ptr::addr_of_mut!((*hardware).rollback_retries).write(0);
            core::ptr::addr_of_mut!((*hardware).packet).write(packet);
            core::ptr::addr_of_mut!((*data).boost).write(gp107_boost::State::default());
            core::ptr::addr_of_mut!((*data).owners).write(KernelVec::new());
            core::ptr::addr_of_mut!((*data).thermal_guard).write(thermal_guard);
        }
        Ok(Self { storage })
    }

    fn data(&mut self) -> &mut RuntimeClockData {
        unsafe { &mut *self.storage.ptr.as_ptr().cast::<RuntimeClockData>() }
    }
}

impl Drop for RuntimeClock {
    fn drop(&mut self) {
        let data = self.data();
        data.owners.clear_and_free();
        unsafe { core::ptr::drop_in_place(data) }
    }
}

impl ClockHardware {
    fn raise(
        &mut self,
        io: &mut PmuIo<'_, '_>,
        transport: &mut pmu_fbq::Transport,
    ) -> Result<(), NvStatus> {
        if self.raised {
            return Ok(());
        }
        self.restore(io, transport)?;
        let packet: &mut [u8; gp107_clock_transition::REQUEST_BYTES] = self
            .packet
            .bytes_mut()
            .try_into()
            .map_err(|_| INVALID_STATE)?;
        let (duty, actual_uv) = BoardGroups::read_vid(io, &self.vid)?;
        let clocks = BoardGroups::read_fll_requests_checked(io, self.fll.bytes(), self.is_gp106)?;
        if self.vid.expected_duty(actual_uv)? != duty
            || actual_uv != BoardGroups::read_logic_voltage(io, transport)?
            || actual_uv < self.peak.rail.minimum_uv
            || actual_uv >= self.peak.rail.target_uv
            || clocks.gpc_khz >= self.peak.clocks.gpc_khz
            || clocks.xbar_khz > self.peak.clocks.xbar_khz
            || clocks.sys_khz > self.peak.clocks.sys_khz
        {
            return Err(INVALID_STATE);
        }
        self.baseline = OperatingPoint {
            clocks,
            rail: LogicRail {
                target_uv: actual_uv,
                minimum_uv: actual_uv,
            },
        };
        io.note(0x4c47_01a6, duty);
        self.voltage_changed = true;
        let result = (|| {
            let raised = BoardGroups::set_verified_voltage(
                io,
                transport,
                &self.vid,
                self.peak.rail,
                packet,
            )?;
            io.note(0x4c47_01a7, raised);
            io.note(0x4c47_01aa, 1);
            self.clock_changed = true;
            BoardGroups::request_fll(io, transport, self.peak, true, packet)?;
            BoardGroups::verify_fll(io, self.fll.bytes(), self.peak.clocks, self.is_gp106)?;
            Ok(())
        })();
        if let Err(error) = result {
            self.restore(io, transport)?;
            return Err(error);
        }
        self.raised = true;
        io.note(0x4c47_01b3, self.peak.clocks.gpc_khz);
        Ok(())
    }

    fn has_pending_rollback(&self) -> bool {
        !self.raised && (self.clock_changed || self.voltage_changed)
    }

    #[inline(never)]
    fn retry_rollback(
        &mut self,
        io: &mut PmuIo<'_, '_>,
        transport: &mut pmu_fbq::Transport,
    ) -> Result<(), NvStatus> {
        if transport.has_failed() || self.rollback_retries == LIVE_ROLLBACK_RETRIES {
            return Err(INVALID_STATE);
        }
        self.rollback_retries += 1;
        io.note(0x4c47_01bd, u32::from(self.rollback_retries));
        self.restore(io, transport)
    }

    #[inline(never)]
    fn restore(
        &mut self,
        io: &mut PmuIo<'_, '_>,
        transport: &mut pmu_fbq::Transport,
    ) -> Result<(), NvStatus> {
        if !self.voltage_changed && !self.clock_changed {
            return Ok(());
        }
        self.raised = false;
        if transport.has_failed() {
            io.note(0x4c47_01be, INVALID_STATE.0);
            return Err(INVALID_STATE);
        }
        let packet: &mut [u8; gp107_clock_transition::REQUEST_BYTES] = self
            .packet
            .bytes_mut()
            .try_into()
            .map_err(|_| INVALID_STATE)?;
        let fll_needed_restore = self.clock_changed;
        if fll_needed_restore {
            if !self.fll_restore_accepted {
                BoardGroups::request_fll(io, transport, self.baseline, false, packet)?;
                self.fll_restore_accepted = true;
            }
            BoardGroups::verify_fll(io, self.fll.bytes(), self.baseline.clocks, self.is_gp106)
                .inspect_err(|status| io.note(0x4c47_01b9, status.0))?;
            self.clock_changed = false;
            self.fll_restore_accepted = false;
            io.note(0x4c47_01ae, 1);
        }
        if self.voltage_changed {
            // A previous restore attempt may have reached the FLL baseline
            // before failing to lower the rail. Verify it is still there.
            if !fll_needed_restore {
                BoardGroups::verify_fll(io, self.fll.bytes(), self.baseline.clocks, self.is_gp106)
                    .inspect_err(|status| io.note(0x4c47_01b9, status.0))?;
            }
            let target = self.baseline.rail.target_uv;
            let duty = self.vid.expected_duty(target)?;
            if !self.voltage_restore_accepted {
                BoardGroups::set_logic_voltage(io, transport, self.baseline.rail, packet)
                    .inspect_err(|status| io.note(0x4c47_01ba, status.0))?;
                self.voltage_restore_accepted = true;
            }
            BoardGroups::verify_voltage(io, transport, &self.vid, duty, target)
                .inspect_err(|status| io.note(0x4c47_01bb, status.0))?;
            self.voltage_changed = false;
            self.voltage_restore_accepted = false;
            io.note(0x4c47_01a8, duty);
        }
        self.rollback_retries = 0;
        Ok(())
    }
}

struct RuntimeClockPolicy<'a, 'io, 'regs> {
    io: &'a mut PmuIo<'io, 'regs>,
    transport: &'a mut pmu_fbq::Transport,
    hardware: &'a mut ClockHardware,
}

impl gp107_boost::Policy for RuntimeClockPolicy<'_, '_, '_> {
    fn admit_cuda(&mut self) -> Result<gp107_boost::Admission, NvStatus> {
        // The supported GP107 policy exposes one board-derived boost point.
        Ok(gp107_boost::Admission {
            cuda_selector: 0x13,
            highest_target: self.hardware.highest_target,
        })
    }

    fn acquire_cuda(&mut self, _target: u32) -> Result<(), NvStatus> {
        self.hardware.raise(self.io, self.transport)
    }

    fn update_demand(&mut self, demand: gp107_boost::Demand) -> Result<(), NvStatus> {
        if demand.highest_target.is_some() {
            self.hardware.raise(self.io, self.transport)
        } else {
            self.hardware.restore(self.io, self.transport)
        }
    }
}

#[derive(Default)]
struct PmgrTrace {
    iterations: u32,
    // Last reply-shaped envelope and notification, including malformed ones.
    reply: Option<(u32, u32)>,
}

struct PmuIo<'a, 'b> {
    aperture: &'a mut Aperture<'b>,
    framebuffer: Framebuffer,
    tables: &'a [u8],
    saved_gating: [u32; GATING_REGISTERS.len()],
    clock: LinuxClock,
    pmgr_trace: Option<PmgrTrace>,
    trace_power_rollback: bool,
}

impl PmuIo<'_, '_> {
    fn note(&self, stage: u32, value: u32) {
        unsafe { nv_rs_bringup_note(self.aperture.guard.pci_token(), stage, value) }
    }

    fn pmgr_step(&self, step: u32, value: u32) {
        self.note(0x4c47_0289, step);
        self.note(0x4c47_028a, value);
    }

    #[inline(never)]
    fn pmgr_wait_snapshot(&mut self, count: u32) {
        self.note(0x4c47_028b, count);
        for register in [
            pmu_irq_service::IRQSTAT,
            pmu_irq_service::IRQMASK,
            pmu_irq_service::IRQDEST,
            pmu_ls_start::CPUCTL,
            PMU + 0x040,
            pmu_irq_service::MAILBOX0,
            pmu_irq_service::EXTERNAL_ERROR,
            pmu_fbq::MSGQ_HEAD,
            pmu_fbq::MSGQ_TAIL,
        ] {
            pmgr_diag_read(self.aperture.guard, register);
        }
    }

    #[inline(never)]
    fn pmgr_mask_snapshot(&mut self, stage: u32, result: Result<(), NvStatus>) {
        self.note(0x4c47_02a6, stage);
        self.note(0x4c47_02a7, result.err().map_or(0, |status| status.0));
        for register in [
            pmu_irq_service::IRQSTAT,
            pmu_irq_service::IRQMASK,
            pmu_ls_start::IDLESTATE,
        ] {
            pmgr_diag_read(self.aperture.guard, register);
        }
    }

    fn register(&mut self, offset: u32) -> Result<u32, NvStatus> {
        self.aperture.guard.read(offset).map_err(|_| IO_ERROR)
    }

    fn write_register(&mut self, offset: u32, value: u32) -> Result<(), NvStatus> {
        self.aperture
            .guard
            .write(offset, value)
            .map_err(|_| IO_ERROR)
    }

    fn now(&mut self) -> Result<u64, NvStatus> {
        Ok(self.clock.monotonic_ns())
    }

    fn timeout(&mut self, started: u64) -> Result<NvStatus, NvStatus> {
        if self.clock.monotonic_ns().wrapping_sub(started) >= DEADLINE_NS {
            Ok(pmu_ls_start::TIMEOUT)
        } else {
            Ok(NvStatus::OK)
        }
    }

    fn stop(&mut self, transport: &mut pmu_fbq::Transport, reset: bool) -> Result<(), NvStatus> {
        if transport.is_ready() && !reset {
            self.detach(transport)?;
        } else {
            self.stop_partial_start()?;
        }
        for (register, value) in GATING_REGISTERS.into_iter().zip(self.saved_gating) {
            self.write_register(register, value)?;
            if self.register(register)? != value {
                return Err(IO_ERROR);
            }
        }
        Ok(())
    }

    #[inline(never)]
    fn register_acr_region(&mut self, transport: &mut pmu_fbq::Transport) -> Result<(), NvStatus> {
        // _nv016743rm registers the WPR header at region 1, offset 0
        // before its first Falcon bootstrap request.
        let status = transport.register_region(self, (1, 0))?;
        self.note(0x4c47_0185, status.0);
        if status == NvStatus::OK {
            Ok(())
        } else {
            Err(status)
        }
    }

    #[inline(never)]
    fn bootstrap_sec2(&mut self, transport: &mut pmu_fbq::Transport) -> Result<(), NvStatus> {
        // _nv016743rm uses function 2 with reset set after registering the
        // signed WPR. The ACR owner resets SEC2 during rollback.
        let mut request = pmu_fbq::bootstrap_request(pmu_fbq::FALCON_SEC2, true);
        let status = transport.execute(self, &mut request)?;
        self.note(0x4c47_0186, status.0);
        if status != NvStatus::OK {
            return Err(status);
        }
        let cpuctl = self.register(SEC2 + 0x100)?;
        let sctl = self.register(SEC2 + 0x240)?;
        self.note(0x4c47_0187, cpuctl);
        self.note(0x4c47_0188, sctl);
        if sctl & 3 != 1 {
            return Err(INVALID_STATE);
        }
        Ok(())
    }

    #[inline(never)]
    fn wait_for_ltc_slices(&mut self) -> Result<(), NvStatus> {
        use nv_rs_core::gpu::pmu_level::{
            LTC_BASE, LTC_BROADCAST, LTC_COMMAND, LTC_COUNT, LTC_OBJECTS, LTC_SLICES,
            LTC_SLICE_STATUS, LTC_SLICE_STRIDE, LTC_STRIDE,
        };
        use super::{read_pri_status, wait_register};

        let guard = &mut *self.aperture.guard;
        let count = read_pri_status(guard, LTC_COUNT).map_err(|_| IO_ERROR)? & 0x1f;
        if count == 0 || count > LTC_OBJECTS {
            return Err(INVALID_STATE);
        }
        const CLEAN: u32 = 1;
        guard.write(LTC_BROADCAST + LTC_COMMAND, CLEAN).map_err(|_| IO_ERROR)?;
        for ltc in 0..count {
            let base = LTC_BASE + ltc * LTC_STRIDE;
            let slices = read_pri_status(guard, base + LTC_SLICES).map_err(|_| IO_ERROR)? >> 28;
            for slice in 0..slices {
                wait_register(guard, base + LTC_SLICE_STATUS + slice * LTC_SLICE_STRIDE,
                    |value| value & CLEAN == 0)
                    .map_err(|error| if error == -110 { pmu_ls_start::TIMEOUT } else { IO_ERROR })?;
            }
        }
        Ok(())
    }

    #[inline(never)]
    fn detach(&mut self, transport: &mut pmu_fbq::Transport) -> Result<(), NvStatus> {
        // The session owns the framebuffer range. Leave
        // the firmware transport available until it acknowledges detach.
        self.flush_instance()?;
        // GP107 selects gp102_ltc, which uses gf100_ltc_flush in Nouveau.
        self.write_register(LTC_FLUSH, 1)?;
        super::wait_register(self.aperture.guard, LTC_FLUSH, |value| value & 3 == 0).map_err(
            |error| {
                if error == -110 {
                    pmu_ls_start::TIMEOUT
                } else {
                    IO_ERROR
                }
            },
        )?;
        self.wait_for_ltc_slices()?;
        if !pmu_unload::detach(self, transport)? {
            return Err(INVALID_STATE);
        }
        self.note(0x4c47_0182, 1);
        self.write_register(pmu_ls_start::IRQMCLR, pmu_unload::MESSAGE_INTERRUPT)?;
        // The firmware can still be retiring its last access after sending
        // the detach event. Keep its mapping until both checks settle.
        for (register, mask) in [
            (pmu_irq_service::IRQMASK, pmu_unload::MESSAGE_INTERRUPT),
            (pmu_ls_start::IDLESTATE, 0xffff),
        ] {
            super::wait_register(self.aperture.guard, register, |value| value & mask == 0)
                .map_err(|error| {
                    if error == -110 {
                        pmu_ls_start::TIMEOUT
                    } else {
                        IO_ERROR
                    }
                })?;
        }
        let status = pmu_ls_start::unbind(
            self,
            &pmu_ls_start::UnbindInputs {
                gpu_917: false,
                gpu_918: 0,
                gpu_926: false,
                falcon_3af: false,
                mode: 1,
            },
        )?;
        if status != NvStatus::OK {
            return Err(status);
        }
        if self.register(pmu_ls_start::REG_10A050)? != 0 {
            return Err(INVALID_STATE);
        }
        self.note(0x4c47_0183, 1);
        Ok(())
    }

    fn stop_partial_start(&mut self) -> Result<(), NvStatus> {
        // The session owns the Falcon. Mask host delivery and reset while
        // every address the Falcon could reach remains reserved.
        let trace = self.trace_power_rollback;
        if trace {
            self.pmgr_mask_snapshot(0x01, Ok(()));
        }
        let masked = self.write_register(pmu_ls_start::IRQMCLR, pmu_ls_start::IRQMCLR_ALL);
        if trace {
            self.pmgr_mask_snapshot(0x02, masked);
        }
        let reset = reset_falcon_traced(self.aperture.guard, PMU, trace).map_err(|error| {
            if error == -110 {
                pmu_ls_start::TIMEOUT
            } else {
                IO_ERROR
            }
        });
        masked.and(reset)?;
        if trace {
            self.pmgr_mask_snapshot(0x09, Ok(()));
        }
        let masked = self.write_register(pmu_ls_start::IRQMCLR, pmu_ls_start::IRQMCLR_ALL);
        if trace {
            self.pmgr_mask_snapshot(0x0a, masked);
        }
        masked?;
        let irq_mask = super::read_pri_status(self.aperture.guard, pmu_irq_service::IRQMASK)
            .map_err(|_| IO_ERROR)?;
        let idle = super::read_pri_status(self.aperture.guard, pmu_ls_start::IDLESTATE)
            .map_err(|_| IO_ERROR)?;
        if irq_mask & pmu_ls_start::IRQMCLR_ALL != 0 || idle & 0xffff != 0 {
            self.note(0x4c47_00d4, irq_mask);
            self.note(0x4c47_00d5, idle);
            return Err(INVALID_STATE);
        }
        Ok(())
    }

    fn flush_instance(&mut self) -> Result<(), NvStatus> {
        // Drain CPU writes through PRAMIN before asking the GPU to flush its
        // bus. NVIDIA's _nv052304rm also flushes the GPU bus before binding the
        // PMU instance, so the Falcon sees the published framebuffer words.
        fence(Ordering::SeqCst);
        self.aperture
            .read(self.framebuffer.instance + 0x200)
            .map_err(|_| IO_ERROR)?;
        self.write_register(BUS_FLUSH, 1)?;
        super::wait_register(self.aperture.guard, BUS_FLUSH, |value| value & 3 == 0).map_err(
            |error| {
                if error == -110 {
                    pmu_ls_start::TIMEOUT
                } else {
                    IO_ERROR
                }
            },
        )?;
        Ok(())
    }
}

impl nv_rs_core::gpu::registers::RegisterIo for PmuIo<'_, '_> {
    fn read32(&mut self, offset: u32) -> Result<u32, NvStatus> {
        self.register(offset)
    }

    fn write32(&mut self, offset: u32, value: u32) -> Result<(), NvStatus> {
        self.write_register(offset, value)
    }
}

impl gr_level::FuseDiagnostics for PmuIo<'_, '_> {
    fn jtag_asserted(&mut self) -> Result<(), NvStatus> {
        self.note(0x4c47_00d9, 1);
        Ok(())
    }
}

impl pmu_ls_start::Io for PmuIo<'_, '_> {
    type Timeout = u64;

    fn read32(&mut self, offset: u32) -> Result<u32, NvStatus> {
        self.register(offset)
    }

    fn write32(&mut self, offset: u32, value: u32) -> Result<(), NvStatus> {
        self.write_register(offset, value)
    }

    fn timeout_start(&mut self) -> Result<Self::Timeout, NvStatus> {
        self.now()
    }

    fn timeout_check(&mut self, started: &mut u64, _line: u32) -> Result<NvStatus, NvStatus> {
        self.timeout(*started)
    }

    fn gpu_section(&mut self, _begin: bool) -> Result<(), NvStatus> {
        // The caller holds the register lease throughout the operation.
        Ok(())
    }

    fn feature_state(&mut self, feature: u32, engine: u32) -> Result<u32, NvStatus> {
        if engine != pmu_ls_start::PMU_ENGINE {
            return Err(NvStatus::NOT_SUPPORTED);
        }
        // NVIDIA's GP107 driver reapplies the enabled profiles on each reset and after
        // start. The session has no persistent RM policy object.
        if matches!(
            feature,
            pmu_ls_start::FEATURE_FIRST | pmu_ls_start::FEATURE_SECOND
        ) {
            Ok(0)
        } else {
            Err(NvStatus::NOT_SUPPORTED)
        }
    }

    fn record_feature(&mut self, feature: u32, engine: u32, enabled: bool) -> Result<(), NvStatus> {
        if engine == pmu_ls_start::PMU_ENGINE
            && matches!(
                feature,
                pmu_ls_start::FEATURE_FIRST | pmu_ls_start::FEATURE_SECOND
            )
            && enabled
        {
            Ok(())
        } else {
            Err(NvStatus::NOT_SUPPORTED)
        }
    }

    fn vbios_slot_238(&mut self, _argument: u32) -> Result<u32, NvStatus> {
        Err(NvStatus::NOT_SUPPORTED)
    }

    fn gcx_slot_30(&mut self) -> Result<NvStatus, NvStatus> {
        Err(NvStatus::NOT_SUPPORTED)
    }

    fn page_size(&mut self, memory: pmu_ls_start::Memory) -> Result<NvStatus, NvStatus> {
        Ok(if memory == pmu_ls_start::Memory::Surface {
            NvStatus::OK
        } else {
            NvStatus::NOT_SUPPORTED
        })
    }

    fn address_space_map(
        &mut self,
        memory: pmu_ls_start::Memory,
    ) -> Result<Result<u64, NvStatus>, NvStatus> {
        if memory != pmu_ls_start::Memory::Surface {
            return Err(NvStatus::NOT_SUPPORTED);
        }
        write_image(
            self.aperture,
            self.framebuffer.instance + PAGE,
            self.tables
                .get(PAGE as usize..(2 * PAGE) as usize)
                .ok_or(INVALID_STATE)?,
        )
        .map_err(|_| IO_ERROR)?;
        Ok(Ok(gp107_pmu_init::SURFACE_VA))
    }

    fn instance_block_init(&mut self) -> Result<NvStatus, NvStatus> {
        write_image(
            self.aperture,
            self.framebuffer.instance,
            self.tables.get(..PAGE as usize).ok_or(INVALID_STATE)?,
        )
        .map_err(|_| IO_ERROR)?;
        Ok(NvStatus::OK)
    }

    fn bus_flush(&mut self) -> Result<(), NvStatus> {
        self.flush_instance()
    }

    fn surface_store_address(&mut self, address: u64) -> Result<bool, NvStatus> {
        if address != self.framebuffer.surface {
            return Err(NvStatus::INVALID_ARGUMENT);
        }
        write_image(
            self.aperture,
            self.framebuffer.instance + 2 * PAGE,
            self.tables
                .get((2 * PAGE) as usize..)
                .filter(|bytes| !bytes.is_empty())
                .ok_or(INVALID_STATE)?,
        )
        .map_err(|_| IO_ERROR)?;
        // The Falcon was bound before these directories and PTEs were
        // installed. Flush the CPU writes and invalidate this GP100 PDB
        // before the PMU can fetch or DMA through the new mapping.
        self.flush_instance()?;
        super::invalidate_context_table(
            self.aperture.guard,
            self.framebuffer.instance + PAGE,
            false,
        )
        .map_err(|error| {
            if error == -110 {
                pmu_ls_start::TIMEOUT
            } else {
                IO_ERROR
            }
        })?;
        write_image(
            self.aperture,
            address + pmu_ls_start::SURFACE_ADDRESS_OFFSET,
            &address.to_le_bytes(),
        )
        .map_err(|_| IO_ERROR)?;
        self.flush_instance()?;
        Ok(true)
    }

    fn clock_frequency_khz(&mut self) -> Result<Result<u32, NvStatus>, NvStatus> {
        pmu_level::clock_domain_13_khz(self, false, false)
    }

    fn fuse_slot_150(&mut self) -> Result<(NvStatus, bool), NvStatus> {
        pmu_level::fuse_slot_150(self, false, false, true)
    }

    fn state_dump(&mut self) -> Result<(), NvStatus> {
        self.note(0x4c47_00da, 1);
        Ok(())
    }
}

impl pmu_fbq::Io for PmuIo<'_, '_> {
    type Timeout = u64;

    fn read32(&mut self, offset: u32) -> Result<u32, NvStatus> {
        self.register(offset)
    }

    fn write32(&mut self, offset: u32, value: u32) -> Result<(), NvStatus> {
        self.write_register(offset, value)
    }

    fn surface_read(&mut self, offset: u32, out: &mut [u8]) -> Result<(), NvStatus> {
        if offset % 4 != 0
            || out.len() % 4 != 0
            || u64::from(offset) + out.len() as u64 > u64::from(gp107_pmu_init::SURFACE_BYTES)
        {
            return Err(NvStatus::INVALID_ARGUMENT);
        }
        super::read_snapshot(
            self.aperture,
            self.framebuffer.surface + u64::from(offset),
            out,
        )
        .map_err(|_| IO_ERROR)
    }

    fn surface_write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), NvStatus> {
        if offset % 4 != 0
            || bytes.len() % 4 != 0
            || u64::from(offset) + bytes.len() as u64 > u64::from(gp107_pmu_init::SURFACE_BYTES)
        {
            return Err(NvStatus::INVALID_ARGUMENT);
        }
        write_image(
            self.aperture,
            self.framebuffer.surface + u64::from(offset),
            bytes,
        )
        .map_err(|_| IO_ERROR)
    }

    fn surface_write_command(
        &mut self,
        offset: u32,
        header: &[u8; pmu_fbq::REQUEST_OFFSET as usize],
        request: &[u8],
    ) -> Result<(), NvStatus> {
        let length = header.len() + request.len();
        if length > pmu_fbq::COMMAND_ELEMENT as usize
            || request.len() % 4 != 0
            || u64::from(offset) + u64::from(pmu_fbq::COMMAND_ELEMENT)
                > u64::from(gp107_pmu_init::SURFACE_BYTES)
        {
            return Err(NvStatus::INVALID_ARGUMENT);
        }
        self.surface_write(offset, header)?;
        self.surface_write(offset + header.len() as u32, request)?;
        for remaining in (length as u32..pmu_fbq::COMMAND_ELEMENT).step_by(4) {
            let address = self.framebuffer.surface + u64::from(offset + remaining);
            self.aperture.write(address, 0).map_err(|_| IO_ERROR)?;
        }
        Ok(())
    }

    fn bus_flush(&mut self) -> Result<(), NvStatus> {
        self.flush_instance()
    }

    fn timeout_start(&mut self) -> Result<Self::Timeout, NvStatus> {
        self.now()
    }

    fn timeout_check(&mut self, started: &mut u64, _line: u32) -> Result<NvStatus, NvStatus> {
        self.timeout(*started)
    }

    fn interrupt_pass(&mut self) -> Result<bool, NvStatus> {
        // Poll the real Falcon interrupt under the exclusive register lease.
        // pmu_irq_service tests the local destination and mask before consuming it.
        Ok(self.register(pmu_irq_service::IRQSTAT)?
            & (pmu_irq_service::BIT_MESSAGE
                | pmu_irq_service::BIT_HALT
                | pmu_irq_service::BIT_EXTERNAL_ERROR)
            != 0)
    }

    fn init_done(&mut self) -> Result<(), NvStatus> {
        let magic = self
            .aperture
            .read(self.framebuffer.surface + BUILD_MAGIC_OFFSET)
            .map_err(|_| IO_ERROR)?;
        self.note(0x4c47_00db, magic);
        Ok(())
    }

    fn gpu_section(&mut self, _begin: bool) -> Result<(), NvStatus> {
        Ok(())
    }

    fn falcon_lookup(&mut self, _falcon: u32) -> Result<Option<bool>, NvStatus> {
        Err(NvStatus::NOT_SUPPORTED)
    }

    fn event_time(&mut self) -> Result<u32, NvStatus> {
        Ok(self.clock.monotonic_ns() as u32)
    }

    fn event(
        &mut self,
        _handler: Option<&'static pmu_events::Handler>,
        message: &[u8; pmu_fbq::MESSAGE_ELEMENT as usize],
    ) -> Result<NvStatus, NvStatus> {
        // The transport handles the detach completion. The probe owns no
        // other PMU clients and records their events without acting on them.
        self.note(
            0x4c47_0184,
            u32::from(message[5]) << 8 | u32::from(message[6]),
        );
        Ok(NvStatus::OK)
    }

    fn state_dump(&mut self, _kind: u32) -> Result<(), NvStatus> {
        Err(IO_ERROR)
    }

    fn halted(&mut self) -> Result<(), NvStatus> {
        Err(INVALID_STATE)
    }

    fn rpc_trace(&mut self, step: u32, value: u32) {
        if let Some(trace) = self.pmgr_trace.as_mut() {
            match step {
                0x01 => self.note(0x4c47_0288, value),
                0x03 => trace.reply = Some((value, 0)),
                0x04 => {
                    if let Some((_, notification)) = trace.reply.as_mut() {
                        *notification = value;
                    }
                }
                _ => self.pmgr_step(step, value),
            }
        }
    }

    fn rpc_wait_exit(&mut self, terminal: bool) {
        if let Some(trace) = self.pmgr_trace.as_mut() {
            trace.iterations = trace.iterations.saturating_add(1);
            let count = trace.iterations;
            if count == 1 || terminal {
                self.pmgr_wait_snapshot(count);
            }
        }
    }
}
