/*
    The horizontal situation page: the jet seen from above in the middle of the screen, nose up, and all round it
    what the radar and the datalink know (see plan.rs) - full range rings, the radar's cone, the contacts and the
    datalink's tracks, behind the jet too. Its range scale is the radar's, on the left edge.

    Picked with the DMS (see Mfds), it has a cursor of its own - the radar's cursor keys move it, not the radar's -
    and the TMS up on a track marks it: a datalink mark, "there's one there", a yellow diamond on both screens.
    Nothing to shoot at: the weapons never take it. TMS down lets it go.
*/

use super::canvas::{Align, Canvas};
use super::pages::{Page, PageInputs, EDGE, GREEN, LABEL_INSET, TEXT, THICK, WHITE};
use super::plan::{self, PlanView};

/// The jet in the middle, the range scale's ring just inside the screen's edges.
// The cursor's bars: apart (half), tall (half)
const CURSOR_GAP: f32 = 0.04;
const CURSOR_HEIGHT: f32 = 0.035;
/// How near the cursor (page units) a track has to be to be marked.
pub const MARK_REACH: f32 = 0.07;

pub const VIEW: PlanView = PlanView { center: (0.0, -0.05), radius: EDGE - 0.08, ahead_only: false };

pub struct Hsd;

impl Page for Hsd {
    fn label(&self) -> &'static str {
        "HSD"
    }

    fn draw(&self, inputs: &PageInputs, canvas: &mut Canvas) {
        let Some(picture) = inputs.radar else {
            canvas.text("NO RAD", (0.0, 0.0), TEXT, GREEN, Align::Center);
            return;
        };
        plan::draw(&VIEW, picture, inputs, canvas);
        canvas.boxed_text(format!("{:.0}", picture.range / 1000.0), (-LABEL_INSET, 0.5), TEXT, GREEN, Align::Center);
        if let Some((x, y)) = inputs.hsd_cursor {
            for side in [-1.0, 1.0] {
                canvas.line((x + side * CURSOR_GAP, y - CURSOR_HEIGHT), (x + side * CURSOR_GAP, y + CURSOR_HEIGHT), WHITE, THICK);
            }
        }
    }
}
