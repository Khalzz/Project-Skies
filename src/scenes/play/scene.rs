use crate::prefabs::aircraft::aircraft::Aircraft;
use crate::prefabs::aircraft::autopilot::autopilot::{Autopilot, Speed};
use crate::prefabs::aircraft::avionics::gunsight;
use crate::prefabs::aircraft::avionics::hmd::{self, Hmd, HMD_LINES, HMD_TEXT};
use crate::prefabs::aircraft::avionics::hud::{self, Hud, HUD_LINES, HUD_TEXT};
use crate::prefabs::aircraft::avionics::display;
use crate::prefabs::aircraft::avionics::hud_cover;
use crate::prefabs::aircraft::avionics::weapons::{MasterMode, SeekerCue, GUN};
use crate::prefabs::bombs;
use crate::prefabs::bullets;
use crate::prefabs::camera;
use crate::prefabs::camera::camera::Camera;
use crate::prefabs::camera::camera_view::CameraKind;
use crate::prefabs::decoys::Decoy;
use crate::prefabs::ground_unit::{
    self,
    air_defense::{
        radar::{Radar, RADAR_GIZMOS},
        sam::{clear_links, Sam, LINK_GIZMOS, LINK_LINES},
        AirDefenseType,
    },
    UnitType,
};
use crate::prefabs::loadout::{Loadout, LoadoutSetup};
use crate::prefabs::missile::{Airspace, TargetTrack};
use crate::prefabs::ocean::{self, Ocean};
use crate::prefabs::stores::weapon::Seeker;
use crate::prefabs::unit_indicator;
use crate::prefabs::windsock;
use crate::prefabs::world::aerial_perspective;
use crate::prefabs::world::atmosphere::Atmosphere;
use crate::prefabs::world::splashes::Splashes;
use crate::scenes::play::battleground::battleground::{BattleUnit, Coalition};
use crate::prefabs::ground_unit::GroundUnit;
use crate::scenes::play_old::flight_manager::flight_manager as FlightManager;
use crate::scenes::play_old::map::Difficulty;

use nalgebra::Vector3;
use pankarta_software::prelude::*;
use sdl2::sys::KeyCode;

use super::battleground::battleground::Battleground;
use super::heat_view;
use super::multitool::MultiTool;
use super::pause_menu;
use super::ui;

/// F5 steps through these, one a press: what the level's debug gizmos show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DebugView {
    Off,
    /// Forces, aero, gear, hardpoints, the wind.
    Physics,
    /// The bots' routes.
    Paths,
    /// Radar beams, contacts, and the radar-SAM links and aiming.
    Radars,
    /// The aircraft radars: the player's jet's scan, beam, contacts, notch, cursor and B-scope.
    AircraftRadars,
}

impl DebugView {
    fn next(self) -> Self {
        match self {
            Self::Off => Self::Physics,
            Self::Physics => Self::Paths,
            Self::Paths => Self::Radars,
            Self::Radars => Self::AircraftRadars,
            Self::AircraftRadars => Self::Off,
        }
    }
}

const PHYSICS_GIZMOS: &[&str] = &["aircraft", "aero", "gear", "forces", "hardpoints", "wind"];
/// The gizmo channel the bots' routes are drawn in.
pub const PATHS_GIZMOS: &str = "paths";

pub struct Play {
    ocean: Ocean,
    // F5: every unit's debug gizmos in the level (see set_level_debug)
    debug_view: DebugView,
    // F8: what a heat-seeker sees (see heat_view)
    heat_view: bool,
    flight_manager: FlightManager,
    pub battleground: Battleground,
    // F9: the development menus (see multitool)
    multitool: MultiTool,
}

impl Play {
    pub fn new(scene: &mut Scene, app: &mut App, environment: Sky) -> Self {
        app.environment.set_sky(environment);
        app.frame.plan = crate::frame_plans::sandbox();
        // Video > Shadows (see game_settings::ShadowSettings)
        app.environment.set_shadows(crate::game_settings::shadows());
        // The cockpit's head-up display (see avionics/hud.rs)
        app.add_line_set(HUD_LINES, false);
        app.add_text_set(HUD_TEXT, false);
        // And the helmet display's (see avionics/hmd.rs): unmasked, fixed to the head
        app.add_line_set(HMD_LINES, false);
        // The radar-SAM links, as wide as the world they're in (see sam::LINK_LINES)
        app.add_line_set(LINK_LINES, false);
        // The missiles' lines to their targets (see unit_indicator)
        app.add_line_set(unit_indicator::MISSILE_LINES, false);
        app.add_text_set(HMD_TEXT, false);
        // F8's heat view, in screen pixels over the graded picture
        heat_view::register(app);
        // F5's radars view: the jet radar's top-down picture (see radar::scope)
        crate::prefabs::radar::scope::register(app);
        // The cockpit screens' display slots (see avionics::mfd::present)
        crate::prefabs::aircraft::avionics::mfd::present::register(app);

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
                    // Whatever goes into the sea splashes
                    .with_behavior(Splashes::default())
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

        // What the missiles fly through - the aircraft and the sun, put up every frame (see publish_airspace)
        Airspace::spawn(scene, app, Default::default());
        // Top right: who downed or damaged whom (see prefabs::kill_feed)
        scene
            .spawn_node(app, crate::prefabs::kill_feed::node())
            .unwrap();
        scene.spawn_node(app, unit_indicator::node()).unwrap();
        // The gun rounds in flight, every aircraft's (see prefabs::bullets)
        scene
            .spawn_node(app, crate::prefabs::bullets::node())
            .unwrap();

        let f16_loadout = f16_loadout();

        let mut battleground = Battleground::new();

        /*
            The island is split in two: blue holds the west, round Mataveri (the runway, the town), red the east.
            Each side has an air defense network of its own - search radars and a ring of SAMs round them, every
            SAM linked to every radar of its side (see Sam::links):
            - red's on the far side of the island, away from the runway so the takeoff isn't under fire;
            - blue's round the airport, south of the runway past the parking (the town is north of it).
            Each unit is put on the ground below its spot (a ray down from above), or dropped from a little above
            `height` if the ground isn't there to hit yet. One whose spot turns out to be the sea is left out.
        */
        let sea_level = Ocean::default().sea_level();
        let mut network = |center: Vector3<f32>, height: f32, coalition: Coalition, units: &[(f32, f32, AirDefenseType)]| {
            for (dx, dz, unit) in units {
                let (x, z) = (center.x + dx, center.z + dz);
                // Facing outward from the network's center (the model's front is its -z) (the ground unit keeps this heading when it settles)
                let rotation = Vector3::new(*dx, 0.0, *dz)
                    .try_normalize(1e-3)
                    .map_or_else(UnitQuaternion::identity, |out| UnitQuaternion::face_towards(&-out, &Vector3::y()));
                let hit = app.physics.cast_ray(Vector3::new(x, height + 1500.0, z), -Vector3::y(), 3000.0, None);
                if hit.as_ref().is_some_and(|hit| hit.point.y < sea_level + 2.0) {
                    eprintln!("{coalition:?} air defense: ({x:.0}, {z:.0}) is in the sea - left out");
                    continue;
                }
                let y = hit.map_or(height + 20.0, |hit| hit.point.y + 5.0);
                battleground
                    .spawn(
                        scene,
                        app,
                        BattleUnit::Ground { unit: GroundUnit::new(UnitType::AirDefense(unit.clone())) },
                        Transform3D { position: Vector3::new(x, y, z), rotation, ..Default::default() },
                        coalition,
                    )
                    .unwrap();
            }
        };
        // Two radars, and the SAMs in rings round them: (radius, how many) - each ring turned by its radius so
        // the rings don't line up
        let site = |radars: &[(f32, f32)], rings: &[(f32, usize)]| {
            let mut units: Vec<(f32, f32, AirDefenseType)> = radars
                .iter()
                .map(|&(dx, dz)| (dx, dz, AirDefenseType::Radar(Radar::new(40_000.0, false))))
                .collect();
            for &(radius, count) in rings {
                for n in 0..count {
                    let angle = std::f32::consts::TAU * n as f32 / count as f32 + radius;
                    units.push((radius * angle.cos(), radius * angle.sin(), AirDefenseType::Sam(Sam::new(true, 10_000.0))));
                }
            }
            units
        };
        network(
            Vector3::new(8443.0, 0.0, -2188.0),
            731.0,
            Coalition::Red,
            &site(&[(0.0, 0.0), (600.0, 350.0)], &[(250.0, 4), (700.0, 3)]),
        );
        // Blue's: 600 m south of the runway's middle, its rings kept clear of the runway itself (158 m from the centreline)
        network(
            on_runway(1650.0, 600.0, 0.0),
            110.0,
            Coalition::Blue,
            &site(&[(0.0, 0.0), (-400.0, 120.0)], &[(220.0, 4), (400.0, 3)]),
        );

        let player = battleground
            .spawn(
                scene,
                app,
                BattleUnit::Aircraft {
                    unit: Aircraft::f16().equip(&f16_loadout),
                },
                // Parked on the taxiway right of the runway, on its gear
                parked(PARKING[1]),
                Coalition::Blue,
            )
            .unwrap();
        /*
            The bots, each side flying its routes over its own half of the island (terrain up to ~1 000 m) - blue
            the west round the airport and the town, red the east round its air defense - each at its own height.
            F10 steps the camera through them, F5 draws their routes.
        */
        let mut bot =
            |coalition: Coalition, aircraft: Aircraft, route: &[(f32, f32, f32)], speed: f32| {
                let point = |(x, y, z): (f32, f32, f32)| Vector3::new(x, y, z);
                // It starts on the route's last point, flying toward its first
                let (start, first) = (point(route[route.len() - 1]), point(route[0]));
                battleground
                    .spawn(
                        scene,
                        app,
                        BattleUnit::Aircraft {
                            unit: aircraft
                                .autopilot(Autopilot::new(
                                    route,
                                    Speed::Hold(speed),
                                    Difficulty::Medium,
                                    true,
                                ))
                                .airborne(speed),
                        },
                        Transform3D {
                            position: start,
                            // Nose (-Z) at the first point
                            rotation: UnitQuaternion::face_towards(&(start - first), &Vector3::y()),
                            ..Default::default()
                        },
                        coalition,
                    )
                    .unwrap();
            };

        // Blue, the west
        // F-16 1: the west coast, round the airport and the town from outside
        bot(
            Coalition::Blue,
            Aircraft::f16().equip(&f16_loadout),
            &[
                (-4000.0, 1500.0, 6500.0),
                (-12500.0, 1500.0, 5500.0),
                (-13000.0, 1500.0, 500.0),
                (-8000.0, 1500.0, -2500.0),
                (-3000.0, 1600.0, 1000.0),
            ],
            220.0,
        );
        // F-16 2: tighter, over the airport, the other way round and higher
        bot(
            Coalition::Blue,
            Aircraft::f16().equip(&f16_loadout),
            &[
                (-7000.0, 1900.0, 1500.0),
                (-10500.0, 1900.0, 4000.0),
                (-7000.0, 1900.0, 7000.0),
                (-3500.0, 1900.0, 4000.0),
            ],
            200.0,
        );
        // MQ-9: round the runway and the town
        bot(
            Coalition::Blue,
            Aircraft::mq9(),
            &[
                (-6000.0, 1200.0, 2000.0),
                (-6000.0, 1200.0, 6000.0),
                (-11000.0, 1200.0, 6000.0),
                (-11000.0, 1200.0, 2000.0),
            ],
            90.0,
        );

        // Red, the east
        // F-16: the east coast, round its half of the island
        bot(
            Coalition::Red,
            Aircraft::f16().equip(&f16_loadout),
            &[
                (2000.0, 1500.0, 5500.0),
                (9500.0, 1500.0, 1500.0),
                (10500.0, 1500.0, -3500.0),
                (7000.0, 1500.0, -6500.0),
                (1000.0, 1500.0, -6000.0),
                (500.0, 1800.0, 0.0),
            ],
            220.0,
        );
        // MQ-9 1: round its air defense
        bot(
            Coalition::Red,
            Aircraft::mq9(),
            &[
                (12000.0, 1500.0, -2200.0),
                (8400.0, 1500.0, 1300.0),
                (4900.0, 1500.0, -2200.0),
                (8400.0, 1500.0, -5700.0),
            ],
            90.0,
        );
        // MQ-9 2: the middle of the east half
        bot(
            Coalition::Red,
            Aircraft::mq9(),
            &[
                (6000.0, 1600.0, 0.0),
                (3500.0, 1600.0, 3000.0),
                (1000.0, 1600.0, 0.0),
                (3500.0, 1600.0, -3000.0),
            ],
            90.0,
        );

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
            debug_view: DebugView::Off,
            heat_view: false,
            battleground,
            flight_manager,
            multitool: MultiTool::new(),
        }
    }
}

/*
    Every F-16 armed alike: an AIM-9X on each wingtip and outer station, a Mk-82 on each middle
    station, the 370 gallon tanks on the wet stations. A store a station doesn't take is reported and left off (see Hardpoint::accepting).
*/
pub fn f16_loadout() -> LoadoutSetup {
    LoadoutSetup::new()
        .with("1 Left wingtip", "missiles/aim-9x")
        .with("2 Left outer", "missiles/aim-9x")
        .with("8 Right outer", "missiles/aim-9x")
        .with("9 Right wingtip", "missiles/aim-9x")
        .with("3 Left middle", "bombs/mk-82")
        .with("7 Right middle", "bombs/mk-82")
        .with("4 Left inner", "fuel_tanks/370-gal")
        .with("6 Right inner", "fuel_tanks/370-gal")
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
        let _timed = pankarta_software::core::tooling::profile::scope("play update");
        // The air defense's debug lines: its units put this frame's after this, in their own updates
        clear_links(app);
        crate::prefabs::radar::scope::clear(app);
        crate::prefabs::aircraft::avionics::mfd::present::clear(app);
        // Escape: the pause menu. While it's up the game stands still, and none of the keys below do anything
        pause_menu::update(scene, app);
        self.multitool.update(scene, app, &mut self.battleground);
        if pause_menu::is_open(app) {
            unit_indicator::update(scene, app, true);
            return;
        }

        // F11: the simulation stops - planes, missiles, radars and SAMs stand still (the clock is at 0) - and
        // starts again. The camera, the tools and the debug views go on working meanwhile
        if app.input.is_action_just_pressed("toggle_sim_freeze") {
            pause_menu::set_frozen(app, !pause_menu::frozen());
            println!("Simulation {}", if pause_menu::frozen() { "frozen" } else { "running" });
        }

        // Where every aircraft is, for the missiles in flight - before they fly themselves this frame
        publish_airspace(scene, app);
        // The squads' wingmen onto their slots round their leaders
        self.battleground.update(scene, app);

        // Its data.ron's edits, live
        self.flight_manager.update(scene, app.time.delta_time);

        // F5: every unit's debug gizmos in the level
        if app.input.is_action_just_pressed("toggle_forces_debug") {
            self.debug_view = self.debug_view.next();
            set_level_debug(scene, app, self.debug_view);
        }
        // F8: the heat view
        if app.input.is_action_just_pressed("toggle_heat_view") {
            self.heat_view = !self.heat_view;
        }
        // F6: every collider in the level (the physics world's, so everything with a body)
        if app.input.is_action_just_pressed("toggle_colliders_debug") {
            let physics = &mut app.physics.debug;
            physics.colliders = !physics.colliders;
        }
        // F12: steps through the shadow debug views - off, then which map
        // each pixel reads (red nearest, then green, blue, yellow, cyan,
        // magenta), then the maps themselves (bottom left, nearest first),
        // then every model's edges, then off again
        if app.input.is_action_just_pressed("toggle_shadow_cascades") {
            let debug = &mut app.world3d.debug;
            let shadow_debug = &mut app.environment.debug;
            let (cascades, maps, wireframe) =
                match (shadow_debug.shadow_cascades, shadow_debug.shadows, debug.wireframe) {
                    (false, false, false) => (true, false, false),
                    (true, false, false) => (false, true, false),
                    (false, true, false) => (false, false, true),
                    _ => (false, false, false),
                };
            shadow_debug.shadow_cascades = cascades;
            shadow_debug.shadows = maps;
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
        let _timed = pankarta_software::core::tooling::profile::scope("play after cameras");
        // The sea's waves, around where the camera is drawn from.
        self.ocean
            .update(scene, "world", app.time.delta_time, &app.origin);
        aerial_perspective::set_view(scene, app);
        // The G on the pilot's eyes, from the camera, into the plan's g_vision step (HUD as drawn)
        let mut effects = scene
            .get_node("Camera")
            .and_then(|node| node.get_behavior::<Camera>())
            .map(Camera::screen_effects)
            .unwrap_or_default();
        // F8: the world grey and dim under the heat sources
        heat_view::clear(app);
        if self.heat_view && !pause_menu::is_open(app) {
            effects.desaturation = 1.0;
            effects.darkening = effects.darkening.max(0.45);
            draw_heat_view(scene, app);
        }
        app.shaders.set_instance(
            crate::screen_effects::G_VISION,
            crate::screen_effects::G_VISION,
            &effects.params(1.0),
        );
        // The HUD's glass as the camera sees it, for the cockpit between the two to hide the HUD
        hud_cover::set_glass(hud_glass(scene, app));
        // Each aircraft's team and distance over it, the camera placed
        unit_indicator::update(scene, app, pause_menu::is_open(app));
        // Behind the pause menu the HUD's symbology would show through the backdrop
        let cue = if pause_menu::is_open(app) {
            hud::clear(app);
            hmd::clear(app);
            None
        } else {
            draw_hud(scene, app)
        };
        // Where the helmet cues the seeker, for the next frame's weapons: only the jet the pilot's head is in
        for node in scene.content.nodes.iter_mut() {
            let id = node.id.clone();
            if let Some(aircraft) = node.get_behavior_mut::<Aircraft>() {
                aircraft.avionics.weapons.fire_control.cue = cue
                    .as_ref()
                    .filter(|(jet, _)| *jet == id)
                    .map(|(_, look)| *look);
            }
        }
    }
}

// Every unit in the level draws its debug gizmos, or none does: aircraft (forces, aero), ground units, radars
// (beam, contacts), the windsock (the wind)
fn set_level_debug(scene: &mut Scene, app: &mut App, view: DebugView) {
    let debug = view != DebugView::Off;
    // Each view shows its own gizmo channels, nobody else's
    for (channels, shown) in [
        (PHYSICS_GIZMOS, DebugView::Physics),
        ([PATHS_GIZMOS].as_slice(), DebugView::Paths),
        ([RADAR_GIZMOS, LINK_GIZMOS].as_slice(), DebugView::Radars),
        ([crate::prefabs::radar::AIRCRAFT_RADAR_GIZMOS].as_slice(), DebugView::AircraftRadars),
    ] {
        for channel in channels {
            app.gizmos.set_enabled(channel, view == shown);
        }
    }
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
        if let Some(sam) = node.get_behavior_mut::<ground_unit::air_defense::sam::Sam>() {
            sam.debug = debug;
        }
        if let Some(windsock) = node.get_behavior_mut::<windsock::Windsock>() {
            windsock.debug = debug;
        }
    }
}

// The weapons system's cue as the HUD draws it, a locked target where it's drawn this frame - None in NAV:
// the HUD stays on its NAV page
fn weapon_symbols(
    scene: &Scene,
    app: &App,
    jet: &str,
    aircraft: &Aircraft,
    transform: &Transform3D,
    eye: Vector3<f32>,
) -> Option<hud::WeaponSymbols> {
    let mode = aircraft.avionics.weapons.mode;
    if mode == MasterMode::Nav {
        return None;
    }
    let cue = &aircraft.avionics.weapons.cue;
    let seeker = match &cue.seeker {
        Some(SeekerCue::Diamond { direction }) => Some(hud::SeekerMark::Diamond(*direction)),
        Some(SeekerCue::Locked {
            target,
            flash_off: false,
        }) => scene
            .get_node(target)
            .and_then(|node| node.get_property::<Transform3D>())
            .map(|target| hud::SeekerMark::Locked(target.position - transform.position)),
        _ => None,
    };
    // The gun has a locked target: the funnel marks where to put it
    let weapons = &aircraft.avionics.weapons;
    let gun_locked = (weapons.gun_selected() || weapons.dogfight())
        && weapons.fire_control.seeker_target.is_some();
    let page = match mode {
        MasterMode::AirToGround if weapons.selected.as_deref() == Some(GUN) => hud::Page::Strafe,
        MasterMode::AirToGround => hud::Page::Ccip,
        _ if weapons.dogfight() => hud::Page::Dogfight,
        _ => hud::Page::Radar,
    };
    Some(hud::WeaponSymbols {
        page,
        gun_selected: weapons.selected.as_deref() == Some(GUN),
        vertical_scan: weapons.vertical_scan(),
        ccip: (mode == MasterMode::AirToGround)
            .then(|| ccip(scene, app, jet, aircraft, transform, eye))
            .flatten(),
        status: cue.status.clone(),
        seeker,
        range: cue.range.map(|range| hud::RangeScale {
            range: range.range,
            min_range: range.min_range,
            max_range: range.max_range,
            no_escape: range.no_escape,
            closure: range.closure,
            top: range.scale_top,
            in_range: range.in_range,
        }),
        gun_locked,
    })
}

/*
    The A-G pipper: where the selected bomb let go now would land - or, with the gun, where its rounds would hit.
    None without a solution.
*/
fn ccip(
    scene: &Scene,
    app: &App,
    jet: &str,
    aircraft: &Aircraft,
    transform: &Transform3D,
    eye: Vector3<f32>,
) -> Option<hud::Ccip> {
    let weapons = &aircraft.avionics.weapons;
    let selected = weapons.selected.as_deref()?;
    let velocity = app
        .physics
        .body(jet)
        .map_or(Vector3::zeros(), |body| *body.linvel());
    let (at, seconds) = if selected == GUN {
        let gun = aircraft.armament.gun.as_ref()?;
        let muzzle = transform.position + transform.rotation * gun.muzzle;
        let along = transform.rotation * -Vector3::z();
        bullets::impact(
            &app.physics,
            muzzle,
            velocity + along * gun.muzzle_velocity,
            jet,
        )?
    } else {
        let loadout = scene.get_node(jet)?.get_property::<Loadout>()?;
        let (hardpoint, _) = weapons.next_hardpoint(loadout, selected)?;
        let (hardpoint, store) = loadout
            .mounted()
            .find(|(mounted, _)| mounted.name == hardpoint)?;
        let from = transform.position + transform.rotation * hardpoint.store_center();
        let atmosphere = Atmosphere::from_world(scene.get_node("world"), &app.origin);
        let leaving = bombs::release_velocity(velocity, transform.rotation);
        bombs::impact(&app.physics, &atmosphere, store, from, leaving, jet)?
    };
    Some(hud::Ccip {
        direction: at - eye,
        range: (at - transform.position).norm(),
        seconds,
    })
}

// What the missiles fly through this frame: every aircraft, every flare burning and the sun (see
// prefabs::missile::Airspace)
fn publish_airspace(scene: &mut Scene, app: &App) {
    let aircraft = heat_sources(scene, app);
    let sun = sun_direction(scene);
    Airspace::publish(scene, aircraft, sun);
    publish_datalink(scene, app);
}

// The heat view from the camera: every aircraft, every flare burning, and the sun
fn draw_heat_view(scene: &Scene, app: &mut App) {
    let _timed = pankarta_software::core::tooling::profile::scope("heat view");
    let Some(camera) = scene.get_node("Camera") else {
        return;
    };
    let (Some(lens), Some(eye)) = (
        camera.get_property::<CameraLens>(),
        camera.get_property::<Transform3D>(),
    ) else {
        return;
    };
    // Each jet's heat at its nozzle (where it shows, the jet the camera's in too), each flare's where it is
    let mut sources: Vec<heat_view::Source> = scene
        .content
        .nodes
        .iter()
        .filter_map(|node| {
            let transform = node.get_property::<Transform3D>()?;
            if let Some(decoy) = node.get_behavior::<Decoy>() {
                let track = decoy.track(&node.id, transform.position)?;
                return Some(heat_view::Source {
                    position: track.position,
                    heat: Some(track.heat),
                });
            }
            let aircraft = node.get_behavior::<Aircraft>()?;
            let position = transform.position + transform.rotation * aircraft.heat_point();
            Some(heat_view::Source {
                position,
                heat: Some(aircraft.heat()),
            })
        })
        .collect();
    if let Some(sun) = sun_direction(scene) {
        sources.push(heat_view::Source {
            position: sun,
            heat: None,
        });
    }
    heat_view::draw(app, eye.position, eye.rotation, lens.fovy, &sources);
}

// Which way the sun is (a unit direction): its light shines along the sun node's -Z, the sun's the other way
fn sun_direction(scene: &Scene) -> Option<Vector3<f32>> {
    scene
        .get_node("sun")
        .and_then(|node| node.get_property::<Transform3D>())
        .map(|sun| -(sun.rotation * -Vector3::z()))
}

// Every aircraft and every flare burning, as a missile sees them
fn heat_sources(scene: &Scene, app: &App) -> Vec<TargetTrack> {
    scene
        .content
        .nodes
        .iter()
        .filter_map(|node| {
            let transform = node.get_property::<Transform3D>()?;
            if let Some(decoy) = node.get_behavior::<Decoy>() {
                return decoy.track(&node.id, transform.position);
            }
            let aircraft = node.get_behavior::<Aircraft>()?;
            // Down on the ground or in the sea: a wreck, not in the air any more - no seeker or radar sees it as a
            // target (it floats, still warm, still moving with the swell)
            if aircraft.damage.down() {
                return None;
            }
            let velocity = app
                .physics
                .body(&node.id)
                .map_or(Vector3::zeros(), |body| *body.linvel());
            Some(aircraft.target_track(&node.id, transform, velocity))
        })
        .collect()
}

// Each coalition's datalink this frame, on the airspace node: every live radar's tracks - the ground radars' and
// every aircraft radar's - shared with the rest of its side (see radar::datalink)
fn publish_datalink(scene: &mut Scene, app: &App) {
    use crate::prefabs::missile::airspace::AIRSPACE;
    use crate::prefabs::radar::datalink::{Datalink, Report, SourceKind};
    // Every radar's contacts: the link takes each radar's only on its turn
    let reports: Vec<Report> = scene
        .content
        .nodes
        .iter()
        .filter_map(|node| {
            let coalition = *node.get_property::<Coalition>()?;
            let source_position = node.get_property::<Transform3D>()?.position;
            let (kind, tracks) = if let Some(radar) = node.get_behavior::<Radar>() {
                (SourceKind::Ground, radar.tracks(&node.id))
            } else {
                let aircraft = node.get_behavior::<Aircraft>()?;
                if aircraft.damage.wrecked() {
                    return None;
                }
                (SourceKind::Air, aircraft.radar.as_ref()?.tracks(&node.id))
            };
            Some(Report { source: node.id.clone(), coalition, kind, source_position, tracks })
        })
        .collect();
    let Some(airspace) = scene.content.nodes.get_mut(AIRSPACE) else { return };
    if airspace.get_property::<Datalink>().is_none() {
        airspace.set_property(Datalink::default());
    }
    if let Some(datalink) = airspace.get_property_mut::<Datalink>() {
        // The link isn't a behavior: it follows the floating origin itself
        if let Some(shift) = app.origin.last_shift() {
            datalink.shift(shift);
        }
        datalink.update(app.time.delta_time, reports);
    }
}

// The followed jet's HUD glass as the camera sees it, from the cockpit
fn hud_glass(scene: &Scene, app: &App) -> Option<hud_cover::Glass> {
    let camera = scene.get_node("Camera")?;
    let (lens, eye) = (
        camera.get_property::<CameraLens>()?,
        camera.get_property::<Transform3D>()?,
    );
    let view = camera
        .get_behavior::<Camera>()
        .filter(|view| view.in_cockpit())?;
    let jet = view.following().and_then(|id| scene.get_node(id))?;
    let (transform, aircraft) = (
        jet.get_property::<Transform3D>()?,
        jet.get_behavior::<Aircraft>()?,
    );
    // A screen has no glass to cover the cockpit with
    if aircraft.avionics.hud.is_screen() {
        return None;
    }
    let size = app.window.pixel_size;
    hud_cover::Glass::seen(
        &aircraft.avionics.hud.optics.glass,
        transform.position,
        transform.rotation,
        eye.position,
        eye.rotation,
        lens.fovy,
        size.width as f32 / size.height.max(1) as f32,
        (lens.znear, lens.zfar.unwrap_or(4_000_000.0)),
    )
}

/*
    The HUD and the helmet display of the jet the camera's in, once the camera's placed this frame; none outside
    the cockpit. The jet and where the helmet cues its seeker (a world direction) while the helmet display is up
    in the Fox-2 mode.
*/
fn draw_hud(scene: &Scene, app: &mut App) -> Option<(String, Vector3<f32>)> {
    let _timed = pankarta_software::core::tooling::profile::scope("hud");
    hud::clear(app);
    hmd::clear(app);
    let camera = scene.get_node("Camera")?;
    let (lens, eye) = (
        camera.get_property::<CameraLens>()?,
        camera.get_property::<Transform3D>()?,
    );
    let view = camera.get_behavior::<Camera>()?;
    if !view.in_cockpit() {
        return None;
    }
    let jet = view.following().and_then(|id| scene.get_node(id))?;
    let (transform, aircraft) = (
        jet.get_property::<Transform3D>()?,
        jet.get_behavior::<Aircraft>()?,
    );
    // Broken up or crashed: the displays are dead
    if aircraft.damage.wrecked() {
        return None;
    }
    // The INS attitude as it's drawn this frame, so the horizon line stays on the horizon between steps
    let mut sensors = aircraft.sensors;
    sensors.attitude = transform.rotation;
    // Where the eye is in the jet: the glass is seen from there
    let eye_in_jet = transform.rotation.inverse() * (eye.position - transform.position);
    let hud = &aircraft.avionics.hud;
    let size = app.window.pixel_size;
    let aspect = size.width as f32 / size.height.max(1) as f32;
    // A screen's HUD is a display over the picture: the jet's own attitude and flight, whichever way the camera
    // looks, spread over the whole window (no glass, no helmet)
    if hud.is_screen() {
        let picture = hud.screen_symbology(&sensors, hud::ScreenView { fovy: lens.fovy, aspect, rotation: eye.rotation });
        let area = Hud::screen_area(lens.fovy, aspect);
        let hud_view = hud::View { eye: eye.position, rotation: eye.rotation, fovy: lens.fovy, screen: true };
        hud::draw(app, &picture, &area, &hud_view, eye.rotation);
        return None;
    }
    let area = hud.optics.visible(eye_in_jet);
    let weapons = weapon_symbols(scene, app, &jet.id, aircraft, transform, eye.position);
    let gravity = app.physics.gravity();
    let gun = aircraft.armament.gun.as_ref().map(|gun| gunsight::GunCue {
        rounds: gun.rounds,
        impacts: gunsight::predict(
            &hud.gun_sensors(&sensors),
            eye_in_jet,
            gun.muzzle,
            gun.muzzle_velocity,
            gravity,
        ),
    });
    // Where the cockpit camera sits, without the head's movements
    let views = aircraft.cameras.of(CameraKind::FirstPerson);
    let resting_eye = views.get(view.view_selection().1).or(views.first()).map_or(eye_in_jet, |view| view.offset);
    // Drawn from the plane's hud.ron when the multitool says so (and it's loaded); hud.rs otherwise
    let from_file = aircraft.avionics.displays.as_ref().filter(|_| aircraft.avionics.use_displays).and_then(|set| {
        let frame = display::Frame { hud, sensors: &sensors, area: &area, resting_eye, weapons: weapons.as_ref(), gun: gun.as_ref() };
        let flags = display::flags_of(hud, weapons.as_ref());
        display::draw(set, "hud", display::master_of(weapons.as_ref()), &flags, &frame).map(|(picture, _)| picture)
    });
    let mut picture = from_file.unwrap_or_else(|| hud.symbology(&sensors, &area, resting_eye, weapons.as_ref(), gun.as_ref()));
    // The radar's lock, in every mode - unless the seeker's own lock box is already up
    let radar_lock = aircraft.radar.as_ref().and_then(|radar| radar.locked_position());
    let seeker_locked = aircraft.avionics.weapons.fire_control.seeker_target.is_some();
    if let Some(target) = radar_lock.filter(|_| !seeker_locked) {
        hud::radar_lock_mark(&mut picture, &sensors, &area, target - transform.position);
    }
    // The HSD's mark, where the radar - else the datalink - has it
    let mark = aircraft
        .avionics
        .mfds
        .as_ref()
        .and_then(|mfds| mfds.marked())
        .and_then(|id| aircraft.radar.as_ref()?.track_position(id));
    if let Some(target) = mark {
        hud::mark_diamond(&mut picture, &sensors, &area, target - transform.position);
    }
    let hud_view = hud::View {
        eye: eye.position,
        rotation: eye.rotation,
        fovy: lens.fovy,
        screen: false,
    };
    hud::draw(app, &picture, &area, &hud_view, transform.rotation);

    // The helmet: up while the head looks outside, off the glass and over the sill
    let look = eye.rotation * -Vector3::z();
    let alpha = aircraft.avionics.hmd.visibility(
        &hud.optics,
        eye_in_jet,
        transform.rotation.inverse() * look,
    );
    if alpha <= 0.0 {
        return None;
    }
    let weapons_system = &aircraft.avionics.weapons;
    let nose = transform.rotation * -Vector3::z();
    let locked = weapons_system.fire_control.seeker_target.is_some();
    let boresight = Hmd::boresight(weapons_system.seeker(), locked, nose, look);
    // The seeker's lock - else the radar's, boxed the same
    let radar_box = radar_lock.map(|target| hmd::Lock { direction: target - eye.position, boxed: true });
    let lock = weapons_system
        .fire_control
        .seeker_target
        .as_ref()
        .and_then(|target| {
            let target = scene.get_node(target)?.get_property::<Transform3D>()?;
            let boxed = !matches!(
                weapons_system.cue.seeker,
                Some(SeekerCue::Locked {
                    flash_off: true,
                    ..
                })
            );
            Some(hmd::Lock {
                direction: target.position - eye.position,
                boxed,
            })
        })
        .or(radar_box);
    let (width, height) = (
        app.window.pixel_size.width as f32,
        app.window.pixel_size.height as f32,
    );
    let half_height = (lens.fovy.to_radians() / 2.0).tan();
    let half_view = nalgebra::Vector2::new(half_height * width / height.max(1.0), half_height);
    // A heat-seeker selected (and left): the Fox-2 mode, with the seeker's cross
    let fox2 = weapons_system
        .seeker()
        .is_some_and(|seeker| seeker.seeker == Seeker::InfraRed);
    // From the plane's hud.ron, when the multitool says so (as the HUD above); hmd.rs otherwise
    let from_file = aircraft.avionics.displays.as_ref().filter(|_| aircraft.avionics.use_displays).and_then(|set| {
        let frame = display::HmdFrame { sensors: &sensors, head: eye.rotation, half_view, boresight, lock, size: hmd::fixed_size(lens.fovy) };
        let flags = display::Flags { fox2, ..display::flags_of(hud, weapons.as_ref()) };
        display::draw_hmd(set, "hmd", display::master_of(weapons.as_ref()), &flags, &frame).map(|(picture, _)| picture)
    });
    let mut picture = from_file.unwrap_or_else(|| Hmd::symbology(&sensors, eye.rotation, half_view, boresight, lock, fox2, hmd::fixed_size(lens.fovy)));
    if let Some(target) = mark {
        hmd::mark_diamond(&mut picture, eye.rotation, half_view, target - eye.position, hmd::fixed_size(lens.fovy));
    }
    hmd::draw(app, &picture, eye.position, eye.rotation, lens.fovy, alpha);
    // The Fox-2 mode: the helmet's line of sight is the seeker's
    boresight.map(|_| (jet.id.clone(), look))
}
