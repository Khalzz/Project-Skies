//! Whole flights without the game: the aircraft's own airframe, engines,
//! fly-by-wire and autopilot on a physics body, no wind or ground.

use nalgebra::{Isometry3, UnitQuaternion, Vector3};
use rapier3d::prelude::*;

use crate::prefabs::aircraft::aircraft::Aircraft;
use crate::prefabs::aircraft::autopilot::autopilot::{Autopilot, Envelope, Speed};
use crate::prefabs::aircraft::powerplant::EngineRole;
use crate::prefabs::world::atmosphere::Atmosphere;
use crate::prefabs::plane::ai::pilot_skill::Difficulty;

const STEP: f32 = 1.0 / 120.0;

/// Flies `jet` round `route` for `seconds`, and checks it keeps to its height
/// and speed and gets round.
fn flies(jet: Aircraft, route: &[(f32, f32, f32)], cruise: f32, seconds: f32) {
    let point = |(x, y, z): (f32, f32, f32)| Vector3::new(x, y, z);
    let (start, first) = (point(route[route.len() - 1]), point(route[0]));
    let rotation = UnitQuaternion::face_towards(&(start - first), &Vector3::y());
    let mut jet = jet.airborne(cruise);
    let mut autopilot = Autopilot::new(route, Speed::Hold(cruise), Difficulty::Medium, true);

    let mut bodies = RigidBodySet::new();
    let handle = bodies.insert(
        RigidBodyBuilder::dynamic()
            .position(Isometry3::from_parts(start.into(), rotation))
            .linvel(rotation * Vector3::new(0.0, 0.0, -cruise))
            .additional_mass_properties(jet.mass_properties(None))
            .angular_damping(2.0),
    );
    let (mut pipeline, mut islands, mut broad, mut narrow) =
        (PhysicsPipeline::new(), IslandManager::new(), DefaultBroadPhase::new(), NarrowPhase::new());
    let (mut colliders, mut joints, mut multibodies, mut ccd) =
        (ColliderSet::new(), ImpulseJointSet::new(), MultibodyJointSet::new(), CCDSolver::new());
    let params = IntegrationParameters { dt: STEP, ..Default::default() };
    let gravity = vector![0.0, -9.81, 0.0];
    let atmosphere = Atmosphere::STANDARD;

    let mut reached = 0;
    let mut last = autopilot.next_point();
    let mut worst_height = 0.0_f32;
    for step in 0..(seconds / STEP) as usize {
        pipeline.step(
            &gravity, &params, &mut islands, &mut broad, &mut narrow, &mut bodies, &mut colliders, &mut joints,
            &mut multibodies, &mut ccd, None, &(), &(),
        );
        let body = &mut bodies[handle];
        body.reset_forces(false);
        body.reset_torques(false);
        jet.sensors.measure(body, &atmosphere, false, STEP);

        let (g_limits, roll_rate) = jet.flight_controls.limits();
        let envelope = Envelope { g_limits, roll_rate, military: jet.military_lever(), handling: jet.handling };
        let position = *body.translation();
        autopilot.fly(jet.flight_controls.cockpit_mut(), &jet.sensors, position, envelope, STEP);
        let commands = jet.flight_controls.commands(&jet.sensors, STEP);
        jet.airframe.command(&commands, STEP);
        jet.powerplant.set_lever(EngineRole::Main, commands.throttle);
        jet.airframe.apply_aero(body, &atmosphere, false);
        jet.powerplant.spool(STEP);
        jet.powerplant.apply_thrust(body);

        if autopilot.next_point() != last {
            last = autopilot.next_point();
            reached += 1;
        }
        worst_height = worst_height.max((position.y - route[0].1).abs());
        if step % (10.0 / STEP) as usize == 0 {
            println!(
                "t {:>4.0}s  alt {:>5.0}  speed {:>4.0}  bank {:>4.0}  pitch {:>4.0}  aoa {:>5.1}  g {:>4.1}  lever {:.2}  next {:?}",
                step as f32 * STEP,
                position.y,
                jet.sensors.airspeed,
                jet.sensors.bank,
                jet.sensors.pitch,
                jet.sensors.alpha,
                jet.sensors.load_factor,
                commands.throttle,
                last,
            );
        }
        assert!((position.y - route[0].1).abs() < 400.0, "height {} at {}s", position.y, step as f32 * STEP);
    }
    let speed = bodies[handle].linvel().norm();
    println!("points reached {reached}, worst height error {worst_height:.0} m, speed {speed:.0}");
    assert!(reached >= route.len(), "only {reached} points reached");
    assert!((speed - cruise).abs() < cruise * 0.25, "speed {speed}");
}

const BOX: [(f32, f32, f32); 4] =
    [(3000.0, 1500.0, 0.0), (0.0, 1500.0, 3000.0), (-3000.0, 1500.0, 0.0), (0.0, 1500.0, -3000.0)];

#[test]
fn the_mq9_flies_its_route() {
    flies(Aircraft::mq9(), &BOX, 90.0, 300.0);
}

#[test]
fn the_f16_flies_its_route() {
    let wide = BOX.map(|(x, y, z)| (x * 2.5, y, z * 2.5));
    flies(Aircraft::f16(), &wide, 220.0, 300.0);
}
