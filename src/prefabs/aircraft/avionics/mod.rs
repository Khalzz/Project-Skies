pub mod aoa_indexer;
pub mod fire_control;
pub mod tms;
pub mod weapons;
pub mod ar_nws;
pub mod avionics;
pub mod display;
pub mod gear_handle;
pub mod lamps;
pub mod mfd;

// The first HUD system, sealed in legacy/ but still at its old paths
pub mod legacy;
pub use legacy::{gunsight, hmd, hud, hud_cover};
