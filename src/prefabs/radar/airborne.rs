/*
    The jet's radar: an antenna in the nose that doesn't spin round but sweeps a box of sky in front of it.

    Read from the plane's `assets/planes/<plane>/radar.ron` (see `RadarSpec`): where it's mounted and which way it
    points, how far the antenna turns (the gimbal), its range, its beam, how fast it sweeps, the search scans the
    pilot steps through (how wide, how many bars) and the range scales.

    Search (the only mode yet): the beam runs a raster (scan.rs) - back and forth across the scan, one bar a sweep.
    A wide scan covers more sky but comes back to each contact less often (its frame time), a narrow one refreshes
    fast. Each frame every aircraft in the airspace is tried, in this order:
    1. within the radar's range;
    2. inside the slice of sky the beam swept this frame;
    3. not hidden: the ground or anything else between the nose and it (line of sight);
    4. not in the notch: looking down at it (the ground behind it, within range), a pulse-doppler radar only tells
       a target from the ground's echo by how fast it moves toward or away from it - flying across the beam
       (beaming), slower than `notch_speed` along the line of sight, it's lost in the clutter.
    What passes is painted (contacts.rs): a contact, identified by its IFF on the next frame, its velocity from two
    paints, dropped after missing three frames.

    The cursor: what the pilot points with, a bearing and a range on the radar's top-down picture (the B-scope),
    moved by the four radar_cursor actions - keys, or an analog axis bound to them, the further it's pushed the
    faster. The search scan's middle follows its bearing (so a narrow scan is aimed with it); pushed past the top
    of the picture it steps the range scale up, past the bottom down. The held contact under it (within
    `capture` of the picture) is the designated one - what a lock will take.

    Real measurements: a paint is never exactly where the target is (measure.rs - range and angle errors that grow
    with the distance, the closure from the doppler), and the contact table smooths the paints into a track
    (position, velocity) that settles over a few paints. Each contact keeps its trail of raw paints, its closure,
    and how good its track is; the designated one's details (speed, heading, closure, aspect) are on the picture.

    The datalink (datalink.rs): what the rest of the coalition's radars hold is handed to it each frame
    (`set_link`) and shown with its own contacts - where each was last reported, its altitude, its age, who sent it.

    F5's aircraft radars view draws all of it: the gimbal's limit, the scan's box and bars, the beam, the contacts with
    their velocity, what the beam passed over but couldn't paint (masked by the ground, notched), the cursor; and
    the B-scope in a corner of the screen (scope.rs).
*/

use std::path::Path;

use nalgebra::{UnitQuaternion, Vector3};
use pankarta_software::prelude::*;
use serde::Deserialize;

use super::contacts::{ContactTable, SensorTrack, CONTACT_FADE};
use super::datalink::{LinkTrack, SourceKind};
use super::measure::{self, NoiseSpec};
use rand::{rngs::StdRng, SeedableRng};
use super::scan::{self, Raster};
use super::{identity_color, AIRCRAFT_RADAR_GIZMOS};
use crate::prefabs::ground_unit::air_defense::sam::link_line;
use crate::scenes::play::battleground::battleground::Coalition;

/// The radar's child node on the aircraft: where the antenna is, and which way it points with no deflection.
pub const RADAR_NODE: &str = "radar";
/// How fast (deg/s) the pilot moves the scan up or down, if the plane's radar.ron doesn't say.
const DEFAULT_ELEVATION_RATE: f32 = 60.0;
/// How far (of 0..1) the elevation lever moves before it counts as moved - under it, the keys keep the scan.
const ELEVATION_LEVER_MOVED: f32 = 0.002;
/// Sweeps in a row the locked contact can be missed before the lock goes.
const LOCK_LOST_PULSES: u32 = 2;
/// How wide the debug view's lines are (m), floored at a couple of pixels far away.
const LINE_WIDTH: f32 = 0.4;
/// How long (s) of its velocity each contact's velocity line is in the debug view.
const VELOCITY_LINE: f32 = 5.0;
/// The gimbal limit's circle and the scan box's edges, in pieces.
const CIRCLE_PIECES: usize = 48;
const EDGE_PIECES: usize = 12;

const GIMBAL_COLOR: [f32; 4] = [0.6, 0.6, 0.6, 0.35];
const SCAN_COLOR: [f32; 4] = [0.2, 1.0, 0.4, 0.8];
const BAR_COLOR: [f32; 4] = [0.2, 1.0, 0.4, 0.25];
const BEAM_COLOR: [f32; 4] = [1.0, 0.55, 0.1, 1.0];
const NOTCHED_COLOR: [f32; 3] = [1.0, 0.2, 1.0];
const HIDDEN_COLOR: [f32; 3] = [0.5, 0.5, 0.5];
const CURSOR_COLOR: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const LINK_COLOR: [f32; 3] = [0.3, 0.9, 1.0];
const METERS_PER_SECOND_TO_KNOTS: f32 = 1.943_84;
const FEET_PER_METER: f32 = 3.280_84;

#[derive(Clone, Debug, Deserialize)]
pub struct MountSpec {
    /// Where the antenna is, in the aircraft's frame (m; the nose is -Z).
    pub position: [f32; 3],
    /// Which way it points with no deflection, in the aircraft's frame - its boresight.
    pub direction: [f32; 3],
}

/// One of the search scans the pilot steps through.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct ScanSpec {
    /// How far either side of the scan's center the beam sweeps (deg): 60 is ±60.
    pub azimuth_deg: f32,
    pub bars: u32,
}

/// How the cursor moves.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct CursorSpec {
    /// Across, pushed all the way (deg/s).
    #[serde(default = "default_cursor_bearing_rate")]
    pub bearing_rate_deg: f32,
    /// Up and down, pushed all the way (range scales a second: 0.5 crosses the picture in 2 s, whatever the scale).
    #[serde(default = "default_cursor_range_rate")]
    pub range_rate: f32,
    /// How close to a contact it has to be to designate it, as a share of the picture's size.
    #[serde(default = "default_cursor_capture")]
    pub capture: f32,
}

impl Default for CursorSpec {
    fn default() -> Self {
        CursorSpec {
            bearing_rate_deg: default_cursor_bearing_rate(),
            range_rate: default_cursor_range_rate(),
            capture: default_cursor_capture(),
        }
    }
}

fn default_cursor_bearing_rate() -> f32 {
    40.0
}
fn default_cursor_range_rate() -> f32 {
    0.5
}
fn default_cursor_capture() -> f32 {
    0.06
}

/// What a plane's radar.ron holds.
#[derive(Clone, Debug, Deserialize)]
pub struct RadarSpec {
    pub mount: MountSpec,
    /// How far off the boresight the antenna can look (deg) - the whole scan stays inside it.
    pub gimbal_deg: f32,
    /// How far it sees (m).
    pub range: f32,
    /// The beam's width and height (deg).
    pub beam_deg: (f32, f32),
    /// How fast the beam sweeps across (deg/s).
    pub sweep_speed_deg: f32,
    /// How far apart the bars are (deg).
    pub bar_spacing_deg: f32,
    /// The search scans, the first one at start.
    pub search: Vec<ScanSpec>,
    /// The range scales (km) - what the scan is drawn out to (and later what the radar display shows).
    pub ranges_km: Vec<f32>,
    /// Looking down, slower than this (m/s) toward or away from the radar is lost in the ground's echo - 0: no
    /// notch.
    #[serde(default)]
    pub notch_speed: f32,
    /// How fast the pilot moves the scan up or down (deg/s).
    #[serde(default = "default_elevation_rate")]
    pub elevation_rate_deg: f32,
    #[serde(default)]
    pub cursor: CursorSpec,
    /// How far off its measurements are.
    #[serde(default)]
    pub noise: NoiseSpec,
}

fn default_elevation_rate() -> f32 {
    DEFAULT_ELEVATION_RATE
}

impl RadarSpec {
    /// The plane `plane`'s radar (`assets/planes/<plane>/radar.ron`), its numbers checked.
    pub fn load(plane: &str) -> Result<RadarSpec, String> {
        let path = Path::new("assets/planes").join(plane).join("radar.ron");
        let text = std::fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        RadarSpec::parse(&text).map_err(|error| format!("{}: {error}", path.display()))
    }

    pub fn parse(text: &str) -> Result<RadarSpec, String> {
        let spec: RadarSpec = ron::from_str(text).map_err(|error| error.to_string())?;
        spec.check()?;
        Ok(spec)
    }

    fn check(&self) -> Result<(), String> {
        let positive = |value: f32, what: &str| {
            if value > 0.0 {
                Ok(())
            } else {
                Err(format!("{what} has to be more than 0 (it's {value})"))
            }
        };
        positive(self.gimbal_deg, "gimbal_deg")?;
        positive(self.range, "range")?;
        positive(self.beam_deg.0, "beam_deg's width")?;
        positive(self.beam_deg.1, "beam_deg's height")?;
        positive(self.sweep_speed_deg, "sweep_speed_deg")?;
        if self.search.is_empty() {
            return Err("search needs at least one scan".into());
        }
        for scan in &self.search {
            positive(scan.azimuth_deg, "a scan's azimuth_deg")?;
            if scan.bars == 0 {
                return Err("a scan needs at least one bar".into());
            }
        }
        if self.ranges_km.is_empty() {
            return Err("ranges_km needs at least one range".into());
        }
        let direction = Vector3::from(self.mount.direction);
        if direction.norm() < 1e-3 || direction.normalize().y.abs() > 0.99 {
            return Err("mount.direction can't be zero or straight up or down".into());
        }
        Ok(())
    }

    /// Where the antenna is and how it's turned on the aircraft: its +Z along the boresight.
    pub fn mount_local(&self) -> (Vector3<f32>, UnitQuaternion<f32>) {
        let direction = Vector3::from(self.mount.direction).normalize();
        (Vector3::from(self.mount.position), UnitQuaternion::face_towards(&direction, &Vector3::y()))
    }
}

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

/// The radar's controls this frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct RadarInput {
    /// The next search scan (width and bars).
    pub next_scan: bool,
    /// The next range scale.
    pub next_range: bool,
    /// Moving the scan up (+1) or down (-1).
    pub elevation: f32,
    /// An elevation lever (an axis read as a position, 0 bottom to 1 top): where it is, the scan is - its whole
    /// travel the scan's, bottom of the gimbal to the top. None: no lever bound.
    pub elevation_lever: Option<f32>,
    /// Moving the cursor: right (+) or left, and up the picture - farther - (+) or down, -1..1 each.
    pub cursor: (f32, f32),
}

/// The cursor on the B-scope.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cursor {
    /// Off the boresight (rad), + to the right.
    pub bearing: f32,
    /// How far out (m), 0 at the bottom of the picture.
    pub range: f32,
}

/// The radar's top-down picture (B-scope): bearing across (rad, + right), range up (m).
pub struct Picture {
    pub gimbal: f32,
    /// The range scale: the top of the picture (m).
    pub range: f32,
    /// The scan's left and right edges (bearing, rad).
    pub scan: (f32, f32),
    /// Where the beam is (bearing, rad).
    pub beam: f32,
    /// How high the beam points (rad, + up from the boresight).
    pub elevation: f32,
    /// The search scan: how far each way it sweeps (degrees), and how many bars.
    pub search: (f32, u32),
    pub cursor: Cursor,
    /// Altitudes (m) the scan's top and bottom reach at the cursor's range.
    pub cover: (f32, f32),
    pub contacts: Vec<PictureContact>,
    /// The datalink's tracks it doesn't hold itself.
    pub link: Vec<PictureLink>,
    /// The designated contact's details, a line each - none: nothing designated.
    pub designated: Option<Vec<String>>,
    /// What it passed over and couldn't paint: bearing, range, why, how faded (1 new .. 0 gone).
    pub refused: Vec<(f32, f32, Refused, f32)>,
    pub status: String,
}

pub struct PictureContact {
    /// What it is (its node's id): what a mark on it (the HSD's) follows.
    pub id: String,
    pub bearing: f32,
    pub range: f32,
    pub identity: super::Identity,
    /// 1 just painted (or missed a pulse) .. 0 faded.
    pub fade: f32,
    pub held: bool,
    pub designated: bool,
    /// The radar's locked on it.
    pub locked: bool,
    /// m above the sea.
    pub altitude: f32,
    /// Its velocity on the picture (m/s): across (+ right) and along the boresight (+ away).
    pub heading: (f32, f32),
}

/// A datalink track on the picture, where it was last reported.
pub struct PictureLink {
    /// What it is (its node's id).
    pub id: String,
    pub bearing: f32,
    pub range: f32,
    pub coalition: Option<Coalition>,
    pub altitude: f32,
    pub heading: (f32, f32),
    pub kind: SourceKind,
    /// Seconds since the paint it was reported from.
    pub age: f32,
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

#[derive(Clone, Debug)]
pub struct AircraftRadar {
    pub spec: RadarSpec,
    raster: Raster,
    /// Which of the spec's search scans and range scales it's on.
    scan: usize,
    range: usize,
    contacts: ContactTable,
    refused: Vec<(String, Refusal)>,
    pub cursor: Cursor,
    /// Where the antenna was and the sea's height at the last scan - what the B-scope is drawn from.
    last_scan: Option<(MountPose, f32)>,
    /// The datalink's tracks this frame: the rest of the coalition's.
    link: Vec<LinkTrack>,
    /// Draws its measurements' noise.
    rng: StdRng,
    /// The contact it's locked on (see `lock`), by id.
    locked: Option<String>,
    /// Where the elevation lever was when it last moved the scan.
    elevation_lever: Option<f32>,
}

impl AircraftRadar {
    pub fn new(spec: RadarSpec) -> AircraftRadar {
        let first = spec.search[0];
        let raster = Raster::new(
            first.azimuth_deg.to_radians(),
            first.bars,
            spec.bar_spacing_deg.to_radians(),
            spec.sweep_speed_deg.to_radians(),
            (spec.beam_deg.0.to_radians(), spec.beam_deg.1.to_radians()),
        );
        let mut radar = AircraftRadar {
            spec,
            raster,
            scan: 0,
            range: 0,
            contacts: ContactTable::default(),
            refused: Vec::new(),
            cursor: Cursor { bearing: 0.0, range: 0.0 },
            last_scan: None,
            link: Vec::new(),
            rng: StdRng::from_entropy(),
            locked: None,
            elevation_lever: None,
        };
        radar.cursor.range = radar.display_range() / 2.0;
        radar.raster.keep_inside(radar.gimbal());
        radar
    }

    /// The plane `plane`'s radar, from its radar.ron.
    pub fn load(plane: &str) -> Result<AircraftRadar, String> {
        RadarSpec::load(plane).map(AircraftRadar::new)
    }

    /// Its child node on the aircraft, at the mount.
    pub fn mount_node(&self) -> Node {
        let (position, rotation) = self.spec.mount_local();
        Node::new(RADAR_NODE).with_property(Transform3D {
            position,
            rotation,
            ..Default::default()
        })
    }

    fn gimbal(&self) -> f32 {
        self.spec.gimbal_deg.to_radians()
    }

    /// The range scale it's on (m).
    pub fn display_range(&self) -> f32 {
        self.spec.ranges_km[self.range] * 1000.0
    }

    /// What it's doing, for the debug view: mode, scan, bars, range scale and how often it comes round.
    pub fn status(&self) -> String {
        let scan = self.spec.search[self.scan];
        format!(
            "RWS ±{:.0}° {}B  {:.0} km  frame {:.1} s",
            scan.azimuth_deg,
            scan.bars,
            self.spec.ranges_km[self.range],
            self.raster.frame_time()
        )
    }

    /// Every contact it holds, as tracks from `source` (the aircraft's node id).
    pub fn tracks(&self, source: &str) -> Vec<SensorTrack> {
        self.contacts.tracks(source)
    }

    /// What the B-scope draws (scope.rs): none before its first scan.
    pub fn picture(&self) -> Option<Picture> {
        let (mount, sea_level) = self.last_scan?;
        let place = |position: Vector3<f32>| Self::bearing_range(&mount, position);
        let designated = self.designated();
        let (beam_az, beam_el) = self.raster.beam_angles();
        let search = self.spec.search[self.scan];
        let (_, up) = self.raster.extent();
        let center_el = self.raster.center.1;
        Some(Picture {
            gimbal: self.gimbal(),
            range: self.display_range(),
            scan: (-self.raster.center.0 - self.raster.half_width, -self.raster.center.0 + self.raster.half_width),
            beam: -beam_az,
            elevation: beam_el,
            search: (search.azimuth_deg, search.bars),
            cursor: self.cursor,
            // How high the scan reaches at the cursor's range: the altitudes of its top and bottom edges
            cover: (
                mount.position.y - sea_level + self.cursor.range * (center_el + up).sin(),
                mount.position.y - sea_level + self.cursor.range * (center_el - up).sin(),
            ),
            contacts: self
                .contacts
                .iter()
                .map(|(id, contact)| {
                    let (bearing, range) = place(contact.position);
                    PictureContact {
                        id: id.clone(),
                        bearing,
                        range,
                        identity: contact.identity,
                        fade: 1.0 - contact.since_flash / CONTACT_FADE,
                        held: contact.held(),
                        designated: designated == Some(id.as_str()),
                        locked: self.locked.as_deref() == Some(id.as_str()),
                        altitude: contact.position.y - sea_level,
                        heading: on_picture(&mount, contact.velocity),
                    }
                })
                .collect(),
            link: self
                .link
                .iter()
                // What it holds itself it shows as its own
                .filter(|known| !self.contacts.get(&known.track.id).is_some_and(|contact| contact.held()))
                // Where it was reported, not where it may be now: it jumps on with each message
                .map(|known| {
                    let at = known.track.position;
                    let (bearing, range) = place(at);
                    PictureLink {
                        id: known.track.id.clone(),
                        bearing,
                        range,
                        coalition: known.track.coalition,
                        altitude: at.y - sea_level,
                        heading: on_picture(&mount, known.track.velocity),
                        kind: known.kind,
                        age: known.track.age,
                    }
                })
                .collect(),
            // The lock's details - else the contact under the cursor's
            designated: self.locked.as_deref().or(designated).and_then(|id| self.details(id, &mount, sea_level)),
            refused: self
                .refused
                .iter()
                .map(|(_, refusal)| {
                    let (bearing, range) = place(refusal.position);
                    (bearing, range, refusal.reason, 1.0 - refusal.since / CONTACT_FADE)
                })
                .collect(),
            status: self.status(),
        })
    }

    /// The designated contact `id`'s details, for the picture: range and altitude, speed and heading, closure,
    /// aspect (how far round from its nose the radar sees it, R or L), and how good its track is.
    fn details(&self, id: &str, mount: &MountPose, sea_level: f32) -> Option<Vec<String>> {
        let contact = self.contacts.get(id)?;
        let offset = contact.position - mount.position;
        let speed = contact.velocity.xz().norm();
        // Compass heading: 0 north (-Z), 90 east (+X)
        let heading = contact.velocity.x.atan2(-contact.velocity.z).to_degrees().rem_euclid(360.0);
        // Aspect: the angle between its nose and the line back to the radar, on the side the radar's on
        let back = -offset.xz();
        let nose = contact.velocity.xz();
        let aspect = if nose.norm() > 1.0 && back.norm() > 1.0 {
            let angle = nose.angle(&back).to_degrees();
            let side = if nose.x * back.y - nose.y * back.x > 0.0 { "L" } else { "R" };
            format!("{angle:.0}{side}")
        } else {
            "-".into()
        };
        Some(vec![
            format!("RNG {:.1} km  ALT {:.1}k ft", offset.norm() / 1000.0, (contact.position.y - sea_level) * FEET_PER_METER / 1000.0),
            format!("SPD {:.0} kt  HDG {:03.0}", speed * METERS_PER_SECOND_TO_KNOTS, heading),
            format!("VC {:+.0} kt  ASP {}", contact.closure * METERS_PER_SECOND_TO_KNOTS, aspect),
            format!("TRK {}/4 paints {}", (contact.quality() * 4.0).round() as u32, contact.paints),
        ])
    }

    /// The datalink's tracks this frame (the coalition's, not its own reports, nor itself).
    pub fn set_link(&mut self, tracks: Vec<LinkTrack>) {
        self.link = tracks;
    }

    /// The floating origin moved: what it saw moves with it.
    pub fn shift(&mut self, shift: Vector3<f32>) {
        self.contacts.shift(shift);
        for (_, refusal) in &mut self.refused {
            refusal.position += shift;
        }
    }

    /// Off (the jet's a wreck): it holds nothing.
    pub fn clear(&mut self) {
        self.contacts.clear();
        self.refused.clear();
        self.locked = None;
    }

    /// Locks on the contact under the cursor (see `designated`): from then on the scan is kept centered on it, so
    /// the beam keeps coming back to it, wherever the cursor goes, through any mode the jet's in. It holds until
    /// `unlock`, or until the radar loses it - `LOCK_LOST_PULSES` sweeps in a row without a paint: past the
    /// gimbal, in the notch, behind a hill, out of range. False: nothing under the cursor.
    pub fn lock(&mut self) -> bool {
        let designated = self.designated().map(str::to_owned);
        let locked = designated.is_some();
        if locked {
            self.locked = designated;
        }
        locked
    }

    pub fn unlock(&mut self) {
        self.locked = None;
    }

    /// The contact it's locked on, by id.
    pub fn locked(&self) -> Option<&str> {
        self.locked.as_deref()
    }

    /// Where the radar reckons what it's locked on is now (its track moved on since the last paint) - none: no
    /// lock.
    /// Where `id` is, as the radar has it (where it'll be now) - else as the datalink last reported it, carried
    /// on at the speed it had since: what the HUD and the helmet put the HSD's mark on.
    pub fn track_position(&self, id: &str) -> Option<Vector3<f32>> {
        if let Some(contact) = self.contacts.get(id) {
            return Some(contact.predicted());
        }
        self.link
            .iter()
            .find(|known| known.track.id == id)
            .map(|known| known.track.position + known.track.velocity * known.track.age)
    }

    pub fn locked_position(&self) -> Option<Vector3<f32>> {
        self.contacts.get(self.locked.as_deref()?).map(|contact| contact.predicted())
    }

    /// The pilot's switches: the next scan or range scale, the scan moved up or down.
    pub fn control(&mut self, input: RadarInput, delta_time: f32) {
        if input.next_scan {
            self.scan = (self.scan + 1) % self.spec.search.len();
            let scan = self.spec.search[self.scan];
            self.raster.set_scan(scan.azimuth_deg.to_radians(), scan.bars);
        }
        if input.next_range {
            let at = self.cursor.range / self.display_range();
            self.range = (self.range + 1) % self.spec.ranges_km.len();
            self.cursor.range = at * self.display_range();
        }
        self.raster.center.1 += input.elevation.clamp(-1.0, 1.0) * self.spec.elevation_rate_deg.to_radians() * delta_time;
        // The lever sets it only when it moves, so the keys still work while it sits still
        match input.elevation_lever {
            Some(lever) if self.elevation_lever.is_none_or(|last| (last - lever).abs() > ELEVATION_LEVER_MOVED) => {
                let (_, up) = self.raster.extent();
                let room = (self.gimbal() - up).max(0.0);
                self.raster.center.1 = (lever.clamp(0.0, 1.0) * 2.0 - 1.0) * room;
                self.elevation_lever = Some(lever);
            }
            Some(_) => {}
            None => self.elevation_lever = None,
        }
        self.move_cursor(input.cursor, delta_time);
        // The scan's middle on the cursor's bearing (the mount's azimuth is + to the left) - locked, on the lock
        // instead (see `scan`)
        if self.locked.is_none() {
            self.raster.center.0 = -self.cursor.bearing;
        }
        self.raster.keep_inside(self.gimbal());
    }

    /// The cursor pushed by `push` (right, up; -1..1) for `delta_time` (s): across inside the gimbal; up and down
    /// the picture, past its top the next range scale up (the cursor where it was, now lower on the picture), past
    /// its bottom the next one down (the cursor halfway up it).
    fn move_cursor(&mut self, push: (f32, f32), delta_time: f32) {
        let gimbal = self.gimbal();
        let (across, up) = (push.0.clamp(-1.0, 1.0), push.1.clamp(-1.0, 1.0));
        self.cursor.bearing = (self.cursor.bearing
            + across * self.spec.cursor.bearing_rate_deg.to_radians() * delta_time)
            .clamp(-gimbal, gimbal);
        self.cursor.range += up * self.spec.cursor.range_rate * self.display_range() * delta_time;
        if self.cursor.range > self.display_range() {
            if self.range + 1 < self.spec.ranges_km.len() {
                self.range += 1;
            }
            self.cursor.range = self.cursor.range.min(self.display_range());
        } else if self.cursor.range < 0.0 {
            if self.range > 0 {
                self.range -= 1;
                self.cursor.range = self.display_range() / 2.0;
            } else {
                self.cursor.range = 0.0;
            }
        }
    }

    /// Where something at `position` is on the B-scope seen from `mount`: its bearing (rad, + right) and range (m).
    pub fn bearing_range(mount: &MountPose, position: Vector3<f32>) -> (f32, f32) {
        let offset = position - mount.position;
        let (az, _) = scan::angles(mount.rotation.inverse() * offset);
        (-az, offset.norm())
    }

    /// The held contact under the cursor - the nearest to it on the picture, within the cursor's capture: its id.
    pub fn designated(&self) -> Option<&str> {
        let (mount, _) = self.last_scan?;
        let (width, height) = (2.0 * self.gimbal(), self.display_range());
        self.contacts
            .iter()
            .filter(|(_, contact)| contact.held())
            .map(|(id, contact)| {
                let (bearing, range) = Self::bearing_range(&mount, contact.position);
                let off = ((bearing - self.cursor.bearing) / width).hypot((range - self.cursor.range) / height);
                (id, off)
            })
            .filter(|(_, off)| *off <= self.spec.cursor.capture)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id.as_str())
    }

    /// One frame of `delta_time` (s): the beam moves on, and everything in `candidates` it swept over (but `own`,
    /// the aircraft itself) is painted - unless `hidden` says something's in between, or it's in the notch.
    /// `sea_level` is the sea's height (m, floating-origin local); `iff` is a contact's IFF answer.
    #[allow(clippy::too_many_arguments)]
    pub fn scan(
        &mut self,
        mount: MountPose,
        own: &str,
        candidates: &[Candidate],
        sea_level: f32,
        delta_time: f32,
        hidden: impl Fn(&Candidate) -> bool,
        iff: impl Fn(&str) -> Option<Coalition>,
    ) {
        self.last_scan = Some((mount, sea_level));
        self.contacts.age(delta_time);
        for (_, refusal) in &mut self.refused {
            refusal.since += delta_time;
        }
        self.refused.retain(|(_, refusal)| refusal.since < CONTACT_FADE);

        let to_mount = mount.rotation.inverse();
        // Locked: the scan centered where the lock should be by now; lost, the lock goes
        if let Some(id) = &self.locked {
            match self.contacts.get(id) {
                Some(contact) if contact.pulses < LOCK_LOST_PULSES => {
                    self.raster.center = scan::angles(to_mount * (contact.predicted() - mount.position));
                    self.raster.keep_inside(self.gimbal());
                }
                _ => self.locked = None,
            }
        }
        let frame_time = self.raster.frame_time();
        let sweeps = self.raster.advance(delta_time);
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
            let beam = self.raster.beam;
            let seen = measure::measure(
                &mut self.rng,
                &self.spec.noise,
                beam,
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

    /// The F5 radars view (only while its gizmo channel is on): the gimbal's limit (grey circle), the scan's box
    /// and its bars (green), the beam (orange), out to the range scale; a line to each contact in its IFF's color
    /// with its velocity, fading after each paint; and, fading the same, a line to what the beam passed over but
    /// couldn't paint - masked by the ground (grey) or notched (magenta).
    pub fn draw(&self, app: &mut App, mount: MountPose) {
        if !app.gizmos.is_enabled(AIRCRAFT_RADAR_GIZMOS) {
            return;
        }
        let tip = mount.position;
        let reach = self.display_range();
        let far = |az: f32, el: f32| tip + mount.rotation * scan::direction(az, el) * reach;
        let line = |app: &mut App, from: Vector3<f32>, to: Vector3<f32>, color: [f32; 4]| {
            link_line(app, AIRCRAFT_RADAR_GIZMOS, from, to, color, LINE_WIDTH);
        };

        // The gimbal's limit: a circle round the boresight
        let gimbal = self.gimbal();
        let ring: Vec<Vector3<f32>> = (0..=CIRCLE_PIECES)
            .map(|piece| {
                let turn = piece as f32 / CIRCLE_PIECES as f32 * std::f32::consts::TAU;
                let off = Vector3::new(gimbal.sin() * turn.cos(), gimbal.sin() * turn.sin(), gimbal.cos());
                tip + mount.rotation * off * reach
            })
            .collect();
        for pair in ring.windows(2) {
            line(app, pair[0], pair[1], GIMBAL_COLOR);
        }

        // The scan's box: its edges at the range scale, and lines from the antenna to its corners
        let (center_az, center_el) = self.raster.center;
        let (across, up) = self.raster.extent();
        let (left, right, low, high) = (center_az - across, center_az + across, center_el - up, center_el + up);
        let mut edge = Vec::new();
        for piece in 0..EDGE_PIECES {
            let along = piece as f32 / EDGE_PIECES as f32;
            edge.push(far(left + (right - left) * along, high));
        }
        for piece in 0..EDGE_PIECES {
            let along = piece as f32 / EDGE_PIECES as f32;
            edge.push(far(right, high + (low - high) * along));
        }
        for piece in 0..EDGE_PIECES {
            let along = piece as f32 / EDGE_PIECES as f32;
            edge.push(far(right + (left - right) * along, low));
        }
        for piece in 0..EDGE_PIECES {
            let along = piece as f32 / EDGE_PIECES as f32;
            edge.push(far(left, low + (high - low) * along));
        }
        for index in 0..edge.len() {
            line(app, edge[index], edge[(index + 1) % edge.len()], SCAN_COLOR);
        }
        for (az, el) in [(left, high), (right, high), (right, low), (left, low)] {
            line(app, tip, far(az, el), SCAN_COLOR);
        }

        // The bars, the one the beam's on brighter
        let half_width = self.raster.half_width;
        for bar in 0..self.raster.bars {
            let el = self.raster.bar_elevation(bar);
            let color = if bar == self.raster.bar() { SCAN_COLOR } else { BAR_COLOR };
            for piece in 0..EDGE_PIECES {
                let from = center_az - half_width + 2.0 * half_width * piece as f32 / EDGE_PIECES as f32;
                let to = center_az - half_width + 2.0 * half_width * (piece + 1) as f32 / EDGE_PIECES as f32;
                line(app, far(from, el), far(to, el), color);
            }
        }

        // The beam: its square at the range scale, and lines out to it
        let (beam_az, beam_el) = self.raster.beam_angles();
        let (beam_across, beam_up) = (self.raster.beam.0 / 2.0, self.raster.beam.1 / 2.0);
        let corners = [
            far(beam_az - beam_across, beam_el + beam_up),
            far(beam_az + beam_across, beam_el + beam_up),
            far(beam_az + beam_across, beam_el - beam_up),
            far(beam_az - beam_across, beam_el - beam_up),
        ];
        for index in 0..4 {
            line(app, corners[index], corners[(index + 1) % 4], BEAM_COLOR);
            line(app, tip, corners[index], BEAM_COLOR);
        }

        // The contacts: where each was painted, and where its velocity takes it
        for (_, contact) in self.contacts.iter() {
            let opacity = 1.0 - contact.since_flash / CONTACT_FADE;
            let [r, g, b] = identity_color(contact.identity);
            if opacity > 0.0 {
                line(app, tip, contact.position, [r, g, b, opacity]);
            }
            if contact.held() {
                line(app, contact.position, contact.position + contact.velocity * VELOCITY_LINE, [r, g, b, 1.0]);
            }
            // Its trail of raw paints: how far off each measurement was round the smoothed track
            let paints: Vec<Vector3<f32>> = contact.history.iter().copied().collect();
            for pair in paints.windows(2) {
                line(app, pair[0], pair[1], [r, g, b, 0.35]);
            }
            for paint in &paints {
                let tick = (paint - tip).norm() / 400.0;
                line(app, paint - Vector3::y() * tick, paint + Vector3::y() * tick, [r, g, b, 0.6]);
            }
        }
        // The datalink's tracks: a line from whoever reported each to where they reported it, and its velocity
        for known in &self.link {
            let at = known.track.position;
            let [r, g, b] = LINK_COLOR;
            line(app, known.source_position, at, [r, g, b, 0.35]);
            line(app, at, at + known.track.velocity * VELOCITY_LINE, [r, g, b, 0.9]);
        }
        // The cursor: a cross where it points, at the scan's middle height, as big as a fiftieth of its range;
        // the designated contact's line white
        let cursor_at = tip + mount.rotation * scan::direction(-self.cursor.bearing, center_el) * self.cursor.range;
        let size = (self.cursor.range / 50.0).max(20.0);
        let (side, up_way) = (mount.rotation * Vector3::x() * size, mount.rotation * Vector3::y() * size);
        line(app, cursor_at - side, cursor_at + side, CURSOR_COLOR);
        line(app, cursor_at - up_way, cursor_at + up_way, CURSOR_COLOR);
        if let Some(contact) = self.designated().and_then(|id| self.contacts.get(id)) {
            line(app, tip, contact.position, CURSOR_COLOR);
        }

        // What it passed over and couldn't paint
        for (_, refusal) in &self.refused {
            let opacity = 1.0 - refusal.since / CONTACT_FADE;
            let [r, g, b] = match refusal.reason {
                Refused::Hidden => HIDDEN_COLOR,
                Refused::Notched => NOTCHED_COLOR,
            };
            line(app, tip, refusal.position, [r, g, b, opacity]);
        }

        // What it's doing over the jet, and the refusals' reasons over them
        let status = self.status();
        let label_at = tip + mount.rotation * Vector3::new(0.0, 4.0, 0.0);
        let refused: Vec<(Vector3<f32>, &str)> = self
            .refused
            .iter()
            .map(|(_, refusal)| {
                let reason = match refusal.reason {
                    Refused::Hidden => "MASKED",
                    Refused::Notched => "NOTCH",
                };
                (refusal.position, reason)
            })
            .collect();
        app.gizmos.channel(AIRCRAFT_RADAR_GIZMOS, |g| {
            g.text(label_at, status);
            for (position, reason) in refused {
                g.text(position, reason);
            }
        });
    }
}

/// A velocity as the picture shows it (m/s): across (+ right) and along the boresight (+ away), seen from `mount`
/// (the mount's +X is to the left).
fn on_picture(mount: &MountPose, velocity: Vector3<f32>) -> (f32, f32) {
    let local = mount.rotation.inverse() * velocity;
    (-local.x, local.z)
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

    const SPEC: &str = r#"(
        mount: (position: (0.0, 0.3, -14.5), direction: (0.0, 0.0, -1.0)),
        gimbal_deg: 60.0,
        range: 80000.0,
        beam_deg: (4.0, 4.0),
        sweep_speed_deg: 120.0,
        bar_spacing_deg: 3.5,
        search: [(azimuth_deg: 60.0, bars: 4), (azimuth_deg: 10.0, bars: 1)],
        ranges_km: [20.0, 80.0],
        notch_speed: 30.0,
    )"#;

    fn new_radar() -> AircraftRadar {
        AircraftRadar::new(RadarSpec::parse(SPEC).unwrap())
    }

    // A jet at 5 km with its nose north (-Z), level
    fn mount() -> MountPose {
        let (_, rotation) = RadarSpec::parse(SPEC).unwrap().mount_local();
        MountPose { position: Vector3::new(0.0, 5000.0, 0.0), rotation, velocity: Vector3::zeros() }
    }

    fn candidate(position: Vector3<f32>, velocity: Vector3<f32>) -> Candidate {
        Candidate { id: "bandit".into(), position, velocity }
    }

    // Runs `seconds` of scanning at 100 fps: why the beam passed over something without painting it, if it ever did
    fn run(radar: &mut AircraftRadar, candidates: &[Candidate], seconds: f32, hidden: bool) -> Vec<Refused> {
        let mut refused = Vec::new();
        for _ in 0..(seconds * 100.0) as u32 {
            radar.scan(mount(), "me", candidates, 0.0, 0.01, |_| hidden, |_| Some(Coalition::Red));
            for (_, refusal) in &radar.refused {
                if !refused.contains(&refusal.reason) {
                    refused.push(refusal.reason);
                }
            }
        }
        refused
    }

    #[test]
    fn the_f16s_radar_ron_loads() {
        RadarSpec::load("f16").unwrap();
    }

    #[test]
    fn it_finds_and_identifies_a_jet_ahead() {
        let mut radar = new_radar();
        let ahead = [candidate(Vector3::new(2000.0, 5500.0, -30_000.0), Vector3::new(0.0, 0.0, 250.0))];
        run(&mut radar, &ahead, 9.0, false);
        let tracks = radar.tracks("me");
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].coalition, Some(Coalition::Red));
    }

    #[test]
    fn it_doesnt_see_behind_past_the_gimbal_or_out_of_range() {
        let mut radar = new_radar();
        let out = [
            candidate(Vector3::new(0.0, 5000.0, 20_000.0), Vector3::zeros()),
            candidate(Vector3::new(0.0, 5000.0, -100_000.0), Vector3::zeros()),
        ];
        run(&mut radar, &out, 9.0, false);
        assert!(radar.tracks("me").is_empty());
    }

    #[test]
    fn a_hidden_jet_isnt_painted_but_shows_as_masked() {
        let mut radar = new_radar();
        let refused = run(&mut radar, &[candidate(Vector3::new(0.0, 5000.0, -20_000.0), Vector3::zeros())], 5.0, true);
        assert!(radar.tracks("me").is_empty());
        assert_eq!(refused, vec![Refused::Hidden]);
    }

    #[test]
    fn looking_down_at_a_jet_beaming_it_is_notched() {
        // Below the radar, flying across the line of sight: lost in the clutter
        let mut radar = new_radar();
        let low = Vector3::new(0.0, 3500.0, -20_000.0);
        let refused = run(&mut radar, &[candidate(low, Vector3::new(250.0, 0.0, 0.0))], 9.0, false);
        assert!(radar.tracks("me").is_empty());
        assert_eq!(refused, vec![Refused::Notched]);
        // The same jet coming head on is seen
        let mut radar = new_radar();
        run(&mut radar, &[candidate(low, Vector3::new(0.0, 0.0, 250.0))], 9.0, false);
        assert_eq!(radar.tracks("me").len(), 1);
    }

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

    #[test]
    fn a_narrow_scan_comes_back_sooner_than_a_wide_one() {
        let mut radar = new_radar();
        let wide = radar.raster.frame_time();
        radar.control(RadarInput { next_scan: true, ..Default::default() }, 0.01);
        assert!(radar.raster.frame_time() < wide / 4.0);
    }

    #[test]
    fn the_scan_follows_the_cursor_and_the_cursor_steps_the_range_scale() {
        let mut radar = new_radar();
        // To a narrow scan, then the cursor pushed right for a second: the scan goes right with it
        radar.control(RadarInput { next_scan: true, ..Default::default() }, 0.01);
        for _ in 0..100 {
            radar.control(RadarInput { cursor: (1.0, 0.0), ..Default::default() }, 0.01);
        }
        assert!((radar.cursor.bearing - 40f32.to_radians()).abs() < 1e-3);
        assert!((radar.raster.center.0 + radar.cursor.bearing).abs() < 1e-5, "the mount's azimuth is + left");
        // Pushed up past the top of the 20 km scale: on the 80 km one
        assert_eq!(radar.display_range(), 20_000.0);
        for _ in 0..300 {
            radar.control(RadarInput { cursor: (0.0, 1.0), ..Default::default() }, 0.01);
        }
        assert_eq!(radar.display_range(), 80_000.0);
        // Down past the bottom: back to 20 km, the cursor halfway up
        for _ in 0..300 {
            radar.control(RadarInput { cursor: (0.0, -1.0), ..Default::default() }, 0.01);
            if radar.display_range() == 20_000.0 {
                break;
            }
        }
        assert_eq!(radar.display_range(), 20_000.0);
        assert!((radar.cursor.range - 10_000.0).abs() < 1.0);
    }

    #[test]
    fn the_contact_under_the_cursor_is_designated() {
        let mut radar = new_radar();
        // 3 km right of the nose at 30 km - in the mount's frame, right is -X
        let bandit = Vector3::new(3000.0, 5000.0, -30_000.0);
        run(&mut radar, &[candidate(bandit, Vector3::zeros())], 5.0, false);
        assert_eq!(radar.designated(), None, "the cursor's elsewhere");
        let (bearing, range) = AircraftRadar::bearing_range(&mount(), bandit);
        assert!(bearing > 0.0, "it's to the right");
        radar.cursor = Cursor { bearing, range };
        assert_eq!(radar.designated(), Some("bandit"));
    }

    #[test]
    fn a_lock_keeps_the_scan_on_its_target_and_goes_when_its_lost() {
        let mut radar = new_radar();
        // The narrow scan: the wide one already fills the gimbal, there's nowhere to move it
        radar.control(RadarInput { next_scan: true, ..Default::default() }, 0.01);
        let bandit = Vector3::new(3000.0, 5000.0, -30_000.0);
        let seen = [candidate(bandit, Vector3::zeros())];
        run(&mut radar, &seen, 5.0, false);
        radar.cursor = Cursor { bearing: -0.5, range: 1000.0 };
        assert!(!radar.lock(), "nothing under the cursor");
        let (bearing, range) = AircraftRadar::bearing_range(&mount(), bandit);
        radar.cursor = Cursor { bearing, range };
        assert!(radar.lock());
        assert_eq!(radar.locked(), Some("bandit"));
        // The cursor goes off to the far left: the scan stays on the lock, which holds
        radar.cursor = Cursor { bearing: -1.0, range: 1000.0 };
        for _ in 0..500 {
            radar.control(RadarInput::default(), 0.01);
            radar.scan(mount(), "me", &seen, 0.0, 0.01, |_| false, |_| Some(Coalition::Red));
        }
        assert_eq!(radar.locked(), Some("bandit"));
        assert!((-radar.raster.center.0 - bearing).abs() < 0.05, "the scan's on the lock");
        assert!(radar.picture().unwrap().contacts.iter().any(|contact| contact.locked));
        // Behind a hill from now on: lost
        run(&mut radar, &seen, 20.0, true);
        assert_eq!(radar.locked(), None);
    }

    #[test]
    fn the_elevation_lever_puts_the_scan_where_it_is_and_leaves_the_keys_alone_while_still() {
        let mut radar = new_radar();
        let lever = |radar: &mut AircraftRadar, at: f32, keys: f32| {
            radar.control(RadarInput { elevation: keys, elevation_lever: Some(at), ..Default::default() }, 0.1);
        };
        let (_, up) = radar.raster.extent();
        let room = 60f32.to_radians() - up;
        // All the way up: the scan's top on the gimbal's; the middle: level
        lever(&mut radar, 1.0, 0.0);
        assert!((radar.raster.center.1 - room).abs() < 1e-4);
        lever(&mut radar, 0.5, 0.0);
        assert!(radar.raster.center.1.abs() < 1e-4);
        // The lever still, the keys move it
        lever(&mut radar, 0.5, 1.0);
        assert!(radar.raster.center.1 > 0.01);
    }

    #[test]
    fn the_scan_moved_up_stops_at_the_gimbal() {
        let mut radar = new_radar();
        for _ in 0..1000 {
            radar.control(RadarInput { elevation: 1.0, ..Default::default() }, 0.01);
        }
        let (_, up) = radar.raster.extent();
        assert!(radar.raster.center.1 + up <= 60f32.to_radians() + 1e-5);
        assert!(radar.raster.center.1 > 0.0);
    }
}
