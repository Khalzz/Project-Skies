use crate::prefabs::aircraft::aircraft::Aircraft;
use crate::prefabs::aircraft::avionics::hud::{self, HUD_LINES, HUD_TEXT};
use crate::prefabs::camera;
use crate::prefabs::camera::camera::Camera;
use crate::prefabs::ground_unit::{
    self,
    air_defense::{radar::Radar, sam::Sam, AirDefenseType},
    UnitType,
};
use crate::prefabs::ocean::{self, Ocean};
use crate::prefabs::windsock;
use crate::prefabs::world::aerial_perspective;
use crate::prefabs::world::atmosphere::Atmosphere;
use crate::scenes::play::battleground::battleground::{BattleUnit, Coalition};
use crate::scenes::play_old::flight_manager::flight_manager as FlightManager;

use nalgebra::Vector3;
use pankarta_software::prelude::*;
use sdl2::sys::KeyCode;

use super::battleground::battleground::Battleground;
use super::pause_menu;
use super::ui;

pub struct Play {
    ocean: Ocean,
    // F5: every unit's debug gizmos in the level (see set_level_debug)
    forces_debug: bool,
    flight_manager: FlightManager,
    pub battleground: Battleground,
}

impl Play {
    pub fn new(scene: &mut Scene, app: &mut App, environment: Environment) -> Self {
        app.renderer.set_environment(environment);
        app.renderer.frame_plan = crate::frame_plans::sandbox();
        // Video > Shadow quality (see game_settings::ShadowQuality)
        app.renderer.set_shadows(crate::game_settings::shadows());
        // The cockpit's head-up display (see avionics/hud.rs)
        app.add_line_set(HUD_LINES, false);
        app.add_text_set(HUD_TEXT, false);

        // The sun: the light the world's lit by. The sky's sun disc and glow
        // are drawn where it shines from - turn this and they move with it.
        scene
            .spawn_node(
                app,
                Node::new("sun")
                    .with_property(Transform3D::facing(Vector3::new(-0.45, -0.64, -0.62)))
                    .with_property(Light::directional([0.7, 0.7, 0.8])),
            )
            .unwrap();

        scene
            .spawn_node(
                app,
                Node::new("Isla de pascua")
                    .with_property(Transform3D {
                        position: Vector3::new(0.0, 0.0, -0.0),
                        ..Default::default()
                    })
                    .with_property(Model::file("models/Maps/isla de pascua/map_gltf/map.gltf"))
                    // Its own triangles as a fixed collider: read with the scene's other assets
                    .with_property(Colliders::new().add(
                        Collider::from_own_model(Meshes::all(), ModelShape::Trimesh).friction(0.8),
                    )),
            )
            .unwrap();

        // Every tree on the island (from OpenStreetMap), merged into one model in the map's own frame -
        // drawn only, so nothing snags on them
        scene
            .spawn_node(
                app,
                Node::new("Isla de pascua trees")
                    .with_property(Transform3D::default())
                    .with_property(Model::file("models/Maps/isla de pascua/trees_merged.glb")),
            )
            .unwrap();

        /*
        let futrono = Node::new("Futrono")
            .with_property(Transform3D {
                position: Vector3::new(5000.0, 0.0, 5000.0),
                ..Default::default()
            })
            .with_property(Model::file("models/Geo/futrono.glb"));
        scene.spawn_node(app, futrono).unwrap();
        */

        // The sea, kept centred under the camera by Ocean::update.
        scene
            .spawn_node(
                app,
                Node::new("world")
                    .with_property(Transform3D::default())
                    .with_property(ocean::surface())
                    .with_property(
                        Atmosphere::STANDARD
                            .with_sea_level(Ocean::default().sea_level())
                            // Sea air: a hard turn down low makes vapor (see aircraft/vapor.rs)
                            .with_humidity(0.65)
                            // Straight down the runway, into the jets' noses as they take off east
                            .with_wind(runway_heading_deg(), 14.0),
                    ),
            )
            .unwrap();

        scene
            .spawn_node(
                app,
                Node::new("f16")
                    .with_property(Transform3D {
                        // Parked off the centreline, behind the jets
                        position: on_runway(150.0, -15.0, GEAR_HEIGHT),
                        rotation: runway_heading(),
                        ..Default::default()
                    })
                    .with_property(
                        Model::file("planes/f16/model/f16.glb").double_sided(
                            DoubleSidedMeshes::Meshes(vec!["Afterburner".to_owned()]),
                        ),
                    ),
            )
            .unwrap();

        // Top left: the frame rate and where the camera is - see ui.rs.
        scene.spawn_node(app, ui::node("Camera")).unwrap();
        // Escape's menu, hidden until then
        pause_menu::spawn(scene, app);

        scene
            .spawn_node(
                app,
                // It finds the ground under it by itself
                windsock::windsock("windsock", on_runway(150.0, -60.0, 1.0)),
            )
            .unwrap();

        scene
            .spawn_node(
                app,
                ground_unit::ground_unit(
                    "ground_unit",
                    // Beside the runway, dropped onto the ground from a little above it
                    on_runway(300.0, 120.0, 5.0),
                    UnitType::AirDefense(AirDefenseType::Sam(Sam::new(true, 10_000.0))),
                ),
            )
            .unwrap();

        // An MPQ-64 style search radar next to it - see air_defense/radar.rs.
        scene
            .spawn_node(
                app,
                ground_unit::ground_unit(
                    "radar",
                    on_runway(330.0, 120.0, 5.0),
                    UnitType::AirDefense(AirDefenseType::Radar(Radar::new(40_000.0, false))),
                ),
            )
            .unwrap();

        let mut battleground = Battleground::new();

        battleground
            .spawn(
                scene,
                app,
                BattleUnit::Aircraft {
                    unit: Aircraft::f16(),
                },
                // Parked on the taxiway right of the runway, on its gear
                parked(PARKING[0]),
                Coalition::Blue,
            )
            .unwrap();

        battleground
            .spawn(
                scene,
                app,
                BattleUnit::Aircraft {
                    unit: Aircraft::f16(),
                },
                // Parked on the taxiway right of the runway, on its gear
                parked(PARKING[2]),
                Coalition::Blue,
            )
            .unwrap();

        let player = battleground
            .spawn(
                scene,
                app,
                BattleUnit::Aircraft {
                    unit: Aircraft::f16(),
                },
                // Parked on the taxiway right of the runway, on its gear
                parked(PARKING[1]),
                Coalition::Blue,
            )
            .unwrap();
        // edit this, prioritize the battleground system where we define to what aliation each bot gooes, and
        // the flight manager only as a property to a bot to define his flight animation/path

        scene.spawn_node(app, Camera::new(&player).prefab(scene));
        battleground.set_player(scene, &player);

        let mut flight_manager = FlightManager::new();

        /*
            flight_manager
            .spawn_one(scene, app, "./assets/scenes/sandbox", "mq-9")
            .unwrap();

            flight_manager
            .spawn_one(scene, app, "./assets/scenes/sandbox", "viper")
            .unwrap();
        */

        Self {
            ocean: Ocean::default(),
            forces_debug: false,
            battleground,
            flight_manager,
        }
    }
}

/*
    Mataveri's runway on the Isla de Pascua model (its "Runway" mesh, the model at the world's origin):
    the centre of each end, from the mesh's ends. 45 m wide, 3301 m long, climbing 60 m from the
    west end (78.27 m) to the east one (138.56 m) - the real one's slope - with no slope across it.
    It follows the ground, sagging up to ~0.5 m under the straight line between its ends; the heights
    here are the line through its surface where the jets start (150-320 m from the west end), 0.5 m
    under the ends', so they're put right on it there.
*/
const RUNWAY_WEST: Vector3<f32> = Vector3::new(-9607.80, 77.77, 3315.40);
const RUNWAY_EAST: Vector3<f32> = Vector3::new(-6685.90, 138.06, 4851.20);
/*
    An F-16 resting on its gear: its origin this far over the ground. Its legs reach 2.2 m under it
    (landing_gear.rs) and settle under its weight: 11.9 t over a centre of mass 2.244 m aft, so 74% on
    the mains (43 kN each) and 26% on the nose (30 kN), compressing their gas springs
    k·x·(1 + 2(x/stroke)²) about 0.12 m (mains) and 0.125 m (nose). Spawned lower than this they start
    squeezed past their stroke into the bottom-out stop, which throws the jet up.
*/
const GEAR_HEIGHT: f32 = 2.08;

// Along the runway (from the west end, toward the east), across it (+ to the right looking east) and
// above its surface, meters
fn on_runway(along: f32, across: f32, above: f32) -> Vector3<f32> {
    let forward = (RUNWAY_EAST - RUNWAY_WEST).normalize();
    let right = forward.cross(&Vector3::y()).normalize();
    RUNWAY_WEST + forward * along + right * across + Vector3::y() * above
}

// The runway's heading toward its east end, the weather way: degrees from north (-Z), 90 east (+X). ~118°
fn runway_heading_deg() -> f32 {
    let forward = RUNWAY_EAST - RUNWAY_WEST;
    forward.x.atan2(-forward.z).to_degrees().rem_euclid(360.0)
}

// Nose (-Z) down the runway toward the east end, pitched up with its slope
fn runway_heading() -> UnitQuaternion<f32> {
    let forward = (RUNWAY_EAST - RUNWAY_WEST).normalize();
    let up = (Vector3::y() - forward * forward.y).normalize();
    UnitQuaternion::face_towards(&-forward, &up)
}

const PARKING: [(f32, f32); 3] = [(860.0, 94.28), (890.0, 94.60), (920.0, 94.93)];
const PARKING_ACROSS: f32 = 152.0; // m out from the runway's centreline: at the back, the nozzle (3.65 m behind the origin) ~2 m off the edge (158 m)
const PARKING_GRADE: (f32, f32) = (0.0168, 0.0108); // rise per meter: along the runway, away from it

// Parked at `(along, surface height)`, settled on its gear, nose toward the runway
fn parked((along, surface): (f32, f32)) -> Transform3D {
    let forward = (RUNWAY_EAST - RUNWAY_WEST).normalize();
    let level = Vector3::new(forward.x, 0.0, forward.z).normalize();
    let right = forward.cross(&Vector3::y()).normalize();
    let up = (Vector3::y() - level * PARKING_GRADE.0 - right * PARKING_GRADE.1).normalize();
    let mut position = on_runway(along, PARKING_ACROSS, 0.0);
    position.y = surface;
    // Toward the runway (-right), along the taxiway's slope
    let nose = (-right - up * up.dot(&-right)).normalize();
    Transform3D {
        position: position + up * GEAR_HEIGHT,
        rotation: UnitQuaternion::face_towards(&-nose, &up),
        ..Default::default()
    }
}

impl SceneBehaviour for Play {
    fn update(&mut self, scene: &mut Scene, app: &mut App, _ctx: &mut FrameContext) {
        // Escape: the pause menu. While it's up the game stands still, and none of the keys below do anything
        pause_menu::update(scene, app);
        if pause_menu::is_open(app) {
            return;
        }

        // Its data.ron's edits, live; and every aircraft's name over it.
        self.flight_manager.update(scene, app.time.delta_time);
        self.flight_manager.update_name_tags(scene, app, false);

        // F5: every unit's debug gizmos in the level
        if app.input.is_action_just_pressed("toggle_forces_debug") {
            self.forces_debug = !self.forces_debug;
            set_level_debug(scene, self.forces_debug);
        }
        // F6: every collider in the level (the physics world's, so everything with a body)
        if app.input.is_action_just_pressed("toggle_colliders_debug") {
            let physics = &mut app.renderer.debug.physics;
            physics.colliders = !physics.colliders;
        }
        // F12: steps through the shadow debug views - off, then which map
        // each pixel reads (red nearest, then green, blue, yellow, cyan,
        // magenta), then the maps themselves (bottom left, nearest first),
        // then every model's edges, then off again
        if app.input.is_action_just_pressed("toggle_shadow_cascades") {
            let debug = &mut app.renderer.debug;
            let (cascades, maps, wireframe) = match (debug.shadow_cascades, debug.shadows, debug.wireframe) {
                (false, false, false) => (true, false, false),
                (true, false, false) => (false, true, false),
                (false, true, false) => (false, false, true),
                _ => (false, false, false),
            };
            debug.shadow_cascades = cascades;
            debug.shadows = maps;
            debug.wireframe = wireframe;
        }

        // Space: the camera looks at the next unit (the player stays the one flown)
        if app.input.is_just_pressed(InputSource::key(Key::F10)) {
            let units = self.battleground.get_units();
            if let Some(camera) = scene
                .get_node_mut("Camera")
                .and_then(|node| node.get_behavior_mut::<Camera>())
            {
                let current = camera
                    .following()
                    .and_then(|id| units.iter().position(|unit| unit == id));
                let next = current.map_or(0, |index| (index + 1) % units.len());
                if let Some(id) = units.get(next) {
                    camera.follow(id);
                }
            }
        }
    }

    fn late_update(&mut self, scene: &mut Scene, app: &mut App, _ctx: &mut FrameContext) {
        // The planes' effects (engine smoke, contrails...) onto the
        // engine's emitters, once every behavior has driven them.
        crate::ext::emitters::sync(scene, app);
    }

    fn after_cameras(&mut self, scene: &mut Scene, app: &mut App) {
        // The sea's waves, around where the camera is drawn from.
        self.ocean
            .update(scene, "world", app.time.delta_time, &app.origin);
        aerial_perspective::set_view(scene, app);
        // Behind the pause menu the HUD's symbology would show through the backdrop
        if pause_menu::is_open(app) {
            hud::clear(app);
        } else {
            draw_hud(scene, app);
        }
    }
}

// Every unit in the level draws its debug gizmos, or none does: aircraft (forces, aero), ground units, radars
// (beam, contacts), the windsock (the wind)
fn set_level_debug(scene: &mut Scene, debug: bool) {
    for node in scene.content.nodes.iter_mut() {
        if let Some(aircraft) = node.get_behavior_mut::<Aircraft>() {
            aircraft.debug = debug;
        }
        if let Some(unit) = node.get_behavior_mut::<ground_unit::GroundUnit>() {
            unit.debug = debug;
        }
        if let Some(radar) = node.get_behavior_mut::<Radar>() {
            radar.debug = debug;
        }
        if let Some(windsock) = node.get_behavior_mut::<windsock::Windsock>() {
            windsock.debug = debug;
        }
    }
}

// The HUD of the jet the camera's in, once the camera's placed this frame; none outside the cockpit
fn draw_hud(scene: &Scene, app: &mut App) {
    hud::clear(app);
    let Some(camera) = scene.get_node("Camera") else {
        return;
    };
    let (Some(lens), Some(eye)) = (
        camera.get_property::<CameraLens>(),
        camera.get_property::<Transform3D>(),
    ) else {
        return;
    };
    let Some(view) = camera.get_behavior::<Camera>() else {
        return;
    };
    if !view.in_cockpit() {
        return;
    }
    let Some(jet) = view.following().and_then(|id| scene.get_node(id)) else {
        return;
    };
    let (Some(transform), Some(aircraft)) = (
        jet.get_property::<Transform3D>(),
        jet.get_behavior::<Aircraft>(),
    ) else {
        return;
    };
    // The INS attitude as it's drawn this frame, so the horizon line stays on the horizon between steps
    let mut sensors = aircraft.sensors;
    sensors.attitude = transform.rotation;
    // Where the eye is in the jet: the glass is seen from there
    let eye_in_jet = transform.rotation.inverse() * (eye.position - transform.position);
    let hud = &aircraft.avionics.hud;
    let area = hud.optics.visible(eye_in_jet);
    let picture = hud.symbology(&sensors, &area);
    let view = hud::View {
        eye: eye.position,
        rotation: eye.rotation,
        fovy: lens.fovy,
    };
    hud::draw(app, &picture, &area, &view, transform.rotation);
}
