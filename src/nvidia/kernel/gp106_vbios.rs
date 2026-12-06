//! Lab-only, read-only GP106 VBIOS acquisition through the BAR0 PROM window
//! (module parameter `gp106_vbios_prom`, default off).
//!
//! The image is copied with `nv_rs_core::gpu::gp106_vbios::acquire` (580's
//! `_nv059933rm` source-3 branch, BAR0 reads only), handed to the C shim,
//! which keeps a private copy readable as
//! `/proc/driver/nvidia/gpus/<bdf>/vbios` (mode 0400), and parsed for the
//! thermal channel provider 580 uses for the GPU temperature. The image is
//! never used as the driver's VBIOS source and no register is written.
use crate::gpu::GpuLease;
use core::ffi::c_void;
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use nv_rs_core::gpu::chip_arch::ArchFamily;
use nv_rs_core::gpu::display_outputs::PascalEvoTopologyStore;
use nv_rs_core::gpu::rom_dcb_factory::{legacy_offset, ImageView};
use nv_rs_core::gpu::{gp106_therm, gp106_vbios, gp107_clock_thermal::ClockThermal, rom::PromSelection};
use nv_rs_core::gpu::RuntimeVariant;

unsafe extern "C" {
    fn nv_rs_gp106_vbios_prom() -> bool;
    fn nv_rs_rom_buffer_alloc(bytes: usize) -> *mut c_void;
    fn nv_rs_rom_buffer_free(buffer: *mut c_void);
    fn nv_rs_rom_lab_publish(gpu_id: u32, bytes: *const c_void, len: usize) -> i32;
    fn nv_rs_rom_lab_copy(
        gpu_id: u32,
        dst: *mut c_void,
        max_len: usize,
        out_len: *mut usize,
    ) -> i32;
    fn nv_rs_pci_gpu_id(pci: *mut c_void) -> u32;
    fn nv_rs_bringup_note(pci: *mut c_void, code: u32, value: u32);
}

/// dmesg "bringup note" codes of this step.
const NOTE_RESULT: u32 = 0x4c47_01e0; // 0 = published, else negative errno / error class
const NOTE_BYTES: u32 = 0x4c47_01e1;
const NOTE_BASE: u32 = 0x4c47_01e2;
const NOTE_IMAGES: u32 = 0x4c47_01e3; // count << 24 | code types of images 2,1,0
const NOTE_VALIDATION: u32 = 0x4c47_01e4; // 1 = first PCIR matches the GPU PCI id
const NOTE_EXPANSION: u32 = 0x4c47_01e5; // OBJVBIOS+124c
const NOTE_BASE_IMAGE: u32 = 0x4c47_01e6; // OBJVBIOS+1250
const NOTE_PROVIDER: u32 = 0x4c47_01e7; // GPU channel provider, or 0xffffffff
const NOTE_TSENSE: u32 = 0x4c47_01e8; // +i: raw 0x20460 + 4i, i = 0..3
// PROM walk failure detail: variant << 24 | value (1 Io status, 2 Unsupported status, 3 Bounds,
// 4 NonProgressing, 5 Capacity, 6 InvalidData byte).
const NOTE_PROM_DETAIL: u32 = 0x4c47_01ec;

/// (gpu_id, provider + 1, expansion_124c, base_1250) tuples; 0 = free slot.
/// Written once per GPU at first open, read by telemetry and GP106 boost.
static PROVIDERS: [(AtomicU32, AtomicU32, AtomicU32, AtomicU32); 8] = [const {
    (
        AtomicU32::new(0),
        AtomicU32::new(0),
        AtomicU32::new(0),
        AtomicU32::new(0),
    )
}; 8];

/// The GPU-channel provider recorded for `gpu_id` from its PROM image.
pub(crate) fn therm_provider(gpu_id: u32) -> Option<u8> {
    PROVIDERS.iter().find_map(|(id, value, _, _)| {
        let value = value.load(Ordering::Acquire);
        (value != 0 && id.load(Ordering::Acquire) == gpu_id).then(|| (value - 1) as u8)
    })
}

/// The `(OBJVBIOS+124c, OBJVBIOS+1250)` translation pair recorded for `gpu_id`.
pub(crate) fn prom_pointers(gpu_id: u32) -> Option<(u32, u32)> {
    PROVIDERS.iter().find_map(|(id, value, exp, base)| {
        let value = value.load(Ordering::Acquire);
        (value != 0 && id.load(Ordering::Acquire) == gpu_id)
            .then(|| (exp.load(Ordering::Acquire), base.load(Ordering::Acquire)))
    })
}

fn record_provider(gpu_id: u32, provider: u8, pointers: (u32, u32)) {
    for (id, value, exp, base) in PROVIDERS.iter() {
        let current = id.load(Ordering::Acquire);
        if current == gpu_id
            || (value.load(Ordering::Acquire) == 0
                && id.compare_exchange(0, gpu_id, Ordering::AcqRel, Ordering::Acquire).is_ok())
        {
            exp.store(pointers.0, Ordering::Release);
            base.store(pointers.1, Ordering::Release);
            value.store(u32::from(provider) + 1, Ordering::Release);
            return;
        }
    }
}

/// `(gpu_id, valid, [10 u32s of VbiosClockInfo])` slots; 0 = free/absent.
static CLOCK_INFOS: [(AtomicU32, AtomicU32, [AtomicU32; 10]); 8] = [const {
    (
        AtomicU32::new(0),
        AtomicU32::new(0),
        [
            AtomicU32::new(0),
            AtomicU32::new(0),
            AtomicU32::new(0),
            AtomicU32::new(0),
            AtomicU32::new(0),
            AtomicU32::new(0),
            AtomicU32::new(0),
            AtomicU32::new(0),
            AtomicU32::new(0),
            AtomicU32::new(0),
        ],
    )
}; 8];

fn record_clocks(gpu_id: u32, vc: nv_rs_core::rmapi::gpu::VbiosClockInfo) {
    let vals = [
        vc.boot_gpc_khz,
        vc.boot_xbar_khz,
        vc.boot_sys_khz,
        vc.boot_mclk_khz,
        vc.boot_nvd_khz,
        vc.base_gpc_khz,
        vc.boost_gpc_khz,
        vc.p0_gpc_max_khz,
        vc.p0_mclk_khz,
        vc.p0_nvd_max_khz,
    ];
    for (id, valid, slots) in CLOCK_INFOS.iter() {
        let current = id.load(Ordering::Acquire);
        if current == gpu_id
            || (valid.load(Ordering::Acquire) == 0
                && id.compare_exchange(0, gpu_id, Ordering::AcqRel, Ordering::Acquire).is_ok())
        {
            for (slot, val) in slots.iter().zip(vals.iter()) {
                slot.store(*val, Ordering::Release);
            }
            valid.store(1, Ordering::Release);
            return;
        }
    }
}

/// Board-specific VBIOS P-state/VPState clocks parsed for `gpu_id`, if captured.
pub(crate) fn vbios_clocks(gpu_id: u32) -> Option<nv_rs_core::rmapi::gpu::VbiosClockInfo> {
    CLOCK_INFOS.iter().find_map(|(id, valid, slots)| {
        if valid.load(Ordering::Acquire) != 0 && id.load(Ordering::Acquire) == gpu_id {
            Some(nv_rs_core::rmapi::gpu::VbiosClockInfo {
                boot_gpc_khz: slots[0].load(Ordering::Acquire),
                boot_xbar_khz: slots[1].load(Ordering::Acquire),
                boot_sys_khz: slots[2].load(Ordering::Acquire),
                boot_mclk_khz: slots[3].load(Ordering::Acquire),
                boot_nvd_khz: slots[4].load(Ordering::Acquire),
                base_gpc_khz: slots[5].load(Ordering::Acquire),
                boost_gpc_khz: slots[6].load(Ordering::Acquire),
                p0_gpc_max_khz: slots[7].load(Ordering::Acquire),
                p0_mclk_khz: slots[8].load(Ordering::Acquire),
                p0_nvd_max_khz: slots[9].load(Ordering::Acquire),
            })
        } else {
            None
        }
    })
}

/// Maximum PROM buffer capacity for `copy_prom_into`.
pub(crate) fn prom_copy_capacity() -> Result<usize, i32> {
    PromSelection::select(0x13, 6, RuntimeVariant::PfMonolithic)
        .map(|selection| selection.max_bytes())
        .map_err(|_| -95)
}

/// Copy the validated PROM image for `gpu_id` into `dst`, returning
/// `(bytes_copied, (OBJVBIOS+124c, OBJVBIOS+1250))`.
pub(crate) fn copy_prom_into(gpu_id: u32, dst: &mut [u8]) -> Result<(usize, (u32, u32)), i32> {
    let pointers = prom_pointers(gpu_id).ok_or(-2)?;
    let mut len = 0usize;
    let rc = unsafe { nv_rs_rom_lab_copy(gpu_id, dst.as_mut_ptr().cast(), dst.len(), &mut len) };
    if rc != 0 {
        return Err(rc);
    }
    if len == 0 || len > dst.len() {
        return Err(-22);
    }
    Ok((len, pointers))
}

struct Buffer(*mut u8, usize);
impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe { nv_rs_rom_buffer_free(self.0.cast()) }
    }
}

/// `NV_FUSE_STATUS_OPT_DISPLAY` (`0x21c04`, `_nv030372rm`): bit 0 == 0 means display present.
const NV_FUSE_STATUS_OPT_DISPLAY: u32 = 0x2_1c04;
/// `NV_PDISP_FE_IP_VER` (`0x610018`, masked `ip & 0xffff_0000` per `_nv030825rm` at `0x5d88be`).
const NV_PDISP_FE_IP_VER: u32 = 0x61_0018;

static EVO_LOCK: AtomicBool = AtomicBool::new(false);
static mut EVO_TOPOLOGIES: PascalEvoTopologyStore = PascalEvoTopologyStore::new();

struct EvoLockGuard;

impl EvoLockGuard {
    fn acquire() -> Self {
        while EVO_LOCK
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
        Self
    }
}

impl Drop for EvoLockGuard {
    fn drop(&mut self) {
        EVO_LOCK.store(false, Ordering::Release);
    }
}

/// Returns whether `gp106_vbios_prom=1` is enabled.
pub(crate) fn prom_enabled() -> bool {
    unsafe { nv_rs_gp106_vbios_prom() }
}

/// Clears any published Pascal EVO display topology for `gpu_id` (rollback / detach).
pub(crate) fn clear_evo_topology(gpu_id: u32) {
    let _guard = EvoLockGuard::acquire();
    unsafe {
        (&mut *ptr::addr_of_mut!(EVO_TOPOLOGIES)).clear(gpu_id);
    }
}

/// Runs `f` with a shared borrow of the published Pascal EVO topology store.
pub(crate) fn with_evo_topology<R>(f: impl FnOnce(&PascalEvoTopologyStore) -> R) -> R {
    let _guard = EvoLockGuard::acquire();
    let store = unsafe { &*ptr::addr_of!(EVO_TOPOLOGIES) };
    f(store)
}

/// Runs only on GP106 with `gp106_vbios_prom=1`; every failure is a note,
/// never an error for the bring-up that follows.
#[inline(never)]
pub(crate) fn capture(lease: &GpuLease) {
    if !unsafe { nv_rs_gp106_vbios_prom() } {
        return;
    }
    let pci = lease.pci_token();
    let result = capture_inner(lease, pci);
    if result.is_err() {
        let gpu_id = unsafe { nv_rs_pci_gpu_id(pci) };
        clear_evo_topology(gpu_id);
    }
    unsafe { nv_rs_bringup_note(pci, NOTE_RESULT, result.err().unwrap_or(0) as u32) };
}

fn capture_inner(lease: &GpuLease, pci: *mut c_void) -> Result<(), i32> {
    let (architecture, implementation) = lease.identity()?;
    let selection = PromSelection::select(architecture, implementation, RuntimeVariant::PfMonolithic)
        .map_err(|_| -95)?;
    let capacity = selection.max_bytes();
    let raw = unsafe { nv_rs_rom_buffer_alloc(capacity) }.cast::<u8>();
    if raw.is_null() {
        return Err(-12);
    }
    let buffer = Buffer(raw, capacity);
    let data = unsafe { core::slice::from_raw_parts_mut(buffer.0, buffer.1) };
    let (acquired, tsense, disp_fuse, disp_ip_ver) = {
        let mut guard = unsafe { lease.lock_register_io()? };
        // GPU+0xcec: PCI device/vendor from the BAR0 config mirror (_nv030601rm).
        let packed_pci = guard.read(0x8_8000)?;
        let acquired = gp106_vbios::acquire(selection, &mut guard, data, packed_pci).map_err(|e| match e {
            gp106_vbios::Error::Prom(detail) => {
                use nv_rs_core::gpu::rom_prom::Error as P;
                let code = match detail {
                    P::Io(status) => 1 << 24 | (status.0 & 0xff_ffff),
                    P::Unsupported(status) => 2 << 24 | (status.0 & 0xff_ffff),
                    P::Bounds => 3 << 24,
                    P::NonProgressing => 4 << 24,
                    P::Capacity => 5 << 24,
                    P::InvalidData(byte) => 6 << 24 | u32::from(byte),
                };
                unsafe { nv_rs_bringup_note(pci, NOTE_PROM_DETAIL, code) };
                -5
            }
            gp106_vbios::Error::Length(_) => -27,
            gp106_vbios::Error::NoImage => -61,
            gp106_vbios::Error::Buffer => -12,
            gp106_vbios::Error::Validation(_) => -74,
        })?;
        let mut tsense = [0u32; gp106_therm::PROVIDERS as usize];
        for (provider, word) in tsense.iter_mut().enumerate() {
            *word = guard.read(gp106_therm::TSENSE_BASE + 4 * provider as u32)?;
        }
        let disp_fuse = guard.read(NV_FUSE_STATUS_OPT_DISPLAY)?;
        let disp_ip_ver = if (disp_fuse & 1) == 0 {
            let raw_ip = guard.read(NV_PDISP_FE_IP_VER)?;
            if raw_ip == u32::MAX {
                0
            } else {
                raw_ip & 0xffff_0000
            }
        } else {
            0
        };
        (acquired, tsense, disp_fuse, disp_ip_ver)
    };
    let [t0, t1, t2, _] = acquired.code_types;
    let images = u32::from_le_bytes([t0, t1, t2, acquired.images]);
    unsafe {
        nv_rs_bringup_note(pci, NOTE_BYTES, acquired.bytes as u32);
        nv_rs_bringup_note(pci, NOTE_BASE, acquired.base);
        nv_rs_bringup_note(pci, NOTE_IMAGES, images);
        nv_rs_bringup_note(pci, NOTE_VALIDATION, u32::from(acquired.pci_match));
        nv_rs_bringup_note(pci, NOTE_EXPANSION, acquired.pointers.0);
        nv_rs_bringup_note(pci, NOTE_BASE_IMAGE, acquired.pointers.1);
        for (index, word) in tsense.iter().enumerate() {
            nv_rs_bringup_note(pci, NOTE_TSENSE + index as u32, *word);
        }
    }
    let image = &data[..acquired.bytes];
    let gpu_id = unsafe { nv_rs_pci_gpu_id(pci) };
    // Only a checksummed image list (walk succeeded) whose first PCIR names
    // this GPU feeds the temperature path. 580's full PROM validator
    // (`gp106_vbios::validate`) runs on the dumped image in the host test; it
    // is not run here because its 0x58-byte diagnostics copy needs memcpy.
    let provider = (acquired.images != 0 && acquired.pci_match)
        .then(|| ClockThermal::from_rom_translated(image, acquired.pointers).ok())
        .flatten()
        .and_then(|thermal| thermal.priority_provider(gp106_therm::GPU_CHANNEL_TYPE))
        .filter(|&p| p < gp106_therm::PROVIDERS);
    unsafe { nv_rs_bringup_note(pci, NOTE_PROVIDER, provider.map_or(u32::MAX, u32::from)) };
    if let Some(provider) = provider {
        record_provider(gpu_id, provider, acquired.pointers);
    }
    if acquired.images != 0 && acquired.pci_match {
        if let Some(vc) = nv_rs_core::rmapi::gpu::parse_gp106_vbios_clocks(image, acquired.pointers)
        {
            record_clocks(gpu_id, vc);
        }
        if (disp_fuse & 1) == 0 && (disp_ip_ver & 0xffff_0000) == 0x0208_0000 {
            if let Ok(dcb_offset) =
                legacy_offset(ImageView::Bytes(image), ImageView::MissingObject)
            {
                let _guard = EvoLockGuard::acquire();
                let store = unsafe { &mut *ptr::addr_of_mut!(EVO_TOPOLOGIES) };
                let _ = store.publish_in_place(gpu_id, disp_ip_ver, |board, topo| {
                    board.enumerate_into(image, dcb_offset)?;
                    topo.init_from_board(ArchFamily::Pascal, disp_ip_ver, board)
                });
            } else {
                clear_evo_topology(gpu_id);
            }
        } else {
            clear_evo_topology(gpu_id);
        }
    } else {
        clear_evo_topology(gpu_id);
    }
    // The lab copy is published whatever the validation said: it is data for
    // analysis, not a VBIOS source.
    match unsafe { nv_rs_rom_lab_publish(gpu_id, image.as_ptr().cast(), image.len()) } {
        0 => Ok(()),
        error => Err(error),
    }
}
