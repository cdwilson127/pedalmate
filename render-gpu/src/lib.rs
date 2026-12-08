//! PedalMate's Ultra renderer: the 3D world drawn with wgpu.
//!
//! It runs on the device eframe already made for egui (eframe's wgpu
//! backend), so the interface stays egui and the 3D view is one texture in
//! it. Light mode is the app's own OpenGL renderer (`src/gfx`) and is not
//! touched by this crate. See `README.md` for the plan and the numbers
//! behind choosing wgpu.
//!
//! What is here so far:
//! - [`settings`]: every effect as a switch the rider can flip, presets
//!   that fill them, and what the card allows ([`settings::Caps`]).
//! - [`device`]: what to ask the adapter for (ray queries where there are
//!   any), in the form eframe's wgpu setup takes.
//! - [`space`]: the renderer's right-handed world, and turning the app's
//!   positions into it.
//! - [`assets`]: reading kit pieces (`.glb` + sidecar) and checking them
//!   against the asset spec (`ASSETS.md`); `cargo run -p render-gpu --bin
//!   asset-check -- <files or folders>` runs the check.

pub mod assets;
pub mod device;
pub mod settings;
pub mod space;
