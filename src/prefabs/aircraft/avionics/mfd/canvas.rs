/*
    What a page draws into: lines and text on a square page, knowing nothing about the screen that will show it.

    Page units: (0, 0) the middle, x across to the right, y up, the page's edges at -1 and 1. Line widths and text
    sizes are in the same units (0.006 is about a pixel and a half on a 512 px screen), so a page looks the same
    on a screen of any resolution. How it gets onto a screen is present.rs's.
*/

/// How a label sits on the point it's given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    /// Its middle on the point.
    Center,
    /// Starting at the point.
    Left,
    /// Ending at the point.
    Right,
}

/// A line through `points` (back to the first if `closed`): one piece, its corners joined - a circle drawn as one
/// is round all the way, with no gaps where its straight pieces meet.
#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub points: Vec<(f32, f32)>,
    pub closed: bool,
    pub color: [f32; 4],
    pub width: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub text: String,
    pub at: (f32, f32),
    /// Its height, in page units.
    pub size: f32,
    pub color: [f32; 4],
    pub align: Align,
}

/// About how wide a character is, for its height - to line text up on one side without measuring it.
pub const CHARACTER_WIDTH: f32 = 0.6;
/// A box text sits on (see `boxed_text`).
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

#[derive(Clone, Debug, Default)]
pub struct Canvas {
    pub strokes: Vec<Stroke>,
    pub labels: Vec<Label>,
}

impl Canvas {
    pub fn line(&mut self, from: (f32, f32), to: (f32, f32), color: [f32; 4], width: f32) {
        self.path(&[from, to], false, color, width);
    }

    /// Through `points`, back to the first if `closed`: one stroke, its corners joined.
    pub fn path(&mut self, points: &[(f32, f32)], closed: bool, color: [f32; 4], width: f32) {
        if points.len() >= 2 {
            self.strokes.push(Stroke { points: points.to_vec(), closed: closed && points.len() > 2, color, width });
        }
    }

    /// A square `half` from its middle each way, its outline or (`filled`) solid.
    pub fn square(&mut self, center: (f32, f32), half: f32, filled: bool, color: [f32; 4], width: f32) {
        let (x, y) = center;
        if filled {
            self.line((x - half, y), (x + half, y), color, half * 2.0);
        } else {
            self.path(&[(x - half, y - half), (x + half, y - half), (x + half, y + half), (x - half, y + half)], true, color, width);
        }
    }

    /// A circle of `radius`, `pieces` straight lines round.
    pub fn circle(&mut self, center: (f32, f32), radius: f32, pieces: usize, color: [f32; 4], width: f32) {
        let points: Vec<(f32, f32)> = (0..pieces.max(3))
            .map(|piece| {
                let turn = piece as f32 / pieces.max(3) as f32 * std::f32::consts::TAU;
                (center.0 + radius * turn.cos(), center.1 + radius * turn.sin())
            })
            .collect();
        self.path(&points, true, color, width);
    }

    pub fn text(&mut self, text: impl Into<String>, at: (f32, f32), size: f32, color: [f32; 4], align: Align) {
        self.labels.push(Label { text: text.into(), at, size, color, align });
    }

    /// `text` on a black box just bigger than it: what's under it (a line it sits on) doesn't show through.
    pub fn boxed_text(&mut self, text: impl Into<String>, at: (f32, f32), size: f32, color: [f32; 4], align: Align) {
        let text = text.into();
        let half = 0.5 * size * CHARACTER_WIDTH * text.chars().count() as f32 + size * 0.25;
        let middle = match align {
            Align::Center => at.0,
            Align::Left => at.0 + half - size * 0.25,
            Align::Right => at.0 - half + size * 0.25,
        };
        self.line((middle - half, at.1), (middle + half, at.1), BLACK, size * 1.3);
        self.text(text, at, size, color, align);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_path_and_a_circle_come_back_round() {
        let mut canvas = Canvas::default();
        canvas.path(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)], true, [1.0; 4], 0.01);
        assert_eq!(canvas.strokes.len(), 1, "one piece");
        assert!(canvas.strokes[0].closed);
        canvas.circle((0.0, 0.0), 0.5, 12, [1.0; 4], 0.01);
        assert_eq!(canvas.strokes.len(), 2);
        assert_eq!(canvas.strokes[1].points.len(), 12);
        assert!(canvas.strokes[1].closed, "round all the way, no gap");
    }
}
