/*
    How a page gets onto a screen in the cockpit: rendered into an image the screen's mesh shows as its texture.

    There are `SLOTS` display slots, each a frame target ("display_0", ...) with a line and a text set drawn into
    it in its own pixels. The frame plan draws every slot's sets into its target before the world (see
    `plan_steps`), so the cockpit shows this frame's pictures. The player's jet takes a slot for each of its screens
    (its first screen slot 0...), puts its page into the slot's sets (`present`), and draws the screen's glass with
    `SHADER` showing the slot's image (`material`).

    The slots are the app's, made once (`register`); a jet with more screens than slots leaves the rest dark. Another
    way to show a page (straight on the window, say) would be another function taking the same `Canvas`.
*/

use pankarta_software::prelude::*;
use pankarta_software::core::frame::FramePlan;
use pankarta_software::visuals::sdf_text::TextFrame;
use crate::prefabs::aircraft::avionics::hud;

use super::canvas::{Align, Canvas, CHARACTER_WIDTH};
use crate::ui::HUD_FONT;

/// How many screens can show a picture at once.
pub const SLOTS: usize = 4;
/// A slot's image: pixels a side (square). Sharper up close the higher, but a screen seen small on the window shimmers
/// more (the image has no smaller copies to read from far away); the lines and text keep their size on the page
/// whatever it is. Read once, when the play scene first opens.
pub const RESOLUTION: u32 = 1024;
/// The glass's shader: the slot's image shining through dark glass (assets/shaders/mfd_screen.wgsl).
pub const SHADER: &str = "mfd_screen";

/// Slot `slot`'s target, and its line and text sets.
pub fn target(slot: usize) -> String {
    format!("display_{slot}")
}

fn lines(slot: usize) -> String {
    format!("display_{slot}_lines")
}

fn text(slot: usize) -> String {
    format!("display_{slot}_text")
}

/// Makes the slots' targets and sets - at the play scene's start (the targets once for the app's life).
pub fn register(app: &mut App) {
    for slot in 0..SLOTS {
        app.add_display_target(&target(slot), RESOLUTION, RESOLUTION);
        app.add_line_set(&lines(slot), true);
        app.add_text_set(&text(slot), true);
    }
}

/// `plan` with every slot drawn into its target first - before the world, which shows them.
pub fn plan_steps(mut plan: FramePlan) -> FramePlan {
    for slot in 0..SLOTS {
        plan = plan.target(target(slot), true).lines(lines(slot)).text(text(slot)).end_target();
    }
    plan
}

/// Empties every slot: a screen nobody draws this frame is dark.
pub fn clear(app: &mut App) {
    for slot in 0..SLOTS {
        if let Some(set) = app.visuals.render_sets.get_lines_mut(&lines(slot)) {
            set.dynamic.clear();
        }
        if let Some(set) = app.visuals.render_sets.get_text_mut(&text(slot)) {
            set.clear();
        }
    }
}

/// Where a page point is in a `size` px square image: (0, 0) its top left, y down.
fn pixel((x, y): (f32, f32), size: f32) -> (f32, f32) {
    ((x + 1.0) / 2.0 * size, (1.0 - y) / 2.0 * size)
}

/// Puts `canvas` into slot `slot`'s sets.
pub fn present(app: &mut App, slot: usize, canvas: &Canvas) {
    let size = RESOLUTION as f32;
    // Page units to pixels: the page is 2 units across
    let scale = size / 2.0;
    if let Some(set) = app.visuals.render_sets.get_lines_mut(&lines(slot)) {
        for stroke in &canvas.strokes {
            let points: Vec<[f32; 3]> = stroke.points.iter().map(|&point| {
                let (x, y) = pixel(point, size);
                [x, y, 0.0]
            }).collect();
            // Its corners joined round: a circle's pieces meet without gaps
            set.dynamic.extend(hud::polyline(&points, stroke.closed, true, stroke.color, stroke.width * scale));
        }
    }
    if let Some(set) = app.visuals.render_sets.get_text_mut(&text(slot)) {
        for label in &canvas.labels {
            // Text is placed by its middle: one lined up on a side is moved by about half its width
            let half = 0.5 * label.size * CHARACTER_WIDTH * label.text.chars().count() as f32;
            let x = match label.align {
                Align::Center => label.at.0,
                Align::Left => label.at.0 + half,
                Align::Right => label.at.0 - half,
            };
            let (px, py) = pixel((x, label.at.1), size);
            set.push(&label.text, HUD_FONT, TextFrame::screen(px, py, label.size * scale), label.color);
        }
    }
}

/// The glass's material: showing slot `slot`'s image laid on it by `map` (see mfd::uv_map), `brightness` times as
/// bright, mirrored as `flip` says.
pub fn material(slot: usize, map: super::UvMap, brightness: f32, flip: (bool, bool)) -> Material {
    let flag = |on: bool| if on { 1.0 } else { 0.0 };
    Material::shader(SHADER)
        .texture(format!("{}{}", pankarta_software::asset_manager::textures::TARGET_PREFIX, target(slot)))
        .param("map_x", [map[0][0], map[0][1], map[0][2], 0.0])
        .param("map_y", [map[1][0], map[1][1], map[1][2], 0.0])
        .param("brightness", brightness)
        .param("flip", [flag(flip.0), flag(flip.1)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_fills_the_image_y_down() {
        assert_eq!(pixel((-1.0, 1.0), 512.0), (0.0, 0.0));
        assert_eq!(pixel((1.0, -1.0), 512.0), (512.0, 512.0));
        assert_eq!(pixel((0.0, 0.0), 512.0), (256.0, 256.0));
    }
}
