//! Gun rounds in flight - every aircraft's, on one node (`BULLETS`) the
//! scene puts up once.
//!
//! A gun (prefabs::aircraft::armament::Gun) hands its rounds over with
//! `fire` - from its muzzle, along the jet's nose with a little dispersion,
//! at its muzzle velocity on top of the jet's. From then on `Bullets` flies
//! them every frame: falling under gravity and slowed by the air (`DRAG`,
//! the same law the tracers' particles follow - see effects::tracers - so
//! what's seen is where they go), each frame's path a ray through the
//! physics world. What it meets ends the round there:
//! - an aircraft: the part it struck takes the round's damage (see
//!   prefabs::aircraft::damage), a shove where it was hit (its momentum) and
//!   sparks;
//! - a ground unit: a round's damage to it, and dust;
//! - the ground: a puff of dust;
//! - the sea: a splash.
//! Past LIFETIME it's spent and gone.

mod effects;

pub use effects::{flash, tracers, TRACER_START};

use nalgebra::Vector3;
use rand::Rng;

use pankarta_software::core::app::App;
use pankarta_software::physics::PhysicsWorld;
use pankarta_software::prelude::{Behavior, SceneAccess};
use pankarta_software::scene_manager::node::properties::Transform3D;
use pankarta_software::scene_manager::node::Node;

use crate::prefabs::aircraft::aircraft::Aircraft;
use crate::prefabs::aircraft::damage;
use crate::prefabs::ground_unit::GroundUnit;

/// The node they fly on.
pub const BULLETS: &str = "bullets";
/// How fast the air slows a round (1/s, of its speed): ~1 300 m/s out of a
/// fast jet's gun, ~960 a second later, ~710 after two - about 2 km.
pub const DRAG: f32 = 0.3;
/// Seconds a round flies before it's spent.
pub const LIFETIME: f32 = 4.0;
/// How far off the line of fire a round can go (degrees): the gun's
/// dispersion, ~8 mils across.
pub const DISPERSION_DEG: f32 = 0.23;
/// The projectile alone (kg) - what shoves what it hits.
const PROJECTILE_MASS: f32 = 0.1;
/// At most one impact effect this often (s), on the ground or the sea and on
/// aircraft each: a burst is a stream of puffs, not one per round - every
/// one is a particle emitter until its last particle dies, and the engine
/// has 256 for everything (see effects).
const IMPACT_EFFECT_EVERY: f32 = 0.1;
const HIT_EFFECT_EVERY: f32 = 0.05;

/// One round in flight.
#[derive(Clone, Debug)]
pub struct Round {
    pub position: Vector3<f32>,
    pub velocity: Vector3<f32>,
    pub age: f32,
    /// The aircraft that fired it, by name - never hit by its own rounds.
    pub shooter: String,
}

/// The rounds in flight - a property on the `BULLETS` node, filled by the
/// guns (`fire`) and flown by its `Bullets` behavior.
#[derive(Default)]
pub struct Rounds(pub Vec<Round>);

/// What a round ran into.
#[derive(Clone, Debug, PartialEq)]
enum Struck {
    Aircraft(String),
    Unit(String), // a ground unit
    Ground,
    Water,
}

/// The node: put it up once with the scene.
pub fn node() -> Node {
    Node::new(BULLETS)
        .with_property(Transform3D::default())
        .with_property(Rounds::default())
        .with_behavior(Bullets { since_impact: IMPACT_EFFECT_EVERY, since_hit: HIT_EFFECT_EVERY, spawned: 0 })
}

/*
    `count` rounds out of `shooter`'s gun this frame (`dt`): its muzzle at `muzzle` now, moving with the jet
    (`velocity`), firing along `direction` at `muzzle_velocity`. They went out spread over the frame, so each is
    put where it'd be by now - flown from where the muzzle was when it left.
*/
pub fn fire(
    scene: &mut SceneAccess,
    shooter: &str,
    muzzle: Vector3<f32>,
    velocity: Vector3<f32>,
    direction: Vector3<f32>,
    muzzle_velocity: f32,
    count: u32,
    gravity: Vector3<f32>,
    dt: f32,
) {
    let Some(rounds) = scene.get_node_mut(BULLETS).and_then(|node| node.get_property_mut::<Rounds>()) else {
        return;
    };
    let Some(direction) = direction.try_normalize(1e-6) else { return };
    let mut rng = rand::thread_rng();
    for index in 0..count {
        let ago = dt * (index as f32 + 0.5) / count as f32;
        let aim = disperse(direction, rng.gen::<f32>(), rng.gen::<f32>());
        let (position, velocity) =
            ballistic(muzzle - velocity * ago, velocity + aim * muzzle_velocity, gravity, ago);
        rounds.0.push(Round { position, velocity, age: ago, shooter: shooter.to_owned() });
    }
}

// `direction` turned off by up to DISPERSION_DEG, evenly over the cone's disk (`u`, `v` in 0..1)
fn disperse(direction: Vector3<f32>, u: f32, v: f32) -> Vector3<f32> {
    let across = if direction.y.abs() < 0.9 { Vector3::y() } else { Vector3::x() };
    let side = direction.cross(&across).normalize();
    let up = side.cross(&direction);
    let off = DISPERSION_DEG.to_radians().tan() * u.sqrt();
    let turn = v * std::f32::consts::TAU;
    (direction + (side * turn.cos() + up * turn.sin()) * off).normalize()
}

/*
    Where a round is and how fast it goes after `dt` seconds from `position` at `velocity`: gravity, and the air
    taking DRAG of its speed a second - solved exactly, so a long frame is as right as a short one.
*/
pub fn ballistic(
    position: Vector3<f32>,
    velocity: Vector3<f32>,
    gravity: Vector3<f32>,
    dt: f32,
) -> (Vector3<f32>, Vector3<f32>) {
    let decay = (-DRAG * dt).exp();
    let terminal = gravity / DRAG;
    (
        position + terminal * dt + (velocity - terminal) * (1.0 - decay) / DRAG,
        terminal + (velocity - terminal) * decay,
    )
}

/// Where a round leaving `position` at `velocity` would hit, and after how
/// long - the A-G strafing pipper. None if it's spent first.
pub fn impact(
    physics: &PhysicsWorld,
    mut position: Vector3<f32>,
    mut velocity: Vector3<f32>,
    shooter: &str,
) -> Option<(Vector3<f32>, f32)> {
    const STEP: f32 = 0.1;
    let mut time = 0.0;
    while time < LIFETIME {
        let (next, moving) = ballistic(position, velocity, physics.gravity(), STEP);
        let path = next - position;
        if let Some(hit) = physics.cast_ray(position, path, path.magnitude(), Some(shooter)) {
            return Some((hit.point, time + STEP * hit.distance / path.magnitude().max(1e-3)));
        }
        (position, velocity) = (next, moving);
        time += STEP;
    }
    None
}

/// The `BULLETS` node's behavior - see the module doc.
struct Bullets {
    since_impact: f32, // s since the last effect on the ground or the sea
    since_hit: f32,    // and on an aircraft
    spawned: u32,
}

impl Behavior for Bullets {
    // The world moved (floating origin): the rounds' positions are their own numbers
    fn on_origin_shift(&mut self, node: &mut Node, _scene: &mut SceneAccess, _app: &mut App, shift: Vector3<f32>) {
        if let Some(rounds) = node.get_property_mut::<Rounds>() {
            for round in &mut rounds.0 {
                round.position += shift;
            }
        }
    }

    fn update(&mut self, node: &mut Node, scene: &mut SceneAccess, app: &mut App) {
        let _timed = pankarta_software::core::tooling::profile::scope("bullets update");
        if app.time.is_paused() {
            return;
        }
        let Some(rounds) = node.get_property_mut::<Rounds>() else { return };
        let dt = app.time.delta_time;
        let gravity = app.physics.gravity();
        // A world height, into the scene's local numbers (the floating origin moves up too)
        let sea_level = app.particles.sea_level().map(|sea| sea - app.origin.origin().y as f32);
        self.since_impact += dt;
        self.since_hit += dt;

        let mut impacts: Vec<(Struck, Vector3<f32>, Vector3<f32>, String)> = Vec::new();
        rounds.0.retain_mut(|round| {
            let (position, velocity) = ballistic(round.position, round.velocity, gravity, dt);
            let path = position - round.position;
            let hit = app.physics.cast_ray(round.position, path, path.magnitude(), Some(&round.shooter));
            let struck = match hit {
                Some(hit) => {
                    let is_aircraft = hit
                        .node
                        .as_deref()
                        .and_then(|id| scene.get_node(id))
                        .is_some_and(|node| node.get_behavior::<Aircraft>().is_some());
                    let is_unit = hit
                        .node
                        .as_deref()
                        .and_then(|id| scene.get_node(id))
                        .is_some_and(|node| node.get_behavior::<GroundUnit>().is_some());
                    let what = match (is_aircraft, hit.node) {
                        (true, Some(id)) => Struck::Aircraft(id),
                        (false, Some(id)) if is_unit => Struck::Unit(id),
                        _ => Struck::Ground,
                    };
                    Some((what, hit.point))
                }
                None => sea_level.filter(|sea| position.y < *sea).map(|sea| {
                    // Where it went in: along this frame's path, at the surface
                    let fraction = ((round.position.y - sea) / (round.position.y - position.y)).clamp(0.0, 1.0);
                    (Struck::Water, round.position + path * fraction)
                }),
            };
            if let Some((what, at)) = struck {
                impacts.push((what, at, round.velocity, round.shooter.clone()));
                return false;
            }
            round.position = position;
            round.velocity = velocity;
            round.age += dt;
            round.age < LIFETIME
        });

        let mut reported: Vec<(String, String, u32)> = Vec::new();
        for (what, at, velocity, shooter) in impacts {
            if let Struck::Unit(id) = &what {
                if let Some(unit) = scene.get_node_mut(id).and_then(|node| node.get_behavior_mut::<GroundUnit>()) {
                    unit.take_damage(damage::ROUND_DAMAGE, &shooter, "GUN");
                }
            }
            if let Struck::Aircraft(id) = &what {
                let pose = app.physics.body(id).map(|body| (*body.translation(), *body.rotation(), *body.linvel()));
                if let Some((position, rotation, moving)) = pose {
                    let push = (velocity - moving) * PROJECTILE_MASS;
                    if let Some(body) = app.physics.body_mut(id) {
                        body.apply_impulse_at_point(push, at.into(), true);
                    }
                    if let Some(aircraft) = scene.get_node_mut(id).and_then(|node| node.get_behavior_mut::<Aircraft>()) {
                        aircraft.take_hit(at, position, rotation, &shooter);
                    }
                }
                match reported.iter_mut().find(|(target, by, _)| target == id && *by == shooter) {
                    Some((_, _, hits)) => *hits += 1,
                    None => reported.push((id.clone(), shooter, 1)),
                }
            }
            let since = match what {
                Struck::Aircraft(_) => &mut self.since_hit,
                Struck::Unit(_) | Struck::Ground | Struck::Water => &mut self.since_impact,
            };
            let every = if matches!(what, Struck::Aircraft(_)) { HIT_EFFECT_EVERY } else { IMPACT_EFFECT_EVERY };
            if *since >= every {
                *since = 0.0;
                self.spawned += 1;
                let id = format!("{BULLETS}:impact:{}", self.spawned);
                scene.spawn(match what {
                    Struck::Aircraft(_) => effects::sparks(&id, at),
                    Struck::Unit(_) | Struck::Ground => effects::dust(&id, at),
                    Struck::Water => effects::splash(&id, at),
                });
            }
        }
        for (target, shooter, hits) in reported {
            println!("{target} hit by {shooter}'s gun ({hits} round{})", if hits == 1 { "" } else { "s" });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRAVITY: Vector3<f32> = Vector3::new(0.0, -9.81, 0.0);

    #[test]
    fn a_round_slows_and_drops() {
        let (position, velocity) = ballistic(Vector3::zeros(), Vector3::new(0.0, 0.0, -1_300.0), GRAVITY, 2.0);
        assert!((700.0..720.0).contains(&velocity.magnitude()), "{} m/s after 2 s", velocity.magnitude());
        assert!((1_900.0..2_100.0).contains(&-position.z), "{} m in 2 s", -position.z);
        assert!(position.y < -15.0 && position.y > -20.0, "drops {} m", -position.y);
    }

    #[test]
    fn one_long_step_is_many_short_ones() {
        let start = (Vector3::zeros(), Vector3::new(300.0, 50.0, -1_000.0));
        let once = ballistic(start.0, start.1, GRAVITY, 1.0);
        let mut stepped = start;
        for _ in 0..120 {
            stepped = ballistic(stepped.0, stepped.1, GRAVITY, 1.0 / 120.0);
        }
        assert!((once.0 - stepped.0).magnitude() < 1e-2);
    }

    #[test]
    fn dispersion_stays_inside_its_cone() {
        let ahead = -Vector3::z();
        for (u, v) in [(0.0, 0.0), (1.0, 0.25), (1.0, 0.8), (0.5, 0.5)] {
            let off = disperse(ahead, u, v).angle(&ahead).to_degrees();
            assert!(off <= DISPERSION_DEG + 1e-3, "{off} deg");
        }
    }
}
