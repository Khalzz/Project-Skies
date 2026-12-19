/*
    The radar warning receiver's scope (see radar::rwr): the jet in the middle, nose up, and round it every radar it
    hears on its bearing - nearer the middle the more it matters: tracks and launches inside the inner ring, the
    lethal ones on the middle ring, the rest on the outer.

    Each is its threat table's symbol: a hat over one that's flying (an aircraft's radar), a circle round one
    tracking the jet (flashing: a launch), a diamond round the one that matters most. New ones flash for a while.
    Green searching, yellow tracking, red launching.
*/

use super::canvas::{Align, Canvas};
use super::pages::{Page, PageInputs, DIM_GREEN, GREEN, RED, THICK, THIN, YELLOW};
use crate::prefabs::radar::rwr::ThreatState;

/// The rings' radii (page units): where each ring's threats sit, and the circles drawn between them.
const RINGS: [f32; 3] = [0.25, 0.52, 0.78];
const INNER_CIRCLE: f32 = 0.38;
const OUTER_CIRCLE: f32 = 0.92;
/// The bearing ticks: every 30 degrees, this long, out from the outer circle inward.
const TICK: f32 = 0.06;
/// A symbol's text height, and the marks round it: the circle, the diamond, the hat (half width, height above).
const SYMBOL: f32 = 0.085;
const CIRCLE: f32 = 0.085;
const DIAMOND: f32 = 0.11;
const HAT: (f32, f32) = (0.055, 0.075);
/// How fast a launch's circle and a new symbol flash (Hz).
const LAUNCH_FLASH: f32 = 4.0;
const NEW_FLASH: f32 = 2.0;
/// The jet in the middle: its half size.
const JET: f32 = 0.04;

pub struct Rwr;

/// On for the first part of each flash at `rate` (Hz), `clock` seconds on.
fn lit(clock: f32, rate: f32, share: f32) -> bool {
    (clock * rate).fract() < share
}

impl Page for Rwr {
    fn label(&self) -> &'static str {
        "RWR"
    }

    fn draw(&self, inputs: &PageInputs, canvas: &mut Canvas) {
        canvas.circle((0.0, 0.0), INNER_CIRCLE, 64, DIM_GREEN, THIN);
        canvas.circle((0.0, 0.0), OUTER_CIRCLE, 96, GREEN, THIN);
        for step in 0..12 {
            let bearing = (step as f32 * 30.0).to_radians();
            let (x, y) = (bearing.sin(), bearing.cos());
            let length = if step % 3 == 0 { TICK * 1.6 } else { TICK };
            canvas.line((x * OUTER_CIRCLE, y * OUTER_CIRCLE), (x * (OUTER_CIRCLE - length), y * (OUTER_CIRCLE - length)), GREEN, THIN);
        }
        canvas.line((-JET, 0.0), (JET, 0.0), GREEN, THIN);
        canvas.line((0.0, -JET), (0.0, JET * 1.5), GREEN, THIN);

        let Some(picture) = inputs.rwr else { return };
        // The least important first, so the ones that matter most are drawn over them
        for mark in picture.marks.iter().rev() {
            let radius = RINGS[(mark.ring as usize).min(RINGS.len() - 1)];
            let at = (mark.bearing.sin() * radius, mark.bearing.cos() * radius);
            let color = match mark.state {
                ThreatState::Search => GREEN,
                ThreatState::Track => YELLOW,
                ThreatState::Launch => RED,
            };
            if !mark.new || lit(picture.clock, NEW_FLASH, 0.7) {
                canvas.text(mark.symbol.clone(), (at.0, at.1 - SYMBOL * 0.05), SYMBOL, color, Align::Center);
            }
            if mark.airborne {
                let (half, up) = HAT;
                let base = at.1 + SYMBOL * 0.55;
                canvas.path(&[(at.0 - half, base), (at.0, base + up * 0.5), (at.0 + half, base)], false, color, THIN);
            }
            let circled = match mark.state {
                ThreatState::Search => false,
                ThreatState::Track => true,
                ThreatState::Launch => lit(picture.clock, LAUNCH_FLASH, 0.5),
            };
            if circled {
                canvas.circle(at, CIRCLE, 32, color, THICK);
            }
            if mark.top {
                let (x, y) = at;
                canvas.path(&[(x, y + DIAMOND), (x + DIAMOND, y), (x, y - DIAMOND), (x - DIAMOND, y)], true, color, THIN);
            }
        }
    }
}
