/*
    What every radar does with its beam, whatever carries it and however the beam moves: the jet's raster, the
    ground radar's spinning antenna, a missile's seeker.

    Each frame the radar says where its antenna is (`MountPose`), which slices of sky the beam swept (scan.rs's
    `Sweep`) and what's out there (`Candidate`); `RadarSensor::detect` tries each candidate, in this order:
    1. within the radar's range;
    2. inside the slice of sky the beam swept this frame;
    3. not hidden: the ground or anything else between the antenna and it (line of sight);
    4. not in the notch: looking down at it (the ground behind it, within range), a pulse-doppler radar only tells
       a target from the ground's echo by how fast it moves toward or away from it - flying across the beam
       (beaming), slower than `notch_speed` along the line of sight, it's lost in the clutter.
    What passes is measured (measure.rs) and painted into its contact table (contacts.rs); what the beam passed over
    but couldn't paint is kept a moment as a refusal, for the debug views.
*/

use nalgebra::{UnitQuaternion, Vector3};
use rand::{rngs::StdRng, SeedableRng};

use super::contacts::{ContactTable, SensorTrack, CONTACT_FADE};
use super::measure::{self, NoiseSpec};
use super::scan::{self, Sweep};
use crate::scenes::play::battleground::battleground::Coalition;

/// Where the antenna is in the world this frame, and how it's turned (its +Z the boresight).
#[derive(Clone, Copy, Debug)]
pub struct MountPose {
    pub position: Vector3<f32>,
    pub rotation: UnitQuaternion<f32>,
    /// The aircraft's velocity (m/s) - what the doppler is measured against.
    pub velocity: Vector3<f32>,
}

/// Something in the airspace the beam may find.
#[derive(Clone, Debug)]
pub struct Candidate {
    pub id: String,
    pub position: Vector3<f32>,
    pub velocity: Vector3<f32>,
}

/// Why the beam passed over something and didn't paint it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Something in between - the ground, a hill, a building.
    Hidden,
    /// Looking down at it, too slow along the line of sight to tell from the ground.
    Notched,
}

/// Something the beam passed over without painting it, for the debug view: fades out like a contact's flash.
#[derive(Clone, Debug)]
pub struct Refusal {
    pub position: Vector3<f32>,
    pub reason: Refused,
    pub since: f32,
}

/// What a radar's beam can do, whatever moves it.
#[derive(Clone, Copy, Debug)]
pub struct SensorSpec {
    pub range: f32, // m: how far it sees
    pub beam: (f32, f32), // rad: the beam's width and height - what its angle errors are a share of
    pub notch_speed: f32, // m/s: looking down, slower than this along the line of sight is lost in the ground's echo - 0: no notch
    pub noise: NoiseSpec, // how far off its measurements are
}

// The beam's detection, the same for every radar: its contacts, and what it passed over but couldn't paint
#[derive(Clone, Debug)]
pub struct RadarSensor {
    pub spec: SensorSpec,
    contacts: ContactTable,
    refused: Vec<(String, Refusal)>,
    /// Draws its measurements' noise.
    rng: StdRng,
}

impl RadarSensor {
    pub fn new(spec: SensorSpec) -> RadarSensor {
        RadarSensor { spec, contacts: ContactTable::default(), refused: Vec::new(), rng: StdRng::from_entropy() }
    }

    pub fn contacts(&self) -> &ContactTable {
        &self.contacts
    }

    // What it passed over and couldn't paint, by id - each fading out over `CONTACT_FADE`
    pub fn refused(&self) -> &[(String, Refusal)] {
        &self.refused
    }

    /// Every contact it holds, as tracks from `source` (the radar's node id).
    pub fn tracks(&self, source: &str) -> Vec<SensorTrack> {
        self.contacts.tracks(source)
    }

    // Time goes by: its contacts age, its refusals fade - once a frame, before `detect`
    pub fn age(&mut self, delta_time: f32) {
        self.contacts.age(delta_time);
        for (_, refusal) in &mut self.refused {
            refusal.since += delta_time;
        }
        self.refused.retain(|(_, refusal)| refusal.since < CONTACT_FADE);
    }

    /// One frame's paints: everything in `candidates` (but `own`, the radar's own body) inside `sweeps` - the
    /// slices of sky the beam swept from `mount` - is painted, unless `hidden` says something's in between, or
    /// it's in the notch. `frame_time` is how long the beam takes to come round; `sea_level` the sea's height (m,
    /// floating-origin local); `iff` a contact's IFF answer.
    #[allow(clippy::too_many_arguments)]
    pub fn detect(
        &mut self,
        mount: MountPose,
        sweeps: &[Sweep],
        frame_time: f32,
        own: &str,
        candidates: &[Candidate],
        sea_level: f32,
        hidden: impl Fn(&Candidate) -> bool,
        iff: impl Fn(&str) -> Option<Coalition>,
    ) {
        let to_mount = mount.rotation.inverse();
        for candidate in candidates {
            if candidate.id == own {
                continue;
            }
            // 1. In range
            let offset = candidate.position - mount.position;
            let distance = offset.norm();
            if distance > self.spec.range || distance < 1.0 {
                continue;
            }
            // 2. Swept by the beam this frame
            let (az, el) = scan::angles(to_mount * offset);
            if !sweeps.iter().any(|sweep| sweep.covers(az, el)) {
                continue;
            }
            // 3. Not hidden
            if hidden(candidate) {
                self.refuse(candidate, Refused::Hidden);
                continue;
            }
            // 4. Not in the notch
            if notched(mount.position, candidate.position, candidate.velocity, sea_level, self.spec.range, self.spec.notch_speed) {
                self.refuse(candidate, Refused::Notched);
                continue;
            }
            let seen = measure::measure(
                &mut self.rng,
                &self.spec.noise,
                self.spec.beam,
                mount.position,
                mount.velocity,
                candidate.position,
                candidate.velocity,
            );
            self.contacts.paint(&candidate.id, seen, frame_time, || iff(&candidate.id));
        }
        self.contacts.pulse(frame_time);
    }

    fn refuse(&mut self, candidate: &Candidate, reason: Refused) {
        let refusal = Refusal { position: candidate.position, reason, since: 0.0 };
        match self.refused.iter_mut().find(|(id, _)| *id == candidate.id) {
            Some((_, old)) => *old = refusal,
            None => self.refused.push((candidate.id.clone(), refusal)),
        }
    }

    /// The floating origin moved: what it saw moves with it.
    pub fn shift(&mut self, shift: Vector3<f32>) {
        self.contacts.shift(shift);
        for (_, refusal) in &mut self.refused {
            refusal.position += shift;
        }
    }

    /// Off (destroyed, a wreck): it holds nothing.
    pub fn clear(&mut self) {
        self.contacts.clear();
        self.refused.clear();
    }
}

/// Whether a target at `target` moving at `velocity` is lost in the ground's echo, seen from `radar`: looking down
/// at it (the line on past it meets the sea within `range`), and moving slower than `notch_speed` (m/s) toward or
/// away from the radar - across the beam.
pub fn notched(
    radar: Vector3<f32>,
    target: Vector3<f32>,
    velocity: Vector3<f32>,
    sea_level: f32,
    range: f32,
    notch_speed: f32,
) -> bool {
    if notch_speed <= 0.0 {
        return false;
    }
    let Some(line) = (target - radar).try_normalize(1e-3) else {
        return false;
    };
    // Looking up, or so shallow the ground behind it is past the radar's range: clear sky behind it
    let height = radar.y - sea_level;
    let looking_down = line.y < 0.0 && height / -line.y <= range;
    looking_down && velocity.dot(&line).abs() < notch_speed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notch_needs_the_ground_behind_it() {
        let radar = Vector3::new(0.0, 5000.0, 0.0);
        let across = Vector3::new(250.0, 0.0, 0.0);
        // Above the radar: sky behind it
        assert!(!notched(radar, Vector3::new(0.0, 6000.0, -20_000.0), across, 0.0, 80_000.0, 30.0));
        // Below it: the sea behind it (50 km on)
        assert!(notched(radar, Vector3::new(0.0, 3000.0, -20_000.0), across, 0.0, 80_000.0, 30.0));
        // Just under the horizon: the sea behind it is past the radar's range
        assert!(!notched(radar, Vector3::new(0.0, 4990.0, -20_000.0), across, 0.0, 80_000.0, 30.0));
    }
}
