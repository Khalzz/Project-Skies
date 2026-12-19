/*
    F8's heat view: what an IR seeker sees. The world goes grey and dim (the g_vision step's desaturation - see
    Play::after_cameras) and every heat source on it - each aircraft at its nozzle, your own too (its engine,
    afterburner or fire), each flare
    burning, and the sun - is a glowing blob over it, bigger and whiter the brighter it looks from the camera,
    labelled with its heat and how bright it looks from here (the number a seeker compares - see missile::heat).
    Drawn in screen pixels after the grey grade, so the blobs keep their color.
*/

use nalgebra::{UnitQuaternion, Vector3};
use pankarta_software::prelude::*;
use pankarta_software::visuals::thick_lines::LineInstance;
use pankarta_software::visuals::sdf_text::TextFrame;

use crate::prefabs::projectile::missile::heat;
use crate::ui::HUD_FONT;

pub const HEAT_LINES: &str = "heat_lines";
pub const HEAT_TEXT: &str = "heat_text";

const MIN_DISTANCE: f32 = 2.0; // m from the camera: closer, it'd fill the screen
const SUN_DISTANCE: f32 = 10_000.0; // m out along the sun's direction it's drawn
const TEXT_SIZE: f32 = 14.0; // px at 1080 lines

// What's hot, as the view shows it: where, and its heat (None: the sun, always SUN_APPARENT bright)
pub struct Source {
    pub position: Vector3<f32>,
    pub heat: Option<f32>,
}

pub fn register(app: &mut App) {
    app.add_line_set(HEAT_LINES, true);
    app.add_text_set(HEAT_TEXT, true);
}

// Empties its sets: nothing shows unless it's drawn again this frame
pub fn clear(app: &mut App) {
    if let Some(lines) = app.visuals.render_sets.get_lines_mut(HEAT_LINES) {
        lines.dynamic.clear();
    }
    if let Some(text) = app.visuals.render_sets.get_text_mut(HEAT_TEXT) {
        text.clear();
    }
}

// The blobs, seen from `eye` (looking down its -Z) with a vertical field of view of `fovy` degrees
pub fn draw(app: &mut App, eye: Vector3<f32>, rotation: UnitQuaternion<f32>, fovy: f32, sources: &[Source]) {
    let (width, height) = (app.window.pixel_size.width as f32, app.window.pixel_size.height as f32);
    if width <= 0.0 || height <= 0.0 {
        return;
    }
    let tan_half = (fovy.to_radians() / 2.0).tan();
    let aspect = width / height;
    let to_view = rotation.inverse();
    let on_screen = |point: Vector3<f32>| {
        let local = to_view * (point - eye);
        if local.z > -1e-3 {
            return None;
        }
        let (x, y) = (local.x / -local.z / (tan_half * aspect), local.y / -local.z / tan_half);
        (x.abs() <= 1.1 && y.abs() <= 1.1).then(|| ((x + 1.0) / 2.0 * width, (1.0 - y) / 2.0 * height))
    };

    // (where on screen, how bright it looks, its label), dimmest first so the brightest draw on top
    let mut spots: Vec<((f32, f32), f32, String)> = sources
        .iter()
        .filter_map(|source| match source.heat {
            Some(heat) => {
                let distance = (source.position - eye).norm();
                if distance < MIN_DISTANCE {
                    return None;
                }
                let apparent = heat::apparent(heat, distance);
                Some((on_screen(source.position)?, apparent, format!("{heat:.1}  ({apparent:.2})")))
            }
            None => {
                let at = on_screen(eye + source.position * SUN_DISTANCE)?;
                Some((at, heat::SUN_APPARENT, format!("SUN  ({:.2})", heat::SUN_APPARENT)))
            }
        })
        .collect();
    spots.sort_by(|a, b| a.1.total_cmp(&b.1));

    let scale = height / 1080.0;
    for ((x, y), apparent, label) in spots {
        // 0 (dim) .. 1 (searing): halfway at an apparent 1, the sun
        let glow = apparent / (apparent + 1.0);
        let radius = (4.0 + 30.0 * glow) * scale;
        let color = heat_color(glow);
        if let Some(lines) = app.visuals.render_sets.get_lines_mut(HEAT_LINES) {
            blob(&mut lines.dynamic, (x, y), radius * 2.0, [color[0], color[1], color[2], 0.25 * glow + 0.05]);
            blob(&mut lines.dynamic, (x, y), radius, [color[0], color[1], color[2], 0.95]);
        }
        if let Some(text) = app.visuals.render_sets.get_text_mut(HEAT_TEXT) {
            let size = TEXT_SIZE * scale;
            text.push(&label, HUD_FONT, TextFrame::screen(x, y + radius + size, size), [1.0, 1.0, 1.0, 0.9]);
        }
    }
}

// The view's color for a source `glow` bright (0..1): an "ironbow" palette, dark purple-red through orange to white
fn heat_color(glow: f32) -> [f32; 3] {
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
    const COOL: [f32; 3] = [0.45, 0.0, 0.35];
    const WARM: [f32; 3] = [1.0, 0.45, 0.0];
    const HOT: [f32; 3] = [1.0, 1.0, 0.85];
    let glow = glow.clamp(0.0, 1.0);
    if glow < 0.5 {
        mix(COOL, WARM, glow * 2.0)
    } else {
        mix(WARM, HOT, glow * 2.0 - 1.0)
    }
}

// A filled disc `radius` px round `center`: a dot of line as wide as the disc, its two round ends making the circle
fn blob(lines: &mut Vec<LineInstance>, (x, y): (f32, f32), radius: f32, color: [f32; 4]) {
    let mut dot = LineInstance::segment([x - 0.01, y, 0.0], [x + 0.01, y, 0.0], color, radius * 2.0);
    dot.ends = [LineInstance::CAP_ROUND; 2];
    lines.push(dot);
}
