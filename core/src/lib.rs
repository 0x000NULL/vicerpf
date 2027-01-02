//! GTA VI RPF9 archives: open, decrypt and decode them (`rpf`), with keys and cipher tables taken from
//! the user's own `game_scarlett_master.exe` (`exe`); name their entries (`hash`, `names`); check them
//! (`verify`); and write changed copies (`write`). What differs per platform is in `platform`. With the
//! `data` feature, off by default, it also converts the game's data files to XML or JSON and back: PSIN
//! and PSO (`psin`, `pso`), text tables (`texttable`) and RBF0 (`rbf`), applies a mod's `.patch.json`
//! to them (`patch`) and makes the files of a new car from one the game has (`newcar`). The format is
//! described in docs/FORMAT.md of the repository. Nothing from the game is part of this crate.
//!
//! ```no_run
//! use vicerpf_core::{exe::Exe, rpf::Archive};
//! let exe = Exe::load("game_scarlett_master.exe".as_ref())?;
//! let a = Archive::open(&exe, "common.rpf".as_ref())?;
//! for e in &a.entries {
//!     let bytes = a.read(&exe, e)?;
//!     println!("{:016x} {} bytes", e.name, bytes.len());
//! }
//! # anyhow::Ok(())
//! ```

pub mod crypto;
pub mod exe;
pub mod hash;
#[cfg(feature = "names")]
pub mod names;
pub mod platform;
#[cfg(all(feature = "plugin", not(target_arch = "wasm32")))]
pub mod plugin;
#[cfg(feature = "data")]
pub mod newcar;
#[cfg(feature = "data")]
pub mod patch;
#[cfg(feature = "data")]
pub mod psin;
#[cfg(feature = "data")]
pub mod pso;
#[cfg(feature = "data")]
pub mod rbf;
#[doc(hidden)]
#[cfg(not(target_arch = "wasm32"))]
pub mod temp;
pub mod rpf;
#[cfg(feature = "data")]
pub mod text;
#[cfg(feature = "data")]
pub mod texttable;
#[cfg(feature = "verify")]
pub mod verify;
pub mod write;
