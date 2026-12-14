/*
    The aircraft meeting the (flat) sea. Every corner of each of its colliders (a box's eight, a convex shape's own)
    is a contact point, and each one under the water gets:
    - buoyancy, pushing it up, by the water its share of the shape displaces;
    - drag, against its own motion through the water, by its share of the area facing that motion plus skin
      friction.
    Both act at the point, so a wingtip clipping the water gets yanked back right there and swings the whole jet
    round it, while a belly landing spreads over the bottom corners.

    The first point to touch the water is the impact (`Water::step` returns it): the aircraft crashes into the sea
    then and there, whatever touched. From then it floats for FLOAT_SECONDS, floods over SINK_SECONDS (its buoyancy
    fading to nothing) and goes under, and stops once it's SUNK_DEPTH down.
*/

use nalgebra::{Point3, UnitQuaternion, Vector3};
use pankarta_software::physics::PhysicsWorld;
use rapier3d::prelude::RigidBody;

const WATER_DENSITY: f32 = 1000.0;
const GRAVITY: f32 = 9.81;
const POINT_FULL_DEPTH: f32 = 1.0; // m: a point counts as fully in the water this deep, less shallower
const DRAG_COEFFICIENT: f32 = 1.0; // pressure drag on the area facing the flow (a flat plate ~1.2)
const SKIN_FRICTION_COEFFICIENT: f32 = 0.05; // on the wetted skin: what slows a belly skidding along the top
// The most a point's drag does in one step: stop 90% of its own motion through the water (uncapped, water's drag at
// crash speed would fling it backward in one step)
const DRAG_IMPULSE_CAP: f32 = 0.9;
// How much of its shapes' full displacement it floats on: the colliders are much fuller than a real airframe (mostly
// not sealed air), so at 1 it would bob like a cork
const BUOYANCY_SCALE: f32 = 0.35;
// While any point is in, it can't rise faster than this (m/s): enough to bob back up, never to skip out of it
const MAX_RISE_SPEED: f32 = 1.4;
const SUNK_DEPTH: f32 = 20.0; // m every point is down when it stops there
const FLOAT_SECONDS: f32 = 2.0; // s it floats after going in
const SINK_SECONDS: f32 = 6.0; // s it then takes to flood and go under

// Where and how hard it first hit the water
#[derive(Clone, Copy)]
pub struct WaterImpact {
    pub point: Vector3<f32>, // the first point in, in the world
    pub collider: usize,     // its collider, in the body's order
    pub speed: f32,          // m/s that point was moving
}

#[derive(Default)]
pub struct Water {
    pub impact: Option<WaterImpact>, // set the first time it touches, never cleared
    pub submerged_points: u32,       // under the water this step
    pub sunk: bool,                  // down at SUNK_DEPTH and stopped there
    since_impact: f32,
}

// One corner, in the world, with its share of its shape
struct ContactPoint {
    position: Vector3<f32>,
    collider: usize,
    half_extents: Vector3<f32>, // its shape's box, to find the area facing a flow
    rotation: UnitQuaternion<f32>,
    share: f32, // in eighths of the box: 1 for a box's corner
}

impl ContactPoint {
    fn facing_area(&self, direction: Vector3<f32>) -> f32 {
        let local = self.rotation.inverse() * direction;
        let h = self.half_extents;
        // A box's silhouette along unit `local` is 4(hy·hz|x| + hx·hz|y| + hx·hy|z|): an eighth of it
        0.5 * (h.y * h.z * local.x.abs() + h.x * h.z * local.y.abs() + h.x * h.y * local.z.abs()) * self.share
    }

    fn skin_area(&self) -> f32 {
        let h = self.half_extents;
        (h.x * h.y + h.y * h.z + h.x * h.z) * self.share
    }

    fn volume(&self) -> f32 {
        let h = self.half_extents;
        h.x * h.y * h.z * self.share
    }
}

impl Water {
    // How much it still floats: 1 until FLOAT_SECONDS after going in, then down to 0 over SINK_SECONDS
    pub fn buoyancy(&self) -> f32 {
        match self.impact {
            Some(_) => 1.0 - ((self.since_impact - FLOAT_SECONDS) / SINK_SECONDS).clamp(0.0, 1.0),
            None => 1.0,
        }
    }

    // One physics step of the sea on body `id`; the impact, the step it first touches
    pub fn step(&mut self, physics: &mut PhysicsWorld, id: &str, sea_level: f32, dt: f32) -> Option<WaterImpact> {
        self.submerged_points = 0;
        if self.sunk {
            return None;
        }
        let points = corners(physics, id);
        if points.is_empty() {
            return None;
        }
        // Nothing near the water: nothing to do
        if points.iter().all(|point| point.position.y > sea_level) {
            return None;
        }

        if self.impact.is_some() {
            self.since_impact += dt;
        }
        let buoyancy = self.buoyancy();
        let Some(body) = physics.body_mut(id) else { return None };
        let mut first = None;
        let mut all_sunk = true;
        for point in &points {
            let depth = sea_level - point.position.y;
            all_sunk &= depth > SUNK_DEPTH;
            if depth <= 0.0 {
                continue;
            }
            self.submerged_points += 1;
            let wet = (depth / POINT_FULL_DEPTH).min(1.0);
            let at = Point3::from(point.position);

            if self.impact.is_none() {
                let impact = WaterImpact {
                    point: point.position,
                    collider: point.collider,
                    speed: body.velocity_at_point(&at).norm(),
                };
                self.impact = Some(impact);
                first = Some(impact);
            }

            // Buoyancy: the weight of the water its share displaces
            let lift = WATER_DENSITY * GRAVITY * point.volume() * wet * buoyancy * BUOYANCY_SCALE;
            body.apply_impulse_at_point(Vector3::y() * lift * dt, at, true);

            // Drag against its motion through the water (after the impulses so far, so each point sees the others')
            let velocity = body.velocity_at_point(&at);
            let speed = velocity.norm();
            if speed > 1e-3 {
                let direction = velocity / speed;
                let area = DRAG_COEFFICIENT * point.facing_area(direction) + SKIN_FRICTION_COEFFICIENT * point.skin_area();
                let drag = 0.5 * WATER_DENSITY * area * speed * speed * wet;
                let most = DRAG_IMPULSE_CAP * speed * effective_mass(body, point.position, direction);
                body.apply_impulse_at_point(-direction * (drag * dt).min(most), at, true);
            }
        }

        // In the water it can't be thrown back up: grabbed, it stays in instead of skipping
        if self.submerged_points > 0 {
            let mut velocity = *body.linvel();
            if velocity.y > MAX_RISE_SPEED {
                velocity.y = MAX_RISE_SPEED;
                body.set_linvel(velocity, true);
            }
        }

        // All the way down: it stays there
        if all_sunk {
            body.set_linvel(Vector3::zeros(), false);
            body.set_angvel(Vector3::zeros(), false);
            body.set_gravity_scale(0.0, false);
            body.reset_forces(false);
            body.reset_torques(false);
            self.sunk = true;
        }
        first
    }
}

// Every corner of the body's colliders, in the world
fn corners(physics: &PhysicsWorld, id: &str) -> Vec<ContactPoint> {
    let Some(body) = physics.body(id) else { return vec![] };
    let body_pose = *body.position();
    let mut points = Vec::new();
    for (index, handle) in body.colliders().iter().enumerate() {
        let Some(collider) = physics.colliders.get(*handle) else { continue };
        if !collider.is_enabled() || collider.is_sensor() {
            continue;
        }
        let pose = match collider.position_wrt_parent() {
            Some(relative) => body_pose * relative,
            None => *collider.position(),
        };
        if let Some(cuboid) = collider.shape().as_cuboid() {
            let h = cuboid.half_extents;
            for corner in 0..8 {
                let local = Point3::new(
                    if corner & 1 == 0 { -h.x } else { h.x },
                    if corner & 2 == 0 { -h.y } else { h.y },
                    if corner & 4 == 0 { -h.z } else { h.z },
                );
                points.push(ContactPoint { position: (pose * local).coords, collider: index, half_extents: h, rotation: pose.rotation, share: 1.0 });
            }
        } else if let Some(hull) = collider.shape().as_convex_polyhedron() {
            // A convex shape (a wing following its planform): each of its corners, sharing the box around it
            let shape_corners = hull.points();
            let Some(first) = shape_corners.first() else { continue };
            let (low, high) = shape_corners
                .iter()
                .fold((first.coords, first.coords), |(low, high), point| (low.inf(&point.coords), high.sup(&point.coords)));
            let h = (high - low) * 0.5;
            let share = 8.0 / shape_corners.len() as f32;
            for corner in shape_corners {
                points.push(ContactPoint { position: (pose * corner).coords, collider: index, half_extents: h, rotation: pose.rotation, share });
            }
        }
    }
    points
}

// How much mass resists an impulse along unit `direction` at `point`: little at a wingtip (it just turns the jet),
// up to all of it at the centre of mass
fn effective_mass(body: &RigidBody, point: Vector3<f32>, direction: Vector3<f32>) -> f32 {
    let mass = body.mass();
    if mass <= 0.0 {
        return 0.0;
    }
    let props = body.mass_properties();
    let arm = point - props.world_com.coords;
    let angular = props.effective_world_inv_inertia_sqrt * arm.cross(&direction);
    1.0 / (1.0 / mass + angular.norm_squared())
}
