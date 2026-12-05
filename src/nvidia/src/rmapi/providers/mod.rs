//! Producers of the state the information controls read.
//!
//! Each module reproduces what one original routine leaves in an object, from registers the
//! driver reads and from tables of the original, so that a control handler in
//! `rmapi::gpu` formats values this driver produced itself.
//!
//! | module | original producer | consumed by |
//! |---|---|---|
//! | `class_db` | `gpuConstructEngineTable`, `gpuBuildClassDB` `_nv030181rm`, the missing-engine sweep of `gpuStatePreInit` `_nv031220rm` | 0x800292 |
//! | `class_db_pascal` | the Pascal class-to-engine lists GPU+0x2e8 returns (`_nv030504rm`..`_nv030506rm`) | 0x20800170 |
//! | `kernel_bus` | `kbusGetDeviceCaps` `_nv039407rm` | 0x801402 |
//! | `bif` | the OBJBIF capability words at +0xbf0 | 0x2080182a |
//! | `kernel_rc` | `krcWatchdogChangeState` `_nv042163rm` | 0x2080220c, 0x20802210 |
//! | `kernel_ce` | the copy-engine class update `_nv019120rm` of KernelCE StateLoad, `gpuUpdateEngineTable` `_nv031235rm` | 0x20800170 |
pub mod bif;
pub mod class_db;
pub mod class_db_gv100;
pub mod class_db_pascal;
pub mod kernel_bus;
pub mod kernel_ce;
pub mod kernel_rc;
