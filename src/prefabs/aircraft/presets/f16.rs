use std::f32::consts::{FRAC_PI_2, PI};

use nalgebra::UnitVector3;
use pankarta_software::physics::compute_principal_inertia;
use pankarta_software::prelude::*;

use crate::prefabs::aircraft::aircraft::Aircraft;
use crate::prefabs::aircraft::autopilot::autopilot::Handling;
use crate::prefabs::aircraft::airframe::airframe::Mass;
use crate::prefabs::aircraft::airframe::fuselage::{Fuselage, FuselageAero};
use crate::prefabs::aircraft::airframe::landing_gear::LandingGear;
use crate::prefabs::aircraft::airframe::speedbrake::{Panel, Speedbrake};
use crate::prefabs::aircraft::flight_controls::controls::gear::GearLever;
use crate::prefabs::aircraft::airframe::wings::airfoil::Airfoil;
use crate::prefabs::aircraft::airframe::wings::body::{
    Hinge, Mix, Motion, Planform, Sections, SurfaceBody,
};
use crate::prefabs::aircraft::airframe::wings::surface::Surface;
use crate::prefabs::aircraft::airframe::Airframe;
use crate::prefabs::aircraft::avionics::avionics::Avionics;
use crate::prefabs::aircraft::damage::{Bay, Damage};
use crate::prefabs::aircraft::avionics::hmd::Hmd;
use crate::prefabs::aircraft::avionics::hud::Hud;
use crate::prefabs::aircraft::flight_controls::control_system::ControlSystem;
use crate::prefabs::aircraft::flight_controls::fbw::FlyByWire;
use crate::prefabs::aircraft::flight_controls::flight_controls::FlightControls;
use crate::prefabs::aircraft::powerplant::powerplant::Powerplant;
use crate::prefabs::aircraft::powerplant::{Engine, EngineRole, Fuel, Spool, ThrustMap, ThrustStage};
use crate::prefabs::aircraft::sensors::sensors::Sensors;
use crate::prefabs::radar::AircraftRadar;
use crate::prefabs::aircraft::armament::{Armament, Countermeasures, Dispenser, Gun};
use crate::prefabs::loadout::{Hardpoint, Loadout, Mount};
use crate::prefabs::stores::StoreCategory;
use crate::prefabs::projectile::missile::fuze::FuzeCollider;
use crate::prefabs::aircraft::vapor::Vapor;
use crate::prefabs::camera::camera_view::{CameraView, Cameras};

impl Aircraft {
    pub fn f16() -> Aircraft {
        // GE F110-GE-129: idle ~4 kN, military (max dry) ~76 kN, afterburner from ~88 kN to ~129 kN.
        // Dry thrust grows faster near the top of the lever, so it takes two stages.
        // The lever's stops are where a real throttle's are (a TECS): military power at 73%, the least afterburner
        // (1%) at 83%. Each holds a little around its stop, so a lever resting there doesn't wander off it.
        let dry = |lever, thrust| ThrustStage { lever, thrust, afterburner: false };
        let wet = |lever, thrust| ThrustStage { lever, thrust, afterburner: true };
        // Where the stops sit is the player's to move (Settings > Controller > Throttle)
        let stops = crate::game_settings::GAME_SETTINGS.lock().unwrap().throttle_stops;
        let (hold, gate) = (stops.military, stops.afterburner);
        let lit = gate + 0.005; // the gate's lighting stage
        let bend = hold * 0.58; // the dry thrust grows faster from here
        let stages = vec![
            dry((0.0, bend), (0.03, 0.18)),
            dry((bend, hold), (0.18, 0.59)),
            dry((hold, gate), (0.59, 0.59)), // the detent: military power held, up to the afterburner
            wet((gate, lit), (0.68, 0.6832)), // lighting
            wet((lit, 1.0), (0.6832, 1.0)), // up to full afterburner at the end of the travel
        ];
        let f110 = ThrustMap::new(stages);
        let engines = vec![Engine::new(
            EngineRole::Main,
            Vector3::new(0.0, 0.077, 3.53),
            129_000.0,
            f110,
            None,
        )
        .spool_rates(Spool {
            up: 51_000.0,
            afterburner: 106_000.0,
            down: 90_000.0,
        })
        .flame("Afterburner")];

        // Wing
        let planform = Planform {
            root_chord: 4.85,
            tip_chord: 1.28,
            span: 4.5,
            sweep: 38.3,
        };

        let flaperon = Sections::new(
            (1.035, 3.99),
            Planform {
                root_chord: 0.79,
                tip_chord: 0.4,
                span: 2.46,
                sweep: 8.3,
            },
            Motion::Pivoting {
                hinge: Hinge::new(
                    None,
                    (21.5, 21.5),
                    Mix {
                        flaps: 1.0,
                        roll: 1.0,
                        ..Default::default()
                    },
                ),
            },
        );

        let slat = Sections::new(
            (1.4, 1.11),
            Planform {
                root_chord: 0.55,
                tip_chord: 0.18,
                span: 3.1,
                sweep: 38.3,
            },
            // Leading edge flaps: 25 deg down, 2 up, scheduled by the flight computer; the actuator
            // answers in 0.136 s, at most 25 deg/s (NASA TP-1538)
            Motion::Pivoting {
                hinge: Hinge::new(
                    None,
                    (25.0, 2.0),
                    Mix {
                        leading_edge: 1.0,
                        ..Default::default()
                    },
                )
                .with_rate(25.0)
                .with_lag(0.136),
            },
        )
        .on_leading_edge();

        let wing = |flaperon_mesh: &str| {
            SurfaceBody::new(planform, Motion::Fixed { sections: vec![] })
                .with_section(flaperon.clone().with_mesh(flaperon_mesh))
                .with_section(slat.clone())
        };

        // 2D sections; each surface corrects them for its own planform
        let naca_64206 = Airfoil::new("assets/planes/f16/aero/naca64206.ron".to_string());
        let naca_0009 = Airfoil::new("assets/planes/f16/aero/naca0009.ron".to_string());

        // The strakes' vortex lift, sized so the wing reaches CL ~1.0 at 12 deg and ~1.6 at 25 deg
        let strakes = 5.7;

        let left_wing = Surface::new(
            "Left Wing",
            100.0,
            wing("flaperon-l"),
            Vector3::new(0.0, 0.25, -4.77),
            -Vector3::x_axis(),
            naca_64206.clone(),
        )
        .with_vortex_lift(strakes)
        .with_thickness(0.04);

        let right_wing = Surface::new(
            "Right Wing",
            100.0,
            wing("flaperon-r"),
            Vector3::new(0.0, 0.25, -4.77),
            Vector3::x_axis(),
            naca_64206,
        )
        .with_vortex_lift(strakes)
        .with_thickness(0.04);

        let stabilator = |mesh: &str| {
            SurfaceBody::new(
                Planform {
                    root_chord: 3.078,
                    tip_chord: 0.9,
                    span: 2.8,
                    sweep: 40.0,
                },
                Motion::Pivoting {
                    hinge: Hinge::new(
                        Some(mesh.to_string()),
                        (25.0, 25.0),
                        Mix {
                            pitch: -1.0,
                            roll: 0.2,
                            ..Default::default()
                        },
                    ),
                },
            )
        };

        let anhedral = 10.0_f32.to_radians();
        let (sin, cos) = anhedral.sin_cos();

        let left_stabilator = Surface::new(
            "Left Stabilator",
            40.0,
            stabilator("stabilator-l"),
            Vector3::new(0.0, 0.25, 0.261),
            UnitVector3::new_normalize(Vector3::new(-cos, -sin, 0.0)),
            naca_0009.clone(),
        );

        let right_stabilator = Surface::new(
            "Right Stabilator",
            40.0,
            stabilator("stabilator-r"),
            Vector3::new(0.0, 0.25, 0.261),
            UnitVector3::new_normalize(Vector3::new(cos, -sin, 0.0)),
            naca_0009.clone(),
        );

        let rudder = Sections::new(
            (0.22, 2.147),
            Planform {
                root_chord: 0.566,
                tip_chord: 0.289,
                span: 1.892,
                sweep: 33.4,
            },
            Motion::Pivoting {
                hinge: Hinge::new(
                    Some("rudder".to_string()),
                    (30.0, 30.0),
                    Mix {
                        yaw: 1.0,
                        ..Default::default()
                    },
                )
                .with_rate(120.0),
            },
        );

        let vertical_stabilizer = Surface::new(
            "Vertical Stabilizer",
            40.0,
            SurfaceBody::new(
                Planform {
                    root_chord: 2.6,
                    tip_chord: 1.2,
                    span: 2.2,
                    sweep: 49.0,
                },
                Motion::Fixed { sections: vec![] },
            )
            .with_section(rudder),
            Vector3::new(0.0, 1.0, 0.35),
            Vector3::y_axis(),
            naca_0009,
        );

        let surfaces = vec![
            left_wing,
            right_wing,
            left_stabilator,
            right_stabilator,
            vertical_stabilizer,
        ];

        // Internal fuel: ~3,240 kg (7,160 lb), burning ~0.18 kg/s at idle, ~1.6 at military power and ~7 at full
        // afterburner
        let fuel = Fuel::new(3240.0, 0.18, 1.6, 7.0);
        // With the tanks full: the jet's mass is this less the fuel burned (see Aircraft::fixed_update)
        let full_mass = 11900.0_f32;
        let empty_mass = full_mass - fuel.capacity_kg;
        let center_of_mass = Vector3::new(0.0, 0.029, -2.244);

        let round = ((0.0, 0.0), (1.0, 1.0));
        let body_sections: [(Vector3<f32>, &[(f32, f32, (f32, f32), (f32, f32))]); 2] = [
            (
                Vector3::new(0.0, 0.06, 3.65),
                &[
                    (0.0, 0.45, round.0, round.1),
                    (0.65, 0.53, round.0, round.1),
                    (1.4, 0.66, round.0, round.1),
                    (2.4, 0.75, round.0, round.1),
                    (3.9, 0.79, round.0, round.1),
                    (7.65, 0.85, round.0, round.1),
                    (9.8, 0.82, round.0, round.1),
                ],
            ),
            (
                Vector3::new(0.0, 0.0, -6.15),
                &[
                    (0.0, 0.74, (0.0, -0.215), (1.0, 0.59)),
                    (0.95, 0.68, (0.0, -0.19), (1.0, 0.65)),
                    (1.55, 0.62, (0.0, -0.135), (1.0, 0.7)),
                    (2.15, 0.54, (0.0, -0.06), (1.0, 0.74)),
                    (2.55, 0.48, (0.0, 0.0), (1.0, 0.74)),
                    (3.15, 0.32, (0.0, 0.08), (1.0, 0.72)),
                    (3.75, 0.12, (0.0, 0.165), (1.0, 0.71)),
                    (4.42, 0.0, (0.0, 0.185), (1.0, 1.0)),
                ],
            ),
        ];
        let along_the_nose = (UnitQuaternion::from_axis_angle(&Vector3::y_axis(), PI)
            * UnitQuaternion::from_axis_angle(&Vector3::x_axis(), FRAC_PI_2))
        .scaled_axis();

        let colliders =
            body_sections
                .iter()
                .fold(Colliders::new(), |colliders, &(tail_end, rings)| {
                    let profile = rings.iter().fold(
                        Mesh::profile_shape(16),
                        |profile, &(at, radius, offset, stretch)| {
                            profile
                                .ring(at, radius)
                                .offset(offset.0, offset.1)
                                .stretch(stretch.0, stretch.1)
                        },
                    );
                    colliders.add(
                        Collider::from_mesh(&profile, ModelShape::ConvexHull)
                            .translation(tail_end)
                            .rotation(along_the_nose)
                            .friction(0.8)
                            .density(0.0),
                    )
                });
        // Each body section as a box: half its size and where its middle is
        let fuselage_boxes: Vec<(Vector3<f32>, Vector3<f32>)> = body_sections
            .iter()
            .map(|&(tail_end, rings)| {
                let length = rings.last().map_or(0.0, |&(at, ..)| at);
                let (low, high) = rings.iter().fold(
                    (Vector3::repeat(f32::MAX), Vector3::repeat(f32::MIN)),
                    |(low, high), &(_, radius, offset, stretch)| {
                        let middle = Vector3::new(offset.0, -offset.1, 0.0);
                        let reach = Vector3::new(radius * stretch.0, radius * stretch.1, 0.0);
                        (low.inf(&(middle - reach)), high.sup(&(middle + reach)))
                    },
                );
                let half = (high - low) / 2.0;
                (
                    Vector3::new(half.x, half.y, length / 2.0),
                    tail_end + (high + low) / 2.0 - Vector3::z() * (length / 2.0),
                )
            })
            .collect();
        let section_boxes: Vec<ColliderBuilder> = fuselage_boxes
            .iter()
            .map(|(half, middle)| ColliderBuilder::cuboid(half.x, half.y, half.z).translation(*middle))
            .collect();
        // What a missile's fuze goes off against: the fuselage's boxes and each surface as a thin slab
        let mut hit_shapes: Vec<FuzeCollider> = fuselage_boxes
            .iter()
            .map(|(half, middle)| FuzeCollider::Cuboid { half_extents: *half, position: *middle })
            .collect();
        for surface in &surfaces {
            let corners = surface.body.planform.corners().map(|corner| surface.on_aircraft(corner));
            let normal = (corners[1] - corners[0])
                .cross(&(corners[3] - corners[0]))
                .try_normalize(1e-6)
                .unwrap_or_else(Vector3::y);
            let points = corners
                .iter()
                .flat_map(|corner| [corner + normal * 0.06, corner - normal * 0.06])
                .collect();
            hit_shapes.push(FuzeCollider::hull(points));
        }
        /*
            What it can take (see aircraft::damage): the surfaces' hit points are theirs above; the fuselage's
            boxes are where a round hits it, the F110 sits in the bay from behind the cockpit to the nozzle.
        */
        let damage = Damage::new(
            160.0,
            70.0,
            fuselage_boxes.clone(),
            Bay { from: Vector3::new(0.0, 0.08, -1.2), to: Vector3::new(0.0, 0.08, 3.4), radius: 0.6 },
        );
        // Taken with the tanks full and kept as the fuel goes: most of it sits near the center of mass
        let inertia = compute_principal_inertia(full_mass, center_of_mass, &section_boxes);

        // Speedbrakes: a clamshell each side of the nozzle, between it and the stabilators; the upper
        // petal opens up, the lower one down, 60 deg in about two seconds. ~1.4 m² between the four.
        // The model has no meshes for them yet, so they're only seen in the gizmos.
        let petal = |side: f32, up: bool| Panel {
            hinge: Vector3::new(side * 0.72, 0.0, 2.75),
            // Turning about -x lifts the trailing edge, about +x lowers it
            axis: if up { -Vector3::x_axis() } else { Vector3::x_axis() },
            chord: Vector3::new(0.0, 0.0, 0.85),
            width: 0.4,
            mesh: None,
        };
        let speedbrake = Speedbrake::new(
            vec![
                petal(-1.0, true),
                petal(-1.0, false),
                petal(1.0, true),
                petal(1.0, false),
            ],
            60.0,
            30.0,
        );

        let airframe = Airframe {
            landing_gear: LandingGear::new(GearLever::Down),
            surfaces,
            mass: Mass {
                empty: empty_mass,
                center_of_mass,
                inertia,
            },
            fuselage: Fuselage {
                colliders,
                // Drag of what the wings don't count: the whole jet's ~0.014 × 27.87 m² on top of the wings'
                aero: FuselageAero::from_rings(&body_sections, 0.4),
            },
            speedbrake,
            aero: vec![],
            surface_colliders: vec![],
        };

        /*
            The nine stations, numbered like the real jet's: 1 the left wingtip, 9 the right. `position` is where
            a store attaches (its own `hang` below it); stores point along the nose. What each one takes:
            - 1, 9 wingtips and 2, 8 outer: air-to-air missiles only;
            - 3, 7 middle: air-to-air missiles and the Mk-80 bombs;
            - 4, 6 inner ("wet"): the 370 gallon tanks and the Mk-80 bombs;
            - 5 centerline: the 300 gallon tank and pods.
            Placed off the wing's shape; check them with F5 and nudge them to the model.
        */
        let air_to_air = || Mount::tag("air-to-air");
        let mk80 = || Mount::tag("mk-80");
        let loadout = Loadout::new(vec![
            Hardpoint::new("1 Left wingtip", Vector3::new(-4.55, 0.25, -0.6)).accepting(vec![air_to_air()]),
            Hardpoint::new("2 Left outer", Vector3::new(-3.6, 0.05, -1.0)).accepting(vec![air_to_air()]),
            Hardpoint::new("3 Left middle", Vector3::new(-2.7, -0.05, -1.3)).accepting(vec![air_to_air(), mk80()]),
            Hardpoint::new("4 Left inner", Vector3::new(-1.8, -0.1, -1.7)).accepting(vec![Mount::tag("370-gal"), mk80()]),
            Hardpoint::new("5 Centerline", Vector3::new(0.0, -0.85, -1.5))
                .accepting(vec![Mount::tag("300-gal"), Mount::Category(StoreCategory::Pod)]),
            Hardpoint::new("6 Right inner", Vector3::new(1.8, -0.1, -1.7)).accepting(vec![Mount::tag("370-gal"), mk80()]),
            Hardpoint::new("7 Right middle", Vector3::new(2.7, -0.05, -1.3)).accepting(vec![air_to_air(), mk80()]),
            Hardpoint::new("8 Right outer", Vector3::new(3.6, 0.05, -1.0)).accepting(vec![air_to_air()]),
            Hardpoint::new("9 Right wingtip", Vector3::new(4.55, 0.25, -0.6)).accepting(vec![air_to_air()]),
        ]);
        let armament = Armament::none()
            .with_gun(Gun::new("M61A1", Vector3::new(-0.9, 0.55, -5.2), 511, 100.0, 0.26))
            .with_countermeasures(Countermeasures::new(
                60,
                60,
                0.2,
                vec![
                    Dispenser::new(Vector3::new(-0.6, -0.5, 4.5), Vector3::new(-0.4, -1.0, 0.2), 25.0),
                    Dispenser::new(Vector3::new(0.6, -0.5, 4.5), Vector3::new(0.4, -1.0, 0.2), 25.0),
                ],
            ));

        // Cameras
        let cameras = Cameras {
            first_person: vec![CameraView {
                // The eye high enough that the HUD's glass crest is ~3.5 deg over the nose: the gun cross sits
                // high on it, as on the F-16 (was 0.97)
                offset: Vector3::new(0.0, 0.99, -6.375),
                look_at: Vector3::new(0.0, 1.02, -20.0), // just over the nose
                fov: 70.0,
            }],
            third_person: vec![CameraView {
                offset: Vector3::new(0.0, 3.85, 23.77),
                look_at: center_of_mass,
                fov: 45.0,
            }],
            cinematic: vec![
                // Low under the nose, off to the left, looking back up at the intake
                CameraView {
                    offset: Vector3::new(-2.5, -1.2, -12.0),
                    look_at: Vector3::new(0.0, -0.3, -6.0), // the intake
                    fov: 50.0,
                },
                // Just past the right wingtip, looking in at the canopy
                CameraView {
                    offset: Vector3::new(5.5, 0.6, -0.5),
                    look_at: Vector3::new(0.0, 0.97, -6.485), // the pilot's seat
                    fov: 55.0,
                },
                // Above and behind the tail, looking forward along the spine
                CameraView {
                    offset: Vector3::new(0.0, 4.0, 6.0),
                    look_at: Vector3::new(0.0, 0.5, -6.0), // down the spine to the canopy
                    fov: 50.0,
                },
                // Far out ahead and to the right, a flyby
                CameraView {
                    offset: Vector3::new(14.0, 5.0, -30.0),
                    look_at: center_of_mass,
                    fov: 35.0,
                },
            ],
        };

        Aircraft {
            player: true,
            hurt: Vec::new(),
            last_weapon: None,
            downed: false,
            airframe,
            // The first HUD system draws it; the new display system's definition (assets/planes/f16/hud.ron) rides along
            avionics: Avionics::new(Hud::f16(), Hmd::f16()).with_displays("f16", "planes/f16/model/f16.glb", 14.0),
            powerplant: Powerplant::new(engines).with_fuel(fuel),
            armament,
            loadout: Some(loadout),
            hit_shapes,
            flight_controls: FlightControls::new(
                0.0,
                // 9 g pulling, -3 pushing, 25 deg angle of attack, 300 deg/s roll
                ControlSystem::FlyByWire(FlyByWire::new((-3.0, 9.0), 25.0, 300f32.to_radians())),
            ),
            cameras,
            sensors: Sensors::default(),
            radar: AircraftRadar::load("f16").map_err(|error| eprintln!("{error}")).ok(),
            damage,
            vapor: Vapor::default(),
            water: Default::default(),
            debug: false,
            chocks_placed: false,
            defense: crate::prefabs::plane::ai::defense::AiDefense::default(),
            model: "planes/f16/model/f16.glb",
            model_scale: 14.0,
            handling: Handling::FIGHTER,
            autopilot: None,
            start_speed: None,
            debris_spawned: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_throttle_holds_military_power_then_lights_the_afterburner() {
        let jet = Aircraft::f16();
        let map = &jet.powerplant.engines()[0].thrust_map;
        for lever in [0.725, 0.73, 0.735, 0.78] {
            assert!(!map.stage(lever).afterburner && map.thrust(lever) == 0.59, "{lever}");
        }
        for lever in [0.826, 0.83, 0.9] {
            assert!(map.stage(lever).afterburner, "{lever}");
        }
        assert!((map.thrust(0.0) - 0.03).abs() < 1e-6 && (map.thrust(1.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn its_hud_glass_is_the_models_mesh_not_the_measured_corners() {
        let jet = Aircraft::f16();
        let glass = &jet.avionics.hud.optics.glass;
        assert_ne!(glass, &Hud::f16().optics.glass, "the model's Glass node should have replaced the preset's");
        assert!(glass.len() >= 4 && glass.iter().all(|corner| (corner.z + 6.86).abs() < 0.1), "{glass:?}");
    }

    #[test]
    fn its_displays_file_loads_and_has_the_modes_the_hud_draws() {
        let jet = Aircraft::f16();
        let displays = jet.avionics.displays.expect("assets/planes/f16/hud.ron should load");
        for mode in ["nav", "aam", "dogfight", "ccip", "strafe"] {
            assert!(displays.resolve("hud", mode, &Default::default()).is_some(), "{mode}");
        }
    }
}
