/*
    A fired missile's node: its flight launched off the rail, its `Missile` behavior and its model - ready for the
    scene to spawn. From then on it flies itself (see behavior.rs).
*/

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use nalgebra::{UnitQuaternion, Vector3};

use pankarta_software::prelude::DoubleSidedMeshes;
use pankarta_software::scene_manager::node::properties::{Model, Transform3D};
use pankarta_software::scene_manager::node::Node;

use crate::prefabs::projectile::spec::ProjectileSpec;
use super::behavior::Missile;
use super::flight::MissileFlight;

/// Every missile fired so far - each one's number, for its node's id.
static LAUNCHED: AtomicU32 = AtomicU32::new(0);

/// `spec` fired off the aircraft `shooter`, from `position`, moving with it
/// (`velocity`), pointing along its nose (`rotation`) - homing on `target`
/// if it has one. Its node ("missile:<n>"), ready to spawn: it flies itself
/// from then on.
pub fn missile(
    shooter: &str,
    spec: Arc<ProjectileSpec>,
    position: Vector3<f32>,
    rotation: UnitQuaternion<f32>,
    velocity: Vector3<f32>,
    target: Option<String>,
) -> Node {
    let number = LAUNCHED.fetch_add(1, Ordering::Relaxed) + 1;
    let flight = MissileFlight::launch(position, velocity, rotation, target);
    let missile = Missile::new(number, shooter, spec, flight);
    let (position, rotation) = missile.pose();
    let spec = missile.spec();
    let model = Model::file(crate::asset_relative(&spec.model.model))
        .double_sided(DoubleSidedMeshes::Meshes(spec.model.double_sided.clone()))
        .transform(Transform3D { scale: Vector3::repeat(spec.model.scale), ..Default::default() });
    Node::new(&missile.id())
        .with_property(Transform3D { position, rotation, scale: Vector3::new(1.0, 1.0, 1.0) })
        .with_property(model)
        .with_behavior(missile)
}
