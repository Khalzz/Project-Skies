/*
    Dumb bombs: where one falls, and the bomb falling.

    A bomb isn't a physics body: it's flown here (gravity and the air's drag, wind included), the same way the
    CCIP predicts it (`impact`), so it lands where the pipper said. What it meets - the ground, a building, a
    parked jet - sets it off; into the sea it only splashes. Its blast goes onto the aircraft and the ground
    units round it (missile::blast).
*/

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use nalgebra::{UnitQuaternion, Vector3};
use pankarta_software::physics::PhysicsWorld;
use pankarta_software::prelude::*;

use crate::prefabs::aircraft::damage::effects as damage_effects;
use crate::prefabs::projectile::missile;
use crate::prefabs::stores::StoreSpec;
use crate::prefabs::world::atmosphere::Atmosphere;

const STEP: f32 = 1.0 / 60.0; // s, the longest step of the fall
const CHECK_EVERY: f32 = 0.25; // s of predicted fall to one ray cast
const LONGEST_FALL: f32 = 60.0; // s: past this there's no CCIP solution, and a bomb still falling is gone
const ARM_SECONDS: f32 = 0.7; // s after release before its fuze is armed: sooner, it's a dud
const EJECT_SPEED: f32 = 1.5; // m/s the rack pushes it off, toward the jet's belly
const EXPLOSION_SIZE: f32 = 1.3;

static RELEASED: AtomicU32 = AtomicU32::new(0);

// The velocity it leaves the rack with
pub fn release_velocity(jet_velocity: Vector3<f32>, jet_rotation: UnitQuaternion<f32>) -> Vector3<f32> {
    jet_velocity + jet_rotation * Vector3::new(0.0, -EJECT_SPEED, 0.0)
}

// One step of the fall
fn fall(
    position: &mut Vector3<f32>,
    velocity: &mut Vector3<f32>,
    spec: &StoreSpec,
    atmosphere: &Atmosphere,
    gravity: Vector3<f32>,
    dt: f32,
) {
    let through_air = *velocity - atmosphere.wind_at(*position);
    let density = atmosphere.air_at(position.y).density;
    let drag = through_air * (0.5 * density * through_air.norm() * spec.fall_drag / spec.mass);
    let before = *velocity;
    *velocity += (gravity - drag) * dt;
    *position += (before + *velocity) * 0.5 * dt;
}

// What the way from `from` to `to` meets: where, and whether it's the sea
fn meets(
    physics: &PhysicsWorld,
    from: Vector3<f32>,
    to: Vector3<f32>,
    sea_level: f32,
    ignore: &str,
) -> Option<(Vector3<f32>, bool)> {
    let path = to - from;
    if let Some(hit) = physics.cast_ray(from, path, path.magnitude(), Some(ignore)) {
        return Some((hit.point, false));
    }
    (to.y < sea_level).then(|| {
        let fraction = ((from.y - sea_level) / (from.y - to.y).max(1e-3)).clamp(0.0, 1.0);
        (from + path * fraction, true)
    })
}

/*
    Where `spec` let go now (at `position`, moving at `velocity`) would land, and after how long - the CCIP's
    solution. None if it wouldn't within LONGEST_FALL.
*/
pub fn impact(
    physics: &PhysicsWorld,
    atmosphere: &Atmosphere,
    spec: &StoreSpec,
    mut position: Vector3<f32>,
    mut velocity: Vector3<f32>,
    shooter: &str,
) -> Option<(Vector3<f32>, f32)> {
    let gravity = physics.gravity();
    let steps = (CHECK_EVERY / STEP).round() as u32;
    let mut time = 0.0;
    while time < LONGEST_FALL {
        let from = position;
        for _ in 0..steps {
            fall(&mut position, &mut velocity, spec, atmosphere, gravity, STEP);
        }
        if let Some((at, _)) = meets(physics, from, position, atmosphere.sea_level, shooter) {
            let part = (at - from).norm() / (position - from).norm().max(1e-3);
            return Some((at, time + CHECK_EVERY * part.min(1.0)));
        }
        time += CHECK_EVERY;
    }
    None
}

// `spec` let go by `shooter` at `position`, turned `rotation` (nose -Z), moving at `velocity`: its node, falling
pub fn bomb(
    shooter: &str,
    spec: Arc<StoreSpec>,
    position: Vector3<f32>,
    rotation: UnitQuaternion<f32>,
    velocity: Vector3<f32>,
) -> Node {
    let number = RELEASED.fetch_add(1, Ordering::Relaxed) + 1;
    Node::new(format!("bomb:{number}"))
        .with_property(Transform3D { position, rotation, ..Default::default() })
        .with_property(spec.model())
        .with_behavior(Bomb { shooter: shooter.to_owned(), spec, position, velocity, age: 0.0 })
}

struct Bomb {
    shooter: String,
    spec: Arc<StoreSpec>,
    position: Vector3<f32>,
    velocity: Vector3<f32>,
    age: f32,
}

impl Behavior for Bomb {
    // The world moved (floating origin): its position is its own number, not the node's
    fn on_origin_shift(&mut self, _node: &mut Node, _scene: &mut SceneAccess, _app: &mut App, shift: Vector3<f32>) {
        self.position += shift;
    }

    fn update(&mut self, node: &mut Node, scene: &mut SceneAccess, app: &mut App) {
        if app.time.is_paused() {
            return;
        }
        let atmosphere = Atmosphere::of(scene, &app.origin);
        let gravity = app.physics.gravity();
        let mut left = app.time.delta_time;
        let from = self.position;
        while left > 0.0 {
            let dt = left.min(STEP);
            fall(&mut self.position, &mut self.velocity, &self.spec, &atmosphere, gravity, dt);
            left -= dt;
        }
        self.age += app.time.delta_time;

        if let Some((at, water)) = meets(&app.physics, from, self.position, atmosphere.sea_level, &self.shooter) {
            if water {
                println!("{}'s {} went into the sea", self.shooter, self.spec.label);
            } else if self.age < ARM_SECONDS {
                println!("{}'s {} didn't arm: a dud", self.shooter, self.spec.label);
            } else if let Some(warhead) = &self.spec.warhead {
                println!("{}'s {} went off", self.shooter, self.spec.label);
                scene.spawn(damage_effects::explosion(&format!("{}:explosion", node.id), at, EXPLOSION_SIZE));
                // From just above the ground: on it, the way to anything would start inside the terrain
                missile::blast(
                    scene,
                    app,
                    at + Vector3::y(),
                    warhead.lethal_radius,
                    warhead.damage,
                    warhead.impulse,
                    &self.shooter,
                    &self.spec.id,
                );
            }
            scene.despawn(node.id.clone());
            return;
        }
        if self.age > LONGEST_FALL {
            scene.despawn(node.id.clone());
            return;
        }
        if let Some(transform) = node.get_property_mut::<Transform3D>() {
            transform.position = self.position;
            // Its fins keep its nose into the air it flies through
            if let Some(along) = (self.velocity - atmosphere.wind_at(self.position)).try_normalize(1.0) {
                transform.rotation = UnitQuaternion::face_towards(&-along, &Vector3::y());
            }
        }
    }
}
