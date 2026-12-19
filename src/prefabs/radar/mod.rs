/*
    Radars: what every radar shares, whatever carries it.

    - scan.rs: where the beam went this frame - the slices of sky it swept (`Sweep`), and the fighter's back and
      forth search scan (`Raster`), the ground antenna's `Spin`, a seeker's `Stare`.
    - sensor.rs: what every radar's beam does - range, the slices it swept, line of sight, the notch - and the
      paints it makes (`RadarSensor`), whatever moves the beam.
    - contacts.rs: what the beam painted - contacts, IFF, velocity, lost contacts - and `SensorTrack`, what a radar
      tells others.
    - lock.rs: one contact a radar keeps its beam on (`Lock`) - the jet's lock, a missile's seeker.
    - airborne.rs: the jet's radar, read from the plane's `radar.ron`, and its cursor.
    - measure.rs: what a paint measures - never exactly where the target is.
    - datalink.rs: every radar's tracks shared with the rest of its coalition.
    - emitter.rs: what a radar sends out as whoever it's on hears it (`Emitter`) - what the RWR (rwr.rs) listens to.
    - scope.rs: the jet radar's top-down picture (B-scope), drawn on screen in F5's radars view.

    The ground search radar (ground_unit/air_defense/radar.rs) spins its antenna and uses the same contact table.
*/

pub mod airborne;
pub mod contacts;
pub mod datalink;
pub mod emitter;
pub mod lock;
pub mod measure;
pub mod rwr;
pub mod scan;
pub mod scope;
pub mod sensor;

use nalgebra::Vector3;
use pankarta_software::physics::PhysicsWorld;

pub use airborne::{AircraftRadar, RadarSpec};
pub use contacts::{ContactTable, Identity, SensorTrack};
pub use sensor::{Candidate, MountPose, RadarSensor, Refused, SensorSpec};

use crate::scenes::play::battleground::battleground::Coalition;

/// The gizmo channel the ground radars draw their beams and contacts in (F5's radars view).
pub const RADAR_GIZMOS: &str = "radar";
/// The gizmo channel the aircraft radars draw their scans, contacts, cursor and B-scope in (F5's aircraft radars
/// view).
pub const AIRCRAFT_RADAR_GIZMOS: &str = "aircraft_radar";

/// Something the line of sight meets closer than this (m) to the contact is the contact's own surroundings - not
/// what hides it.
const LOS_MARGIN: f32 = 15.0;

/// Whether the beam reaches `target` (a node id) at `to` from `from`: the ground, a building, another unit in
/// between hides it. What the ray meets first has to be the target itself, or nothing until just short of it.
/// `own` is the radar's own body, which the ray starts in.
pub fn line_of_sight(physics: &PhysicsWorld, from: Vector3<f32>, to: Vector3<f32>, own: &str, target: &str) -> bool {
    let path = to - from;
    let distance = path.norm();
    !physics
        .cast_ray(from, path, distance, Some(own))
        .is_some_and(|hit| hit.node.as_deref() != Some(target) && hit.distance < distance - LOS_MARGIN)
}

/// How a contact is drawn in the debug view: white while unidentified, its coalition's color once its IFF answered.
pub fn identity_color(identity: Identity) -> [f32; 3] {
    match identity {
        Identity::Unidentified => [1.0, 1.0, 1.0],
        Identity::Identified(Coalition::Red) => [1.0, 0.2, 0.2],
        Identity::Identified(Coalition::Blue) => [0.25, 0.5, 1.0],
        Identity::Identified(Coalition::White) => [1.0, 0.9, 0.2],
    }
}
