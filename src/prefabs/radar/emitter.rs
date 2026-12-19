/*
    What a radar sends out, as whoever it's on hears it - the same question asked of every radar, whatever carries
    it: what its signal is, whether it's flying, and what it's doing to a given jet now.

    - search: its beam passed over the jet - it holds it as a contact, painted just now (`painting`);
    - track: it's locked on it;
    - launch: it's guiding a missile onto it - a radar missile's seeker, heard as its launcher's radar if it has
      one (`launcher`).

    Each kind of radar says it itself (`Emitter`): the jet's radar (airborne.rs), the ground search radar, a SAM's
    fire control, a radar missile. `emitter_of` finds the one a node carries - what the RWR (rwr.rs) listens to.
*/

use nalgebra::Vector3;
use pankarta_software::prelude::*;

use super::SensorTrack;
use crate::prefabs::aircraft::aircraft::Aircraft;
use crate::prefabs::ground_unit::air_defense::radar::Radar;
use crate::prefabs::ground_unit::air_defense::sam::Sam;
use crate::prefabs::projectile::missile::Missile;

/// How fresh a radar's contact on the jet has to be to be its beam on it now (s since the paint).
const PAINT_FRESH: f32 = 0.25;

/// What a radar is doing to the jet, least to most.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ThreatState {
    Search,
    Track,
    Launch,
}

/// One radar heard this frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Emission {
    /// The radar's node id - one threat per radar.
    pub source: String,
    /// What its signal is (the threat table's name for it).
    pub emitter: String,
    pub position: Vector3<f32>,
    /// It's flying (an aircraft's radar, a missile's seeker): the scope's hat over it.
    pub airborne: bool,
    pub state: ThreatState,
}

// A radar as the ones it's on hear it
pub trait Emitter {
    // What its signal is - the threat tables' name for it
    fn signal(&self) -> String;

    // It's flying: an aircraft's radar, a missile's seeker
    fn airborne(&self) -> bool;

    // What it's doing to `own` (a node id) now - none: nothing, its beam's not on it. `source` is its own node's id.
    fn on(&self, own: &str, source: &str) -> Option<ThreatState>;

    // A missile's launcher (its node id): a launch is heard as the launcher's radar, where the launcher is
    fn launcher(&self) -> Option<&str> {
        None
    }
}

/// Whether `own` is among `tracks`, painted just now - a radar's beam on it.
pub fn painting(tracks: &[SensorTrack], own: &str) -> bool {
    tracks.iter().any(|track| track.id == own && track.age <= PAINT_FRESH)
}

// The radar `node` carries, if it has one that's on: a jet's (not a wreck's), a ground search radar, a SAM's fire
// control, a radar missile in flight
pub fn emitter_of(node: &Node) -> Option<&dyn Emitter> {
    if let Some(aircraft) = node.get_behavior::<Aircraft>() {
        return aircraft.radar.as_ref().filter(|_| !aircraft.damage.wrecked()).map(|radar| radar as &dyn Emitter);
    }
    if let Some(radar) = node.get_behavior::<Radar>() {
        return Some(radar);
    }
    if let Some(sam) = node.get_behavior::<Sam>() {
        return Some(sam);
    }
    node.get_behavior::<Missile>().filter(|missile| missile.is_radar_guided()).map(|missile| missile as &dyn Emitter)
}
