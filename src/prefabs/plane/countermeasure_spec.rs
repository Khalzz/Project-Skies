//! A plane's countermeasures as its data.ron has them (`countermeasures`) - how many flares and chaff it
//! carries, and the dispensers they come out of.

use nalgebra::Vector3;
use serde::Deserialize;

/// `data.ron`'s `countermeasures: ( ... )` - how many it carries, and the
/// dispensers they come out of.
#[derive(Debug, Clone, Deserialize)]
pub struct CountermeasureSpec {
    #[serde(default)]
    pub flares: u32,
    #[serde(default)]
    pub chaff: u32,
    pub dispensers: Vec<DispenserSpec>,
}

/// One dispenser on the plane (in the jet's frame: +X left, +Y up, +Z
/// nose): where it is (m), which way it throws what it releases (any
/// length - it's made a direction), how fast (m/s, on top of the jet's own
/// speed), and what it carries (both when left out).
#[derive(Debug, Clone, Deserialize)]
pub struct DispenserSpec {
    pub position: Vector3<f32>,
    pub direction: Vector3<f32>,
    #[serde(default = "default_eject_speed")]
    pub speed: f32,
    #[serde(default = "default_carries")]
    pub carries: Vec<Kind>,
}

fn default_eject_speed() -> f32 {
    25.0
}

fn default_carries() -> Vec<Kind> {
    vec![Kind::Flare, Kind::Chaff]
}

/// What a dispenser carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Kind {
    Flare,
    Chaff,
}
