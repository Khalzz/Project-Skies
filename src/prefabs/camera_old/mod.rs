//! The flight cameras - the player's view and what decides which camera is
//! on screen:
//! - `behavior`: the `Camera` behavior on the player's camera node - its
//!   views (cockpit, third person, free, front), the tactical map's orbit
//!   and chart, F10's editor camera, looking around and zooming;
//! - `free_fly`: flying a view freely - `FreeFly` (F10's editor camera
//!   flies with it) and `FreeCamera`, a free camera node of its own;
//! - `head_motion`: the cockpit camera's head, thrown around by the G's.
//!
//! Everything is re-exported here: `crate::prefabs::camera_old::{Camera,
//! FreeCamera, ...}`.

mod behavior;
mod free_fly;
mod head_motion;

pub use behavior::*;
pub use free_fly::{FreeCamera, FreeFly};
