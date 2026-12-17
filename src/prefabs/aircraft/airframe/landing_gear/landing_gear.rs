use nalgebra::{UnitQuaternion, Vector3};
use pankarta_software::gizmos::{GizmoColor, GizmoDrawer, Pose};
use pankarta_software::scene_manager::node::properties::Transform3D;
use pankarta_software::{physics::PhysicsWorld, scene_manager::node::properties::Model};
use rapier3d::prelude::RigidBody;

use crate::prefabs::aircraft::airframe::landing_gear::ground_surfaces::GroundSurface;
use crate::prefabs::aircraft::airframe::landing_gear::LegSpec;
use crate::prefabs::aircraft::flight_controls::controls::gear::GearLever;
use crate::prefabs::aircraft::flight_controls::flight_controls::Commands;

use super::gear_leg::{Contact, GearLeg};
use super::wheel::BREAKAWAY_SPEED;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GearState {
    Up,
    Extending,
    Down,
    Retracting,
}

const RAY_HEADROOM: f32 = 1.0;
const SIDE_STRETCH: f32 = 0.05; // sideways bend at which the tyre gives all its grip, meters
const RELAXATION_LENGTH: f32 = 1.0; // how far it rolls to straighten out, meters

/*
    Nose wheel steering (the F-16's): with NWS engaged the rudder pedals turn the nose wheel up to 32 degrees
    either way, through its own hydraulic actuator. Disengaged, the wheel castors: it's free to swivel and its
    trail swings it round to roll the way it's going, so it pushes nothing sideways and the jet turns only with
    differential braking. Off the ground it's centered, to fit in its well.
*/
const NWS_AUTHORITY: f32 = 32.0; // degrees
const NWS_RATE: f32 = 100.0; // degrees per second the actuator turns it (estimate)
const CASTER_RATE: f32 = 360.0; // degrees per second a free wheel swings round
const CASTER_LIMIT: f32 = 90.0; // degrees it swivels either way
const CASTER_SPEED: f32 = 0.3; // m/s: slower than this a free wheel stays where it points
pub const CHOCK_HEIGHT: f32 = 0.1; // m: a wheel chock's height against the tyre
const STOPPED_SPEED: f32 = 0.5; // m/s: slower than this at every wheel, the ground crew can chock it
// s with no wheel on the ground before the chocks are gone: a jet settling onto its struts at spawn (or its
// ground not ready on the first steps) keeps them, one spawned in the air or taking off doesn't
const CHOCKS_AIRBORNE: f32 = 1.0;

/*
    This allows me to define the .into so from gear lever we can get a landing state
    avoiding having the possibility of starting with the landing gear "extending or retracting"
*/
impl From<GearLever> for GearState {
    fn from(lever: GearLever) -> Self {
        match lever {
            GearLever::Up => GearState::Up,
            GearLever::Down => GearState::Down,
        }
    }
}

pub struct LandingGear {
    gear_state: GearState, // The real airframe actual state (up, ext, dwn, rtr)
    gear_lever: GearLever, // The landing gear lever inside the cockpit (the control)
    deployed: f32,
    transit_time: f32,
    legs: Vec<GearLeg>,
    steer_angle: f32,
    grounded: bool, // a leg's reach finds the ground: the lever locks, like a weight-on-wheels switch
    no_room: bool,  // retracted, with the ground too close for the legs to come out: they'd throw the jet up
    brakes: [f32; 2],            // asked of each main wheel's brake (left, right)
    nose_steering: Option<f32>,  // the pedals' share of the NWS authority while it's engaged; None, castoring
    chocks: bool,                // chocks against every wheel (the ground crew's)
    stopped: bool,               // every wheel on the ground and barely moving
    airborne: f32,               // seconds since a wheel last touched the ground
}

impl LandingGear {
    // Another jet's legs in place of the F-16's
    pub fn with_legs(state: GearLever, legs: Vec<LegSpec>) -> LandingGear {
        LandingGear { legs: legs.into_iter().map(GearLeg::new).collect(), ..LandingGear::new(state) }
    }

    // Up and stowed, at once
    pub fn stow(&mut self) {
        self.gear_lever = GearLever::Up;
        self.gear_state = GearState::Up;
        self.deployed = 0.0;
    }

    pub fn new(state: GearLever) -> LandingGear {
        let legs = vec![
            GearLeg::new(
                LegSpec::new("wheel-f", Vector3::new(0.0, 0.0, -5.2), 2.2)
                    .spring(203_000.0, 35_000.0)
                    .stroke(0.4)
                    .radius(0.218)
                    .steerable(),
            ),
            GearLeg::new(
                LegSpec::new("wheel-lb", Vector3::new(-1.4, 0.0, -1.2), 2.2)
                    .spring(287_000.0, 50_000.0)
                    .stroke(0.35)
                    .radius(0.357)
                    .braked()
                    .retracted(Transform3D {
                        position: Vector3::new(0.0, 0.0, -1.2),
                        rotation: UnitQuaternion::from_euler_angles(0.0, 0.0, 90f32.to_radians()),
                        ..Default::default()
                    }),
            ),
            GearLeg::new(
                LegSpec::new("wheel-rb", Vector3::new(1.4, 0.0, -1.2), 2.2)
                    .spring(287_000.0, 50_000.0)
                    .stroke(0.35)
                    .radius(0.357)
                    .braked()
                    .retracted(Transform3D {
                        position: Vector3::new(0.0, 0.0, -1.2),
                        rotation: UnitQuaternion::from_euler_angles(
                            0.0,
                            0.0,
                            (-90f32).to_radians(),
                        ),
                        ..Default::default()
                    }),
            ),
        ];

        LandingGear {
            gear_state: state.into(),
            gear_lever: state,
            // Starts where its lever is: fully down or fully up.
            deployed: match state {
                GearLever::Down => 1.0,
                GearLever::Up => 0.0,
            },
            transit_time: 5.0,
            legs: legs,
            steer_angle: 0.0,
            grounded: false,
            no_room: false,
            brakes: [0.0, 0.0],
            nose_steering: None,
            // Parked: a jet starts chocked, until the crew takes them out (dropped at once if it starts flying)
            chocks: true,
            stopped: false,
            airborne: 0.0,
        }
    }

    // What the cockpit asks of the wheels: the brakes and the nose wheel steering
    pub fn command(&mut self, commands: &Commands) {
        self.brakes = commands.brakes;
        self.nose_steering = commands.nose_steering;
    }

    /// The floating origin moved the world: the spots the stopped tyres are stuck to go with it. Left
    /// behind, each tyre reads as dragged kilometres off its spot, breaks free and kicks its chock out.
    pub fn shift(&mut self, shift: Vector3<f32>) {
        for anchor in self.legs.iter_mut().filter_map(|leg| leg.anchor.as_mut()) {
            *anchor += shift;
        }
    }

    pub fn chocked(&self) -> bool {
        self.chocks
    }

    // Every wheel's axle (in the jet's frame) and radius, if all of them are on the ground
    pub fn wheels_on_ground(&self) -> Option<Vec<(Vector3<f32>, f32)>> {
        self.legs
            .iter()
            .map(|leg| {
                leg.contact
                    .as_ref()
                    .map(|_| (leg.extended_position(), leg.spec.wheel.radius))
            })
            .collect()
    }

    // The ground crew puts chocks in only with the jet stopped on its wheels; taking them out works any time
    pub fn toggle_chocks(&mut self) {
        if self.chocks {
            self.chocks = false;
        } else if self.stopped {
            self.chocks = true;
        }
    }

    pub fn get_state(&self) -> GearState {
        self.gear_state
    }

    pub fn grounded(&self) -> bool {
        self.grounded
    }

    // The nose wheel steering engaged (the AR/NWS light)
    pub fn nws_engaged(&self) -> bool {
        self.nose_steering.is_some()
    }

    pub fn lever(&self) -> GearLever {
        self.gear_lever
    }

    pub fn up(&mut self) {
        // If the landing gear its already up dont do anything
        if self.gear_lever == GearLever::Up || self.grounded {
            return;
        }

        self.gear_lever = GearLever::Up;
        self.gear_state = GearState::Retracting;
    }

    pub fn down(&mut self) {
        if self.gear_lever == GearLever::Down || self.grounded || self.no_room {
            return;
        }

        self.gear_lever = GearLever::Down;
        self.gear_state = GearState::Extending;
    }

    pub fn toggle(&mut self) {
        match self.gear_lever {
            GearLever::Up => {
                // If the landing gear its already up, extend it
                self.gear_state = GearState::Extending;
                self.gear_lever = GearLever::Down
            }
            GearLever::Down => {
                // If the landing gear its already down, retract it
                self.gear_state = GearState::Retracting;
                self.gear_lever = GearLever::Up
            }
        }
    }

    pub fn step(&mut self, id: &str, physics: &mut PhysicsWorld, dt: f32) {
        self.move_gear(dt);

        self.find_contacts(id, physics);
        self.read_contacts();
        // Chocks only stay with a jet on its wheels: one spawned in the air never had any
        self.airborne = if self.grounded { 0.0 } else { self.airborne + dt };
        if self.airborne > CHOCKS_AIRBORNE {
            self.chocks = false;
        }

        if self.deployed <= 0.0 {
            self.stopped = false;
            self.chocks = false;
            return;
        }

        let Some(body) = physics.body_mut(id) else {
            return;
        };
        let rotation = *body.rotation();
        let up = rotation * Vector3::y();
        let contacts = self
            .legs
            .iter()
            .filter(|leg| leg.contact.is_some())
            .count()
            .max(1) as f32;
        let all_down = self.legs.iter().all(|leg| leg.contact.is_some());
        let mut fastest = 0.0_f32;
        let mut jumped = false;

        for leg in &mut self.legs {
            let Some(contact) = leg.contact.clone() else {
                leg.anchor = None;
                leg.side_stretch = 0.0;
                if leg.spec.wheel.steerable {
                    // Centered for the well, at the actuator's rate
                    let step = NWS_RATE.to_radians() * dt;
                    self.steer_angle -= self.steer_angle.clamp(-step, step);
                }
                continue;
            };
            // A half-extended strut can't hold the full weight
            let load = contact.load * self.deployed;
            let mount = body.translation() + rotation * leg.spec.mount;
            body.add_force_at_point(up * load, mount.into(), true);

            let velocity = body.velocity_at_point(&contact.point.into());
            fastest = fastest.max(velocity.norm());
            if leg.spec.wheel.steerable {
                self.steer_angle = steer(self.steer_angle, self.nose_steering, &rotation, velocity, dt);
            }
            let Some(heading) = leg.spec.wheel.heading(&rotation, self.steer_angle) else {
                continue;
            };
            // Each main wheel's own brake: left of the centerline the left pedal's
            let brake = match leg.spec.mount.x {
                x if x < 0.0 => self.brakes[0],
                x if x > 0.0 => self.brakes[1],
                _ => self.brakes[0].max(self.brakes[1]),
            };
            let chock = if self.chocks {
                leg.spec.wheel.chock_hold(CHOCK_HEIGHT)
            } else {
                0.0
            };
            // Chocked, the tyre is held where it stands
            if self.chocks && leg.anchor.is_none() {
                leg.anchor = Some(contact.point);
                leg.broke_free = false;
            }

            // The tyres sit far below the center of mass, so full grip would rock the jet past
            // straight every step: they grip only as hard as stops the slide within one step
            let side = Vector3::y().cross(&heading);
            let side_limit = effective_mass(body, contact.point, side) * velocity.dot(&side).abs()
                / dt
                / contacts;

            let surface = &GroundSurface::RUNWAY;
            let hold = leg
                .anchor
                .map(|anchor| (contact.point - anchor).dot(&heading));
            let tyre = leg
                .spec
                .wheel
                .tyre_force(velocity, heading, load, brake, surface, side_limit, hold, chock);

            // The rubber bends as the tyre is pushed sideways and straightens as it rolls on, so a
            // steady push (a crosswind on the fin) is held straight away instead of creeping
            let side_speed = velocity.dot(&side);
            let rolled = velocity.dot(&heading).abs() * dt;
            leg.side_stretch =
                leg.side_stretch * (-rolled / RELAXATION_LENGTH).exp() + side_speed * dt;
            leg.side_stretch = leg.side_stretch.clamp(-SIDE_STRETCH, SIDE_STRETCH);
            let grip = surface.lateral_friction * load;
            let lateral =
                (tyre.dot(&side) - leg.side_stretch / SIDE_STRETCH * grip).clamp(-grip, grip);
            let tyre = tyre + side * (lateral - tyre.dot(&side));
            body.add_force_at_point(tyre, contact.point.into(), true);

            // Pushed harder than it holds, it breaks free; slow enough again, it sticks where it is
            // Chocked, it only goes by rolling over the chock, and then the chocks are behind it
            let speed = velocity.dot(&heading);
            if hold.is_some()
                && tyre.dot(&heading).abs() >= leg.spec.wheel.holding_limit(load, brake, surface, chock)
            {
                leg.anchor = None;
                leg.broke_free = true;
                jumped |= self.chocks;
            } else if self.chocks {
            } else if speed.abs() >= BREAKAWAY_SPEED {
                leg.anchor = None;
                leg.broke_free = false;
            } else if leg.anchor.is_none() && !leg.broke_free {
                leg.anchor = Some(contact.point);
            }
        }
        self.stopped = all_down && fastest < STOPPED_SPEED;

        if jumped {
            self.chocks = false;
        }
    }

    // What the ground under the legs means: standing on them, or, with them up in their wells, only whether there's
    // room for them to come out. Retracted they touch nothing, however low the jet flies
    fn read_contacts(&mut self) {
        let retracted = self.deployed <= 0.0;
        self.grounded = !retracted && self.legs.iter().any(|leg| leg.contact.is_some());
        self.no_room = retracted
            && self
                .legs
                .iter()
                .any(|leg| leg.contact.as_ref().is_some_and(|contact| contact.compression > leg.spec.stroke));
        if retracted {
            for leg in &mut self.legs {
                leg.contact = None;
                leg.anchor = None;
            }
        }
    }

    fn move_gear(&mut self, dt: f32) {
        let travel = dt / self.transit_time;
        match self.gear_state {
            GearState::Extending => {
                self.deployed = (self.deployed + travel).min(1.0);
                if self.deployed >= 1.0 {
                    self.gear_state = GearState::Down;
                }
            }
            GearState::Retracting => {
                self.deployed = (self.deployed - travel).max(0.0);
                if self.deployed <= 0.0 {
                    self.gear_state = GearState::Up;
                }
            }
            GearState::Up | GearState::Down => {}
        }
    }

    // Basically a "is touching ground" on the rays of the wheels
    pub fn find_contacts(&mut self, id: &str, physics: &PhysicsWorld) {
        let Some(body) = physics.body(id) else {
            return;
        };
        let down = body.rotation() * -Vector3::y();

        // Each ray starts a little above its mount, so a strut pushed past its stroke still finds the ground
        for leg in &mut self.legs {
            let origin = body.translation() + body.rotation() * leg.spec.mount;
            leg.contact = physics
                .cast_ray(origin - down * RAY_HEADROOM, down, leg.spec.length + RAY_HEADROOM, Some(id))
                .map(|hit| {
                    let compression = leg.spec.length - (hit.distance - RAY_HEADROOM);
                    // How fast the strut is actually closing: the mount's sink toward the ground (along its
                    // normal), stretched by how slanted the strut stands to it. Not the velocity along the
                    // strut: at speed with the nose up, the jet's forward motion has a share along the strut
                    // (V sin AoA, ~14 m/s at 127 m/s and 6°) that would read as the strut slamming shut
                    let sink = -body.velocity_at_point(&origin.into()).dot(&hit.normal);
                    let slant = down.dot(&-hit.normal).max(0.2);
                    let closing_speed = sink / slant;
                    Contact {
                        ground: hit.node,
                        point: hit.point,
                        compression,
                        closing_speed,
                        load: leg.suspension_force(compression, closing_speed),
                    }
                });
        }
    }

    pub fn place_wheels(&self, model: &mut Model, scale: f32) {
        for leg in &self.legs {
            let Some(mesh) = model.mesh_mut(&leg.spec.wheel.mesh) else {
                continue;
            };
            let pose = leg.pose(self.deployed, self.steer_angle);
            mesh.transform.position = pose.position / scale;
            mesh.transform.rotation = pose.rotation * mesh.original_transform().rotation;
        }
    }
}

impl LandingGear {
    // Each wheel's state at its axle: its brake, the chocks, and the nose wheel's steering
    pub fn debug(&self, g: &mut GizmoDrawer, pose: Pose) {
        let nws = match self.nose_steering {
            Some(_) => "NWS",
            None => "castor",
        };
        for leg in &self.legs {
            if leg.contact.is_none() {
                continue;
            }
            let axle = pose.point(leg.extended_position());
            let mut label = vec![];
            if self.chocks {
                label.push("chocked".to_string());
            }
            if leg.spec.wheel.braked {
                let brake = if leg.spec.mount.x < 0.0 { self.brakes[0] } else { self.brakes[1] };
                if brake > 0.0 {
                    label.push(format!("brake {:.0}%", brake * 100.0));
                }
            }
            if leg.spec.wheel.steerable {
                label.push(format!("{nws} {:+.0}°", self.steer_angle.to_degrees()));
            }
            let color = if self.chocks { GizmoColor::RED } else { GizmoColor::YELLOW };
            g.cross(axle, 0.3).color(color).on_top().label(label.join("  "));
        }
    }
}

// Where the nose wheel turns this step: after the pedals through NWS, or castoring after where it rolls
fn steer(
    angle: f32,
    nose_steering: Option<f32>,
    rotation: &UnitQuaternion<f32>,
    velocity: Vector3<f32>,
    dt: f32,
) -> f32 {
    let (target, rate) = match nose_steering {
        Some(pedals) => (pedals.clamp(-1.0, 1.0) * NWS_AUTHORITY.to_radians(), NWS_RATE),
        None => {
            // The way it rolls, in the jet's frame (+ to the right of the nose); rolling back, the trail swings
            // it round the other way
            let local = rotation.inverse() * velocity;
            let (right, ahead) = (local.x, -local.z);
            if right.hypot(ahead) < CASTER_SPEED {
                return angle;
            }
            let rolling = if ahead >= 0.0 { right.atan2(ahead) } else { (-right).atan2(-ahead) };
            let limit = CASTER_LIMIT.to_radians();
            (rolling.clamp(-limit, limit), CASTER_RATE)
        }
    };
    let step = rate.to_radians() * dt;
    angle + (target - angle).clamp(-step, step)
}

// How much mass a push along `direction` at `point` moves: the whole body's, less what it turns instead
fn effective_mass(body: &RigidBody, point: Vector3<f32>, direction: Vector3<f32>) -> f32 {
    let props = body.mass_properties();
    let arm = (point - props.world_com.coords).cross(&direction);
    let turning = props.effective_world_inv_inertia_sqrt * arm;
    let inverse =
        direction.dot(&props.effective_inv_mass.component_mul(&direction)) + turning.norm_squared();
    if inverse > 0.0 {
        1.0 / inverse
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The ground this far under the jet's origin
    fn over_ground(gear: &mut LandingGear, height: f32) {
        for leg in &mut gear.legs {
            let compression = leg.spec.length - height;
            leg.contact = (compression >= 0.0).then(|| Contact {
                ground: Default::default(),
                point: Vector3::zeros(),
                compression,
                closing_speed: 0.0,
                load: 0.0,
            });
        }
        gear.read_contacts();
    }

    #[test]
    fn retracted_it_never_stands_on_the_ground_and_comes_down_if_it_fits() {
        let mut gear = LandingGear::new(GearLever::Up);
        over_ground(&mut gear, 2.0);
        assert!(!gear.grounded() && gear.wheels_on_ground().is_none());
        gear.down();
        assert!(gear.lever() == GearLever::Down, "low, but there's room");

        let mut gear = LandingGear::new(GearLever::Up);
        over_ground(&mut gear, 0.9);
        assert!(!gear.grounded());
        gear.down();
        assert!(gear.lever() == GearLever::Up, "on its belly");
        over_ground(&mut gear, 10.0);
        gear.down();
        assert!(gear.lever() == GearLever::Down);
    }

    #[test]
    fn standing_on_it_it_stays_down() {
        let mut gear = LandingGear::new(GearLever::Down);
        over_ground(&mut gear, 2.08);
        assert!(gear.grounded());
        gear.up();
        assert!(gear.lever() == GearLever::Down);
        over_ground(&mut gear, 10.0);
        assert!(!gear.grounded());
        gear.up();
        assert!(gear.lever() == GearLever::Up);
    }
}
