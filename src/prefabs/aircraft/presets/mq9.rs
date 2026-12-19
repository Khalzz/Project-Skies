/*
    The MQ-9 Reaper drone, carried over from the old plane (assets/planes/mq-9/data.ron). That one was in the old
    frame (+Z nose, +X left), so every position here is turned round: nose -Z, +X right. No weapons, gun or
    countermeasures, as before, and no fuel to run out of: it weighs 2 223 kg throughout.
*/

use std::f32::consts::FRAC_PI_2;

use nalgebra::UnitVector3;
use pankarta_software::physics::compute_principal_inertia;
use pankarta_software::prelude::*;

use crate::prefabs::aircraft::aircraft::Aircraft;
use crate::prefabs::aircraft::airframe::airframe::Mass;
use crate::prefabs::aircraft::airframe::fuselage::{Fuselage, FuselageAero};
use crate::prefabs::aircraft::airframe::landing_gear::{LandingGear, LegSpec};
use crate::prefabs::aircraft::airframe::speedbrake::Speedbrake;
use crate::prefabs::aircraft::airframe::wings::airfoil::Airfoil;
use crate::prefabs::aircraft::airframe::wings::body::{Hinge, Mix, Motion, Planform, Sections, SurfaceBody};
use crate::prefabs::aircraft::airframe::wings::surface::Surface;
use crate::prefabs::aircraft::airframe::Airframe;
use crate::prefabs::aircraft::armament::Armament;
use crate::prefabs::aircraft::autopilot::autopilot::Handling;
use crate::prefabs::aircraft::avionics::avionics::Avionics;
use crate::prefabs::aircraft::avionics::hmd::Hmd;
use crate::prefabs::aircraft::avionics::hud::Hud;
use crate::prefabs::aircraft::damage::{Bay, Damage};
use crate::prefabs::aircraft::flight_controls::control_system::ControlSystem;
use crate::prefabs::aircraft::flight_controls::controls::gear::GearLever;
use crate::prefabs::aircraft::flight_controls::fbw::FlyByWire;
use crate::prefabs::aircraft::flight_controls::flight_controls::FlightControls;
use crate::prefabs::aircraft::powerplant::powerplant::Powerplant;
use crate::prefabs::aircraft::powerplant::{Engine, EngineRole, Spool, ThrustMap, ThrustStage};
use crate::prefabs::aircraft::sensors::sensors::Sensors;
use crate::prefabs::aircraft::vapor::Vapor;
use crate::prefabs::camera::camera_view::{CameraView, Cameras};
use crate::prefabs::projectile::missile::fuze::FuzeCollider;

const MASS: f32 = 2223.0;
const WING_SPAN: f32 = 9.6; // each side

impl Aircraft {
    pub fn mq9() -> Aircraft {
        // Honeywell TPE331-10 turboprop, ~900 shp on a pusher propeller: 600 N at flight idle, 9 kN full power,
        // no afterburner. A turboprop's core runs at governed speed, so it answers in about a second
        let thrust = ThrustMap::new(vec![ThrustStage {
            lever: (0.0, 1.0),
            thrust: (600.0 / 9000.0, 1.0),
            afterburner: false,
        }]);
        let engines = vec![Engine::new(EngineRole::Main, Vector3::new(0.0, 0.029, 4.2), 9000.0, thrust, None)
            .spool_rates(Spool { up: 8400.0, afterburner: 8400.0, down: 12_000.0 })];

        let wing_body = Airfoil::new("assets/planes/mq-9/aero/mq9-wing-body.ron".to_string());
        let tail = Airfoil::new("assets/planes/mq-9/aero/mq9-elevators.ron".to_string());

        // Long straight wings with a flaperon from 35% to 97% of the span, a quarter of the chord deep
        let wing_planform = Planform { root_chord: 1.8, tip_chord: 0.7, span: WING_SPAN, sweep: 4.0 };
        let sweep = wing_planform.sweep.to_radians().tan();
        // (along the span, its leading edge back from the root's, its chord)
        let aileron_at = |share: f32| {
            let along = WING_SPAN * share;
            let chord = wing_planform.chord_at(along);
            (along, along * sweep + chord * 0.75, chord * 0.25)
        };
        let ((from, from_back, from_chord), (to, to_back, to_chord)) = (aileron_at(0.35), aileron_at(0.97));
        let aileron = Sections::new(
            (from, from_back),
            Planform {
                root_chord: from_chord,
                tip_chord: to_chord,
                span: to - from,
                sweep: ((to_back - from_back) / (to - from)).atan().to_degrees(),
            },
            Motion::Pivoting {
                hinge: Hinge::new(None, (21.5, 21.5), Mix { roll: 1.0, ..Default::default() }),
            },
        );
        // The lift acts where the old one had it (80% out, half way back), behind the centre of mass
        let lift_point = {
            let along = WING_SPAN * 0.8;
            (along, along * sweep + wing_planform.chord_at(along) * 0.5)
        };
        let wing = |label: &str, side: UnitVector3<f32>| {
            Surface::new(
                label,
                60.0,
                SurfaceBody::new(wing_planform, Motion::Fixed { sections: vec![] }).with_section(aileron.clone()),
                Vector3::new(0.0, 0.0, -1.7),
                side,
                wing_body.clone(),
            )
            .with_3d_table()
            .with_lift_point(lift_point)
            .with_thickness(0.14)
        };

        // The V tail: two all-moving surfaces, set 1.26 degrees nose down
        let ruddervator = |label: &str, side: f32| {
            Surface::new(
                label,
                30.0,
                SurfaceBody::new(
                    Planform { root_chord: 1.9, tip_chord: 0.7, span: 2.9, sweep: 20.0 },
                    Motion::Pivoting {
                        hinge: Hinge::new(None, (25.0, 25.0), Mix { pitch: -1.0, ..Default::default() }),
                    },
                ),
                Vector3::new(0.0, 0.2, 1.5),
                UnitVector3::new_normalize(Vector3::new(side, 0.5, 0.0)),
                tail.clone(),
            )
            .with_3d_table()
            .with_incidence(-1.26)
        };

        // The fin under the tail, all of it the rudder. Pointing down, it turns the other way for the same yaw
        let fin = Surface::new(
            "Ventral Fin",
            25.0,
            SurfaceBody::new(
                Planform { root_chord: 1.2, tip_chord: 0.7, span: 1.3, sweep: 20.0 },
                Motion::Pivoting {
                    hinge: Hinge::new(None, (20.0, 20.0), Mix { yaw: -1.0, ..Default::default() }),
                },
            ),
            Vector3::new(0.0, 0.0, 1.7),
            -Vector3::y_axis(),
            tail.clone(),
        )
        .with_3d_table();

        let surfaces = vec![
            wing("Left Wing", -Vector3::x_axis()),
            wing("Right Wing", Vector3::x_axis()),
            ruddervator("Left Tail", -1.0),
            ruddervator("Right Tail", 1.0),
            fin,
        ];

        let center_of_mass = Vector3::new(0.0, 0.029, -1.5);

        // The fuselage: the old box, 9.4 m long, rounded off at the ends for the air
        let half = Vector3::new(0.469, 0.469, 4.681);
        let middle = Vector3::new(0.0, 0.129, -1.458);
        let round = ((0.0, 0.0), (1.0, 1.0));
        let rings = [
            (0.0, 0.2, round.0, round.1),
            (1.5, half.x, round.0, round.1),
            (7.5, half.x, round.0, round.1),
            (half.z * 2.0, 0.1, round.0, round.1),
        ];
        let body_sections: [(Vector3<f32>, &[(f32, f32, (f32, f32), (f32, f32))]); 1] =
            [(Vector3::new(middle.x, middle.y, middle.z + half.z), &rings)];
        let body_box = ColliderBuilder::cuboid(half.x, half.y, half.z).translation(middle);
        let colliders = Colliders::new().add(body_box.clone().friction(0.8).density(0.0));

        // The inertia from the same boxes as the old one: the fuselage, and the wings and tail as slabs
        let slab = |x: f32, z: f32, half_span: f32| {
            ColliderBuilder::cuboid(half_span, 0.1, 0.6).translation(Vector3::new(x, 0.0, z))
        };
        let inertia = compute_principal_inertia(
            MASS,
            center_of_mass,
            &[
                body_box,
                slab(-WING_SPAN / 2.0, -0.8, WING_SPAN / 2.0),
                slab(WING_SPAN / 2.0, -0.8, WING_SPAN / 2.0),
                slab(-1.3, 2.6, 1.3),
                slab(1.3, 2.6, 1.3),
            ],
        );

        let mut hit_shapes = vec![FuzeCollider::Cuboid { half_extents: half, position: middle }];
        for surface in &surfaces {
            let corners = surface.outline();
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
        let damage = Damage::new(
            80.0,
            40.0,
            vec![(half, middle)],
            Bay { from: Vector3::new(0.0, 0.1, 1.8), to: Vector3::new(0.0, 0.1, 3.0), radius: 0.4 },
        );

        /*
            The legs: the model's tyres bottom out 1.66 m under these mounts. Spring rates for 2.2 t settling about
            10 cm, the mains carrying most of it.
        */
        let leg = |mesh: &str, x: f32, z: f32| {
            LegSpec::new(mesh, Vector3::new(x, 0.029, z), 1.66)
                .stroke(0.3)
                .radius(0.2)
                .retracted(Transform3D {
                    position: Vector3::new(0.0, 0.0, z),
                    rotation: UnitQuaternion::from_axis_angle(&Vector3::x_axis(), FRAC_PI_2),
                    ..Default::default()
                })
        };
        let legs = vec![
            leg("wheel-f", 0.0, -4.13).spring(25_000.0, 4_000.0).steerable(),
            leg("wheel-lb", -1.573, -1.18).spring(80_000.0, 12_000.0).braked(),
            leg("wheel-rb", 1.573, -1.18).spring(80_000.0, 12_000.0).braked(),
        ];

        let airframe = Airframe {
            landing_gear: LandingGear::with_legs(GearLever::Down, legs),
            surfaces,
            mass: Mass { empty: MASS, center_of_mass, inertia },
            fuselage: Fuselage { colliders, aero: FuselageAero::from_rings(&body_sections, 0.1) },
            speedbrake: Speedbrake::none(),
            aero: vec![],
            surface_colliders: vec![],
        };

        // The old cockpit view is the camera in the nose
        let nose_camera = Vector3::new(0.0, 1.029, -6.485);
        let cameras = Cameras {
            first_person: vec![CameraView {
                offset: nose_camera,
                look_at: nose_camera - Vector3::z() * 13.0,
                fov: 70.0,
            }],
            third_person: vec![CameraView {
                offset: Vector3::new(0.0, 3.5, 19.0),
                look_at: center_of_mass,
                fov: 45.0,
            }],
            cinematic: vec![CameraView {
                offset: Vector3::new(11.0, 3.0, -14.0),
                look_at: center_of_mass,
                fov: 45.0,
            }],
        };

        Aircraft {
            player: true,
            hurt: Vec::new(),
            last_weapon: None,
            downed: false,
            airframe,
            // Seen through its nose camera: a screen's HUD
            avionics: Avionics::new(Hud::screen(), Hmd::f16()),
            powerplant: Powerplant::new(engines),
            armament: Armament::none(),
            loadout: None,
            hit_shapes,
            flight_controls: FlightControls::new(
                0.0,
                // 3 g pulling, -1 pushing, 14 deg angle of attack, 40 deg/s roll
                ControlSystem::FlyByWire(FlyByWire::new((-1.0, 3.0), 14.0, 40f32.to_radians())),
            ),
            cameras,
            sensors: Sensors::default(),
            radar: None,
            damage,
            vapor: Vapor::default(),
            water: Default::default(),
            debug: false,
            chocks_placed: false,
            defense: crate::prefabs::plane::ai::defense::AiDefense::default(),
            model: "planes/mq-9/model/mq-9-aircraft.glb",
            model_scale: 11.0,
            handling: Handling {
                max_aoa_deg: 12.0,
                max_bank_deg: 40.0,
                max_climb_deg: 10.0,
                flying_speed: 42.0,
                rotate_speed: 48.0,
                cruise_lever: 0.5,
            },
            autopilot: None,
            start_speed: None,
            debris_spawned: 0,
        }
    }
}
