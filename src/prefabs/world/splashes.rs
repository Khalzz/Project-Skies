/*
    The sea splashing: anything with a body (a jet, a dropped tank, a missile, a wreck sliding off the shore) that
    goes into the water throws a splash where it went in, sized by how hard it hit: its kinetic energy, so a jet
    going in fast raises a tall column and a tank dropping in a small one.

    `Splashes` sits on the world node and watches every moving body each physics step: the lowest point of its
    colliders going from over the sea to under it is the splash. Out of the water again (by `REARM` m), it can
    splash again. Bullets aren't bodies; they splash on their own (bullets::effects).
*/

use std::collections::HashMap;

use nalgebra::Vector3;
use pankarta_software::particles::{EmissionShape, Forces, ParticleEffect};
use pankarta_software::prelude::*;
use rapier3d::prelude::RigidBodyHandle;

use crate::ext::emitters::{Emitter, ParticleEmitters};
use crate::prefabs::world::atmosphere::Atmosphere;

const MIN_SPEED: f32 = 3.0; // m/s: slower than this into the water, no splash
// The energy (J) of a splash of size 1: a 12 t jet going in at 150 m/s; sizes grow with its fourth root
const FULL_SPLASH_ENERGY: f32 = 0.5 * 12_000.0 * 150.0 * 150.0;
const SIZES: (f32, f32) = (0.15, 1.5);
const REARM: f32 = 1.0; // m back out of the water before it can splash again
const SPLASH_SECONDS: f32 = 7.0; // how long a splash's node is kept: its longest particle

#[derive(Default)]
pub struct Splashes {
    in_water: HashMap<RigidBodyHandle, bool>, // each moving body seen: whether it's in the water
    made: u32,
}

impl Behavior for Splashes {
    fn fixed_update(&mut self, node: &mut Node, scene: &mut SceneAccess, app: &mut App) {
        let _timed = pankarta_software::core::tooling::profile::scope("splashes");
        let sea_level = Atmosphere::from_world(Some(node), &app.origin).sea_level;
        let physics = &app.physics;
        let mut seen = HashMap::with_capacity(self.in_water.len());
        let mut splashes = vec![];
        for (handle, body) in physics.bodies.iter() {
            if !body.is_dynamic() {
                continue;
            }
            // Its lowest collider's bottom, and where that is over the sea
            let lowest = body
                .colliders()
                .iter()
                .filter_map(|collider| physics.colliders.get(*collider))
                .filter(|collider| collider.is_enabled() && !collider.is_sensor())
                .map(|collider| collider.compute_aabb())
                .min_by(|a, b| a.mins.y.total_cmp(&b.mins.y));
            let Some(aabb) = lowest else { continue };
            let bottom = aabb.mins.y;
            let was_in = self.in_water.get(&handle).copied();
            let now_in = match was_in {
                Some(true) => bottom < sea_level + REARM,
                _ => bottom < sea_level,
            };
            seen.insert(handle, now_in);

            // Went in this step (not one first seen already in the water)
            if was_in == Some(false) && now_in {
                let speed = body.linvel().norm();
                if speed < MIN_SPEED {
                    continue;
                }
                let energy = 0.5 * body.mass() * speed * speed;
                let size = (energy / FULL_SPLASH_ENERGY).powf(0.25).clamp(SIZES.0, SIZES.1);
                let center = aabb.center();
                splashes.push((Vector3::new(center.x, sea_level, center.z), size));
            }
        }
        self.in_water = seen;

        for (at, size) in splashes {
            self.made += 1;
            scene.spawn(splash(&format!("splash:{}", self.made), at, size));
        }
    }
}

// Into the sea: a column of spray falling back, and mist hanging after; size 1 is a jet going in fast
pub fn splash(id: &str, at: Vector3<f32>, size: f32) -> Node {
    let count = |full: f32| ((full * size.sqrt()).round() as u32).max(3);
    let column_count = count(28.0);
    let column = ParticleEffect::new()
        .rate(0.0)
        .burst(column_count, None)
        .lifetime(1.5 * size.sqrt(), 3.5 * size.sqrt())
        .shape(EmissionShape::Sphere { radius: 4.0 * size })
        .world_direction(Vector3::y())
        .cone(25.0)
        .speed(20.0 * size.sqrt(), 55.0 * size.sqrt())
        .forces(Forces { gravity: 1.0, drag: 0.4, wind: 0.2, turbulence: 0.0 })
        .faceted(6)
        .size_over_life(5.0 * size, 14.0 * size)
        .color_over_life([0.95, 0.97, 1.0, 0.95], [0.85, 0.9, 0.95, 0.0])
        .max_particles(column_count);
    let mist_count = count(10.0);
    let mist = ParticleEffect::new()
        .rate(0.0)
        .burst(mist_count, None)
        .lifetime(4.0, SPLASH_SECONDS)
        .shape(EmissionShape::Sphere { radius: 8.0 * size })
        .world_direction(Vector3::y())
        .cone(90.0)
        .speed(2.0 * size, 8.0 * size)
        .forces(Forces { gravity: -0.02, drag: 1.0, wind: 1.0, turbulence: 0.3 })
        .faceted(6)
        .size_over_life(14.0 * size, 45.0 * size)
        .color_over_life([0.9, 0.93, 0.96, 0.5], [0.9, 0.93, 0.96, 0.0])
        .max_particles(mist_count);
    Node::new(id)
        .with_property(Transform3D { position: at, ..Default::default() })
        .with_property(
            ParticleEmitters::new()
                .add("column", Emitter::particles(column))
                .add("mist", Emitter::particles(mist)),
        )
        .with_behavior(Expires(SPLASH_SECONDS))
}

// Removes its node after this many seconds of the game running
struct Expires(f32);

impl Behavior for Expires {
    fn update(&mut self, node: &mut Node, scene: &mut SceneAccess, app: &mut App) {
        if app.time.is_paused() {
            return;
        }
        self.0 -= app.time.delta_time;
        if self.0 <= 0.0 {
            scene.despawn(node.id.clone());
        }
    }
}
