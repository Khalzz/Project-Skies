/*
    The head-up display: the flight symbology (the F-16's base NAV page) out of what the sensors read.

    A real HUD is collimated: its image is focused at infinity, so every symbol is a direction from the pilot's
    eye, not a spot on the glass. The flight path marker sits over where the jet is really going and the
    horizon line over the real horizon, wherever the head moves. So everything here is placed on the HUD's
    tangent plane: x right, y up, the tangent of the angle off the boresight (the jet's nose, -Z), so a
    straight line in the world stays a straight line on the HUD. `deg()` gives a place from an angle.

    It works in two steps:
    - `Hud::symbology`: the logic. Sensors in, lines and text on the tangent plane out, clipped to what the
      combiner shows. Nothing about rendering, so the same picture could feed a replay or a debug view.
    - `draw`: turns each place into a direction from the jet, and puts it far ahead of the eye along it.

    What's on it (NAV, the base page):
    - Boresight cross: where the nose points.
    - Flight path marker: where the jet goes, from the INS velocity (so it drifts with the wind like the
      real one), held at the edge of the field of view when it would leave it.
    - Horizon and pitch ladder: every 5 degrees, solid above the horizon and dashed below, end ticks pointing
      to the horizon, centered on the flight path marker. Built in the world, so they bank with it by
      themselves.
    - Airspeed (left, calibrated knots), altitude (right, feet, altimeter on 29.92) and heading (bottom) tapes.
    - G (top left), Mach and the highest G pulled (below the airspeed).
    - Radar altitude boxed under the altitude tape, and the ALOW setting under it; the box flashes below the
      ALOW with the gear up.
    - The page's name ("NAV"), bottom left.

    The weapon pages (see `Page`, and weapons.rs) all keep the airspeed and altitude tapes and the Mach, and put
    under the page's name what's selected ("AIM-9X x4", "MK-82 x2", "GUN 511"):
    - AAM (A-A, the radar's): the flight symbology, with the seeker's diamond where it rests;
    - DGFT (A-A up close): no pitch ladder or heading - the gun cross, the attitude arc for a horizon, the
      seeker a cross, and the gun funnel (gunsight.rs; on AAM too with the gun picked);
    - CCIP and STRF (A-G): the flight symbology and the pipper.
    In A-A, locked, a box on the target - flashing while it's in range - or, off the HUD, an arrow at its edge
    pointing the way; the range scale right of the altitude tape: its bottom 0, its top the seeker's range, ticks
    at the shortest and longest range, the caret at the target's - closed into a triangle while in range. The
    vertical lock looking is a dashed line up through the nose.

    Letting a bomb or a tank go makes the picture blink (`blink`).
*/

use nalgebra::{UnitQuaternion, Vector2, Vector3};
use pankarta_software::prelude::App;
use pankarta_software::visuals::sdf_text::TextFrame;
use pankarta_software::visuals::thick_lines::{convex_mask, LineInstance};

use super::fire_control;
use super::gunsight::{self, GunCue};
use crate::prefabs::aircraft::sensors::sensors::Sensors;
use crate::ui::HUD_FONT;

// The render sets it draws in, registered by the scene and drawn after the world
pub const HUD_LINES: &str = "hud_lines";
pub const HUD_TEXT: &str = "hud_text";

pub(super) const KNOTS_PER_MS: f32 = 1.943_844;
pub(super) const FEET_PER_M: f32 = 3.280_84;

pub(super) const COLLIMATION: f32 = 1_000.0; // m ahead of the eye its picture is drawn: far enough to be at infinity
// Opaque: each line's ends overlap the next one's, and see-through those overlaps showed as dots at every joint
// (a circle's segments looked beaded)
pub(super) const COLOR: [f32; 4] = [0.35, 1.0, 0.45, 1.0];
/*
    How thick the lines are: LINE_WIDTH px on a 1080-line screen at REFERENCE_FOV (the cockpit's own view), and
    thicker or thinner with the zoom like the rest of the picture (it's at infinity, so it grows zoomed in and
    shrinks zoomed out) - within LINE_WIDTH_LIMITS px, so it neither vanishes nor turns into bars.
*/
pub(super) const LINE_WIDTH: f32 = 0.8;
const REFERENCE_FOV: f32 = 70.0; // degrees, vertical
const LINE_WIDTH_LIMITS: (f32, f32) = (0.4, 2.0);

// The lines' width in pixels for a view `fovy` degrees tall (see LINE_WIDTH)
pub(super) fn line_width(app: &App, fovy: f32) -> f32 {
    let height = app.window.pixel_size.height as f32;
    let zoom = (REFERENCE_FOV.to_radians() / 2.0).tan() / (fovy.to_radians() / 2.0).tan().max(1e-3);
    (LINE_WIDTH * height / 1080.0 * zoom).clamp(LINE_WIDTH_LIMITS.0, LINE_WIDTH_LIMITS.1)
}
/*
    The whole layout's size: every place and size below is multiplied by it, around the boresight, so the
    picture keeps its proportions. The ladder's 5 degrees between rungs and where the flight path marker sits
    never scale (they're the world's), nor does the glass (`Optics`).
*/
pub(super) const HUD_SCALE: f32 = 0.85;
const TEXT_SIZE: f32 = 0.6; // degrees
pub(super) const CHAR_WIDTH: f32 = 0.6; // of the text size, to place text by its edge

// Where things sit, in degrees off the boresight (x right, y up)
const TAPE_CENTER: f32 = -3.0;
const TAPE_HALF: f32 = 4.5; // each tape's half height
const AIRSPEED_X: f32 = -9.5;
const ALTITUDE_X: f32 = 9.5;
const HEADING_Y: f32 = -12.0;
const HEADING_HALF: f32 = 6.0;
const LONG_TICK: f32 = 0.6;
const SHORT_TICK: f32 = 0.3;

// A place on the HUD from an angle off the boresight
pub(super) fn deg(angle: f32) -> f32 {
    angle.to_radians().tan()
}

// A place or size in the layout, from degrees, scaled by HUD_SCALE
pub(super) fn scaled(angle: f32) -> f32 {
    deg(angle * HUD_SCALE)
}

fn at(x: f32, y: f32) -> Vector2<f32> {
    Vector2::new(scaled(x), scaled(y))
}

// A direction in the jet's frame on the HUD, if it's ahead
pub(super) fn on_hud(body: Vector3<f32>) -> Option<Vector2<f32>> {
    (body.z < -1e-4).then(|| Vector2::new(body.x / -body.z, body.y / -body.z))
}

/*
    What the pilot can see the picture through. Two limits, both real:
    - the projector's field of view: how far off the boresight its optics can place a symbol (degrees);
    - the combiner glass: a symbol only shows where the eye looks through it. Its corners are fixed on the jet,
      so seen from the eye they make an outline that changes as the head moves (a tilted pane close to the
      eye looks wider at its nearer edge); it's worked out again every frame from where the eye is.
*/
pub struct Optics {
    pub left: f32,
    pub right: f32,
    pub bottom: f32,
    pub top: f32,
    pub glass: Vec<Vector3<f32>>, // the combiner's outline, in order, meters in the jet's frame
}

impl Optics {
    /*
        Where the picture shows from `eye` (in the jet's frame), as a convex outline on the HUD's plane: the glass
        seen from the eye, cut to the field of view. If a corner of the glass isn't ahead of the eye (the head
        through the pane) it's the field of view alone.
    */
    pub fn visible(&self, eye: Vector3<f32>) -> Vec<Vector2<f32>> {
        let field = [
            (Vector2::new(1.0, 0.0), -deg(self.left)),
            (Vector2::new(-1.0, 0.0), deg(self.right)),
            (Vector2::new(0.0, 1.0), -deg(self.bottom)),
            (Vector2::new(0.0, -1.0), deg(self.top)),
        ];
        let mut area = self.glass_seen(eye);
        // Sutherland-Hodgman: keep the part on the inside of each edge (n·p + c >= 0)
        for (normal, offset) in field {
            let side = |point: &Vector2<f32>| normal.dot(point) + offset;
            let mut kept = vec![];
            for (index, from) in area.iter().enumerate() {
                let to = &area[(index + 1) % area.len()];
                let (a, b) = (side(from), side(to));
                if a >= 0.0 {
                    kept.push(*from);
                }
                if (a >= 0.0) != (b >= 0.0) {
                    kept.push(from + (to - from) * (a / (a - b)));
                }
            }
            area = kept;
            if area.len() < 3 {
                return vec![];
            }
        }
        area
    }

    /*
        The combiner glass seen from `eye` (in the jet's frame), whole, as an outline on the HUD's plane - or, without
        a glass (or with the head through it), the field of view's square. What the helmet display stays off over.
    */
    pub fn glass_seen(&self, eye: Vector3<f32>) -> Vec<Vector2<f32>> {
        let glass: Option<Vec<Vector2<f32>>> = self.glass.iter().map(|corner| on_hud(corner - eye)).collect();
        glass.filter(|glass| glass.len() >= 3).unwrap_or_else(|| {
            vec![
                Vector2::new(deg(self.left), deg(self.bottom)),
                Vector2::new(deg(self.right), deg(self.bottom)),
                Vector2::new(deg(self.right), deg(self.top)),
                Vector2::new(deg(self.left), deg(self.top)),
            ]
        })
    }
}

// `point`, or where the way to it from the boresight leaves the convex `area`, `margin` inside
pub(super) fn clamp_to(area: &[Vector2<f32>], point: Vector2<f32>, margin: f32) -> Vector2<f32> {
    if area.len() < 3 {
        return point;
    }
    let middle = area.iter().sum::<Vector2<f32>>() / area.len() as f32;
    let mut reach = 1.0_f32;
    for (index, &from) in area.iter().enumerate() {
        let along = area[(index + 1) % area.len()] - from;
        let Some(normal) = Vector2::new(-along.y, along.x).try_normalize(1e-9) else {
            continue;
        };
        let normal = if normal.dot(&(middle - from)) < 0.0 { -normal } else { normal };
        let offset = -normal.dot(&from);
        let (start, end) = (offset, normal.dot(&point) + offset); // at the boresight, at the point
        if end < margin && start > end {
            reach = reach.min(((start - margin) / (start - end)).max(0.0));
        }
    }
    point * reach
}

#[derive(Clone, Copy)]
pub enum Align {
    Left,
    Center,
    Right,
}

pub struct HudText {
    pub at: Vector2<f32>,
    pub text: String,
    pub size: f32, // degrees tall
    pub align: Align,
    pub tilt: f32, // radians, + counterclockwise: the ladder's numbers bank with it
}

// The weapon symbols as the HUD gets them, worked out where the jet and its target are drawn this frame
#[derive(Clone, Debug, Default)]
pub struct WeaponSymbols {
    pub page: Page,
    pub gun_selected: bool,
    pub vertical_scan: bool, // the vertical lock is looking
    pub ccip: Option<Ccip>,  // A-G: where what's selected would hit
    pub status: String,
    pub seeker: Option<SeekerMark>,
    pub range: Option<RangeScale>,
    pub gun_locked: bool, // the gun has a locked target: the funnel marks where to put it
}

// The A-G pipper's solution
#[derive(Clone, Copy, Debug)]
pub struct Ccip {
    pub direction: Vector3<f32>, // from the eye to the impact point, in the world
    pub range: f32,              // m from the jet
    pub seconds: f32,            // the fall's, or the round's flight
}

// Which weapons page is up (none: NAV)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Radar,    // A-A, the radar's: the flight symbology with the missile's
    Dogfight, // A-A up close: no ladder or heading, the horizon an arc
    Ccip,     // A-G, bombs
    Strafe,   // A-G, the gun
}

impl Page {
    // As the HUD names it
    fn name(self) -> &'static str {
        match self {
            Page::Radar => "AAM",
            Page::Dogfight => "DGFT",
            Page::Ccip => "CCIP",
            Page::Strafe => "STRF",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum SeekerMark {
    Diamond(Vector3<f32>), // a world direction from the jet
    Locked(Vector3<f32>),
}

#[derive(Clone, Copy, Debug)]
pub struct RangeScale {
    pub range: f32,
    pub min_range: f32,
    pub max_range: f32,
    pub top: f32,
    pub in_range: bool,
}

const DIAMOND_HALF: f32 = 1.0; // degrees, corner to center
const ARC_RADIUS: f32 = 6.5; // degrees: the dogfight page's attitude arc
const BLINK_SECONDS: f32 = 0.4; // how long it blinks when something leaves the jet
const BLINK_PERIOD: f32 = 0.1; // s shown, then as long hidden
const LOCK_BOX_HALF: f32 = 1.5;
const RANGE_SCALE_X: f32 = 15.5;

/*
    One stroke of the picture: a polyline through its points, drawn as one line (the engine's polylines: each corner
    a single mitred join, never two segments overlapping), back to the first point when it's `closed`.
*/
#[derive(Clone, Debug)]
pub struct Polyline {
    pub points: Vec<Vector2<f32>>,
    pub closed: bool,
    pub round: bool, // its corners joined round (a circle's), not mitred
}

const CIRCLE_SEGMENTS: usize = 72; // the fewest a circle's drawn with: no facets even big on the screen

// The picture: lines and text on the HUD's tangent plane
#[derive(Default)]
pub struct Symbology {
    pub lines: Vec<Polyline>,
    pub texts: Vec<HudText>,
}

impl Symbology {
    pub(super) fn line(&mut self, from: Vector2<f32>, to: Vector2<f32>) {
        self.lines.push(Polyline { points: vec![from, to], closed: false, round: false });
    }

    // Through `points`; one that ends where it starts is a closed loop (its corner there joined too)
    pub(super) fn path(&mut self, points: &[Vector2<f32>]) {
        let loops = points.len() > 3 && (points[0] - points[points.len() - 1]).norm() < 1e-6;
        let points = if loops { &points[..points.len() - 1] } else { points };
        if points.len() >= 2 {
            self.lines.push(Polyline { points: points.to_vec(), closed: loops, round: false });
        }
    }

    // `dashes` dashes with gaps as long between them
    fn dashed(&mut self, from: Vector2<f32>, to: Vector2<f32>, dashes: usize) {
        let pieces = (2 * dashes - 1) as f32;
        for dash in 0..dashes {
            let start = from + (to - from) * (2 * dash) as f32 / pieces;
            let end = from + (to - from) * (2 * dash + 1) as f32 / pieces;
            self.line(start, end);
        }
    }

    // `segments` at least CIRCLE_SEGMENTS, its corners joined round: a ring, not a polygon
    pub(super) fn circle(&mut self, center: Vector2<f32>, radius: f32, segments: usize) {
        let segments = segments.max(CIRCLE_SEGMENTS);
        let points: Vec<Vector2<f32>> = (0..segments)
            .map(|step| {
                let angle = std::f32::consts::TAU * step as f32 / segments as f32;
                center + Vector2::new(angle.cos(), angle.sin()) * radius
            })
            .collect();
        self.lines.push(Polyline { points, closed: true, round: true });
    }

    pub(super) fn rectangle(&mut self, center: Vector2<f32>, half: Vector2<f32>) {
        let corner = |x: f32, y: f32| center + Vector2::new(half.x * x, half.y * y);
        let points = vec![corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)];
        self.lines.push(Polyline { points, closed: true, round: false });
    }

    pub(super) fn text(&mut self, at: Vector2<f32>, text: String, align: Align) {
        self.texts.push(HudText {
            at,
            text,
            size: TEXT_SIZE,
            align,
            tilt: 0.0,
        });
    }
}

pub struct Hud {
    pub optics: Optics,
    max_g: f32, // the highest load factor pulled since the wheels left the ground
    pub alow: f32, // ft: the radar altitude below which it warns (the CARA's ALOW, set on the UFC)
    low_altitude: bool, // under the ALOW with the gear up and in the air
    clock: f32,   // s, for the warning's flashing
    pub gun_pipper: bool, // the gun sight's ring and dot, with the funnel; the F-16's EEGS has only the funnel
    blink: f32, // s left of blinking
    gun_rates: Vector3<f32>,    // the rates the gun sight reads, damped
    gun_velocity: Vector3<f32>, // and the velocity, in the jet's frame
}

const ALOW_DEFAULT: f32 = 300.0; // ft
const FLASH_PERIOD: f32 = 0.5; // s: on half of it, off the other half
// s: how long the gun funnel takes to follow the jet's turning and airflow - longer is steadier, and later
const GUN_DAMPING: f32 = 0.3;

impl Hud {
    pub fn new(optics: Optics) -> Hud {
        Hud { optics, max_g: 1.0, alow: ALOW_DEFAULT, low_altitude: false, clock: 0.0, gun_pipper: true, blink: 0.0, gun_rates: Vector3::zeros(), gun_velocity: Vector3::zeros() }
    }

    /*
        The F-16's: the combiner pane from the cockpit model (its "Glass" mesh), 17 cm wide and 18 tall, leaning
        35 deg back toward the pilot. The field of view leaves the sides and top to the glass; its bottom is
        where the up-front controls cover the pane from the seat.
    */
    pub fn f16() -> Hud {
        let mut hud = Hud::new(Optics {
            left: -45.0,
            right: 45.0,
            bottom: -12.8,
            top: 45.0,
            glass: vec![
                Vector3::new(-0.082, 0.844, -6.921), // bottom left
                Vector3::new(0.085, 0.844, -6.921),  // bottom right
                Vector3::new(0.085, 1.029, -6.795),  // top right
                Vector3::new(0.038, 1.039, -6.791),  // the crest
                Vector3::new(-0.034, 1.039, -6.791),
                Vector3::new(-0.082, 1.029, -6.795), // top left
            ],
        });
        hud.gun_pipper = false;
        hud
    }

    // Every physics step, after the sensors read; `gear_down`: the gear handle (landing, low is the point)
    pub fn update(&mut self, sensors: &Sensors, gear_down: bool, dt: f32) {
        if sensors.weight_on_wheels {
            self.max_g = 1.0;
        } else {
            self.max_g = self.max_g.max(sensors.load_factor);
        }
        self.clock = (self.clock + dt) % FLASH_PERIOD;
        self.blink = (self.blink - dt).max(0.0);
        // What the gun sight flies its round from, damped: raw, every twitch of the nose is a second of flight long
        let follow = 1.0 - (-dt / GUN_DAMPING).exp();
        self.gun_rates += (sensors.rates - self.gun_rates) * follow;
        self.gun_velocity += (sensors.attitude.inverse() * sensors.velocity - self.gun_velocity) * follow;
        self.low_altitude = !gear_down
            && !sensors.weight_on_wheels
            && sensors.radar_altitude.is_some_and(|height| height * FEET_PER_M < self.alow);
    }

    // `sensors` as the gun sight reads them: the turning and the airflow damped (see GUN_DAMPING)
    pub fn gun_sensors(&self, sensors: &Sensors) -> Sensors {
        let mut damped = *sensors;
        damped.rates = self.gun_rates;
        damped.velocity = sensors.attitude * self.gun_velocity;
        damped
    }

    // Something left the jet (a bomb, a tank): the picture blinks a few times
    pub fn blink(&mut self) {
        self.blink = BLINK_SECONDS;
    }

    /*
        The whole picture, uncut - the NAV page, or with `weapons` one of the weapon pages (see `Page`): the glass
        masks it where it's drawn (see `draw`), so a symbol at its edge is cut there, not dropped. `area`: what
        shows from the eye (`Optics::visible`), to hold the flight path marker inside. `gun`: the rounds left in
        its drum and where they are (gunsight.rs), None without a gun. Bottom left: the page's name, and on the
        weapon pages what's selected.
    */
    pub fn symbology(
        &self,
        sensors: &Sensors,
        area: &[Vector2<f32>],
        weapons: Option<&WeaponSymbols>,
        gun: Option<&GunCue>,
    ) -> Symbology {
        let mut picture = Symbology::default();
        if self.blink > 0.0 && (self.blink / BLINK_PERIOD) as u32 % 2 == 1 {
            return picture;
        }
        let below = TAPE_CENTER - TAPE_HALF;
        // On every page: the airspeed, the altitude and the Mach under the airspeed. The dogfight page has the
        // boxed readings alone, without their scales
        let scales = weapons.is_none_or(|weapons| weapons.page != Page::Dogfight);
        airspeed_tape(&mut picture, sensors.calibrated_airspeed * KNOTS_PER_MS, scales);
        altitude_tape(&mut picture, sensors.pressure_altitude * FEET_PER_M, scales);
        picture.text(at(-10.0, below - 1.5), format!("{:.2}", sensors.mach), Align::Left);

        let Some(weapons) = weapons else {
            flight_symbols(&mut picture, sensors, area);
            boresight(&mut picture);
            let flash_off = self.low_altitude && self.clock >= FLASH_PERIOD / 2.0;
            radar_altitude(&mut picture, sensors.radar_altitude.map(|height| height * FEET_PER_M), self.alow, flash_off);
            data(&mut picture, sensors, self.max_g);
            picture.text(at(-10.0, below - 3.9), "NAV".to_string(), Align::Left);
            return picture;
        };

        picture.text(at(-10.5, 6.0), format!("{:.1}", sensors.load_factor), Align::Left);
        picture.text(at(-10.0, below - 2.7), weapons.page.name().to_string(), Align::Left);
        if !weapons.status.is_empty() {
            picture.text(at(-10.0, below - 3.9), weapons.status.clone(), Align::Left);
        }
        // The rounds left, when the gun's in use
        let gun_in_use = weapons.gun_selected || weapons.page == Page::Dogfight;
        if let Some(gun) = gun.filter(|_| gun_in_use) {
            picture.text(at(-10.0, below - 5.1), format!("GUN {}", gun.rounds), Align::Left);
        }

        match weapons.page {
            Page::Ccip | Page::Strafe => {
                let marker = flight_symbols(&mut picture, sensors, area);
                radar_altitude(&mut picture, sensors.radar_altitude.map(|height| height * FEET_PER_M), self.alow, false);
                pipper_symbols(&mut picture, sensors, area, weapons, marker);
                return picture;
            }
            Page::Radar => {
                flight_symbols(&mut picture, sensors, area);
            }
            Page::Dogfight => {
                boresight(&mut picture);
                attitude_arc(&mut picture, sensors);
            }
        }
        weapon_symbols(&mut picture, sensors, area, weapons);
        if weapons.vertical_scan {
            vertical_scan(&mut picture);
        }
        if let Some(gun) = gun.filter(|_| gun_in_use) {
            // Locked, where to put the enemy: the pipper at its range
            let range = weapons.range.map_or(gunsight::DEFAULT_RANGE, |scale| scale.range);
            let pipper = self.gun_pipper || weapons.gun_locked;
            gunsight::draw(&mut picture, &gun.impacts, pipper.then_some(range));
        }
        picture
    }
}

// The horizon and pitch ladder, the flight path marker and the heading; where the marker is
fn flight_symbols(picture: &mut Symbology, sensors: &Sensors, area: &[Vector2<f32>]) -> Vector2<f32> {
    let path = flight_path(sensors);
    let marker = on_hud(sensors.attitude.inverse() * path)
        .map_or(Vector2::zeros(), |marker| clamp_to(area, marker, deg(1.0)));
    pitch_ladder(picture, sensors, path);
    flight_path_marker(picture, marker);
    heading_tape(picture, sensors.heading);
    marker
}

/*
    The dogfight page's horizon, the F-16's attitude awareness arc: part of a circle round the boresight on the
    ground's side, rolling with the jet - half of it flying level, more the further the nose is down, less the
    further it's up. A tick out from each end.
*/
fn attitude_arc(picture: &mut Symbology, sensors: &Sensors) {
    let up = sensors.attitude.inverse() * Vector3::y();
    let pitch = (sensors.attitude * -Vector3::z()).y.clamp(-1.0, 1.0).asin();
    let down = if up.x.hypot(up.y) > 1e-3 { (-up.y).atan2(-up.x) } else { -std::f32::consts::FRAC_PI_2 };
    let half = std::f32::consts::FRAC_PI_2 - pitch;
    if half < 0.05 {
        return;
    }
    let radius = scaled(ARC_RADIUS);
    let way = |angle: f32| Vector2::new(angle.cos(), angle.sin());
    let points: Vec<Vector2<f32>> = (0..=CIRCLE_SEGMENTS)
        .map(|step| way(down - half + 2.0 * half * step as f32 / CIRCLE_SEGMENTS as f32) * radius)
        .collect();
    picture.lines.push(Polyline { points, closed: false, round: true });
    for end in [down - half, down + half] {
        picture.line(way(end) * radius, way(end) * (radius + scaled(1.0)));
    }
}

// The vertical lock looking: a dashed line up through the nose over the strip it scans
fn vertical_scan(picture: &mut Symbology) {
    let along = |degrees: f32| Vector2::new(0.0, deg(degrees));
    let gap = 1.5; // degrees either side of the boresight, clear of the cross
    picture.dashed(along(gap), along(fire_control::VERTICAL_SCAN_UP_DEG.min(30.0)), 12);
    picture.dashed(along(-gap), along(-fire_control::VERTICAL_SCAN_DOWN_DEG.max(1.5).min(30.0)), 6);
}

/*
    The A-G pipper (CCIP) on where the bomb (or the rounds) would hit now, with the fall line to it from the flight
    path marker. A pipper off the glass is held at its edge, crossed out: the impact point isn't what's under it.
    Under the altitude: the range and the time to impact.
*/
fn pipper_symbols(
    picture: &mut Symbology,
    sensors: &Sensors,
    area: &[Vector2<f32>],
    weapons: &WeaponSymbols,
    marker: Vector2<f32>,
) {
    let below = TAPE_CENTER - TAPE_HALF;
    let Some(ccip) = weapons.ccip else { return };
    // Behind the jet's nose: held at the bottom
    let place = on_hud(sensors.attitude.inverse() * ccip.direction).unwrap_or_else(|| Vector2::new(0.0, -1.0));
    let pipper = clamp_to(area, place, scaled(1.0));
    let radius = scaled(0.7);
    picture.circle(pipper, radius, 24);
    picture.circle(pipper, scaled(0.08), 8);
    if let Some(toward) = (pipper - marker).try_normalize(1e-6) {
        let start = marker + toward * scaled(0.5);
        if (pipper - start).dot(&toward) > radius {
            picture.line(start, pipper - toward * radius);
        }
    }
    if pipper != place {
        picture.line(pipper - Vector2::new(radius, radius), pipper + Vector2::new(radius, radius));
        picture.line(pipper + Vector2::new(-radius, radius), pipper + Vector2::new(radius, -radius));
    }
    picture.text(
        at(ALTITUDE_X + 0.3, below - 4.1),
        format!("{:.1}KM {:.0}S", ccip.range / 1_000.0, ccip.seconds),
        Align::Left,
    );
}

// Where the jet goes, in the world: the INS velocity, or the nose while it barely moves
fn flight_path(sensors: &Sensors) -> Vector3<f32> {
    sensors
        .velocity
        .try_normalize(1.0)
        .unwrap_or_else(|| sensors.attitude * -Vector3::z())
}

// The gun cross: a small cross with a gap at the boresight
fn boresight(picture: &mut Symbology) {
    let (gap, end) = (scaled(0.3), scaled(1.0));
    for direction in [Vector2::x(), -Vector2::x(), Vector2::y(), -Vector2::y()] {
        picture.line(direction * gap, direction * end);
    }
}

// A circle with wings and a tail, always upright on the HUD
fn flight_path_marker(picture: &mut Symbology, center: Vector2<f32>) {
    let radius = scaled(0.45);
    picture.circle(center, radius, 16);
    for side in [-1.0, 1.0] {
        picture.line(
            center + Vector2::new(side * radius, 0.0),
            center + Vector2::new(side * (radius + scaled(0.9)), 0.0),
        );
    }
    picture.line(center + Vector2::new(0.0, radius), center + Vector2::new(0.0, radius + scaled(0.5)));
}

/*
    A rung for every 5 degrees of pitch, in the world: at elevation e above the horizon, toward the flight
    path's heading. Each one lies on the plane square to its center direction, so it's straight on the HUD
    too; its `side` (level, to the right) and `rise` (up along the sky) are that plane's axes. Drawn only
    within 25 degrees of the flight path, the rest would be clipped anyway.
*/
fn pitch_ladder(picture: &mut Symbology, sensors: &Sensors, path: Vector3<f32>) {
    let world_up = Vector3::y();
    let level = Vector3::new(path.x, 0.0, path.z)
        .try_normalize(1e-3)
        .or_else(|| {
            let nose = sensors.attitude * -Vector3::z();
            Vector3::new(nose.x, 0.0, nose.z).try_normalize(1e-3)
        });
    let Some(level) = level else { return };
    let side = level.cross(&world_up);
    let path_elevation = path.y.clamp(-1.0, 1.0).asin().to_degrees();
    let to_body = sensors.attitude.inverse();

    for step in -18..=18 {
        let elevation = step as f32 * 5.0;
        if (elevation - path_elevation).abs() > 25.0 || elevation.abs() >= 90.0 {
            continue;
        }
        let e = elevation.to_radians();
        let center = level * e.cos() + world_up * e.sin();
        let rise = world_up * e.cos() - level * e.sin();
        // A point on the rung's plane: `along` to the right, `up` along the sky (tangents)
        let point = |along: f32, up: f32| on_hud(to_body * (center + side * along + rise * up));

        let (gap, half) = if step == 0 { (scaled(2.0), scaled(40.0)) } else { (scaled(2.0), scaled(5.0)) };
        let tick = scaled(0.8) * -elevation.signum(); // toward the horizon
        for hand in [-1.0, 1.0] {
            let (Some(inner), Some(outer)) = (point(hand * gap, 0.0), point(hand * half, 0.0)) else {
                continue;
            };
            if step == 0 {
                // The horizon: across the whole glass, unbroken
                picture.line(inner, outer);
                continue;
            }
            if elevation > 0.0 {
                picture.line(inner, outer);
            } else {
                picture.dashed(inner, outer, 3);
            }
            if let Some(end) = point(hand * half, tick) {
                picture.line(outer, end);
            }
            // The number past the end, banked with the rung
            if let Some(label) = point(hand * (half + scaled(1.3)), tick / 2.0) {
                let tilt = (outer - inner) * hand;
                picture.texts.push(HudText {
                    at: label,
                    text: format!("{}", elevation.abs() as i32),
                    size: TEXT_SIZE,
                    align: Align::Center,
                    tilt: tilt.y.atan2(tilt.x),
                });
            }
        }
    }
}

// Calibrated knots, ±50 kt in view: a tick every 10, a number every 50, the reading boxed at the middle
fn airspeed_tape(picture: &mut Symbology, knots: f32, scale: bool) {
    let per_knot = (scaled(TAPE_CENTER + TAPE_HALF) - scaled(TAPE_CENTER - TAPE_HALF)) / 100.0;
    let middle = scaled(TAPE_CENTER);
    let x = scaled(AIRSPEED_X);
    let first = ((knots - 50.0) / 10.0).ceil() as i32;
    for mark in (first..=first + 10).filter(|_| scale) {
        let value = mark * 10;
        if value < 0 || (value as f32 - knots).abs() > 50.0 {
            continue;
        }
        let y = middle + (value as f32 - knots) * per_knot;
        let long = value % 50 == 0;
        picture.line(Vector2::new(x, y), Vector2::new(x - scaled(if long { LONG_TICK } else { SHORT_TICK }), y));
        if long && (y - middle).abs() > scaled(0.8) {
            picture.text(Vector2::new(x - scaled(0.9), y), value.to_string(), Align::Right);
        }
    }
    // The caret pointing at the tape, and the reading in its box
    if scale {
        picture.path(&[
            Vector2::new(x + scaled(0.7), middle + scaled(0.3)),
            Vector2::new(x + scaled(0.15), middle),
            Vector2::new(x + scaled(0.7), middle - scaled(0.3)),
        ]);
    }
    let reading = Vector2::new(x - scaled(2.2), middle);
    picture.rectangle(reading, Vector2::new(scaled(1.2), scaled(0.5)));
    picture.text(reading, format!("{:.0}", knots.max(0.0)), Align::Center);
}

// Feet on 29.92, ±500 ft in view: a tick every 100, a number every 500 ("10,5" for 10,500), the reading boxed
fn altitude_tape(picture: &mut Symbology, feet: f32, scale: bool) {
    let per_foot = (scaled(TAPE_CENTER + TAPE_HALF) - scaled(TAPE_CENTER - TAPE_HALF)) / 1_000.0;
    let middle = scaled(TAPE_CENTER);
    let x = scaled(ALTITUDE_X);
    let first = ((feet - 500.0) / 100.0).ceil() as i32;
    for mark in (first..=first + 10).filter(|_| scale) {
        let value = mark * 100;
        if (value as f32 - feet).abs() > 500.0 {
            continue;
        }
        let y = middle + (value as f32 - feet) * per_foot;
        let long = value % 500 == 0;
        picture.line(Vector2::new(x, y), Vector2::new(x + scaled(if long { LONG_TICK } else { SHORT_TICK }), y));
        if long && (y - middle).abs() > scaled(0.8) {
            let label = format!("{},{}", value / 1_000, (value % 1_000).abs() / 100);
            picture.text(Vector2::new(x + scaled(0.9), y), label, Align::Left);
        }
    }
    if scale {
        picture.path(&[
            Vector2::new(x - scaled(0.7), middle + scaled(0.3)),
            Vector2::new(x - scaled(0.15), middle),
            Vector2::new(x - scaled(0.7), middle - scaled(0.3)),
        ]);
    }
    let reading = Vector2::new(x + scaled(2.4), middle);
    picture.rectangle(reading, Vector2::new(scaled(1.4), scaled(0.5)));
    picture.text(reading, thousands((feet / 10.0).round() as i32 * 10), Align::Center);
}

/*
    Under the altitude tape, the F-16's way: the radar altitude boxed, "R" and five digits ("R 01,250"), dashes
    when the radar altimeter reads nothing; under it the ALOW setting ("AL 300"). Below the ALOW (gear up) the
    box and its reading flash; `flash_off`: this is the dark half.
*/
fn radar_altitude(picture: &mut Symbology, feet: Option<f32>, alow: f32, flash_off: bool) {
    let below = TAPE_CENTER - TAPE_HALF;
    if !flash_off {
        let reading = at(ALTITUDE_X + 2.2, below - 1.5);
        picture.rectangle(reading, Vector2::new(scaled(1.9), scaled(0.5)));
        let text = match feet {
            // Tens of feet, like the altitude box
            Some(feet) => {
                let feet = ((feet / 10.0).round() as i32 * 10).clamp(0, 99_999);
                format!("R {:02},{:03}", feet / 1_000, feet % 1_000)
            }
            None => "R --,---".to_string(),
        };
        picture.text(reading, text, Align::Center);
    }
    picture.text(at(ALTITUDE_X + 0.3, below - 2.9), format!("AL {:.0}", alow), Align::Left);
}

// "10,520"
pub(super) fn thousands(value: i32) -> String {
    let digits = value.abs().to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    if value < 0 {
        format!("-{grouped}")
    } else {
        grouped
    }
}

// ±15 degrees in view: a tick every 5, the tens every 10 ("09" for 090), the caret above the reading
fn heading_tape(picture: &mut Symbology, heading: f32) {
    let per_degree = scaled(HEADING_HALF) / 15.0;
    let y = scaled(HEADING_Y);
    let first = ((heading - 15.0) / 5.0).ceil() as i32;
    for mark in first..=first + 6 {
        let value = mark * 5;
        let offset = value as f32 - heading;
        if offset.abs() > 15.0 {
            continue;
        }
        let x = offset * per_degree;
        let long = value.rem_euclid(10) == 0;
        picture.line(Vector2::new(x, y), Vector2::new(x, y - scaled(if long { 0.5 } else { 0.25 })));
        if long {
            let tens = value.rem_euclid(360) / 10;
            let label = format!("{:02}", if tens == 0 { 36 } else { tens });
            picture.text(Vector2::new(x, y - scaled(1.1)), label, Align::Center);
        }
    }
    picture.path(&[
        Vector2::new(-scaled(0.3), y + scaled(0.6)),
        Vector2::new(0.0, y + scaled(0.1)),
        Vector2::new(scaled(0.3), y + scaled(0.6)),
    ]);
}

// G at the top left; Mach and the highest G pulled under the airspeed
fn data(picture: &mut Symbology, sensors: &Sensors, max_g: f32) {
    picture.text(at(-10.5, 6.0), format!("{:.1}", sensors.load_factor), Align::Left);
    let below = TAPE_CENTER - TAPE_HALF;
    picture.text(at(-10.0, below - 2.7), format!("{:.1}", max_g), Align::Left);
}

// The weapon line, the seeker's diamond or lock box, the range scale (see the module doc)
fn weapon_symbols(picture: &mut Symbology, sensors: &Sensors, area: &[Vector2<f32>], weapons: &WeaponSymbols) {
    let below = TAPE_CENTER - TAPE_HALF;
    let to_body = sensors.attitude.inverse();
    match weapons.seeker {
        Some(SeekerMark::Diamond(direction)) if weapons.page == Page::Dogfight => {
            // Not while the vertical lock's line is up
            if let Some(center) = on_hud(to_body * direction).filter(|_| !weapons.vertical_scan) {
                let half = scaled(DIAMOND_HALF);
                picture.line(center - Vector2::new(half, 0.0), center + Vector2::new(half, 0.0));
                picture.line(center - Vector2::new(0.0, half), center + Vector2::new(0.0, half));
            }
        }
        Some(SeekerMark::Diamond(direction)) => {
            if let Some(center) = on_hud(to_body * direction) {
                let half = scaled(DIAMOND_HALF);
                picture.path(&[
                    center + Vector2::new(0.0, half),
                    center + Vector2::new(half, 0.0),
                    center + Vector2::new(0.0, -half),
                    center + Vector2::new(-half, 0.0),
                    center + Vector2::new(0.0, half),
                ]);
            }
        }
        Some(SeekerMark::Locked(direction)) => {
            let body = to_body * direction;
            let half = scaled(LOCK_BOX_HALF);
            match on_hud(body).filter(|center| clamp_to(area, *center, half) == *center) {
                Some(center) => picture.rectangle(center, Vector2::new(half, half)),
                None => lock_arrow(picture, area, Vector2::new(body.x, body.y)),
            }
        }
        None => {}
    }

    if let Some(scale) = weapons.range {
        // On the dogfight page where the altitude's scale would be, inside its reading
        let x = scaled(if weapons.page == Page::Dogfight { ALTITUDE_X } else { RANGE_SCALE_X });
        let (bottom, top) = (scaled(below), scaled(TAPE_CENTER + TAPE_HALF));
        let height = |range: f32| bottom + (range / scale.top.max(1.0)).clamp(0.0, 1.0) * (top - bottom);
        picture.line(Vector2::new(x, bottom), Vector2::new(x, top));
        for range in [scale.min_range, scale.max_range] {
            let y = height(range);
            picture.line(Vector2::new(x, y), Vector2::new(x + scaled(LONG_TICK), y));
        }
        // The caret, pointing at the line from the right
        let y = height(scale.range);
        let tip = Vector2::new(x + scaled(0.15), y);
        let (upper, lower) = (
            Vector2::new(x + scaled(0.9), y + scaled(0.4)),
            Vector2::new(x + scaled(0.9), y - scaled(0.4)),
        );
        picture.path(&[upper, tip, lower]);
        if scale.in_range {
            picture.line(upper, lower);
        }
    }
}

// A target off the HUD: an arrow just inside its edge, the way to turn to it
pub(super) fn lock_arrow(picture: &mut Symbology, area: &[Vector2<f32>], way: Vector2<f32>) {
    let Some(way) = way.try_normalize(1e-6) else { return };
    let center = clamp_to(area, way * 10.0, deg(3.0));
    let across = Vector2::new(-way.y, way.x);
    let (length, half_width) = (scaled(1.4), scaled(0.7));
    let tip = center + way * length / 2.0;
    let base = center - way * length / 2.0;
    picture.path(&[tip, base + across * half_width, base - across * half_width, tip]);
}

/*
    A polyline's segments as the engine's line instances: each knows the points before and after it, so every corner
    is one join - round (`round`), or mitred (bevelled by the shader where it'd spike too far); the open ends are
    square.
*/
pub(crate) fn polyline(points: &[[f32; 3]], closed: bool, round: bool, color: [f32; 4], width: f32) -> Vec<LineInstance> {
    let join = if round { LineInstance::JOIN_ROUND } else { LineInstance::JOIN_MITER };
    let count = points.len();
    if count < 2 {
        return vec![];
    }
    let closed = closed && count >= 3;
    let segments = if closed { count } else { count - 1 };
    (0..segments)
        .map(|index| {
            let (from, to) = (index, (index + 1) % count);
            let before = if closed { Some((from + count - 1) % count) } else { from.checked_sub(1) };
            let after = if closed { Some((to + 1) % count) } else { (to + 1 < count).then_some(to + 1) };
            LineInstance {
                prev: before.map_or(points[from], |index| points[index]),
                start: points[from],
                end: points[to],
                next: after.map_or(points[to], |index| points[index]),
                color,
                width,
                ends: [
                    if before.is_some() { join } else { LineInstance::CAP_SQUARE },
                    if after.is_some() { join } else { LineInstance::CAP_SQUARE },
                ],
            }
        })
        .collect()
}

// Empties the HUD's sets: nothing shows unless it's drawn again this frame
pub fn clear(app: &mut App) {
    if let Some(lines) = app.visuals.render_sets.get_lines_mut(HUD_LINES) {
        lines.dynamic.clear();
    }
    if let Some(text) = app.visuals.render_sets.get_text_mut(HUD_TEXT) {
        text.clear();
    }
}

// The camera the HUD is seen through: the pilot's eye, where it looks, its vertical field of view (degrees)
pub struct View {
    pub eye: Vector3<f32>,
    pub rotation: UnitQuaternion<f32>,
    pub fovy: f32,
}

/*
    The picture at infinity: each place on the HUD is a direction from the jet (x, y, -1 in its frame), drawn
    `COLLIMATION` meters from the eye along it. `attitude` is the jet's as it's drawn this frame, so the
    conformal symbols stay on what they point at. All of it is drawn, masked to `area` (what shows through the
    glass) on the screen, pixel by pixel: the eye and the camera are the same point, so the area's outline is
    where the glass's edges are on the screen.
*/
pub fn draw(app: &mut App, picture: &Symbology, area: &[Vector2<f32>], view: &View, attitude: UnitQuaternion<f32>) {
    let (width, height) = (app.window.pixel_size.width as f32, app.window.pixel_size.height as f32);
    let focal = 1.0 / (view.fovy.to_radians() / 2.0).tan();
    let on_screen = |point: &Vector2<f32>| {
        let seen = view.rotation.inverse() * (attitude * Vector3::new(point.x, point.y, -1.0));
        (seen.z < -1e-4).then(|| {
            let (x, y) = (seen.x / -seen.z * focal * height / width, seen.y / -seen.z * focal);
            [(x + 1.0) / 2.0 * width, (1.0 - y) / 2.0 * height]
        })
    };
    // Looking away, past where the glass can be seen: nothing to draw
    let Some(outline) = area.iter().map(on_screen).collect::<Option<Vec<[f32; 2]>>>() else {
        return;
    };
    let Some(mask) = convex_mask(&outline, 0.0) else { return };
    let width = line_width(app, view.fovy);
    collimated(app, picture, (HUD_LINES, HUD_TEXT), Some(mask), view.eye, attitude, COLOR, width);
}

/*
    A picture at infinity, into the `sets` (lines, text: in the world) - masked to `mask` on the screen, or not
    at all: each place on it is a direction (x, y, -1) in `frame` (the jet's for the HUD, the head's for the
    helmet), drawn `COLLIMATION` meters from the eye along it.
*/
pub(super) fn collimated(
    app: &mut App,
    picture: &Symbology,
    sets: (&str, &str),
    mask: Option<Vec<[f32; 3]>>,
    eye: Vector3<f32>,
    frame: UnitQuaternion<f32>,
    color: [f32; 4],
    width: f32,
) {
    let world = |point: Vector2<f32>| eye + frame * Vector3::new(point.x, point.y, -1.0).normalize() * COLLIMATION;

    if let Some(lines) = app.visuals.render_sets.get_lines_mut(sets.0) {
        lines.mask = mask.clone();
        for line in &picture.lines {
            let points: Vec<[f32; 3]> = line.points.iter().map(|point| world(*point).into()).collect();
            lines.dynamic.extend(polyline(&points, line.closed, line.round, color, width));
        }
    }

    if let Some(text) = app.visuals.render_sets.get_text_mut(sets.1) {
        text.mask = mask;
        for label in &picture.texts {
            let size = scaled(label.size);
            let along = Vector2::new(label.tilt.cos(), label.tilt.sin());
            let half_width = label.text.chars().count() as f32 * CHAR_WIDTH * size / 2.0;
            let center = match label.align {
                Align::Left => label.at + along * half_width,
                Align::Center => label.at,
                Align::Right => label.at - along * half_width,
            };
            let right = frame * Vector3::new(along.x, along.y, 0.0);
            let up = frame * Vector3::new(-along.y, along.x, 0.0);
            text.push(&label.text, HUD_FONT, TextFrame::world(world(center), right, up, size * COLLIMATION), color);
        }
    }
}
