/*
    The unit indicator (the "Unit indicator" setting): over every aircraft in the air and every ground unit standing, but the player's own and the one
    the camera follows: a small triangle in its team's color pointing down at it, and over that how far it is from
    the player, white on a dark box so it reads against any sky, sea or ground - no names. A node of its own, put up
    once with the scene and placed by `update` every frame, once the camera's placed.

    Missiles in flight get one too, in the color of the team that fired them, their distance marked "MSL" - never
    grouped with the aircraft round them - and a thin line, in the same color, from each one to what it's homing on
    (`MISSILE_LINES`).
*/

use glyphon::cosmic_text::Align;
use nalgebra::Vector3;
use pankarta_software::prelude::*;
use pankarta_software::scene_manager::node::properties::{CameraLens, Transform3D};
use pankarta_software::common::fonts::text_width;
use pankarta_software::ui::ui_transform::{PositionValue, SizeValue};
use pankarta_software::visuals::thick_lines::LineInstance;

use crate::ext::ui_layers;
use crate::game_settings::GAME_SETTINGS;
use crate::prefabs::aircraft::aircraft::Aircraft;
use crate::prefabs::camera::camera::Camera;
use crate::prefabs::ground_unit::{Destroyed, GroundUnit};
use crate::prefabs::projectile::missile::Missile;
use crate::scenes::play::battleground::battleground::Player;
use crate::scenes::play::battleground::battleground::Coalition;
use crate::ui::{label, HUD_FONT};

const UNIT_INDICATOR: &str = "unit_indicator";
/// The line set the missiles' lines to their targets are drawn in - see `update`.
pub const MISSILE_LINES: &str = "missile_target_lines";
const MISSILE_LINE_WIDTH: f32 = 1.5; // px
const MISSILE_LINE_ALPHA: f32 = 0.75;

const TAGS: usize = 24; // the most shown at once: the nearest
const HEIGHT_METERS: f32 = 6.0; // over the aircraft's middle, straight up in the world
const MISSILE_HEIGHT_METERS: f32 = 1.5; // over a missile's
const MARKER: &str = "\u{25BC}"; // the triangle
const MARKER_SIZE: f32 = 11.0; // its font size
const MARKER_HEIGHT: f32 = 16.0; // px, its box
const FONT_SIZE: f32 = 12.0; // the distance's
const BOX_HEIGHT: f32 = 16.0;
const BOX_PADDING: f32 = 4.0; // px either side of the distance
const CLUSTER_PX: f32 = 40.0; // tags closer than this on screen (same team) become one
const DISTANCE_COLOR: Color = Color::Rgb(255, 255, 255);

struct Tag {
    distance: String,
    team: Color,
    at: (f32, f32), // px: the triangle's bottom middle
    range: f32,     // m
    coalition: Option<Coalition>,
    members: usize, // how many units it stands for
    missile: bool,
}

// The node: put it up once with the scene
pub fn node() -> Node {
    let piece = |size: f32, height: f32| {
        label("")
            .set_size(SizeValue::Pixels(100.0), SizeValue::Pixels(height))
            .set_position(PositionValue::Start(0.0), PositionValue::Start(0.0))
            .set_font(HUD_FONT)
            .set_font_size(size)
            .set_background_color(Color::TRANSPARENT)
            .set_align(Align::Left)
            .active(false)
    };
    let mut root = ui_layers::screen_root();
    for tag in 0..TAGS {
        root = root.set_child(key(tag, "marker"), piece(MARKER_SIZE, MARKER_HEIGHT));
        let distance = piece(FONT_SIZE, BOX_HEIGHT)
            .set_text_color(DISTANCE_COLOR)
            .set_background_color(Color::Rgba(0, 0, 0, 170))
            .set_corner_radius(3.0)
            .set_align(Align::Center);
        root = root.set_child(key(tag, "distance"), distance);
    }
    let mut layer = UiLayer::new(root);
    layer.set_z_index(ui_layers::ON_BOTTOM);
    Node::new(UNIT_INDICATOR).with_property(layer)
}

fn key(tag: usize, piece: &str) -> String {
    format!("tag_{tag}_{piece}")
}

fn team_color(coalition: Option<&Coalition>) -> Color {
    match coalition {
        Some(Coalition::Blue) => Color::Rgb(60, 140, 255),
        Some(Coalition::Red) => Color::Rgb(255, 60, 50),
        Some(Coalition::White) => Color::Rgb(255, 255, 255),
        None => Color::Rgb(160, 160, 160),
    }
}

fn distance(meters: f32) -> String {
    if meters < 1_000.0 {
        format!("{:.0} m", (meters / 10.0).round() * 10.0)
    } else {
        format!("{:.1} km", meters / 1_000.0)
    }
}

// Every aircraft in the air that's on screen, as its tag; none while the setting's off
fn tags(scene: &Scene, width: f32, height: f32) -> Vec<Tag> {
    if !GAME_SETTINGS.lock().unwrap().show_unit_indicator {
        return vec![];
    }
    let Some(camera) = scene.get_node("Camera") else { return vec![] };
    let (Some(lens), Some(eye), Some(view)) =
        (camera.get_property::<CameraLens>(), camera.get_property::<Transform3D>(), camera.get_behavior::<Camera>())
    else {
        return vec![];
    };
    let followed = view.following();
    let player = scene
        .content
        .nodes
        .iter()
        .find(|node| node.get_property::<Player>().is_some())
        .and_then(|node| node.get_property::<Transform3D>())
        .map_or(eye.position, |transform| transform.position);
    let focal = 1.0 / (lens.fovy.to_radians() / 2.0).tan();

    let mut tags: Vec<Tag> = scene
        .content
        .nodes
        .iter()
        .filter(|node| node.get_property::<Player>().is_none() && Some(node.id.as_str()) != followed)
        .filter_map(|node| {
            // An aircraft in the air, a ground unit still standing, or a missile flying - its team the shooter's
            let missile = node.get_behavior::<Missile>();
            let coalition = match missile {
                Some(missile) => scene.get_node(missile.shooter()).and_then(|shooter| shooter.get_property::<Coalition>()),
                None => node.get_property::<Coalition>(),
            };
            match (node.get_behavior::<Aircraft>(), missile) {
                (Some(aircraft), _) => {
                    if aircraft.sensors.weight_on_wheels || aircraft.damage.wrecked() {
                        return None;
                    }
                }
                (None, Some(_)) => {}
                (None, None) => {
                    node.get_behavior::<GroundUnit>()?;
                    if node.get_property::<Destroyed>().is_some() {
                        return None;
                    }
                }
            }
            let position = node.get_property::<Transform3D>()?.position;
            let over = if missile.is_some() { MISSILE_HEIGHT_METERS } else { HEIGHT_METERS };
            let seen = eye.rotation.inverse() * (position + Vector3::y() * over - eye.position);
            if seen.z > -1.0 {
                return None;
            }
            let x = (seen.x / -seen.z * focal * height / width + 1.0) / 2.0 * width;
            let y = (1.0 - seen.y / -seen.z * focal) / 2.0 * height;
            if !(0.0..=width).contains(&x) || !(0.0..=height).contains(&y) {
                return None;
            }
            let team = team_color(coalition);
            let range = (position - player).norm();
            let text = if missile.is_some() { format!("MSL {}", distance(range)) } else { distance(range) };
            Some(Tag { distance: text, team, at: (x, y), range, coalition: coalition.copied(), members: 1, missile: missile.is_some() })
        })
        .collect();
    tags.sort_by(|a, b| a.range.total_cmp(&b.range));
    let mut tags = clusters(tags);
    tags.truncate(TAGS);
    tags
}

// Tags of one team close together on screen become one: at the group's middle, the nearest one's range (they
// come nearest first). Apart again as they spread on screen
fn clusters(nearest_first: Vec<Tag>) -> Vec<Tag> {
    // Each group, with the sum of its members' positions
    let mut groups: Vec<(Tag, (f32, f32))> = Vec::new();
    for tag in nearest_first {
        let joined = groups.iter_mut().find(|(group, sum)| {
            let count = group.members as f32;
            group.coalition == tag.coalition
                && !group.missile
                && !tag.missile
                && ((sum.0 / count - tag.at.0).powi(2) + (sum.1 / count - tag.at.1).powi(2)).sqrt() <= CLUSTER_PX
        });
        match joined {
            Some((group, sum)) => {
                group.members += 1;
                sum.0 += tag.at.0;
                sum.1 += tag.at.1;
                group.at = (sum.0 / group.members as f32, sum.1 / group.members as f32);
            }
            None => {
                let sum = tag.at;
                groups.push((tag, sum));
            }
        }
    }
    groups.into_iter().map(|(group, _)| group).collect()
}

// Each missile homing on an aircraft (or a flare): from where it is to where that is, in its shooter's team color
fn missile_lines(scene: &Scene) -> Vec<(Vector3<f32>, Vector3<f32>, Color)> {
    scene
        .content
        .nodes
        .iter()
        .filter_map(|node| {
            let missile = node.get_behavior::<Missile>()?;
            let target = missile.telemetry().target?;
            let from = node.get_property::<Transform3D>()?.position;
            let to = scene.get_node(&target)?.get_property::<Transform3D>()?.position;
            let coalition = scene.get_node(missile.shooter()).and_then(|shooter| shooter.get_property::<Coalition>());
            Some((from, to, team_color(coalition)))
        })
        .collect()
}

// Places the tags and the missiles' lines; `hidden`: none, whatever the setting (the pause menu's up)
pub fn update(scene: &mut Scene, app: &mut App, hidden: bool) {
    let (width, height) = (app.window.size.width as f32, app.window.size.height as f32);
    let shown = !hidden && GAME_SETTINGS.lock().unwrap().show_unit_indicator;
    let lines = if shown { missile_lines(scene) } else { vec![] };
    if let Some(set) = app.visuals.render_sets.get_lines_mut(MISSILE_LINES) {
        set.dynamic.clear();
        for (from, to, color) in lines {
            let [r, g, b] = match color {
                Color::Rgb(r, g, b) => [r, g, b],
                _ => [255, 255, 255],
            };
            let rgba = [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, MISSILE_LINE_ALPHA];
            set.dynamic.push(LineInstance::segment(from.into(), to.into(), rgba, MISSILE_LINE_WIDTH));
        }
    }
    let tags = if hidden { vec![] } else { tags(scene, width, height) };
    let Some(layer) = scene.get_node_mut(UNIT_INDICATOR).and_then(|node| node.get_property_mut::<UiLayer>()) else {
        return;
    };
    for index in 0..TAGS {
        let tag = tags.get(index);
        // Each piece centered over the point, its bottom `over` px above it
        let mut show = |piece: &str, text: &str, color: Option<Color>, size: f32, height: f32, over: f32, padding: f32| {
            let Some(node) = layer.get_mut(&key(index, piece)) else { return };
            let Some(tag) = tag else {
                node.set_active(false);
                return;
            };
            node.set_active(true);
            // A pixel spare, so nothing's clipped by rounding
            let width = text_width(text, size, HUD_FONT) + 2.0 * padding + 1.0;
            ui_layers::place(node, tag.at.0 - width / 2.0, tag.at.1 - over - height, width, height);
            if let Some(color) = color {
                node.update_style(|style| style.set_text_color(color));
            }
            if let Some(label) = node.as_label_mut() {
                label.set_text(text);
            }
        };
        show("marker", MARKER, tag.map(|tag| tag.team), MARKER_SIZE, MARKER_HEIGHT, 0.0, 0.0);
        let text = tag.map_or("", |tag| tag.distance.as_str());
        show("distance", text, None, FONT_SIZE, BOX_HEIGHT, MARKER_HEIGHT, BOX_PADDING);
    }
}
