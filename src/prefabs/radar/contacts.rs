/*
    What a radar holds about the contacts its beam painted, the same for every radar whatever its beam does.

    - A paint is a measurement (measure.rs: noisy position, doppler closure). The first makes a contact there;
      its IFF is asked the first time it's painted again on a later pass (half a frame or more after the last
      paint - the beam lingers on a target a few frames as it goes by, that's still one pass).
    - Two paints give its velocity; from then on each new pass is smoothed into the track (an alpha-beta
      tracker): where it should be by now from the last estimate and velocity, moved `ALPHA` of the way toward
      the paint, the velocity corrected by `BETA` of the miss. A few paints in, the noise mostly cancels out; a
      target that turns hard takes a paint or two to be followed.
    - It keeps its last `HISTORY` raw paints (the trail in the debug view), how many times it's been painted,
      and its last closure.
    - The beam comes round (one frame time, see scan.rs) and doesn't find it: one missed pulse a frame, dropped
      after `LOST_PULSES`.

    `SensorTrack` is what a radar tells others about a contact: the SAMs linked to it, the jet's fire control, a
    datalink later.
*/

use std::collections::{HashMap, VecDeque};

use nalgebra::Vector3;

use super::measure::Measurement;

use crate::scenes::play::battleground::battleground::Coalition;

/// Frames in a row the beam can come round without finding a contact before it's dropped.
const LOST_PULSES: u32 = 3;
/// How long (s) after a frame's worth of time a contact counts as missed - the beam may find it a bit further on.
const LOST_GRACE: f32 = 0.25;
/// How long (s) a contact's flash (a paint or a missed pulse) takes to fade out in the debug view.
pub const CONTACT_FADE: f32 = 1.0;
/// Paints closer together than this (s) are the beam lingering on a target, one pass: not smoothed in again (unless
/// the radar comes round faster than that - a lock paints every frame).
const SAME_PASS_TIME: f32 = 0.1;
/// The tracker's gains: the share of a paint's miss taken into the position, and into the velocity.
const ALPHA: f32 = 0.5;
const BETA: f32 = 0.3;
/// Raw paints kept for the trail.
pub const HISTORY: usize = 8;
/// Paints until a track is as good as it gets.
const FIRM_PAINTS: u32 = 4;

/// What the radar knows a contact is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Identity {
    /// Not asked yet, or it doesn't answer.
    Unidentified,
    /// Its IFF answered: the coalition it flies for.
    Identified(Coalition),
}

#[derive(Clone, Debug)]
pub struct Contact {
    /// The track's estimate of where it was at the last paint - not where it is now.
    pub position: Vector3<f32>,
    /// The track's estimate of its velocity (m/s) - zero until it's been painted twice.
    pub velocity: Vector3<f32>,
    /// Its last paints as measured, oldest first.
    pub history: VecDeque<Vector3<f32>>,
    /// How fast it was coming toward the radar at the last paint (m/s, + closing), from the doppler.
    pub closure: f32,
    /// Passes it's been painted on.
    pub paints: u32,
    pub identity: Identity,
    /// Its IFF has been asked (on the first later pass).
    interrogated: bool,
    /// Seconds since the beam last painted it.
    pub since_painted: f32,
    /// Seconds since it last flashed (a paint, or a missed pulse) - the debug view fades it out over
    /// `CONTACT_FADE`.
    pub since_flash: f32,
    /// Frames in a row the beam came round without finding it.
    pub pulses: u32,
}

impl Contact {
    /// Still held - painted within the last frame.
    pub fn held(&self) -> bool {
        self.pulses == 0
    }

    /// How good the track is, 0..1: better with each paint up to `FIRM_PAINTS`, none once lost.
    pub fn quality(&self) -> f32 {
        if !self.held() {
            return 0.0;
        }
        self.paints.min(FIRM_PAINTS) as f32 / FIRM_PAINTS as f32
    }

    /// Where it should be now: the estimate moved on by its velocity since the last paint.
    pub fn predicted(&self) -> Vector3<f32> {
        self.position + self.velocity * self.since_painted
    }
}

/// What a radar tells whoever it's linked to about a contact it holds.
#[derive(Clone, Debug)]
pub struct SensorTrack {
    /// The contact's node id.
    pub id: String,
    /// Where the beam last painted it.
    pub position: Vector3<f32>,
    /// m/s, from its last paints - zero until it's been painted twice.
    pub velocity: Vector3<f32>,
    /// Seconds since it was painted: `position + velocity * age` is a guess at where it is now.
    pub age: f32,
    /// How fast it was closing on the radar at the last paint (m/s, + closing).
    pub closure: f32,
    /// How good the track is, 0..1 (see `Contact::quality`).
    pub quality: f32,
    /// The coalition its IFF answered with - none: not identified (yet, or it doesn't answer).
    pub coalition: Option<Coalition>,
    /// The radar's node id.
    pub source: String,
}

#[derive(Clone, Debug, Default)]
pub struct ContactTable {
    contacts: HashMap<String, Contact>,
}

impl ContactTable {
    /// Time passes: `delta_time` (s) more since every contact was painted and flashed.
    pub fn age(&mut self, delta_time: f32) {
        for contact in self.contacts.values_mut() {
            contact.since_painted += delta_time;
            contact.since_flash += delta_time;
        }
    }

    /// The beam found `id`, measured as `seen`. `frame_time` (s) is how long the beam takes to come round; `iff`
    /// asks its IFF (only called the first time it's painted on a later pass).
    pub fn paint(&mut self, id: &str, seen: Measurement, frame_time: f32, iff: impl FnOnce() -> Option<Coalition>) {
        match self.contacts.get_mut(id) {
            Some(contact) => {
                let since = contact.since_painted;
                let new_pass = since >= frame_time / 2.0;
                if new_pass && !contact.interrogated {
                    contact.interrogated = true;
                    if let Some(coalition) = iff() {
                        contact.identity = Identity::Identified(coalition);
                    }
                }
                if since >= SAME_PASS_TIME.min(frame_time / 2.0) && since > 0.0 {
                    if contact.paints <= 1 {
                        // The second paint: its velocity, from the two
                        contact.velocity = (seen.position - contact.position) / since;
                        contact.position = seen.position;
                    } else {
                        let expected = contact.position + contact.velocity * since;
                        let miss = seen.position - expected;
                        contact.position = expected + miss * ALPHA;
                        contact.velocity += miss * (BETA / since);
                    }
                    contact.paints += 1;
                    contact.history.push_back(seen.position);
                    if contact.history.len() > HISTORY {
                        contact.history.pop_front();
                    }
                }
                contact.closure = seen.closure;
                contact.since_painted = 0.0;
                contact.since_flash = 0.0;
                contact.pulses = 0;
            }
            None => {
                self.contacts.insert(
                    id.to_owned(),
                    Contact {
                        position: seen.position,
                        velocity: Vector3::zeros(),
                        history: VecDeque::from([seen.position]),
                        closure: seen.closure,
                        paints: 1,
                        identity: Identity::Unidentified,
                        interrogated: false,
                        since_painted: 0.0,
                        since_flash: 0.0,
                        pulses: 0,
                    },
                );
            }
        }
    }

    /// After this frame's paints: a contact not found where the beam came round to misses a pulse (once a frame,
    /// a little after the beam passed in case it's just a bit further on), and is dropped after `LOST_PULSES`
    /// once its last flash faded.
    pub fn pulse(&mut self, frame_time: f32) {
        for contact in self.contacts.values_mut() {
            if contact.since_painted >= frame_time * (contact.pulses + 1) as f32 + LOST_GRACE {
                contact.pulses += 1;
                contact.since_flash = 0.0;
            }
        }
        self.contacts
            .retain(|_, contact| contact.pulses < LOST_PULSES || contact.since_flash < CONTACT_FADE);
    }

    /// Every contact, lost ones fading out too.
    pub fn iter(&self) -> impl Iterator<Item = (&String, &Contact)> {
        self.contacts.iter()
    }

    pub fn get(&self, id: &str) -> Option<&Contact> {
        self.contacts.get(id)
    }

    /// Every contact still held, as tracks from radar `source`.
    pub fn tracks(&self, source: &str) -> Vec<SensorTrack> {
        self.contacts
            .iter()
            .filter(|(_, contact)| contact.held())
            .map(|(id, contact)| SensorTrack {
                id: id.clone(),
                position: contact.position,
                velocity: contact.velocity,
                age: contact.since_painted,
                closure: contact.closure,
                quality: contact.quality(),
                coalition: match contact.identity {
                    Identity::Identified(coalition) => Some(coalition),
                    Identity::Unidentified => None,
                },
                source: source.to_owned(),
            })
            .collect()
    }

    /// The floating origin moved: where the contacts were seen moves with it.
    pub fn shift(&mut self, shift: Vector3<f32>) {
        for contact in self.contacts.values_mut() {
            contact.position += shift;
            for paint in &mut contact.history {
                *paint += shift;
            }
        }
    }

    pub fn clear(&mut self) {
        self.contacts.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 2.0;

    #[test]
    fn its_iff_is_asked_on_the_second_pass_not_while_the_beam_lingers() {
        let mut table = ContactTable::default();
        let blue = || Some(Coalition::Blue);
        table.paint("jet", Measurement::at(Vector3::zeros()), FRAME, blue);
        table.age(0.05);
        table.paint("jet", Measurement::at(Vector3::zeros()), FRAME, blue);
        assert_eq!(table.get("jet").unwrap().identity, Identity::Unidentified, "same pass");
        table.age(FRAME);
        table.paint("jet", Measurement::at(Vector3::zeros()), FRAME, blue);
        assert_eq!(table.get("jet").unwrap().identity, Identity::Identified(Coalition::Blue));
    }

    #[test]
    fn two_paints_give_its_velocity_and_its_age_grows_between_them() {
        let mut table = ContactTable::default();
        table.paint("jet", Measurement::at(Vector3::zeros()), FRAME, || None);
        table.age(FRAME);
        table.paint("jet", Measurement::at(Vector3::new(400.0, 0.0, 0.0)), FRAME, || None);
        table.age(0.5);
        let track = &table.tracks("radar")[0];
        assert!((track.velocity - Vector3::new(200.0, 0.0, 0.0)).norm() < 1e-3);
        assert!((track.age - 0.5).abs() < 1e-5);
        assert_eq!(track.source, "radar");
    }

    #[test]
    fn noisy_paints_are_smoothed_into_a_steady_track() {
        use super::super::measure::{measure, NoiseSpec};
        use rand::{rngs::StdRng, SeedableRng};
        let mut rng = StdRng::seed_from_u64(3);
        let mut table = ContactTable::default();
        // Flying across at 250 m/s, 30 km out, painted every 2 s for a minute
        let velocity = Vector3::new(250.0, 0.0, 0.0);
        let beam = 4f32.to_radians();
        let mut truth = Vector3::new(-5000.0, 0.0, -30_000.0);
        for _ in 0..30 {
            let seen = measure(&mut rng, &NoiseSpec::default(), (beam, beam), Vector3::zeros(), Vector3::zeros(), truth, velocity);
            table.paint("jet", seen, FRAME, || None);
            table.age(FRAME);
            truth += velocity * FRAME;
        }
        let contact = table.get("jet").unwrap();
        let speed_error = (contact.velocity - velocity).norm();
        assert!(speed_error < 60.0, "velocity off by {speed_error} m/s");
        assert_eq!(contact.history.len(), HISTORY);
        assert_eq!(contact.quality(), 1.0);
    }

    #[test]
    fn a_contact_the_beam_keeps_missing_is_dropped() {
        let mut table = ContactTable::default();
        table.paint("jet", Measurement::at(Vector3::zeros()), FRAME, || None);
        let mut dropped_after = None;
        for step in 1..=1000 {
            table.age(0.01);
            table.pulse(FRAME);
            if step == 230 {
                assert!(table.tracks("radar").is_empty(), "not held once it missed a pulse");
                assert!(table.get("jet").is_some(), "but still fading out");
            }
            if table.get("jet").is_none() {
                dropped_after = Some(step as f32 * 0.01);
                break;
            }
        }
        let dropped_after = dropped_after.expect("dropped");
        assert!(dropped_after > 3.0 * FRAME && dropped_after < 3.0 * FRAME + 2.0);
    }

    #[test]
    fn the_origin_shift_moves_what_it_saw() {
        let mut table = ContactTable::default();
        table.paint("jet", Measurement::at(Vector3::new(10.0, 0.0, 0.0)), FRAME, || None);
        table.shift(Vector3::new(-10.0, 5.0, 0.0));
        assert_eq!(table.get("jet").unwrap().position, Vector3::new(0.0, 5.0, 0.0));
    }
}
