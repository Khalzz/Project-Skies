/*
    A towed search radar: a single axle trailer with an
    electronics shelter, four outrigger legs and a turntable, with the rotating antenna on top.

    The antenna (array, IFF bar, back electronics, yoke) is its own "antenna" child node with one
    Model, so the whole head can be turned at once by changing that node's Transform3D (rotation
    around Y spins it, 30 rpm). The trailer is the unit's own Model.
*/

use nalgebra::{UnitQuaternion, Vector3};
use pankarta_software::physics::{compute_principal_inertia, PhysicsWorld};
use pankarta_software::scene_manager::scene_nodes::child_id;
use pankarta_software::prelude::*;
use pankarta_software::scene_manager::node::properties::Parent;
use sdl2::sys::{KeyCode, SDL_Keycode};

use crate::scenes::play::battleground::battleground::Coalition;

use super::super::utils;
use super::super::Destroyed;
use super::sam::link_line;
use crate::prefabs::radar::{self, contacts::CONTACT_FADE, measure::NoiseSpec, scan::{Spin, Sweep}, Candidate, MountPose, RadarSensor, SensorSpec, SensorTrack};
pub use crate::prefabs::radar::RADAR_GIZMOS;
use crate::prefabs::radar::emitter::{painting, Emitter, ThreatState};
use crate::prefabs::radar::rwr::GROUND_SEARCH;

#[derive(Clone, Debug)]
pub struct Radar {
    pub detection_range: f32,
    /// Draws the radar beam - where the antenna is looking, out to `detection_range`.
    pub debug: bool,
    /// Its beam's detection: the contacts it holds (radar/sensor.rs).
    sensor: RadarSensor,
    /// The antenna going round (radar/scan.rs) - the antenna node is turned with it.
    spin: Spin,
}

impl Radar {
    pub fn new(detection_range: f32, debug: bool) -> Self {
        Radar {
            detection_range,
            debug,
            // The beam's as tall as the fan, so only its width sets the angle's error - up and down it's the narrow
            // one too, the array's height. No notch: it looks up, with the sky behind what it sees
            sensor: RadarSensor::new(SensorSpec {
                range: detection_range,
                beam: (BEAM_WIDTH.to_radians(), BEAM_WIDTH.to_radians()),
                notch_speed: 0.0,
                noise: NoiseSpec::default(),
            }),
            spin: Spin::new(ANTENNA_SPEED.to_radians(), (BEAM_WIDTH / 2.0).to_radians(), (0.0, BEAM_HEIGHT.to_radians())),
        }
    }

    /// Every contact it still holds (not lost) - for the units linked to it. `source` is its node id.
    pub fn tracks(&self, source: &str) -> Vec<SensorTrack> {
        self.sensor.tracks(source)
    }

    pub fn prefab(self, node: Node) -> Node {
        let mass = 3_000.0;
        let center_of_mass = Vector3::new(0.0, 0.8, 0.0);
        let colliders = Colliders::new()
            // Trailer, from the wheels' bottom to the frame
            .add(
                ColliderBuilder::cuboid(1.1, 0.45, 1.8)
                    .translation(Vector3::new(0.0, 0.45, 0.0))
                    .friction(0.8)
                    .density(0.0),
            )
            // Electronics shelter
            .add(
                ColliderBuilder::cuboid(0.9, 0.4, 1.1)
                    .translation(Vector3::new(0.0, 1.25, -0.2))
                    .friction(0.8)
                    .density(0.0),
            );
        let inertia = compute_principal_inertia(mass, center_of_mass, colliders.builders());

        node.with_property(
            RigidBodyBuilder::dynamic()
                .additional_mass_properties(MassProperties::new(center_of_mass.into(), mass, inertia))
                .angular_damping(2.0),
        )
        .with_property(colliders)
        .with_property(trailer())
        .with_child(antenna())
        .with_child(utils::sensor(self.detection_range))
        .with_behavior(self)
    }

    /// Every moving body inside the radar's sensor that the beam swept over this frame is painted: a new contact the
    /// first time, identified by its IFF the second. A contact the beam comes round to and
    /// doesn't find pulses at where it was last seen, once a sweep, and is dropped after
    /// `LOST_PULSES`. The beam is only `BEAM_WIDTH` wide and turns a step a frame - more
    /// than that at low frame rates - so it checks the whole slice it swept (`sweeps`, from its
    /// `Spin`), not just where it ended.
    fn scan(&mut self, node: &Node, scene: &SceneAccess, physics: &PhysicsWorld, sweeps: &[Sweep], delta_time: f32) {
        self.sensor.age(delta_time);
        let frame_time = self.spin.frame_time();

        let (Some((tip, _)), Some(unit)) = (self.antenna_pose(node, scene), node.get_property::<Transform3D>()) else {
            return;
        };

        // Whatever has a body inside the sensor's sphere: only moving ones (dynamic), so
        // the ground, the island and other units' sensors aren't contacts
        let candidates: Vec<Candidate> = physics
            .inside(&child_id(&node.id, "sensor"))
            .into_iter()
            .filter(|id| *id != node.id)
            // A jet down on the ground or in the sea: a wreck lying there, not a contact
            .filter(|id| {
                !scene
                    .get_node(id)
                    .and_then(|other| other.get_behavior::<crate::prefabs::aircraft::aircraft::Aircraft>())
                    .is_some_and(|aircraft| aircraft.damage.down())
            })
            .filter_map(|id| {
                physics
                    .body(id)
                    .filter(|body| body.is_dynamic())
                    .map(|body| Candidate { id: id.to_string(), position: *body.translation(), velocity: *body.linvel() })
            })
            .collect();

        // Angles round the unit's own frame, the antenna standing still
        let mount = MountPose { position: tip, rotation: unit.rotation, velocity: Vector3::zeros() };
        self.sensor.detect(
            mount,
            sweeps,
            frame_time,
            &node.id,
            &candidates,
            0.0,
            // The ground, a building, another unit between the antenna and it hides it
            |candidate| !radar::line_of_sight(physics, tip, candidate.position, &node.id, &candidate.id),
            // Its IFF answers with its team - none: it doesn't answer, still unknown
            |id| scene.get_node(id).and_then(|other| other.get_property::<Coalition>()).copied(),
        );
    }

    /// The array's center, and which way the antenna is turned - the unit, then the antenna's
    /// turn on it (not its lean back).
    fn antenna_pose(
        &self,
        node: &Node,
        scene: &SceneAccess,
    ) -> Option<(Vector3<f32>, UnitQuaternion<f32>)> {
        let unit = node.get_property::<Transform3D>()?;
        let antenna = scene.child(&node.id, "antenna")?.get_property::<Parent>()?;
        let rotation = unit.rotation * antenna.local.rotation;
        let tip = unit.position
            + unit.rotation * antenna.local.position
            + rotation * Vector3::new(0.0, 1.1, 0.25);
        Some((tip, rotation))
    }

    /// A line from the radar to where each contact was last seen, full when it flashes (the
    /// beam painted it, or it pulsed while lost) and fading out over `CONTACT_FADE`: white while
    /// unidentified, its coalition's color once its IFF answered.
    fn draw_contacts(&self, node: &Node, scene: &SceneAccess, app: &mut App) {
        let Some((tip, _)) = self.antenna_pose(node, scene) else {
            return;
        };
        for (_, contact) in self.sensor.contacts().iter() {
            let opacity = 1.0 - contact.since_flash / CONTACT_FADE;
            if opacity <= 0.0 {
                continue;
            }
            let [r, g, b] = radar::identity_color(contact.identity);
            link_line(app, RADAR_GIZMOS, tip, contact.position, [r, g, b, opacity], 1.2);
        }
    }

    /// The radar beam: a thin, tall fan from the array out to the detection range, pointing
    /// where the antenna faces - `BEAM_WIDTH` wide, from the horizon up to `BEAM_HEIGHT`.
    /// Lines from the tip to the fan's four corners, plus its far edge.
    fn draw_beam(&self, node: &Node, scene: &SceneAccess, app: &mut App) {
        let Some((tip, rotation)) = self.antenna_pose(node, scene) else {
            return;
        };

        let range = self.detection_range;
        let half_width = (BEAM_WIDTH / 2.0).to_radians();
        // A point on the far edge: `side` (rad) left or right, `up` (rad) above the horizon.
        let far = |side: f32, up: f32| {
            tip + rotation
                * Vector3::new(side.sin() * up.cos(), up.sin(), side.cos() * up.cos())
                * range
        };

        // The far edge: up the left side, down the right side.
        let steps = 12;
        let height = |step: u32| (BEAM_HEIGHT * step as f32 / steps as f32).to_radians();
        let edge: Vec<Vector3<f32>> = (0..=steps)
            .map(|step| far(-half_width, height(step)))
            .chain((0..=steps).rev().map(|step| far(half_width, height(step))))
            .collect();

        let orange = [1.0, 0.55, 0.1, 1.0];
        for index in 0..edge.len() {
            link_line(app, RADAR_GIZMOS, edge[index], edge[(index + 1) % edge.len()], orange, BEAM_LINE_WIDTH);
        }
        // From the tip to the four corners.
        for (side, up) in [
            (-half_width, 0.0),
            (half_width, 0.0),
            (-half_width, BEAM_HEIGHT),
            (half_width, BEAM_HEIGHT),
        ] {
            link_line(app, RADAR_GIZMOS, tip, far(side, up.to_radians()), orange, BEAM_LINE_WIDTH);
        }
    }
}

// What an RWR hears of it (radar/emitter.rs): a search radar, its beam coming round
impl Emitter for Radar {
    fn signal(&self) -> String {
        GROUND_SEARCH.to_owned()
    }

    fn airborne(&self) -> bool {
        false
    }

    fn on(&self, own: &str, source: &str) -> Option<ThreatState> {
        painting(&self.tracks(source), own).then_some(ThreatState::Search)
    }
}

/// The trailer: frame, drawbar, axle with two wheels and fenders, the electronics shelter,
/// four outrigger legs and the turntable the antenna sits on. Facing +Z (the tow side).
fn trailer() -> Model {
    let dark = Material::standard().color(Color::Rgb(30, 30, 30));
    let steel = Material::standard().color(Color::Rgb(60, 65, 55));
    let mut model = Model::new()
        .material(Material::standard().color(Color::Rgb(90, 105, 70))) // default for every part
        .part(
            "frame",
            Mesh::cube()
                .transform(Transform3D {
                    position: Vector3::new(0.0, 0.75, 0.0),
                    scale: Vector3::new(1.9, 0.2, 3.6),
                    ..Default::default()
                })
                .material(steel.clone()),
        )
        .part(
            "drawbar",
            Mesh::cube()
                .transform(Transform3D {
                    position: Vector3::new(0.0, 0.7, 2.4),
                    scale: Vector3::new(0.15, 0.15, 1.2),
                    ..Default::default()
                })
                .material(steel.clone()),
        )
        .part(
            "tow_eye",
            Mesh::cylinder(0.08, 0.05)
                .transform(Transform3D {
                    position: Vector3::new(0.0, 0.7, 3.05),
                    ..Default::default()
                })
                .material(dark.clone()),
        )
        .part(
            "axle",
            Mesh::cube()
                .transform(Transform3D {
                    position: Vector3::new(0.0, 0.5, -0.3),
                    scale: Vector3::new(2.1, 0.12, 0.12),
                    ..Default::default()
                })
                .material(dark.clone()),
        )
        .part(
            "wheel_left",
            utils::wheel(Vector3::new(1.15, 0.5, -0.3)).material(dark.clone()),
        )
        .part(
            "wheel_right",
            utils::wheel(Vector3::new(-1.15, 0.5, -0.3)).material(dark.clone()),
        )
        .part(
            "fender_left",
            Mesh::cube().transform(Transform3D {
                position: Vector3::new(1.15, 1.1, -0.3),
                scale: Vector3::new(0.5, 0.06, 1.2),
                ..Default::default()
            }),
        )
        .part(
            "fender_right",
            Mesh::cube().transform(Transform3D {
                position: Vector3::new(-1.15, 1.1, -0.3),
                scale: Vector3::new(0.5, 0.06, 1.2),
                ..Default::default()
            }),
        )
        .part(
            "shelter",
            Mesh::cube().transform(Transform3D {
                position: Vector3::new(0.0, 1.25, -0.2),
                scale: Vector3::new(1.8, 0.8, 2.2),
                ..Default::default()
            }),
        )
        .part(
            "cooling_unit",
            Mesh::cube()
                .transform(Transform3D {
                    position: Vector3::new(0.0, 1.15, -1.55),
                    scale: Vector3::new(1.2, 0.6, 0.5),
                    ..Default::default()
                })
                .material(steel.clone()),
        )
        .part(
            "cabinet_front",
            Mesh::cube().transform(Transform3D {
                position: Vector3::new(0.0, 1.1, 1.35),
                scale: Vector3::new(1.4, 0.5, 0.7),
                ..Default::default()
            }),
        )
        .part(
            "turntable",
            Mesh::cylinder(0.55, 0.25)
                .transform(Transform3D {
                    position: Vector3::new(0.0, 1.775, 0.0),
                    ..Default::default()
                })
                .material(steel.clone()),
        );
    // Four outrigger legs, one per corner: an arm out from the frame and a jack down to its pad.
    for (corner, x, z) in [
        ("front_left", 1.35, 1.6),
        ("front_right", -1.35, 1.6),
        ("back_left", 1.35, -1.6),
        ("back_right", -1.35, -1.6),
    ] {
        model = model
            .part(
                format!("outrigger_arm_{corner}"),
                Mesh::cube()
                    .transform(Transform3D {
                        position: Vector3::new(x * 0.7, 0.75, z),
                        scale: Vector3::new(0.9, 0.12, 0.12),
                        ..Default::default()
                    })
                    .material(steel.clone()),
            )
            .part(
                format!("outrigger_jack_{corner}"),
                Mesh::cube()
                    .transform(Transform3D {
                        position: Vector3::new(x, 0.4, z),
                        scale: Vector3::new(0.1, 0.75, 0.1),
                        ..Default::default()
                    })
                    .material(steel.clone()),
            )
            .part(
                format!("outrigger_pad_{corner}"),
                Mesh::cube()
                    .transform(Transform3D {
                        position: Vector3::new(x, 0.025, z),
                        scale: Vector3::new(0.35, 0.05, 0.35),
                        ..Default::default()
                    })
                    .material(dark.clone()),
            );
    }
    model
}

/// The rotating head, on top of the turntable: the yoke and the phased array leaning back
/// 12°, with the IFF bar along its top and its electronics behind it. Turn the whole thing
/// with the node's rotation; the lean is the model's own transform.
fn antenna() -> Node {
    let dark = Material::standard().color(Color::Rgb(30, 30, 30));
    let steel = Material::standard().color(Color::Rgb(60, 65, 55));
    let radome = Material::standard().color(Color::Rgb(150, 155, 135));
    let model = Model::new()
        .material(Material::standard().color(Color::Rgb(90, 105, 70))) // default for every part
        .transform(Transform3D {
            rotation: UnitQuaternion::from_axis_angle(&Vector3::x_axis(), -12f32.to_radians()),
            ..Default::default()
        })
        .part(
            "yoke",
            Mesh::cube()
                .transform(Transform3D {
                    position: Vector3::new(0.0, 0.2, 0.0),
                    scale: Vector3::new(0.8, 0.4, 0.6),
                    ..Default::default()
                })
                .material(steel.clone()),
        )
        .part(
            "array",
            Mesh::cube().transform(Transform3D {
                position: Vector3::new(0.0, 1.1, 0.1),
                scale: Vector3::new(2.0, 1.4, 0.25),
                ..Default::default()
            }),
        )
        .part(
            "array_face",
            Mesh::cube()
                .transform(Transform3D {
                    position: Vector3::new(0.0, 1.1, 0.235),
                    scale: Vector3::new(1.9, 1.3, 0.02),
                    ..Default::default()
                })
                .material(radome),
        )
        .part(
            "iff_bar",
            Mesh::cube()
                .transform(Transform3D {
                    position: Vector3::new(0.0, 1.92, 0.12),
                    scale: Vector3::new(2.0, 0.2, 0.12),
                    ..Default::default()
                })
                .material(dark.clone()),
        )
        .part(
            "back_electronics",
            Mesh::cube().transform(Transform3D {
                position: Vector3::new(0.0, 1.0, -0.2),
                scale: Vector3::new(1.4, 1.0, 0.35),
                ..Default::default()
            }),
        );
    Node::new("antenna")
        .with_property(Transform3D {
            position: Vector3::new(0.0, 1.9, 0.0), // top of the turntable
            ..Default::default()
        })
        .with_property(model)
}

const ANTENNA_SPEED: f32 = 180.0;
const BEAM_WIDTH: f32 = 3.0;
const BEAM_HEIGHT: f32 = 55.0;
/// How wide the beam's lines are (m) - in the same world-width line set as the SAM links (see sam::LINK_LINES).
const BEAM_LINE_WIDTH: f32 = 2.0;

impl Behavior for Radar {
    // Where each contact was last seen is a place in the world: it moves with the floating origin
    fn on_origin_shift(&mut self, _node: &mut Node, _scene: &mut SceneAccess, _app: &mut App, shift: Vector3<f32>) {
        self.sensor.shift(shift);
    }

    fn update(&mut self, node: &mut Node, scene: &mut SceneAccess, app: &mut App) {
        let _timed = pankarta_software::core::tooling::profile::scope("radar update");
        // Destroyed: no more sweeping or seeing
        if node.get_property::<Destroyed>().is_some() {
            self.sensor.clear();
            return;
        }
        // The antenna turns on, and the node with it - the same step round its Y (the yaw's applied before the lean)
        let before = self.spin.heading;
        let sweeps = self.spin.advance(app.time.delta_time);
        let step = self.spin.heading - before;
        if let Some(antenna) = scene.child_mut(&node.id, "antenna") {
            if let Some(parent) = antenna.get_property_mut::<Parent>() {
                parent.local.rotation = UnitQuaternion::from_axis_angle(&Vector3::y_axis(), step)
                    * parent.local.rotation;
            }
        }

        self.scan(node, scene, &app.physics, &sweeps, app.time.delta_time);

        if self.debug {
            self.draw_beam(node, scene, app);
            self.draw_contacts(node, scene, app);
        }
    }
}
