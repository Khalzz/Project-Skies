/*
    The weapons page: the jet's stations (hardpoints) top to bottom in order, each with what hangs on it - its
    name on the left, the store on the right, "----" on an empty one. The selected weapon's stations white and
    boxed, the rest green; how many of each kind are aboard along the top.
*/

use super::canvas::{Align, Canvas};
use super::pages::{Page, PageInputs, DIM_GREEN, EDGE, GREEN, THIN, WHITE};

/// The rows: how tall each is (page units) and the text's height.
const ROW: f32 = 0.15;
const ROW_TEXT: f32 = 0.055;
/// The first row's middle, from the top edge.
const FIRST_ROW: f32 = 0.3;
/// The rows' left and right ends.
const SIDE: f32 = EDGE - 0.12;

pub struct Wpns;

impl Page for Wpns {
    fn label(&self) -> &'static str {
        "WPNS"
    }

    fn draw(&self, inputs: &PageInputs, canvas: &mut Canvas) {
        // How many of each kind, in station order
        let mut kinds: Vec<(&str, usize)> = Vec::new();
        for store in inputs.stations.iter().filter_map(|station| station.store.as_deref()) {
            match kinds.iter_mut().find(|(kind, _)| *kind == store) {
                Some((_, count)) => *count += 1,
                None => kinds.push((store, 1)),
            }
        }
        let summary: Vec<String> = kinds.iter().map(|(kind, count)| format!("{count} {kind}")).collect();
        canvas.text(summary.join("  "), (0.0, EDGE - 0.16), ROW_TEXT, GREEN, Align::Center);

        for (index, station) in inputs.stations.iter().enumerate() {
            let y = EDGE - FIRST_ROW - ROW * index as f32;
            let color = if station.selected { WHITE } else { GREEN };
            canvas.text(station.name.to_uppercase(), (-SIDE, y), ROW_TEXT, color, Align::Left);
            match &station.store {
                Some(store) => canvas.text(store.clone(), (SIDE, y), ROW_TEXT, color, Align::Right),
                None => canvas.text("----", (SIDE, y), ROW_TEXT, DIM_GREEN, Align::Right),
            }
            if station.selected {
                let half = (ROW * 0.45, SIDE + 0.03);
                canvas.path(
                    &[(-half.1, y - half.0), (half.1, y - half.0), (half.1, y + half.0), (-half.1, y + half.0)],
                    true,
                    WHITE,
                    THIN,
                );
            }
        }
        if inputs.stations.is_empty() {
            canvas.text("NO STATIONS", (0.0, 0.0), ROW_TEXT, GREEN, Align::Center);
        }
    }
}
