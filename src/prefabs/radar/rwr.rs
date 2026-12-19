/*
    The radar warning receiver: what the jet hears of the radars around it - every one whose beam is on it - and
    how much each matters. Per plane, `assets/planes/<plane>/rwr.ron`: its threat table, by emitter (what a radar's
    signal is - an aircraft radar's `emitter` in its radar.ron, a ground radar's below), each with the symbol the
    scope shows and how lethal it is (0..1). An emitter it doesn't know shows as the table's `unknown`.

    What it hears, each frame (see `listen`):
    - search: a radar's beam passed over the jet - it holds it as a contact, painted just now;
    - track: a radar's locked on it - a jet radar's lock, a SAM's fire control aimed at it;
    - launch: a radar-guided missile is homing on it (its own radar, or its launcher's lighting it) - a heat
      seeker says nothing to an RWR.
    A search radar's beam only comes round once a scan: what it heard stays `persist` seconds after the last
    paint, then goes. A track or a launch not heard again for `STATE_HOLD` steps back to search.

    How much each matters (`priority`): its lethality, times more for a track and more again for a launch, and a
    little more the nearer it is. The scope (mfd/rwr.rs) puts each on its bearing from the nose, nearer the middle
    the more it matters - tracks and launches on the inner ring, the lethal ones in the middle, the rest outside -
    and diamonds the one that matters most. One heard for less than `new_time` is new - unless it was heard less than
    `renew` ago (its beam came round again after a while away): that's one it already knows, not a new one.

    It only knows what the radars do to the jet when they do it: a threat's bearing moves when its beam is on the
    jet again, not in between.

    Only the player's jet listens (nobody sees an AI's RWR).

    What it sounds like (`sound`): generated tones, not recordings - each threat its own, by its table's `tone`
    (pitch and pulse rate), so each kind of radar is told by ear. It sounds what changed, not every pass of every
    beam: a radar that only keeps searching, once it's been announced, is on the scope and silent. Of the threats
    sounding, the ones that matter most are heard (`sound.voices`, one by default), the top one loudest:
    - new: a quick chirp as it first shows, then its own pulses for `sound.new_burst` - then quiet while it searches;
    - track: its pulses without a break, while it holds the lock;
    - launch: a fast run of high beeps until it's over (`sound.launch`) - or, set so, a warble of two pitches;
    The new chirp is high for one in the air (`sound.new_air_chirp`), low for one on the ground
    (`sound.new_ground_chirp`), so which it is is heard before it's looked for.
    Like the real jet's: each radar's tone stands in for its pulse rate made audible, and the new-threat and launch
    sounds are the same whatever the radar.

    All of it at the player's cockpit volume (Settings > Audio), the `volume` given to `sound`.
*/

use std::collections::HashMap;
use std::path::Path;

use nalgebra::{UnitQuaternion, Vector3};
use pankarta_software::audio::{Audio, SoundId, Tone, Wave};
use pankarta_software::prelude::*;
use serde::Deserialize;

use super::emitter::emitter_of;
pub use super::emitter::{Emission, ThreatState};

/// A ground search radar's signal, as threat tables name it.
pub const GROUND_SEARCH: &str = "ground-search";
/// A SAM's fire control, as threat tables name it.
pub const SAM_FIRE_CONTROL: &str = "sam";
/// A radar missile whose launcher it can't hear (gone, or no radar of its own): its seeker's signal.
pub const MISSILE_SEEKER: &str = "missile";
/// The most characters a threat's symbol can have - more crowd the scope.
pub const MAX_SYMBOL: usize = 2;
/// How long a track or a launch holds without being heard again, before it's only a search (s).
const STATE_HOLD: f32 = 1.0;
/// What a track and a launch multiply a threat's lethality by, for its priority.
const TRACK_WEIGHT: f32 = 2.0;
const LAUNCH_WEIGHT: f32 = 4.0;
/// The nearness bonus: this much priority at no distance, none at `NEAR_RANGE` (m) or farther.
const NEAR_BONUS: f32 = 0.3;
const NEAR_RANGE: f32 = 100_000.0;
/// From this lethality (0..1) up, a search radar is on the scope's middle ring, not the outer.
const LETHAL: f32 = 0.5;
/// A launch's square wave is this loud of the others' - a square sounds louder than a sine as loud.
const LAUNCH_LOUDNESS: f32 = 0.7;

fn default_persist() -> f32 {
    6.0
}
fn default_new_time() -> f32 {
    3.0
}
fn default_renew() -> f32 {
    30.0
}
fn default_max_shown() -> usize {
    12
}

/// A threat's sound: its pitch (Hz) and how many pulses a second.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToneSpec {
    pub hz: f32,
    pub pulse_hz: f32,
}

impl Default for ToneSpec {
    fn default() -> Self {
        ToneSpec { hz: 1000.0, pulse_hz: 10.0 }
    }
}

/// How the RWR sounds (see the module doc).
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct SoundSpec {
    /// How loud, 0..1.
    pub volume: f32,
    /// How many sounding threats are heard at once - the ones that matter most.
    pub voices: usize,
    /// How long a new threat's own pulses sound after its chirp (s).
    pub new_burst: f32,
    /// How much of each pulse sounds, announcing a new one and tracking (0..1).
    pub search_duty: f32,
    pub track_duty: f32,
    /// What a launch sounds like.
    pub launch: LaunchSound,
    /// A new threat's chirp, in the air and on the ground: its pitch (Hz), pulses a second, and how long (s).
    pub new_air_chirp: (f32, f32, f32),
    pub new_ground_chirp: (f32, f32, f32),
    /// How loud the threats after the first are, of the first.
    pub others: f32,
}

impl Default for SoundSpec {
    fn default() -> Self {
        SoundSpec {
            volume: 0.3,
            voices: 1,
            new_burst: 1.0,
            search_duty: 0.4,
            track_duty: 0.6,
            launch: LaunchSound::Beeps { hz: 2500.0, rate: 10.0 },
            new_air_chirp: (3000.0, 16.0, 0.4),
            new_ground_chirp: (500.0, 16.0, 0.4),
            others: 0.6,
        }
    }
}

/// A launch's sound - in rwr.ron `Beeps(hz: 2500.0, rate: 10.0)` or `Warble(low: 800.0, high: 1600.0, rate: 8.0)`.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum LaunchSound {
    /// High beeps of one pitch (Hz), `rate` a second - the real jet's.
    Beeps { hz: f32, rate: f32 },
    /// Two pitches (Hz) back and forth, `rate` times a second.
    Warble { low: f32, high: f32, rate: f32 },
}

impl LaunchSound {
    /// The tone, at `volume`. A square wave either way: it cuts through the other threats.
    fn tone(self, volume: f32) -> Tone {
        let tone = match self {
            LaunchSound::Beeps { hz, rate } => Tone::steady(hz).pulsing(rate, 0.5),
            LaunchSound::Warble { low, high, rate } => Tone::warble(low, high, rate),
        };
        tone.wave(Wave::Square).volume(volume * LAUNCH_LOUDNESS)
    }
}

/// One emitter in the threat table.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThreatSpec {
    /// What the scope shows for it ("16", "R") - at most MAX_SYMBOL characters.
    pub symbol: String,
    /// How dangerous it is, 0..1 - where it sits on the scope and which one is diamonded.
    pub lethality: f32,
    /// What it sounds like - left out: the table's `unknown`'s, else 1000 Hz at 10 pulses a second.
    #[serde(default)]
    pub tone: Option<ToneSpec>,
}

/// A plane's RWR: its threat table and how it shows what it hears.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RwrSpec {
    /// How long a threat stays after it was last heard (s).
    #[serde(default = "default_persist")]
    pub persist: f32,
    /// How long a threat is new after it's first heard (s).
    #[serde(default = "default_new_time")]
    pub new_time: f32,
    /// A radar heard again less than this (s) after it was last heard isn't new again.
    #[serde(default = "default_renew")]
    pub renew: f32,
    /// How many it shows at most - the ones that matter most.
    #[serde(default = "default_max_shown")]
    pub max_shown: usize,
    /// The emitters it knows, by name.
    pub threats: HashMap<String, ThreatSpec>,
    /// What it shows for one it doesn't know.
    pub unknown: ThreatSpec,
    /// How it sounds.
    #[serde(default)]
    pub sound: SoundSpec,
}

impl RwrSpec {
    /// `assets/planes/<plane>/rwr.ron` - Ok(None) when the plane has none.
    pub fn load(plane: &str) -> Result<Option<RwrSpec>, String> {
        let path = Path::new("assets/planes").join(plane).join("rwr.ron");
        if !path.exists() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        let spec: RwrSpec = ron::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))?;
        spec.check().map_err(|error| format!("{}: {error}", path.display()))?;
        Ok(Some(spec))
    }

    // Every symbol fits the scope: MAX_SYMBOL characters at most
    fn check(&self) -> Result<(), String> {
        let named = self.threats.iter().map(|(name, threat)| (name.as_str(), threat));
        for (name, threat) in named.chain(std::iter::once(("unknown", &self.unknown))) {
            if threat.symbol.chars().count() > MAX_SYMBOL {
                return Err(format!("{name}'s symbol \"{}\" is longer than {MAX_SYMBOL} characters", threat.symbol));
            }
        }
        Ok(())
    }

    fn threat(&self, emitter: &str) -> &ThreatSpec {
        self.threats.get(emitter).unwrap_or(&self.unknown)
    }

    fn tone(&self, emitter: &str) -> ToneSpec {
        self.threat(emitter).tone.or(self.unknown.tone).unwrap_or_default()
    }
}

/// A radar the RWR's heard.
#[derive(Clone, Debug)]
struct Threat {
    source: String,
    emitter: String,
    position: Vector3<f32>,
    airborne: bool,
    state: ThreatState,
    /// Seconds since it was last heard, since its state was last heard, and since it was first.
    since_heard: f32,
    since_state: f32,
    age: f32,
    /// It wasn't heard lately when it showed (see `renew`): it's announced, and flashes while it's new.
    fresh: bool,
}

/// A threat as the scope shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct RwrMark {
    pub symbol: String,
    /// Off the nose (rad, + right), level.
    pub bearing: f32,
    /// Its ring: 0 the inner (tracks and launches), 1 the middle (lethal), 2 the outer.
    pub ring: u8,
    pub airborne: bool,
    pub state: ThreatState,
    /// First heard less than the spec's `new_time` ago.
    pub new: bool,
    /// The one that matters most.
    pub top: bool,
}

/// What the scope draws: the threats, most important first, and a clock for what flashes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RwrPicture {
    pub marks: Vec<RwrMark>,
    pub clock: f32,
}

pub struct Rwr {
    spec: RwrSpec,
    threats: Vec<Threat>,
    clock: f32,
    /// The tones playing, by the threat (its radar's node id) each is.
    voices: HashMap<String, SoundId>,
    /// When (on `clock`) each radar was last heard - kept `renew` after its threat's gone, so it isn't new again.
    last_heard: HashMap<String, f32>,
}

impl Rwr {
    pub fn new(spec: RwrSpec) -> Rwr {
        Rwr { spec, threats: Vec::new(), clock: 0.0, voices: HashMap::new(), last_heard: HashMap::new() }
    }

    /// The plane's, from its rwr.ron - none when it has none, or it doesn't load (said).
    pub fn load(plane: &str) -> Option<Rwr> {
        match RwrSpec::load(plane) {
            Ok(spec) => spec.map(Rwr::new),
            Err(error) => {
                eprintln!("{error}");
                None
            }
        }
    }

    /// `delta_time` (s) on, with what it heard this frame.
    pub fn update(&mut self, heard: &[Emission], delta_time: f32) {
        self.clock += delta_time;
        for threat in &mut self.threats {
            threat.since_heard += delta_time;
            threat.since_state += delta_time;
            threat.age += delta_time;
        }
        for emission in heard {
            let heard_lately = self.last_heard.get(&emission.source).is_some_and(|at| self.clock - at <= self.spec.renew);
            self.last_heard.insert(emission.source.clone(), self.clock);
            match self.threats.iter_mut().find(|threat| threat.source == emission.source) {
                Some(threat) => {
                    threat.position = emission.position;
                    threat.emitter = emission.emitter.clone();
                    threat.since_heard = 0.0;
                    // A track or launch held; a lower one heard only takes over once the higher's gone quiet
                    if emission.state >= threat.state || threat.since_state > STATE_HOLD {
                        threat.state = emission.state;
                        threat.since_state = 0.0;
                    } else if emission.state == threat.state {
                        threat.since_state = 0.0;
                    }
                }
                None => self.threats.push(Threat {
                    source: emission.source.clone(),
                    emitter: emission.emitter.clone(),
                    position: emission.position,
                    airborne: emission.airborne,
                    state: emission.state,
                    since_heard: 0.0,
                    since_state: 0.0,
                    age: 0.0,
                    fresh: !heard_lately,
                }),
            }
        }
        for threat in &mut self.threats {
            if threat.state > ThreatState::Search && threat.since_state > STATE_HOLD {
                threat.state = ThreatState::Search;
            }
        }
        let persist = self.spec.persist;
        self.threats.retain(|threat| threat.since_heard <= persist);
        let (clock, renew) = (self.clock, self.spec.renew);
        self.last_heard.retain(|_, at| clock - *at <= renew);
    }

    /// Everything off: a wreck's RWR, or the jet changing hands.
    pub fn clear(&mut self) {
        self.threats.clear();
        self.last_heard.clear();
    }

    /// What a threat sounds like now (see the module doc), `loudness` of the RWR's volume.
    fn tone_of(&self, threat: &Threat, loudness: f32) -> Tone {
        let sound = &self.spec.sound;
        let volume = sound.volume * loudness;
        let (chirp_hz, chirp_pulses, chirp_time) = if threat.airborne { sound.new_air_chirp } else { sound.new_ground_chirp };
        if threat.fresh && threat.age < chirp_time {
            return Tone::steady(chirp_hz).pulsing(chirp_pulses, 0.5).volume(volume);
        }
        let own = self.spec.tone(&threat.emitter);
        match threat.state {
            ThreatState::Launch => sound.launch.tone(volume),
            ThreatState::Track => Tone::steady(own.hz).pulsing(own.pulse_hz, sound.track_duty).volume(volume),
            ThreatState::Search if threat.fresh && threat.age < chirp_time + sound.new_burst => {
                Tone::steady(own.hz).pulsing(own.pulse_hz, sound.search_duty).volume(volume)
            }
            ThreatState::Search => Tone::silent(),
        }
    }

    /// The tones for the jet at `position`: the threats that matter most heard (see the module doc), the rest
    /// stopped. `on` false (not the player's jet, a wreck, the game paused): every one stopped. `volume`: the
    /// cockpit volume, 0..1, over the RWR's own.
    pub fn sound(&mut self, audio: &mut Audio, position: Vector3<f32>, on: bool, volume: f32) {
        // Only the ones with something to say: a radar that's only searching, announced, is silent
        let mut ranked: Vec<(usize, f32)> = if on {
            self.threats
                .iter()
                .enumerate()
                .filter(|(_, threat)| self.tone_of(threat, 1.0).volume > 0.0)
                .map(|(index, threat)| (index, self.priority(threat, position)))
                .collect()
        } else {
            Vec::new()
        };
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
        ranked.truncate(self.spec.sound.voices);
        let heard: Vec<(String, Tone)> = ranked
            .iter()
            .enumerate()
            .map(|(rank, (index, _))| {
                let threat = &self.threats[*index];
                let loudness = volume * if rank == 0 { 1.0 } else { self.spec.sound.others };
                (threat.source.clone(), self.tone_of(threat, loudness))
            })
            .collect();
        // Those no longer heard stop; the rest go on, changed, or start
        self.voices.retain(|source, id| {
            let keep = heard.iter().any(|(heard, _)| heard == source);
            if !keep {
                audio.stop(*id);
            }
            keep
        });
        for (source, tone) in heard {
            match self.voices.get(&source) {
                Some(id) => audio.set_tone(*id, tone),
                None => {
                    let id = audio.play_tone(tone).id();
                    self.voices.insert(source, id);
                }
            }
        }
    }

    fn priority(&self, threat: &Threat, own: Vector3<f32>) -> f32 {
        let lethality = self.spec.threat(&threat.emitter).lethality;
        let weight = match threat.state {
            ThreatState::Search => 1.0,
            ThreatState::Track => TRACK_WEIGHT,
            ThreatState::Launch => LAUNCH_WEIGHT,
        };
        let near = (1.0 - (threat.position - own).norm() / NEAR_RANGE).clamp(0.0, 1.0);
        lethality * weight + near * NEAR_BONUS
    }

    /// What the scope shows, for the jet at `position` turned `rotation` (its nose along -Z).
    pub fn picture(&self, position: Vector3<f32>, rotation: UnitQuaternion<f32>) -> RwrPicture {
        let mut ranked: Vec<(&Threat, f32)> = self.threats.iter().map(|threat| (threat, self.priority(threat, position))).collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
        let marks = ranked
            .into_iter()
            .take(self.spec.max_shown)
            .enumerate()
            .map(|(index, (threat, _))| {
                let spec = self.spec.threat(&threat.emitter);
                // Its bearing off the nose, level: across (+X right) and ahead (-Z)
                let seen = rotation.inverse() * (threat.position - position);
                let ring = if threat.state > ThreatState::Search {
                    0
                } else if spec.lethality >= LETHAL {
                    1
                } else {
                    2
                };
                RwrMark {
                    symbol: spec.symbol.clone(),
                    bearing: seen.x.atan2(-seen.z),
                    ring,
                    airborne: threat.airborne,
                    state: threat.state,
                    new: threat.fresh && threat.age < self.spec.new_time,
                    top: index == 0,
                }
            })
            .collect();
        RwrPicture { marks, clock: self.clock }
    }
}

/// What the jet `own` hears this frame among `nodes`: every radar with its beam on it, every SAM aimed at it, every
/// radar missile homing on it (see the module doc).
pub fn listen<'a>(own: &str, nodes: impl Iterator<Item = &'a Node>) -> Vec<Emission> {
    let mut heard: Vec<Emission> = Vec::new();
    let mut hear = |emission: Emission| match heard.iter_mut().find(|other| other.source == emission.source) {
        Some(other) => {
            if emission.state > other.state {
                *other = emission;
            }
        }
        None => heard.push(emission),
    };
    // Missiles last: they need to know who fired them
    let mut missiles: Vec<(Emission, String)> = Vec::new();
    let mut emitters: HashMap<String, (String, Vector3<f32>, bool)> = HashMap::new();
    for node in nodes {
        if node.id == own {
            continue;
        }
        let Some(position) = node.get_property::<Transform3D>().map(|transform| transform.position) else { continue };
        let Some(emitter) = emitter_of(node) else { continue };
        let (signal, airborne) = (emitter.signal(), emitter.airborne());
        emitters.insert(node.id.clone(), (signal.clone(), position, airborne));
        let Some(state) = emitter.on(own, &node.id) else { continue };
        let emission = Emission { source: node.id.clone(), emitter: signal, position, airborne, state };
        match emitter.launcher() {
            Some(launcher) => missiles.push((emission, launcher.to_owned())),
            None => hear(emission),
        }
    }
    // A launch: heard as its launcher's radar, where the launcher is - else as the missile itself
    for (emission, shooter) in missiles {
        let emission = match emitters.get(&shooter) {
            Some((emitter, position, airborne)) => {
                Emission { source: shooter, emitter: emitter.clone(), position: *position, airborne: *airborne, ..emission }
            }
            None => emission,
        };
        hear(emission);
    }
    heard
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> RwrSpec {
        ron::from_str(
            r#"(
                persist: 4.0,
                new_time: 2.0,
                threats: {
                    "f16": (symbol: "16", lethality: 0.6, tone: Some((hz: 1200.0, pulse_hz: 12.0))),
                    "ground-search": (symbol: "R", lethality: 0.2),
                },
                unknown: (symbol: "U", lethality: 0.3),
            )"#,
        )
        .unwrap()
    }

    fn emission(source: &str, emitter: &str, position: Vector3<f32>, state: ThreatState) -> Emission {
        Emission { source: source.into(), emitter: emitter.into(), position, airborne: emitter == "f16", state }
    }

    #[test]
    fn the_f16s_rwr_ron_loads() {
        let spec = RwrSpec::load("f16").unwrap().unwrap();
        assert!(spec.threats.contains_key("f16"));
        assert!(spec.threats.contains_key(GROUND_SEARCH));
        assert!(spec.threats.contains_key(SAM_FIRE_CONTROL));
    }

    #[test]
    fn a_threat_sits_on_its_bearing_and_the_one_tracking_matters_most() {
        let mut rwr = Rwr::new(spec());
        // A search radar dead ahead, a fighter off the right wing locked on
        rwr.update(
            &[
                emission("radar", GROUND_SEARCH, Vector3::new(0.0, 0.0, -20_000.0), ThreatState::Search),
                emission("bandit", "f16", Vector3::new(30_000.0, 0.0, 0.0), ThreatState::Track),
            ],
            0.1,
        );
        let picture = rwr.picture(Vector3::zeros(), UnitQuaternion::identity());
        assert_eq!(picture.marks.len(), 2);
        let top = &picture.marks[0];
        assert_eq!((top.symbol.as_str(), top.ring, top.top, top.airborne), ("16", 0, true, true));
        assert!((top.bearing - std::f32::consts::FRAC_PI_2).abs() < 1e-3, "off the right wing");
        let search = &picture.marks[1];
        assert_eq!((search.symbol.as_str(), search.ring, search.top), ("R", 2, false));
        assert!(search.bearing.abs() < 1e-3, "dead ahead");
        assert!(search.new);
    }

    #[test]
    fn a_track_not_heard_again_steps_back_to_search_and_a_quiet_radar_goes() {
        let mut rwr = Rwr::new(spec());
        let at = Vector3::new(0.0, 0.0, -10_000.0);
        rwr.update(&[emission("bandit", "f16", at, ThreatState::Track)], 0.1);
        // Only searched again: the lock's held a moment, then it's a search
        rwr.update(&[emission("bandit", "f16", at, ThreatState::Search)], 0.5);
        assert_eq!(rwr.threats[0].state, ThreatState::Track);
        rwr.update(&[emission("bandit", "f16", at, ThreatState::Search)], 0.8);
        assert_eq!(rwr.threats[0].state, ThreatState::Search);
        // Heard no more: still there for `persist`, then gone, and no longer new
        rwr.update(&[], 3.0);
        assert_eq!(rwr.threats.len(), 1);
        assert!(!rwr.picture(Vector3::zeros(), UnitQuaternion::identity()).marks[0].new);
        rwr.update(&[], 1.5);
        assert!(rwr.threats.is_empty());
    }

    #[test]
    fn each_threat_sounds_its_own_and_a_launch_beeps() {
        let mut rwr = Rwr::new(spec());
        let at = Vector3::new(0.0, 0.0, -10_000.0);
        rwr.update(&[emission("bandit", "f16", at, ThreatState::Search)], 0.1);
        // New: the chirp - high, it's in the air
        let chirp = rwr.tone_of(&rwr.threats[0], 1.0);
        assert_eq!(chirp.pitch.0, rwr.spec.sound.new_air_chirp.0);
        // Past it: its own tone while its beam's on, silent between passes
        rwr.update(&[emission("bandit", "f16", at, ThreatState::Search)], 0.5);
        let search = rwr.tone_of(&rwr.threats[0], 1.0);
        assert_eq!((search.pitch.0, search.pulse_hz), (1200.0, 12.0));
        assert!(search.volume > 0.0);
        // Announced: from then on its passes are silent
        rwr.update(&[emission("bandit", "f16", at, ThreatState::Search)], 1.0);
        assert_eq!(rwr.tone_of(&rwr.threats[0], 1.0).volume, 0.0);
        // Locking on: its pulses while it holds
        rwr.update(&[emission("bandit", "f16", at, ThreatState::Track)], 0.1);
        let track = rwr.tone_of(&rwr.threats[0], 1.0);
        assert_eq!(track.pitch.0, 1200.0);
        assert!(track.volume > 0.0);
        // Launching: high beeps of one pitch, whatever its own tone
        rwr.update(&[emission("bandit", "f16", at, ThreatState::Launch)], 0.1);
        let launch = rwr.tone_of(&rwr.threats[0], 1.0);
        assert_eq!((launch.pitch, launch.pulse_hz, launch.alternate_hz), ((2500.0, 2500.0), 10.0, 0.0));
        // Set to warble: two pitches
        rwr.spec.sound.launch = LaunchSound::Warble { low: 800.0, high: 1600.0, rate: 8.0 };
        let warble = rwr.tone_of(&rwr.threats[0], 1.0);
        assert_eq!(warble.pitch, (800.0, 1600.0));
        assert!(warble.alternate_hz > 0.0);
        // One on the ground: its chirp low; and one it doesn't give a tone: the default
        rwr.update(&[emission("radar", GROUND_SEARCH, at, ThreatState::Search)], 0.1);
        let radar = rwr.threats.iter().find(|threat| threat.source == "radar").unwrap();
        assert_eq!(rwr.tone_of(radar, 1.0).pitch.0, rwr.spec.sound.new_ground_chirp.0);
        assert_eq!(rwr.spec.tone(&radar.emitter), ToneSpec::default());
    }

    #[test]
    fn a_radar_back_after_a_while_away_is_not_new_again() {
        let mut rwr = Rwr::new(spec());
        let at = Vector3::new(0.0, 0.0, -10_000.0);
        rwr.update(&[emission("bandit", "f16", at, ThreatState::Search)], 0.1);
        // Quiet past `persist`: gone from the scope
        rwr.update(&[], 5.0);
        assert!(rwr.threats.is_empty());
        // Its beam comes round again: back on the scope, but known - no chirp, no flashing
        rwr.update(&[emission("bandit", "f16", at, ThreatState::Search)], 0.1);
        assert_eq!(rwr.tone_of(&rwr.threats[0], 1.0).volume, 0.0);
        assert!(!rwr.picture(Vector3::zeros(), UnitQuaternion::identity()).marks[0].new);
        // Away longer than `renew`: new again
        rwr.update(&[], 5.0);
        rwr.update(&[], 30.0);
        rwr.update(&[emission("bandit", "f16", at, ThreatState::Search)], 0.1);
        assert_eq!(rwr.tone_of(&rwr.threats[0], 1.0).pitch.0, rwr.spec.sound.new_air_chirp.0);
    }

    #[test]
    fn an_emitter_it_doesnt_know_shows_as_unknown() {
        let mut rwr = Rwr::new(spec());
        rwr.update(&[emission("odd", "XYZ", Vector3::new(0.0, 0.0, 5_000.0), ThreatState::Search)], 0.1);
        let mark = &rwr.picture(Vector3::zeros(), UnitQuaternion::identity()).marks[0];
        assert_eq!(mark.symbol, "U");
        assert!((mark.bearing.abs() - std::f32::consts::PI).abs() < 1e-3, "behind");
    }
}
