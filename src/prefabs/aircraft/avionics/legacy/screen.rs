/*
    What a screen HUD (the MQ-9's) does as the camera looks around: the flight path marker and the nose cross are
    where they are in the world, gone when that's out of the picture; the ladder is centered on the marker, as on
    the glass; the bearing is where the camera looks; and its sizes stay the same with the zoom.
*/

#![cfg(test)]

use std::f32::consts::FRAC_PI_2;

use nalgebra::{UnitQuaternion, Vector3};

use super::hud::{Hud, ScreenView, Symbology};
use crate::prefabs::aircraft::sensors::sensors::Sensors;

// Level, nose to the north, the flight path 10 degrees to the right of it (a crosswind's crab)
fn crabbing() -> Sensors {
    let mut sensors = Sensors::default();
    let path = UnitQuaternion::from_axis_angle(&Vector3::y_axis(), -10f32.to_radians()) * -Vector3::z() * 100.0;
    sensors.velocity = path;
    sensors.heading = 0.0;
    sensors.calibrated_airspeed = 100.0;
    sensors
}

fn seen(sensors: &Sensors, camera: UnitQuaternion<f32>, fovy: f32) -> Symbology {
    Hud::screen().screen_symbology(sensors, ScreenView { fovy, aspect: 1.5, rotation: camera })
}

// The flight path marker's circle: the only round line of the screen picture
fn markers(picture: &Symbology) -> usize {
    picture.lines.iter().filter(|line| line.round).count()
}

#[test]
fn the_flight_path_marker_is_where_it_is_and_gone_when_out_of_the_picture() {
    let sensors = crabbing();
    let ahead = UnitQuaternion::identity();
    assert_eq!(markers(&seen(&sensors, ahead, 60.0)), 1, "10 degrees off the middle of a 60 degree view: in it");
    let aside = UnitQuaternion::from_axis_angle(&Vector3::y_axis(), FRAC_PI_2);
    assert_eq!(markers(&seen(&sensors, aside, 60.0)), 0, "looking away: not held at the edge");
    // Just off the edge: 10 degrees right of the nose, the camera 45 to the left, its half width ~ 22 degrees
    let left = UnitQuaternion::from_axis_angle(&Vector3::y_axis(), 45f32.to_radians());
    assert_eq!(markers(&seen(&sensors, left, 40.0)), 0);
}

#[test]
fn the_ladder_is_centered_on_the_marker_not_on_where_the_camera_looks() {
    let sensors = crabbing();
    let picture = seen(&sensors, UnitQuaternion::identity(), 60.0);
    // The horizon's two halves: the long flat lines at the height of the horizon
    let halves: Vec<_> = picture
        .lines
        .iter()
        .filter(|line| line.points.len() == 2 && line.points.iter().all(|point| point.y.abs() < 1e-3))
        .filter(|line| (line.points[0].x - line.points[1].x).abs() > 0.3)
        .collect();
    assert_eq!(halves.len(), 2, "{} horizon halves", halves.len());
    let gap_middle = halves
        .iter()
        .map(|line| line.points.iter().map(|point| point.x).fold(f32::MAX, |near, x| if x.abs() < near.abs() { x } else { near }))
        .sum::<f32>()
        / 2.0;
    // The marker's at tan(10 degrees); the middle of the gap in the horizon is there too, not at 0
    assert!((gap_middle - 10f32.to_radians().tan()).abs() < 0.01, "the horizon's gap is centered at {gap_middle}");
}

#[test]
fn the_bearing_is_where_the_camera_looks() {
    let sensors = crabbing(); // heading 0
    let east = UnitQuaternion::from_axis_angle(&Vector3::y_axis(), -FRAC_PI_2);
    let shows = |picture: &Symbology, text: &str| picture.texts.iter().any(|shown| shown.text == text);
    assert!(shows(&seen(&sensors, east, 60.0), "090"));
    assert!(shows(&seen(&sensors, UnitQuaternion::identity(), 60.0), "000"));
}
