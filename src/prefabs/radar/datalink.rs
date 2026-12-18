/*
    The datalink: what every sensor on a side has found, shared with everyone on that side - not live, but in
    messages, each radar sending what it holds every so often.

    - Every radar on the link (the ground search radars, every aircraft's radar) has its own turn to send: one
      message every `GROUND_INTERVAL` or `AIR_INTERVAL` seconds, its first turn staggered by its id so they don't
      all send at once. A message is every contact it holds at that moment: where it was last painted, its
      velocity, how old that paint was.
    - Between messages nothing moves: a track on the link stays where it was reported until someone reports it
      again. It ages meanwhile, so whoever reads it can tell how stale it is (and guess where it is now with
      `predicted`).
    - The same target from several radars is one track: whichever paint is freshest, and who has reported it
      lately (`reporters`).
    - Nobody reports a track for `STALE_TIME`: it's dropped. A radar that loses a target stops sending it, so it
      lingers that long first.

    The play scene keeps one `Datalink` as a property on the airspace node and feeds it each frame
    (`Datalink::update`) with every radar's contacts; it only takes a radar's when its turn comes. It reaches the
    whole coalition, however far away.

    A jet's radar shows the link's tracks next to its own contacts (see airborne.rs and scope.rs): where they were
    reported, their altitude, how old they are, and whether a ground radar or another aircraft sent them.
*/

use std::collections::HashMap;

use nalgebra::Vector3;

use super::contacts::SensorTrack;
use crate::scenes::play::battleground::battleground::Coalition;

/// How often (s) a ground radar sends what it holds.
pub const GROUND_INTERVAL: f32 = 6.0;
/// How often (s) an aircraft sends what its radar holds.
pub const AIR_INTERVAL: f32 = 3.0;
/// How long (s) a track stays on the link with nobody reporting it.
pub const STALE_TIME: f32 = 15.0;

/// What reported a track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKind {
    /// A ground radar.
    Ground,
    /// Another aircraft's radar.
    Air,
}

impl SourceKind {
    /// Its mark on the radar's picture.
    pub fn letter(self) -> &'static str {
        match self {
            SourceKind::Ground => "G",
            SourceKind::Air => "A",
        }
    }

    /// How often (s) a radar of this kind sends a message.
    pub fn interval(self) -> f32 {
        match self {
            SourceKind::Ground => GROUND_INTERVAL,
            SourceKind::Air => AIR_INTERVAL,
        }
    }
}

/// A track on the datalink.
#[derive(Clone, Debug)]
pub struct LinkTrack {
    /// The freshest report of it (its `source` the radar that sent it). Its `age` keeps growing until the next.
    pub track: SensorTrack,
    pub kind: SourceKind,
    /// Where the radar that sent it was when it sent it.
    pub source_position: Vector3<f32>,
    /// How many radars have reported it lately.
    pub reporters: u32,
    /// Seconds since the last message about it arrived.
    pub since_report: f32,
    /// Who has reported it, and how long ago (s).
    heard: Vec<(String, f32)>,
}

impl LinkTrack {
    /// Where it should be now: the report moved on by its velocity since it was painted.
    pub fn predicted(&self) -> Vector3<f32> {
        self.track.position + self.track.velocity * self.track.age
    }
}

/// One radar's contacts this frame - sent only on its turn.
pub struct Report {
    /// The radar's node id: its turn to send is kept by it.
    pub source: String,
    pub coalition: Coalition,
    pub kind: SourceKind,
    pub source_position: Vector3<f32>,
    pub tracks: Vec<SensorTrack>,
}

/// Every coalition's shared picture, and when each radar next sends.
#[derive(Clone, Debug, Default)]
pub struct Datalink {
    sides: Vec<(Coalition, Vec<LinkTrack>)>,
    /// Seconds until each radar's next message, by its node id.
    turns: HashMap<String, f32>,
}

impl Datalink {
    /// `delta_time` (s) passes: every track ages, those nobody reported for `STALE_TIME` go, and every radar in
    /// `reports` whose turn it is sends its contacts. A radar no longer reporting loses its turn.
    pub fn update(&mut self, delta_time: f32, reports: Vec<Report>) {
        for (_, side) in &mut self.sides {
            for known in side.iter_mut() {
                known.track.age += delta_time;
                known.since_report += delta_time;
                for (_, since) in &mut known.heard {
                    *since += delta_time;
                }
                known.heard.retain(|(_, since)| *since < STALE_TIME);
                known.reporters = known.heard.len() as u32;
            }
            side.retain(|known| known.since_report < STALE_TIME);
        }
        self.turns.retain(|source, _| reports.iter().any(|report| &report.source == source));

        for report in reports {
            let interval = report.kind.interval();
            let turn = self
                .turns
                .entry(report.source.clone())
                .or_insert_with(|| first_turn(&report.source, interval));
            *turn -= delta_time;
            if *turn > 0.0 {
                continue;
            }
            *turn = (*turn + interval).max(0.0);
            self.receive(report);
        }
    }

    /// A message from a radar: each of its contacts onto its side's picture.
    fn receive(&mut self, report: Report) {
        let side = match self.sides.iter().position(|(coalition, _)| *coalition == report.coalition) {
            Some(index) => &mut self.sides[index].1,
            None => {
                self.sides.push((report.coalition, Vec::new()));
                &mut self.sides.last_mut().expect("just pushed").1
            }
        };
        for track in report.tracks {
            match side.iter_mut().find(|known| known.track.id == track.id) {
                Some(known) => {
                    match known.heard.iter_mut().find(|(source, _)| *source == report.source) {
                        Some((_, since)) => *since = 0.0,
                        None => known.heard.push((report.source.clone(), 0.0)),
                    }
                    known.reporters = known.heard.len() as u32;
                    // A fresher paint than the one it has, or the same radar again: this one
                    if track.age < known.track.age || known.track.source == report.source {
                        known.track = track;
                        known.kind = report.kind;
                        known.source_position = report.source_position;
                        known.since_report = 0.0;
                    }
                }
                None => side.push(LinkTrack {
                    track,
                    kind: report.kind,
                    source_position: report.source_position,
                    reporters: 1,
                    since_report: 0.0,
                    heard: vec![(report.source.clone(), 0.0)],
                }),
            }
        }
    }

    /// Everything `coalition` shares.
    pub fn tracks(&self, coalition: Coalition) -> &[LinkTrack] {
        self.sides
            .iter()
            .find(|(side, _)| *side == coalition)
            .map_or(&[], |(_, tracks)| tracks.as_slice())
    }

    /// The floating origin moved: what was reported moves with it.
    pub fn shift(&mut self, shift: Vector3<f32>) {
        for (_, side) in &mut self.sides {
            for known in side.iter_mut() {
                known.track.position += shift;
                known.source_position += shift;
            }
        }
    }
}

/// How long (s) a new radar waits for its first turn: somewhere in its first interval, the same every time for
/// the same id, so radars that come up together don't all send together.
fn first_turn(source: &str, interval: f32) -> f32 {
    // FNV-1a: a cheap hash that's the same on every run
    let hash = source
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| (hash ^ byte as u64).wrapping_mul(0x0100_0000_01b3));
    (hash % 1000) as f32 / 1000.0 * interval
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: f32 = 0.1;

    fn track(id: &str, source: &str, x: f32, age: f32) -> SensorTrack {
        SensorTrack {
            id: id.into(),
            position: Vector3::new(x, 0.0, 0.0),
            velocity: Vector3::new(100.0, 0.0, 0.0),
            age,
            closure: 0.0,
            quality: 1.0,
            coalition: Some(Coalition::Red),
            source: source.into(),
        }
    }

    fn report(source: &str, kind: SourceKind, tracks: Vec<SensorTrack>) -> Report {
        Report { source: source.into(), coalition: Coalition::Blue, kind, source_position: Vector3::zeros(), tracks }
    }

    /// Runs `seconds` with the same reports every step.
    fn run(link: &mut Datalink, seconds: f32, reports: impl Fn() -> Vec<Report>) {
        for _ in 0..(seconds / STEP).round() as u32 {
            link.update(STEP, reports());
        }
    }

    #[test]
    fn a_radar_sends_on_its_turn_not_every_frame() {
        let mut link = Datalink::default();
        // The target moves on every frame, but the link only hears of it every AIR_INTERVAL
        let mut x = 0.0;
        let mut positions = Vec::new();
        for _ in 0..(4.0 * AIR_INTERVAL / STEP) as u32 {
            x += 10.0;
            link.update(STEP, vec![report("viper", SourceKind::Air, vec![track("bandit", "viper", x, 0.0)])]);
            if let Some(known) = link.tracks(Coalition::Blue).first() {
                if positions.last() != Some(&known.track.position.x) {
                    positions.push(known.track.position.x);
                }
            }
        }
        assert!((3..=5).contains(&positions.len()), "heard {} times: {positions:?}", positions.len());
        // Each message AIR_INTERVAL after the one before
        for pair in positions.windows(2) {
            assert!(((pair[1] - pair[0]) - AIR_INTERVAL / STEP * 10.0).abs() < 11.0, "{positions:?}");
        }
    }

    #[test]
    fn the_same_target_from_two_radars_is_one_track_the_freshest() {
        let mut link = Datalink::default();
        run(&mut link, GROUND_INTERVAL + STEP, || {
            vec![
                report("sentinel", SourceKind::Ground, vec![track("bandit", "sentinel", 0.0, 1.5)]),
                report("viper", SourceKind::Air, vec![track("bandit", "viper", 0.0, 0.2), track("other", "viper", 0.0, 0.0)]),
            ]
        });
        let blue = link.tracks(Coalition::Blue);
        assert_eq!(blue.len(), 2);
        let bandit = blue.iter().find(|known| known.track.id == "bandit").unwrap();
        assert_eq!(bandit.track.source, "viper");
        assert_eq!(bandit.kind, SourceKind::Air);
        assert_eq!(bandit.reporters, 2);
        // It ages until the next message, and predicted moves it on by its velocity meanwhile
        assert!(bandit.track.age >= 0.2 && bandit.track.age < 0.2 + AIR_INTERVAL + STEP);
        assert!((bandit.predicted().x - bandit.track.age * 100.0).abs() < 1e-2);
    }

    #[test]
    fn a_track_nobody_reports_goes_stale() {
        let mut link = Datalink::default();
        run(&mut link, AIR_INTERVAL + STEP, || vec![report("viper", SourceKind::Air, vec![track("bandit", "viper", 0.0, 0.0)])]);
        assert_eq!(link.tracks(Coalition::Blue).len(), 1);
        // The radar lost it: it lingers, then goes
        run(&mut link, STALE_TIME - AIR_INTERVAL - 1.0, || vec![report("viper", SourceKind::Air, vec![])]);
        assert_eq!(link.tracks(Coalition::Blue).len(), 1, "lingers");
        run(&mut link, AIR_INTERVAL + 2.0, || vec![report("viper", SourceKind::Air, vec![])]);
        assert!(link.tracks(Coalition::Blue).is_empty());
    }

    #[test]
    fn each_side_only_gets_its_own() {
        let mut link = Datalink::default();
        run(&mut link, GROUND_INTERVAL + STEP, || {
            vec![Report {
                source: "sentinel".into(),
                coalition: Coalition::Red,
                kind: SourceKind::Ground,
                source_position: Vector3::zeros(),
                tracks: vec![track("viper", "sentinel", 0.0, 0.0)],
            }]
        });
        assert!(link.tracks(Coalition::Blue).is_empty());
        assert_eq!(link.tracks(Coalition::Red).len(), 1);
    }

    #[test]
    fn radars_take_different_turns() {
        let turns: Vec<f32> = ["sentinel", "viper 1", "viper 2", "hawk"].iter().map(|id| first_turn(id, AIR_INTERVAL)).collect();
        assert!(turns.iter().all(|turn| (0.0..AIR_INTERVAL).contains(turn)));
        assert!(turns.windows(2).any(|pair| (pair[0] - pair[1]).abs() > 0.1));
    }
}
