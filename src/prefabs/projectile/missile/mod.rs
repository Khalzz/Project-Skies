//! A missile - a node that flies itself once it's fired (`missile`): its
//! `Missile` behavior steps its flight every frame, moves its model and
//! lights its plume, lays its smoke trail, and when it ends sets its
//! warhead off on the aircraft round it, leaves an explosion and its trail
//! to fade, and removes itself.
//!
//! - `flight`: the flight itself, as plain numbers - motor, drag, homing,
//!   the seeker and the fuze (tested on its own);
//! - `seeker`: what its seeker's on, looked for each step by the kind of
//!   seeker it has (an infrared one's heat, the sun, flares);
//! - `behavior`: the node's `Missile` behavior, and what the rest of the game
//!   reads off it (the camera, the editor, the map, the bots);
//! - `airspace`: what's round every missile this frame - the aircraft and
//!   flares, the ground, the sun - put up once a frame by the scene for all
//!   of them to read;
//! - `effects`: its smoke, its explosion, and the leftovers' own countdown;
//! - `spawn`: a fired missile's node, ready to put in the scene.

pub mod airspace;
pub mod fuze;
pub mod ground;
pub mod heat;
mod seeker;
mod behavior;
mod effects;
pub mod flight;
mod spawn;

pub use airspace::Airspace;
pub use behavior::{blast, Missile, MissileTelemetry, MissileTrack};
pub use effects::PLUME_MESH;
pub use flight::TargetTrack;
pub use spawn::missile;

use pankarta_software::scene_manager::scene::Scene;

/// Every missile in flight, with its node's id - in the order they were
/// fired.
pub fn in_flight(scene: &Scene) -> Vec<(&str, &Missile)> {
    let mut missiles: Vec<(&str, &Missile)> = scene
        .content
        .nodes
        .iter()
        .filter_map(|node| Some((node.id.as_str(), node.get_behavior::<Missile>()?)))
        .collect();
    missiles.sort_by_key(|(_, missile)| missile.number());
    missiles
}

/// The missile `id`, if it's in flight.
pub fn get<'a>(scene: &'a Scene, id: &str) -> Option<&'a Missile> {
    scene.content.nodes.get(id)?.get_behavior::<Missile>()
}
