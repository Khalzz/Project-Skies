/*
    What damage looks like - few and big: a handful of flat hexagons, always facing the camera, rather than many
    small puffs.

    - on the jet, on a child node of its own (`DAMAGE_NODE`) so adding one doesn't restart its other emitters:
      smoke off a holed surface and fire off a badly holed one, smoke and then fire off the engine, a burning
      wreck's flames and black smoke - each added the first time it's needed (an emitter costs even while off);
    - on nodes of their own, left where they happen: an explosion (in the air or into the ground). A splash into
      the sea is the sea's own (world::splashes).
*/

use nalgebra::Vector3;
use pankarta_software::particles::{EmissionShape, Forces, IntensityScales, ParticleEffect};
use pankarta_software::prelude::*;

use crate::ext::emitters::{Emitter, ParticleEmitters};

// The jet's child node the damage effects are on
pub const DAMAGE_NODE: &str = "damage";

// How long (s) each effect's node is kept: its longest particle
const EXPLOSION_SECONDS: f32 = 9.0;

pub fn damage_node() -> Node {
    Node::new(DAMAGE_NODE)
        .with_property(Transform3D::default())
        .with_property(ParticleEmitters::new())
}

// Its emitters, by name
pub fn surface_smoke(surface: usize) -> String {
    format!("surface-{surface}-smoke")
}
pub fn surface_fire(surface: usize) -> String {
    format!("surface-{surface}-fire")
}
pub const ENGINE_SMOKE: &str = "engine-smoke";
pub const ENGINE_FIRE: &str = "engine-fire";
pub const WRECK_SMOKE: &str = "wreck-smoke";
pub const WRECK_FIRE: &str = "wreck-fire";

fn scaled_by_intensity(mut effect: ParticleEffect) -> ParticleEffect {
    effect.intensity_scales = IntensityScales { rate: true, alpha: true, size: true, speed: false };
    effect
}

/*
    Smoke off something hit: puffs by the second and by the meter, so it's a plume standing still and a trail at
    speed, left in the air where the jet was. Its intensity is how badly it's hit.
*/
pub fn smoke() -> ParticleEffect {
    scaled_by_intensity(
        ParticleEffect::new()
            .rate(2.0)
            .per_meter(0.025)
            .lifetime(3.5, 6.0)
            .shape(EmissionShape::Sphere { radius: 0.4 })
            .world_direction(Vector3::y())
            .cone(30.0)
            .speed(0.5, 1.5)
            .forces(Forces { gravity: -0.05, drag: 0.8, wind: 1.0, turbulence: 1.2 })
            .spin(-30.0, 30.0)
            .faceted(6)
            .size_over_life(3.5, 18.0)
            .color_over_life([0.22, 0.22, 0.22, 0.7], [0.4, 0.4, 0.4, 0.0])
            .max_particles(45),
    )
}

// Flames off something burning: short tongues streaming back off it
pub fn fire() -> ParticleEffect {
    scaled_by_intensity(
        ParticleEffect::new()
            .rate(6.0)
            .per_meter(0.06)
            .lifetime(0.35, 0.7)
            .shape(EmissionShape::Sphere { radius: 0.5 })
            .world_direction(Vector3::y())
            .cone(25.0)
            .speed(1.0, 3.0)
            .forces(Forces { gravity: -0.3, drag: 1.5, wind: 0.3, turbulence: 1.0 })
            .spin(-40.0, 40.0)
            .faceted(6)
            .size_over_life(4.0, 1.0)
            .color_over_life([1.0, 0.7, 0.3, 0.95], [0.9, 0.2, 0.05, 0.0])
            .brightness(4.0)
            .additive()
            .max_particles(35),
    )
}

// A burning wreck's black smoke: thick, by the meter falling and a column once it's down
pub fn wreck_smoke() -> ParticleEffect {
    ParticleEffect::new()
        .rate(1.0)
        .per_meter(0.03)
        .lifetime(7.0, 11.0)
        .shape(EmissionShape::Sphere { radius: 1.5 })
        .world_direction(Vector3::y())
        .cone(25.0)
        .speed(2.5, 5.0)
        .forces(Forces { gravity: -1.0, drag: 1.0, wind: 0.8, turbulence: 0.3 })
        .spin(-20.0, 20.0)
        .faceted(6)
        .size_over_life(7.0, 60.0)
        .color_over_life([0.06, 0.06, 0.06, 0.85], [0.25, 0.25, 0.25, 0.0])
        .max_particles(70)
}

pub fn wreck_fire() -> ParticleEffect {
    ParticleEffect::new()
        .rate(4.0)
        .per_meter(0.1)
        .lifetime(0.5, 1.0)
        .shape(EmissionShape::Sphere { radius: 1.8 })
        .world_direction(Vector3::y())
        .cone(20.0)
        .speed(2.0, 4.5)
        .forces(Forces { gravity: -0.3, drag: 1.5, wind: 0.3, turbulence: 1.0 })
        .spin(-40.0, 40.0)
        .faceted(6)
        .size_over_life(8.0, 2.0)
        .color_over_life([1.0, 0.75, 0.3, 0.95], [0.9, 0.25, 0.05, 0.0])
        .brightness(5.0)
        .additive()
        .max_particles(50)
}

// The jet blowing up: `size` 1 breaking up in the air, bigger into the ground
pub fn explosion(id: &str, at: Vector3<f32>, size: f32) -> Node {
    let fireball = ParticleEffect::new()
        .rate(0.0)
        .burst(5, None)
        .lifetime(0.6, 1.5)
        .shape(EmissionShape::Sphere { radius: 4.0 * size })
        .world_direction(Vector3::y())
        .cone(180.0)
        .speed(12.0 * size, 35.0 * size)
        .drag(3.0)
        .spin(-40.0, 40.0)
        .faceted(6)
        .size_over_life(18.0 * size, 50.0 * size)
        .color_over_life([1.0, 0.7, 0.3, 1.0], [0.7, 0.2, 0.05, 0.0])
        .brightness(7.0)
        .additive()
        .max_particles(5);
    let debris = ParticleEffect::new()
        .rate(0.0)
        .burst(6, None)
        .lifetime(1.5, 3.0)
        .shape(EmissionShape::Sphere { radius: 2.0 * size })
        .world_direction(Vector3::y())
        .cone(180.0)
        .speed(25.0, 70.0)
        .forces(Forces { gravity: 1.0, drag: 0.3, wind: 0.0, turbulence: 0.0 })
        .faceted(6)
        .size_over_life(3.0, 1.0)
        .color_over_life([1.0, 0.6, 0.2, 1.0], [0.3, 0.1, 0.05, 0.0])
        .brightness(5.0)
        .additive()
        .max_particles(6);
    let smoke = ParticleEffect::new()
        .rate(0.0)
        .burst(4, None)
        .lifetime(5.0, EXPLOSION_SECONDS)
        .shape(EmissionShape::Sphere { radius: 6.0 * size })
        .world_direction(Vector3::y())
        .cone(180.0)
        .speed(5.0 * size, 15.0 * size)
        .forces(Forces { gravity: -0.15, drag: 1.0, wind: 1.0, turbulence: 0.3 })
        .spin(-20.0, 20.0)
        .faceted(6)
        .size_over_life(22.0 * size, 75.0 * size)
        .color_over_life([0.08, 0.07, 0.06, 0.85], [0.25, 0.25, 0.25, 0.0])
        .max_particles(4);
    Node::new(id)
        .with_property(Transform3D { position: at, ..Default::default() })
        .with_property(
            ParticleEmitters::new()
                .add("fireball", Emitter::particles(fireball))
                .add("debris", Emitter::particles(debris))
                .add("smoke", Emitter::particles(smoke)),
        )
        .with_behavior(Expires(EXPLOSION_SECONDS))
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
