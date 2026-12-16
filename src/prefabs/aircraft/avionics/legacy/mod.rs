/*
    The first HUD system, kept whole while the display system (see ../display) is built beside it, so the two can
    be compared. Nothing new goes in here. It's still reached by its old paths (`avionics::hud`, `avionics::hmd`...)
    through the re-exports in ../mod.rs. When the display system draws everything the F-16 needs, this folder goes.
*/

pub mod gunsight;
pub mod hmd;
pub mod hud;
pub mod hud_cover;
mod screen;
pub(in crate::prefabs::aircraft::avionics) mod snapshots;
