/*
    Flares and chaff in the air, once a jet's dispensers have let them go (aircraft::armament::countermeasures).
    Each is a node of its own that flies itself (`Decoy`):
    - a flare is thrown clear, slows in the air and falls, burning hot for FLARE_BURN_SECONDS - a heat source an IR
      missile can be pulled onto (publish_airspace puts every burning one up as a `TargetTrack`, `decoy` set);
    - chaff blooms into a cloud of foil that hangs and drifts down - for radar missiles, once there are any.
    Spent, its emitters stop and the node stays a moment for the last of it to fade.

    They look like the damage effects: a few big flat hexagons facing the camera, unlit.
*/

use nalgebra::{UnitQuaternion, Vector3};
use pankarta_software::particles::{EmissionShape, Forces, ParticleEffect};
use pankarta_software::prelude::*;

use crate::ext::emitters::{Emitter, ParticleEmitters};
use crate::prefabs::aircraft::armament::Countermeasure;
use crate::prefabs::projectile::missile::TargetTrack;

// A flare's heat at full burn (a jet on full afterburner is 12 - see missile::heat), how quickly it lights (s),
// how long it burns (s)
pub const FLARE_HEAT: f32 = 40.0;
const FLARE_LIGHT_SECONDS: f32 = 0.15;
pub const FLARE_BURN_SECONDS: f32 = 4.5;
// How quickly the air slows them (1/s): a flare's a heavy pellet, chaff a cloud of foil that all but stops
const FLARE_DRAG: f32 = 1.2;
const CHAFF_DRAG: f32 = 3.0;
const GRAVITY: Vector3<f32> = Vector3::new(0.0, -9.81, 0.0);
const CHAFF_GRAVITY: f32 = 0.1; // chaff's foil barely falls
const CHAFF_SECONDS: f32 = 4.0;
const FADE_SECONDS: f32 = 4.0; // a spent one's node kept for its last smoke to fade

pub struct Decoy {
    pub kind: Countermeasure,
    velocity: Vector3<f32>,
    age: f32,
    spent: bool,
}

impl Decoy {
    // How hot it is now: a flare lighting, burning, dying down; chaff none
    pub fn heat(&self) -> f32 {
        match self.kind {
            Countermeasure::Chaff => 0.0,
            Countermeasure::Flare => {
                let lit = (self.age / FLARE_LIGHT_SECONDS).min(1.0);
                let left = (1.0 - self.age / FLARE_BURN_SECONDS).max(0.0);
                FLARE_HEAT * lit * left
            }
        }
    }

    fn lifetime(&self) -> f32 {
        match self.kind {
            Countermeasure::Flare => FLARE_BURN_SECONDS,
            Countermeasure::Chaff => CHAFF_SECONDS,
        }
    }

    // What the missiles see of it: a burning flare, None once it's out (or chaff)
    pub fn track(&self, id: &str, position: Vector3<f32>) -> Option<TargetTrack> {
        let heat = self.heat();
        (heat > 0.05).then(|| TargetTrack {
            name: id.to_owned(),
            position,
            velocity: self.velocity,
            heat,
            decoy: true,
            rotation: UnitQuaternion::identity(),
            colliders: Vec::new(),
            reach: 0.0,
        })
    }
}

// `kind` let go at `position` (the world), moving at `velocity` (the jet's plus the dispenser's throw)
pub fn decoy(id: &str, kind: Countermeasure, position: Vector3<f32>, velocity: Vector3<f32>) -> Node {
    let emitters = match kind {
        Countermeasure::Flare => flare_emitters(),
        Countermeasure::Chaff => chaff_emitters(),
    };
    Node::new(id)
        .with_property(Transform3D { position, ..Default::default() })
        .with_property(emitters)
        .with_behavior(Decoy { kind, velocity, age: 0.0, spent: false })
}

impl Behavior for Decoy {
    fn update(&mut self, node: &mut Node, scene: &mut SceneAccess, app: &mut App) {
        if app.time.is_paused() {
            return;
        }
        let dt = app.time.delta_time;
        let (drag, gravity) = match self.kind {
            Countermeasure::Flare => (FLARE_DRAG, GRAVITY),
            Countermeasure::Chaff => (CHAFF_DRAG, GRAVITY * CHAFF_GRAVITY),
        };
        self.velocity += (gravity - self.velocity * drag) * dt;
        self.age += dt;
        if let Some(transform) = node.get_property_mut::<Transform3D>() {
            transform.position += self.velocity * dt;
        }

        // Spent: it stops, what it left fades, then it goes
        if !self.spent && self.age >= self.lifetime() {
            self.spent = true;
            if let Some(emitters) = node.get_property_mut::<ParticleEmitters>() {
                for (_, emitter) in emitters.iter_mut() {
                    emitter.enabled = false;
                }
            }
        }
        if self.age >= self.lifetime() + FADE_SECONDS {
            scene.despawn(node.id.clone());
        }
    }
}

// A flare: a white-hot core and a trail of white smoke hanging behind it
fn flare_emitters() -> ParticleEmitters {
    let core = ParticleEffect::new()
        .rate(12.0)
        .lifetime(0.15, 0.3)
        .shape(EmissionShape::Sphere { radius: 0.3 })
        .world_direction(Vector3::y())
        .cone(180.0)
        .speed(0.5, 2.0)
        .drag(4.0)
        .faceted(6)
        .size_over_life(2.5, 0.8)
        .color_over_life([1.0, 0.95, 0.8, 1.0], [1.0, 0.5, 0.1, 0.0])
        .brightness(10.0)
        .additive()
        .max_particles(6);
    let smoke = ParticleEffect::new()
        .rate(0.0)
        .per_meter(0.12)
        .lifetime(FADE_SECONDS * 0.6, FADE_SECONDS)
        .shape(EmissionShape::Sphere { radius: 0.2 })
        .world_direction(Vector3::y())
        .cone(180.0)
        .speed(0.2, 1.0)
        .forces(Forces { gravity: -0.02, drag: 1.0, wind: 0.6, turbulence: 0.3 })
        .faceted(6)
        .size_over_life(3.0, 9.0)
        .color_over_life([0.95, 0.95, 0.95, 0.6], [0.9, 0.9, 0.9, 0.0])
        .max_particles(80);
    ParticleEmitters::new()
        .add("core", Emitter::particles(core))
        .add("smoke", Emitter::particles(smoke))
}

// Chaff: a few glints of foil blooming out into a cloud and drifting
fn chaff_emitters() -> ParticleEmitters {
    let foil = ParticleEffect::new()
        .rate(0.0)
        .burst(8, None)
        .lifetime(CHAFF_SECONDS * 0.6, CHAFF_SECONDS)
        .shape(EmissionShape::Sphere { radius: 0.5 })
        .world_direction(Vector3::y())
        .cone(180.0)
        .speed(2.0, 6.0)
        .forces(Forces { gravity: 0.05, drag: 2.5, wind: 1.0, turbulence: 1.0 })
        .faceted(6)
        .size_over_life(1.2, 2.5)
        .color_over_life([0.85, 0.87, 0.9, 0.9], [0.75, 0.77, 0.8, 0.0])
        .max_particles(8);
    ParticleEmitters::new().add("foil", Emitter::particles(foil))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flare_lights_burns_and_dies() {
        let flare = |age| Decoy { kind: Countermeasure::Flare, velocity: Vector3::zeros(), age, spent: false }.heat();
        assert!(flare(0.0) < 1.0);
        assert!(flare(0.3) > 30.0);
        assert!(flare(FLARE_BURN_SECONDS) <= 0.0);
    }
}
