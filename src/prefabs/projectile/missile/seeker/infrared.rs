/*
    The infrared seeker: it sees heat (see prefabs::projectile::missile::heat) - every aircraft and flare as bright as its
    heat over the distance squared, and the sun. Fired unlocked or having lost what it was on, it takes the
    brightest thing round its nose; on something, a clearly brighter source in its view takes it over. A flare
    gets one roll against the seeker's `flare_resistance`: seen through, it's never looked at again.
*/

use nalgebra::Vector3;

use super::super::flight::{Surroundings, Track};
use super::super::heat;
use super::Head;
use crate::prefabs::projectile::spec::InfraRed;

/// An IR seeker doesn't count what's this close (m) - the jet that just
/// fired it, a pass about to set the fuze off anyway.
const SEEKER_MIN_RANGE: f32 = 150.0;

// Heat: an IR seeker with nothing (fired unlocked, or it lost what it was on) keeps looking along its
// nose and takes what's there; with something, a brighter source in view takes it over.
pub(super) fn look(settings: &InfraRed, mut head: Head, surroundings: &Surroundings) {
    if head.target.is_none() {
        acquire(&mut head, surroundings, settings.lock_range, settings.flare_resistance);
    }
    look_for_brighter(&mut head, surroundings, settings.flare_resistance);
}

/// An IR seeker's look round what it's on: the brightest other source
/// in its field of view (see play::weapon::heat) - another aircraft, a
/// flare, or the sun - takes it over if it's clearly brighter. A flare
/// gets one roll against `flare_resistance` (0..1): resisted, it's
/// ignored from then on.
fn look_for_brighter(head: &mut Head, surroundings: &Surroundings, flare_resistance: f32) {
    let (look, current) = match &head.target {
        Some(Track::Aircraft(name)) => {
            let Some(track) = surroundings.aircraft.iter().find(|track| track.name == *name) else { return };
            let line_of_sight = track.position - head.position;
            (line_of_sight, heat::apparent(track.heat, line_of_sight.magnitude()))
        }
        Some(Track::Sun) => match surroundings.sun {
            Some(sun) => (sun, heat::SUN_APPARENT),
            None => return,
        },
        None => return,
    };
    let in_view = |direction: &Vector3<f32>| look.angle(direction).to_degrees() <= heat::SEEKER_FIELD_DEG;

    // (what, how bright, a flare)
    let mut brightest: Option<(Track, f32, bool)> = None;
    for track in surroundings.aircraft {
        let line_of_sight = track.position - head.position;
        let distance = line_of_sight.magnitude();
        if head.target_aircraft() == Some(&track.name) || head.ignored.contains(&track.name) || distance < SEEKER_MIN_RANGE || !in_view(&line_of_sight) {
            continue;
        }
        let brightness = heat::apparent(track.heat, distance);
        if brightest.as_ref().is_none_or(|(_, best, _)| brightness > *best) {
            brightest = Some((Track::Aircraft(track.name.clone()), brightness, track.decoy));
        }
    }
    let sun_in_view = surroundings.sun.is_some_and(|sun| *head.target != Some(Track::Sun) && in_view(&sun));
    if sun_in_view && brightest.as_ref().is_none_or(|(_, best, _)| heat::SUN_APPARENT > *best) {
        brightest = Some((Track::Sun, heat::SUN_APPARENT, false));
    }
    let Some((track, brightness, decoy)) = brightest else { return };
    if brightness <= current * heat::SWITCH_RATIO {
        return;
    }
    if decoy && rand::random::<f32>() < flare_resistance {
        // Seen through.
        if let Track::Aircraft(name) = track {
            head.ignored.insert(name);
        }
        return;
    }
    *head.target = Some(track);
}

/// An IR seeker with nothing to track: the brightest source in its field of view round its nose, out to
/// `lock_range` - an aircraft (not the one that fired it), a flare (one roll against `flare_resistance`, as
/// in `look_for_brighter`) or the sun. Nothing there: it keeps looking.
fn acquire(head: &mut Head, surroundings: &Surroundings, lock_range: f32, flare_resistance: f32) {
    let nose = head.nose;
    let in_view = |direction: &Vector3<f32>| nose.angle(direction).to_degrees() <= heat::SEEKER_FIELD_DEG;
    // (what, how bright, a flare)
    let mut brightest: Option<(Track, f32, bool)> = None;
    for track in surroundings.aircraft {
        let line_of_sight = track.position - head.position;
        let distance = line_of_sight.magnitude();
        if track.name == surroundings.shooter
            || head.ignored.contains(&track.name)
            || distance < SEEKER_MIN_RANGE
            || distance > lock_range
            || !in_view(&line_of_sight)
        {
            continue;
        }
        let brightness = heat::apparent(track.heat, distance);
        if brightest.as_ref().is_none_or(|(_, best, _)| brightness > *best) {
            brightest = Some((Track::Aircraft(track.name.clone()), brightness, track.decoy));
        }
    }
    if surroundings.sun.is_some_and(|sun| in_view(&sun))
        && brightest.as_ref().is_none_or(|(_, best, _)| heat::SUN_APPARENT > *best)
    {
        brightest = Some((Track::Sun, heat::SUN_APPARENT, false));
    }
    let Some((track, _, decoy)) = brightest else { return };
    if decoy && rand::random::<f32>() < flare_resistance {
        if let Track::Aircraft(name) = track {
            head.ignored.insert(name);
        }
        return;
    }
    *head.target = Some(track);
}

#[cfg(test)]
mod tests {
    use nalgebra::{UnitQuaternion, Vector3};

    use crate::prefabs::projectile::missile::flight::tests::{aim9, guidance, jet};
    use crate::prefabs::projectile::missile::flight::{MissileFlight, Surroundings, TargetTrack, Track};
    use crate::prefabs::projectile::missile::heat;
    use crate::prefabs::projectile::spec::{Seeker, ProjectileSpec};

    /// A missile flying along +Z on `target`, one frame, among `aircraft`
    /// with the sun `sun` - what it's on after.
    fn seen_after_a_frame(target: &str, aircraft: &[TargetTrack], sun: Option<Vector3<f32>>) -> Option<Track> {
        seen_by(&aim9(), target, aircraft, sun)
    }

    fn seen_by(spec: &ProjectileSpec, target: &str, aircraft: &[TargetTrack], sun: Option<Vector3<f32>>) -> Option<Track> {
        let mut missile = MissileFlight::launch(Vector3::new(0.0, 3000.0, 0.0), Vector3::new(0.0, 0.0, 600.0), UnitQuaternion::identity(), Some(target.into()));
        let surroundings = Surroundings { sun, ..Surroundings::open(aircraft, -1000.0) };
        missile.step(spec, 1.0 / 60.0, &surroundings);
        missile.target
    }

    #[test]
    fn fired_unlocked_it_takes_what_comes_into_its_nose() {
        let spec = aim9();
        let mut missile = MissileFlight::launch(Vector3::new(0.0, 3000.0, 0.0), Vector3::new(0.0, 0.0, 600.0), UnitQuaternion::identity(), None);
        // Nothing ahead: still nothing. The shooter right ahead doesn't count.
        let shooter = [jet("me", Vector3::new(0.0, 3000.0, 500.0), heat::MILITARY_HEAT)];
        let surroundings = Surroundings { shooter: "me", ..Surroundings::open(&shooter, -1000.0) };
        missile.step(&spec, 1.0 / 60.0, &surroundings);
        assert_eq!(missile.target, None);
        // A jet comes into its nose: it's on it.
        let ahead = [jet("bandit", missile.position + Vector3::new(0.0, 0.0, 2000.0), heat::MILITARY_HEAT)];
        missile.step(&spec, 1.0 / 60.0, &Surroundings::open(&ahead, -1000.0));
        assert_eq!(missile.target, Some(Track::Aircraft("bandit".into())));
    }

    #[test]
    fn its_flare_resistance_decides_whether_a_flare_pulls_it_off() {
        // A hot flare right beside the jet it's chasing.
        let scene = [
            jet("bandit", Vector3::new(0.0, 3000.0, 3000.0), heat::MILITARY_HEAT),
            TargetTrack { decoy: true, ..jet("flare:1", Vector3::new(20.0, 3000.0, 3000.0), 40.0) },
        ];
        let with_resistance = |resistance| {
            let mut spec = aim9();
            if let Seeker::InfraRed(infrared) = &mut guidance(&mut spec).seeker {
                infrared.flare_resistance = resistance;
            }
            seen_by(&spec, "bandit", &scene, None)
        };
        assert_eq!(with_resistance(0.0), Some(Track::Aircraft("flare:1".into())), "falls for every one");
        assert_eq!(with_resistance(1.0), Some(Track::Aircraft("bandit".into())), "falls for none");
    }

    #[test]
    fn a_far_target_in_front_of_the_sun_loses_it_to_the_sun() {
        // Dead ahead and the sun right behind it: 4 km out at military
        // power it's dimmer than the sun; 1 km out it's brighter.
        let sun = Some(Vector3::z());
        let far = [jet("bandit", Vector3::new(0.0, 3000.0, 4000.0), heat::MILITARY_HEAT)];
        assert_eq!(seen_after_a_frame("bandit", &far, sun), Some(Track::Sun));
        let near = [jet("bandit", Vector3::new(0.0, 3000.0, 1000.0), heat::MILITARY_HEAT)];
        assert_eq!(seen_after_a_frame("bandit", &near, sun), Some(Track::Aircraft("bandit".into())));
        // The sun well off to the side: no matter how far.
        let aside = Some(Vector3::new(1.0, 1.0, 0.0).normalize());
        assert_eq!(seen_after_a_frame("bandit", &far, aside), Some(Track::Aircraft("bandit".into())));
    }

    #[test]
    fn a_hotter_jet_in_view_takes_it_over() {
        // Two jets side by side ahead, ~1 degree apart - the other on full
        // afterburner, this one at idle.
        let pair = [
            jet("bandit", Vector3::new(0.0, 3000.0, 3000.0), heat::IDLE_HEAT),
            jet("other", Vector3::new(50.0, 3000.0, 3000.0), heat::AFTERBURNER_HEAT),
        ];
        assert_eq!(seen_after_a_frame("bandit", &pair, None), Some(Track::Aircraft("other".into())));
        // About as hot: it stays on what it's on.
        let even = [
            jet("bandit", Vector3::new(0.0, 3000.0, 3000.0), heat::MILITARY_HEAT),
            jet("other", Vector3::new(50.0, 3000.0, 3000.0), heat::MILITARY_HEAT),
        ];
        assert_eq!(seen_after_a_frame("bandit", &even, None), Some(Track::Aircraft("bandit".into())));
    }
}
