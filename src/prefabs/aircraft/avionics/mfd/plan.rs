/*
    The radar seen from above - what the situation page (hsd.rs) draws (and `tracks`, what the radar page's
    B-scope, fcr.rs, draws in it too): the jet
    at `PlanView::center`, nose up, and round it, where they really are, what the radar and the datalink know.

    - range rings: halfway (dim) and at the radar's range scale, each with its distance (km) - all the way round,
      or (`ahead_only`) across the gimbal only, the radar's own reach;
    - the radar's cone: lines out from the jet along the scan's edges to the range scale and the arc between them,
      the gimbal's limits dim, the beam a dim line where it's sweeping now;
    - contacts: a square turned the way it's flying (solid: the radar holds it; dim once it's missed a sweep,
      fading out), a line straight out of its front (longer the faster), and under it its altitude alone
      (thousands of feet) on a black box, so it reads over whatever's under it. White unknown (not identified yet,
      or no answer), blue a friend, red not - by its IFF. The datalink's tracks the same, hollow. The lock ringed
      in white; the HSD's mark (a datalink mark: "there's one there", nothing to shoot at) a yellow diamond
      round it, MARK beside it;
    - the jet's own symbol.

    Bearings are the radar's own (left and right of its boresight), so in a hard bank a contact is a little off
    where it'd be straight from above.
*/

use super::canvas::{Align, Canvas};
use super::pages::{PageInputs, BLUE, CYAN, DIM_GREEN, GREEN, RED, THICK, THIN, WHITE, YELLOW};
use crate::prefabs::radar::airborne::Picture;
use crate::prefabs::radar::Identity;
use crate::scenes::play::battleground::battleground::Coalition;

// A contact's square (half its side), and the lock's circle
const MARK: f32 = 0.022;
const LOCK_RING: f32 = 0.055;
/// The HSD's mark: its diamond's half width.
const MARKED: f32 = 0.06;
// The heading line: page units per 100 m/s, out from the square's edge
const STICK_PER_100: f32 = 0.035;
/// How many straight pieces a whole circle is drawn with.
const PIECES: usize = 96;
// The jet's symbol: its length and span (page units)
const JET_LENGTH: f32 = 0.06;
const JET_SPAN: f32 = 0.05;
/// Where the rings' distances are written: this far left of the nose (rad).
const LABEL_BEARING: f32 = -0.4;
pub const SMALL: f32 = 0.045;
const FEET_PER_METER: f32 = 3.28084;
// The radar's cone's color
const CONE: [f32; 4] = [0.3, 0.9, 1.0, 0.9];
const CONE_DIM: [f32; 4] = [0.3, 0.9, 1.0, 0.35];

/// Where the jet is on the page, and how far out the range scale is.
#[derive(Clone, Copy, Debug)]
pub struct PlanView {
    pub center: (f32, f32),
    /// The range scale's ring: its radius (page units).
    pub radius: f32,
    /// The rings across the gimbal only (the radar's reach), not all the way round.
    pub ahead_only: bool,
}

impl PlanView {
    /// Where a bearing (rad, + right of the nose) and range (m) are on the page, for `picture`'s range scale.
    pub fn at(&self, picture: &Picture, bearing: f32, range: f32) -> (f32, f32) {
        let out = range / picture.range * self.radius;
        (self.center.0 + out * bearing.sin(), self.center.1 + out * bearing.cos())
    }
}

/// A contact's or track's color: what its IFF answered, against the jet's own side - white unknown, blue a friend,
/// red not.
pub fn identity_color(coalition: Option<Coalition>, own: Option<Coalition>) -> [f32; 4] {
    match (coalition, own) {
        (None, _) => WHITE,
        (Some(theirs), Some(own)) if theirs == own => BLUE,
        (Some(_), _) => RED,
    }
}

pub fn thousands(meters: f32) -> String {
    format!("{:.0}", (meters * FEET_PER_METER / 1000.0).max(0.0))
}

/// An arc `radius` out from `center`, from bearing `from` to `to` (rad, + right of up) - one stroke.
pub fn arc(canvas: &mut Canvas, center: (f32, f32), radius: f32, from: f32, to: f32, color: [f32; 4], width: f32) {
    let whole = (to - from).abs() >= std::f32::consts::TAU - 1e-4;
    let pieces = ((to - from).abs() / std::f32::consts::TAU * PIECES as f32).ceil().max(1.0) as usize;
    // All the way round: one closed loop, its last point not repeating its first
    let count = if whole { pieces } else { pieces + 1 };
    let points: Vec<(f32, f32)> = (0..count)
        .map(|piece| {
            let bearing = from + (to - from) * piece as f32 / pieces as f32;
            (center.0 + radius * bearing.sin(), center.1 + radius * bearing.cos())
        })
        .collect();
    canvas.path(&points, whole, color, width);
}

/// A contact or a track: its square turned the way it's flying (`heading`: page units across and up - none, still:
/// square to the page), a line straight out of its front that long, its altitude boxed under it.
fn mark(canvas: &mut Canvas, at: (f32, f32), filled: bool, heading: (f32, f32), altitude: f32, color: [f32; 4]) {
    let length = heading.0.hypot(heading.1);
    // Its front, and its side
    let front = if length > 1e-4 { (heading.0 / length, heading.1 / length) } else { (0.0, 1.0) };
    let side = (front.1, -front.0);
    let corner = |ahead: f32, across: f32| {
        (at.0 + (front.0 * ahead + side.0 * across) * MARK, at.1 + (front.1 * ahead + side.1 * across) * MARK)
    };
    if filled {
        // Solid: one line from its back to its front, as wide as the square
        canvas.line(corner(-1.0, 0.0), corner(1.0, 0.0), color, MARK * 2.0);
    } else {
        canvas.path(&[corner(1.0, 1.0), corner(1.0, -1.0), corner(-1.0, -1.0), corner(-1.0, 1.0)], true, color, THIN);
    }
    if length > 1e-4 {
        let start = corner(1.0, 0.0);
        canvas.line(start, (start.0 + heading.0, start.1 + heading.1), color, THICK);
    }
    canvas.boxed_text(thousands(altitude), (at.0, at.1 - MARK * 1.5 - SMALL * 0.6), SMALL, color, Align::Center);
}

/// The HSD's mark on a track: a yellow diamond round it, MARK beside it.
fn marked(canvas: &mut Canvas, at: (f32, f32)) {
    let (x, y) = at;
    canvas.path(&[(x, y + MARKED), (x + MARKED, y), (x, y - MARKED), (x - MARKED, y)], true, YELLOW, THICK);
    canvas.boxed_text("MARK", (x + MARKED + 0.02, y + MARKED * 0.6), SMALL, YELLOW, Align::Left);
}

/// Everything the module doc lists, for `picture` seen as `view`.
pub fn draw(view: &PlanView, picture: &Picture, inputs: &PageInputs, canvas: &mut Canvas) {
    let at = |bearing: f32, range: f32| view.at(picture, bearing, range);
    let on_page = |(x, y): (f32, f32)| x.abs() <= 1.0 && y.abs() <= 1.0;

    // The range rings, their distances on them a little left of the nose
    let (from, to) = if view.ahead_only { (-picture.gimbal, picture.gimbal) } else { (-std::f32::consts::PI, std::f32::consts::PI) };
    arc(canvas, view.center, view.radius / 2.0, from, to, DIM_GREEN, THIN);
    arc(canvas, view.center, view.radius, from, to, GREEN, THIN);
    for (radius, range) in [(view.radius / 2.0, picture.range / 2.0), (view.radius, picture.range)] {
        let spot = (view.center.0 + radius * LABEL_BEARING.sin(), view.center.1 + radius * LABEL_BEARING.cos());
        canvas.boxed_text(format!("{:.0}", range / 1000.0), spot, SMALL, GREEN, Align::Center);
    }

    // The radar's cone: the gimbal's limits, the scan's edges and the arc between them, the beam
    let ray = |canvas: &mut Canvas, bearing: f32, color: [f32; 4], width: f32| {
        canvas.line(view.center, at(bearing, picture.range), color, width);
    };
    ray(canvas, -picture.gimbal, CONE_DIM, THIN);
    ray(canvas, picture.gimbal, CONE_DIM, THIN);
    ray(canvas, picture.scan.0, CONE, THICK);
    ray(canvas, picture.scan.1, CONE, THICK);
    arc(canvas, view.center, view.radius, picture.scan.0, picture.scan.1, CONE, THICK);
    ray(canvas, picture.beam, CONE_DIM, THIN);

    tracks(picture, inputs, canvas, at, on_page);

    // The jet: its body, its wings, its tail
    let (x, y) = view.center;
    canvas.line((x, y - JET_LENGTH * 0.5), (x, y + JET_LENGTH * 0.5), CYAN, THICK);
    canvas.line((x - JET_SPAN * 0.5, y + JET_LENGTH * 0.1), (x + JET_SPAN * 0.5, y + JET_LENGTH * 0.1), CYAN, THICK);
    canvas.line((x - JET_SPAN * 0.25, y - JET_LENGTH * 0.45), (x + JET_SPAN * 0.25, y - JET_LENGTH * 0.45), CYAN, THICK);
}

/// The datalink's tracks, then the radar's contacts, the lock ringed - each `at` its bearing and range, those not
/// `inside` left out. What every radar picture draws the same, whatever its shape.
pub fn tracks(
    picture: &Picture,
    inputs: &PageInputs,
    canvas: &mut Canvas,
    at: impl Fn(f32, f32) -> (f32, f32),
    inside: impl Fn((f32, f32)) -> bool,
) {
    let stick = |(across, along): (f32, f32)| (across * STICK_PER_100 / 100.0, along * STICK_PER_100 / 100.0);
    for known in &picture.link {
        let point = at(known.bearing, known.range);
        if inside(point) {
            mark(canvas, point, false, stick(known.heading), known.altitude, identity_color(known.coalition, inputs.coalition));
            if inputs.mark == Some(known.id.as_str()) {
                marked(canvas, point);
            }
        }
    }
    for contact in &picture.contacts {
        let point = at(contact.bearing, contact.range);
        let alpha = if contact.held { 1.0 } else { 0.5 * contact.fade.max(0.0) };
        if !inside(point) || alpha <= 0.0 {
            continue;
        }
        let coalition = match contact.identity {
            Identity::Identified(coalition) => Some(coalition),
            Identity::Unidentified => None,
        };
        let [r, g, b, _] = identity_color(coalition, inputs.coalition);
        mark(canvas, point, true, stick(contact.heading), contact.altitude, [r, g, b, alpha]);
        if contact.locked {
            canvas.circle(point, LOCK_RING, 24, WHITE, THICK);
        }
        if inputs.mark == Some(contact.id.as_str()) {
            marked(canvas, point);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_arc_is_one_stroke_and_a_whole_circle_closes() {
        let mut canvas = Canvas::default();
        arc(&mut canvas, (0.0, 0.0), 1.0, -std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2, GREEN, THIN);
        assert_eq!(canvas.strokes.len(), 1, "one piece, no gaps");
        let points = &canvas.strokes[0].points;
        let (first, last) = (points[0], points[points.len() - 1]);
        // From straight left, round the top, to straight right
        assert!((first.0 + 1.0).abs() < 1e-4 && first.1.abs() < 1e-4);
        assert!((last.0 - 1.0).abs() < 1e-4 && last.1.abs() < 1e-4);
        arc(&mut canvas, (0.0, 0.0), 1.0, -std::f32::consts::PI, std::f32::consts::PI, GREEN, THIN);
        assert!(canvas.strokes[1].closed);
    }
}
