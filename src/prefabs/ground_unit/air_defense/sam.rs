use std::sync::Arc;

use nalgebra::{UnitQuaternion, Vector3};
use pankarta_software::physics::compute_principal_inertia;
use pankarta_software::prelude::*;
use pankarta_software::scene_manager::node::properties::Parent;

use pankarta_software::visuals::thick_lines::{LineInstance, WidthUnit};

use crate::prefabs::projectile::missile::{self, Missile};
use crate::prefabs::projectile::spec::ProjectileSpec;
use super::radar::Radar;
use crate::prefabs::radar::emitter::{Emitter, ThreatState};
use crate::prefabs::radar::rwr::SAM_FIRE_CONTROL;
use super::super::utils;
use crate::scenes::play::battleground::battleground::Coalition;
use super::super::Destroyed;

/// How fast a movable launcher turns to aim at most (rad/s), and how quickly it gets up to that and back down from
/// it (rad/s^2) - it eases in and out.
const TURN_RATE: f32 = 0.25;
const TURN_ACCEL: f32 = 0.2;
/// A movable launcher is aimed when it's within this of the target (rad) - then it can lock.
const AIMED: f32 = 0.05;
/// Seconds aimed, in range, before it's locked.
const LOCK_TIME: f32 = 2.0;
/// How many missiles it carries, and how long it takes to ready the next one after a launch (s).
const MISSILES: u32 = 6;
const RELOAD_TIME: f32 = 12.0;
/// The launcher's pitch above the base's level (deg) when it's fixed and nothing says otherwise, and a movable
/// one's at rest - the jacks keep the base level. The most a movable one raises (deg). And the speed the missile
/// is pushed out at (m/s): a missile has no lift to speak of at launch, so it's thrown up and away.
const DEFAULT_PITCH_DEG: f32 = 30.0;
const MAX_PITCH_DEG: f32 = 85.0;
const EJECT_SPEED: f32 = 40.0;
/// The lock range if the missile's spec can't be read (m).
const DEFAULT_LOCK_RANGE: f32 = 18_000.0;
/// The launcher's pivot on the base, in the base's frame - where it turns round.
const CARGO_PIVOT: Vector3<f32> = Vector3::new(0.0, 1.6, 0.0);
/// Where the launcher's muzzle is, from its pivot, in the cargo's own frame - what points at the target.
const CARGO_END: Vector3<f32> = Vector3::new(0.0, 1.4, -2.8);
/// How far a radar's data link reaches a SAM (m).
pub const LINK_RANGE: f32 = 20_000.0;
/// The gizmo channel that switches the radar-SAM links on (F5's radars view).
pub const LINK_GIZMOS: &str = "air_defense_link";
/// The line set they're drawn in: lines as wide in meters as they are in the world (they shrink with distance
/// like anything else, floored at a couple of pixels), so they don't shimmer and cut as the camera moves.
pub const LINK_LINES: &str = "air_defense_lines";
const LINK_MIN_PIXELS: f32 = 2.0;

/// Empties the link lines - once a frame, before the SAMs put theirs.
pub fn clear_links(app: &mut App) {
    if let Some(lines) = app.visuals.render_sets.get_lines_mut(LINK_LINES) {
        lines.dynamic.clear();
    }
}

/// One line of the air defense's debug views, in the gizmo channel `channel` (it draws only while that's on), `width`
/// meters wide.
pub(crate) fn link_line(app: &mut App, channel: &str, from: Vector3<f32>, to: Vector3<f32>, color: [f32; 4], width: f32) {
    if !app.gizmos.is_enabled(channel) {
        return;
    }
    if let Some(lines) = app.visuals.render_sets.get_lines_mut(LINK_LINES) {
        lines.width_unit = WidthUnit::World;
        lines.min_width = LINK_MIN_PIXELS;
        lines.dynamic.push(LineInstance::segment(from.into(), to.into(), color, width));
    }
}

/// How the launcher sits on its base.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Launcher {
    /// Turns on its base to aim at the target - round and up, easing in and out at `TURN_RATE` - and locks once
    /// it's aimed.
    Movable,
    /// Never moves: a static base with the launcher set at `yaw_deg` (round from the base's front, + to the left)
    /// and `pitch_deg` (above level). It locks on range alone - the missile does the steering once it's away.
    Fixed { yaw_deg: f32, pitch_deg: f32 },
}

impl Default for Launcher {
    fn default() -> Self {
        Launcher::Fixed { yaw_deg: 0.0, pitch_deg: DEFAULT_PITCH_DEG }
    }
}

impl Launcher {
    // Its attitude on the base: facing the base's -Z, turned `yaw` round and raised `pitch` (rad)
    fn attitude(yaw: f32, pitch: f32) -> UnitQuaternion<f32> {
        UnitQuaternion::from_axis_angle(&Vector3::y_axis(), yaw) * UnitQuaternion::from_axis_angle(&Vector3::x_axis(), pitch)
    }

    // Where it sits before it's aimed anywhere
    fn rest(self) -> UnitQuaternion<f32> {
        match self {
            Launcher::Movable => Self::attitude(0.0, DEFAULT_PITCH_DEG.to_radians()),
            Launcher::Fixed { yaw_deg, pitch_deg } => Self::attitude(yaw_deg.to_radians(), pitch_deg.to_radians()),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Sam {
    pub integrated_radar: bool,
    /// How the launcher sits on its base - fixed by default.
    pub launcher: Launcher,
    pub detection_range: f32,
    /// Where it's turning to aim (world position) - none: stays as it is.
    aim: Option<Vector3<f32>>,
    /// Draws its links (F5 in the sandbox).
    pub debug: bool,
    /// The radars it's linked to now, by node id.
    links: Vec<String>,
    /// How fast the cargo is turning now (rad/s).
    turn_speed: f32,
    /// Seconds it's been aimed at a target within the missile's lock range - `LOCK_TIME` is a lock.
    lock: f32,
    /// How far the missile it carries can lock (m): the AIM-9X's, from its spec.
    lock_range: f32,
    /// Runs while it's acquiring, for the line's flashing.
    flash: f32,
    /// The missile it carries (the AIM-9X - the only one there is for now).
    spec: Option<Arc<ProjectileSpec>>,
    /// How many it has left.
    pub missiles: u32,
    /// Seconds left before it can launch again.
    reload: f32,
    /// Seconds it's held the lock: the launch comes after the missile's own hold time.
    held: f32,
    /// What it's aiming at, by node id.
    target: Option<String>,
}

impl Sam {
    pub fn new(integrated_radar: bool, detection_range: f32) -> Self {
        let spec = ProjectileSpec::get("missiles/aim-9x").ok().filter(|spec| spec.has_model());
        Sam {
            integrated_radar,
            launcher: Launcher::default(),
            detection_range,
            aim: None,
            debug: false,
            links: Vec::new(),
            turn_speed: 0.0,
            lock: 0.0,
            lock_range: spec.as_ref().and_then(|spec| spec.guidance.as_ref()).map_or(DEFAULT_LOCK_RANGE, |guidance| guidance.lock_range()),
            flash: 0.0,
            spec,
            missiles: MISSILES,
            reload: 0.0,
            held: 0.0,
            target: None,
        }
    }

    /// The same SAM with its launcher sat `launcher` on its base.
    pub fn with_launcher(mut self, launcher: Launcher) -> Self {
        self.launcher = launcher;
        self
    }

    /// What it's aiming at, by node id - its fire control on it, what a radar warning receiver hears as a track.
    pub fn target(&self) -> Option<&str> {
        self.target.as_deref()
    }

    /// Its target is locked: aimed, in range for the missile, for long enough.
    pub fn locked(&self) -> bool {
        self.lock >= LOCK_TIME
    }

    /// Locked on, loaded and ready to launch.
    fn ready(&self) -> bool {
        self.locked() && self.missiles > 0 && self.reload <= 0.0
    }

    /// Whether it's its turn to launch at `target` (by id): the team has no missile on its way to it already, and
    /// of the SAMs ready to fire at it the one nearest takes the shot (by name, if they're as near) - the others
    /// wait, and shoot only if that missile ends without the target going down.
    fn my_shot(&self, scene: &SceneAccess, me: &Node, at: Vector3<f32>, target: &str, team: Coalition) -> bool {
        let on_its_way = scene.nodes().any(|other| {
            other.get_behavior::<Missile>().is_some_and(|missile| {
                missile.heat_seeker_target() == Some(target)
                    && scene.get_node(missile.shooter()).and_then(|n| n.get_property::<Coalition>()) == Some(&team)
            })
        });
        if on_its_way {
            return false;
        }
        let Some(mine) = me.get_property::<Transform3D>().map(|t| (t.position - at).norm()) else { return false };
        !scene.nodes().any(|other| {
            if other.id == me.id || other.get_property::<Coalition>() != Some(&team) || other.get_property::<Destroyed>().is_some() {
                return false;
            }
            let (Some(sam), Some(transform)) = (other.get_behavior::<Sam>(), other.get_property::<Transform3D>()) else {
                return false;
            };
            if !sam.ready() || sam.target.as_deref() != Some(target) {
                return false;
            }
            let theirs = (transform.position - at).norm();
            (theirs, other.id.as_str()) < (mine, me.id.as_str())
        })
    }

    /// The radars feeding it right now, by node id: live ones of its own team within `LINK_RANGE`. A radar
    /// feeds any number of SAMs and a SAM takes any number of radars. A unit with no team isn't linked.
    pub fn links(&self) -> &[String] {
        &self.links
    }

    /// The nearest identified enemy any linked radar holds, and where it is - none: nothing to aim at. A
    /// contact that hasn't answered its IFF, or has no team, isn't one.
    fn pick_target(&self, scene: &SceneAccess, own: Vector3<f32>, team: Coalition) -> Option<(String, Vector3<f32>)> {
        self.links
            .iter()
            .filter_map(|id| Some((id, scene.get_node(id)?.get_behavior::<Radar>()?)))
            .flat_map(|(id, radar)| radar.tracks(id))
            .filter(|track| track.coalition.is_some_and(|coalition| coalition != team))
            .map(|track| (track.id, track.position))
            .min_by(|a, b| (a.1 - own).norm().total_cmp(&(b.1 - own).norm()))
    }

    pub fn prefab(self, node: Node) -> Node {
        let mass = 6_000.0;
        let center_of_mass = Vector3::new(0.0, 1.0, 0.0);
        let colliders = Colliders::new()
            // The base, from the ground to its frame
            .add(
                ColliderBuilder::cuboid(1.8, 0.6, 1.8)
                    .translation(Vector3::new(0.0, 0.6, 0.0))
                    .friction(0.8)
                    .density(0.0),
            )
            // The launcher on top of it
            .add(
                ColliderBuilder::cuboid(1.4, 0.9, 1.6)
                    .translation(Vector3::new(0.0, 2.5, -0.4))
                    .friction(0.8)
                    .density(0.0),
            );
        let inertia = compute_principal_inertia(mass, center_of_mass, colliders.builders());

        let node = node
            .with_property(
                RigidBodyBuilder::dynamic()
                    .additional_mass_properties(MassProperties::new(
                        center_of_mass.into(),
                        mass,
                        inertia,
                    ))
                    .angular_damping(2.0),
            )
            .with_property(colliders)
            .with_property(model());

        let node = node.with_child(cargo(self.launcher.rest()));
        let node = if self.integrated_radar {
            node.with_child(utils::sensor(self.detection_range))
        } else {
            node
        };
        node.with_behavior(self)
    }
}

/// The launcher: a cradle carrying six canisters (3 wide, 2 high) with their muzzle
/// caps at the front, on trunnions. Its own node, pivoting where it sits on the base (the base itself keeps its
/// heading) - starting at `rest`, and turning round and up to aim if it's movable (see `Launcher`). Fires along
/// its -Z, out of `CARGO_END`.
fn cargo(rest: UnitQuaternion<f32>) -> Node {
    let dark = Material::standard().color(Color::Rgb(30, 30, 30));
    let steel = Material::standard().color(Color::Rgb(60, 65, 55));
    let cap = Material::standard().color(Color::Rgb(150, 155, 135));
    let mut model = Model::new()
        .material(Material::standard().color(Color::Rgb(90, 105, 70))) // default for every part
        .part(
            "cradle",
            Mesh::cube()
                .transform(Transform3D {
                    position: Vector3::new(0.0, 0.62, -1.0),
                    scale: Vector3::new(2.7, 0.2, 3.5),
                    ..Default::default()
                })
                .material(steel.clone()),
        )
        .part(
            "top_rail",
            Mesh::cube()
                .transform(Transform3D {
                    position: Vector3::new(0.0, 2.38, -1.0),
                    scale: Vector3::new(2.7, 0.1, 3.5),
                    ..Default::default()
                })
                .material(steel.clone()),
        )
        .part(
            "spine",
            Mesh::cube()
                .transform(Transform3D {
                    position: Vector3::new(0.0, 0.3, -1.0),
                    scale: Vector3::new(0.5, 0.4, 1.4),
                    ..Default::default()
                })
                .material(steel.clone()),
        );
    // Cradle sides, either side of the canisters
    for (side, x) in [("left", 1.4), ("right", -1.4)] {
        model = model
            .part(
                format!("side_{side}"),
                Mesh::cube()
                    .transform(Transform3D {
                        position: Vector3::new(x, 1.5, -1.0),
                        scale: Vector3::new(0.1, 1.8, 3.5),
                        ..Default::default()
                    })
                    .material(steel.clone()),
            )
            .part(
                format!("trunnion_{side}"),
                Mesh::cube()
                    .transform(Transform3D {
                        position: Vector3::new(x * 0.8, 0.5, 0.0),
                        scale: Vector3::new(0.2, 0.5, 0.5),
                        ..Default::default()
                    })
                    .material(dark.clone()),
            );
    }
    // Six canisters: square tubes, the missile's muzzle cap at the front (-Z) and the exhaust cover at the back
    for row in 0..2 {
        for column in 0..3 {
            let (x, y) = (-0.88 + column as f32 * 0.88, 1.08 + row as f32 * 0.72);
            model = model
                .part(
                    format!("canister_{row}_{column}"),
                    Mesh::cube().transform(Transform3D {
                        position: Vector3::new(x, y, -1.0),
                        scale: Vector3::new(0.78, 0.62, 3.6),
                        ..Default::default()
                    }),
                )
                .part(
                    format!("muzzle_{row}_{column}"),
                    Mesh::cube()
                        .transform(Transform3D {
                            position: Vector3::new(x, y, -2.82),
                            scale: Vector3::new(0.66, 0.5, 0.05),
                            ..Default::default()
                        })
                        .material(cap.clone()),
                )
                .part(
                    format!("exhaust_{row}_{column}"),
                    Mesh::cube()
                        .transform(Transform3D {
                            position: Vector3::new(x, y, 0.82),
                            scale: Vector3::new(0.66, 0.5, 0.05),
                            ..Default::default()
                        })
                        .material(dark.clone()),
                );
        }
    }
    Node::new("cargo")
        .with_property(Transform3D {
            position: CARGO_PIVOT,
            // At rest: a fixed one already where it launches from, a movable one nose up, facing the base's -Z
            rotation: rest,
            ..Default::default()
        })
        .with_property(model)
}

/// The base the launcher turns on: a flat frame on four long jacks (they level it on whatever ground it's put
/// on), a turntable ring and two equipment cabinets. It stays level - only the launcher moves.
fn model() -> Model {
    let dark = Material::standard().color(Color::Rgb(30, 30, 30));
    let steel = Material::standard().color(Color::Rgb(60, 65, 55));
    let mut model = Model::new()
        .material(Material::standard().color(Color::Rgb(90, 105, 70))) // default for every part
        .part(
            "base",
            Mesh::cube()
                .transform(Transform3D {
                    position: Vector3::new(0.0, 1.0, 0.0),
                    scale: Vector3::new(3.4, 0.3, 3.4),
                    ..Default::default()
                })
                .material(steel.clone()),
        )
        .part(
            "turntable",
            Mesh::cylinder(0.8, 0.45)
                .transform(Transform3D {
                    position: Vector3::new(0.0, 1.375, 0.0),
                    ..Default::default()
                })
                .material(dark.clone()),
        );
    // Two equipment cabinets on the base, low enough for the launcher to swing over them
    for (side, x) in [("left", 1.2), ("right", -1.2)] {
        model = model.part(
            format!("cabinet_{side}"),
            Mesh::cube().transform(Transform3D {
                position: Vector3::new(x, 1.35, 1.1),
                scale: Vector3::new(0.8, 0.4, 1.2),
                ..Default::default()
            }),
        );
    }
    // Four jacks, one per corner: an arm out from the frame and a long leg down to its pad
    for (corner, x, z) in [("front_left", 1.9, 1.9), ("front_right", -1.9, 1.9), ("back_left", 1.9, -1.9), ("back_right", -1.9, -1.9)] {
        model = model
            .part(
                format!("jack_arm_{corner}"),
                Mesh::cube()
                    .transform(Transform3D {
                        position: Vector3::new(x * 0.9, 1.0, z * 0.9),
                        scale: Vector3::new(0.5, 0.16, 0.5),
                        ..Default::default()
                    })
                    .material(steel.clone()),
            )
            .part(
                format!("jack_{corner}"),
                Mesh::cube()
                    .transform(Transform3D {
                        position: Vector3::new(x, -0.4, z),
                        scale: Vector3::new(0.16, 2.8, 0.16),
                        ..Default::default()
                    })
                    .material(dark.clone()),
            )
            .part(
                format!("jack_pad_{corner}"),
                Mesh::cube()
                    .transform(Transform3D {
                        position: Vector3::new(x, 0.05, z),
                        scale: Vector3::new(0.5, 0.1, 0.5),
                        ..Default::default()
                    })
                    .material(dark.clone()),
            );
    }
    model
}

impl Behavior for Sam {
    fn update(&mut self, node: &mut Node, scene: &mut SceneAccess, app: &mut App) {
        self.links.clear();
        let own = node.get_property::<Transform3D>().map(|t| t.position);
        let team = node.get_property::<Coalition>().copied();
        if let (Some(own), Some(team), None) = (own, team, node.get_property::<Destroyed>()) {
            for other in scene.nodes() {
                if other.get_behavior::<Radar>().is_none()
                    || other.get_property::<Destroyed>().is_some()
                    || other.get_property::<Coalition>() != Some(&team)
                {
                    continue;
                }
                let Some(at) = other.get_property::<Transform3D>().map(|t| t.position) else { continue };
                if (at - own).norm() <= LINK_RANGE {
                    self.links.push(other.id.clone());
                    if self.debug {
                        // From the roof to the radar's antenna, in the SAM's own team color
                        let (from, to) = (own + Vector3::y() * 4.0, at + Vector3::y() * 3.0);
                        let color = match team {
                            Coalition::Red => [1.0, 0.2, 0.2, 1.0],
                            Coalition::Blue => [0.25, 0.5, 1.0, 1.0],
                            Coalition::White => [1.0, 0.9, 0.2, 1.0],
                        };
                        link_line(app, LINK_GIZMOS, from, to, color, 1.5);
                    }
                }
            }
        }

        let picked = match (own, team) {
            (Some(own), Some(team)) if node.get_property::<Destroyed>().is_none() => self.pick_target(scene, own, team),
            _ => None,
        };
        // A new target starts the lock over
        if picked.as_ref().map(|(id, _)| id) != self.target.as_ref() {
            self.lock = 0.0;
            self.held = 0.0;
        }
        self.aim = picked.as_ref().map(|(_, at)| *at);
        self.target = picked.map(|(id, _)| id);
        let dt = app.time.delta_time;
        let Some(target) = self.aim else {
            self.turn_speed = 0.0;
            self.lock = 0.0;
            self.held = 0.0;
            return;
        };
        let Some(unit) = node.get_property::<Transform3D>().copied() else { return };
        let Some(current) = scene.child(&node.id, "cargo").and_then(|c| c.get_property::<Parent>()).map(|p| p.local.rotation) else {
            return;
        };
        let pivot = unit.position + unit.rotation * CARGO_PIVOT;
        // The target from the pivot, in the base's own frame
        let toward = unit.rotation.inverse() * (target - pivot);
        let (turned, aimed) = match self.launcher {
            // Fixed: it stays where it's set. The missile does the steering once it's away
            Launcher::Fixed { .. } => {
                self.turn_speed = 0.0;
                (self.launcher.rest(), true)
            }
            // Movable: round and up toward the target, easing in and out, the pitch kept between level and
            // MAX_PITCH_DEG
            Launcher::Movable => {
                let yaw = (-toward.x).atan2(-toward.z);
                let pitch = toward.y.atan2(toward.x.hypot(toward.z)).clamp(0.0, MAX_PITCH_DEG.to_radians());
                let wanted = Launcher::attitude(yaw, pitch);
                let left = current.angle_to(&wanted);
                // As fast as it can go and still stop on it
                self.turn_speed = (self.turn_speed + TURN_ACCEL * dt).min(TURN_RATE).min((2.0 * TURN_ACCEL * left).sqrt());
                let step = (self.turn_speed * dt).min(left);
                let turned = if left > 1e-5 { current.slerp(&wanted, step / left) } else { wanted };
                let pointing = turned * -Vector3::z();
                (turned, toward.norm() > 0.0 && pointing.angle(&toward) <= AIMED)
            }
        };
        if let Some(parent) = scene.child_mut(&node.id, "cargo").and_then(|c| c.get_property_mut::<Parent>()) {
            parent.local.rotation = turned;
        }

        // Aimed and in the missile's range for long enough: locked. Out of either it lets go, twice as fast
        let in_range = (target - pivot).norm() <= self.lock_range;
        if in_range && aimed {
            self.lock = (self.lock + dt).min(LOCK_TIME);
        } else {
            self.lock = (self.lock - 2.0 * dt).max(0.0);
        }
        self.flash += dt;

        // Locked: after the missile's own hold time it leaves the cargo's end, along where the cargo points
        self.reload = (self.reload - dt).max(0.0);
        self.held = if self.locked() { self.held + dt } else { 0.0 };
        let hold = self.spec.as_ref().map_or(0.0, |spec| spec.hold_to_launch);
        let from = pivot + unit.rotation * (turned * CARGO_END);
        let my_turn = match (&self.target, team) {
            (Some(id), Some(team)) if self.held >= hold && self.ready() => self.my_shot(scene, node, target, id, team),
            _ => false,
        };
        if let (true, Some(spec), Some(id)) = (my_turn, &self.spec, &self.target) {
            let along = unit.rotation * (turned * -Vector3::z());
            let attitude = UnitQuaternion::face_towards(&along, &Vector3::y());
            let velocity = app.physics.body(&node.id).map_or(Vector3::zeros(), |body| *body.linvel()) + along * EJECT_SPEED;
            // The cache's: its data.ron's latest (see stores::watch)
            let spec = ProjectileSpec::get(&spec.id).unwrap_or_else(|_| spec.clone());
            scene.spawn(missile::missile(&node.id, spec, from, attitude, velocity, Some(id.clone())));
            self.missiles -= 1;
            self.reload = RELOAD_TIME;
            self.held = 0.0;
            // The next one is acquired from scratch
            self.lock = 0.0;
        }

        if self.debug {
            // From the cargo's far end to what it's aiming at: dim while it only follows, flashing yellow
            // while it acquires, bright red once locked
            let (color, width) = if self.locked() {
                ([1.0, 0.2, 0.2, 1.0], 1.2)
            } else if self.lock > 0.0 {
                let on = (self.flash * 6.0).fract() < 0.5;
                ([1.0, 0.9, 0.2, if on { 1.0 } else { 0.25 }], 0.9)
            } else {
                ([1.0, 0.55, 0.1, 0.3], 0.6)
            };
            link_line(app, LINK_GIZMOS, from, target, color, width);
        }
    }
}

// What an RWR hears of it (radar/emitter.rs): its fire control, a track on what it's aiming at
impl Emitter for Sam {
    fn signal(&self) -> String {
        SAM_FIRE_CONTROL.to_owned()
    }

    fn airborne(&self) -> bool {
        false
    }

    fn on(&self, own: &str, _source: &str) -> Option<ThreatState> {
        (self.target() == Some(own)).then_some(ThreatState::Track)
    }
}
