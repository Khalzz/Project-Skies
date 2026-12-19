/*
    The radar's top-down picture (a B-scope) in the bottom left corner of the screen, for F5's aircraft radars view: what a
    radar page on the jet's display will show, drawn plainly to check the radar works before the cockpit gets one.

    Bearing across (the gimbal's limits at the edges), range up (the range scale at the top). On it:
    - the scan's edges (green) and the beam (orange) sweeping between them;
    - each contact as a square in its IFF's color, fading after each paint (hollow once it's missed one), a stick
      from it the way it's flying (longer the faster), its altitude in thousands of feet beside it; the designated
      one (under the cursor) circled, the lock in a wider circle, its details (range, altitude, speed, heading, closure, aspect, track) under
      the picture;
    - the datalink's tracks: a diamond in the reporting side's IFF color (cyan if unknown) where it was last
      reported (it jumps on with each message), its stick, its altitude, who sent it (G ground radar, A aircraft)
      and how old it is (s);
    - what the beam passed over and couldn't paint: an X, magenta notched, grey masked;
    - the cursor, two short upright bars, with the altitudes the scan reaches at its range (thousands of feet, top
      and bottom) beside it;
    - the radar's mode, scan, range scale and frame time over it.
*/

use pankarta_software::prelude::*;
use pankarta_software::visuals::sdf_text::TextFrame;
use pankarta_software::visuals::thick_lines::LineInstance;

use super::airborne::Picture;
use super::sensor::Refused;
use super::{identity_color, Identity};
use crate::ui::HUD_FONT;

pub const SCOPE_LINES: &str = "radar_scope_lines";
pub const SCOPE_TEXT: &str = "radar_scope_text";

// Its size and margin from the screen's corner, and its text's size (px at 1080 lines)
const SIZE: f32 = 340.0;
const MARGIN: f32 = 40.0;
const TEXT_SIZE: f32 = 13.0;
// A contact's square and the cursor's bars (px at 1080 lines)
const MARK: f32 = 5.0;
const CURSOR_GAP: f32 = 5.0;
const CURSOR_HEIGHT: f32 = 9.0;
const FEET_PER_METER: f32 = 3.28084;
// The heading stick: px at 1080 lines per 100 m/s
const STICK_PER_100: f32 = 6.0;
const LINK_UNKNOWN: [f32; 3] = [0.3, 0.9, 1.0];

const BACKGROUND: [f32; 4] = [0.0, 0.05, 0.02, 0.6];
const FRAME: [f32; 4] = [0.6, 0.7, 0.6, 0.9];
const GRID: [f32; 4] = [0.6, 0.7, 0.6, 0.2];
const SCAN: [f32; 4] = [0.2, 1.0, 0.4, 0.7];
const BEAM: [f32; 4] = [1.0, 0.55, 0.1, 0.6];
const CURSOR: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const TEXT: [f32; 4] = [0.8, 1.0, 0.8, 0.95];

/// Registers its line and text sets (in screen pixels).
pub fn register(app: &mut App) {
    app.add_line_set(SCOPE_LINES, true);
    app.add_text_set(SCOPE_TEXT, true);
}

/// Empties its sets: nothing shows unless it's drawn again this frame.
pub fn clear(app: &mut App) {
    if let Some(lines) = app.visuals.render_sets.get_lines_mut(SCOPE_LINES) {
        lines.dynamic.clear();
    }
    if let Some(text) = app.visuals.render_sets.get_text_mut(SCOPE_TEXT) {
        text.clear();
    }
}

/// A heading stick (px) for a velocity on the picture: across, along (m/s; along is up the screen).
fn stick((across, along): (f32, f32), scale: f32) -> (f32, f32) {
    let per = STICK_PER_100 * scale / 100.0;
    (across * per, -along * per)
}

/// Draws `picture`.
pub fn draw(app: &mut App, picture: &Picture) {
    let height = app.window.pixel_size.height as f32;
    if height <= 0.0 {
        return;
    }
    let scale = height / 1080.0;
    let size = SIZE * scale;
    let (left, top) = (MARGIN * scale, height - MARGIN * scale - size);
    // Where a bearing (rad) and range (m) are on the screen
    let at = |bearing: f32, range: f32| {
        (
            left + (bearing / picture.gimbal + 1.0) / 2.0 * size,
            top + (1.0 - range / picture.range) * size,
        )
    };
    let inside = |(x, y): (f32, f32)| x >= left && x <= left + size && y >= top && y <= top + size;

    let mut lines = Vec::new();
    let mut segment = |from: (f32, f32), to: (f32, f32), color: [f32; 4], width: f32| {
        lines.push(LineInstance::segment([from.0, from.1, 0.0], [to.0, to.1, 0.0], color, width * scale));
    };

    // The background (one wide line), the frame, the boresight and the range quarters
    segment((left, top + size / 2.0), (left + size, top + size / 2.0), BACKGROUND, SIZE);
    let corners = [(left, top), (left + size, top), (left + size, top + size), (left, top + size)];
    for index in 0..4 {
        segment(corners[index], corners[(index + 1) % 4], FRAME, 1.5);
    }
    segment((left + size / 2.0, top), (left + size / 2.0, top + size), GRID, 1.0);
    for quarter in 1..4 {
        let y = top + size * quarter as f32 / 4.0;
        segment((left, y), (left + size, y), GRID, 1.0);
    }

    // The scan's edges and the beam
    for edge in [picture.scan.0, picture.scan.1] {
        segment(at(edge, 0.0), at(edge, picture.range), SCAN, 1.5);
    }
    segment(at(picture.beam, 0.0), at(picture.beam, picture.range), BEAM, 1.0);

    // What the beam couldn't paint
    let mark = MARK * scale;
    for &(bearing, range, reason, fade) in &picture.refused {
        let (x, y) = at(bearing, range);
        if fade <= 0.0 || !inside((x, y)) {
            continue;
        }
        let [r, g, b] = match reason {
            Refused::Notched => [1.0, 0.2, 1.0],
            Refused::Hidden => [0.5, 0.5, 0.5],
        };
        let color = [r, g, b, fade];
        segment((x - mark, y - mark), (x + mark, y + mark), color, 1.5);
        segment((x - mark, y + mark), (x + mark, y - mark), color, 1.5);
    }

    // The contacts
    let mut labels: Vec<(String, (f32, f32), [f32; 4])> = Vec::new();
    for contact in &picture.contacts {
        let (x, y) = at(contact.bearing, contact.range);
        if !inside((x, y)) {
            continue;
        }
        let [r, g, b] = identity_color(contact.identity);
        // Held: solid, brighter just after a paint; lost: a hollow square fading out
        let alpha = if contact.held { 0.5 + 0.5 * contact.fade.max(0.0) } else { contact.fade.max(0.0) };
        if alpha <= 0.0 {
            continue;
        }
        let color = [r, g, b, alpha];
        if contact.held {
            segment((x - mark, y), (x + mark, y), color, mark * 2.0 / scale);
        } else {
            let square = [(x - mark, y - mark), (x + mark, y - mark), (x + mark, y + mark), (x - mark, y + mark)];
            for index in 0..4 {
                segment(square[index], square[(index + 1) % 4], color, 1.5);
            }
        }
        if contact.designated || contact.locked {
            // The lock's ring wider than the cursor's
            let ring = mark * if contact.locked { 3.2 } else { 2.2 };
            let pieces = 16;
            for piece in 0..pieces {
                let turn = |p: usize| p as f32 / pieces as f32 * std::f32::consts::TAU;
                segment(
                    (x + ring * turn(piece).cos(), y + ring * turn(piece).sin()),
                    (x + ring * turn(piece + 1).cos(), y + ring * turn(piece + 1).sin()),
                    CURSOR,
                    1.5,
                );
            }
        }
        if contact.held {
            let stick = stick(contact.heading, scale);
            segment((x, y), (x + stick.0, y + stick.1), color, 1.5);
            labels.push((format!("{:.0}", contact.altitude * FEET_PER_METER / 1000.0), (x + mark * 3.5, y), color));
        }
    }

    // The datalink's tracks
    for known in &picture.link {
        let (x, y) = at(known.bearing, known.range);
        if !inside((x, y)) {
            continue;
        }
        let [r, g, b] = match known.coalition {
            Some(coalition) => identity_color(Identity::Identified(coalition)),
            None => LINK_UNKNOWN,
        };
        let color = [r, g, b, 0.9];
        let diamond = [(x, y - mark * 1.3), (x + mark * 1.3, y), (x, y + mark * 1.3), (x - mark * 1.3, y)];
        for index in 0..4 {
            segment(diamond[index], diamond[(index + 1) % 4], color, 1.5);
        }
        let stick = stick(known.heading, scale);
        segment((x, y), (x + stick.0, y + stick.1), color, 1.5);
        labels.push((
            format!("{:.0} {} {:.0}s", known.altitude * FEET_PER_METER / 1000.0, known.kind.letter(), known.age),
            (x + mark * 4.5, y),
            color,
        ));
    }

    // The cursor: two short bars, and the scan's reach in altitude at its range
    let (x, y) = at(picture.cursor.bearing, picture.cursor.range);
    let (gap, tall) = (CURSOR_GAP * scale, CURSOR_HEIGHT * scale);
    segment((x - gap, y - tall), (x - gap, y + tall), CURSOR, 2.0);
    segment((x + gap, y - tall), (x + gap, y + tall), CURSOR, 2.0);
    let thousands = |meters: f32| format!("{:.0}", meters * FEET_PER_METER / 1000.0);
    labels.push((thousands(picture.cover.0), (x + gap * 4.0, y - tall), CURSOR));
    labels.push((thousands(picture.cover.1), (x + gap * 4.0, y + tall), CURSOR));

    // Its status over it, and the range scale at the top right
    let text_size = TEXT_SIZE * scale;
    labels.push((picture.status.clone(), (left + size / 2.0, top - text_size), TEXT));
    labels.push((format!("{:.0}", picture.range / 1000.0), (left + size + text_size * 1.2, top + text_size * 0.5), TEXT));
    // The designated contact's details, under it (the picture sits a margin over the screen's bottom - they go
    // in its right side instead, over its top right corner if they don't fit)
    if let Some(details) = &picture.designated {
        for (index, detail) in details.iter().enumerate() {
            let y = top + text_size * (1.5 + 1.3 * index as f32);
            labels.push((detail.clone(), (left + size + text_size * 9.0, y), CURSOR));
        }
    }

    if let Some(set) = app.visuals.render_sets.get_lines_mut(SCOPE_LINES) {
        set.dynamic.extend(lines);
    }
    if let Some(text) = app.visuals.render_sets.get_text_mut(SCOPE_TEXT) {
        for (label, (x, y), color) in labels {
            text.push(&label, HUD_FONT, TextFrame::screen(x, y, text_size), color);
        }
    }
}
