/*
    A store let go of without being fired - a jettisoned fuel tank. It falls with the jet's speed, lands where it
    hits the ground and stays there a while, or sinks into the sea; then it's gone.
*/

use std::sync::atomic::{AtomicU32, Ordering};

use nalgebra::{Point3, UnitQuaternion, Vector3};
use pankarta_software::prelude::*;

use crate::prefabs::projectile::missile::ground::{Ground, PhysicsGround};
use crate::prefabs::stores::spec::StoreSpec;

const LIFETIME: f32 = 180.0; // s, falling and lying on the ground

static DROPPED: AtomicU32 = AtomicU32::new(0);

pub struct DroppedStore {
    age: f32,
    landed: bool,
    last: Option<Vector3<f32>>,
}

/*
    `spec` let go of at `position`, turned `rotation` (its nose -Z), moving at `velocity`: its own node, falling.
    `spin`: a little turn it's thrown off with, rad/s.
*/
pub fn dropped(
    spec: &StoreSpec,
    position: Vector3<f32>,
    rotation: UnitQuaternion<f32>,
    velocity: Vector3<f32>,
    spin: Vector3<f32>,
) -> Node {
    let number = DROPPED.fetch_add(1, Ordering::Relaxed) + 1;
    let (length, diameter) = spec.size();
    let radius = diameter / 2.0;
    let across = spec.mass * (3.0 * radius * radius + length * length) / 12.0;
    let along = spec.mass * radius * radius / 2.0;
    Node::new(format!("dropped:{number}"))
        .with_property(Transform3D {
            position,
            rotation,
            ..Default::default()
        })
        .with_property(spec.model().transform(Transform3D {
            rotation: spec.model_rotation(),
            scale: match &spec.model {
                crate::prefabs::stores::StoreModel::File(model) => Vector3::repeat(model.scale),
                _ => Vector3::repeat(1.0),
            },
            ..Default::default()
        }))
        .with_property(
            RigidBodyBuilder::dynamic()
                .linvel(velocity)
                .angvel(spin)
                .additional_mass_properties(MassProperties::new(
                    Point3::origin(),
                    spec.mass,
                    Vector3::new(across, across, along),
                )),
        )
        .with_behavior(DroppedStore { age: 0.0, landed: false, last: None })
}

impl Behavior for DroppedStore {
    // The world moved (floating origin): where it was last frame moves with it
    fn on_origin_shift(&mut self, _node: &mut Node, _scene: &mut SceneAccess, _app: &mut App, shift: Vector3<f32>) {
        if let Some(last) = &mut self.last {
            *last += shift;
        }
    }

    fn update(&mut self, node: &mut Node, scene: &mut SceneAccess, app: &mut App) {
        if app.time.is_paused() {
            return;
        }
        self.age += app.time.delta_time;
        let Some((position, rotation)) = app.physics.body(&node.id).map(|body| (*body.translation(), *body.rotation()))
        else {
            return;
        };
        // A world height, into the scene's local numbers (the floating origin moves up too)
        let sea_level = app.particles.sea_level().map_or(f32::MIN, |sea| sea - app.origin.origin().y as f32);
        if self.age > LIFETIME || position.y < sea_level - 5.0 {
            scene.despawn(node.id.clone());
            return;
        }
        if self.landed {
            return;
        }
        if let Some(last) = self.last {
            let ground = PhysicsGround { physics: &app.physics, ignore: Some(&node.id) };
            if let Some(hit) = ground.segment_hit(last, position) {
                self.landed = true;
                app.physics.set_kinematic(&node.id, true);
                app.physics.teleport(&node.id, hit + Vector3::y() * 0.3, rotation);
            }
        }
        self.last = Some(position);
    }
}
