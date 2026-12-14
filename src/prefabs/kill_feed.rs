/*
    The kill feed, top right: who downed or damaged whom, each line on its own dark box for SECONDS, newest on top
    - the old play scene's (scenes::play_old::ui::kill_feed), as a node of its own.

    Whoever gets hurt reports it (`report`): aircraft (prefabs::aircraft) and ground units (prefabs::ground_unit).
    Damage from one shooter to one target stays one line, its total adding up, so a burst of gun fire isn't a
    screenful.
*/

use glyphon::cosmic_text::Align;
use pankarta_software::prelude::*;
use pankarta_software::common::fonts::text_width;
use pankarta_software::ui::ui_node::UiNode;
use pankarta_software::ui::ui_transform::{PositionValue, SizeValue};

use crate::ext::ui_layers;
use crate::prefabs::ground_unit::{air_defense::AirDefenseType, GroundUnit, UnitType};
use crate::scenes::play::battleground::battleground::Coalition;
use crate::ui::{label, HUD_FONT};

pub const KILL_FEED: &str = "kill_feed";

const SECONDS: f32 = 8.0;
const ROWS: usize = 8;
const ROW_HEIGHT: f32 = 26.0;
const ROW_GAP: f32 = 4.0;
const MARGIN: f32 = 16.0; // px from the screen's top right corner
const FONT_SIZE: f32 = 13.0;
const PADDING: f32 = 10.0; // px either side of the text in its box
const GAP: f32 = 5.0; // px between a line's pieces
const PIECES: usize = 4; // who, what they did, to whom, the rest
const PIECE_MAX_WIDTH: f32 = 320.0;
const PLAIN: Color = Color::Rgb(230, 230, 230);

// What happened, by the nodes' ids
pub enum Report {
    // `part` (none for a ground unit) the worst hurt of this hit, `dealt` the hit points it took in all
    Damaged { by: String, target: String, part: Option<String>, dealt: f32, destroyed: bool },
    // Downed or destroyed; `by` none: it did it to itself (a crash)
    Down { target: String, by: Option<(String, String)> }, // (shooter, weapon)
}

// What's been reported since the feed's last frame
#[derive(Default)]
pub struct Reports(Vec<Report>);

pub fn report(scene: &mut SceneAccess, what: Report) {
    if let Some(reports) = scene.get_node_mut(KILL_FEED).and_then(|node| node.get_property_mut::<Reports>()) {
        reports.0.push(what);
    }
}

// How a weapon's named on it: "missiles/aim-9x" is "AIM-9X"
fn weapon_label(weapon: &str) -> String {
    weapon.rsplit('/').next().unwrap_or(weapon).to_uppercase()
}

struct Line {
    pair: Option<(String, String)>, // a damage line's shooter and target: more of it adds to this one
    dealt: f32,
    pieces: [(String, Color, f32); PIECES], // and each one's width, px
    seconds_left: f32,
}

#[derive(Default)]
pub struct KillFeed {
    lines: Vec<Line>, // oldest first
}

// The node: put it up once with the scene
pub fn node() -> Node {
    let at_origin = |node: UiNode| node.set_position(PositionValue::Start(0.0), PositionValue::Start(0.0));
    let mut root = ui_layers::screen_root();
    // Each line's box before its text, so the text is drawn over it
    for row in 0..ROWS {
        root = root.set_child(row_key(row), at_origin(build_box()));
        for piece in 0..PIECES {
            root = root.set_child(piece_key(row, piece), at_origin(build_piece()));
        }
    }
    Node::new(KILL_FEED)
        .with_property(UiLayer::new(root))
        .with_property(Reports::default())
        .with_behavior(KillFeed::default())
}

fn row_key(row: usize) -> String {
    format!("row_{row}")
}

fn piece_key(row: usize, piece: usize) -> String {
    format!("row_{row}_{piece}")
}

fn build_box() -> UiNode {
    label("")
        .set_size(SizeValue::Pixels(PIECE_MAX_WIDTH), SizeValue::Pixels(ROW_HEIGHT))
        .set_background_color(Color::Rgba(0, 0, 0, 150))
        .set_corner_radius(4.0)
        .active(false)
}

fn build_piece() -> UiNode {
    label("")
        .set_size(SizeValue::Pixels(PIECE_MAX_WIDTH), SizeValue::Pixels(ROW_HEIGHT))
        .set_font(HUD_FONT)
        .set_font_size(FONT_SIZE)
        .set_text_color(PLAIN)
        .set_background_color(Color::TRANSPARENT)
        .set_align(Align::Left)
        .active(false)
}

// A unit as the feed names it, in its coalition's color (grey without one)
fn named(scene: &SceneAccess, id: &str) -> (String, Color) {
    let node = scene.get_node(id);
    let name = match node.and_then(|node| node.get_behavior::<GroundUnit>()).map(GroundUnit::unit_type) {
        Some(UnitType::AirDefense(AirDefenseType::Sam(_))) => "SAM".to_owned(),
        Some(UnitType::AirDefense(AirDefenseType::Radar(_))) => "Radar".to_owned(),
        _ => id.to_owned(),
    };
    let color = match node.and_then(|node| node.get_property::<Coalition>()) {
        Some(Coalition::Blue) => Color::Rgb(90, 160, 255),
        Some(Coalition::Red) => Color::Rgb(255, 90, 80),
        Some(Coalition::White) => PLAIN,
        None => Color::Rgb(180, 180, 180),
    };
    (name, color)
}

fn measured(texts: [(String, Color); PIECES]) -> [(String, Color, f32); PIECES] {
    texts.map(|(text, color)| {
        let width = text_width(&text, FONT_SIZE, HUD_FONT);
        (text, color, width)
    })
}

impl KillFeed {
    fn add(&mut self, scene: &SceneAccess, what: Report) {
        let plain = |text: &str| (text.to_owned(), PLAIN);
        let (pair, dealt, texts) = match what {
            Report::Damaged { by, target, part, dealt, destroyed } => {
                let pair = (by.clone(), target.clone());
                // The same shooter on the same target: its line goes, its total carries on to the new one
                let before = self.lines.iter().position(|line| line.pair.as_ref() == Some(&pair));
                let total = dealt + before.map_or(0.0, |index| self.lines.remove(index).dealt);
                let part = part.map(|part| format!("{part} ")).unwrap_or_default();
                let rest = if destroyed { format!("{part}destroyed") } else { format!("{part}-{total:.0}") };
                (Some(pair), total, [named(scene, &by), plain("damaged"), named(scene, &target), plain(&rest)])
            }
            Report::Down { target, by: Some((by, weapon)) } => {
                let rest = format!("with {}", weapon_label(&weapon));
                (None, 0.0, [named(scene, &by), plain("killed"), named(scene, &target), plain(&rest)])
            }
            Report::Down { target, by: None } => {
                (None, 0.0, [named(scene, &target), plain("crashed"), plain(""), plain("")])
            }
        };
        self.lines.push(Line { pair, dealt, pieces: measured(texts), seconds_left: SECONDS });
        let overflow = self.lines.len().saturating_sub(ROWS);
        self.lines.drain(..overflow);
    }
}

impl Behavior for KillFeed {
    fn update(&mut self, node: &mut Node, scene: &mut SceneAccess, app: &mut App) {
        let _timed = pankarta_software::core::tooling::profile::scope("kill feed update");
        let reports = node.get_property_mut::<Reports>().map(|reports| std::mem::take(&mut reports.0));
        for what in reports.unwrap_or_default() {
            self.add(scene, what);
        }
        if !app.time.is_paused() {
            for line in &mut self.lines {
                line.seconds_left -= app.time.delta_time;
            }
        }
        self.lines.retain(|line| line.seconds_left > 0.0);

        let right = app.window.size.width as f32 - MARGIN;
        let Some(layer) = node.get_property_mut::<UiLayer>() else { return };
        for row in 0..ROWS {
            // Newest on top
            let line = self.lines.iter().rev().nth(row);
            let top = MARGIN + row as f32 * (ROW_HEIGHT + ROW_GAP);
            // The box just fits its text
            let pieces_width = line.map_or(0.0, |line| {
                line.pieces.iter().map(|(_, _, width)| width).sum::<f32>() + GAP * (PIECES - 1) as f32
            });
            let box_width = pieces_width + 2.0 * PADDING;
            let left = right - box_width;
            if let Some(node) = layer.get_mut(&row_key(row)) {
                node.set_active(line.is_some());
                ui_layers::place(node, left, top, box_width, ROW_HEIGHT);
            }
            let mut x = left + PADDING;
            for piece in 0..PIECES {
                let Some(node) = layer.get_mut(&piece_key(row, piece)) else { continue };
                let Some((text, color, width)) = line.map(|line| &line.pieces[piece]) else {
                    node.set_active(false);
                    continue;
                };
                node.set_active(true);
                // A pixel spare, so nothing's clipped by rounding
                ui_layers::place(node, x, top, width + 2.0, ROW_HEIGHT);
                node.update_style(|style| style.set_text_color(*color));
                if let Some(label) = node.as_label_mut() {
                    label.set_text(text);
                }
                x += width + GAP;
            }
        }
    }
}
