/*
    The pages a screen can show, by kind - what a plane's mfd.ron lists. Each draws into a `Canvas` (canvas.rs)
    from `PageInputs`, what the jet's systems give it this frame; a page knows nothing about which screen it's on,
    how big it is, or how it gets there.

    A new page: a type with `Page`, and its kind in `page` and `KINDS`. It's then in every plane's reach, by name.

    Around every page the screen draws the same frame (see `draw_frame`): the pages it steps through along the
    bottom edge, the one showing boxed - the labels of the buttons that would pick them, over whatever the page
    drew there (each on a black box of its own, so it floats on a line it sits on).
*/

use super::canvas::{Align, Canvas};
use super::fcr::Fcr;
use super::hsd::Hsd;
use super::wpns::Wpns;
use super::rwr::Rwr;
use crate::prefabs::radar::rwr::RwrPicture;
use crate::prefabs::radar::airborne::Picture;
use crate::scenes::play::battleground::battleground::Coalition;

/// Every page kind there is.
pub const KINDS: [&str; 5] = ["fcr", "hsd", "wpns", "rwr", "blank"];

// The screens' colors (linear-ish rgb, alpha): the usual green, and white, yellow, red, blue and cyan for what stands
// out. Contacts: white unknown, blue a friend, red not
pub const GREEN: [f32; 4] = [0.25, 1.0, 0.35, 1.0];
pub const DIM_GREEN: [f32; 4] = [0.25, 1.0, 0.35, 0.45];
pub const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
pub const YELLOW: [f32; 4] = [1.0, 0.95, 0.2, 1.0];
pub const RED: [f32; 4] = [1.0, 0.25, 0.2, 1.0];
pub const CYAN: [f32; 4] = [0.3, 0.9, 1.0, 1.0];
pub const BLUE: [f32; 4] = [0.25, 0.55, 1.0, 1.0];

/// Line widths and the text's height (page units, see canvas.rs).
pub const THIN: f32 = 0.006;
pub const THICK: f32 = 0.01;
pub const TEXT: f32 = 0.065;

/// Where the button labels sit: this far in from the page's edge - on the edge a page drawn to `EDGE` has.
pub const LABEL_INSET: f32 = 0.93;
/// How far out a page's picture reaches (page units each way from the middle): it fills the screen.
pub const EDGE: f32 = 0.93;

/// One of the jet's stations (hardpoints), for the WPNS page.
#[derive(Clone, Debug, PartialEq)]
pub struct Station {
    /// The hardpoint's name ("1 Left wingtip").
    pub name: String,
    /// What hangs on it ("AIM-9X") - none: empty.
    pub store: Option<String>,
    /// It's the weapon selected.
    pub selected: bool,
}

/// What the jet's systems give the pages this frame.
#[derive(Clone, Copy, Default)]
pub struct PageInputs<'a> {
    /// The radar's picture - none: no radar, or it hasn't scanned yet.
    pub radar: Option<&'a Picture>,
    /// The jet's own side: what a contact's IFF answer means (friend or not).
    pub coalition: Option<Coalition>,
    /// The jet's stations, in order.
    pub stations: &'a [Station],
    /// The HSD's mark: the track it's on, by id.
    pub mark: Option<&'a str>,
    /// The HSD's cursor (page units) - only while the HSD is the screen the pilot's working (see Mfds).
    pub hsd_cursor: Option<(f32, f32)>,
    /// What the radar warning receiver hears - none: the jet has none.
    pub rwr: Option<&'a RwrPicture>,
}

/// A page: what it's called on its button, and how it draws.
pub trait Page: Send + Sync {
    /// Its button's label ("FCR").
    fn label(&self) -> &'static str;
    fn draw(&self, inputs: &PageInputs, canvas: &mut Canvas);
}

/// The page of kind `kind` - none: there's no such kind (see `KINDS`).
pub fn page(kind: &str) -> Option<Box<dyn Page>> {
    match kind {
        "fcr" => Some(Box::new(Fcr)),
        "hsd" => Some(Box::new(Hsd)),
        "wpns" => Some(Box::new(Wpns)),
        "rwr" => Some(Box::new(Rwr)),
        "blank" => Some(Box::new(Blank)),
        _ => None,
    }
}

/// Nothing: the screen dark, but for its frame.
pub struct Blank;

impl Page for Blank {
    fn label(&self) -> &'static str {
        "BLANK"
    }

    fn draw(&self, _inputs: &PageInputs, _canvas: &mut Canvas) {}
}

/// The frame round every page: `labels` (the screen's pages, in order) along the bottom, `showing` boxed.
pub fn draw_frame(labels: &[&str], showing: usize, canvas: &mut Canvas) {
    let count = labels.len().min(5);
    for (index, label) in labels.iter().take(count).enumerate() {
        // The five bottom buttons, left to right; the pages from the middle one out
        let x = -0.7 + 0.35 * (index + (5 - count) / 2) as f32;
        let y = -LABEL_INSET;
        canvas.boxed_text(*label, (x, y), TEXT, GREEN, Align::Center);
        if index == showing {
            let half = (0.5 * TEXT * super::canvas::CHARACTER_WIDTH * label.len() as f32 + 0.02, TEXT * 0.7);
            canvas.path(
                &[(x - half.0, y - half.1), (x + half.0, y - half.1), (x + half.0, y + half.1), (x - half.0, y + half.1)],
                true,
                GREEN,
                THIN,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_is_a_page() {
        for kind in KINDS {
            assert!(page(kind).is_some(), "{kind}");
        }
        assert!(page("teletext").is_none());
    }

    #[test]
    fn the_frame_boxes_the_page_showing() {
        let mut canvas = Canvas::default();
        draw_frame(&["FCR", "BLANK"], 1, &mut canvas);
        assert_eq!(canvas.labels.len(), 2);
        // Each label's black box, then the frame round the second
        assert_eq!(canvas.strokes.len(), 2 + 1, "two backings, one frame");
        let frame = canvas.strokes.last().unwrap();
        let box_x: f32 = frame.points.iter().map(|point| point.0).sum::<f32>() / 4.0;
        assert!((box_x - canvas.labels[1].at.0).abs() < 0.05);
    }
}
