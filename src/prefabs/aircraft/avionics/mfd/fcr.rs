/*
    The fire-control radar page: the B-scope - the radar's space as a square, bearing across (the gimbal's left
    limit on its left side, the right on its right) and range up (the jet at the bottom edge, the range scale at
    the top). `SPACE` is how big that square is on the screen: its edges are what the radar sees, edge to edge.

    In it:
    - its left and right sides, top to bottom: the gimbal's limits - how far the radar space reaches across;
    - the scan's limits: two blue lines top to bottom at its left and right edges - the slice the search scan
      (A6, A3, A1...) is sweeping now, moving with it when the cursor or a lock moves it;
    - range ticks at a quarter, half and three quarters of the scale on both sides, bearing ticks every 30 degrees
      along the bottom;
    - the contacts and the datalink's tracks (see plan.rs: a square, a line the way it flies, its altitude; white
      unknown, blue a friend, red not; tracks hollow; the lock ringed white);
    - the cursor: two short bars where it is, with the altitudes the scan reaches at its range beside them;
    - where the antenna looks: a caret up from the bottom edge at the beam's bearing, and one in from the left
      edge at its elevation (the side's middle the boresight, its ends the gimbal), their stems inside the space;
    - the button labels, floating on the screen's edges: the mode on the top one, the range scale, scan width
      (A6 = 60 degrees each way) and bars on the left one; and the lock's (else the designated contact's) details
      along the top, under the mode.
*/

use super::canvas::{Align, Canvas};
use super::pages::{Page, PageInputs, DIM_GREEN, EDGE, GREEN, LABEL_INSET, TEXT, THICK, THIN, WHITE};
use super::plan::{self, thousands, SMALL};
use crate::prefabs::radar::airborne::Picture;

/// The radar's space on the screen (page units, -1..1): left, right, bottom, top. The whole screen inside its edge.
const SPACE: (f32, f32, f32, f32) = (-EDGE, EDGE, -EDGE, EDGE);
/// The scan's limits: their color.
const SCAN_LIMITS: [f32; 4] = [0.3, 0.6, 1.0, 1.0];
// The range and bearing ticks: how long, and the bearings' spacing (deg)
const TICK: f32 = 0.04;
const BEARING_TICK_DEG: f32 = 30.0;
// The cursor's bars: apart (half), tall (half)
const CURSOR_GAP: f32 = 0.04;
const CURSOR_HEIGHT: f32 = 0.035;
// The antenna's carets: how big, and how far in from the space's edge their tips are (past the labels on it)
const CARET: f32 = 0.03;
const CARET_REACH: f32 = 0.14;

/// Where a bearing (rad, + right) and range (m) are in the space, for `picture`'s gimbal and range scale.
fn at(picture: &Picture, bearing: f32, range: f32) -> (f32, f32) {
    place(picture.gimbal, picture.range, bearing, range)
}

fn place(gimbal: f32, scale: f32, bearing: f32, range: f32) -> (f32, f32) {
    let (left, right, bottom, top) = SPACE;
    let across = (bearing / gimbal * 0.5 + 0.5) * (right - left) + left;
    let up = range / scale * (top - bottom) + bottom;
    (across, up)
}

fn inside((x, y): (f32, f32)) -> bool {
    let (left, right, bottom, top) = SPACE;
    (left..=right).contains(&x) && (bottom..=top).contains(&y)
}

/// A caret pointing `toward` (unit, page) with its tip at `tip`, and a stem back to `from`.
fn caret(canvas: &mut Canvas, from: (f32, f32), tip: (f32, f32), toward: (f32, f32)) {
    canvas.line(from, tip, GREEN, THIN);
    let back = (tip.0 - toward.0 * CARET, tip.1 - toward.1 * CARET);
    let side = (-toward.1 * CARET * 0.6, toward.0 * CARET * 0.6);
    canvas.path(&[(back.0 + side.0, back.1 + side.1), tip, (back.0 - side.0, back.1 - side.1)], false, GREEN, THICK);
}

pub struct Fcr;

impl Page for Fcr {
    fn label(&self) -> &'static str {
        "FCR"
    }

    fn draw(&self, inputs: &PageInputs, canvas: &mut Canvas) {
        let Some(picture) = inputs.radar else {
            canvas.text("NO RAD", (0.0, 0.0), TEXT, GREEN, Align::Center);
            return;
        };
        let (left, right, bottom, top) = SPACE;

        // Its left and right sides, the gimbal's limits
        canvas.line((left, bottom), (left, top), GREEN, THIN);
        canvas.line((right, bottom), (right, top), GREEN, THIN);

        // The scan's limits: the slice it's sweeping
        for edge in [picture.scan.0, picture.scan.1] {
            let (x, _) = at(picture, edge, 0.0);
            canvas.line((x, bottom), (x, top), SCAN_LIMITS, THICK);
        }

        // The space's ticks: range up both sides, bearing along the bottom
        for quarter in 1..4 {
            let y = bottom + (top - bottom) * quarter as f32 / 4.0;
            let length = if quarter == 2 { TICK * 2.0 } else { TICK };
            canvas.line((left, y), (left + length, y), DIM_GREEN, THIN);
            canvas.line((right, y), (right - length, y), DIM_GREEN, THIN);
        }
        let step = BEARING_TICK_DEG.to_radians();
        let mut bearing = -(picture.gimbal / step).floor() * step;
        while bearing <= picture.gimbal + 1e-4 {
            let (x, _) = at(picture, bearing, 0.0);
            let length = if bearing.abs() < 1e-4 { TICK * 2.0 } else { TICK };
            canvas.line((x, bottom), (x, bottom + length), DIM_GREEN, THIN);
            bearing += step;
        }

        plan::tracks(picture, inputs, canvas, |bearing, range| at(picture, bearing, range), inside);

        // The cursor, and how high the scan reaches at its range
        let (x, y) = at(picture, picture.cursor.bearing, picture.cursor.range);
        for side in [-1.0, 1.0] {
            canvas.line((x + side * CURSOR_GAP, y - CURSOR_HEIGHT), (x + side * CURSOR_GAP, y + CURSOR_HEIGHT), WHITE, THICK);
        }
        canvas.text(thousands(picture.cover.0), (x + CURSOR_GAP * 2.0, y + CURSOR_HEIGHT), SMALL, WHITE, Align::Left);
        canvas.text(thousands(picture.cover.1), (x + CURSOR_GAP * 2.0, y - CURSOR_HEIGHT), SMALL, WHITE, Align::Left);

        // The lock's (else the designated contact's) details, two columns under the top edge
        if let Some(details) = &picture.designated {
            for (index, detail) in details.iter().enumerate() {
                let x = if index < 2 { left + 0.06 } else { 0.06 };
                let y = top - 0.13 - 0.06 * (index % 2) as f32;
                canvas.text(detail.clone(), (x, y), SMALL, WHITE, Align::Left);
            }
        }

        // The buttons' labels, floating on the edges: the mode on the top one, range, scan and bars on the left one
        let (label_top, label_left) = (LABEL_INSET, -LABEL_INSET);
        canvas.boxed_text("CRM", (-0.7, label_top), TEXT, GREEN, Align::Center);
        canvas.boxed_text("RWS", (-0.35, label_top), TEXT, GREEN, Align::Center);
        canvas.boxed_text(format!("{:.0}", picture.range / 1000.0), (label_left, 0.5), TEXT, GREEN, Align::Center);
        canvas.boxed_text(format!("A{:.0}", picture.search.0 / 10.0), (label_left, 0.1), TEXT, GREEN, Align::Center);
        canvas.boxed_text(format!("{}B", picture.search.1), (label_left, -0.1), TEXT, GREEN, Align::Center);

        // Where the antenna looks, over the labels: up from the bottom at the beam's bearing, in from the left at
        // its elevation
        let (beam_x, _) = at(picture, picture.beam, 0.0);
        caret(canvas, (beam_x, bottom), (beam_x, bottom + CARET_REACH), (0.0, 1.0));
        let middle = (bottom + top) * 0.5;
        let elevation_y = middle + (picture.elevation / picture.gimbal).clamp(-1.0, 1.0) * (top - bottom) * 0.5;
        caret(canvas, (left, elevation_y), (left + CARET_REACH, elevation_y), (1.0, 0.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_b_scopes_corners_are_the_gimbal_and_the_range_scale() {
        let (left, right, bottom, top) = SPACE;
        assert_eq!(place(1.0, 40_000.0, -1.0, 0.0), (left, bottom));
        assert_eq!(place(1.0, 40_000.0, 1.0, 40_000.0), (right, top));
        assert!(inside(place(1.0, 40_000.0, 0.0, 20_000.0)));
        assert!(!inside(place(1.0, 40_000.0, 0.0, 50_000.0)));
    }
}
