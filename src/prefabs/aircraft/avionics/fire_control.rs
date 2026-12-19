//! The player's fire control - where the selected missile's seeker is
//! looking, and what the pilot's locked it on.
//!
//! With a guided missile selected (see play::scene's weapon list):
//! - unlocked, the seeker rests on the nose (boresight - the diamond on the
//!   HUD) - or, cued by the pilot's helmet (`cue`), where the pilot looks,
//!   as long as that's inside its gimbal limit;
//! - the pilot locks it (`lock`) on the enemy in its small field of view
//!   where it rests, inside its range - the nearest, if there are several;
//! - the lock then holds wherever the target goes, inside the gimbal limit
//!   and the seeker's range - even going down in flames, its heat still
//!   there - until the pilot lets it go (`unlock`) or it's lost. Missiles
//!   already fired home on their own and don't care.
//! - in SCAN (`scan`, a heat seeker's other mode - SPOT, the default, is
//!   the above) the unlocked seeker searches a circle round where it rests
//!   instead, wider than its field of view, and locks the first enemy it
//!   finds there by itself;
//! - `next_target` steps the lock to the next enemy it could hold, nearest
//!   first.
//!
//! Nothing selected (or a weapon without a seeker): nothing's locked.
//!
//! Plain numbers in and out - nothing of the scene's - so it's tested on
//! its own (below); play::scene feeds it the aircraft every frame.

use nalgebra::{UnitQuaternion, Vector3};

use crate::prefabs::projectile::spec::Guidance;

/// Where the player's jet is and how it's moving.
#[derive(Clone, Copy, Debug)]
pub struct OwnShip {
    pub position: Vector3<f32>,
    pub rotation: UnitQuaternion<f32>,
    pub velocity: Vector3<f32>,
}

impl OwnShip {
    /// Where its nose points.
    pub fn boresight(&self) -> Vector3<f32> {
        self.rotation * Vector3::z()
    }
}

/// An enemy aircraft the systems can see.
#[derive(Clone, Debug)]
pub struct Contact {
    pub name: String,
    pub position: Vector3<f32>,
    pub velocity: Vector3<f32>,
    /// Shot down and falling - still hot, so a lock holds on it, but none's
    /// taken.
    pub falling: bool,
}

/// How wide the seeker sees (degrees off where it's looking) - what's this
/// close to the nose can be locked.
pub const SEEKER_FIELD_DEG: f32 = 2.5;
/// How fast the seeker head turns (degrees a second).
const SEEKER_SLEW_DEG_S: f32 = 120.0;
/// Locked: the seeker's on its target, this close (degrees).
const ON_TARGET_DEG: f32 = 1.0;
/// SCAN: how wide it searches (degrees off where it rests), the circle the
/// diamond sweeps (degrees off where it rests) and how fast (turns a second).
pub const SCAN_FIELD_DEG: f32 = 8.0;
const SCAN_SWEEP_DEG: f32 = 5.0;
const SCAN_TURNS_S: f32 = 1.5;
/// Closer than this the missile can't arm and turn in time (m).
pub const MIN_RANGE: f32 = 300.0;

pub struct FireControl {
    /// Where the seeker's looking, a world direction.
    pub seeker_direction: Vector3<f32>,
    /// What the pilot's locked the seeker on, by name.
    pub seeker_target: Option<String>,
    /// Where the pilot's helmet points the unlocked seeker (a world
    /// direction - the helmet display's cross), None: the nose. Set every
    /// frame by whoever knows where the pilot looks.
    pub cue: Option<Vector3<f32>>,
    /// The seeker's in SCAN (else SPOT).
    pub scan: bool,
    scan_phase: f32,
}

impl FireControl {
    pub fn new() -> Self {
        Self { seeker_direction: Vector3::z(), seeker_target: None, cue: None, scan: false, scan_phase: 0.0 }
    }

    /// Where the unlocked seeker rests: the helmet's `cue`, while that's
    /// inside the gimbal limit of `seeker` (the selected missile's) -
    /// otherwise the nose.
    pub fn rest_direction(&self, own: &OwnShip, seeker: &Guidance) -> Vector3<f32> {
        let boresight = own.boresight();
        self.cue
            .and_then(|cue| cue.try_normalize(1e-6))
            .filter(|cue| boresight.angle(cue).to_degrees() <= seeker.gimbal_limit_deg)
            .unwrap_or(boresight)
    }

    /// Lets go of the lock - the pilot's unlocked, or another weapon was
    /// selected.
    pub fn drop_locks(&mut self) {
        self.seeker_target = None;
    }

    /// Locks the seeker (`seeker` - the selected missile's) on the enemy
    /// where it rests (the nose, or the helmet's cue - see `rest_direction`):
    /// inside its field of view there and its range, the nearest - not one
    /// already going down. Whether it found one.
    pub fn lock(&mut self, own: &OwnShip, contacts: &[Contact], seeker: &Guidance) -> bool {
        self.seeker_target = in_seeker_view(own, contacts, seeker, self.rest_direction(own, seeker));
        self.seeker_target.is_some()
    }

    /// Steps the lock to the next enemy the seeker could hold (inside its
    /// gimbal limit and range, not going down) - by range, nearest first,
    /// round to the nearest after the farthest; unlocked, the nearest.
    /// Whether there's one.
    pub fn next_target(&mut self, own: &OwnShip, contacts: &[Contact], seeker: &Guidance) -> bool {
        let range = |contact: &&Contact| (contact.position - own.position).magnitude();
        let mut holdable: Vec<&Contact> = contacts.iter()
            .filter(|contact| !contact.falling && range(contact) <= seeker.lock_range())
            .filter(|contact| own.boresight().angle(&(contact.position - own.position)).to_degrees() <= seeker.gimbal_limit_deg)
            .collect();
        holdable.sort_by(|a, b| range(a).total_cmp(&range(b)));
        let current = self.seeker_target.as_ref().and_then(|name| holdable.iter().position(|contact| contact.name == *name));
        let next = current.map_or(0, |index| (index + 1) % holdable.len().max(1));
        self.seeker_target = holdable.get(next).map(|contact| contact.name.clone());
        self.seeker_target.is_some()
    }

    /// Whether the seeker is locked on - tracking a target and looking right
    /// at it. Its name.
    pub fn locked(&self, contacts: &[Contact], own: &OwnShip) -> Option<&str> {
        let name = self.seeker_target.as_deref()?;
        let contact = contacts.iter().find(|contact| contact.name == name)?;
        let line_of_sight = contact.position - own.position;
        (self.seeker_direction.angle(&line_of_sight).to_degrees() <= ON_TARGET_DEG).then_some(name)
    }

    /// One frame of the seeker (`seeker` - the selected missile's; `None`
    /// without one, and then nothing's locked) - `contacts` are the enemies.
    pub fn update(&mut self, own: &OwnShip, contacts: &[Contact], seeker: Option<&Guidance>, delta_time: f32) {
        let boresight = own.boresight();
        let Some(seeker) = seeker else {
            self.drop_locks();
            self.slew(boresight, delta_time);
            return;
        };
        // A lock holds while the target stays in view and in range -
        // otherwise it's lost.
        let target = self.seeker_target.as_ref().and_then(|name| contacts.iter().find(|contact| contact.name == *name));
        let in_view = |contact: &&Contact| {
            let line_of_sight = contact.position - own.position;
            boresight.angle(&line_of_sight).to_degrees() <= seeker.gimbal_limit_deg && line_of_sight.magnitude() <= seeker.lock_range()
        };
        let target = target.filter(in_view);
        if target.is_none() {
            self.seeker_target = None;
        }
        // Where it looks: at its target, or where it rests. Unlocked and cued
        // by the helmet, it's on the pilot's line of sight straight away -
        // the cross is the seeker, no lag behind the head.
        let rest = self.rest_direction(own, seeker);
        // SCAN, unlocked: it locks the first enemy in its circle, and
        // until then the diamond sweeps round it.
        if target.is_none() && self.scan {
            // (Held from the next frame on, like any lock.)
            let found = in_view_of(own, contacts, seeker, rest, SCAN_FIELD_DEG)
                .and_then(|name| contacts.iter().find(|contact| contact.name == name));
            if let Some(found) = found {
                self.seeker_target = Some(found.name.clone());
                self.slew((found.position - own.position).normalize(), delta_time);
                return;
            }
            self.scan_phase = (self.scan_phase + SCAN_TURNS_S * delta_time).fract();
            self.seeker_direction = sweep(rest, own, self.scan_phase);
            return;
        }
        if target.is_none() && rest != boresight {
            self.seeker_direction = rest;
            return;
        }
        let look = target.map(|contact| (contact.position - own.position).normalize()).unwrap_or(rest);
        self.slew(look, delta_time);
    }

    /// Turns the seeker toward `direction`, at its slew rate.
    fn slew(&mut self, direction: Vector3<f32>, delta_time: f32) {
        let angle = self.seeker_direction.angle(&direction);
        let step = (SEEKER_SLEW_DEG_S * delta_time).to_radians();
        if angle <= step || angle < 1e-5 {
            self.seeker_direction = direction;
            return;
        }
        let axis = self.seeker_direction.cross(&direction);
        let rotation = match nalgebra::Unit::try_new(axis, 1e-6) {
            Some(axis) => UnitQuaternion::from_axis_angle(&axis, step),
            // Straight behind: any way round.
            None => UnitQuaternion::from_axis_angle(&Vector3::y_axis(), step),
        };
        self.seeker_direction = (rotation * self.seeker_direction).normalize();
    }
}

/// The enemy in the seeker's field of view on the nose (the diamond) and in
/// its range - the nearest, not one already going down. What a lock takes,
/// and what a missile fired without one grabs coming off the rail.
pub fn on_the_nose(own: &OwnShip, contacts: &[Contact], seeker: &Guidance) -> Option<String> {
    in_seeker_view(own, contacts, seeker, own.boresight())
}

/// The vertical lock's strip (degrees, in the jet's frame): how far either
/// side of its symmetry plane, and from how far under the nose to how far
/// over it - the line the HUD draws.
pub const VERTICAL_SCAN_HALF_WIDTH_DEG: f32 = 5.0;
pub const VERTICAL_SCAN_DOWN_DEG: f32 = 10.0;
pub const VERTICAL_SCAN_UP_DEG: f32 = 60.0;

/// The enemy in the vertical lock's strip (see VERTICAL_SCAN_*) and in the
/// seeker's range - the nearest, not one already going down. What the
/// vertical lock takes as soon as one passes through it.
pub fn in_vertical_scan(own: &OwnShip, contacts: &[Contact], seeker: &Guidance) -> Option<String> {
    let range = |contact: &Contact| (contact.position - own.position).magnitude();
    contacts.iter()
        .filter(|contact| !contact.falling && range(contact) <= seeker.lock_range())
        .filter(|contact| {
            let local = own.rotation.inverse() * (contact.position - own.position);
            let distance = local.magnitude().max(1e-3);
            // Off the jet's symmetry plane, and up from the nose within it.
            let off_plane = (local.x / distance).clamp(-1.0, 1.0).asin().to_degrees().abs();
            let up = local.y.atan2(local.z).to_degrees();
            off_plane <= VERTICAL_SCAN_HALF_WIDTH_DEG && (-VERTICAL_SCAN_DOWN_DEG..=VERTICAL_SCAN_UP_DEG).contains(&up)
        })
        .min_by(|a, b| range(a).total_cmp(&range(b)))
        .map(|contact| contact.name.clone())
}

/// The enemy in the seeker's field of view looking along `look` (a world
/// direction) and in its range - the nearest, not one already going down.
pub fn in_seeker_view(own: &OwnShip, contacts: &[Contact], seeker: &Guidance, look: Vector3<f32>) -> Option<String> {
    in_view_of(own, contacts, seeker, look, SEEKER_FIELD_DEG)
}

/// Where the SCAN diamond is, `phase` (0-1) round its circle about `rest`.
fn sweep(rest: Vector3<f32>, own: &OwnShip, phase: f32) -> Vector3<f32> {
    let up = own.rotation * Vector3::y();
    let side = rest.cross(&up).try_normalize(1e-6).unwrap_or_else(|| rest.cross(&Vector3::x()).normalize());
    let over = side.cross(&rest).normalize();
    let angle = phase * std::f32::consts::TAU;
    let radius = SCAN_SWEEP_DEG.to_radians();
    (rest * radius.cos() + (side * angle.cos() + over * angle.sin()) * radius.sin()).normalize()
}

/// The nearest enemy within `field_deg` of `look`, in the seeker's range and
/// not going down.
fn in_view_of(own: &OwnShip, contacts: &[Contact], seeker: &Guidance, look: Vector3<f32>, field_deg: f32) -> Option<String> {
    let range = |contact: &Contact| (contact.position - own.position).magnitude();
    contacts.iter()
        .filter(|contact| !contact.falling && range(contact) <= seeker.lock_range())
        .filter(|contact| look.angle(&(contact.position - own.position)).to_degrees() <= field_deg)
        .min_by(|a, b| range(a).total_cmp(&range(b)))
        .map(|contact| contact.name.clone())
}

/// How far (m) a missile fired now could still reach `target` - shorter
/// chasing a target running away, longer meeting one head on. A rough
/// launch zone, not a fly-out: some ground for every second it closes.
pub fn max_range(own: &OwnShip, target: &Contact, lock_range: f32) -> f32 {
    let line_of_sight = (target.position - own.position).normalize();
    let closing_speed = (own.velocity - target.velocity).dot(&line_of_sight);
    (3_500.0 + 12.0 * closing_speed).clamp(1_000.0, lock_range)
}

/// How far (m) a missile fired now would still reach `target` if it turned
/// tail and ran at its own speed right away - the no-escape zone, inside the
/// launch zone (see `max_range`).
pub fn no_escape_range(own: &OwnShip, target: &Contact, lock_range: f32) -> f32 {
    let line_of_sight = (target.position - own.position).normalize();
    let running = own.velocity.dot(&line_of_sight) - target.velocity.magnitude();
    (3_500.0 + 12.0 * running).clamp(MIN_RANGE, max_range(own, target, lock_range))
}

/// How fast (m/s) `target` and the jet are closing - + closing, - opening.
pub fn closure(own: &OwnShip, target: &Contact) -> f32 {
    let line_of_sight = (target.position - own.position).try_normalize(1e-6).unwrap_or_else(Vector3::zeros);
    (own.velocity - target.velocity).dot(&line_of_sight)
}

/// Whether a missile fired now at `target` should get there - in range, not
/// too close.
pub fn in_range(own: &OwnShip, target: &Contact, lock_range: f32) -> bool {
    let range = (target.position - own.position).magnitude();
    range >= MIN_RANGE && range <= max_range(own, target, lock_range)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefabs::projectile::spec::ProjectileSpec;

    fn seeker() -> Guidance {
        ProjectileSpec::read("missiles/aim-9x").unwrap().guidance.unwrap()
    }

    fn own() -> OwnShip {
        OwnShip { position: Vector3::new(0.0, 3000.0, 0.0), rotation: UnitQuaternion::identity(), velocity: Vector3::new(0.0, 0.0, 250.0) }
    }

    fn bandit(name: &str, position: Vector3<f32>) -> Contact {
        Contact { name: name.into(), position, velocity: Vector3::zeros(), falling: false }
    }

    fn run(fire_control: &mut FireControl, contacts: &[Contact], seconds: f32) {
        let guidance = seeker();
        for _ in 0..(seconds * 60.0) as usize {
            fire_control.update(&own(), contacts, Some(&guidance), 1.0 / 60.0);
        }
    }

    #[test]
    fn nothing_selected_locks_nothing() {
        let mut fire_control = FireControl::new();
        let ahead = [bandit("bandit", Vector3::new(0.0, 3000.0, 2000.0))];
        assert!(fire_control.lock(&own(), &ahead, &seeker()));
        for _ in 0..60 {
            fire_control.update(&own(), &ahead, None, 1.0 / 60.0);
        }
        assert_eq!(fire_control.seeker_target, None);
    }

    #[test]
    fn nothing_is_locked_until_the_pilot_locks_it() {
        let mut fire_control = FireControl::new();
        let ahead = [bandit("bandit", Vector3::new(0.0, 3000.0, 2000.0))];
        run(&mut fire_control, &ahead, 1.0);
        assert_eq!(fire_control.seeker_target, None);
        assert!(fire_control.lock(&own(), &ahead, &seeker()));
        run(&mut fire_control, &ahead, 0.1);
        assert_eq!(fire_control.locked(&ahead, &own()), Some("bandit"));
        fire_control.drop_locks();
        run(&mut fire_control, &ahead, 0.1);
        assert_eq!(fire_control.seeker_target, None, "unlocked, it stays unlocked");
    }

    #[test]
    fn only_whats_on_the_nose_and_in_range_locks() {
        let mut fire_control = FireControl::new();
        // 30 degrees off the nose; dead ahead but past the seeker's range;
        // dead ahead but going down.
        let off_nose = bandit("off", Vector3::new(5000.0 * 30f32.to_radians().tan(), 3000.0, 5000.0));
        let far = bandit("far", Vector3::new(0.0, 3000.0, 30_000.0));
        let falling = Contact { falling: true, ..bandit("falling", Vector3::new(0.0, 3000.0, 2000.0)) };
        assert!(!fire_control.lock(&own(), &[off_nose, far, falling], &seeker()));
        // The nearer of two on the nose.
        let near = bandit("near", Vector3::new(0.0, 3000.0, 3000.0));
        let behind_it = bandit("behind", Vector3::new(0.0, 3000.0, 6000.0));
        assert!(fire_control.lock(&own(), &[behind_it, near], &seeker()));
        assert_eq!(fire_control.seeker_target.as_deref(), Some("near"));
    }

    #[test]
    fn fired_unlocked_it_takes_whats_in_the_diamond() {
        let ahead = bandit("ahead", Vector3::new(0.0, 3000.0, 2000.0));
        let off_nose = bandit("off", Vector3::new(2000.0 * 30f32.to_radians().tan(), 3000.0, 2000.0));
        assert_eq!(on_the_nose(&own(), &[off_nose.clone(), ahead], &seeker()).as_deref(), Some("ahead"));
        assert_eq!(on_the_nose(&own(), &[off_nose], &seeker()), None, "nothing in the diamond: it flies straight");
    }

    #[test]
    fn a_lock_holds_on_a_target_going_down() {
        let mut fire_control = FireControl::new();
        let ahead = bandit("bandit", Vector3::new(0.0, 3000.0, 2000.0));
        assert!(fire_control.lock(&own(), std::slice::from_ref(&ahead), &seeker()));
        let hit = [Contact { falling: true, ..ahead }];
        run(&mut fire_control, &hit, 0.5);
        assert_eq!(fire_control.locked(&hit, &own()), Some("bandit"));
    }

    #[test]
    fn a_lock_holds_off_the_nose_until_the_gimbal_limit() {
        let mut fire_control = FireControl::new();
        let ahead = [bandit("bandit", Vector3::new(0.0, 3000.0, 2000.0))];
        assert!(fire_control.lock(&own(), &ahead, &seeker()));
        run(&mut fire_control, &ahead, 1.0);
        // 80 degrees off - outside the radar's cone, still in the seeker's view.
        let wide = [bandit("bandit", Vector3::new(2000.0 * 80f32.to_radians().tan(), 3000.0, 2000.0))];
        run(&mut fire_control, &wide, 1.0);
        assert_eq!(fire_control.locked(&wide, &own()), Some("bandit"));
        run(&mut fire_control, &[bandit("bandit", Vector3::new(0.0, 3000.0, -2000.0))], 0.1);
        assert_eq!(fire_control.seeker_target, None);
    }

    #[test]
    fn the_helmet_points_the_seeker_inside_its_gimbal_limit() {
        // 40 degrees off the nose, where the pilot looks: that's what locks.
        let off_nose = bandit("off", Vector3::new(3000.0 * 40f32.to_radians().tan(), 3000.0, 3000.0));
        let mut fire_control = FireControl::new();
        fire_control.cue = Some((off_nose.position - own().position).normalize());
        // Unlocked, the seeker is on the cue at once - no slewing after it.
        run(&mut fire_control, &[], 1.0 / 60.0);
        assert!(fire_control.seeker_direction.angle(&fire_control.cue.unwrap()) < 1e-4);
        assert!(fire_control.lock(&own(), std::slice::from_ref(&off_nose), &seeker()));
        assert_eq!(fire_control.seeker_target.as_deref(), Some("off"));
        // Looking behind - past the 90 degree gimbal limit: back on the nose.
        let mut fire_control = FireControl::new();
        fire_control.cue = Some(-Vector3::z());
        assert_eq!(fire_control.rest_direction(&own(), &seeker()), own().boresight());
        assert!(!fire_control.lock(&own(), &[off_nose], &seeker()));
    }

    #[test]
    fn the_vertical_lock_takes_what_passes_over_the_nose() {
        // 40 degrees up over the nose, in range: in the strip.
        let above = bandit("above", Vector3::new(0.0, 3000.0 + 3000.0 * 40f32.to_radians().tan(), 3000.0));
        assert_eq!(in_vertical_scan(&own(), std::slice::from_ref(&above), &seeker()).as_deref(), Some("above"));
        // The same height but 20 degrees off to the side; and below the strip.
        let aside = bandit("aside", Vector3::new(3000.0 * 20f32.to_radians().tan(), 3000.0 + 3000.0 * 40f32.to_radians().tan(), 3000.0));
        let under = bandit("under", Vector3::new(0.0, 3000.0 - 3000.0 * 30f32.to_radians().tan(), 3000.0));
        assert_eq!(in_vertical_scan(&own(), &[aside, under], &seeker()), None);
    }

    #[test]
    fn scan_locks_what_comes_into_its_circle() {
        // 6 degrees off the nose: outside SPOT's view, inside SCAN's.
        let aside = bandit("aside", Vector3::new(3000.0 * 6f32.to_radians().tan(), 3000.0, 3000.0));
        let mut fire_control = FireControl::new();
        run(&mut fire_control, std::slice::from_ref(&aside), 0.5);
        assert_eq!(fire_control.seeker_target, None, "SPOT doesn't look for it");
        fire_control.scan = true;
        run(&mut fire_control, std::slice::from_ref(&aside), 1.0 / 60.0);
        assert_eq!(fire_control.seeker_target.as_deref(), Some("aside"));
        // Nothing to find: the diamond sweeps off the nose.
        let mut fire_control = FireControl { scan: true, ..FireControl::new() };
        run(&mut fire_control, &[], 0.2);
        let off = own().boresight().angle(&fire_control.seeker_direction).to_degrees();
        assert!((off - SCAN_SWEEP_DEG).abs() < 0.1, "{off}");
    }

    #[test]
    fn next_target_steps_through_them_nearest_first() {
        let near = bandit("near", Vector3::new(500.0, 3000.0, 2000.0));
        let mid = bandit("mid", Vector3::new(-800.0, 3000.0, 4000.0));
        let behind = bandit("behind", Vector3::new(0.0, 3000.0, -3000.0));
        let contacts = [mid, behind, near];
        let mut fire_control = FireControl::new();
        let mut step = || {
            fire_control.next_target(&own(), &contacts, &seeker());
            fire_control.seeker_target.clone()
        };
        assert_eq!(step().as_deref(), Some("near"));
        assert_eq!(step().as_deref(), Some("mid"));
        assert_eq!(step().as_deref(), Some("near"), "round again - never the one behind");
    }

    #[test]
    fn the_launch_zone_is_longer_head_on() {
        let head_on = Contact { velocity: Vector3::new(0.0, 0.0, -250.0), ..bandit("a", Vector3::new(0.0, 3000.0, 6000.0)) };
        let running = Contact { velocity: Vector3::new(0.0, 0.0, 250.0), ..bandit("b", Vector3::new(0.0, 3000.0, 6000.0)) };
        assert!(in_range(&own(), &head_on, 18_000.0));
        assert!(!in_range(&own(), &running, 18_000.0));
        let too_close = bandit("c", Vector3::new(0.0, 3000.0, 100.0));
        assert!(!in_range(&own(), &too_close, 18_000.0));
    }
}
