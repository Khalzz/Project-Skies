//! Live test widgets for the Controller settings page: each flight section
//! (Stick, Rudder, Throttle) shows what its inputs are doing right now, next
//! to the bindings that drive them - press a key or move an axis and the
//! widget answers, so a binding can be judged without leaving the page.
//!
//! Every widget is a fixed-size frame with spacer children whose sizes are
//! rewritten each frame (the `ui::slider` technique), so nothing here needs
//! the engine to move nodes at runtime. `update` is called from
//! `ui::refresh_controller_states`.
//!
//! The throttle and rudder run through the aircraft's real `Throttle` and
//! `Pedals`, so the test shows the same lag and lever behaviour as flying.

use std::cell::{Cell, RefCell};

use glyphon::cosmic_text::Align;
use pankarta_software::core::app::App;
use pankarta_software::common::color::Color;
use pankarta_software::ui::ui_node::UiNode;
use pankarta_software::ui::ui_transform::{Anchor, Orientation, PositionValue, SizeValue};

use crate::ext::input::InputExt;
use crate::ext::ui_layers::{click, place, GameUi};
use crate::game_settings::{ThrottleStop, ThrottleStops, GAME_SETTINGS};
use crate::prefabs::aircraft::flight_controls::controls::{pedals::Pedals, throttle::Throttle};
use crate::ui::label;

/// Where each widget sits once the page is built - the section card's "Viz".
pub const STICK_PATH: &str = "Settings/Content/Controller/Groups/Flight/Stick/Body/Viz";
pub const RUDDER_PATH: &str = "Settings/Content/Controller/Groups/Flight/Rudder/Body/Viz";
pub const THROTTLE_PATH: &str = "Settings/Content/Controller/Groups/Flight/Throttle/Body/Viz";

/// Every widget sits in a frame this wide, so the cards line up whatever
/// each widget is.
const VIZ_WIDTH: f32 = 240.0;
const PAD: f32 = 176.0;
const DOT: f32 = 18.0;
const BAR_WIDTH: f32 = 220.0;
const BAR_HEIGHT: f32 = 22.0;
const THROTTLE_WIDTH: f32 = 44.0;
const THROTTLE_HEIGHT: f32 = 240.0;
const HANDLE_WIDTH: f32 = 64.0;
const HANDLE_HEIGHT: f32 = 16.0;
/// The level bar inside the track.
const LEVEL_WIDTH: f32 = THROTTLE_WIDTH - 2.0 * FILL_INSET;
const FILL_INSET: f32 = 4.0;

const FRAME_FILL: Color = Color::Rgba(255, 255, 255, 12);
const FRAME_LINE: Color = Color::Rgba(255, 255, 255, 60);
const GUIDE: Color = Color::Rgba(255, 255, 255, 34);
const IDLE: Color = Color::Rgb(205, 205, 205);
const ACTIVE: Color = Color::Rgb(80, 220, 120);
const HOT: Color = Color::Rgb(255, 170, 60);
const CAPTION: Color = Color::Rgb(125, 125, 125);
const READOUT: Color = Color::Rgb(215, 215, 215);

thread_local! {
    // The real aircraft parts, fed from the page's inputs.
    static PEDALS: RefCell<Pedals> = RefCell::new(Pedals::new());
    static THROTTLE: RefCell<Throttle> = RefCell::new(Throttle::new(0.0));
    // The throttle stop being dragged, while the mouse button stays down
    static DRAGGING: Cell<Option<ThrottleStop>> = const { Cell::new(None) };
    // The stops the handles and zones were last laid out for
    static LAID_OUT: Cell<Option<ThrottleStops>> = const { Cell::new(None) };
}

// ---------------------------------------------------------------- building

fn spacer(width: f32, height: f32) -> UiNode {
    UiNode::container()
        .set_size(SizeValue::Pixels(width), SizeValue::Pixels(height))
        .set_background_color(Color::TRANSPARENT)
}

fn caption(text: &str) -> UiNode {
    label(text).set_font_size(12.0).set_text_color(CAPTION)
}

/// A centered label of a fixed width, rewritten each frame.
fn readout(text: &str, width: f32) -> UiNode {
    label(text)
        .set_size(SizeValue::Pixels(width), SizeValue::Fit)
        .set_font_size(14.0)
        .set_align(Align::Center)
        .set_text_color(READOUT)
}

/// A thin guide line through the middle of its frame, out of the flow.
fn guide(width: f32, height: f32) -> UiNode {
    UiNode::container()
        .set_size(SizeValue::Pixels(width), SizeValue::Pixels(height))
        .set_position(PositionValue::Center(0.0), PositionValue::Center(0.0))
        .set_background_color(GUIDE)
}

fn column() -> UiNode {
    UiNode::container()
        .set_orientation(Orientation::Vertical)
        .set_background_color(Color::TRANSPARENT)
        .set_size(SizeValue::Pixels(VIZ_WIDTH), SizeValue::Fit)
        .set_child_anchor(Anchor::Center, Anchor::Start)
        .set_gap(8.0)
}

/// The stick: a square pad with a dot that sits where the stick is.
pub fn stick() -> UiNode {
    let travel = PAD - DOT;
    let pad = UiNode::container()
        .set_orientation(Orientation::Vertical)
        .set_size(SizeValue::Pixels(PAD), SizeValue::Pixels(PAD))
        .set_child_anchor(Anchor::Start, Anchor::Start)
        .set_background_color(FRAME_FILL)
        .set_border_width(1.0)
        .set_border_color(FRAME_LINE)
        .set_corner_radius(12.0)
        .set_child("GuideX", guide(PAD - 24.0, 1.0))
        .set_child("GuideY", guide(1.0, PAD - 24.0))
        .set_child("Top", spacer(PAD, travel / 2.0))
        .set_child(
            "Row",
            UiNode::container()
                .set_orientation(Orientation::Horizontal)
                .set_size(SizeValue::Pixels(PAD), SizeValue::Pixels(DOT))
                .set_child_anchor(Anchor::Start, Anchor::Start)
                .set_background_color(Color::TRANSPARENT)
                .set_child("Left", spacer(travel / 2.0, DOT))
                .set_child(
                    "Dot",
                    UiNode::container()
                        .set_size(SizeValue::Pixels(DOT), SizeValue::Pixels(DOT))
                        .set_corner_radius(DOT / 2.0)
                        .set_background_color(IDLE),
                ),
        );

    let middle = UiNode::container()
        .set_orientation(Orientation::Horizontal)
        .set_background_color(Color::TRANSPARENT)
        .set_size(SizeValue::Fit, SizeValue::Fit)
        .set_child_anchor(Anchor::Start, Anchor::Center)
        .set_gap(8.0)
        .set_child("L", caption("L"))
        .set_child("Pad", pad)
        .set_child("R", caption("R"));

    column()
        .set_child("Up", caption("NOSE DOWN"))
        .set_child("Middle", middle)
        .set_child("Down", caption("NOSE UP"))
        .set_child("Readout", readout("PITCH +0.00   ROLL +0.00", VIZ_WIDTH))
}

/// A track with a bar growing out of its middle: the rudder's shape.
fn centered_bar(name: &str) -> UiNode {
    let inner = BAR_WIDTH - FILL_INSET * 2.0;
    let track = UiNode::container()
        .set_orientation(Orientation::Horizontal)
        .set_size(SizeValue::Pixels(BAR_WIDTH), SizeValue::Pixels(BAR_HEIGHT))
        .set_child_anchor(Anchor::Start, Anchor::Center)
        .set_padding((FILL_INSET, 0.0))
        .set_background_color(FRAME_FILL)
        .set_border_width(1.0)
        .set_border_color(FRAME_LINE)
        .set_corner_radius(BAR_HEIGHT / 2.0)
        .set_child("Mid", guide(2.0, BAR_HEIGHT - 6.0))
        .set_child("Gap", spacer(inner / 2.0, BAR_HEIGHT - FILL_INSET * 2.0))
        .set_child(
            "Fill",
            UiNode::container()
                .set_size(SizeValue::Pixels(0.0), SizeValue::Pixels(BAR_HEIGHT - FILL_INSET * 2.0))
                .set_corner_radius((BAR_HEIGHT - FILL_INSET * 2.0) / 2.0)
                .set_background_color(ACTIVE),
        );

    UiNode::container()
        .set_orientation(Orientation::Vertical)
        .set_background_color(Color::TRANSPARENT)
        .set_size(SizeValue::Fit, SizeValue::Fit)
        .set_child_anchor(Anchor::Start, Anchor::Start)
        .set_gap(4.0)
        .set_child("Name", caption(name))
        .set_child("Track", track)
}

/// The rudder: what the pedal input asks for, over what the pedals do.
pub fn rudder() -> UiNode {
    column()
        .set_child("Input", centered_bar("INPUT"))
        .set_child("Pedals", centered_bar("PEDALS (EASED)"))
        .set_child("Readout", readout("YAW +0.00", VIZ_WIDTH))
}

const ALL_STOPS: [ThrottleStop; 2] = [ThrottleStop::Military, ThrottleStop::Afterburner];
const THROTTLE_INNER: f32 = THROTTLE_HEIGHT - FILL_INSET * 2.0;

fn stop_name(stop: ThrottleStop) -> &'static str {
    match stop {
        ThrottleStop::Military => "MIL",
        ThrottleStop::Afterburner => "AB",
    }
}

fn stop_text(stop: ThrottleStop, value: f32) -> String {
    format!("{} {:.0}%", stop_name(stop), value * 100.0)
}

/// Military power's tag sits left of the bar and the afterburner's right, so
/// a small detent doesn't put them on top of each other.
fn handle_x(stop: ThrottleStop) -> f32 {
    let center = VIZ_WIDTH / 2.0;
    match stop {
        ThrottleStop::Military => center - THROTTLE_WIDTH / 2.0 - 14.0 - HANDLE_WIDTH,
        ThrottleStop::Afterburner => center + THROTTLE_WIDTH / 2.0 + 14.0,
    }
}

/// Where a handle sits for a stop at `value` - centered on that height of the bar.
fn handle_y(value: f32) -> f32 {
    FILL_INSET + THROTTLE_INNER * (1.0 - value) - HANDLE_HEIGHT / 2.0
}

/// A draggable stop: a small tag at its height on the bar. Pressing it starts
/// a drag that `update` follows until the button's let go.
fn stop_handle(stop: ThrottleStop, value: f32) -> UiNode {
    UiNode::container()
        .set_size(SizeValue::Pixels(HANDLE_WIDTH), SizeValue::Pixels(HANDLE_HEIGHT))
        .set_position(PositionValue::Start(handle_x(stop)), PositionValue::Start(handle_y(value)))
        .set_child_anchor(Anchor::Center, Anchor::Center)
        .set_background_color(Color::Rgba(255, 255, 255, 26))
        .set_border_width(1.0)
        .set_border_color(Color::Rgba(255, 255, 255, 80))
        .set_corner_radius(2.0)
        .set_transition(100.0)
        .on_hover(|style| {
            style
                .set_background_color(Color::Rgba(255, 255, 255, 80))
                .set_border_color(Color::WHITE)
        })
        .on_click(click(move |_ui, _app| DRAGGING.with(|drag| drag.set(Some(stop)))))
        .set_child(
            "Label",
            label(&stop_text(stop, value))
                .set_font_size(11.0)
                .set_text_color(Color::WHITE),
        )
}

const NORMAL_COLOR: Color = Color::Rgb(80, 220, 120);
const DETENT_COLOR: Color = Color::Rgb(150, 150, 150);
const AFTERBURNER_COLOR: Color = Color::Rgb(235, 70, 70);
const LINE_THICKNESS: f32 = 2.0;
/// How far a stop's line reaches out of the bar toward its tag.
const LEADER: f32 = 14.0;

/// A stop's line: across the bar at its height, with a leader out to its tag.
fn line_x(stop: ThrottleStop) -> f32 {
    let left = VIZ_WIDTH / 2.0 - THROTTLE_WIDTH / 2.0;
    match stop {
        ThrottleStop::Military => left - LEADER,
        ThrottleStop::Afterburner => left,
    }
}

fn line_y(value: f32) -> f32 {
    FILL_INSET + THROTTLE_INNER * (1.0 - value) - LINE_THICKNESS / 2.0
}

fn stop_line(stop: ThrottleStop, value: f32, color: Color) -> UiNode {
    UiNode::container()
        .set_size(SizeValue::Pixels(THROTTLE_WIDTH + LEADER), SizeValue::Pixels(LINE_THICKNESS))
        .set_position(PositionValue::Start(line_x(stop)), PositionValue::Start(line_y(value)))
        .set_background_color(color)
}

fn line_name(stop: ThrottleStop) -> &'static str {
    match stop {
        ThrottleStop::Military => "MilLine",
        ThrottleStop::Afterburner => "AbLine",
    }
}

fn line_color(stop: ThrottleStop) -> Color {
    match stop {
        ThrottleStop::Military => DETENT_COLOR,
        ThrottleStop::Afterburner => AFTERBURNER_COLOR,
    }
}

/// The throttle: a square bar that fills from idle up to full power, in the
/// color of the section it has reached - green for normal power, gray through
/// the detent, red in the afterburner - with a line across it at each stop and
/// a tag to drag on that line: where military power starts the detent, and
/// where the afterburner ends it. The space between is the detent's size.
pub fn throttle() -> UiNode {
    let stops = GAME_SETTINGS.lock().unwrap().throttle_stops;
    let level = |color: Color| {
        UiNode::container()
            .set_size(SizeValue::Pixels(LEVEL_WIDTH), SizeValue::Pixels(0.0))
            .set_background_color(color)
    };
    let track = UiNode::container()
        .set_orientation(Orientation::Vertical)
        .set_size(SizeValue::Pixels(THROTTLE_WIDTH), SizeValue::Pixels(THROTTLE_HEIGHT))
        .set_position(PositionValue::Center(0.0), PositionValue::Start(0.0))
        .set_child_anchor(Anchor::Center, Anchor::Start)
        .set_padding((0.0, FILL_INSET))
        .set_background_color(FRAME_FILL)
        .set_border_width(1.0)
        .set_border_color(FRAME_LINE)
        .set_corner_radius(0.0)
        .set_child("Empty", spacer(LEVEL_WIDTH, THROTTLE_INNER))
        .set_child("Ab", level(AFTERBURNER_COLOR))
        .set_child("Detent", level(DETENT_COLOR))
        .set_child("Normal", level(NORMAL_COLOR));

    let mut stage = UiNode::container()
        .set_size(SizeValue::Pixels(VIZ_WIDTH), SizeValue::Pixels(THROTTLE_HEIGHT))
        .set_background_color(Color::TRANSPARENT)
        .set_child("Track", track);
    for stop in ALL_STOPS {
        stage = stage.set_child(line_name(stop), stop_line(stop, stops.get(stop), line_color(stop)));
    }
    for stop in ALL_STOPS {
        stage = stage.set_child(stop_name(stop), stop_handle(stop, stops.get(stop)));
    }

    column()
        .set_child("Max", caption("MAX"))
        .set_child("Stage", stage)
        .set_child("Idle", caption("IDLE"))
        .set_child("Readout", readout("THR 0%", VIZ_WIDTH))
        .set_child("Hint", caption("DRAG MIL AND AB TO SIZE THE DETENT"))
}

// ---------------------------------------------------------------- updating

fn set_size(ui: &mut impl GameUi, path: &str, width: Option<f32>, height: Option<f32>) {
    if let Some(node) = ui.ui_node(path) {
        if let Some(width) = width {
            node.set_width(width);
        }
        if let Some(height) = height {
            node.set_height(height);
        }
    }
}

fn set_color(ui: &mut impl GameUi, path: &str, color: Color) {
    if let Some(node) = ui.ui_node(path) {
        node.update_style(|style| style.set_background_color(color));
    }
}

fn set_text(ui: &mut impl GameUi, path: &str, text: &str) {
    if let Some(label) = ui.ui_node(path).and_then(|node| node.as_label_mut()) {
        label.set_text(text);
    }
}

/// Moves a `centered_bar`'s fill to `value` (-1..1), left of middle for
/// negative values and right of it for positive ones.
fn set_centered_bar(ui: &mut impl GameUi, base: &str, value: f32) {
    let half = (BAR_WIDTH - FILL_INSET * 2.0) / 2.0;
    let value = value.clamp(-1.0, 1.0);
    let length = value.abs() * half;
    let gap = if value < 0.0 { half - length } else { half };
    let track = format!("{base}/Track");
    set_size(ui, &format!("{track}/Gap"), Some(gap), None);
    set_size(ui, &format!("{track}/Fill"), Some(length), None);
    let color = if value.abs() > 0.02 { ACTIVE } else { IDLE };
    set_color(ui, &format!("{track}/Fill"), color);
}

/// Drives every widget from the current inputs. Cheap when the page isn't
/// built (each lookup just misses).
pub fn update(ui: &mut impl GameUi, app: &mut App) {
    let dt = app.time.delta_time;

    // Stick: right is +x, and nose up is the stick pulled back, toward the bottom - the dot goes where the stick would.
    let roll = app.input.action_axis("roll_left", "roll_right");
    let pitch = app.input.action_axis("pitch_down", "pitch_up");
    let travel = PAD - DOT;
    let pad = format!("{STICK_PATH}/Middle/Pad");
    set_size(ui, &format!("{pad}/Top"), None, Some(travel / 2.0 * (1.0 + pitch.clamp(-1.0, 1.0))));
    set_size(ui, &format!("{pad}/Row/Left"), Some(travel / 2.0 * (1.0 + roll.clamp(-1.0, 1.0))), None);
    let deflected = roll.abs() > 0.02 || pitch.abs() > 0.02;
    set_color(ui, &format!("{pad}/Row/Dot"), if deflected { ACTIVE } else { IDLE });
    set_text(
        ui,
        &format!("{STICK_PATH}/Readout"),
        &format!("PITCH {pitch:+.2}   ROLL {roll:+.2}"),
    );

    // Rudder: the raw ask, and the real pedals following it.
    let ask = app.input.action_axis("rudder_left", "rudder_right");
    let pedals = PEDALS.with(|pedals| {
        let mut pedals = pedals.borrow_mut();
        pedals.follow(ask, dt);
        pedals.yaw
    });
    set_centered_bar(ui, &format!("{RUDDER_PATH}/Input"), ask);
    set_centered_bar(ui, &format!("{RUDDER_PATH}/Pedals"), pedals);
    set_text(ui, &format!("{RUDDER_PATH}/Readout"), &format!("YAW {pedals:+.2}"));

    // Throttle: the keys nudge it, a bound lever sets it - as in flight.
    let position = THROTTLE.with(|throttle| {
        let mut throttle = throttle.borrow_mut();
        throttle.nudge(app.input.action_axis("throttle_down", "throttle_up"), dt);
        throttle.follow_lever(app.input.absolute_value("throttle_axis"));
        throttle.position()
    });
    let stage = format!("{THROTTLE_PATH}/Stage");
    follow_stop_drag(ui, app, &stage);
    let stops = GAME_SETTINGS.lock().unwrap().throttle_stops;
    lay_out_stops(ui, &stage, stops);

    let track = format!("{stage}/Track");
    // The level fills bottom to top in each section's color
    let normal = position.min(stops.military);
    let detent = (position - stops.military).clamp(0.0, stops.afterburner - stops.military);
    let afterburner = (position - stops.afterburner).clamp(0.0, 1.0 - stops.afterburner);
    set_size(ui, &format!("{track}/Normal"), None, Some(THROTTLE_INNER * normal));
    set_size(ui, &format!("{track}/Detent"), None, Some(THROTTLE_INNER * detent));
    set_size(ui, &format!("{track}/Ab"), None, Some(THROTTLE_INNER * afterburner));
    set_size(
        ui,
        &format!("{track}/Empty"),
        None,
        Some(THROTTLE_INNER * (1.0 - normal - detent - afterburner)),
    );
    let zone = if position < 0.01 {
        "IDLE"
    } else if position < stops.military {
        "NORMAL"
    } else if position < stops.afterburner {
        "DETENT"
    } else {
        "AB"
    };
    set_text(
        ui,
        &format!("{THROTTLE_PATH}/Readout"),
        &format!("THR {:.0}%   {zone}", position * 100.0),
    );
}

/// While a stop's handle is held, sets it to the mouse's height on the bar.
fn follow_stop_drag(ui: &mut impl GameUi, app: &mut App, stage: &str) {
    let Some(stop) = DRAGGING.with(|drag| drag.get()) else {
        return;
    };
    if !app.input.is_action_pressed("ui_click") {
        DRAGGING.with(|drag| drag.set(None));
        return;
    }
    let Some(top) = ui.ui_node(&format!("{stage}/Track")).map(|track| track.rect().top) else {
        DRAGGING.with(|drag| drag.set(None));
        return;
    };
    let along = (app.input.mouse_y() as f32 - top - FILL_INSET) / THROTTLE_INNER;
    GAME_SETTINGS.lock().unwrap().throttle_stops.set(stop, 1.0 - along);
}

/// Moves the handles and zones to `stops` - only when they changed.
fn lay_out_stops(ui: &mut impl GameUi, stage: &str, stops: ThrottleStops) {
    if LAID_OUT.with(|laid| laid.get()) == Some(stops) {
        return;
    }
    LAID_OUT.with(|laid| laid.set(Some(stops)));
    for stop in ALL_STOPS {
        let value = stops.get(stop);
        if let Some(handle) = ui.ui_node(&format!("{stage}/{}", stop_name(stop))) {
            place(handle, handle_x(stop), handle_y(value), HANDLE_WIDTH, HANDLE_HEIGHT);
        }
        set_text(ui, &format!("{stage}/{}/Label", stop_name(stop)), &stop_text(stop, value));
        if let Some(line) = ui.ui_node(&format!("{stage}/{}", line_name(stop))) {
            place(line, line_x(stop), line_y(value), THROTTLE_WIDTH + LEADER, LINE_THICKNESS);
        }
    }
}
