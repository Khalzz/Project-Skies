//! `Missile` - a missile node's behavior: it flies itself.
//!
//! Every frame the game runs it steps its `MissileFlight` through the
//! airspace (see airspace::Airspace), moves its model there and its smoke
//! trail to its tail (laying smoke while the motor burns), and lights its
//! plume. When the flight ends - its fuze, the ground, the sea, out of time
//! - it sets its warhead off on every aircraft still flying (each one's
//! physics works out what the blast reaches), leaves an explosion, lets its
//! trail fade, and removes itself.
//!
//! It flies in `update`, after the scene has put up this frame's airspace,
//! so it sees the aircraft where they are now - and anything that follows
//! it from the scene's update (the camera) asks where it'll be once this
//! frame's flown (`camera_pose`).

use crate::prefabs::ground_unit::GroundUnit;
use nalgebra::{Point3, UnitQuaternion, Vector3};

use pankarta_software::core::app::App;
use pankarta_software::prelude::{Behavior, SceneAccess};
use pankarta_software::scene_manager::node::properties::{Model, Transform3D};
use pankarta_software::scene_manager::node::Node;

use super::airspace::{Airspace, AIRSPACE};
use super::effects::{self, PLUME_MESH, SMOKE};
use super::flight::{MissileFlight, Outcome, Surroundings};
use super::ground::{Ground, Grounds, PhysicsGround};
use crate::prefabs::aircraft::aircraft::Aircraft;
use crate::ext::emitters::ParticleEmitters;
use std::sync::Arc;

use crate::prefabs::projectile::spec::ProjectileSpec;
use crate::prefabs::radar::emitter::{Emitter, ThreatState};
use crate::prefabs::radar::rwr::MISSILE_SEEKER;

/// How far apart a missile's trail points are (m), and how many it keeps -
/// for the editor to draw its path.
const TRAIL_STEP: f32 = 25.0;
const TRAIL_POINTS: usize = 400;

/// A missile in flight as the editor's telemetry shows it.
pub struct MissileTelemetry {
    pub weapon: String,
    pub shooter: String,
    pub position: Vector3<f32>,
    pub velocity: Vector3<f32>,
    /// Seconds since launch.
    pub time: f32,
    /// Its motor's still burning.
    pub burning: bool,
    /// The aircraft its seeker's on, by name - none: lost, or on the sun.
    pub target: Option<String>,
    /// Where it's been, oldest first.
    pub trail: Vec<Vector3<f32>>,
}

/// A missile in flight, as F10's map shows it.
pub struct MissileTrack {
    pub position: Vector3<f32>,
    pub velocity: Vector3<f32>,
    /// The aircraft that fired it, by name.
    pub shooter: String,
}

/// A warhead going off - where, how far it reaches, how much HP it takes
/// off a surface it touches, the shove where it touches a jet (N s), and
/// who fired what.
struct BlastEvent {
    at: Vector3<f32>,
    /// Seconds into this frame it went off: the aircraft are still where
    /// they were at its start, so against them it's that much of their
    /// flight back.
    after: f32,
    radius: f32,
    damage: f32,
    impulse: f32,
    shooter: String,
    weapon: String,
}

/// A missile node's behavior - see the module doc.
pub struct Missile {
    /// Which one fired it is, from the first - its node's id.
    number: u32,
    spec: Arc<ProjectileSpec>,
    flight: MissileFlight,
    /// The aircraft that fired it, by name - its fuze never goes off on it.
    shooter: String,
    /// Where it's been, a point every TRAIL_STEP meters or so (at most
    /// TRAIL_POINTS).
    trail: Vec<Vector3<f32>>,
    /// For the plume's flicker (s).
    clock: f32,
    /// Its flight's over - it's on its way out of the scene.
    ended: bool,
}

impl Missile {
    /// The aircraft it's homing on by radar - its own (active) or its launcher's (semi-active) - by name: what a
    /// radar warning receiver hears as a launch. None for a heat seeker, an unguided one, or one that's done.
    pub fn radar_homing_on(&self) -> Option<&str> {
        let radar = self.is_radar_guided();
        if !radar || self.ended {
            return None;
        }
        self.flight.target_aircraft()
    }

    // A radar seeker's guiding it (its own, or its launcher's lighting the target)
    pub fn is_radar_guided(&self) -> bool {
        self.spec.guidance.as_ref().is_some_and(|guidance| guidance.is_radar())
    }

    /// Where it is now.
    pub fn position(&self) -> Vector3<f32> {
        self.flight.position
    }

    pub(super) fn new(number: u32, shooter: &str, spec: Arc<ProjectileSpec>, flight: MissileFlight) -> Self {
        let trail = vec![flight.position];
        Self {
            number,
            spec,
            flight,
            shooter: shooter.to_owned(),
            trail,
            clock: 0.0,
            ended: false,
        }
    }

    /// Its node's id.
    pub fn id(&self) -> String {
        format!("missile:{}", self.number)
    }

    /// Its smoke trail's node's id.
    fn smoke_id(&self) -> String {
        format!("{}:smoke", self.id())
    }

    /// Which one fired it is, from the first.
    pub fn number(&self) -> u32 {
        self.number
    }

    /// What it is.
    pub fn spec(&self) -> &ProjectileSpec {
        &self.spec
    }

    /// Where its model goes - its position, turned along its flight (its
    /// model's own rotation on top).
    pub(super) fn pose(&self) -> (Vector3<f32>, UnitQuaternion<f32>) {
        (
            self.flight.position,
            self.flight.attitude * self.spec.model.rotation(),
        )
    }

    /// Where its smoke comes out - its tail.
    fn tail(&self) -> Vector3<f32> {
        self.flight.position - self.flight.heading() * self.spec.model.scale * 0.5
    }

    /// Where it'll be once it's flown this frame's `delta_time` and which
    /// way it's flying (+Z along its flight - without its model's own turn)
    /// - for the camera to ride along, placed from the scene's update,
    /// before the missile has flown (see the module doc). A frame's straight
    /// line is within centimeters of the curve it flies.
    pub fn camera_pose(&self, delta_time: f32) -> (Vector3<f32>, UnitQuaternion<f32>) {
        (
            self.flight.position + self.flight.velocity * delta_time,
            self.flight.attitude,
        )
    }

    /// For the editor's telemetry.
    pub fn telemetry(&self) -> MissileTelemetry {
        MissileTelemetry {
            weapon: self.spec.id.clone(),
            shooter: self.shooter.clone(),
            position: self.flight.position,
            velocity: self.flight.velocity,
            time: self.flight.time,
            burning: self.flight.burning(&self.spec),
            target: self.flight.target_aircraft().map(str::to_owned),
            trail: self.trail.clone(),
        }
    }

    /// Where it is, how it's moving, who fired it.
    pub fn track(&self) -> MissileTrack {
        MissileTrack {
            position: self.flight.position,
            velocity: self.flight.velocity,
            shooter: self.shooter.clone(),
        }
    }

    /// The aircraft it's homing on, by name, if it's a heat seeker - for
    /// the bots to react to.
    /// The node that fired it.
    pub fn shooter(&self) -> &str {
        &self.shooter
    }

    pub fn heat_seeker_target(&self) -> Option<&str> {
        self.spec.guidance.as_ref().is_some_and(|guidance| guidance.is_infrared())
            .then(|| self.flight.target_aircraft())
            .flatten()
    }

    /// Flies `delta_time` through the airspace, and moves its model and
    /// smoke there - ending it if that's how the step ended.
    fn fly(&mut self, node: &mut Node, scene: &mut SceneAccess, app: &mut App, delta_time: f32) {
        // The particles' sea level is a world height; the flight is in the scene's local numbers, which move with
        // the floating origin (up too, once the camera's high enough) - see WorldOrigin
        let sea_level = app.particles.sea_level().unwrap_or(0.0) - app.origin.origin().y as f32;
        let outcome = {
            let airspace = scene
                .get_node(AIRSPACE)
                .and_then(|node| node.get_property::<Airspace>());
            // The level's triangles (the old scenes) and the physics world's static bodies (the new ones)
            let physics_ground = PhysicsGround { physics: &app.physics, ignore: Some(&self.shooter) };
            let mut grounds: Vec<&dyn Ground> = vec![&physics_ground];
            if let Some(airspace) = airspace {
                grounds.push(&*airspace.ground);
            }
            let ground = Grounds(grounds);
            let surroundings = match airspace {
                Some(airspace) => Surroundings {
                    aircraft: &airspace.aircraft,
                    ground: Some(&ground),
                    sea_level,
                    sun: airspace.sun,
                    shooter: &self.shooter,
                },
                None => Surroundings {
                    shooter: &self.shooter,
                    ground: Some(&ground),
                    ..Surroundings::open(&[], sea_level)
                },
            };
            self.flight.step(&self.spec, delta_time, &surroundings)
        };

        if self
            .trail
            .last()
            .is_none_or(|last| (self.flight.position - last).magnitude() >= TRAIL_STEP)
        {
            self.trail.push(self.flight.position);
            if self.trail.len() > TRAIL_POINTS {
                self.trail.remove(0);
            }
        }
        let (position, rotation) = self.pose();
        if let Some(transform) = node.get_property_mut::<Transform3D>() {
            transform.position = position;
            transform.rotation = rotation;
        }
        let burning = self.flight.burning(&self.spec);
        let tail = self.tail();
        if let Some(smoke) = scene.get_node_mut(&self.smoke_id()) {
            if let Some(transform) = smoke.get_property_mut::<Transform3D>() {
                transform.position = tail;
                transform.rotation = rotation;
            }
            // Smoke only while the motor's burning.
            if let Some(emitter) = smoke
                .get_property_mut::<ParticleEmitters>()
                .and_then(|emitters| emitters.get_mut(SMOKE))
            {
                emitter.enabled = burning;
            }
        }

        let mut after = 0.0;
        let at = match outcome {
            Outcome::Flying => return,
            Outcome::Detonated { at, target, after: into_the_frame } => {
                after = into_the_frame;
                println!("{} detonated by {target}", self.spec.id);
                at
            }
            Outcome::HitGround { at } => {
                println!("{} hit the ground", self.spec.id);
                at
            }
            Outcome::HitWater { at } => {
                println!("{} went into the sea", self.spec.id);
                at
            }
            Outcome::SelfDestructed { at } => {
                println!("{} self-destructed", self.spec.id);
                at
            }
        };
        self.end(node, scene, app, at, after);
    }

    /// Its warhead goes off at `at`: onto every aircraft still flying, an
    /// explosion there, its smoke left to fade - and it's gone.
    fn end(&mut self, node: &Node, scene: &mut SceneAccess, app: &mut App, at: Vector3<f32>, after: f32) {
        self.ended = true;
        let blast = BlastEvent {
            at,
            after,
            radius: self.spec.warhead.lethal_radius,
            damage: self.spec.warhead.damage,
            impulse: self.spec.warhead.impulse,
            shooter: self.shooter.clone(),
            weapon: self.spec.id.clone(),
        };
        shove(scene, app, &blast);
        if let Some(emitter) = scene
            .get_node_mut(&self.smoke_id())
            .and_then(|node| node.get_property_mut::<ParticleEmitters>())
            .and_then(|emitters| emitters.get_mut(SMOKE))
        {
            emitter.enabled = false;
        }
        scene.spawn(effects::explosion(&format!("{}:explosion", node.id), at));
        scene.despawn(node.id.clone());
    }

    /// The plume: lit and flickering while the motor burns, hidden after.
    fn light_plume(&self, node: &mut Node) {
        let burning = self.flight.burning(&self.spec);
        // A quick, uneven flicker - two waves out of step.
        let flicker = 1.0 + 0.08 * (self.clock * 47.0).sin() + 0.05 * (self.clock * 83.0).sin();
        let Some(plume) = node
            .get_property_mut::<Model>()
            .and_then(|model| model.mesh_mut(PLUME_MESH))
        else {
            return;
        };
        plume.visible = burning;
        if burning {
            plume.transform.scale = plume.original_transform().scale * flicker;
        }
    }
}

// A warhead that isn't a missile's (a bomb's) going off at `at`: onto the aircraft and ground units round it
pub fn blast(
    scene: &mut SceneAccess,
    app: &mut App,
    at: Vector3<f32>,
    radius: f32,
    damage: f32,
    impulse: f32,
    shooter: &str,
    weapon: &str,
) {
    let event = BlastEvent { at, after: 0.0, radius, damage, impulse, shooter: shooter.to_owned(), weapon: weapon.to_owned() };
    shove(scene, app, &event);
}

// `blast` onto the ground units: by how close it is to their middle, nothing at the lethal radius
fn hurt_ground_units(scene: &mut SceneAccess, blast: &BlastEvent) {
    const MIDDLE: f32 = 1.5; // m over a unit's origin
    const HALF_SIZE: f32 = 3.0; // m from its middle to its sides: that close is a direct hit
    let units: Vec<String> = scene
        .nodes()
        .filter(|node| node.get_behavior::<GroundUnit>().is_some())
        .map(|node| node.id.clone())
        .collect();
    for id in units {
        let Some(node) = scene.get_node_mut(&id) else { continue };
        let Some(position) = node.get_property::<Transform3D>().map(|transform| transform.position) else { continue };
        let distance = ((position + Vector3::y() * MIDDLE - blast.at).norm() - HALF_SIZE).max(0.0);
        let strength = (1.0 - distance / blast.radius).clamp(0.0, 1.0);
        if let Some(unit) = node.get_behavior_mut::<GroundUnit>() {
            unit.take_damage(blast.damage * strength, &blast.shooter, &blast.weapon);
        }
    }
}

/*
    `blast` onto the new aircraft (prefabs::aircraft): measured to the closest point of the jet's colliders - as the
    fuze measures, so a warhead it sets off always reaches what set it off - the shove there, less the farther out,
    nothing at the lethal radius, and its damage onto each of the jet's parts (see prefabs::aircraft::damage).
*/
fn shove(scene: &mut SceneAccess, app: &mut App, blast: &BlastEvent) {
    hurt_ground_units(scene, blast);
    let aircraft: Vec<(String, Vector3<f32>)> = scene
        .nodes()
        .filter(|node| node.get_behavior::<Aircraft>().is_some())
        .filter_map(|node| Some((node.id.clone(), node.get_property::<Transform3D>()?.position)))
        .collect();
    for (id, seen_at) in aircraft {
        let Some(body) = app.physics.body(&id) else { continue };
        let center = body.center_of_mass().coords;
        // The blast as the jet's body has it: the missile saw the jet where it's drawn, `after` seconds ago
        let at = blast.at - body.linvel() * blast.after + (body.translation() - seen_at);
        if (center - at).magnitude() > blast.radius + 15.0 {
            continue;
        }
        let point_at = Point3::from(at);
        let reached = body
            .colliders()
            .iter()
            .filter_map(|&handle| app.physics.colliders.get(handle))
            .filter(|collider| collider.is_enabled() && !collider.is_sensor())
            .map(|collider| {
                let point = collider.shape().project_point(collider.position(), &point_at, true).point;
                (point, (point.coords - at).magnitude())
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        let Some((point, distance)) = reached.filter(|(_, distance)| *distance < blast.radius) else {
            continue;
        };
        let strength = 1.0 - distance / blast.radius;
        let push = (center - at).try_normalize(1e-6).unwrap_or_else(Vector3::y) * blast.impulse * strength;
        let mut pose = None;
        if let Some(body) = app.physics.body_mut(&id) {
            body.apply_impulse_at_point(push, point, true);
            pose = Some((*body.translation(), *body.rotation()));
        }
        if let Some((position, rotation)) = pose {
            if let Some(aircraft) = scene.get_node_mut(&id).and_then(|node| node.get_behavior_mut::<Aircraft>()) {
                aircraft.take_blast(at, position, rotation, blast.radius, blast.damage, &blast.shooter, &blast.weapon);
            }
        }
        println!(
            "{} hit by {}'s {} - {:.0} m from the blast",
            id, blast.shooter, blast.weapon, distance
        );
    }
}

// What an RWR hears of it (radar/emitter.rs): a launch while it homes - as its launcher's radar, if that's heard
impl Emitter for Missile {
    fn signal(&self) -> String {
        MISSILE_SEEKER.to_owned()
    }

    fn airborne(&self) -> bool {
        true
    }

    fn on(&self, own: &str, _source: &str) -> Option<ThreatState> {
        (self.radar_homing_on() == Some(own)).then_some(ThreatState::Launch)
    }

    fn launcher(&self) -> Option<&str> {
        Some(self.shooter())
    }
}

impl Behavior for Missile {
    /// Its smoke trail, at its tail.
    fn on_spawn(&mut self, node: &mut Node, scene: &mut SceneAccess, _app: &mut App) {
        let (_, rotation) = self.pose();
        scene.spawn(effects::smoke_trail(
            &self.smoke_id(),
            &node.id,
            self.tail(),
            rotation,
        ));
        println!(
            "Fox 2 - {} away{}",
            self.spec.id,
            self.flight
                .target_aircraft()
                .map(|target| format!(" at {target}"))
                .unwrap_or_default()
        );
    }

    /// The floating origin moved the world: the engine moved the node, but the flight is plain numbers in
    /// this behavior - left alone, `fly` would put the node straight back and the missile would be
    /// a kilometer or more off from every aircraft and from the ground, steering at where they aren't.
    fn on_origin_shift(&mut self, _node: &mut Node, _scene: &mut SceneAccess, _app: &mut App, shift: Vector3<f32>) {
        self.flight.position += shift;
        for point in &mut self.trail {
            *point += shift;
        }
    }

    fn update(&mut self, node: &mut Node, scene: &mut SceneAccess, app: &mut App) {
        let _timed = pankarta_software::core::tooling::profile::scope("missile update");
        if self.ended || app.time.is_paused() {
            return;
        }
        let delta_time = app.time.delta_time;
        self.clock += delta_time;
        self.fly(node, scene, app, delta_time);
        self.light_plume(node);
    }
}
