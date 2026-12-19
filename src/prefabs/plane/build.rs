//! What goes into a plane's node: its views, its weight with its loadout on.

use std::collections::BTreeMap;

use nalgebra::Vector3;

use super::aircraft_spec::AircraftSpec;
use super::pylon_spec::PylonSpec;
use crate::ext::game_object::{Camera as GameObjectCamera, Cameras};
use crate::prefabs::camera_old as camera;
use crate::prefabs::projectile::spec::ProjectileSpec;

/// A plane's views as its data.ron places them - the cockpit at the pilot's
/// seat (`aero.pilot_position`) unless `cameras` says otherwise; the rest,
/// the camera's own defaults (see prefabs::camera_old). The cockpit gets the
/// plane's `head_limits`, when it has them.
pub fn cameras(spec: &AircraftSpec) -> Cameras {
    let mut cameras: Cameras = spec.cameras.clone();
    let cockpit = cameras
        .entry(camera::COCKPIT_CAMERA.to_owned())
        .or_insert(GameObjectCamera { position: spec.aero.pilot_position, fov: 70.0, head_limits: None });
    if spec.head_limits.is_some() {
        cockpit.head_limits = spec.head_limits;
    }
    cameras
}

/// A plane's mass and center of mass with a loadout on (kg, the jet's frame)
/// - its own, plus every weapon hung on it at its pylon. Weapons the loadout
/// can't hang don't count.
pub fn loaded_mass(spec: &AircraftSpec, loadout: &BTreeMap<String, String>) -> (f32, Vector3<f32>) {
    let mut mass = spec.physics.rigidbody.mass;
    let mut moment = spec.physics.rigidbody.center_of_mass * mass;
    for (pylon, weapon) in loaded_stores(spec, loadout) {
        let weapon_mass = weapon.physics.rigidbody.mass;
        mass += weapon_mass;
        moment += pylon.position * weapon_mass;
    }
    (mass, moment / mass)
}

/// The weapons a loadout hangs on a plane: each with the pylon it's on -
/// only the ones that can be (the pylon's there, takes its kind, the weapon
/// loads).
pub fn loaded_stores<'a>(spec: &'a AircraftSpec, loadout: &BTreeMap<String, String>) -> Vec<(&'a PylonSpec, ProjectileSpec)> {
    loadout
        .iter()
        .filter_map(|(pylon_name, weapon)| {
            let pylon = spec.pylons.iter().find(|pylon| pylon.name == *pylon_name)?;
            let weapon = ProjectileSpec::read(weapon).ok()?;
            pylon.accepts(weapon.category).then_some((pylon, weapon))
        })
        .collect()
}
