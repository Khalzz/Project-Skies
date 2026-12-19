/*
    What an aircraft can take, and what happens when it can't take any more.

    Its parts, each with hit points:
    - every surface (Surface::integrity): holed, it lifts less (Integrity::lift_share); at 0 it's lost: no lift at
      all. Nothing comes off the jet: it stays whole to look at, wrecked or not;
    - the fuselage: at 0 it breaks up - an explosion, and the jet's a burning wreck falling out of the sky, its
      engine dead and its controls jammed;
    - the engine, inside the fuselage: at 0 it fails (no more thrust) and burns, and the fire eats the fuselage
      (`FIRE_RATE`) until it gives too.

    What does the damage:
    - a gun round (`hit`): `ROUND_DAMAGE` to the part it struck - the fuselage if it's inside its boxes (and the
      engine too if it's in the engine bay), otherwise the surface nearest;
    - a warhead (`blast`): its damage to every part, less the farther it is, nothing at the lethal radius; the
      engine, inside, takes `ENGINE_SHIELDING` of it;
    - the ground (`strike`): the fuselage hitting it hard is a crash, a surface hitting it hard is lost;
    - the sea: going in is a crash.

    It keeps what happened as events, for the aircraft to show and act on (`take_events`) - the effects need the
    scene, the debris the model, and damage arrives from other nodes' behaviors (bullets, missiles).
*/

pub mod effects;

use nalgebra::Vector3;
use pankarta_software::physics::PhysicsWorld;
use rapier3d::dynamics::RigidBodyHandle;
use rand::Rng;

use crate::prefabs::aircraft::airframe::wings::surface::Surface;
use crate::prefabs::aircraft::flight_controls::flight_controls::Commands;
use crate::prefabs::projectile::missile::fuze::point_triangle_distance;

pub const ROUND_DAMAGE: f32 = 8.0; // a 20 mm high explosive round
const ENGINE_SHIELDING: f32 = 0.7; // of a blast the engine takes, the fuselage round it taking the rest
const FIRE_RATE: f32 = 4.0; // hp/s a burning engine takes off the fuselage
const SURFACE_REACH: f32 = 1.0; // m: a round this far off any surface (and outside the fuselage) is a near miss
const ON_SKIN: f32 = 0.05; // m: a round's hit point is on a collider's skin, so this close counts as inside

// Contact impulses (N·s in one physics step) that aren't the jet resting or sliding on the ground but hitting it
// - a 12 t jet sitting on it is ~1 000 a step
const FUSELAGE_STRIKE: f32 = 8_000.0;
const SURFACE_STRIKE: f32 = 2_500.0;
// Running into something that can be moved (a parked jet, a ground unit), by the closing speed (m/s): slower than
// BUMP it's a nudge, from CRASH on the fuselage hitting it is a crash; between, it's damaged
pub const BUMP_SPEED: f32 = 3.0;
const COLLISION_CRASH_SPEED: f32 = 12.0;
const COLLISION_DAMAGE: f32 = 8.0; // hp off the fuselage per m/s over BUMP_SPEED
// Going into the ground faster than this (m/s), the explosion's bigger; the wreck slides and tumbles on either way
pub const OBLITERATING_SPEED: f32 = 60.0;

// A shot-down jet's jammed controls: a rolling dive (the roll either way)
const JAMMED_PITCH: f32 = 0.15;
const JAMMED_ROLL: f32 = 0.45;

// A part's hit points
#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub hp: f32,
    pub max: f32,
}

impl Part {
    pub fn new(max: f32) -> Part {
        Part { hp: max, max }
    }

    pub fn fraction(&self) -> f32 {
        (self.hp / self.max.max(1e-6)).clamp(0.0, 1.0)
    }

    pub fn destroyed(&self) -> bool {
        self.hp <= 0.0
    }

    fn damage(&mut self, amount: f32) {
        self.hp = (self.hp - amount.max(0.0)).max(0.0);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fate {
    Flying,
    Destroyed, // broken up in the air: a wreck, falling
    Crashed { water: bool },
}

// What happened to it, for the aircraft to show
#[derive(Clone, Debug)]
pub enum Event {
    TornOff(usize), // a surface, by its number in the airframe
    EngineFire,
    Exploded,
    Crashed { at: Vector3<f32>, water: bool, speed: f32 }, // `at` in the world
}

// The engine bay: a capsule in the jet's frame
#[derive(Clone, Copy, Debug)]
pub struct Bay {
    pub from: Vector3<f32>,
    pub to: Vector3<f32>,
    pub radius: f32,
}

pub struct Damage {
    pub fuselage: Part,
    pub engine: Part,
    fuselage_boxes: Vec<(Vector3<f32>, Vector3<f32>)>, // half size, middle - in the jet's frame
    engine_bay: Bay,
    pub fate: Fate,
    torn: Vec<bool>, // each surface's tearing off already told
    torn_changed: bool, // a surface's been torn off since the mass was last worked out
    engine_burning: bool,
    events: Vec<Event>,
    pub last_hit_by: Option<String>,
    jammed_roll: f32,
}

impl Damage {
    pub fn new(fuselage_hp: f32, engine_hp: f32, fuselage_boxes: Vec<(Vector3<f32>, Vector3<f32>)>, engine_bay: Bay) -> Damage {
        let jammed_roll = if rand::thread_rng().gen_bool(0.5) { JAMMED_ROLL } else { -JAMMED_ROLL };
        Damage {
            fuselage: Part::new(fuselage_hp),
            engine: Part::new(engine_hp),
            fuselage_boxes,
            engine_bay,
            fate: Fate::Flying,
            torn: vec![],
            torn_changed: false,
            engine_burning: false,
            events: vec![],
            last_hit_by: None,
            jammed_roll,
        }
    }

    // Into the ground or the sea: a wreck lying there, nothing a radar tracks or a missile goes after (one broken
    // up in the air is still falling - still a hot, moving thing in the sky)
    pub fn down(&self) -> bool {
        matches!(self.fate, Fate::Crashed { .. })
    }

    // Broken up or crashed: nobody's flying it any more
    pub fn wrecked(&self) -> bool {
        self.fate != Fate::Flying
    }

    pub fn engine_burning(&self) -> bool {
        self.engine_burning
    }

    // A gun round's `amount` at `point` (in the jet's frame) - see the module doc
    pub fn hit(&mut self, surfaces: &mut [Surface], point: Vector3<f32>, amount: f32, by: &str) {
        self.last_hit_by = Some(by.to_owned());
        if self.fuselage_distance(point) <= ON_SKIN {
            self.fuselage.damage(amount);
            if self.bay_distance(point) <= ON_SKIN {
                self.engine.damage(amount);
            }
        } else {
            let nearest = surfaces
                .iter_mut()
                .filter(|surface| !surface.integrity.destroyed())
                .map(|surface| (surface_distance(surface, point), surface))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            match nearest {
                Some((distance, surface)) if distance <= SURFACE_REACH => surface.integrity.damage(amount),
                _ => self.fuselage.damage(amount),
            }
        }
        self.check(surfaces);
    }

    // A warhead going off at `center` (in the jet's frame) - see the module doc
    pub fn blast(&mut self, surfaces: &mut [Surface], center: Vector3<f32>, radius: f32, damage: f32, by: &str) {
        self.last_hit_by = Some(by.to_owned());
        let at = |distance: f32| damage * (1.0 - distance.max(0.0) / radius.max(1e-3)).clamp(0.0, 1.0);
        for surface in surfaces.iter_mut() {
            surface.integrity.damage(at(surface_distance(surface, center)));
        }
        self.fuselage.damage(at(self.fuselage_distance(center)));
        self.engine.damage(at(self.bay_distance(center)) * ENGINE_SHIELDING);
        self.check(surfaces);
    }

    // One physics step: a burning engine eats the fuselage
    pub fn step(&mut self, surfaces: &mut [Surface], dt: f32) {
        if self.engine_burning && self.fate == Fate::Flying {
            self.fuselage.damage(FIRE_RATE * dt);
            self.check(surfaces);
        }
    }

    /*
        Hard contacts with the ground this step (see `ground_contacts`): `fuselage_colliders` is how many of the
        body's colliders are the fuselage's, `surface_colliders` each surface's collider number.
    */
    pub fn strike(
        &mut self,
        surfaces: &mut [Surface],
        surface_colliders: &[Option<usize>],
        contacts: &[(usize, f32, Vector3<f32>)],
        speed: f32,
    ) {
        for &(collider, impulse, at) in contacts {
            match surface_colliders.iter().position(|index| *index == Some(collider)) {
                Some(surface) if impulse >= SURFACE_STRIKE => surfaces[surface].integrity.hp = 0.0,
                Some(_) => {}
                None if impulse >= FUSELAGE_STRIKE => self.crash(at, false, speed),
                None => {}
            }
        }
        self.check(surfaces);
    }

    /*
        Run into another unit at `closing` m/s, its `colliders` touching it at `at`: a surface that did is lost, the
        fuselage damaged or, fast enough, crashed. `speed`: the jet's own, for the crash.
    */
    pub fn collide(
        &mut self,
        surfaces: &mut [Surface],
        surface_colliders: &[Option<usize>],
        colliders: &[usize],
        closing: f32,
        at: Vector3<f32>,
        speed: f32,
        with: &str,
    ) {
        if closing < BUMP_SPEED {
            return;
        }
        self.last_hit_by = Some(with.to_owned());
        let mut fuselage = false;
        for &collider in colliders {
            match surface_colliders.iter().position(|index| *index == Some(collider)) {
                Some(surface) => surfaces[surface].integrity.hp = 0.0,
                None => fuselage = true,
            }
        }
        if fuselage {
            if closing >= COLLISION_CRASH_SPEED {
                self.crash(at, false, speed);
            } else {
                self.fuselage.damage((closing - BUMP_SPEED) * COLLISION_DAMAGE);
            }
        }
        self.check(surfaces);
    }

    // Into the ground or the sea at `at` (the world), `speed` m/s
    pub fn crash(&mut self, at: Vector3<f32>, water: bool, speed: f32) {
        if matches!(self.fate, Fate::Crashed { .. }) {
            return;
        }
        self.fate = Fate::Crashed { water };
        self.fuselage.hp = 0.0;
        self.events.push(Event::Crashed { at, water, speed });
    }

    // Into the sea at `at`: the crash, if it's still flying or falling; a wreck that crashed on land and slid or fell
    // into it is in the water now (its fire goes out)
    pub fn into_water(&mut self, at: Vector3<f32>, speed: f32) {
        match self.fate {
            Fate::Crashed { water: true } => {}
            Fate::Crashed { water: false } => self.fate = Fate::Crashed { water: true },
            _ => self.crash(at, true, speed),
        }
    }

    // What happened since it was last asked
    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    // Broken up: whatever the pilot does, a rolling dive with the throttle closed
    pub fn jam(&self, commands: &mut Commands) {
        if self.wrecked() {
            commands.pitch = JAMMED_PITCH;
            commands.roll = self.jammed_roll;
            commands.yaw = 0.0;
            commands.throttle = 0.0;
        }
    }

    // Whether a surface's been torn off since this was last asked - the body's mass has to be worked out again
    pub fn take_torn_changed(&mut self) -> bool {
        std::mem::take(&mut self.torn_changed)
    }

    // Each part that's just run out of hit points, told once
    fn check(&mut self, surfaces: &[Surface]) {
        self.torn.resize(surfaces.len(), false);
        for (index, surface) in surfaces.iter().enumerate() {
            if surface.integrity.destroyed() && !self.torn[index] {
                self.torn[index] = true;
                self.torn_changed = true;
                self.events.push(Event::TornOff(index));
            }
        }
        if self.engine.destroyed() && !self.engine_burning {
            self.engine_burning = true;
            self.events.push(Event::EngineFire);
        }
        if self.fuselage.destroyed() && self.fate == Fate::Flying {
            self.fate = Fate::Destroyed;
            self.events.push(Event::Exploded);
        }
    }

    // How far outside the fuselage's boxes (0 inside)
    fn fuselage_distance(&self, point: Vector3<f32>) -> f32 {
        self.fuselage_boxes
            .iter()
            .map(|(half, middle)| {
                let outside = ((point - middle).abs() - half).sup(&Vector3::zeros());
                outside.norm()
            })
            .fold(f32::MAX, f32::min)
    }

    // How far outside the engine bay (0 inside)
    fn bay_distance(&self, point: Vector3<f32>) -> f32 {
        let Bay { from, to, radius } = self.engine_bay;
        let along = to - from;
        let t = ((point - from).dot(&along) / along.norm_squared().max(1e-6)).clamp(0.0, 1.0);
        ((point - (from + along * t)).norm() - radius).max(0.0)
    }
}

// How far `point` is from a surface's planform (both in the jet's frame)
pub fn surface_distance(surface: &Surface, point: Vector3<f32>) -> f32 {
    let [a, b, c, d] = surface.outline();
    point_triangle_distance(point, a, b, c).min(point_triangle_distance(point, a, c, d))
}

/*
    The jet `id`'s colliders against the ground (anything that doesn't move) in the last physics step: each one's
    number on the body, the impulse the solver spent stopping it there, and where (in the world).
*/
pub fn ground_contacts(physics: &PhysicsWorld, id: &str) -> Vec<(usize, f32, Vector3<f32>)> {
    contacts(physics, id, |other| other.map_or(true, |body| physics.bodies.get(body).map_or(true, |body| body.is_fixed())))
}

// The same against the body of the node `other`
pub fn unit_contacts(physics: &PhysicsWorld, id: &str, other: &str) -> Vec<(usize, f32, Vector3<f32>)> {
    contacts(physics, id, |body| body.and_then(|body| physics.owner(body)) == Some(other))
}

// The nodes whose bodies `id`'s colliders are touching, that can be moved
pub fn touching(physics: &PhysicsWorld, id: &str) -> Vec<String> {
    let Some(body) = physics.body(id) else { return vec![] };
    let mut others: Vec<String> = vec![];
    for &handle in body.colliders() {
        for pair in physics.narrow_phase.contact_pairs_with(handle) {
            if !pair.has_any_active_contact {
                continue;
            }
            let other = if pair.collider1 == handle { pair.collider2 } else { pair.collider1 };
            let owner = physics
                .colliders
                .get(other)
                .and_then(|other| other.parent())
                .filter(|&body| physics.bodies.get(body).is_some_and(|body| !body.is_fixed()))
                .and_then(|body| physics.owner(body));
            if let Some(owner) = owner.filter(|owner| *owner != id && !others.iter().any(|seen| seen == owner)) {
                others.push(owner.to_owned());
            }
        }
    }
    others
}

fn contacts(
    physics: &PhysicsWorld,
    id: &str,
    wanted: impl Fn(Option<RigidBodyHandle>) -> bool,
) -> Vec<(usize, f32, Vector3<f32>)> {
    let Some(body) = physics.body(id) else { return vec![] };
    let mut contacts = vec![];
    for (index, &handle) in body.colliders().iter().enumerate() {
        let Some(collider) = physics.colliders.get(handle) else { continue };
        if !collider.is_enabled() {
            continue;
        }
        let (mut impulse, mut at, mut points) = (0.0, Vector3::zeros(), 0.0);
        for pair in physics.narrow_phase.contact_pairs_with(handle) {
            if !pair.has_any_active_contact {
                continue;
            }
            let ours_first = pair.collider1 == handle;
            let other = if ours_first { pair.collider2 } else { pair.collider1 };
            let parent = physics.colliders.get(other).map(|other| other.parent());
            if !parent.is_some_and(&wanted) {
                continue;
            }
            for manifold in &pair.manifolds {
                for point in &manifold.points {
                    if point.dist > 0.05 {
                        continue;
                    }
                    let local = if ours_first { point.local_p1 } else { point.local_p2 };
                    impulse += point.data.impulse.abs();
                    at += (collider.position() * local).coords;
                    points += 1.0;
                }
            }
        }
        if points > 0.0 {
            contacts.push((index, impulse, at / points));
        }
    }
    contacts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bay() -> Bay {
        Bay { from: Vector3::new(0.0, 0.0, -1.0), to: Vector3::new(0.0, 0.0, 3.5), radius: 0.6 }
    }

    fn damage() -> Damage {
        Damage::new(100.0, 50.0, vec![(Vector3::new(0.8, 0.8, 5.0), Vector3::zeros())], bay())
    }

    #[test]
    fn rounds_in_the_engine_bay_hit_both() {
        let mut damage = damage();
        damage.hit(&mut [], Vector3::new(0.0, 0.0, 1.0), 10.0, "test");
        assert_eq!((damage.fuselage.hp, damage.engine.hp), (90.0, 40.0));
        damage.hit(&mut [], Vector3::new(0.0, 0.0, -4.0), 10.0, "test");
        assert_eq!((damage.fuselage.hp, damage.engine.hp), (80.0, 40.0));
    }

    #[test]
    fn a_dead_engine_burns_until_the_fuselage_gives() {
        let mut damage = damage();
        damage.hit(&mut [], Vector3::new(0.0, 0.0, 1.0), 50.0, "test");
        assert!(damage.engine_burning() && !damage.wrecked());
        for _ in 0..(60.0 / FIRE_RATE * 120.0) as usize {
            damage.step(&mut [], 1.0 / 120.0);
        }
        assert_eq!(damage.fate, Fate::Destroyed);
        let events = damage.take_events();
        assert!(matches!(events[..], [Event::EngineFire, Event::Exploded]), "{events:?}");
    }

    #[test]
    fn a_blast_falls_off_with_distance() {
        let mut damage = damage();
        damage.blast(&mut [], Vector3::new(0.0, 5.8, 0.0), 10.0, 100.0, "test");
        assert!((damage.fuselage.hp - 50.0).abs() < 1e-3, "{}", damage.fuselage.hp);
        damage.blast(&mut [], Vector3::new(0.0, 20.0, 0.0), 10.0, 100.0, "test");
        assert!((damage.fuselage.hp - 50.0).abs() < 1e-3);
    }
}
