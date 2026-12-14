//! What the gun looks like: the tracers and the muzzle flash (emitters on
//! the jet, at its muzzle - lit while it fires), and where the rounds end:
//! sparks on an aircraft, dust off the ground, a splash on the sea - each a
//! node of its own with a single emitter, for a moment.
//!
//! The engine keeps at most 256 particle emitters alive at once, every
//! effect in the game's together, and each costs its upload and draw every
//! frame until its last particle dies - so an impact is one emitter, short
//! lived, and they're spaced out (see bullets::IMPACT_EFFECT_EVERY).

use nalgebra::Vector3;

use pankarta_software::core::app::App;
use pankarta_software::particles::{EmissionShape, Emitter as EngineEmitter, Facing, Forces, ParticleEffect};
use pankarta_software::prelude::{Behavior, SceneAccess};
use pankarta_software::scene_manager::node::properties::Transform3D;
use pankarta_software::scene_manager::node::Node;

use super::{DISPERSION_DEG, DRAG, LIFETIME};

/// How long an impact's node is kept (s): long enough for its burst.
const IMPACT_SECONDS: f32 = 0.2;
/// One round in this many is a tracer (the belt's mix).
pub const TRACER_EVERY: f32 = 5.0;
/*
    How far ahead of the muzzle the tracers start (m): right there - each streak trails back along the way it came,
    never longer than it has flown (the engine's Facing::Velocity), so a fresh one is a dot at the muzzle.
*/
pub const TRACER_START: f32 = 0.0;

/*
    The tracers: a glowing streak every TRACER_EVERY-th round of the gun's `rate` a second, out along the emitter's
    +Z at `muzzle_velocity` on top of the jet's - falling and slowing exactly as the rounds do (gravity, DRAG, no
    wind), so the stream shows where the rounds go. Streaked along their way out of the barrel; tiny at the muzzle
    (it's a metre or two from the pilot's eye) and wider the older (farther) they are, so they still read a couple
    of km out.
*/
pub fn tracers(rate: f32, muzzle_velocity: f32) -> ParticleEffect {
    let rate = rate / TRACER_EVERY;
    ParticleEffect::new()
        .rate(rate)
        .lifetime(LIFETIME * 0.6, LIFETIME * 0.7)
        .shape(EmissionShape::Point)
        .direction(Vector3::z())
        .cone(DISPERSION_DEG)
        .speed(muzzle_velocity, muzzle_velocity)
        .inherit_velocity(1.0)
        .forces(Forces { gravity: 1.0, drag: DRAG, wind: 0.0, turbulence: 0.0 })
        .facing(Facing::Velocity { stretch: 0.01 })
        .size_over_life(0.03, 1.6)
        .color_over_life([1.0, 0.62, 0.22, 1.0], [1.0, 0.35, 0.1, 0.6])
        .brightness(6.0)
        .additive()
        .max_particles((rate * LIFETIME).ceil() as u32 + 16)
}

/*
    The muzzle flash: a small flicker of fire at the barrels while it shoots. Small and dim on purpose: the muzzle
    is a metre or two from the pilot's eye, where anything bigger fills the view with glare.
*/
pub fn flash() -> ParticleEffect {
    ParticleEffect::new()
        .rate(40.0)
        .lifetime(0.02, 0.04)
        .shape(EmissionShape::Sphere { radius: 0.05 })
        .direction(Vector3::z())
        .cone(20.0)
        .speed(4.0, 10.0)
        .inherit_velocity(1.0)
        .size_over_life(0.12, 0.3)
        .color_over_life([1.0, 0.75, 0.35, 0.9], [1.0, 0.4, 0.1, 0.0])
        .brightness(3.0)
        .additive()
        .max_particles(4)
}

/*
    Where the rounds end, the damage effects' look (aircraft::damage::effects): a few big flat hexagons facing the
    camera, unlit - no fine detail.
*/

// Rounds striking an aircraft: a flash of flame
pub(super) fn sparks(id: &str, at: Vector3<f32>) -> Node {
    let sparks = ParticleEffect::new()
        .rate(0.0)
        .burst(3, None)
        .lifetime(0.15, 0.35)
        .shape(EmissionShape::Sphere { radius: 0.3 })
        .world_direction(Vector3::y())
        .cone(180.0)
        .speed(2.0, 6.0)
        .forces(Forces { gravity: 0.0, drag: 3.0, wind: 0.0, turbulence: 0.0 })
        .faceted(6)
        .size_over_life(1.6, 0.5)
        .color_over_life([1.0, 0.7, 0.3, 0.95], [0.9, 0.2, 0.05, 0.0])
        .brightness(4.0)
        .additive()
        .max_particles(3);
    impact(id, at, sparks)
}

// Rounds into the ground: dirt thrown up
pub(super) fn dust(id: &str, at: Vector3<f32>) -> Node {
    let dirt = ParticleEffect::new()
        .rate(0.0)
        .burst(2, None)
        .lifetime(1.2, 2.2)
        .shape(EmissionShape::Sphere { radius: 0.5 })
        .world_direction(Vector3::y())
        .cone(45.0)
        .speed(3.0, 8.0)
        .forces(Forces { gravity: 0.3, drag: 2.0, wind: 1.0, turbulence: 0.4 })
        .faceted(6)
        .size_over_life(2.5, 7.0)
        .color_over_life([0.5, 0.43, 0.33, 0.85], [0.6, 0.55, 0.45, 0.0])
        .max_particles(2);
    impact(id, at, dirt)
}

// Rounds into the sea: a spout of spray
pub(super) fn splash(id: &str, at: Vector3<f32>) -> Node {
    let spray = ParticleEffect::new()
        .rate(0.0)
        .burst(3, None)
        .lifetime(0.8, 1.3)
        .shape(EmissionShape::Disk { radius: 0.3 })
        .world_direction(Vector3::y())
        .cone(15.0)
        .speed(8.0, 16.0)
        .forces(Forces { gravity: 1.0, drag: 0.5, wind: 0.5, turbulence: 0.0 })
        .faceted(6)
        .size_over_life(1.2, 3.0)
        .color_over_life([0.9, 0.95, 1.0, 0.8], [0.9, 0.95, 1.0, 0.0])
        .max_particles(3);
    impact(id, at, spray)
}

/*
    One emitter straight on the node (not the game's ParticleEmitters, which mirrors each emitter onto a node of
    its own every frame). The node only has to be there for its burst: once it's gone the engine keeps the emitter
    until its particles have died, so it's removed right after.
*/
fn impact(id: &str, at: Vector3<f32>, effect: ParticleEffect) -> Node {
    Node::new(id)
        .with_property(Transform3D { position: at, ..Transform3D::default() })
        .with_property(EngineEmitter::particles(effect))
        .with_behavior(Expires(IMPACT_SECONDS))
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
