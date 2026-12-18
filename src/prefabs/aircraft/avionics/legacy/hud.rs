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
    - Airspeed (left, calibrated knots), altitude (right, feet, altimeter on 29.92) and heading (top, with its reading boxed) tapes.
    - G (top left), Mach and the highest G pulled (below the airspeed).
    - Radar altitude boxed under the altitude tape, and the ALOW setting under it; the box flashes below the
      ALOW with the gear up.
    - The page's name ("NAV"), bottom left.

    The weapon pages (see `Page`, and weapons.rs) all keep the airspeed and altitude tapes and the Mach, and put
    under the page's name what's selected ("AIM-9X x4", "MK-82 x2", "GUN 511"):
    - AAM (A-A, the radar's - BVR): the flight symbology, no gun cross or seeker diamond;
    - DGFT (A-A up close): no pitch ladder or heading - the gun cross, the attitude arc for a horizon, the
      seeker's diamond (small and bold) where it rests, and the gun funnel (gunsight.rs; on AAM too with the gun
      picked);
    - CCIP and STRF (A-G): the flight symbology and the pipper.
    In A-A, locked, a box on the target - flashing while it's in range - or, off the HUD, an arrow at its edge
    pointing the way. And the launch zone (DLZ), its bottom 0 and its top the seeker's range:
    - on AAM the F-16's, left of the altitude tape: the scale's range (nm) on top, a bracket from the shortest to
      the longest range, a box in it up to the no-escape range, and the caret on the left at the target's range
      with the closure (knots) beside it - closed into a triangle while in range;
    - on DGFT a plain scale where the altitude's would be: ticks at the shortest and longest range, the caret.
    The vertical lock looking is a dashed line up through the nose.

    The gun cross (the nose) sits high on the glass, as on the F-16: the layout hangs below it. The attitude arc
    is centred on the layout, not on the cross.

    How it's shown is the aircraft's own (`Display`, `Hud::f16`, `Hud::screen`), and so is its layout (`HudLayout`,
    tuned while the game runs in the multitool's HUD tab):
    - Glass: a combiner pane in front of the pilot, collimated: symbols are directions from the eye, masked to the
      glass as the eye sees it (the F-16's).
    - Screen: no pane - the view is a camera's (an MQ-9's nose sensor), so the picture is a display over the
      whole window (`Hud::screen_symbology`): the jet's own data and attitude, whichever way the camera looks. The
      left side holds the speed and its rate, the right one the altitude and its rate (the vertical speed), the
      top the heading, and the middle the jet's attitude: the horizon and pitch ladder, the flight path marker and
      the cross. All of it keeps its size on the screen whatever the zoom.

    Letting a bomb or a tank go makes the picture blink (`blink`).
*/

use std::sync::Mutex;

use nalgebra::{UnitQuaternion, Vector2, Vector3};
use pankarta_software::prelude::App;
use pankarta_software::visuals::sdf_text::TextFrame;
use pankarta_software::visuals::thick_lines::{convex_mask, LineInstance, WidthUnit};

use super::gunsight::{self, GunCue};
use crate::prefabs::aircraft::avionics::fire_control;
use crate::prefabs::aircraft::sensors::sensors::Sensors;
use crate::ui::HUD_SYMBOL_FONT;

// The render sets it draws in, registered by the scene and drawn after the world
pub const HUD_LINES: &str = "hud_lines";
pub const HUD_TEXT: &str = "hud_text";

pub(in crate::prefabs::aircraft::avionics) const KNOTS_PER_MS: f32 = 1.943_844;
pub(in crate::prefabs::aircraft::avionics) const FEET_PER_M: f32 = 3.280_84;

pub(super) const COLLIMATION: f32 = 1_000.0; // m ahead of the eye its picture is drawn: far enough to be at infinity
                                             // Opaque: each line's ends overlap the next one's, and see-through those overlaps showed as dots at every joint
                                             // (a circle's segments looked beaded)
pub(super) const COLOR: [f32; 4] = [0.239, 0.980, 0.290, 1.0]; // 3DFA4A
                                                               /*
                                                                   How thick the lines are, in one of two ways:
                                                                   - `Units`: that many degrees of the picture, like its sizes - it grows zoomed in and shrinks zoomed out with
                                                                     the rest of it. For what's a projection into the world: the glass's HUD (0.056 is about 0.75 px at 70
                                                                     degrees on 1080 lines).
                                                                   - `Pixels`: that many pixels on a 1080-line window (more on a taller one), the same at any zoom. The glass's and the
                                                                     helmet's use it: their pictures zoom with the world, but their lines don't thicken with it. A screen's
                                                                     HUD is a share of the window.
                                                               */
#[derive(Clone, Copy, Debug)]
pub(super) enum LineWidth {
    Pixels(f32),
    Units(f32),
}
pub(super) const HUD_LINE_WIDTH: LineWidth = LineWidth::Units(0.03); // the picture zooms, its lines don't thicken
pub(super) const SCREEN_LINE_WIDTH: LineWidth = LineWidth::Units(0.1);
// A line in units is never thinner than this on screen (px on a 1080-line window), zoomed out or far
const LINE_MIN_PIXELS: f32 = 0.3;
// The symbology's letters, thicker than the font draws them (see SdfText::boldness): at this size its strokes get under a pixel
const HUD_TEXT_BOLDNESS: f32 = 0.0;
pub(in crate::prefabs::aircraft::avionics) const REFERENCE_FOV: f32 = 70.0; // degrees, vertical

// The lines' width as the lines are drawn with it: a number, and what it's in - a window-fixed picture's (screen HUD,
// helmet) or the glass's
// `window_fovy`: for a screen HUD, whose picture is a share of the window whatever the zoom - its vertical field of view,
// so a width in units is that share of the window too (as its text and symbols are), not the world's
pub(super) fn line_width(app: &App, screen: bool, window_fovy: Option<f32>) -> (f32, WidthUnit) {
    match if screen {
        SCREEN_LINE_WIDTH
    } else {
        HUD_LINE_WIDTH
    } {
        LineWidth::Pixels(pixels) => (
            pixels * app.window.pixel_size.height as f32 / 1080.0,
            WidthUnit::Pixels,
        ),
        LineWidth::Units(degrees) => {
            let fixed = window_fovy.map_or(1.0, |fovy| {
                (fovy.to_radians() / 2.0).tan() / (REFERENCE_FOV.to_radians() / 2.0).tan()
            });
            (degrees.to_radians() * COLLIMATION * fixed, WidthUnit::World)
        }
    }
}

/*
    What can be tuned while the game runs (the multitool's HUD tab). Angles in degrees, x right and y up.
*/
#[derive(Clone, Copy, Debug)]
pub struct HudLayout {
    // The whole picture's size (the helmet display's too): every place and size below is multiplied by it,
    // around the boresight, so it keeps its proportions. The ladder's 5 degrees between rungs and where the
    // flight path marker sits never scale (they're the world's), nor does the glass (`Optics`)
    pub scale: f32,
    pub shift_x: f32, // the layout (tapes, heading, texts, arc) moved over the glass
    pub shift_y: f32,
    pub cross_x: f32, // the gun cross off the nose: 0 is where the rounds go
    pub cross_y: f32,
    pub cross_size: f32, // of its usual size
    pub arc_x: f32,      // the attitude arc from the middle of the layout
    pub arc_y: f32,
    pub arc_radius: f32,
    // The layout stays at the same place on the glass when the cockpit camera's eye is moved
    pub follows_camera: bool,
}

impl HudLayout {
    // The F-16's combiner: its layout hangs below the cross, up on the glass
    pub const F16: HudLayout = HudLayout {
        scale: 0.55,
        shift_x: 0.0,
        shift_y: 1.0,
        cross_x: 0.0,
        cross_y: 3.0,
        cross_size: 1.0,
        arc_x: 0.0,
        arc_y: 0.0,
        arc_radius: 6.5,
        follows_camera: true,
    };

    // A screen's: the layout round the middle of the picture, at its full size
    pub const SCREEN: HudLayout = HudLayout {
        scale: 1.0,
        shift_y: 0.0,
        follows_camera: false,
        ..HudLayout::F16
    };
}

// The layout of the HUD that's drawing (set by `Hud::symbology`): what `scaled` and the rest read, so the
// functions below don't each carry it
static ACTIVE_LAYOUT: Mutex<HudLayout> = Mutex::new(HudLayout::F16);

// The layout the next drawing reads (see ACTIVE_LAYOUT), for the display system to set while its symbols are here
pub(in crate::prefabs::aircraft::avionics) fn use_layout(layout: HudLayout) {
    *ACTIVE_LAYOUT.lock().unwrap() = layout;
}

fn layout() -> HudLayout {
    *ACTIVE_LAYOUT.lock().unwrap()
}
const TEXT_SIZE: f32 = 0.6; // degrees
pub(super) const CHAR_WIDTH: f32 = 0.6; // of the text size, to place text by its edge

// Where things sit, in degrees off the boresight (x right, y up)
pub(in crate::prefabs::aircraft::avionics) const TAPE_CENTER: f32 = -8.0;
pub(in crate::prefabs::aircraft::avionics) const TAPE_HALF: f32 = 4.5; // each tape's half height
const AIRSPEED_X: f32 = -9.5;
const ALTITUDE_X: f32 = 9.5;
const HEADING_Y: f32 = -17.0; // the tape's ticks: the numbers and the boxed reading hang under them
const HEADING_HALF: f32 = 6.0;
pub(in crate::prefabs::aircraft::avionics) const G_Y: f32 = 1.0; // the G, top left: level with the gun cross
const LONG_TICK: f32 = 0.6;
const SHORT_TICK: f32 = 0.3;

// A place on the HUD from an angle off the boresight
pub(in crate::prefabs::aircraft::avionics) fn deg(angle: f32) -> f32 {
    angle.to_radians().tan()
}

// A place or size in the layout, from degrees, scaled by the layout's scale
pub(in crate::prefabs::aircraft::avionics) fn scaled(angle: f32) -> f32 {
    deg(angle * layout().scale)
}

pub(in crate::prefabs::aircraft::avionics) fn at(x: f32, y: f32) -> Vector2<f32> {
    Vector2::new(scaled(x), scaled(y))
}

// A direction in the jet's frame on the HUD, if it's ahead
pub(in crate::prefabs::aircraft::avionics) fn on_hud(body: Vector3<f32>) -> Option<Vector2<f32>> {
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
        let glass: Option<Vec<Vector2<f32>>> = self
            .glass
            .iter()
            .map(|corner| on_hud(corner - eye))
            .collect();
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
pub(in crate::prefabs::aircraft::avionics) fn clamp_to(
    area: &[Vector2<f32>],
    point: Vector2<f32>,
    margin: f32,
) -> Vector2<f32> {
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
        let normal = if normal.dot(&(middle - from)) < 0.0 {
            -normal
        } else {
            normal
        };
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
    Radar, // A-A, the radar's: the flight symbology with the missile's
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
    pub no_escape: f32, // m: the no-escape zone's top
    pub closure: f32,   // m/s, + closing
    pub top: f32,
    pub in_range: bool,
}

const DIAMOND_HALF: f32 = 0.55; // degrees, corner to center
const DIAMOND_WEIGHT: f32 = 2.2; // the diamond's lines, this many times as thick as the rest
const BLINK_SECONDS: f32 = 0.4; // how long it blinks when something leaves the jet
pub(in crate::prefabs::aircraft::avionics) const BLINK_PERIOD: f32 = 0.1; // s shown, then as long hidden
const LOCK_BOX_HALF: f32 = 1.5;
// The HSD's mark: its diamond's half width (deg)
const MARK_DIAMOND_HALF: f32 = 1.2;
const DLZ_X: f32 = 7.0; // the AAM page's launch zone: its line, left of the altitude tape
const NM: f32 = 1_852.0; // m

/*
    One stroke of the picture: a polyline through its points, drawn as one line (the engine's polylines: each corner
    a single mitred join, never two segments overlapping), back to the first point when it's `closed`.
*/
#[derive(Clone, Debug)]
pub struct Polyline {
    pub points: Vec<Vector2<f32>>,
    pub closed: bool,
    pub round: bool, // its corners joined round (a circle's), not mitred
    pub weight: f32, // its width, of the picture's line width: 1 for most, more for a bold symbol
}

const CIRCLE_SEGMENTS: usize = 72; // the fewest a circle's drawn with: no facets even big on the screen

/*
    The camera a screen HUD is drawn over (see `Display`): what its zoom and its shape are.
*/
#[derive(Clone, Copy, Debug)]
pub struct ScreenView {
    pub fovy: f32, // degrees, the camera's vertical field of view
    pub aspect: f32,
    pub rotation: UnitQuaternion<f32>, // where it looks
}

/*
    How the layout's parts are placed: `shift` (tangents) over the glass or screen, and `fixed`, what they're
    multiplied by after it - 1 on a glass; on a screen what the zoom takes off them so they keep their size on
    the picture (the view the layout was drawn up for is REFERENCE_FOV). `reach`: on a screen, how far from its
    center its corners are (degrees), for what has to fill it.
*/
#[derive(Clone, Copy)]
pub(in crate::prefabs::aircraft::avionics) struct Placing {
    pub(in crate::prefabs::aircraft::avionics) shift: Vector2<f32>,
    pub(in crate::prefabs::aircraft::avionics) fixed: f32,
    pub(in crate::prefabs::aircraft::avionics) reach: Option<f32>,
}

impl Placing {
    pub(in crate::prefabs::aircraft::avionics) fn moved(self, by: Vector2<f32>) -> Placing {
        Placing {
            shift: self.shift + by,
            ..self
        }
    }
}

// The picture: lines and text on the HUD's tangent plane
#[derive(Default)]
pub struct Symbology {
    pub lines: Vec<Polyline>,
    pub texts: Vec<HudText>,
}

impl Symbology {
    pub(in crate::prefabs::aircraft::avionics) fn line(
        &mut self,
        from: Vector2<f32>,
        to: Vector2<f32>,
    ) {
        self.lines.push(Polyline {
            points: vec![from, to],
            closed: false,
            round: false,
            weight: 1.0,
        });
    }

    // Through `points`; one that ends where it starts is a closed loop (its corner there joined too)
    pub(in crate::prefabs::aircraft::avionics) fn path(&mut self, points: &[Vector2<f32>]) {
        let loops = points.len() > 3 && (points[0] - points[points.len() - 1]).norm() < 1e-6;
        let points = if loops {
            &points[..points.len() - 1]
        } else {
            points
        };
        if points.len() >= 2 {
            self.lines.push(Polyline {
                points: points.to_vec(),
                closed: loops,
                round: false,
                weight: 1.0,
            });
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
    pub(in crate::prefabs::aircraft::avionics) fn circle(
        &mut self,
        center: Vector2<f32>,
        radius: f32,
        segments: usize,
    ) {
        let segments = segments.max(CIRCLE_SEGMENTS);
        let points: Vec<Vector2<f32>> = (0..segments)
            .map(|step| {
                let angle = std::f32::consts::TAU * step as f32 / segments as f32;
                center + Vector2::new(angle.cos(), angle.sin()) * radius
            })
            .collect();
        self.lines.push(Polyline {
            points,
            closed: true,
            round: true,
            weight: 1.0,
        });
    }

    pub(in crate::prefabs::aircraft::avionics) fn rectangle(
        &mut self,
        center: Vector2<f32>,
        half: Vector2<f32>,
    ) {
        let corner = |x: f32, y: f32| center + Vector2::new(half.x * x, half.y * y);
        let points = vec![
            corner(-1.0, -1.0),
            corner(1.0, -1.0),
            corner(1.0, 1.0),
            corner(-1.0, 1.0),
        ];
        self.lines.push(Polyline {
            points,
            closed: true,
            round: false,
            weight: 1.0,
        });
    }

    // What `draw` puts in, placed (moved, and on a screen sized for the zoom - see `Placing`)
    pub(in crate::prefabs::aircraft::avionics) fn shifted<T>(
        &mut self,
        placing: Placing,
        draw: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let (lines, texts) = (self.lines.len(), self.texts.len());
        let drawn = draw(self);
        for point in self.lines[lines..]
            .iter_mut()
            .flat_map(|line| line.points.iter_mut())
        {
            *point = (*point + placing.shift) * placing.fixed;
        }
        for text in &mut self.texts[texts..] {
            text.at = (text.at + placing.shift) * placing.fixed;
            text.size *= placing.fixed;
        }
        drawn
    }

    pub(in crate::prefabs::aircraft::avionics) fn text(
        &mut self,
        at: Vector2<f32>,
        text: String,
        align: Align,
    ) {
        self.texts.push(HudText {
            at,
            text,
            size: TEXT_SIZE,
            align,
            tilt: 0.0,
        });
    }
}

// How a HUD is shown (see the module doc)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Display {
    Glass,
    Screen,
}

pub struct Hud {
    pub optics: Optics,
    pub display: Display,
    pub layout: HudLayout,                                 // as it's tuned now
    pub base_layout: HudLayout, // as the aircraft has it (what Reset goes back to)
    design_eye: Option<Vector3<f32>>, // the eye the layout was drawn up from (see HudLayout::follows_camera)
    pub(in crate::prefabs::aircraft::avionics) max_g: f32, // the highest load factor pulled since the wheels left the ground
    pub alow: f32, // ft: the radar altitude below which it warns (the CARA's ALOW, set on the UFC)
    pub(in crate::prefabs::aircraft::avionics) low_altitude: bool, // under the ALOW with the gear up and in the air
    pub(in crate::prefabs::aircraft::avionics) clock: f32,         // s, for the warning's flashing
    pub gun_pipper: bool, // the gun sight's ring and dot, with the funnel; the F-16's EEGS has only the funnel
    pub(in crate::prefabs::aircraft::avionics) blink: f32, // s left of blinking
    gun_rates: Vector3<f32>, // the rates the gun sight reads, damped
    gun_velocity: Vector3<f32>, // and the velocity, in the jet's frame
    last_knots: Option<f32>, // the airspeed at the last step, for its rate
    speed_rate: f32,      // kt/s, damped
}

const ALOW_DEFAULT: f32 = 300.0; // ft
pub(in crate::prefabs::aircraft::avionics) const FLASH_PERIOD: f32 = 0.5; // s: on half of it, off the other half
                                                                          // s: how long the gun funnel takes to follow the jet's turning and airflow - longer is steadier, and later
const GUN_DAMPING: f32 = 0.3;
const SPEED_RATE_DAMPING: f32 = 0.6; // s: how long the screen HUD's speed rate takes to follow

impl Hud {
    pub fn new(optics: Optics) -> Hud {
        Hud {
            optics,
            display: Display::Glass,
            layout: HudLayout::F16,
            base_layout: HudLayout::F16,
            design_eye: None,
            max_g: 1.0,
            alow: ALOW_DEFAULT,
            low_altitude: false,
            clock: 0.0,
            gun_pipper: true,
            blink: 0.0,
            gun_rates: Vector3::zeros(),
            gun_velocity: Vector3::zeros(),
            last_knots: None,
            speed_rate: 0.0,
        }
    }

    /*
        The F-16's: the combiner pane from the cockpit model (its "Glass" mesh), 17 cm wide and 18 tall, leaning
        35 deg back toward the pilot. The field of view leaves the sides and top to the glass; its bottom is
        where the up-front controls cover the pane from the seat. From the eye (presets::f16) the glass's crest is
        ~3.5 deg over the nose, so the gun cross sits high on it.
    */
    pub fn f16() -> Hud {
        let mut hud = Hud::new(Optics {
            left: -45.0,
            right: 45.0,
            bottom: -19.0,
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
        hud.design_eye = Some(Vector3::new(0.0, 0.99, -6.375));
        hud
    }

    /*
        A screen's, for an aircraft seen through a camera (see Display): nothing of a glass, the whole picture
        the camera's.
    */
    pub fn screen() -> Hud {
        let mut hud = Hud::new(Optics {
            left: -60.0,
            right: 60.0,
            bottom: -60.0,
            top: 60.0,
            glass: vec![],
        });
        hud.display = Display::Screen;
        hud.layout = HudLayout::SCREEN;
        hud.base_layout = HudLayout::SCREEN;
        hud
    }

    pub fn is_screen(&self) -> bool {
        self.display == Display::Screen
    }

    // What shows on a screen `aspect` wide for each tall, the camera `fovy` degrees tall: the view, kept a little
    // off the edges
    pub fn screen_area(fovy: f32, aspect: f32) -> Vec<Vector2<f32>> {
        let half_height = (fovy.to_radians() / 2.0).tan();
        let half_width = half_height * aspect;
        vec![
            Vector2::new(-half_width, -half_height),
            Vector2::new(half_width, -half_height),
            Vector2::new(half_width, half_height),
            Vector2::new(-half_width, half_height),
        ]
    }

    /*
        A screen HUD's picture (see Display), over a window `screen` shows: in the units of the camera's view, so it
        fills the window whatever the zoom. Not the glass's layout but a simple display - speed and its rate on the
        left, altitude and its rate on the right, the heading at the top, and in the middle the jet's own attitude
        (horizon, pitch ladder), flight path marker and cross. It's the jet's, not the camera's: looking around
        doesn't move it.
    */
    pub fn screen_symbology(&self, sensors: &Sensors, screen: ScreenView) -> Symbology {
        let mut picture = Symbology::default();
        let layout = self.layout;
        *ACTIVE_LAYOUT.lock().unwrap() = layout;
        // The window in the units of the view: half its height, and so half its width
        let half = (screen.fovy.to_radians() / 2.0).tan();
        let (half_width, half_height) = (half * screen.aspect, half);
        // Small and in the middle, like a real HUD: the readouts sit in the middle ~60% of the width, not on the window's edges
        let text_height = 0.03 * half;
        let content_width = half_width * 0.62;
        let text_size = text_height.atan().to_degrees() / layout.scale.max(0.01);
        let margin = 0.0;
        // The speed's and the altitude's tapes: how tall they are, half
        let tape_half = 0.26 * half_height;

        // Where things are in the world, on the picture: the jet's attitude, flight path and nose seen through
        // the camera - the way they are wherever it looks, and drawn at a size the zoom doesn't change
        let to_view = screen.rotation.inverse();
        let size = half / (REFERENCE_FOV.to_radians() / 2.0).tan();
        let reach = half.hypot(half_width).atan().to_degrees();
        let look = screen.rotation * -Vector3::z();
        // The ladder is the flight path's, centered on the marker as on the glass; where the camera looks only decides
        // which rungs are worth drawing
        pitch_ladder(
            &mut picture,
            sensors,
            flight_path(sensors),
            to_view,
            Some(reach),
            size,
        );
        // On the picture: whether a place in the view is in the window
        let on_screen =
            |place: Vector2<f32>| place.x.abs() <= half_width && place.y.abs() <= half_height;
        // The flight path marker: where the jet goes, where it is in the world - gone with it out of the picture
        if let Some(marker) =
            on_hud(to_view * flight_path(sensors)).filter(|marker| on_screen(*marker))
        {
            flight_path_marker(&mut picture, marker, size);
        }
        // The cross: where its nose points, the same
        if let Some(nose) =
            on_hud(to_view * (sensors.attitude * -Vector3::z())).filter(|nose| on_screen(*nose))
        {
            let centered = HudLayout {
                cross_x: 0.0,
                cross_y: 0.0,
                ..layout
            };
            let placing = Placing {
                shift: nose / size,
                fixed: size,
                reach: None,
            };
            picture.shifted(placing, |picture| boresight(picture, &centered, 1.0));
        }

        let text = |picture: &mut Symbology, at: Vector2<f32>, text: String, align: Align| {
            picture.texts.push(HudText {
                at,
                text,
                size: text_size,
                align,
                tilt: 0.0,
            });
        };
        // A reading in a box, its edge at `x`
        let boxed = |picture: &mut Symbology, value: String, x: f32, y: f32, align: Align| {
            let width = value.chars().count() as f32 * CHAR_WIDTH * text_height;
            let pad = text_height * 0.5;
            let center = match align {
                Align::Left => x + width / 2.0 + pad,
                Align::Right => x - width / 2.0 - pad,
                Align::Center => x,
            };
            picture.rectangle(
                Vector2::new(center, y),
                Vector2::new(width / 2.0 + pad, text_height * 0.75),
            );
            text(picture, Vector2::new(center, y), value, Align::Center);
        };

        // A tape's reading: a tick every `every` of what it measures, the long ones (every `long`) numbered, over
        // `span` either side of `value`; the tape `height` (half) tall, at `x`, its ticks and numbers on the side `way`
        // of it (1 right, -1 left)
        let tape = |picture: &mut Symbology,
                    value: f32,
                    every: f32,
                    long: f32,
                    span: f32,
                    x: f32,
                    way: f32,
                    number: &dyn Fn(i32) -> String| {
            let per = tape_half / span;
            let first = ((value - span) / every).ceil() as i32;
            for mark in first..=first + (2.0 * span / every) as i32 {
                let at = mark as f32 * every;
                if (at - value).abs() > span {
                    continue;
                }
                let y = (at - value) * per;
                let is_long = (at % long).abs() < 1e-3;
                picture.line(
                    Vector2::new(x, y),
                    Vector2::new(x + way * text_height * if is_long { 0.7 } else { 0.35 }, y),
                );
                if is_long && y.abs() > text_height * 1.6 {
                    let align = if way > 0.0 { Align::Left } else { Align::Right };
                    text(
                        picture,
                        Vector2::new(x + way * text_height * 1.0, y),
                        number(at.round() as i32),
                        align,
                    );
                }
            }
        };
        // The readouts, the F-16's way: a box as wide for any reading (its digits at most), outside the tape, with a
        // caret between them pointing at the tape; `way`: outward (1 right, -1 left)
        let box_half = |digits: f32| digits * CHAR_WIDTH * text_height / 2.0 + text_height * 0.5;
        let box_gap = text_height * 1.4; // from the tape to the box
        let readout = |picture: &mut Symbology, value: String, tape_x: f32, way: f32, digits: f32| {
            let half = box_half(digits);
            let center = Vector2::new(tape_x + way * (half + box_gap), 0.0);
            picture.rectangle(center, Vector2::new(half, text_height * 0.75));
            text(picture, center, value, Align::Center);
            picture.path(&[
                Vector2::new(tape_x - way * text_height * 0.7, text_height * 0.45),
                Vector2::new(tape_x - way * text_height * 0.15, 0.0),
                Vector2::new(tape_x - way * text_height * 0.7, -text_height * 0.45),
            ]);
        };

        // Left: the speed, its tape and box, and how fast it's changing under it
        let left = -content_width + margin;
        let knots = (sensors.calibrated_airspeed * KNOTS_PER_MS).max(0.0);
        text(
            &mut picture,
            Vector2::new(left, tape_half + text_height * 2.0),
            "SPD KT".to_string(),
            Align::Left,
        );
        let speed_x = left + 2.0 * box_half(4.0) + box_gap;
        readout(&mut picture, format!("{knots:.0}"), speed_x, -1.0, 4.0);
        tape(&mut picture, knots, 10.0, 50.0, 50.0, speed_x, -1.0, &|value| format!("{value}"));
        text(
            &mut picture,
            Vector2::new(left, -tape_half - text_height * 2.0),
            format!("{:+.1} KT/S", self.speed_rate),
            Align::Left,
        );
        // Right: the altitude, the same, and the vertical speed
        let right = content_width - margin;
        let feet = (sensors.pressure_altitude * FEET_PER_M / 10.0).round() as i32 * 10;
        text(
            &mut picture,
            Vector2::new(right, tape_half + text_height * 2.0),
            "ALT FT".to_string(),
            Align::Right,
        );
        let altitude_x = right - 2.0 * box_half(6.0) - box_gap;
        readout(&mut picture, thousands(feet), altitude_x, 1.0, 6.0);
        tape(&mut picture, feet as f32, 50.0, 100.0, 300.0, altitude_x, 1.0, &|value| thousands(value));
        let climb = sensors.velocity.y * FEET_PER_M * 60.0;
        text(
            &mut picture,
            Vector2::new(right, -tape_half - text_height * 2.0),
            format!("{:+.0} FPM", climb),
            Align::Right,
        );

        // Top: the heading where the camera looks (the jet's while that's straight up or down), in a box over its tape
        let bearing = Vector3::new(look.x, 0.0, look.z)
            .try_normalize(1e-3)
            .map_or(sensors.heading, |level| {
                level.x.atan2(-level.z).to_degrees()
            });
        let top = half_height * 0.9;
        boxed(
            &mut picture,
            format!("{:03.0}", bearing.rem_euclid(360.0)),
            0.0,
            top,
            Align::Center,
        );
        let per_degree = content_width * 0.45 / 20.0;
        let ticks_y = top - text_height * 1.6;
        let heading = bearing;
        let first = ((heading - 20.0) / 5.0).ceil() as i32;
        for mark in first..=first + 8 {
            let value = mark * 5;
            let offset = value as f32 - heading;
            if offset.abs() > 20.0 {
                continue;
            }
            let x = offset * per_degree;
            let long = value.rem_euclid(10) == 0;
            picture.line(
                Vector2::new(x, ticks_y),
                Vector2::new(x, ticks_y - text_height * if long { 0.6 } else { 0.3 }),
            );
            if long {
                let tens = value.rem_euclid(360) / 10;
                text(
                    &mut picture,
                    Vector2::new(x, ticks_y - text_height * 1.3),
                    format!("{:02}", if tens == 0 { 36 } else { tens }),
                    Align::Center,
                );
            }
        }
        picture.path(&[
            Vector2::new(-text_height * 0.3, ticks_y + text_height * 0.5),
            Vector2::new(0.0, ticks_y + text_height * 0.1),
            Vector2::new(text_height * 0.3, ticks_y + text_height * 0.5),
        ]);
        picture
    }

    // Every physics step, after the sensors read; `gear_down`: the gear handle (landing, low is the point)
    pub fn update(&mut self, sensors: &Sensors, gear_down: bool, dt: f32) {
        if sensors.weight_on_wheels {
            self.max_g = 1.0;
        } else {
            self.max_g = self.max_g.max(sensors.load_factor);
        }
        self.clock = (self.clock + dt) % FLASH_PERIOD;
        // The speed's rate (kt/s), damped: the speed read each step moves in jumps
        let knots = sensors.calibrated_airspeed * KNOTS_PER_MS;
        if let Some(before) = self.last_knots {
            self.speed_rate += ((knots - before) / dt.max(1e-3) - self.speed_rate)
                * (1.0 - (-dt / SPEED_RATE_DAMPING).exp());
        }
        self.last_knots = Some(knots);
        self.blink = (self.blink - dt).max(0.0);
        // What the gun sight flies its round from, damped: raw, every twitch of the nose is a second of flight long
        let follow = 1.0 - (-dt / GUN_DAMPING).exp();
        self.gun_rates += (sensors.rates - self.gun_rates) * follow;
        self.gun_velocity +=
            (sensors.attitude.inverse() * sensors.velocity - self.gun_velocity) * follow;
        self.low_altitude = !gear_down
            && !sensors.weight_on_wheels
            && sensors
                .radar_altitude
                .is_some_and(|height| height * FEET_PER_M < self.alow);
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

    // The height on the HUD's plane of the middle of what shows through the glass from `eye`
    fn glass_middle(&self, eye: Vector3<f32>) -> Option<f32> {
        let area = self.optics.visible(eye);
        let low = area.iter().map(|point| point.y).reduce(f32::min)?;
        let high = area.iter().map(|point| point.y).reduce(f32::max)?;
        Some((low + high) / 2.0)
    }

    // How far the layout is moved: the tuned shift, and after the glass if the camera's eye was moved
    pub(in crate::prefabs::aircraft::avionics) fn layout_shift(
        &self,
        resting_eye: Vector3<f32>,
        layout: &HudLayout,
    ) -> Vector2<f32> {
        let after_glass = self
            .design_eye
            .filter(|_| layout.follows_camera)
            .and_then(|design| Some(self.glass_middle(resting_eye)? - self.glass_middle(design)?))
            .unwrap_or(0.0);
        Vector2::new(deg(layout.shift_x), deg(layout.shift_y) + after_glass)
    }

    /*
        The whole picture, uncut - the NAV page, or with `weapons` one of the weapon pages (see `Page`): the glass
        masks it where it's drawn (see `draw`), so a symbol at its edge is cut there, not dropped. `area`: what
        shows from the eye (`Optics::visible`), to hold the flight path marker inside. `gun`: the rounds left in
        its drum and where they are (gunsight.rs), None without a gun. Bottom left: the page's name, and on the
        weapon pages what's selected. `resting_eye`: the cockpit camera's place in the jet, without the head's
        movements.
    */
    pub fn symbology(
        &self,
        sensors: &Sensors,
        area: &[Vector2<f32>],
        resting_eye: Vector3<f32>,
        weapons: Option<&WeaponSymbols>,
        gun: Option<&GunCue>,
    ) -> Symbology {
        let mut picture = Symbology::default();
        if self.blink > 0.0 && (self.blink / BLINK_PERIOD) as u32 % 2 == 1 {
            return picture;
        }
        let below = TAPE_CENTER - TAPE_HALF;
        let layout = self.layout;
        *ACTIVE_LAYOUT.lock().unwrap() = layout;
        let placing = Placing {
            shift: self.layout_shift(resting_eye, &layout),
            fixed: 1.0,
            reach: None,
        };
        // On every page: the airspeed, the altitude and the Mach under the airspeed. The dogfight page has the
        // boxed readings alone, without their scales
        let scales = weapons.is_none_or(|weapons| weapons.page != Page::Dogfight);
        picture.shifted(placing, |picture| {
            airspeed_tape(picture, sensors.calibrated_airspeed * KNOTS_PER_MS, scales);
            altitude_tape(picture, sensors.pressure_altitude * FEET_PER_M, scales);
            picture.text(
                at(-10.0, below - 1.5),
                format!("{:.2}", sensors.mach),
                Align::Left,
            );
        });

        let Some(weapons) = weapons else {
            flight_symbols(&mut picture, sensors, area, placing);
            boresight(&mut picture, &layout, placing.fixed);
            let flash_off = self.low_altitude && self.clock >= FLASH_PERIOD / 2.0;
            picture.shifted(placing, |picture| {
                radar_altitude(
                    picture,
                    sensors.radar_altitude.map(|height| height * FEET_PER_M),
                    self.alow,
                    flash_off,
                );
                data(picture, sensors, self.max_g);
                picture.text(at(-10.0, below - 3.9), "NAV".to_string(), Align::Left);
            });
            return picture;
        };

        picture.shifted(placing, |picture| {
            picture.text(
                at(-10.5, G_Y),
                format!("{:.1}", sensors.load_factor),
                Align::Left,
            );
            picture.text(
                at(-10.0, below - 2.7),
                weapons.page.name().to_string(),
                Align::Left,
            );
            if !weapons.status.is_empty() {
                picture.text(at(-10.0, below - 3.9), weapons.status.clone(), Align::Left);
            }
        });
        // The rounds left, when the gun's in use
        let gun_in_use = weapons.gun_selected || weapons.page == Page::Dogfight;
        if let Some(gun) = gun.filter(|_| gun_in_use) {
            picture.shifted(placing, |picture| {
                picture.text(
                    at(-10.0, below - 5.1),
                    format!("GUN {}", gun.rounds),
                    Align::Left,
                )
            });
        }

        match weapons.page {
            Page::Ccip | Page::Strafe => {
                let marker = flight_symbols(&mut picture, sensors, area, placing);
                picture.shifted(placing, |picture| {
                    radar_altitude(
                        picture,
                        sensors.radar_altitude.map(|height| height * FEET_PER_M),
                        self.alow,
                        false,
                    );
                });
                pipper_symbols(&mut picture, sensors, area, weapons, marker, placing);
                return picture;
            }
            Page::Radar => {
                flight_symbols(&mut picture, sensors, area, placing);
            }
            Page::Dogfight => {
                boresight(&mut picture, &layout, placing.fixed);
                // The middle of the layout, between the tapes
                let middle =
                    Vector2::new(deg(layout.arc_x), scaled(TAPE_CENTER) + deg(layout.arc_y));
                picture.shifted(placing.moved(middle), |picture| {
                    attitude_arc(picture, sensors, scaled(layout.arc_radius))
                });
            }
        }
        weapon_symbols(&mut picture, sensors, area, weapons, placing);
        if weapons.vertical_scan {
            vertical_scan(&mut picture);
        }
        if let Some(gun) = gun.filter(|_| gun_in_use) {
            // Locked, where to put the enemy: the pipper at its range
            let range = weapons
                .range
                .map_or(gunsight::DEFAULT_RANGE, |scale| scale.range);
            let pipper = self.gun_pipper || weapons.gun_locked;
            gunsight::draw(&mut picture, &gun.impacts, pipper.then_some(range));
        }
        picture
    }
}

// The horizon and pitch ladder, the flight path marker and the heading; where the marker is
fn flight_symbols(
    picture: &mut Symbology,
    sensors: &Sensors,
    area: &[Vector2<f32>],
    placing: Placing,
) -> Vector2<f32> {
    let path = flight_path(sensors);
    let marker = on_hud(sensors.attitude.inverse() * path)
        .map_or(Vector2::zeros(), |marker| clamp_to(area, marker, deg(1.0)));
    pitch_ladder(
        picture,
        sensors,
        path,
        sensors.attitude.inverse(),
        placing.reach,
        1.0,
    );
    flight_path_marker(picture, marker, placing.fixed);
    picture.shifted(placing, |picture| heading_tape(picture, sensors.heading));
    marker
}

/*
    The dogfight page's horizon, the F-16's attitude awareness arc: part of a circle (drawn round 0, placed by
    the caller) on the ground's side, rolling with the jet - half of it flying level, more the further the nose is down, less the
    further it's up. A tick out from each end.
*/
pub(in crate::prefabs::aircraft::avionics) fn attitude_arc(
    picture: &mut Symbology,
    sensors: &Sensors,
    radius: f32,
) {
    let up = sensors.attitude.inverse() * Vector3::y();
    let pitch = (sensors.attitude * -Vector3::z()).y.clamp(-1.0, 1.0).asin();
    let down = if up.x.hypot(up.y) > 1e-3 {
        (-up.y).atan2(-up.x)
    } else {
        -std::f32::consts::FRAC_PI_2
    };
    let half = std::f32::consts::FRAC_PI_2 - pitch;
    if half < 0.05 {
        return;
    }
    let way = |angle: f32| Vector2::new(angle.cos(), angle.sin());
    let points: Vec<Vector2<f32>> = (0..=CIRCLE_SEGMENTS)
        .map(|step| way(down - half + 2.0 * half * step as f32 / CIRCLE_SEGMENTS as f32) * radius)
        .collect();
    picture.lines.push(Polyline {
        points,
        closed: false,
        round: true,
        weight: 1.0,
    });
    for end in [down - half, down + half] {
        picture.line(way(end) * radius, way(end) * (radius + scaled(1.0)));
    }
}

// The vertical lock looking: a dashed line up through the nose over the strip it scans
pub(in crate::prefabs::aircraft::avionics) fn vertical_scan(picture: &mut Symbology) {
    let along = |degrees: f32| Vector2::new(0.0, deg(degrees));
    let gap = 1.5; // degrees either side of the boresight, clear of the cross
    picture.dashed(
        along(gap),
        along(fire_control::VERTICAL_SCAN_UP_DEG.min(30.0)),
        12,
    );
    picture.dashed(
        along(-gap),
        along(-fire_control::VERTICAL_SCAN_DOWN_DEG.max(1.5).min(30.0)),
        6,
    );
}

/*
    The A-G pipper (CCIP) on where the bomb (or the rounds) would hit now, with the fall line to it from the flight
    path marker. A pipper off the glass is held at its edge, crossed out: the impact point isn't what's under it.
    Under the altitude: the range and the time to impact.
*/
pub(in crate::prefabs::aircraft::avionics) fn pipper_symbols(
    picture: &mut Symbology,
    sensors: &Sensors,
    area: &[Vector2<f32>],
    weapons: &WeaponSymbols,
    marker: Vector2<f32>,
    placing: Placing,
) {
    let below = TAPE_CENTER - TAPE_HALF;
    let Some(ccip) = weapons.ccip else { return };
    // Behind the jet's nose: held at the bottom
    let place = on_hud(sensors.attitude.inverse() * ccip.direction)
        .unwrap_or_else(|| Vector2::new(0.0, -1.0));
    let size = placing.fixed; // on a screen it keeps its size with the zoom
    let pipper = clamp_to(area, place, scaled(1.0) * size);
    let radius = scaled(0.7) * size;
    picture.circle(pipper, radius, 24);
    picture.circle(pipper, scaled(0.08) * size, 8);
    if let Some(toward) = (pipper - marker).try_normalize(1e-6) {
        let start = marker + toward * scaled(0.5) * size;
        if (pipper - start).dot(&toward) > radius {
            picture.line(start, pipper - toward * radius);
        }
    }
    if pipper != place {
        picture.line(
            pipper - Vector2::new(radius, radius),
            pipper + Vector2::new(radius, radius),
        );
        picture.line(
            pipper + Vector2::new(-radius, radius),
            pipper + Vector2::new(radius, -radius),
        );
    }
    picture.shifted(placing, |picture| {
        picture.text(
            at(ALTITUDE_X + 0.3, below - 4.1),
            format!("{:.1}KM {:.0}S", ccip.range / 1_000.0, ccip.seconds),
            Align::Left,
        )
    });
}

// Where the jet goes, in the world: the INS velocity, or the nose while it barely moves
pub(in crate::prefabs::aircraft::avionics) fn flight_path(sensors: &Sensors) -> Vector3<f32> {
    sensors
        .velocity
        .try_normalize(1.0)
        .unwrap_or_else(|| sensors.attitude * -Vector3::z())
}

// The gun cross: a small cross with a gap at the boresight (or off it, as tuned)
pub(in crate::prefabs::aircraft::avionics) fn boresight(
    picture: &mut Symbology,
    layout: &HudLayout,
    fixed: f32,
) {
    let (gap, end) = (
        scaled(0.3) * layout.cross_size * fixed,
        scaled(1.0) * layout.cross_size * fixed,
    );
    let center = Vector2::new(deg(layout.cross_x), deg(layout.cross_y));
    for direction in [Vector2::x(), -Vector2::x(), Vector2::y(), -Vector2::y()] {
        picture.line(center + direction * gap, center + direction * end);
    }
}

// A circle with wings and a tail, always upright on the HUD (`fixed`: see Placing)
pub(in crate::prefabs::aircraft::avionics) fn flight_path_marker(
    picture: &mut Symbology,
    center: Vector2<f32>,
    fixed: f32,
) {
    let radius = scaled(0.45) * fixed;
    picture.circle(center, radius, 16);
    for side in [-1.0, 1.0] {
        picture.line(
            center + Vector2::new(side * radius, 0.0),
            center + Vector2::new(side * (radius + scaled(0.9) * fixed), 0.0),
        );
    }
    picture.line(
        center + Vector2::new(0.0, radius),
        center + Vector2::new(0.0, radius + scaled(0.5) * fixed),
    );
}

/*
    A rung for every 5 degrees of pitch, in the world: at elevation e above the horizon, toward the flight
    path's heading. Each one lies on the plane square to its center direction, so it's straight on the HUD
    too; its `side` (level, to the right) and `rise` (up along the sky) are that plane's axes. Drawn only
    within 25 degrees of the flight path, the rest would be clipped anyway.

    On a screen (`reach`: how far its corners are from the middle, degrees) the ladder is the camera's: round where
    it looks, out to the corners, and the horizon runs from one edge of the picture to the other.
*/
pub(in crate::prefabs::aircraft::avionics) fn pitch_ladder(
    picture: &mut Symbology,
    sensors: &Sensors,
    path: Vector3<f32>,
    to_body: UnitQuaternion<f32>,
    reach: Option<f32>,
    size: f32,
) {
    let window = reach.map_or(25.0, |reach| reach + 5.0);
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
    // The rungs worth drawing are those near what's seen: on the glass the flight path (it's where the glass looks),
    // on a screen where the camera looks
    let seen_elevation = if reach.is_some() {
        (to_body.inverse() * -Vector3::z())
            .y
            .clamp(-1.0, 1.0)
            .asin()
            .to_degrees()
    } else {
        path_elevation
    };

    for step in -18..=18 {
        let elevation = step as f32 * 5.0;
        if (elevation - seen_elevation).abs() > window || elevation.abs() >= 90.0 {
            continue;
        }
        let e = elevation.to_radians();
        let center = level * e.cos() + world_up * e.sin();
        let rise = world_up * e.cos() - level * e.sin();
        // A point on the rung's plane: `along` to the right, `up` along the sky (tangents)
        let point = |along: f32, up: f32| on_hud(to_body * (center + side * along + rise * up));

        let (gap, half) = match (step, reach) {
            (0, Some(_)) => (scaled(2.0) * size, deg(85.0)),
            (0, None) => (scaled(2.0), scaled(40.0)),
            // A screen's rungs are a bit wider
            (_, Some(_)) => (scaled(2.0) * size, scaled(7.5) * size),
            _ => (scaled(2.0) * size, scaled(5.0) * size),
        };
        let tick = scaled(0.8) * size * -elevation.signum(); // toward the horizon
        if step == 0 && reach.is_some() {
            // A screen's horizon: a great circle, so a straight line across wherever the camera looks - from where
            // it leaves the middle (the gap) to as far round as it's in front of the camera
            let gap_angle = gap.atan().to_degrees();
            for hand in [-1.0f32, 1.0] {
                let sample = |angle: f32| {
                    let a = (hand * angle).to_radians();
                    on_hud(to_body * (level * a.cos() + side * a.sin()))
                        .filter(|place| place.x.abs() < 50.0 && place.y.abs() < 50.0)
                };
                let visible: Vec<Vector2<f32>> = (0..=360)
                    .map(|n| gap_angle + n as f32 * 0.5)
                    .take_while(|angle| *angle <= 180.0)
                    .filter_map(sample)
                    .collect();
                if let (Some(first), Some(last)) = (visible.first(), visible.last()) {
                    picture.line(*first, *last);
                }
            }
            continue;
        }
        for hand in [-1.0, 1.0] {
            // The horizon of a screen goes as far as it's in front of the camera
            let outer_at = |along: f32| match point(along, 0.0) {
                Some(outer) => Some(outer),
                None if step == 0 && reach.is_some() => {
                    let (mut near, mut far) = (gap, half);
                    for _ in 0..24 {
                        let middle = (near + far) / 2.0;
                        if point(hand * middle, 0.0).is_some() {
                            near = middle;
                        } else {
                            far = middle;
                        }
                    }
                    point(hand * near, 0.0)
                }
                None => None,
            };
            let (Some(inner), Some(outer)) = (point(hand * gap, 0.0), outer_at(hand * half)) else {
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
            if let Some(label) = point(hand * (half + scaled(1.3) * size), tick / 2.0) {
                let tilt = (outer - inner) * hand;
                picture.texts.push(HudText {
                    at: label,
                    text: format!("{}", elevation.abs() as i32),
                    size: TEXT_SIZE * size,
                    align: Align::Center,
                    tilt: tilt.y.atan2(tilt.x),
                });
            }
        }
    }
}

// Calibrated knots, ±50 kt in view: a tick every 10, a number every 50, the reading boxed at the middle
pub(in crate::prefabs::aircraft::avionics) fn airspeed_tape(
    picture: &mut Symbology,
    knots: f32,
    scale: bool,
) {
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
        picture.line(
            Vector2::new(x, y),
            Vector2::new(x - scaled(if long { LONG_TICK } else { SHORT_TICK }), y),
        );
        if long && (y - middle).abs() > scaled(0.8) {
            picture.text(
                Vector2::new(x - scaled(0.9), y),
                value.to_string(),
                Align::Right,
            );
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
pub(in crate::prefabs::aircraft::avionics) fn altitude_tape(
    picture: &mut Symbology,
    feet: f32,
    scale: bool,
) {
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
        picture.line(
            Vector2::new(x, y),
            Vector2::new(x + scaled(if long { LONG_TICK } else { SHORT_TICK }), y),
        );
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
    picture.text(
        reading,
        thousands((feet / 10.0).round() as i32 * 10),
        Align::Center,
    );
}

/*
    Under the altitude tape, the F-16's way: the radar altitude boxed, "R" and five digits ("R 01,250"), dashes
    when the radar altimeter reads nothing; under it the ALOW setting ("AL 300"). Below the ALOW (gear up) the
    box and its reading flash; `flash_off`: this is the dark half.
*/
pub(in crate::prefabs::aircraft::avionics) fn radar_altitude(
    picture: &mut Symbology,
    feet: Option<f32>,
    alow: f32,
    flash_off: bool,
) {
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
    picture.text(
        at(ALTITUDE_X + 0.3, below - 2.9),
        format!("AL {:.0}", alow),
        Align::Left,
    );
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

// ±15 degrees in view, at the top: ticks every 5 going up, the tens ("09" for 090) under them, and the reading
// in a box in the middle, among the numbers
pub(in crate::prefabs::aircraft::avionics) fn heading_tape(picture: &mut Symbology, heading: f32) {
    let per_degree = scaled(HEADING_HALF) / 15.0;
    let y = scaled(HEADING_Y);
    let numbers = y - scaled(1.1);
    let first = ((heading - 15.0) / 5.0).ceil() as i32;
    for mark in first..=first + 6 {
        let value = mark * 5;
        let offset = value as f32 - heading;
        if offset.abs() > 15.0 {
            continue;
        }
        let x = offset * per_degree;
        let long = value.rem_euclid(10) == 0;
        picture.line(
            Vector2::new(x, y),
            Vector2::new(x, y + scaled(if long { 0.5 } else { 0.25 })),
        );
        // The box covers the middle: no number under it
        if long && x.abs() > scaled(1.4) {
            let tens = value.rem_euclid(360) / 10;
            let label = format!("{:02}", if tens == 0 { 36 } else { tens });
            picture.text(Vector2::new(x, numbers), label, Align::Center);
        }
    }
    let reading = (heading.round() as i32).rem_euclid(360);
    picture.rectangle(Vector2::new(0.0, numbers), Vector2::new(scaled(0.85), scaled(0.5)));
    picture.text(Vector2::new(0.0, numbers), format!("{:03}", reading), Align::Center);
}

// G at the top left; Mach and the highest G pulled under the airspeed
pub(in crate::prefabs::aircraft::avionics) fn data(
    picture: &mut Symbology,
    sensors: &Sensors,
    max_g: f32,
) {
    picture.text(
        at(-10.5, G_Y),
        format!("{:.1}", sensors.load_factor),
        Align::Left,
    );
    let below = TAPE_CENTER - TAPE_HALF;
    picture.text(at(-10.0, below - 2.7), format!("{:.1}", max_g), Align::Left);
}

// The weapon line, the seeker's diamond or lock box, the range scale (see the module doc)
fn weapon_symbols(
    picture: &mut Symbology,
    sensors: &Sensors,
    area: &[Vector2<f32>],
    weapons: &WeaponSymbols,
    placing: Placing,
) {
    seeker_mark(picture, sensors, area, weapons, placing);
    let Some(scale) = weapons.range else { return };
    // The same distance indicator (the launch zone) on the radar page and the dogfight one
    picture.shifted(placing, |picture| launch_zone(picture, &scale));
}

// The seeker's diamond (resting) or its lock box, or the arrow to a lock off the glass
pub(in crate::prefabs::aircraft::avionics) fn seeker_mark(
    picture: &mut Symbology,
    sensors: &Sensors,
    area: &[Vector2<f32>],
    weapons: &WeaponSymbols,
    placing: Placing,
) {
    let to_body = sensors.attitude.inverse();
    match weapons.seeker {
        // On the radar page (BVR) the seeker isn't shown resting: only its lock. Nor while the vertical lock's
        // line is up
        Some(SeekerMark::Diamond(direction))
            if weapons.page != Page::Radar && !weapons.vertical_scan =>
        {
            if let Some(center) = on_hud(to_body * direction) {
                let half = scaled(DIAMOND_HALF) * placing.fixed;
                picture.lines.push(Polyline {
                    points: vec![
                        center + Vector2::new(0.0, half),
                        center + Vector2::new(half, 0.0),
                        center + Vector2::new(0.0, -half),
                        center + Vector2::new(-half, 0.0),
                    ],
                    closed: true,
                    round: false,
                    weight: DIAMOND_WEIGHT,
                });
            }
        }
        Some(SeekerMark::Locked(direction)) => {
            let body = to_body * direction;
            let half = scaled(LOCK_BOX_HALF) * placing.fixed;
            match on_hud(body).filter(|center| clamp_to(area, *center, half) == *center) {
                Some(center) => picture.rectangle(center, Vector2::new(half, half)),
                None => lock_arrow(picture, area, Vector2::new(body.x, body.y)),
            }
        }
        _ => {}
    }
}

/*
    The radar's lock (see radar::airborne), on any page, NAV too: a square on where the radar has it (`direction`,
    from the jet, in the world) while that's on the glass, or the arrow to it at the glass's edge - the seeker's lock
    box, the same size, so the two are one symbol when the seeker locks the same target.
*/
pub fn radar_lock_mark(picture: &mut Symbology, sensors: &Sensors, area: &[Vector2<f32>], direction: Vector3<f32>) {
    let body = sensors.attitude.inverse() * direction;
    let half = scaled(LOCK_BOX_HALF);
    match on_hud(body).filter(|center| clamp_to(area, *center, half) == *center) {
        Some(center) => picture.rectangle(center, Vector2::new(half, half)),
        None => lock_arrow(picture, area, Vector2::new(body.x, body.y)),
    }
}

/*
    The HSD's mark (a datalink mark: "there's one there", nothing to shoot at) on the HUD: a diamond on it, `direction`
    (from the jet, in the world), while that's on the glass - nothing off it, so it's never taken for the lock's
    arrow.
*/
pub fn mark_diamond(picture: &mut Symbology, sensors: &Sensors, area: &[Vector2<f32>], direction: Vector3<f32>) {
    let body = sensors.attitude.inverse() * direction;
    let half = scaled(MARK_DIAMOND_HALF);
    if let Some(center) = on_hud(body).filter(|center| clamp_to(area, *center, half) == *center) {
        let (across, up) = (Vector2::new(half, 0.0), Vector2::new(0.0, half));
        picture.path(&[center + up, center + across, center - up, center - across, center + up]);
    }
}

// The dogfight page's plain range scale
pub(in crate::prefabs::aircraft::avionics) fn range_scale(
    picture: &mut Symbology,
    scale: &RangeScale,
) {
    let below = TAPE_CENTER - TAPE_HALF;
    // On the dogfight page where the altitude's scale would be, inside its reading
    let x = scaled(ALTITUDE_X);
    let (bottom, top) = (scaled(below), scaled(TAPE_CENTER + TAPE_HALF));
    let height =
        |range: f32| bottom + (range / scale.top.max(1.0)).clamp(0.0, 1.0) * (top - bottom);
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

/*
    The F-16's launch zone (DLZ) on the radar page, left of the altitude tape, its bottom 0 and its top the
    scale's range (written over it, nm): a bracket open to the right from the shortest range to the longest, a
    box in it from the shortest to the no-escape range, and on the left the caret at the target's range with
    the closure (knots) beside it - closed into a triangle while in range.
*/
pub(in crate::prefabs::aircraft::avionics) fn launch_zone(
    picture: &mut Symbology,
    scale: &RangeScale,
) {
    let x = scaled(DLZ_X);
    let (bottom, top) = (
        scaled(TAPE_CENTER - TAPE_HALF),
        scaled(TAPE_CENTER + TAPE_HALF),
    );
    let height =
        |range: f32| bottom + (range / scale.top.max(1.0)).clamp(0.0, 1.0) * (top - bottom);
    let cap = scaled(0.6);

    // The scale's range on top, over its tick
    picture.line(Vector2::new(x, top), Vector2::new(x + cap, top));
    picture.text(
        Vector2::new(x + cap / 2.0, top + scaled(0.8)),
        format!("{:.0}", (scale.top / NM).max(1.0)),
        Align::Center,
    );
    // Shortest to longest range: the bracket
    let (shortest, longest) = (height(scale.min_range), height(scale.max_range));
    picture.path(&[
        Vector2::new(x + cap, longest),
        Vector2::new(x, longest),
        Vector2::new(x, shortest),
        Vector2::new(x + cap, shortest),
    ]);
    // The no-escape zone: a box inside it
    let no_escape = height(scale.no_escape.clamp(scale.min_range, scale.max_range));
    if no_escape - shortest > scaled(0.1) {
        let half = Vector2::new(cap * 0.35, (no_escape - shortest) / 2.0);
        picture.rectangle(Vector2::new(x + half.x, shortest + half.y), half);
    }
    // The target's range: the caret from the left, the closure beside it
    let y = height(scale.range);
    let tip = Vector2::new(x - scaled(0.15), y);
    let (upper, lower) = (
        Vector2::new(x - scaled(0.9), y + scaled(0.4)),
        Vector2::new(x - scaled(0.9), y - scaled(0.4)),
    );
    picture.path(&[upper, tip, lower]);
    if scale.in_range {
        picture.line(upper, lower);
    }
    picture.text(
        Vector2::new(x - scaled(1.2), y),
        format!("{:.0}", scale.closure * KNOTS_PER_MS),
        Align::Right,
    );
}

// A target off the HUD: an arrow just inside its edge, the way to turn to it
pub(super) fn lock_arrow(picture: &mut Symbology, area: &[Vector2<f32>], way: Vector2<f32>) {
    let Some(way) = way.try_normalize(1e-6) else {
        return;
    };
    let center = clamp_to(area, way * 10.0, deg(3.0));
    let across = Vector2::new(-way.y, way.x);
    let (length, half_width) = (scaled(1.4), scaled(0.7));
    let tip = center + way * length / 2.0;
    let base = center - way * length / 2.0;
    picture.path(&[
        tip,
        base + across * half_width,
        base - across * half_width,
        tip,
    ]);
}

/*
    A polyline's segments as the engine's line instances: each knows the points before and after it, so every corner
    is one join - round (`round`), or mitred (bevelled by the shader where it'd spike too far); the open ends are
    square.
*/
pub(crate) fn polyline(
    points: &[[f32; 3]],
    closed: bool,
    round: bool,
    color: [f32; 4],
    width: f32,
) -> Vec<LineInstance> {
    let join = if round {
        LineInstance::JOIN_ROUND
    } else {
        LineInstance::JOIN_MITER
    };
    let count = points.len();
    if count < 2 {
        return vec![];
    }
    let closed = closed && count >= 3;
    let segments = if closed { count } else { count - 1 };
    (0..segments)
        .map(|index| {
            let (from, to) = (index, (index + 1) % count);
            let before = if closed {
                Some((from + count - 1) % count)
            } else {
                from.checked_sub(1)
            };
            let after = if closed {
                Some((to + 1) % count)
            } else {
                (to + 1 < count).then_some(to + 1)
            };
            LineInstance {
                prev: before.map_or(points[from], |index| points[index]),
                start: points[from],
                end: points[to],
                next: after.map_or(points[to], |index| points[index]),
                color,
                width,
                ends: [
                    if before.is_some() {
                        join
                    } else {
                        LineInstance::CAP_SQUARE
                    },
                    if after.is_some() {
                        join
                    } else {
                        LineInstance::CAP_SQUARE
                    },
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
    pub screen: bool, // a screen HUD (see Display): its lines keep their width with the zoom
}

/*
    The picture at infinity: each place on the HUD is a direction from the jet (x, y, -1 in its frame), drawn
    `COLLIMATION` meters from the eye along it. `attitude` is the jet's as it's drawn this frame, so the
    conformal symbols stay on what they point at. All of it is drawn, masked to `area` (what shows through the
    glass) on the screen, pixel by pixel: the eye and the camera are the same point, so the area's outline is
    where the glass's edges are on the screen.
*/
pub fn draw(
    app: &mut App,
    picture: &Symbology,
    area: &[Vector2<f32>],
    view: &View,
    attitude: UnitQuaternion<f32>,
) {
    let (width, height) = (
        app.window.pixel_size.width as f32,
        app.window.pixel_size.height as f32,
    );
    let focal = 1.0 / (view.fovy.to_radians() / 2.0).tan();
    let on_screen = |point: &Vector2<f32>| {
        let seen = view.rotation.inverse() * (attitude * Vector3::new(point.x, point.y, -1.0));
        (seen.z < -1e-4).then(|| {
            let (x, y) = (
                seen.x / -seen.z * focal * height / width,
                seen.y / -seen.z * focal,
            );
            [(x + 1.0) / 2.0 * width, (1.0 - y) / 2.0 * height]
        })
    };
    // Looking away, past where the glass can be seen: nothing to draw
    let Some(outline) = area
        .iter()
        .map(on_screen)
        .collect::<Option<Vec<[f32; 2]>>>()
    else {
        return;
    };
    let Some(mask) = convex_mask(&outline, 0.0) else {
        return;
    };
    let width = line_width(app, view.screen, view.screen.then_some(view.fovy));
    collimated(
        app,
        picture,
        (HUD_LINES, HUD_TEXT),
        Some(mask),
        view.eye,
        attitude,
        COLOR,
        width,
        view.screen,
    );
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
    width: (f32, WidthUnit),
    flat: bool, // on a plane square to the view, not a sphere: a screen's, where size is a share of the window
) {
    let pixel_scale = app.window.pixel_size.height as f32 / 1080.0;
    let world = |point: Vector2<f32>| {
        let direction = Vector3::new(point.x, point.y, -1.0);
        eye + frame
            * if flat {
                direction
            } else {
                direction.normalize()
            }
            * COLLIMATION
    };

    if let Some(lines) = app.visuals.render_sets.get_lines_mut(sets.0) {
        lines.mask = mask.clone();
        lines.width_unit = width.1;
        lines.min_width = LINE_MIN_PIXELS * pixel_scale;
        for line in &picture.lines {
            let points: Vec<[f32; 3]> = line
                .points
                .iter()
                .map(|point| world(*point).into())
                .collect();
            lines.dynamic.extend(polyline(
                &points,
                line.closed,
                line.round,
                color,
                width.0 * line.weight,
            ));
        }
    }

    if let Some(text) = app.visuals.render_sets.get_text_mut(sets.1) {
        text.mask = mask;
        text.boldness = HUD_TEXT_BOLDNESS;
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
            text.push(
                &label.text,
                HUD_SYMBOL_FONT,
                TextFrame::world(world(center), right, up, size * COLLIMATION),
                color,
            );
        }
    }
}
